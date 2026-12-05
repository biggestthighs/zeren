package sh.zeron.android.design

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import uniffi.zeren_core.AccentPresetInfo
import uniffi.zeren_core.ThemeColorsInfo
import uniffi.zeren_core.ThemeFamilyInfo
import uniffi.zeren_core.ThemeVariantInfo
import uniffi.zeren_core.accentPresets
import uniffi.zeren_core.themeColors
import uniffi.zeren_core.themeFamilies
import kotlin.math.abs

/**
 * The desktop's built-in themes (crates/theme) on the phone: the same
 * families, variants and accent presets, read from the core once.
 */
object Themes {
    const val DEFAULT = "zeren"

    val families: List<ThemeFamilyInfo> by lazy { runCatching { themeFamilies() }.getOrDefault(emptyList()) }
    val accents: List<AccentPresetInfo> by lazy { runCatching { accentPresets() }.getOrDefault(emptyList()) }
    private val withAccent = HashMap<String, ThemeColorsInfo?>()

    fun family(id: String): ThemeFamilyInfo? = families.firstOrNull { it.id == id }

    /** The family's variant for [dark], else its only one (Dracula is dark only). */
    fun variant(family: String, dark: Boolean): ThemeVariantInfo? {
        val f = family(family) ?: return null
        return f.variants.firstOrNull { it.dark == dark } ?: f.variants.firstOrNull()
    }

    /** Light only, dark only, or both. */
    fun appearances(family: ThemeFamilyInfo): String? = when {
        family.variants.all { it.dark } -> "Dark only"
        family.variants.none { it.dark } -> "Light only"
        else -> null
    }

    /** [family]'s colors for [dark] with an accent preset applied (`null`: the theme's own). */
    fun colors(family: String, dark: Boolean, accent: String?): ThemeColorsInfo? {
        val v = variant(family, dark) ?: return null
        if (accent == null) return v.colors
        return synchronized(withAccent) {
            withAccent.getOrPut("${v.id}/$accent") { runCatching { themeColors(v.id, accent) }.getOrNull() }
        }
    }
}

/**
 * The resolved theme colors when a theme other than Zeren is in use (the
 * transcript and a few tones read them); `null` keeps Zeren's own neutrals.
 */
val LocalThemeColors = staticCompositionLocalOf<ThemeColorsInfo?> { null }

private fun c(argb: Int) = Color(argb)

/** Visibly apart (a card on its page, say). */
private fun differs(a: Color, b: Color) = abs(a.luminance() - b.luminance()) > 0.008f

/**
 * A desktop theme as a Material scheme. Pages sit on the theme's chrome with
 * cards a step apart, as Zeren Light and Zeren Dark do: light themes put
 * white-ish cards on the shell, dark themes lift cards off the background.
 */
fun schemeFrom(t: ThemeColorsInfo, dark: Boolean): ColorScheme {
    val bg = c(t.background)
    val shell = c(t.shell)
    val raised = c(t.raised)
    val card = c(t.card)
    val text = c(t.text)
    val muted = c(t.textMuted)
    val faint = c(t.textFaint)
    val accent = c(t.accent)
    val danger = c(t.danger)
    val success = c(t.success)
    return if (dark) {
        val cards = if (differs(card, bg)) card else lerp(bg, raised, 0.22f)
        darkColorScheme(
            primary = accent,
            onPrimary = c(t.onAccent),
            primaryContainer = c(t.accentWash).compositeOver(bg),
            onPrimaryContainer = text,
            inversePrimary = c(t.accentStrong),
            secondary = muted,
            onSecondary = bg,
            secondaryContainer = lerp(bg, raised, 0.55f),
            onSecondaryContainer = text,
            tertiary = success,
            onTertiary = bg,
            tertiaryContainer = c(t.successMuted).compositeOver(bg),
            onTertiaryContainer = text,
            background = bg,
            onBackground = text,
            surface = bg,
            onSurface = text,
            surfaceVariant = lerp(bg, raised, 0.6f),
            onSurfaceVariant = muted,
            surfaceTint = accent,
            surfaceBright = lerp(bg, raised, 0.75f),
            surfaceDim = shell,
            surfaceContainerLowest = lerp(bg, Color.Black, 0.35f),
            surfaceContainerLow = lerp(bg, cards, 0.5f),
            surfaceContainer = cards,
            surfaceContainerHigh = lerp(cards, raised, 0.35f),
            surfaceContainerHighest = lerp(cards, raised, 0.6f),
            outline = faint,
            outlineVariant = c(t.border),
            error = danger,
            onError = bg,
            errorContainer = c(t.dangerMuted).compositeOver(bg),
            onErrorContainer = text,
            inverseSurface = text,
            inverseOnSurface = bg,
            scrim = Color.Black,
        )
    } else {
        // A theme whose chrome and cards match still needs cards to read as cards.
        val page = if (differs(shell, card)) shell else lerp(card, text, 0.035f)
        lightColorScheme(
            primary = accent,
            onPrimary = c(t.onAccent),
            primaryContainer = c(t.accentWash).compositeOver(card),
            onPrimaryContainer = text,
            inversePrimary = c(t.accentStrong),
            secondary = muted,
            onSecondary = card,
            secondaryContainer = raised,
            onSecondaryContainer = text,
            tertiary = success,
            onTertiary = Color.White,
            tertiaryContainer = c(t.successMuted).compositeOver(card),
            onTertiaryContainer = text,
            background = page,
            onBackground = text,
            surface = page,
            onSurface = text,
            surfaceVariant = raised,
            onSurfaceVariant = muted,
            surfaceTint = accent,
            surfaceBright = card,
            surfaceDim = lerp(page, text, 0.06f),
            surfaceContainerLowest = card,
            surfaceContainerLow = lerp(card, page, 0.5f),
            surfaceContainer = raised,
            surfaceContainerHigh = lerp(raised, text, 0.04f),
            surfaceContainerHighest = lerp(raised, text, 0.08f),
            outline = faint,
            outlineVariant = c(t.border),
            error = danger,
            onError = Color.White,
            errorContainer = c(t.dangerMuted).compositeOver(card),
            onErrorContainer = text,
            inverseSurface = text,
            inverseOnSurface = card,
            scrim = Color.Black,
        )
    }
}

/** Zeren's own scheme with another accent (its neutrals stay hand-tuned). */
fun ColorScheme.withAccent(t: ThemeColorsInfo): ColorScheme {
    val accent = c(t.accent)
    return copy(
        primary = accent,
        onPrimary = c(t.onAccent),
        primaryContainer = c(t.accentWash).compositeOver(surfaceContainerLowest),
        onPrimaryContainer = onSurface,
        inversePrimary = c(t.accentStrong),
        surfaceTint = accent,
    )
}
