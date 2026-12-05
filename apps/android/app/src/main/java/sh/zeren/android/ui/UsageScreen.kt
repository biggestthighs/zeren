package sh.zeron.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import sh.zeron.android.core.AppModel
import sh.zeron.android.core.CloudStore
import sh.zeron.android.core.UsageStore
import sh.zeron.android.design.ZIcons
import uniffi.zeren_core.DeviceAccountInfo
import uniffi.zeren_core.UsageWindowInfo
import uniffi.zeren_core.agentLoginRules
import uniffi.zeren_core.harnessLabel
import kotlin.math.roundToInt

/**
 * Usage & limits: every agent's plan limits on every computer (and Cloud)
 * on one page — how much of each window is used and when it resets, with
 * the one nearest its limit on top. Tapping an agent opens its accounts to
 * switch. Re-read every minute while open, since limits move as agents work.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun UsageScreen(model: AppModel, onBack: () -> Unit, onOpenAccounts: (AccountsTarget) -> Unit) {
    val workspace by model.workspace.collectAsState()
    val computers = workspace?.devices.orEmpty().filter { it.isExecutionHost }
    val online = computers.filter { it.online }.map { it.id }
    val usage = model.usage
    val cloud = model.cloud
    val scope = rememberCoroutineScope()
    var refreshing by remember { mutableStateOf(false) }

    LaunchedEffect(online) {
        usage.refresh(online)
        while (true) {
            delay(60_000)
            usage.refresh(online, force = true)
        }
    }
    LaunchedEffect(model.cloudOffered) { if (model.cloudOffered) cloud.refreshAccounts() }

    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = {
            refreshing = true
            scope.launch {
                usage.refresh(online, force = true)
                if (model.cloudOffered) cloud.refreshAccounts()
                refreshing = false
            }
        },
        modifier = Modifier.fillMaxSize(),
    ) {
        CloudPage("Usage & limits", "How much of each plan your agents have used, and when it resets", onBack) {
            usage.tightest()?.let { top ->
                item("nearest") { NearestLimit(top, computers.firstOrNull { it.id == top.deviceId }?.name.takeIf { computers.size > 1 }) }
            }
            for (computer in computers) {
                val logins = usage.accounts[computer.id]
                val byAgent = logins.orEmpty().groupBy { it.harness }.toList()
                    .sortedByDescending { (_, list) -> list.filter { it.active }.flatMap { it.usage }.maxOfOrNull { it.usedFraction } ?: -1f }
                cloudSection(
                    computer.name,
                    footer = if (logins != null && !computer.online) "${computer.name} is offline — showing what it last reported." else null,
                    key = "device-${computer.id}",
                ) {
                    val error = usage.errors[computer.id]
                    when {
                        logins == null && !computer.online ->
                            CloudRow(0, 1, "Offline", "Open Zeren on ${computer.name} to see its limits.", leading = { IconTile(ZIcons.Offline) })
                        logins == null && error != null ->
                            CloudRow(0, 1, "Couldn't read limits", error, leading = { IconTile(ZIcons.Warning) })
                        logins == null ->
                            CloudRow(0, 1, "Loading…", leading = { LoadingIndicator(Modifier.size(32.dp)) })
                        byAgent.isEmpty() ->
                            CloudRow(0, 1, "No accounts yet", "Sign in to an agent on ${computer.name} and its limits show here.", leading = { IconTile(ZIcons.Bot) })
                        else -> byAgent.forEachIndexed { i, (harness, list) ->
                            AgentUsageCard(i, byAgent.size, harness, list, usage) {
                                onOpenAccounts(AccountsTarget.Device(computer.id, computer.name, harness, agentName(harness)))
                            }
                        }
                    }
                }
            }
            if (model.cloudOffered) {
                cloudSection("Cloud", key = "cloud") {
                    val agents = CloudStore.agents.filter { cloud.accounts[it.login].orEmpty().isNotEmpty() }
                    if (agents.isEmpty()) {
                        CloudRow(0, 1, "No Cloud accounts", "Sign in to Claude Code or Codex on Cloud (Settings → Providers).", leading = { IconTile(ZIcons.Cloud) })
                    }
                    agents.forEachIndexed { i, agent ->
                        val rows = cloud.accounts[agent.login].orEmpty().map { a ->
                            val key = "${agent.login}:${a.slot}"
                            UsageRow(
                                title = a.email ?: a.displayName ?: "${agent.name} account",
                                active = a.active,
                                windows = cloud.usage[key]?.windows.orEmpty(),
                                note = if (a.needsReconnect) "Sign in again" else cloud.usageErrors[key],
                            )
                        }
                        UsageCard(i, agents.size, agent.harness, agent.name, rows, reportsUsage = true) { onOpenAccounts(AccountsTarget.Cloud(agent)) }
                    }
                }
            }
            if (computers.isEmpty() && !model.cloudOffered) {
                cloudSection("Agents", key = "none") {
                    CloudRow(0, 1, "No computers yet", "Install Zeren on a computer and its agents' limits show here.", leading = { IconTile(ZIcons.Monitor) })
                }
            }
        }
    }
}

/** One login on a card: its name, whether it's in use, and its windows. */
private data class UsageRow(val title: String, val active: Boolean, val windows: List<UsageWindowInfo>, val note: String?)

