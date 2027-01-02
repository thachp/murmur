package io.github.thachp.murmur

import androidx.compose.animation.animateContentSize
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.material.icons.filled.MyLocation
import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.location.Location
import android.hardware.GeomagneticField
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.location.LocationListener
import android.location.LocationManager
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.DirectionsWalk
import androidx.compose.material.icons.automirrored.filled.HelpOutline
import androidx.compose.material.icons.filled.LocationOn
import androidx.compose.material.icons.filled.Verified
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.DirectionsCar
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.outlined.Circle
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import androidx.compose.ui.zIndex
import uniffi.murmur_phone.*
import kotlin.math.abs

/** Where this phone is. Worked out by the phone itself. Only sent to someone you let find you, by `Tabs`. */
@SuppressLint("MissingPermission")
object Where {
    private var from: LocationManager? = null
    /** Which way the phone points: 0 is north, 90 east. Only known while guiding. */
    var heading by mutableStateOf<Double?>(null)
        private set
    /** How many screens need to know exactly, or let someone else know. */
    private var guiding = 0
    private val compass = object : SensorEventListener {
        private val turn = FloatArray(9)
        private val way = FloatArray(3)
        override fun onSensorChanged(e: SensorEvent) {
            SensorManager.getRotationMatrixFromVector(turn, e.values.copyOf(minOf(4, e.values.size)))
            SensorManager.getOrientation(turn, way)
            // A compass points at magnetic north, which is a little beside the real one.
            val beside = Model.here?.let { GeomagneticField(it.latitude.toFloat(), it.longitude.toFloat(), it.altitude.toFloat(), System.currentTimeMillis()).declination } ?: 0f
            val d = (Math.toDegrees(way[0].toDouble()) + beside + 360) % 360
            val h = heading
            if (h == null || abs((d - h + 540) % 360 - 180) >= 3) heading = d
        }
        override fun onAccuracyChanged(s: Sensor?, a: Int) {}
    }
    fun guide(c: Context, by: Int) {
        val was = guiding
        guiding += by
        // Costs more battery, so only while someone is walking toward something.
        if ((was > 0) != (guiding > 0) && Model.onScreen) { stop(); watch(c) }
    }
    private val heard = object : LocationListener {
        override fun onLocationChanged(l: Location) { Model.here = l }
        // Missing in older versions of Android, which then crash.
        override fun onProviderEnabled(p: String) {}
        override fun onProviderDisabled(p: String) {}
        @Deprecated("Before Android 10") override fun onStatusChanged(p: String?, s: Int, e: Bundle?) {}
    }
    fun watch(c: Context) {
        if (Main.demo != null) { heading = 20.0; return }
        if (guiding > 0) c.getSystemService(SensorManager::class.java)?.let { m -> m.getDefaultSensor(Sensor.TYPE_ROTATION_VECTOR)?.let { m.registerListener(compass, it, SensorManager.SENSOR_DELAY_UI) }; turning = m }
        if (!c.may(Manifest.permission.ACCESS_FINE_LOCATION)) return
        val m = c.getSystemService(LocationManager::class.java) ?: return
        from = m
        val all = m.getProviders(true).filter { it != LocationManager.PASSIVE_PROVIDER }
        if (Model.here == null) Model.here = all.mapNotNull { runCatching { m.getLastKnownLocation(it) }.getOrNull() }.filter { System.currentTimeMillis() - it.time < 120_000 }.maxByOrNull { it.time }
        for (p in if ("fused" in all) listOf("fused") else all) runCatching { m.requestLocationUpdates(p, if (guiding > 0) 1000 else 5000, if (guiding > 0) 3f else 20f, heard) }
    }
    private var turning: SensorManager? = null
    fun stop() { from?.removeUpdates(heard); turning?.unregisterListener(compass); heading = null }
    fun away(s: Square) = Model.here?.let { away(s, it.latitude, it.longitude) }
}

