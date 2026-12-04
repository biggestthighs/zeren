//! Settings → Phone: use Zeren from a phone, peer to peer. A phone links by
//! scanning the QR code shown here; the person at this computer then allows
//! it after checking that both screens show the same six digits. Linked
//! phones reach this computer's chats directly (no account, no cloud), and
//! can be removed here at any time.

use std::time::Duration;

use chrono::{DateTime, Utc};
use gpui::{AnyElement, Context, Entity, SharedString, Task, Window, div, prelude::*, px};
use zeren_engine::phone_link::{PhoneLinkStatus, PhoneStatus};
use zeren_rpc::methods;

use super::search::{SearchAnchor, SettingId};
use super::widgets;
use crate::popover;
use crate::state::AppState;
use crate::theme::Theme;

/// The QR code's side, quiet zone included.
const QR_SIDE: f32 = 208.0;
/// White border around the code, in modules (the spec asks for four).
const QR_QUIET_MODULES: usize = 4;

pub struct PhonePage {
    state: Entity<AppState>,
    scroll: widgets::PageScroll,
    status: Option<PhoneLinkStatus>,
    /// A call in flight (switch, show code, allow, remove).
    busy: bool,
    error: Option<SharedString>,
    watch_task: Option<Task<()>>,
    call_task: Option<Task<()>>,
    /// Ticks the countdown while a code shows.
    clock_task: Option<Task<()>>,
    _observe: gpui::Subscription,
}

