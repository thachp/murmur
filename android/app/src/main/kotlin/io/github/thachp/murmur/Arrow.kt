package io.github.thachp.murmur

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.DirectionsCar
import androidx.compose.material.icons.filled.Navigation
import androidx.compose.material.icons.filled.Place
import androidx.compose.material3.Icon
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.murmur_phone.Place
import uniffi.murmur_phone.bearing

/** Points at a place, whichever way the phone is held. `angle`: 0 is straight ahead. */
@Composable
fun Arrow(angle: Double, color: Color) {
    val turn = remember { Animatable(angle.toFloat()) }
    LaunchedEffect(angle) {
        // Never the long way around.
        val d = (((angle - turn.value) % 360 + 540) % 360 - 180).toFloat()
        turn.animateTo(turn.value + d, tween(250))
    }
    Icon(Icons.Filled.Navigation, null, Modifier.size(130.dp).rotate(turn.value), color)
}

/** How to get somewhere, from where we are. `angle`: null without a compass. */
class Course(private val meters: Double, private val compass: String, val angle: Double?) {
    /** As exact as a phone can tell. */
    val far get() = if (meters < 995) "${Math.round(meters / 10) * 10} m away" else "${"%.1f".format(meters / 1000)} km away"
    val said get() = if (angle == null) "It's to the $compass." else "Walk the way the arrow points."
}
/** Null if it's so close that an arrow would only mislead. */
fun course(to: Place?, off: Double = 0.0): Course? {
    val here = Model.here ?: return null
    val b = bearing(to ?: return null, here.latitude, here.longitude) ?: return null
    if (b.meters <= maxOf(20.0, off, if (here.hasAccuracy()) here.accuracy.toDouble() else 0.0)) return null
    return Course(b.meters, listOf("north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west")[((b.degrees + 22.5) / 45).toInt() % 8], Where.heading?.let { b.degrees - it })
}
/** Where we are and which way we look, exactly, for as long as this is on the screen. */
@Composable
fun Guiding(on: Boolean = true) {
    val c = LocalContext.current
    DisposableEffect(on) {
        if (on) Where.guide(c, 1)
        onDispose { if (on) Where.guide(c, -1) }
    }
}

/** The way back to the car. */
@Composable
fun ToCar(close: () -> Unit) = Full(close) {
    Guiding()
    val p = Model.now.parked
    val way = course(p?.place)
    var image by remember { mutableStateOf<Bitmap?>(null) }
    var large by remember { mutableStateOf(false) }
    var leaving by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        val b = if (p?.photo == true) Model.parkedPhoto() else null
        image = withContext(Dispatchers.Default) { b?.let { BitmapFactory.decodeByteArray(it, 0, it.size) } }
    }
    LaunchedEffect(p == null, Model.highRisk) { if (p == null || Model.highRisk) close() }
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize().padding(24.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
            Spacer(Modifier.weight(1f))
            Box(Modifier.height(190.dp), Alignment.Center) { val a = way?.angle; if (a != null) Arrow(a, Sky) else Icon(Icons.Filled.DirectionsCar, null, Modifier.size(90.dp), Sky) }
            if (way != null) { Middle(way.far, 32, bold = true); Middle(way.said, 20, Quiet) }
            else {
                Middle(if (p?.place == null) "Your car" else if (Model.here == null) "Finding where you are" else "It's right around here", 32, bold = true)
                if (p?.place == null) Middle("Its place on the map wasn't saved.", 17, Quiet)
                else if (Model.here == null) Middle("If this takes long, check that location is on for Crowdhum.", 17, Quiet)
            }
            if (!p?.note.isNullOrEmpty()) Box(Modifier.fillMaxWidth().background(Panel, RoundedCornerShape(14.dp)).padding(16.dp)) { Middle(p!!.note, 20, bold = true) }
            image?.let { Image(it.asImageBitmap(), "Photo of where you parked", Modifier.fillMaxWidth().height(150.dp).clip(RoundedCornerShape(14.dp)).clickable(role = Role.Button) { large = true }, contentScale = ContentScale.Crop) }
            Spacer(Modifier.weight(1f))
            Big("Found it") { leaving = true }
        }
        Box(Modifier.align(Alignment.TopEnd).padding(16.dp).size(48.dp).clip(CircleShape).background(Raised).clickable(role = Role.Button, onClick = close).semantics { contentDescription = "Close" }, Alignment.Center) { Icon(Icons.Filled.Close, null, tint = Paper) }
    }
    val i = image
    if (large && i != null) Large(i) { large = false }
    if (leaving) Ask("Erase this parking spot?", "Erase it" to { Model.go { act { it.unpark() } } }) { leaving = false }
}

/** The way to where someone said to meet. */
@Composable
fun ToSpot(place: Place, close: () -> Unit) = Full(close) {
    Guiding()
    val way = course(place)
    LaunchedEffect(Model.highRisk, Model.now.locked) { if (Model.highRisk || Model.now.locked) close() }
    Column(Modifier.fillMaxSize().padding(24.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
        Spacer(Modifier.weight(1f))
        Box(Modifier.height(190.dp), Alignment.Center) { val a = way?.angle; if (a != null) Arrow(a, Sky) else Icon(Icons.Filled.Place, null, Modifier.size(90.dp), Sky) }
        if (way != null) { Middle(way.far, 32, bold = true); Middle(way.said, 20, Quiet) }
        else {
            Middle(if (Model.here == null) "Finding where you are" else "It's right around here", 32, bold = true)
            if (Model.here == null) Middle("If this takes long, check that location is on for Crowdhum.", 17, Quiet)
        }
        Spacer(Modifier.weight(1f))
        Big("Done", tap = close)
    }
}

/** Whom to look for. */
@Composable
fun FindWho(close: () -> Unit) = Over("Find someone", close) {
    Column(Modifier.verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(8.dp)) {
        for (p in Model.now.contacts) Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Panel).clickable(p.reachable || p.elsewhere != null, role = Role.Button) { close(); Model.go { act { it.find(p.code) } } }.padding(12.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Who(p)
            Say(p.name, 17, if (p.reachable || p.elsewhere != null) Paper else Quiet, bold = true, modifier = Modifier.weight(1f))
            if (!p.reachable) Say(Model.away(p), 15, Quiet)
        }
        Say("They have to say yes each time.", 15, Quiet)
    }
}