data class Spot(val east: Int = 0, val north: Int = 0)

@Composable
fun Around(warn: (Spot) -> Unit) {
    // The square that was tapped.
    var chosen by remember { mutableStateOf<Spot?>(null) }
    Walked { now, was -> chosen = chosen?.from(now, was) }
    val now = Model.now
    val here = Model.here
    val under = if (now.near == 0u) "Nobody connected yet" else "${now.near} connected nearby"
    val car = if (Model.highRisk) null else now.parked?.place
    // The square that was held, when there's more than one thing to do there.
    var held by remember { mutableStateOf<Spot?>(null) }
    var sharing by remember { mutableStateOf<Spot?>(null) }
    val hold = { s: Spot -> Model.mapHeld(); chosen = s; if (Model.social) held = s else warn(s) }
    held?.let { s -> Ask("What's there?", "Send a warning" to { warn(s) }, "Share something nice" to { sharing = s }, ink = Sky) { held = null } }
    sharing?.let { Share(it) { sharing = null } }
    val told = chosen?.let { (if (it == Spot()) "Where you are" else words(it) + " of you") + if (Model.heldMap) "" else if (Model.social) ". Hold it to warn or share" else ". Hold it to warn" }
    val on = here?.let(Streets::here)
    if (here != null && on != null) Whole(here, on.first, on.second, under, told, chosen, car, hold) { chosen = it }
    // Without streets, or without knowing where we are.
    else Column {
        Header("Map", under)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(16.dp).padding(bottom = 20.dp), Arrangement.spacedBy(10.dp)) {
            if (here != null) {
                Grid7(marks(), chosen, hold, car?.let { Spot(square(it.lon) - square(here.longitude), square(it.lat) - square(here.latitude)) }) { chosen = it }
                Row(verticalAlignment = Alignment.CenterVertically) { Say(told ?: if (Model.social) "Hold a square to warn or share" else "Hold a square to warn about it", 14, Quiet, modifier = Modifier.weight(1f)); if (Streets.areas.isNotEmpty()) MapOptions(here, null) }
                SaveStreets(here)
            } else Place()
            if (now.alerts.isEmpty()) Say("No warnings", color = Quiet)
            now.alerts.forEach { a -> key(a.id) { AlertRow(a) } }
            Model.pins.forEach { p -> key(p.id) { PinCard(p) } }
            if (!Model.highRisk) ParkedCard()
        }
    }
}
/** The streets all over the screen, with everything else on top. */
@Composable
private fun Whole(here: Location, area: Area, nearEdge: Boolean, under: String, told: String?, chosen: Spot?, car: uniffi.murmur_phone.Place?, hold: (Spot) -> Unit, pick: (Spot?) -> Unit) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val most = maxHeight / 2
    var center by remember { mutableIntStateOf(0) }
    // Whether all warnings show, rather than one.
    var spread by remember { mutableStateOf(false) }
    // Behind the clock too, unless there's a bar above us.
    val clock = WindowInsets.statusBars.getTop(LocalDensity.current)
    var top by remember { mutableIntStateOf(0) }
    val up = if (top in 1..clock) top else 0
    val past = Modifier.layout { m, c -> val p = m.measure(c.copy(minHeight = c.minHeight + up, maxHeight = c.maxHeight + up)); layout(p.width, p.height - up) { p.place(0, -up) } }
    val marks = marks()
    val pins = Model.pins.mapNotNull { p -> Where.away(p.square)?.let { Spot(it.east, it.north) to p } }.groupBy({ it.first }, { it.second })
    // Whether all pins show.
    var pinned by remember { mutableStateOf(false) }
    Box(Modifier.fillMaxSize().onGloballyPositioned { top = it.positionInRoot().y.toInt() }.then(past)) { StreetMap(area, here, marks, chosen, null, hold, car, pins, center, pick) }
    Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // Dark behind it, so it reads on any street.
        Box { Box(Modifier.matchParentSize().then(past).background(Brush.verticalGradient(listOf(Ink, Ink.copy(alpha = 0.92f), Ink.copy(alpha = 0.8f), Color.Transparent)))); Box(Modifier.padding(bottom = 20.dp)) { Header("Map", under) } }
        Column(Modifier.padding(end = 12.dp), Arrangement.spacedBy(8.dp)) { Round(Icons.Filled.MyLocation, "Back to where you are") { center++ }; MapOptions(here, area, round = true) }
    }
    val all = Model.now.alerts
    val parked = !Model.highRisk && Model.now.parked != null
    // The warning on the square that was tapped, or else the first one. The others are a tap away.
    // A tap on a pin shows what's there, and nothing else.
    val nice = if (pinned) Model.pins else chosen?.let(pins::get) ?: listOf()
    val first = chosen?.let(marks::get) ?: if (nice.isEmpty()) all.firstOrNull() else null
    // A new warning never waits behind pins.
    var had by remember { mutableIntStateOf(all.size) }
    LaunchedEffect(all.size) { if (all.size > had) { pinned = false; if (chosen in pins) pick(null) }; had = all.size }
    val how = if (Model.social) "Hold the map to warn or share" else "Hold the map to warn"
    val more = all.size > 1 || all.isNotEmpty() && parked
    // Clear of the + button.
    Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(horizontal = 12.dp).padding(bottom = 26.dp), Arrangement.spacedBy(8.dp)) {
        if (all.isNotEmpty() && told != null) Pill(told)
        Row(verticalAlignment = Alignment.Bottom) {
            Row(Modifier.weight(1f), Arrangement.spacedBy(8.dp)) {
                val n = Model.pins.size
                if (n > 0) Pill(if (pinned) "Hide pins" else if (n == 1) "1 pin" else "$n pins") { pinned = !pinned; spread = false }
                if (pinned) {} else if (all.isEmpty() && told != null) Pill(told)
                else if (more) Pill(if (spread) "Show less" else if (all.size > 1) "All ${all.size} warnings" else "Your car") { spread = !spread }
                else if (told == null && !Model.heldMap) Pill(how)
            }
            Credit(Modifier.padding(start = 8.dp))
        }
        Column(Modifier.heightIn(max = most).animateContentSize().verticalScroll(rememberScrollState()), Arrangement.spacedBy(10.dp)) {
            val edge = nearEdge && Streets.notNow != area.id
            if (Streets.progress != null || edge) Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(Panel).border(1.dp, Edge, RoundedCornerShape(16.dp)).padding(horizontal = 14.dp)) { if (Streets.progress != null) SaveStreets(here) else SaveStreets(here, area) }
            nice.forEach { p -> key(p.id) { PinCard(p) } }
            (if (pinned) listOf() else if (spread && more) all else listOfNotNull(first)).forEach { a -> key(a.id) { AlertRow(a) } }
            // A place only you need, and it says a lot about you.
            if (parked && !pinned && (spread || all.isEmpty() && nice.isEmpty())) ParkedCard()
        }
    }
}
@Composable
private fun Pill(text: String, tap: (() -> Unit)? = null) = Box(Modifier.clip(CircleShape).background(Ink.copy(alpha = 0.85f)).then(if (tap != null) Modifier.clickable(role = Role.Button, onClick = tap) else Modifier).padding(horizontal = 12.dp, vertical = 8.dp)) { Say(text, 14, bold = true) }
private fun square(v: Double) = kotlin.math.floor(v * 1000).toInt()
private fun marks(): Map<Spot, Alert> {
    val m = mutableMapOf<Spot, Alert>()
    for (a in Model.now.alerts) a.square?.let(Where::away)?.let { m.putIfAbsent(Spot(it.east, it.north), a) }
    return m
}

