package io.github.thachp.murmur

import android.Manifest
import android.view.HapticFeedbackConstants
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.*
import uniffi.murmur_phone.*

private val words: List<String> = listOf("Barely in reach", "Far", "Getting close", "Close", "Right here")
private val warmth: List<Color> = listOf(Sky, Sky, Amber, Coral, Coral)

@Composable
fun Middle(text: String, size: Int, color: Color = Paper, bold: Boolean = false) =
    Text(text, Modifier.fillMaxWidth(), color = color, fontSize = size.sp, lineHeight = (size * 1.3).sp, fontWeight = if (bold) FontWeight.Bold else null, textAlign = TextAlign.Center)

/** Looking for someone who said yes: an arrow while they're further away, then by how strong their phone comes in. */
@Composable
fun Finding() {
    val m = Model
    fun stop() { m.go { act { it.stopFinding() } } }
    Full({ stop() }) {
        Guiding()
        val who: Seeking? = m.now.seeking
        if (who != null) {
            val began = remember { System.currentTimeMillis() / 1000 }
            // What they wrote since, such as where they are.
            val said: String? = m.now.chat.lastOrNull { !it.mine && it.only != null && it.from == who.name && it.at.toLong() >= began - 5 }?.text
            val n: Int? = who.level?.toInt()?.coerceIn(0, 4)
            // Close by, Bluetooth knows better.
            val way = if (who.agreed && (n ?: 0) < 3) course(who.place, who.off.toDouble()) else null
            val old = maxOf(0L, System.currentTimeMillis() / 1000 - who.placed.toLong()) / 60
            val around = who.place != null && m.here != null
            // Felt without looking: once for each step closer.
            val view = LocalView.current
            var was by remember { mutableStateOf<Int?>(null) }
            LaunchedEffect(n) {
                val w = was
                if (n != null && w != null && n > w) view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                was = n
            }
            Column(Modifier.fillMaxSize().padding(24.dp), Arrangement.spacedBy(18.dp), Alignment.CenterHorizontally) {
                Spacer(Modifier.weight(1f))
                if (!who.agreed) {
                    CircularProgressIndicator(Modifier.size(56.dp), Sky)
                    Middle("Asking ${who.name}", 32, bold = true)
                    Middle("They have to say yes first.", 17, Quiet)
                } else if (way != null) {
                    val color by animateColorAsState(if (n != null) warmth[n] else Sky)
                    Box(contentAlignment = Alignment.Center) {
                        for (i in 0..4) Box(Modifier.size((290 - i * 52).dp).background(color.copy(alpha = if (i <= (n ?: -1)) 0.28f else 0.05f), CircleShape))
                        val a = way.angle
                        if (a != null) Arrow(a, Paper) else Text("🚶", fontSize = 48.sp)
                    }
                    Column { Middle(who.name, 20, Sky, bold = true); Middle(way.far, 32, bold = true) }
                    Middle(if (old > 0) "That's where ${who.name} was $old min ago." else way.said, 20, Quiet)
                    Middle("It can be off, most of all indoors.", 15, Quiet)
                } else if (n != null) {
                    val color by animateColorAsState(warmth[n])
                    Box(contentAlignment = Alignment.Center) {
                        for (i in 0..4) Box(Modifier.size((290 - i * 52).dp).background(color.copy(alpha = if (i <= n) 0.28f else 0.05f), CircleShape))
                        Text(if (who.trend > 0) "🔥" else if (who.trend < 0) "❄️" else "🚶", fontSize = 40.sp)
                    }
                    Middle(words[n], 32, bold = true)
                    Middle(if (n == 4) "Look around for ${who.name}." else if (who.trend > 0) "Warmer" else if (who.trend < 0) "Colder" else "Keep walking", 20, Quiet)
                } else {
                    Middle(if (around) "Close by" else "No signal yet", 32, bold = true)
                    Middle(if (around) "${who.name} should be right around here." else "${who.name} said yes, but is too far for Bluetooth. Walk around. Walls and metal shelves block it.", 17, Quiet)
                }
                if (said != null) Box(Modifier.fillMaxWidth().background(Panel, RoundedCornerShape(14.dp)).padding(16.dp)) { Middle("${who.name}: $said", 17, bold = true) }
                Spacer(Modifier.weight(1f))
                Big(if (!who.agreed) "Cancel" else if (n == null) "Stop looking" else "Found them") { stop() }
            }
        }
    }
}

/** Someone looks for us. Above every screen, as it waits for an answer. */
@Composable
fun LookedFor(who: Sought) {
    val m = Model
    val c = LocalContext.current
    // So their arrow has something to point at. They still see how close we are without it.
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { if (c.may(Manifest.permission.ACCESS_FINE_LOCATION)) Where.watch(c) }
    fun answer(yes: Boolean) { m.go { act { it.letFind(who.code, yes) } } }
    fun tell(text: String) { m.go { if (act { it.chat(text, who.code, null) } != null) say("Sent to ${who.name}.") } }
    Column(Modifier.fillMaxWidth().background(Panel).padding(16.dp), Arrangement.spacedBy(10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Say(if (who.agreed) "${who.name} is finding you" else "${who.name} is looking for you", 18, Paper, bold = true, modifier = Modifier.weight(1f))
            if (who.agreed) Link("Stop") { answer(false) }
        }
        if (who.agreed) Say("Keep Crowdhum open, so their arrow stays right.", 15, Quiet)
        if (who.agreed) Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
            for (r in listOf("I'm staying here", "At the checkout", "At the entrance", "Coming to you")) Small(r) { tell(r) }
        } else {
            Say("If you say yes, they see where you are and how close, for 20 minutes at most.", 15, Quiet)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Small("Let them find me") { if (!c.may(Manifest.permission.ACCESS_FINE_LOCATION)) ask.launch(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)); answer(true) }; Link("Not now") { answer(false) } }
        }
    }
}
