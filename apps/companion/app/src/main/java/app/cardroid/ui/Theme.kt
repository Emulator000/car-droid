// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.cardroid.R
import app.cardroid.core.brand.BrandTokens as T

// Car Droid's theme, direction "Pop Geometry".
// Every value comes from BrandTokens, generated from assets/brand: switching palettes there
// switches the app.

private val Dark = darkColorScheme(
    primary = Color(T.Dark.primary),
    onPrimary = Color(T.Dark.onPrimary),
    primaryContainer = Color(T.Dark.primaryContainer),
    onPrimaryContainer = Color(T.Dark.onPrimaryContainer),
    secondary = Color(T.Dark.secondary),
    onSecondary = Color(T.Dark.onSecondary),
    secondaryContainer = Color(T.Dark.secondaryContainer),
    onSecondaryContainer = Color(T.Dark.onSecondaryContainer),
    tertiary = Color(T.Dark.tertiary),
    onTertiary = Color(T.Dark.onTertiary),
    tertiaryContainer = Color(T.Dark.tertiaryContainer),
    onTertiaryContainer = Color(T.Dark.onTertiaryContainer),
    background = Color(T.Dark.background),
    onBackground = Color(T.Dark.onBackground),
    surface = Color(T.Dark.surface),
    onSurface = Color(T.Dark.onSurface),
    onSurfaceVariant = Color(T.Dark.onSurfaceVariant),
    surfaceContainerLowest = Color(T.Dark.surfaceContainerLowest),
    surfaceContainerLow = Color(T.Dark.surfaceContainerLow),
    surfaceContainer = Color(T.Dark.surfaceContainer),
    surfaceContainerHigh = Color(T.Dark.surfaceContainerHigh),
    surfaceContainerHighest = Color(T.Dark.surfaceContainerHighest),
    outline = Color(T.Dark.outline),
    outlineVariant = Color(T.Dark.outlineVariant),
    error = Color(T.Dark.error),
    onError = Color(T.Dark.onError),
    errorContainer = Color(T.Dark.errorContainer),
    onErrorContainer = Color(T.Dark.onErrorContainer),
    inverseSurface = Color(T.Dark.inverseSurface),
    inverseOnSurface = Color(T.Dark.inverseOnSurface),
    inversePrimary = Color(T.Dark.inversePrimary),
)

private val Light = lightColorScheme(
    primary = Color(T.Light.primary),
    onPrimary = Color(T.Light.onPrimary),
    primaryContainer = Color(T.Light.primaryContainer),
    onPrimaryContainer = Color(T.Light.onPrimaryContainer),
    secondary = Color(T.Light.secondary),
    onSecondary = Color(T.Light.onSecondary),
    secondaryContainer = Color(T.Light.secondaryContainer),
    onSecondaryContainer = Color(T.Light.onSecondaryContainer),
    tertiary = Color(T.Light.tertiary),
    onTertiary = Color(T.Light.onTertiary),
    tertiaryContainer = Color(T.Light.tertiaryContainer),
    onTertiaryContainer = Color(T.Light.onTertiaryContainer),
    background = Color(T.Light.background),
    onBackground = Color(T.Light.onBackground),
    surface = Color(T.Light.surface),
    onSurface = Color(T.Light.onSurface),
    onSurfaceVariant = Color(T.Light.onSurfaceVariant),
    surfaceContainerLowest = Color(T.Light.surfaceContainerLowest),
    surfaceContainerLow = Color(T.Light.surfaceContainerLow),
    surfaceContainer = Color(T.Light.surfaceContainer),
    surfaceContainerHigh = Color(T.Light.surfaceContainerHigh),
    surfaceContainerHighest = Color(T.Light.surfaceContainerHighest),
    outline = Color(T.Light.outline),
    outlineVariant = Color(T.Light.outlineVariant),
    error = Color(T.Light.error),
    onError = Color(T.Light.onError),
    errorContainer = Color(T.Light.errorContainer),
    onErrorContainer = Color(T.Light.onErrorContainer),
    inverseSurface = Color(T.Light.inverseSurface),
    inverseOnSurface = Color(T.Light.inverseOnSurface),
    inversePrimary = Color(T.Light.inversePrimary),
)