impl PhonePage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        // The engine can arrive (or restart) after the page opens.
        let observe = cx.observe(&state, |page: &mut Self, _, cx| {
            if page.watch_task.is_none() {
                page.watch(cx);
            }
        });
        let mut page = Self {
            state,
            scroll: widgets::PageScroll::default(),
            status: None,
            busy: false,
            error: None,
            watch_task: None,
            call_task: None,
            clock_task: None,
            _observe: observe,
        };
        page.watch(cx);
        #[cfg(feature = "appshots-fixture")]
        if let Some(status) = fixture_status() {
            page.status = Some(status);
        }
        page
    }

    /// Follows the engine's phone link status (reconnecting when the stream
    /// drops, as the engine restarts).
    fn watch(&mut self, cx: &mut Context<Self>) {
        let Some(engine) = self.state.read(cx).engine().cloned() else {
            return;
        };
        self.watch_task = Some(cx.spawn(async move |this, cx| {
            let mut retry = 1;
            loop {
                if let Ok(mut stream) = engine
                    .client()
                    .subscribe_checked(methods::WATCH_PHONE_LINK, serde_json::json!({}))
                    .await
                {
                    while let Some(value) = stream.recv().await {
                        retry = 1;
                        let Ok(status) = serde_json::from_value::<PhoneLinkStatus>(value) else {
                            continue;
                        };
                        if this
                            .update(cx, |page, cx| page.set_status(status, cx))
                            .is_err()
                        {
                            return;
                        }
                    }
                }
                cx.background_executor()
                    .timer(Duration::from_secs(retry))
                    .await;
                retry = (retry * 2).min(15);
                if this.upgrade().is_none() {
                    return;
                }
            }
        }));
    }

    fn set_status(&mut self, status: PhoneLinkStatus, cx: &mut Context<Self>) {
        let showing_code = status.pairing.is_some();
        self.status = Some(status);
        if showing_code && self.clock_task.is_none() {
            self.clock_task = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let ticking = this
                        .update(cx, |page, cx| {
                            cx.notify();
                            page.status.as_ref().is_some_and(|s| s.pairing.is_some())
                        })
                        .unwrap_or(false);
                    if !ticking {
                        this.update(cx, |page, _| page.clock_task = None).ok();
                        return;
                    }
                }
            }));
        }
        cx.notify();
    }

    fn call(&mut self, method: &'static str, params: serde_json::Value, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(engine) = self.state.read(cx).engine().cloned() else {
            self.error = Some("The engine isn't running.".into());
            cx.notify();
            return;
        };
        self.busy = true;
        self.error = None;
        self.call_task = Some(cx.spawn(async move |this, cx| {
            let result = engine.client().call(method, params).await;
            this.update(cx, |page, cx| {
                page.busy = false;
                match result {
                    Ok(value) => {
                        if let Ok(status) = serde_json::from_value::<PhoneLinkStatus>(value) {
                            page.set_status(status, cx);
                        }
                    }
                    Err(err) => page.error = Some(friendly_error(&err.to_string()).into()),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn toggle_access(&mut self, cx: &mut Context<Self>) {
        let enabled = self.status.as_ref().is_some_and(|s| s.enabled);
        self.call(
            methods::SET_PHONE_LINK_ENABLED,
            serde_json::json!({ "enabled": !enabled }),
            cx,
        );
    }

    fn show_code(&mut self, cx: &mut Context<Self>) {
        self.call(methods::START_PHONE_PAIRING, serde_json::json!({}), cx);
    }

    fn hide_code(&mut self, cx: &mut Context<Self>) {
        self.call(methods::CANCEL_PHONE_PAIRING, serde_json::json!({}), cx);
    }

    fn decide(&mut self, request_id: String, allow: bool, cx: &mut Context<Self>) {
        // A decision must never wait behind another call.
        self.busy = false;
        self.call(
            methods::DECIDE_PHONE_PAIRING,
            serde_json::json!({ "requestId": request_id, "allow": allow }),
            cx,
        );
    }

    fn remove(&mut self, phone_id: String, cx: &mut Context<Self>) {
        self.call(
            methods::REMOVE_PHONE,
            serde_json::json!({ "phoneId": phone_id }),
            cx,
        );
    }

    /// Whether the approval prompt (which Escape answers with Deny) shows.
    pub(crate) fn has_escape_surface(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.request.is_some())
    }

    /// Escape that reached Settings unclaimed: denies a pending phone, so
    /// it never closes Settings under the prompt.
    pub(crate) fn dismiss_on_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(request) = self.status.as_ref().and_then(|s| s.request.clone()) else {
            return false;
        };
        self.decide(request.id, false, cx);
        true
    }

    fn on_scroll_hovered(&mut self, hovered: &bool, _: &mut Window, cx: &mut Context<Self>) {
        if self.scroll.set_list_hovered(*hovered) {
            cx.notify();
        }
    }

    fn render_access_rows(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let status = self.status.as_ref();
        let ready = status.is_some() && !self.busy;
        let enabled = status.is_some_and(|s| s.enabled);
        let showing = status.is_some_and(|s| s.pairing.is_some());
        let access_meta = match status {
            None => "Loading…".to_string(),
            Some(s) => access_line(s),
        };
        let access = widgets::card_row(theme, true)
            .child(
                div()
                    .flex_1()
                    .min_w(px(160.0))
                    .child(widgets::row_title(theme, "Phone access"))
                    .child(widgets::meta_line(
                        theme,
                        vec![div().child(access_meta).into_any_element()],
                    )),
            )
            .child(
                widgets::toggle_switch(theme, enabled, "phone-access")
                    .id("phone-access-toggle")
                    .flex_none()
                    .role(gpui::Role::Switch)
                    .aria_label("Phone access")
                    .aria_toggled(if enabled {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .when(ready, |el| {
                        el.cursor_default()
                            .tab_index(0)
                            .focus_visible(|s| s.border_2().border_color(theme.accent))
                            .on_click(cx.listener(|page, _, _, cx| page.toggle_access(cx)))
                    })
                    .when(!ready, |el| el.opacity(0.5)),
            )
            .search_anchor(SettingId::PhoneAccess);
        let link = widgets::card_row(theme, false)
            .child(
                div()
                    .flex_1()
                    .min_w(px(160.0))
                    .child(widgets::row_title(theme, "Link a phone"))
                    .child(widgets::meta_line(
                        theme,
                        vec![
                            div()
                                .child("Scan the code with the Zeren app on your phone")
                                .into_any_element(),
                        ],
                    )),
            )
            .child(
                widgets::text_action(
                    theme,
                    if showing {
                        widgets::ActionTone::Quiet
                    } else {
                        widgets::ActionTone::Filled
                    },
                    if showing { "Hide code" } else { "Show code" },
                )
                .id("phone-show-code")
                .flex_none()
                .role(gpui::Role::Button)
                .when(ready, |el| {
                    el.tab_index(0)
                        .focus_visible(|s| s.border_2().border_color(theme.accent))
                        .on_click(cx.listener(move |page, _, _, cx| {
                            if showing {
                                page.hide_code(cx);
                            } else {
                                page.show_code(cx);
                            }
                        }))
                })
                .when(!ready, |el| el.opacity(0.5)),
            )
            .search_anchor(SettingId::LinkPhone);
        widgets::section_card(theme).child(access).child(link)
    }

    fn render_code(&self, theme: &Theme) -> Option<AnyElement> {
        let pairing = self.status.as_ref()?.pairing.clone()?;
        let left = (pairing.expires_at - Utc::now().timestamp_millis()).max(0) / 1000;
        let qr = zeren_link::qr::encode(&pairing.url);
        let mut lines: Vec<AnyElement> = vec![
            div()
                .text_size(crate::typography::ui_rems(13.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme.text)
                .child("Scan with your phone")
                .into_any_element(),
            div()
                .mt(px(6.0))
                .text_size(crate::typography::ui_rems(12.0))
                .line_height(crate::typography::ui_rems(17.0))
                .text_color(theme.text_muted)
                .child(
                    "In the Zeren app, choose Link to a computer and point the camera here. \
                     You'll confirm the phone on this screen before it gets in.",
                )
                .into_any_element(),
            div()
                .mt(px(10.0))
                .text_size(crate::typography::ui_rems(12.0))
                .text_color(theme.text_muted)
                .child(SharedString::from(format!(
                    "Works once · expires in {}:{:02}",
                    left / 60,
                    left % 60
                )))
                .into_any_element(),
        ];
        if pairing.lan_only {
            lines.push(
                div()
                    .mt(px(6.0))
                    .text_size(crate::typography::ui_rems(12.0))
                    .text_color(theme.text_muted)
                    .child(
                        "No internet relay answered, so only a phone on this network can \
                         connect right now.",
                    )
                    .into_any_element(),
            );
        }
        let code = div()
            .flex_none()
            .size(px(QR_SIDE))
            .rounded(px(10.0))
            .bg(gpui::white())
            .overflow_hidden()
            .when_some(qr, |el, qr| el.child(qr_canvas(qr)));
        Some(
            widgets::section_card(theme)
                .child(
                    div()
                        .p(px(16.0))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(20.0))
                        .child(code)
                        .child(div().flex_1().min_w(px(180.0)).children(lines)),
                )
                .into_any_element(),
        )
    }

    fn render_phones(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let now = Utc::now();
        let phones = self
            .status
            .as_ref()
            .map(|s| s.phones.clone())
            .unwrap_or_default();
        let mut block = widgets::section_card(theme).mt(px(8.0));
        if phones.is_empty() {
            return block.child(
                widgets::card_row(theme, true).child(
                    div()
                        .text_size(crate::typography::ui_rems(13.0))
                        .text_color(theme.text_muted)
                        .child("No phones linked yet."),
                ),
            );
        }
        for (ix, phone) in phones.into_iter().enumerate() {
            let id = phone.id.clone();
            block = block.child(
                widgets::card_row(theme, ix == 0)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(160.0))
                            .child(phone_name(theme, &phone.name))
                            .child(widgets::meta_line(theme, phone_meta(theme, &phone, now))),
                    )
                    .child(
                        widgets::text_action(theme, widgets::ActionTone::Quiet, "Remove")
                            .id(("phone-remove", ix))
                            .flex_none()
                            .tab_index(0)
                            .role(gpui::Role::Button)
                            .aria_label(format!("Remove {}", phone.name))
                            .focus_visible(|s| s.border_2().border_color(theme.accent))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.remove(id.clone(), cx);
                            })),
                    ),
            );
        }
        block
    }

    fn render_request(
        &mut self,
        viewport: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let request = self.status.as_ref()?.request.clone()?;
        let theme = Theme::of(cx).for_popup();
        let allow_id = request.id.clone();
        let deny_id = request.id.clone();
        let deny_key = request.id.clone();
        let card = popover::dialog_card(&theme)
            .id("phone-request-card")
            .role(gpui::Role::Dialog)
            .aria_label("Allow this phone?")
            .on_key_down(cx.listener(move |page, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    page.decide(deny_key.clone(), false, cx);
                    cx.stop_propagation();
                }
            }))
            .child(popover::dialog_title(
                &theme,
                &format!("Allow “{}” to use this computer?", request.name),
            ))
            .child(
                div()
                    .mt(px(10.0))
                    .text_size(crate::typography::ui_rems(12.5))
                    .line_height(crate::typography::ui_rems(18.0))
                    .text_color(theme.text_muted)
                    .child(
                        "It will see your chats here and can run agents on this computer. \
                         Only allow it if the code below is the one on your phone.",
                    ),
            )
            .child(
                div()
                    .mt(px(16.0))
                    .flex()
                    .justify_center()
                    .text_size(px(30.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .font_family(theme.font_mono.clone())
                    .text_color(theme.text)
                    .child(SharedString::from(request.code.clone())),
            )
            .child(
                div()
                    .mt(px(20.0))
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        widgets::text_action(&theme, widgets::ActionTone::Quiet, "Don't allow")
                            .id("phone-deny")
                            .tab_index(0)
                            .role(gpui::Role::Button)
                            .focus_visible(|s| s.border_2().border_color(theme.accent).opacity(1.0))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.decide(deny_id.clone(), false, cx);
                            })),
                    )
                    .child(
                        widgets::text_action(&theme, widgets::ActionTone::Solid, "Allow")
                            .id("phone-allow")
                            .tab_index(0)
                            .role(gpui::Role::Button)
                            .focus_visible(|s| s.border_2().border_color(theme.accent).opacity(1.0))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.decide(allow_id.clone(), true, cx);
                            })),
                    ),
            )
            .into_any_element();
        Some(popover::modal("phone-request-dialog", viewport, card))
    }
}