/** Asks for the location, or says why there is none. */
@Composable
private fun Place() {
    val c = LocalContext.current
    var asked by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { asked = true; Model.checked(); Where.watch(c) }
    val may = remember(Model.permissions, asked) { c.may(Manifest.permission.ACCESS_FINE_LOCATION) }
    val off = remember(Model.permissions, asked) { c.getSystemService(LocationManager::class.java)?.isLocationEnabled2() == false }
    Column(Modifier.padding(vertical = 8.dp), Arrangement.spacedBy(12.dp)) {
        Say(if (off) "Location is off on this phone" else if (may) "Finding where you are..." else if (asked) "Location is off for Crowdhum" else "Where are you?", 18, bold = true)
        Say(if (off || asked && !may) "Turn it on in Settings to see and send warnings." else "Shows how far away a danger is. Other people only get your place with a warning, as a 100 meter square." + (if (Model.savesMaps) " The street map saves itself, so the map server sees your internet address and which 20 km area you're in." else ""), color = Quiet)
        if (off) Small("Open Settings") { c.startActivity(Intent(Settings.ACTION_LOCATION_SOURCE_SETTINGS)) }
        else if (!may && asked) Small("Open Settings") { c.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", c.packageName, null))) }
        else if (!may) Small("Use my location") { ask.launch(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)) }
    }
}
@Suppress("DEPRECATION")
fun LocationManager.isLocationEnabled2() = if (android.os.Build.VERSION.SDK_INT >= 28) isLocationEnabled else isProviderEnabled(LocationManager.GPS_PROVIDER) || isProviderEnabled(LocationManager.NETWORK_PROVIDER)

