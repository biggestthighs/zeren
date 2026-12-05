package sh.zeron.android.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import uniffi.zeren_core.CoreClient
import uniffi.zeren_core.DeviceAccountInfo
import uniffi.zeren_core.UsageWindowInfo
import uniffi.zeren_core.agentLoginRules
import kotlin.coroutines.cancellation.CancellationException

/**
 * Every computer's agent logins with their plan limits (Settings → Usage &
 * limits, and the new-session hint). Read from each computer on demand and
 * kept for a minute, so pages opened one after another don't each ask again.
 */
class UsageStore(private val scope: CoroutineScope, private val client: () -> CoreClient?) {
    /** Logins by computer id, as last read. */
    var accounts by mutableStateOf<Map<String, List<DeviceAccountInfo>>>(emptyMap()); private set
    var errors by mutableStateOf<Map<String, String>>(emptyMap()); private set
    var loading by mutableStateOf(false); private set
    private val readAt = HashMap<String, Long>()
    private val reportsUsage = HashMap<String, Boolean>()

    /** One window of one login: what a limit line shows. */
    data class Limit(val deviceId: String, val harness: String, val account: DeviceAccountInfo, val window: UsageWindowInfo)

    suspend fun refresh(deviceIds: Collection<String>, force: Boolean = false) {
        val c = client() ?: return
        val due = deviceIds.filter { force || System.currentTimeMillis() - (readAt[it] ?: 0L) > FRESH_MS }
        if (due.isEmpty()) return
        loading = true
        try {
            for (id in due) {
                try {
                    // Read now: the plain list serves only what the computer last cached.
                    val list = c.deviceAgentUsage(id)
                    accounts = accounts + (id to list)
                    errors = errors - id
                    readAt[id] = System.currentTimeMillis()
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    errors = errors + (id to CloudStore.message(e))
                }
            }
        } finally {
            loading = false
        }
    }

    fun refreshLater(deviceIds: Collection<String>, force: Boolean = false) {
        scope.launch { refresh(deviceIds, force) }
    }

    /** Whether Zeren can read [harness]'s plan usage at all. */
    fun reportsUsage(harness: String): Boolean =
        reportsUsage.getOrPut(harness) { runCatching { agentLoginRules(harness).reportsUsage }.getOrDefault(false) }

    /** Every limit window (on [deviceId], or anywhere). */
    fun limits(deviceId: String? = null): List<Limit> = accounts
        .filterKeys { deviceId == null || it == deviceId }
        .flatMap { (id, logins) ->
            logins.filter { reportsUsage(it.harness) }.flatMap { a -> a.usage.map { Limit(id, a.harness, a, it) } }
        }

    /** The in-use login's window nearest its limit, for [harness] on [deviceId] (each `null`: any). */
    fun tightest(deviceId: String? = null, harness: String? = null): Limit? =
        limits(deviceId)
            .filter { it.account.active && (harness == null || it.harness == harness) }
            .maxByOrNull { it.window.usedFraction }

    fun reset() {
        accounts = emptyMap()
        errors = emptyMap()
        readAt.clear()
    }

    private companion object {
        const val FRESH_MS = 60_000L
    }
}