impl popover::ScrollRailHost for PhonePage {
    fn rail_bar(&mut self) -> &mut popover::MenuScrollbarState {
        self.scroll.rail_bar()
    }

    fn rail_scroll(&self) -> Option<gpui::ScrollHandle> {
        self.scroll.rail_scroll()
    }
}

/// The Phone access row's status line. Pure.
pub fn access_line(status: &PhoneLinkStatus) -> String {
    if !status.enabled {
        return "Off · phones can't reach this computer".into();
    }
    if let Some(error) = &status.error {
        return format!("Couldn't start: {error}");
    }
    if !status.running {
        return "On · link a phone to start".into();
    }
    let connected = status.phones.iter().filter(|p| p.connected).count();
    let reach = if status.online {
        "Reachable from anywhere"
    } else {
        "Reachable on this network"
    };
    match connected {
        0 => format!("On · {reach}"),
        1 => format!("On · {reach} · 1 phone connected"),
        n => format!("On · {reach} · {n} phones connected"),
    }
}

/// A phone's name, sized like a row title. Not a [`widgets::row_title`]:
/// phones are not settings the search should find.
fn phone_name(theme: &Theme, name: &str) -> gpui::Div {
    div()
        .min_w_0()
        .text_size(crate::typography::ui_rems(13.0))
        .line_height(crate::typography::ui_rems(17.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(theme.text)
        .child(SharedString::from(name.to_string()))
}

fn phone_meta(theme: &Theme, phone: &PhoneStatus, now: DateTime<Utc>) -> Vec<AnyElement> {
    let platform = super::devices::platform_label(&phone.platform).to_string();
    let presence = if phone.connected {
        div()
            .text_color(theme.success_muted)
            .child("Connected")
            .into_any_element()
    } else {
        let seen = phone
            .last_seen_at
            .and_then(DateTime::<Utc>::from_timestamp_millis);
        let text = match seen {
            Some(_) => format!("Last seen {}", super::devices::format_last_seen(seen, now)),
            None => "Not connected yet".to_string(),
        };
        div().child(SharedString::from(text)).into_any_element()
    };
    let linked = DateTime::<Utc>::from_timestamp_millis(phone.linked_at)
        .map(|at| format!("Linked {}", at.format("%b %-d")))
        .unwrap_or_default();
    vec![
        div().child(SharedString::from(platform)).into_any_element(),
        presence,
        div().child(SharedString::from(linked)).into_any_element(),
    ]
}

/// Engine errors as the page says them.
fn friendly_error(message: &str) -> String {
    let message = message
        .trim_start_matches("rpc error: ")
        .trim_start_matches("failed: ");
    if message.is_empty() {
        "Something went wrong.".into()
    } else {
        message.to_string()
    }
}

/// Appshots (no engine): `ZEREN_PHONE_FIXTURE=empty|code|request` seeds what
/// the engine would report.
#[cfg(feature = "appshots-fixture")]
fn fixture_status() -> Option<PhoneLinkStatus> {
    use zeren_engine::phone_link::{PairRequest, PairingStatus};
    let which = std::env::var("ZEREN_PHONE_FIXTURE").ok()?;
    let now = Utc::now().timestamp_millis();
    let phone = PhoneStatus {
        id: "fixture-phone".into(),
        name: "Pixel 9".into(),
        platform: "android".into(),
        device_id: "android-fixture1".into(),
        linked_at: now - 3 * 86_400_000,
        last_seen_at: Some(now - 40 * 60_000),
        connected: false,
    };
    // As long as a real code (endpoint, secret, name, relay, addresses).
    let url = format!(
        "zeren://link?t={}",
        "Zq3_kT9vB-xR2mW7nL4pY8sC1dF6hJ0g".repeat(7)
    );
    let pairing = PairingStatus {
        url,
        expires_at: now + 252_000,
        lan_only: false,
    };
    Some(match which.as_str() {
        "empty" => PhoneLinkStatus {
            enabled: true,
            ..Default::default()
        },
        "code" => PhoneLinkStatus {
            enabled: true,
            running: true,
            online: true,
            pairing: Some(pairing),
            phones: vec![phone],
            ..Default::default()
        },
        "request" => PhoneLinkStatus {
            enabled: true,
            running: true,
            online: true,
            pairing: Some(pairing),
            request: Some(PairRequest {
                id: "fixture-request".into(),
                name: "Galaxy S26".into(),
                platform: "android".into(),
                code: "482 913".into(),
            }),
            phones: vec![phone],
            ..Default::default()
        },
        _ => return None,
    })
}

/// Paints the code's dark modules on the white tile beneath.
fn qr_canvas(qr: zeren_link::qr::QrMatrix) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let modules = qr.size + 2 * QR_QUIET_MODULES;
            // Whole device pixels per module (and a pixel-aligned origin) keep
            // every edge crisp at any display scale, as large as the tile allows.
            let scale = window.scale_factor().max(1.0);
            let side = f32::from(bounds.size.width.min(bounds.size.height)) * scale;
            let unit = (side / modules as f32).floor().max(1.0) / scale;
            let drawn = unit * modules as f32;
            let snap = |v: f32| (v * scale).round() / scale;
            let left =
                snap(f32::from(bounds.left()) + (f32::from(bounds.size.width) - drawn) / 2.0);
            let top = snap(f32::from(bounds.top()) + (f32::from(bounds.size.height) - drawn) / 2.0);
            for y in 0..qr.size {
                for x in 0..qr.size {
                    if !qr.dark(x, y) {
                        continue;
                    }
                    let origin = gpui::point(
                        px(left + (x + QR_QUIET_MODULES) as f32 * unit),
                        px(top + (y + QR_QUIET_MODULES) as f32 * unit),
                    );
                    window.paint_quad(gpui::fill(
                        gpui::Bounds::new(origin, gpui::size(px(unit), px(unit))),
                        gpui::black(),
                    ));
                }
            }
        },
    )
    .size_full()
}

