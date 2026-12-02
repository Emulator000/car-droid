// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.safety

import android.content.Context
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.edit
import app.cardroid.ui.BrandField
import app.cardroid.ui.LocalBrand
import app.cardroid.ui.Wordmark

/** The safety terms, shown once before first use and kept readable in Settings. */
object Safety {
    const val TITLE = "For passengers only. Drive safe."

    val TERMS = listOf(
        "This app is for passengers and for use while parked. Never watch video or use apps on the car screen while driving.",
        "Car Droid pauses its picture while the car moves unless passenger use was allowed on purpose (the key's passenger mode, or your yes to passenger use in Car Droid inside Android Auto); allow it only for passengers.",
        "You use the app at your own risk. Its authors accept no responsibility for any use while driving or in any other unsafe or harmful condition, nor for any damage that follows.",
        "Obey the traffic laws where you drive; they come first.",
    )

    private const val PREFS = "safety"
    private const val ACCEPTED = "accepted-v1"

    fun accepted(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(ACCEPTED, false)

    fun accept(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putBoolean(ACCEPTED, true) }
    }
}

/** A term with the brand's half-disc as its marker. */
@Composable
private fun Term(text: String, marker: Color, color: Color) {
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Canvas(Modifier.padding(top = 5.dp).size(width = 8.dp, height = 14.dp)) {
            drawArc(marker, -90f, 180f, true, topLeft = Offset(-size.width, 0f), size = androidx.compose.ui.geometry.Size(size.width * 2, size.height))
        }
        Text(text, style = MaterialTheme.typography.bodyLarge, color = color)
    }
}

/** The terms, as a list (Settings' card). */
@Composable
fun SafetyText() {
    val brand = LocalBrand.current
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for (t in Safety.TERMS) Term(t, brand.shape1, MaterialTheme.colorScheme.onSurface)
    }
}

/**
 * After the terms, once, and whenever the user asks to change the answer: may passengers watch
 * while the car moves (Car Droid inside Android Auto, where no key of ours holds a passenger
 * setting)? A question of its own, never folded into the terms, so passenger use is always a
 * deliberate yes (AGENTS.md rule 6). [onAnswer] gets the answer.
 */
@Composable
fun PassengerQuestion(visible: Boolean, onAnswer: (Boolean) -> Unit) {
    if (!visible) return
    Dialog(
        onDismissRequest = {},
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        val brand = LocalBrand.current
        BrandField(Modifier.fillMaxSize(), shapeScale = 1.4f) {
            Column(
                Modifier.fillMaxSize().safeDrawingPadding().verticalScroll(rememberScrollState()).padding(horizontal = 28.dp, vertical = 24.dp),
                verticalArrangement = Arrangement.spacedBy(18.dp),
            ) {
                Wordmark(markSize = 32.dp)
                Spacer(Modifier.height(48.dp))
                Text("Passengers watching while the car moves?", style = MaterialTheme.typography.displaySmall, color = brand.onField)
                Term("Passengers may watch while the car moves; the driver must not.", brand.shape2, brand.onField)
                Term(
                    "With your yes, Car Droid inside Android Auto keeps showing its picture while the car moves. Without it, the picture pauses as soon as the car moves; the sound keeps playing.",
                    brand.shape2,
                    brand.onField,
                )
                Term("You can change this answer at any time in Settings.", brand.shape2, brand.onField)
                Spacer(Modifier.weight(1f).height(24.dp))
                Button(
                    onClick = { onAnswer(true) },
                    colors = ButtonDefaults.buttonColors(containerColor = brand.shape2, contentColor = brand.ink),
                    modifier = Modifier.fillMaxWidth().height(56.dp),
                ) {
                    Text("Allow for passengers", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                }
                androidx.compose.material3.OutlinedButton(
                    onClick = { onAnswer(false) },
                    modifier = Modifier.fillMaxWidth().height(56.dp),
                ) {
                    Text("Not now", style = MaterialTheme.typography.titleMedium, color = brand.onField)
                }
            }
        }
    }
}

/**
 * Before first use, and whenever [visible]: the terms on a full screen of the brand's field,
 * accepted once with one button; the app cannot be used without. [onAccept] runs when they are
 * accepted.
 */
@Composable
fun SafetyGate(visible: Boolean, onAccept: () -> Unit) {
    val context = LocalContext.current
    if (!visible) return
    Dialog(
        onDismissRequest = { if (Safety.accepted(context)) onAccept() },
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        val brand = LocalBrand.current
        BrandField(Modifier.fillMaxSize(), shapeScale = 1.4f) {
            Column(
                Modifier.fillMaxSize().safeDrawingPadding().verticalScroll(rememberScrollState()).padding(horizontal = 28.dp, vertical = 24.dp),
                verticalArrangement = Arrangement.spacedBy(18.dp),
            ) {
                Wordmark(markSize = 32.dp)
                Spacer(Modifier.height(48.dp))
                Column {
                    Text("For passengers only.", style = MaterialTheme.typography.displaySmall, color = brand.onField)
                    Text("Drive safe.", style = MaterialTheme.typography.displaySmall, color = brand.shape2)
                }
                Spacer(Modifier.height(8.dp))
                for (t in Safety.TERMS) Term(t, brand.shape2, brand.onField)
                Spacer(Modifier.weight(1f).height(24.dp))
                Button(
                    onClick = {
                        Safety.accept(context)
                        onAccept()
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = brand.shape2, contentColor = brand.ink),
                    modifier = Modifier.fillMaxWidth().height(56.dp),
                ) {
                    Text("I understand and accept", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}
