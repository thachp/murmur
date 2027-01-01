package io.github.thachp.murmur

import android.app.Activity
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.EmojiPeople
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.LocalHospital
import androidx.compose.material.icons.filled.PanTool
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The whole screen in one color with one big word, for people close by who can't hear us. Nothing is sent. */
private enum class Signal(val word: String, val icon: ImageVector, val fill: Color, /** Readable from far away, also for people who can't tell the colors apart. */ val ink: Color) {
    HELP("HELP", Icons.Filled.PanTool, Color(0xFFD90416), Color.White), HURT("HURT", Icons.Filled.LocalHospital, Color(0xFFFFB300), Color.Black),
    OK("I'M OK", Icons.Filled.Check, Color(0xFF12C95B), Color.Black), HERE("I'M HERE", Icons.Filled.EmojiPeople, Color(0xFF1560E8), Color.White),
    /** Light, to be far from the red one. */
    LOVE("LOVE", Icons.Filled.Favorite, Color(0xFFFF8AC4), Color.Black)
}

@Composable
fun Signals(close: () -> Unit) {
    var on by remember { mutableStateOf<Signal?>(null) }
    val s = on
    if (s != null) Full({ on = null }) { Lit(s) { on = null } }
    else Over("Signal", close, leave = "Close") {
        Column(Modifier.fillMaxSize().padding(16.dp), Arrangement.spacedBy(10.dp)) {
            Say("Lights up your whole screen so people close by can see you. Nothing is sent, and it doesn't call for help.", 15, Quiet, modifier = Modifier.padding(bottom = 6.dp))
            for (c in Signal.entries) Row(Modifier.weight(1f).fillMaxWidth().clip(RoundedCornerShape(18.dp)).background(c.fill).clickable(role = Role.Button) { on = c }.padding(horizontal = 20.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                Icon(c.icon, null, Modifier.size(40.dp), c.ink)
                Text(c.word, color = c.ink, fontSize = 32.sp, fontWeight = FontWeight.Black)
            }
        }
    }
}

@Composable
private fun Lit(s: Signal, stop: () -> Unit) {
    BackHandler(onBack = stop)
    val view = LocalView.current
    val window = (LocalContext.current as? Activity)?.window
    // As big as fits, whatever text size the phone is set to.
    val big = with(LocalDensity.current) { 110.dp.toSp() }
    DisposableEffect(Unit) {
        // For this window only, so the phone's own brightness comes back by itself.
        fun bright(b: Float) { window?.let { w -> w.attributes = w.attributes.apply { screenBrightness = b } } }
        bright(1f); view.keepScreenOn = true
        onDispose { bright(-1f); view.keepScreenOn = false }
    }
    // Slow and never fully dark: fast flashing can set off a seizure. Stands still if the phone has animations off.
    val dim by rememberInfiniteTransition(label = "signal").animateFloat(0f, 0.3f, infiniteRepeatable(tween(1200, easing = LinearEasing), RepeatMode.Reverse), label = "dim")
    // Past its own edges, to also fill what's behind the clock and the buttons of the phone.
    Box(Modifier.fillMaxSize().drawBehind { val (from, all) = Offset(-size.width, -size.height) to size * 3f; drawRect(s.fill, from, all); drawRect(Color.Black, from, all, alpha = dim) }.clickable(onClickLabel = "Stop", role = Role.Button, onClick = stop)) {
        Column(Modifier.align(Alignment.Center), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
            Icon(s.icon, null, Modifier.size(150.dp), s.ink)
            Text(s.word.replace(" ", "\n"), color = s.ink, fontSize = big, lineHeight = big, fontWeight = FontWeight.Black, textAlign = TextAlign.Center)
        }
        Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 24.dp)) { Say("Tap to stop", 17, s.ink, bold = true) }
    }
}