impl Render for PhonePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::toast::take_error(&mut self.error, cx);
        let theme = Theme::of(cx).for_settings_surface();
        let dialog = self.render_request(window.viewport_size(), cx);
        let access = self.render_access_rows(&theme, cx);
        let code = self.render_code(&theme);
        let phones = self.render_phones(&theme, cx);
        let content = widgets::page_column()
            .child(widgets::page_header(&theme, "Phone", None))
            .child(widgets::page_subtitle(
                &theme,
                "Keep working from your phone when you're away. It connects straight to \
                 this computer, encrypted end to end, with no account or cloud in between.",
            ))
            .child(access)
            .children(code)
            .child(widgets::section_label(&theme, "Linked phones").mt(px(28.0)))
            .child(phones)
            .child(
                div()
                    .mt(px(16.0))
                    .text_size(crate::typography::ui_rems(12.0))
                    .line_height(crate::typography::ui_rems(17.0))
                    .text_color(theme.text_muted)
                    .child(
                        "A linked phone can do what this window can do with your chats, \
                         so remove any phone you lose or stop using. Phones only reach \
                         this computer while Zeren is open here.",
                    ),
            );
        let scrollbar = popover::rail(self, "phone-page-scrollbar", &theme, cx);
        div()
            .id("phone-page-host")
            .relative()
            .size_full()
            .on_hover(cx.listener(Self::on_scroll_hovered))
            .child(
                crate::edge_fade::edge_faded(
                    16.0,
                    true,
                    true,
                    div()
                        .id("phone-page")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll.scroll)
                        .child(content),
                )
                .fade_overflow_y(&self.scroll.scroll),
            )
            .child(widgets::page_reveal(&self.scroll.scroll))
            .children(scrollbar)
            .when_some(dialog, |el, dialog| el.child(dialog))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> PhoneLinkStatus {
        PhoneLinkStatus {
            enabled: true,
            running: true,
            online: true,
            ..Default::default()
        }
    }

    #[test]
    fn access_line_says_where_phones_reach_from() {
        assert!(access_line(&PhoneLinkStatus::default()).starts_with("Off"));
        let mut s = status();
        assert_eq!(access_line(&s), "On · Reachable from anywhere");
        s.online = false;
        assert_eq!(access_line(&s), "On · Reachable on this network");
        s.running = false;
        assert_eq!(access_line(&s), "On · link a phone to start");
        s.error = Some("no network".into());
        assert_eq!(access_line(&s), "Couldn't start: no network");
    }
}