fun agentName(harness: String): String =
    runCatching { agentLoginRules(harness).name }.getOrNull()?.ifEmpty { null } ?: runCatching { harnessLabel(harness) }.getOrDefault(harness)

@Composable
private fun AgentUsageCard(index: Int, count: Int, harness: String, logins: List<DeviceAccountInfo>, usage: UsageStore, onClick: () -> Unit) {
    val rows = logins.sortedByDescending { it.active }.map { a ->
        UsageRow(deviceAccountTitle(a), a.active, a.usage, a.usageError)
    }
    UsageCard(index, count, harness, agentName(harness), rows, usage.reportsUsage(harness), onClick)
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun UsageCard(index: Int, count: Int, harness: String, name: String, rows: List<UsageRow>, reportsUsage: Boolean, onClick: () -> Unit) {
    val inUse = rows.firstOrNull { it.active } ?: rows.firstOrNull()
    Surface(onClick = onClick, shape = segmentedShapes(index, count).shape, color = cardColor()) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                AgentTile(harness)
                Spacer(Modifier.width(14.dp))
                Column(Modifier.weight(1f)) {
                    Text(name, style = MaterialTheme.typography.titleMedium)
                    val detail = when {
                        rows.size > 1 -> "${rows.size} accounts"
                        else -> inUse?.title
                    }
                    detail?.let {
                        Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                    }
                }
                Chevron()
            }
            for (row in rows) {
                Spacer(Modifier.height(14.dp))
                if (rows.size > 1) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(row.title, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.MiddleEllipsis, modifier = Modifier.weight(1f, fill = false))
                        if (row.active) {
                            Spacer(Modifier.width(8.dp))
                            InUseBadge()
                        }
                    }
                    Spacer(Modifier.height(10.dp))
                }
                when {
                    row.windows.isNotEmpty() -> Column(verticalArrangement = Arrangement.spacedBy(12.dp)) { row.windows.forEach { UsageBar(it) } }
                    row.note != null -> Text(row.note, style = MaterialTheme.typography.bodySmall, color = Color(0xFFD97706))
                    !reportsUsage -> Text("$name doesn't report its limits.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    else -> Text("No limits reported yet.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}

/** The tone of a window this full: the accent, then amber, then the error red. */
@Composable
fun limitTone(used: Float): Color = when {
    used >= 0.9f -> MaterialTheme.colorScheme.error
    used >= 0.7f -> Color(0xFFD97706)
    else -> MaterialTheme.colorScheme.primary
}

/** "Session · 42% used · resets 4:10 PM". */
fun limitLine(window: UsageWindowInfo): String =
    listOfNotNull(
        "${window.label} ${(window.usedFraction.coerceIn(0f, 1f) * 100).roundToInt()}%",
        window.resetsAtMs?.let { "resets ${resetLabel(it)}" },
    ).joinToString(" · ")

/** On top: the in-use window nearest its limit, large. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun NearestLimit(limit: UsageStore.Limit, computer: String?) {
    val used = limit.window.usedFraction.coerceIn(0f, 1f)
    val tone = limitTone(used)
    Surface(
        shape = RoundedCornerShape(32.dp),
        color = MaterialTheme.colorScheme.primaryContainer,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        Column(Modifier.padding(20.dp)) {
            Text(
                "Nearest its limit",
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.75f),
            )
            Spacer(Modifier.height(10.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                AgentTile(limit.harness, size = 44.dp)
                Spacer(Modifier.width(14.dp))
                Column(Modifier.weight(1f)) {
                    Text(
                        "${agentName(limit.harness)} · ${limit.window.label}",
                        style = MaterialTheme.typography.titleMediumEmphasized,
                        color = MaterialTheme.colorScheme.onPrimaryContainer,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        listOfNotNull(deviceAccountTitle(limit.account), computer).joinToString(" · "),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f),
                        maxLines = 1,
                        overflow = TextOverflow.MiddleEllipsis,
                    )
                }
                Text(
                    "${(used * 100).roundToInt()}%",
                    style = MaterialTheme.typography.headlineMediumEmphasized,
                    color = MaterialTheme.colorScheme.onPrimaryContainer,
                )
            }
            Spacer(Modifier.height(14.dp))
            LinearWavyProgressIndicator(
                progress = { used },
                color = tone,
                trackColor = tone.copy(alpha = 0.2f),
                modifier = Modifier.fillMaxWidth(),
            )
            limit.window.resetsAtMs?.let {
                Spacer(Modifier.height(8.dp))
                Text(
                    "Resets ${resetLabel(it)}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.75f),
                )
            }
        }
    }
}