/** A warning, on the map screen and in the chat. */
@Composable
fun AlertRow(a: Alert, tap: (() -> Unit)? = null) = BoxWithConstraints(Modifier.fillMaxWidth()) {
    val wide = maxWidth
    val clear = { Model.go { act { it.clear(a.id) } } }
    // Swiped left, there's a button to take it off this phone. Let go halfway, it goes to the nearer side.
    val side = rememberScrollState()
    LaunchedEffect(side) { snapshotFlow { side.isScrollInProgress }.collect { if (!it) side.animateScrollTo(if (side.value > side.maxValue / 2) side.maxValue else 0) } }
    Row(Modifier.horizontalScroll(side).height(IntrinsicSize.Min).semantics { customActions = listOf(CustomAccessibilityAction("Clear") { clear(); true }) }, Arrangement.spacedBy(8.dp)) {
        AlertCard(a, Modifier.width(wide), tap)
        Box(Modifier.fillMaxHeight().clip(RoundedCornerShape(14.dp)).background(Coral).clickable(role = Role.Button) { clear() }.padding(horizontal = 22.dp), Alignment.Center) { Say("Clear", 17, OnCoral, bold = true) }
    }
}
@Composable
private fun AlertCard(a: Alert, modifier: Modifier, tap: (() -> Unit)?) {
    val d = a.danger
    val ink = if (a.sure) OnAmber else Paper
    val fill = d?.fill ?: Amber
    val shape = RoundedCornerShape(16.dp)
    // Our own call for help: nobody has to tell us whether it's true.
    val own = d == Danger.HELP && a.from.isEmpty() && !a.sure
    Row(modifier.clip(shape).background(if (a.sure) fill else Panel).then(if (a.sure) Modifier else if (d == Danger.HELP) Modifier.border(2.dp, Amber, shape) else Modifier.padding(1.dp).dashed(Edge, 16.dp)).then(if (tap != null) Modifier.clickable(onClick = tap) else Modifier).padding(14.dp), Arrangement.spacedBy(12.dp)) {
        // Dark on a confirmed one, which is bright all over.
        Box(Modifier.size(46.dp).background(if (a.sure) OnAmber else fill.copy(alpha = 0.16f), CircleShape), Alignment.Center) { Icon(d?.icon ?: Icons.AutoMirrored.Filled.DirectionsWalk, null, Modifier.size(24.dp), fill) }
        Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Say(if (d == null) "Go: ${a.text}" else if (d == Danger.HELP) if (a.from.isEmpty()) "You asked for help" else "Someone needs help" else d.title, 17, ink, bold = true, modifier = Modifier.weight(1f))
                Say(ago(a.at), 14, if (a.sure) OnAmber else Quiet, bold = true, modifier = Modifier.padding(start = 8.dp))
                if (a.from.isNotEmpty()) AlertMore(a)
            }
            if (d != null && !own) Marked(Icons.Filled.LocationOn, a.square?.let(Where::away)?.words?.let { if (it == "here") "Right here" else it } ?: "Place unknown", ink)
            if (!own) Marked(if (a.sure) Icons.Filled.Verified else Icons.AutoMirrored.Filled.HelpOutline, if (a.sure) "Confirmed" else if (d == Danger.HELP) "Unconfirmed, so be careful" else "Unconfirmed, may be false", if (a.sure) OnAmber else fill)
            val under = if (own) "This doesn't call emergency services." else if (!a.sure) "From ${sender(a.from)}" else if (d == null) "" else a.text
            if (under.isNotEmpty()) Say(under, 15, if (a.sure) OnAmber else Quiet)
            // Under the text, so that gets the full width. Always in sight, as it's what confirms a warning.
            if (!a.sure && !a.backed) Box(Modifier.padding(top = 6.dp)) { Small("I see it") { Model.go { act { it.back(a.id) } } } }
        }
    }
}
/** What else can be done with someone else's. */
@Composable
private fun AlertMore(a: Alert) {
    var more by remember { mutableStateOf(false) }
    var report by remember { mutableStateOf<Report?>(null) }
    val hide = { Model.go { act { it.hideWarning(a.id) } } }
    report?.let { Reporting(it) { report = null } }
    // Larger to the touch than it looks.
    Box(Modifier.size(32.dp, 24.dp).wrapContentSize(Alignment.CenterStart, unbounded = true)) {
        Box(Modifier.size(44.dp).clip(CircleShape).clickable(role = Role.Button) { more = true }.semantics { contentDescription = "More about this" }, Alignment.Center) { Icon(Icons.Filled.MoreHoriz, null, tint = if (a.sure) OnAmber else Quiet) }
        DropdownMenu(more, { more = false }, containerColor = Raised) {
            DropdownMenuItem({ Say("Hide this warning", 16, bold = true) }, { more = false; hide() })
            if (!Model.highRisk) DropdownMenuItem({ Say("Report", 16, Coral, bold = true) }, {
                more = false
                val what = if (a.danger == null) "Go: ${a.text}" else if (a.danger == Danger.HELP) "Someone needs help" else a.danger!!.title
                report = Report("warning", a.from, "$what, ${if (a.sure) "confirmed" else "unconfirmed"}${if (a.text.isEmpty() || a.danger == null) "" else ": ${a.text}"}", a.at, if (isStranger(a.from)) ({ hide() }) else null)
            })
        }
    }
}
@Composable
private fun Marked(icon: androidx.compose.ui.graphics.vector.ImageVector, text: String, ink: androidx.compose.ui.graphics.Color) = Row(verticalAlignment = Alignment.CenterVertically) { Icon(icon, null, Modifier.size(16.dp), ink); Say(text, 15, ink, bold = true, modifier = Modifier.padding(start = 5.dp)) }

