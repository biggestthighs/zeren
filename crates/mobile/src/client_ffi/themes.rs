//! Themes over FFI: the desktop's built-in theme families (Zeren, Catppuccin,
//! Tokyo Night, Dracula, …) and its accent presets, so the phone can wear the
//! same look. Pure data — no client needed. Colors are packed ARGB, the same
//! layout as `android.graphics.Color` / Compose `Color(Int)`.

use zeren_theme::{AccentPreset, AccentSelection, Appearance, Color, ThemeRegistry, ThemeVariant};

/// One theme family and its variants (most have a light and a dark one).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ThemeFamilyInfo {
    pub id: String,
    pub name: String,
    pub variants: Vec<ThemeVariantInfo>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ThemeVariantInfo {
    pub id: String,
    pub name: String,
    pub dark: bool,
    /// With the theme's own accent.
    pub colors: ThemeColorsInfo,
}

/// A variant's colors, resolved (derived roles included) for one accent.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ThemeColorsInfo {
    pub background: i32,
    /// The chrome (sidebar, bars).
    pub shell: i32,
    /// Raised things: a chip, a selected row, a menu's lift.
    pub raised: i32,
    pub card: i32,
    pub dialog: i32,
    pub border: i32,
    pub border_strong: i32,
    pub text: i32,
    pub text_muted: i32,
    pub text_faint: i32,
    pub danger: i32,
    pub danger_muted: i32,
    pub warning: i32,
    pub warning_muted: i32,
    pub success: i32,
    pub success_muted: i32,
    pub input: i32,
    pub diff_add: i32,
    pub diff_delete: i32,
    pub accent: i32,
    /// The accent where text sits on it or beside it (contrast-corrected).
    pub accent_strong: i32,
    /// A soft accent tint (selected rows, chips).
    pub accent_wash: i32,
    /// Text and icons on the accent.
    pub on_accent: i32,
    pub syntax_comment: i32,
    pub syntax_keyword: i32,
    pub syntax_string: i32,
    pub syntax_number: i32,
    pub syntax_type: i32,
    pub syntax_function: i32,
    pub syntax_property: i32,
    pub syntax_variable: i32,
    pub syntax_punctuation: i32,
    pub syntax_tag: i32,
    pub syntax_attribute: i32,
    pub terminal_background: i32,
    pub terminal_foreground: i32,
}

/// One accent preset ("Orange", …) with its color per appearance.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AccentPresetInfo {
    /// Stable id (`zeren`, `orange`, …) to keep as the choice.
    pub id: String,
    pub label: String,
    pub light: i32,
    pub dark: i32,
}

fn argb(color: Color) -> i32 {
    (u32::from(color.a) << 24
        | u32::from(color.r) << 16
        | u32::from(color.g) << 8
        | u32::from(color.b)) as i32
}

fn preset_id(preset: AccentPreset) -> String {
    preset.label().to_ascii_lowercase()
}

fn preset_named(id: &str) -> Option<AccentPreset> {
    AccentPreset::ALL
        .into_iter()
        .find(|preset| preset_id(*preset) == id)
}

fn colors(variant: &ThemeVariant, accent: AccentSelection) -> ThemeColorsInfo {
    let c = &variant.colors;
    let roles = variant.accent_for(accent);
    let syntax = |name: &str| argb(variant.syntax.get(name).copied().unwrap_or(c.text));
    ThemeColorsInfo {
        background: argb(c.background),
        shell: argb(c.shell),
        raised: argb(c.raised),
        card: argb(c.card),
        dialog: argb(c.dialog),
        border: argb(c.border),
        border_strong: argb(c.border_strong),
        text: argb(c.text),
        text_muted: argb(c.text_muted),
        text_faint: argb(c.text_faint),
        danger: argb(c.danger),
        danger_muted: argb(c.danger_muted),
        warning: argb(c.warning),
        warning_muted: argb(c.warning_muted),
        success: argb(c.success),
        success_muted: argb(c.success_muted),
        input: argb(c.input),
        diff_add: argb(c.diff_add),
        diff_delete: argb(c.diff_delete),
        accent: argb(roles.primary),
        accent_strong: argb(roles.strong),
        accent_wash: argb(roles.wash),
        on_accent: argb(roles.on),
        syntax_comment: syntax("comment"),
        syntax_keyword: syntax("keyword"),
        syntax_string: syntax("string"),
        syntax_number: syntax("number"),
        syntax_type: syntax("type"),
        syntax_function: syntax("function"),
        syntax_property: syntax("property"),
        syntax_variable: syntax("variable"),
        syntax_punctuation: syntax("punctuation"),
        syntax_tag: syntax("tag"),
        syntax_attribute: syntax("attribute"),
        terminal_background: argb(variant.terminal.background),
        terminal_foreground: argb(variant.terminal.foreground),
    }
}

/// The built-in theme families, in the desktop's order.
#[uniffi::export]
pub fn theme_families() -> Vec<ThemeFamilyInfo> {
    ThemeRegistry::builtin()
        .families
        .iter()
        .map(|family| ThemeFamilyInfo {
            id: family.id.clone(),
            name: family.name.clone(),
            variants: family
                .variants
                .iter()
                .map(|variant| ThemeVariantInfo {
                    id: variant.id.clone(),
                    name: variant.name.clone(),
                    dark: variant.appearance.is_dark(),
                    colors: colors(variant, AccentSelection::ThemeDefault),
                })
                .collect(),
        })
        .collect()
}

/// The accent presets, as the desktop's Appearance settings lists them.
#[uniffi::export]
pub fn accent_presets() -> Vec<AccentPresetInfo> {
    AccentPreset::ALL
        .into_iter()
        .map(|preset| AccentPresetInfo {
            id: preset_id(preset),
            label: preset.label().to_owned(),
            light: argb(preset.color(Appearance::Light)),
            dark: argb(preset.color(Appearance::Dark)),
        })
        .collect()
}

/// A variant's colors with an accent preset applied (`None` or an unknown id:
/// the theme's own), contrast-corrected against the variant as the desktop
/// does. `None` for an unknown variant.
#[uniffi::export]
pub fn theme_colors(variant_id: String, accent: Option<String>) -> Option<ThemeColorsInfo> {
    let variant = ThemeRegistry::builtin().variant(&variant_id)?;
    let selection = accent
        .as_deref()
        .and_then(preset_named)
        .map_or(AccentSelection::ThemeDefault, AccentSelection::Preset);
    Some(colors(variant, selection))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_family_resolves_with_every_accent() {
        let families = theme_families();
        assert!(families.iter().any(|f| f.id == "zeren"));
        assert!(families.len() >= 8, "the desktop ships many families");
        for family in &families {
            assert!(!family.variants.is_empty(), "{} has variants", family.id);
            for variant in &family.variants {
                for preset in accent_presets() {
                    let colors = theme_colors(variant.id.clone(), Some(preset.id)).unwrap();
                    // Opaque, like every built-in surface.
                    assert_eq!((colors.background as u32) >> 24, 0xFF, "{}", variant.id);
                }
            }
        }
        assert_eq!(theme_colors("no-such-theme".into(), None), None);
    }

    #[test]
    fn colors_pack_like_android() {
        assert_eq!(argb("#8b7cf6".parse().unwrap()) as u32, 0xFF8B7CF6);
        assert_eq!(preset_named("orange"), Some(AccentPreset::Orange));
        assert_eq!(preset_named("nope"), None);
    }
}
