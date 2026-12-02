// SPDX-License-Identifier: GPL-3.0-or-later
// Generated from assets/brand/tokens.json and palettes.json by
// `cargo run -p cardroid-brand --example kotlin`: do not edit by hand.
package app.cardroid.core.brand

/**
 * Car Droid's design tokens as plain values, resolved for the active palette: colours ARGB,
 * sizes in dp (type in sp), durations in ms.
 */
@Suppress("MemberVisibilityCanBePrivate")
object BrandTokens {
    object Palette {
        const val id = "cobalt-ice"
        const val name = "Cobalt & Ice"
        const val field = 0xFF2B2F38L
        const val ink = 0xFF17191EL
        const val paper = 0xFFF5F5F2L
        const val accent1 = 0xFF3F7BFFL
        const val accent2 = 0xFFAFCBFFL
    }

    object Dark {
        const val primary = 0xFFAFCBFFL
        const val onPrimary = 0xFF17191EL
        const val primaryContainer = 0xFF3F7BFFL
        const val onPrimaryContainer = 0xFFF5F5F2L
        const val secondary = 0xFFB8BABAL
        const val onSecondary = 0xFF17191EL
        const val secondaryContainer = 0xFF2B2F38L
        const val onSecondaryContainer = 0xFFF5F5F2L
        const val tertiary = 0xFFAFCBFFL
        const val onTertiary = 0xFF17191EL
        const val tertiaryContainer = 0xFFAFCBFFL
        const val onTertiaryContainer = 0xFF17191EL
        const val background = 0xFF17191EL
        const val onBackground = 0xFFF5F5F2L
        const val surface = 0xFF17191EL
        const val onSurface = 0xFFF5F5F2L
        const val onSurfaceVariant = 0xFFB2B3B2L
        const val surfaceContainerLowest = 0xFF101215L
        const val surfaceContainerLow = 0xFF202226L
        const val surfaceContainer = 0xFF27282DL
        const val surfaceContainerHigh = 0xFF2F3135L
        const val surfaceContainerHighest = 0xFF383A3EL
        const val outline = 0xFF656668L
        const val outlineVariant = 0xFF3B3C40L
        const val error = 0xFFFFB4ABL
        const val onError = 0xFF690005L
        const val errorContainer = 0xFF93000AL
        const val onErrorContainer = 0xFFFFDAD6L
        const val inverseSurface = 0xFFF5F5F2L
        const val inverseOnSurface = 0xFF17191EL
        const val inversePrimary = 0xFF3F7BFFL
        const val field = 0xFF22252CL
        const val onField = 0xFFF5F5F2L
        const val onFieldVariant = 0xFFBCBEBEL
        const val shape1 = 0xFF3F7BFFL
        const val shape2 = 0xFFAFCBFFL
        const val disabled = 0xFF5A5B5EL
    }

    object Light {
        const val primary = 0xFF3F7BFFL
        const val onPrimary = 0xFFFFFFFFL
        const val primaryContainer = 0xFFAFCBFFL
        const val onPrimaryContainer = 0xFF17191EL
        const val secondary = 0xFF2B2F38L
        const val onSecondary = 0xFFF5F5F2L
        const val secondaryContainer = 0xFFDDDDDCL
        const val onSecondaryContainer = 0xFF17191EL
        const val tertiary = 0xFF3F7BFFL
        const val onTertiary = 0xFFFFFFFFL
        const val tertiaryContainer = 0xFFAFCBFFL
        const val onTertiaryContainer = 0xFF17191EL
        const val background = 0xFFF5F5F2L
        const val onBackground = 0xFF17191EL
        const val surface = 0xFFF5F5F2L
        const val onSurface = 0xFF17191EL
        const val onSurfaceVariant = 0xFF5A5B5EL
        const val surfaceContainerLowest = 0xFFFFFFFFL
        const val surfaceContainerLow = 0xFFEEEEECL
        const val surfaceContainer = 0xFFE8E8E5L
        const val surfaceContainerHigh = 0xFFE1E1DFL
        const val surfaceContainerHighest = 0xFFDADBD9L
        const val outline = 0xFF919293L
        const val outlineVariant = 0xFFD4D4D2L
        const val error = 0xFFBA1A1AL
        const val onError = 0xFFFFFFFFL
        const val errorContainer = 0xFFFFDAD6L
        const val onErrorContainer = 0xFF410002L
        const val inverseSurface = 0xFF17191EL
        const val inverseOnSurface = 0xFFF5F5F2L
        const val inversePrimary = 0xFFAFCBFFL
        const val field = 0xFF2B2F38L
        const val onField = 0xFFF5F5F2L
        const val onFieldVariant = 0xFFBCBEBEL
        const val shape1 = 0xFF3F7BFFL
        const val shape2 = 0xFFAFCBFFL
        const val disabled = 0xFFA7A8A8L
    }

    object Radius {
        const val sm = 6f
        const val md = 12f
        const val lg = 16f
        const val xl = 24f
        const val full = 9999f
    }

    object Space {
        const val s1 = 4f
        const val s2 = 8f
        const val s3 = 12f
        const val s4 = 16f
        const val s6 = 24f
        const val s8 = 32f
        const val s12 = 48f
        const val s16 = 64f
    }

    object Mark {
        /** The monogram's C and D as SVG path data on a 100-unit grid. */
        const val c = "M48 18H38A32 32 0 0 0 38 82H48V70H38A20 20 0 0 1 38 30H48Z"
        const val d = "M54 18H62A32 32 0 0 1 62 82H54Z"
    }

    object Duration {
        const val short = 150
        const val medium = 250
        const val long = 400
    }

    /** A type role: family (display or text), weight, size, line height and letter spacing in sp. */
    class Style(
        val family: String,
        val weight: Int,
        val size: Float,
        val lineHeight: Float,
        val letterSpacing: Float,
    )

    object Type {
        val display = Style("display", 800, 48f, 52f, -0.5f)
        val headline = Style("display", 700, 28f, 34f, -0.25f)
        val title = Style("text", 600, 20f, 26f, 0f)
        val body = Style("text", 400, 16f, 24f, 0f)
        val label = Style("text", 600, 14f, 20f, 0.1f)
        val overline = Style("display", 500, 12f, 16f, 0.4f)
    }
}