/** You in the middle, three squares each way. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Grid7(marks: Map<Spot, Alert>, picked: Spot?, hold: ((Spot) -> Unit)?, car: Spot? = null, tap: ((Spot) -> Unit)?) = Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
    // Marked squares on top, so their pulse isn't covered by the next ones.
    for (row in 0..6) Row(Modifier.zIndex(if ((0..6).any { Spot(it - 3, 3 - row) in marks }) 1f else 0f), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        for (col in 0..6) {
            val s = Spot(col - 3, 3 - row)
            val a = marks[s]
            val d = a?.danger
            val sure = a?.sure == true
            val shape = RoundedCornerShape(6.dp)
            Box(Modifier.weight(1f).aspectRatio(1f).zIndex(if (a != null) 1f else 0f)) {
            Box(Modifier.fillMaxSize().clip(shape).background(if (sure) d?.fill ?: Amber else Raised)
                .then(if (a != null && !sure) Modifier.padding(1.dp).dashed(Quiet, 6.dp) else Modifier).then(if (picked == s) Modifier.border(3.dp, Sky, shape) else Modifier)
                .combinedClickable(enabled = tap != null, onLongClickLabel = if (hold != null) "Warn about it" else null, onLongClick = hold?.let { h -> { h(s) } }, onClick = { tap?.invoke(s) }).semantics { selected = picked == s; contentDescription = (d?.let { "${it.title}, ${if (sure) "confirmed" else "unconfirmed"}, " } ?: "") + words(s) }, Alignment.Center) {
                if (d != null) Icon(d.icon, null, tint = if (sure) OnAmber else Quiet)
                else if (s == car) Icon(Icons.Filled.DirectionsCar, "Your car", tint = if (s == Spot()) Sky else Paper)
                else if (s == Spot()) Column(horizontalAlignment = Alignment.CenterHorizontally) { Box(Modifier.size(12.dp).background(Sky, CircleShape)); Say("You", 11, Sky, bold = true, lines = 1) }
            }
            if (a != null) Pulse(a, Modifier.matchParentSize())
            }
        }
    }
}
fun words(s: Spot): String {
    if (s == Spot()) return "where you are"
    fun part(n: Int, plus: String, minus: String) = if (n == 0) null else "${abs(n)} ${if (abs(n) == 1) "square" else "squares"} ${if (n > 0) plus else minus}"
    return listOfNotNull(part(s.north, "north", "south"), part(s.east, "east", "west")).joinToString(", ")
}

/** The same place, seen from the square we've since walked to. */
fun Spot.from(now: Spot, was: Spot) = Spot(east - now.east + was.east, north - now.north + was.north)
/** Tells when we've walked to another square. Squares are numbered from the equator and Greenwich. */
@Composable
fun Walked(tell: (now: Spot, was: Spot) -> Unit) {
    val now = Model.here?.let { Spot(kotlin.math.floor(it.longitude * 1000).toInt(), kotlin.math.floor(it.latitude * 1000).toInt()) }
    var was by remember { mutableStateOf(now) }
    LaunchedEffect(now) {
        val w = was
        if (now != null && w != null && now != w) tell(now, w)
        if (now != null) was = now
    }
}