/** The brand's own colours beside Material's roles: the field, the shapes, ink and paper. */
@Immutable
class BrandColors(
    val field: Color,
    val onField: Color,
    val onFieldVariant: Color,
    val shape1: Color,
    val shape2: Color,
    val ink: Color,
    val paper: Color,
    val disabled: Color,
)

private val DarkBrand = BrandColors(
    field = Color(T.Dark.field),
    onField = Color(T.Dark.onField),
    onFieldVariant = Color(T.Dark.onFieldVariant),
    shape1 = Color(T.Dark.shape1),
    shape2 = Color(T.Dark.shape2),
    ink = Color(T.Palette.ink),
    paper = Color(T.Palette.paper),
    disabled = Color(T.Dark.disabled),
)

private val LightBrand = BrandColors(
    field = Color(T.Light.field),
    onField = Color(T.Light.onField),
    onFieldVariant = Color(T.Light.onFieldVariant),
    shape1 = Color(T.Light.shape1),
    shape2 = Color(T.Light.shape2),
    ink = Color(T.Palette.ink),
    paper = Color(T.Palette.paper),
    disabled = Color(T.Light.disabled),
)

/** The brand's colours of the current scheme. */
val LocalBrand = staticCompositionLocalOf { DarkBrand }

/** Unbounded (headlines, titles, the wordmark) and Instrument Sans (text), SIL OFL 1.1. */
object CarDroidFonts {
    val display = FontFamily(
        Font(R.font.unbounded_medium, FontWeight.Medium),
        Font(R.font.unbounded_bold, FontWeight.Bold),
        Font(R.font.unbounded_extrabold, FontWeight.ExtraBold),
    )
    val text = FontFamily(
        Font(R.font.instrumentsans_regular, FontWeight.Normal),
        Font(R.font.instrumentsans_medium, FontWeight.Medium),
        Font(R.font.instrumentsans_semibold, FontWeight.SemiBold),
    )
}

private fun style(s: T.Style, size: Float = s.size, line: Float = s.lineHeight) = TextStyle(
    fontFamily = if (s.family == "display") CarDroidFonts.display else CarDroidFonts.text,
    fontWeight = FontWeight(s.weight),
    fontSize = size.sp,
    lineHeight = line.sp,
    letterSpacing = s.letterSpacing.sp,
)

private val Type = Typography(
    displayLarge = style(T.Type.display),
    displayMedium = style(T.Type.display, 40f, 46f),
    displaySmall = style(T.Type.display, 34f, 40f),
    headlineLarge = style(T.Type.headline, 32f, 38f),
    headlineMedium = style(T.Type.headline),
    headlineSmall = style(T.Type.headline, 24f, 30f),
    titleLarge = style(T.Type.headline, 20f, 26f),
    titleMedium = style(T.Type.title, 17f, 24f),
    titleSmall = style(T.Type.title, 14f, 20f),
    bodyLarge = style(T.Type.body),
    bodyMedium = style(T.Type.body, 14f, 20f),
    bodySmall = style(T.Type.body, 12f, 16f),
    labelLarge = style(T.Type.label),
    labelMedium = style(T.Type.label, 12f, 16f),
    labelSmall = style(T.Type.label, 11f, 16f),
)

/** The overline: small display type above a section. */
val Overline: TextStyle get() = style(T.Type.overline)

private val BrandShapes = Shapes(
    extraSmall = RoundedCornerShape(T.Radius.sm.dp),
    small = RoundedCornerShape(T.Radius.md.dp),
    medium = RoundedCornerShape(T.Radius.lg.dp),
    large = RoundedCornerShape(T.Radius.xl.dp),
    extraLarge = RoundedCornerShape(28.dp),
)

/** The app's theme: Car Droid's tokens, following the phone's dark mode. */
@Composable
fun CarDroidTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalBrand provides if (dark) DarkBrand else LightBrand) {
        MaterialTheme(
            colorScheme = if (dark) Dark else Light,
            typography = Type,
            shapes = BrandShapes,
            content = content,
        )
    }
}