/** What's open over the other screens, the newest last. */
val overs = mutableStateListOf<Above>()
class Above(val close: () -> Unit, val content: @Composable () -> Unit)

/**
 * Fills the app until it's closed. Root draws it in the app's own window: a Dialog gets a
 * window of its own, which Android 15 places partly under the phone's navigation bar.
 */
@Composable
fun Full(close: () -> Unit, content: @Composable () -> Unit) {
    val back by rememberUpdatedState(close)
    val inside by rememberUpdatedState(content)
    DisposableEffect(Unit) {
        val a = Above({ back() }) { inside() }
        overs.add(a)
        onDispose { overs.remove(a) }
    }
}

/** A screen of its own over the others, with a way back. */
@Composable
fun Over(title: String, close: () -> Unit, action: @Composable () -> Unit = {}, leave: String = "Cancel", content: @Composable ColumnScope.() -> Unit) = Full(close) {
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) { Link(leave, tap = close); Box(Modifier.weight(1f), Alignment.Center) { Say(title, 17, Paper, bold = true, lines = 1) }; Box(Modifier.widthIn(min = 72.dp), Alignment.CenterEnd) { action() } }
        content()
    }
}

@Composable
fun Warn(first: Spot, close: () -> Unit) {
    var spot by remember { mutableStateOf(first) }
    var danger by remember { mutableStateOf<Danger?>(null) }
    // Picked by hand, if at all.
    var chosen by remember { mutableStateOf<Boolean?>(null) }
    // Anyone near can help, so at a party that's who hears it. Where a stranger may be a danger, that's for you to pick.
    val everyone = chosen ?: (danger == Danger.HELP && !Model.highRisk)
    // Help is needed where you are, whatever square was picked on the map.
    val place = if (danger == Danger.HELP) Spot() else spot
    var looking by remember { mutableStateOf(false) }
    var note by remember { mutableStateOf("") }
    // A square we picked stays where it is when we walk on. "Where you are" comes along.
    Walked { now, was -> if (spot != Spot()) spot = spot.from(now, was) }
    Over("Send a warning", close) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(12.dp)) {
            GoesTo()
            Say("What do you see?", 18, bold = true)
            for (row in (if (Model.highRisk) dangers else everydayDangers).chunked(3)) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (d in row) {
                    val on = danger == d
                    Column(Modifier.weight(1f).heightIn(min = 76.dp).clip(RoundedCornerShape(12.dp)).background(if (on) d.fill else Raised).clickable { danger = d }.semantics { selected = on }.padding(6.dp), Arrangement.Center, Alignment.CenterHorizontally) {
                        val ink = if (on) OnAmber else if (d == Danger.SAFE) Mint else Paper
                        Icon(d.icon, null, Modifier.size(28.dp), ink); Spacer(Modifier.height(4.dp)); Say(d.title, 13, ink, bold = true, lines = 1)
                    }
                }
            }
            if (danger == Danger.HELP) Say("Only nearby phones with Crowdhum get this. It doesn't call emergency services.", 15, Amber)
            if (Model.here == null) Place()
            Spacer(Modifier.height(4.dp))
            // Picked on the map just before. To look at, not to change: that's done on the map itself.
            Say("Where?", 18, bold = true)
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Panel).padding(vertical = 4.dp)) {
                val here = Model.here
                Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(start = 14.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Say(if (place == Spot()) "Where you are" else words(place) + " of you", 16, bold = true, modifier = Modifier.weight(1f))
                    if (here != null) Link(if (looking) "Hide map" else "Show map") { looking = !looking }
                }
                if (looking && here != null) Box(Modifier.padding(horizontal = 8.dp).padding(bottom = 4.dp)) {
                    val on = Streets.here(here)
                    if (on != null) StreetMap(on.first, here, mapOf(), place, 260, null) {} else Grid7(mapOf(), place, null, tap = null)
                }
            }
            Say("Who can read it?", 18, bold = true, modifier = Modifier.padding(top = 8.dp))
            Pick("People you've met", "Then people they know, if they back it", !everyone) { chosen = false }
            Pick("Everyone nearby", "Strangers too, without your name", everyone) { chosen = true }
            Field(note, "Add a detail (shown once confirmed)", one = false) { note = it }
        }
        Box(Modifier.padding(16.dp)) {
            Big(if (danger == Danger.HELP) "Ask for help" else "Send warning", on = danger != null && Model.here != null) {
                val h = Model.here; val d = danger
                val at = h?.let { squareAt(it.latitude, it.longitude, place.east, place.north) }
                if (d != null && at != null) Model.go { if (act { it.warn(d, at, note, everyone) } != null) close() }
            }
        }
    }
}
@Composable
private fun Pick(title: String, under: String, on: Boolean, tap: () -> Unit) = Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Panel).clickable(onClick = tap).semantics { selected = on }.padding(14.dp), verticalAlignment = Alignment.CenterVertically) {
    Column(Modifier.weight(1f)) { Say(title, 16, bold = true); Say(under, 15, Quiet) }
    Icon(if (on) Icons.Filled.CheckCircle else Icons.Outlined.Circle, null, tint = if (on) Sky else Quiet)
}
