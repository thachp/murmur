package io.github.thachp.murmur

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.location.Location
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.view.Gravity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.FileProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import kotlinx.coroutines.*
import org.maplibre.android.MapLibre
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.MapLibreMapOptions
import org.maplibre.android.maps.MapView
import org.maplibre.android.maps.Style
import org.maplibre.android.style.expressions.Expression.*
import org.maplibre.android.style.layers.CircleLayer
import org.maplibre.android.style.layers.FillLayer
import org.maplibre.android.style.layers.LineLayer
import org.maplibre.android.style.layers.PropertyFactory.*
import org.maplibre.android.style.layers.SymbolLayer
import org.maplibre.android.style.sources.GeoJsonSource
import org.maplibre.geojson.*
import uniffi.murmur_phone.Pin
import uniffi.murmur_phone.*
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.text.SimpleDateFormat
import java.util.*
import kotlin.math.floor

/** One saved piece of the street map, in its own file. */
class Area(val file: File, val bounds: Bounds) {
    val id: String = file.name
    val bytes = file.length()
    val saved = file.lastModified()
}

/** The street maps kept on this phone: a few files, each cut out of a map of the world. */
object Streets {
    /** Oldest first. */
    var areas by mutableStateOf<List<Area>>(listOf())
        private set
    const val MOST = 5
    val full get() = areas.size >= MOST
    /** The map whose edge offer was turned down, until the app closes. */
    var notNow by mutableStateOf<String?>(null)
    /** The map on screen. Not watched: it's only here so the choice is steady. */
    private var showing: String? = null
    /** From 0 to 1 while saving. */
    var progress by mutableStateOf<Double?>(null)
        private set
    var megabytes by mutableIntStateOf(0)
        private set
    private var job: Job? = null
    /** The one being saved wasn't asked for. */
    private var unasked = false
    /** Someone stopped or deleted a map, so don't get it right back. Until the app closes. */
    var paused by mutableStateOf(false)
        private set
    private var nextTry = 0L
    fun again() { paused = false; nextTry = 0L }
    private lateinit var app: Context
    private val folder get() = File(app.filesDir, "maps")
    private val coming get() = File(app.filesDir, "streets.part")
    // Free daily maps by the Protomaps project. Fine for a prototype; a real release needs its own copy.
    private const val SERVER = "https://build.protomaps.com/"

    fun open(c: Context) {
        app = c.applicationContext
        // Versions with a single map kept it here.
        val old = File(app.filesDir, "streets.pmtiles")
        if (old.exists()) { folder.mkdirs(); old.renameTo(File(folder, "streets.pmtiles")) }
        look()
    }
    private fun look() { areas = (folder.listFiles() ?: arrayOf()).mapNotNull { f -> mapBounds(f.path)?.let { Area(f, it) } }.sortedBy { it.saved } }
    /** The map to show here, and whether its edge is near. */
    fun here(l: Location): Pair<Area, Boolean>? {
        val now = areas.indexOfFirst { it.id == showing }.takeIf { it >= 0 }?.toUInt()
        val p = pickMap(areas.map { it.bounds }, now, l.latitude, l.longitude) ?: return null
        val a = areas[p.index.toInt()]
        showing = a.id
        return a to p.nearEdge
    }
    /** Saves the map here if there's none, or the next one near the edge. Quiet if it can't. */
    fun auto() {
        if (!Model.savesMaps) { if (unasked) job?.cancel(); return }
        val l = Model.here ?: return
        if (paused || full || job != null || !Model.onScreen || System.currentTimeMillis() < nextTry || !online()) return
        val on = here(l)
        if (on != null && (!on.second || notNow == on.first.id)) return
        save(l.latitude, l.longitude, null, true)
    }
    private fun online(): Boolean {
        val m = app.getSystemService(ConnectivityManager::class.java) ?: return false
        val can = m.getNetworkCapabilities(m.activeNetwork ?: return false) ?: return false
        // Data Saver is on: they'd rather decide themselves.
        if (m.isActiveNetworkMetered && m.restrictBackgroundStatus == ConnectivityManager.RESTRICT_BACKGROUND_STATUS_ENABLED) return false
        return can.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
    }
    /** Get a newer copy of a map we have. */
    fun update(a: Area) = save((a.bounds.south + a.bounds.north) / 2, (a.bounds.west + a.bounds.east) / 2, a)
    fun save(l: Location) = save(l.latitude, l.longitude, null)
    private const val TOO_MANY = "You have $MOST maps, the most Crowdhum keeps. Delete one first."

    private fun save(lat: Double, lon: Double, old: Area?, byItself: Boolean = false) {
        if (job != null) return
        if (old == null && full) { Model.say(TOO_MANY); return }
        progress = 0.0
        megabytes = 0
        unasked = byItself
        Model.go {
            coroutineScope {
                job = launch {
                    try {
                        withContext(Dispatchers.IO) { fetch(MapCutter(lat, lon, coming.path)) }
                        keep(old)
                        say("Map saved. It works without internet.")
                    } catch (e: CancellationException) { } catch (e: Oops.Say) { failed(byItself, e.text) } catch (e: Exception) { failed(byItself, "The map couldn't be downloaded. Check your internet and try again.") }
                }
            }
            coming.delete()
            progress = null
            job = null
            unasked = false
        }
    }
    private fun failed(quietly: Boolean, why: String) { if (quietly) { nextTry = System.currentTimeMillis() + 600_000 } else { Model.say(why) } }
    fun stop() { paused = true; job?.cancel() }

    private suspend fun fetch(cutter: MapCutter) = coroutineScope {
        var source: String? = null
        while (true) {
            val part = cutter.next() ?: break
            ensureActive()
            // There's a new map most days; look for the latest.
            var data = source?.let { get(it, part) }
            if (source == null) for (day in 0..8) { val u = SERVER + name(day); data = get(u, part); if (data != null) { source = u; break } }
            cutter.give(data ?: throw IOException("no map"))
            val (p, s) = cutter.progress() to cutter.size()
            withContext(Dispatchers.Main) { progress = p; megabytes = (s / 1_000_000u).toInt() }
        }
    }
    private fun get(url: String, p: Part): ByteArray? {
        val c = URL(url).openConnection() as HttpURLConnection
        try {
            c.connectTimeout = 30_000; c.readTimeout = 60_000; c.useCaches = false
            c.setRequestProperty("Range", "bytes=${p.from}-${p.from + p.length - 1u}")
            // Otherwise it would name this phone.
            c.setRequestProperty("User-Agent", "pmtiles")
            return if (c.responseCode == 206) c.inputStream.use { it.readBytes() } else null
        } finally { c.disconnect() }
    }
    private fun name(daysAgo: Int) = SimpleDateFormat("yyyyMMdd", Locale.US).apply { timeZone = TimeZone.getTimeZone("UTC") }.format(Date(System.currentTimeMillis() - daysAgo * 86_400_000L)) + ".pmtiles"

    /** Use a map file someone gave us. */
    fun open(given: Uri) = Model.go {
        // Both would write to the same place.
        if (job != null) { say("Wait until the map is saved."); return@go }
        try {
            val b = withContext(Dispatchers.IO) { app.contentResolver.openInputStream(given)!!.use { i -> coming.outputStream().use { i.copyTo(it) } }; mapBounds(coming.path) }
            if (b == null) say("That isn't a street map.")
            else if (full && areas.none { it.bounds == b }) say(TOO_MANY)
            else { keep(null); say("The map is ready.") }
        } catch (e: Exception) { say("That file couldn't be read.") }
        coming.delete()
    }
    /** Takes the place of `old`, and of any map of exactly the same area. */
    private fun keep(old: Area?) {
        val b = mapBounds(coming.path) ?: throw IOException("no map")
        folder.mkdirs()
        // A new name each time, so the map on screen never mixes two files.
        val f = File(folder, "streets-${UUID.randomUUID()}.pmtiles")
        if (!coming.renameTo(f)) throw IOException("storage")
        f.setLastModified(System.currentTimeMillis())
        for (a in areas) if (a.id == old?.id || a.bounds == b) a.file.delete()
        look()
    }
    fun delete(a: Area) { paused = true; a.file.delete(); look() }
    fun share(c: Context, a: Area) {
        val u = FileProvider.getUriForFile(c, "${c.packageName}.files", a.file)
        Model.stepping = true
        c.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("application/octet-stream").putExtra(Intent.EXTRA_STREAM, u).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null))
    }

    /** Everything this app ever put on disk. Only when closing for good. */
    fun eraseDisk(c: Context) {
        // First, as it's instant and makes the rest unreadable.
        Safe.destroy(c)
        c.dataDir.listFiles()?.forEach { if (it.name != "lib") it.deleteRecursively() }
    }
}

@Composable
private fun opener(): () -> Unit {
    val l = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { it?.let(Streets::open) }
    return { Model.stepping = true; l.launch(arrayOf("*/*")) }
}

/** Offers to save the map of this area, and shows how far along it is. `edge`: the map whose edge is near, if that's why this shows. */
@Composable
fun SaveStreets(here: Location, edge: Area? = null) = Column(Modifier.padding(vertical = 8.dp), Arrangement.spacedBy(10.dp)) {
    val open = opener()
    var listing by remember { mutableStateOf(false) }
    val p = Streets.progress
    if (p != null) {
        Say(if (Streets.megabytes == 0) "Finding your streets..." else "Saving the map, ${Streets.megabytes} MB", 18, bold = true)
        LinearProgressIndicator({ p.toFloat() }, Modifier.fillMaxWidth())
        Small("Stop") { Streets.stop() }
    } else if (Streets.full) {
        Say(if (edge == null) "No streets saved here" else "Your map ends near here", 18, bold = true)
        Say("You have ${Streets.MOST} maps, the most Crowdhum keeps. Delete one to save this area.", 15, Quiet)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Small("Your maps", Paper, Ink) { listing = true }; if (edge != null) Small("Not now") { Streets.notNow = edge.id } }
    } else {
        Say(if (edge == null) "Save the streets here" else "Your map ends near here. Save the next area?", 18, bold = true)
        Say((if (Model.savesMaps && !Streets.paused) "Saves by itself when there's internet, or tap Save. " else "Needs internet once. ") + "The map server sees your internet address and which 20 km area you're in.", 15, Quiet)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Small("Save", Paper, Ink) { Streets.save(here) }; if (edge != null) Small("Not now") { Streets.notNow = edge.id } else Small("I have the file", tap = open) }
    }
    if (listing) YourMaps(here) { listing = false }
}
@Composable
fun MapOptions(here: Location, on: Area?, round: Boolean = false) = Box {
    var shown by remember { mutableStateOf(false) }
    var listing by remember { mutableStateOf(false) }
    val c = LocalContext.current
    val open = opener()
    if (round) Round(Icons.Filled.MoreHoriz, "Map options") { shown = true } else Link("Map options") { shown = true }
    DropdownMenu(shown, { shown = false }) {
        if (on != null) DropdownMenuItem({ Say("Give this map to someone", 16, Paper) }, { shown = false; Streets.share(c, on) })
        DropdownMenuItem({ Say("Open a map file", 16, Paper) }, { shown = false; open() })
        if (on != null) DropdownMenuItem({ Say("Update this map", 16, Paper) }, { shown = false; Streets.update(on) })
        DropdownMenuItem({ Say("Your maps", 16, Paper) }, { shown = false; listing = true })
    }
    if (listing) YourMaps(here) { listing = false }
}

/** The saved maps, and where each one is. */
@Composable
private fun YourMaps(here: Location, close: () -> Unit) = Over("Your maps", close, leave = "Done") {
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(10.dp)) {
        for (a in Streets.areas) key(a.id) {
            val title = mapPlace(a.bounds, here.latitude, here.longitude)
            Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Raised).padding(start = 16.dp, top = 8.dp, bottom = 8.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Say(title, 17, bold = true)
                    Say("Saved ${java.text.DateFormat.getDateInstance().format(Date(a.saved))}, ${maxOf(1L, a.bytes / 1_000_000)} MB", 15, Quiet)
                }
                Box(Modifier.size(52.dp).clip(CircleShape).clickable(role = Role.Button) { Streets.delete(a) }.semantics { contentDescription = "Delete the map: $title" }, Alignment.Center) { Icon(Icons.Filled.Delete, null, Modifier.size(22.dp), Coral) }
            }
        }
        Say(if (Streets.areas.isEmpty()) "No maps saved." else "Up to ${Streets.MOST} maps. They work without internet.", 14, Quiet)
    }
}

/** Streets with the warning squares on top. `height`: null to fill the screen, with the title and the rest over it. `picked`: the marked square. `hold`: null if this map only shows it, closer in. */
@SuppressLint("ClickableViewAccessibility")
@Composable
fun StreetMap(area: Area, here: Location, marks: Map<Spot, Alert>, picked: Spot?, height: Int?, hold: ((Spot) -> Unit)?, car: uniffi.murmur_phone.Place? = null, pins: Map<Spot, List<Pin>> = mapOf(), center: Int = 0, tap: (Spot) -> Unit) = key(area.id) {
    val c = LocalContext.current
    val owner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    val drawer = remember {
        // First, or nothing of the map can be made.
        MapLibre.getInstance(c)
        // Everything it needs is on the phone.
        MapLibre.setConnected(false)
        Drawer(here, c.resources.displayMetrics.density)
    }
    val now by rememberUpdatedState(tap)
    val held by rememberUpdatedState(hold)
    val view = remember {
        MapView(c, MapLibreMapOptions.createFromAttributes(c).textureMode(true).logoEnabled(false).attributionEnabled(false).compassEnabled(true).compassGravity(Gravity.TOP or Gravity.START).apply { if (height == null) c.resources.displayMetrics.density.let { d -> compassMargins(intArrayOf((12 * d).toInt(), (112 * d).toInt(), 0, 0)) } }.tiltGesturesEnabled(false).minZoomPreference(10.0).maxZoomPreference(18.0)
            .foregroundLoadColor(0xFF10141A.toInt()).camera(CameraPosition.Builder().target((if (hold == null) picked?.let(drawer::middle) else null) ?: LatLng(here.latitude, here.longitude)).zoom(if (hold == null) 15.2 else 14.6).build())).apply {
            onCreate(null)
            // Or the page would scroll instead of the map.
            setOnTouchListener { v, _ -> v.parent.requestDisallowInterceptTouchEvent(true); false }
            getMapAsync { m ->
                drawer.map = m
                m.addOnMapClickListener { drawer.spot(it).let { s -> now(s) }; true }
                m.addOnMapLongClickListener { p -> held?.let { h -> performHapticFeedback(android.view.HapticFeedbackConstants.LONG_PRESS); h(drawer.spot(p)) }; true }
                val style = c.assets.open("streets.json").bufferedReader().readText().replace("\"GLYPHS\"", "\"asset://noto-{range}.pbf\"").replace("\"STREETS\"", "\"pmtiles://file://${area.file.path}\"")
                m.setStyle(Style.Builder().fromJson(style)) { drawer.dress(it) }
            }
        }
    }
    DisposableEffect(owner) {
        var (started, resumed) = false to false
        fun start() { if (!started) { view.onStart(); started = true } }
        fun stop() { if (resumed) { view.onPause(); resumed = false }; if (started) { view.onStop(); started = false } }
        val watch = LifecycleEventObserver { _, e -> when (e) { Lifecycle.Event.ON_START -> start(); Lifecycle.Event.ON_RESUME -> { start(); if (!resumed) { view.onResume(); resumed = true } }; Lifecycle.Event.ON_PAUSE -> if (resumed) { view.onPause(); resumed = false }; Lifecycle.Event.ON_STOP -> stop(); else -> {} } }
        // Is told straight away about what already happened.
        owner.lifecycle.addObserver(watch)
        onDispose { owner.lifecycle.removeObserver(watch); drawer.map = null; stop(); view.onDestroy() }
    }
    Box((if (height == null) Modifier.fillMaxSize() else Modifier.fillMaxWidth().height(height.dp).clip(RoundedCornerShape(14.dp))).semantics { contentDescription = "Street map. Hold a place to warn about it" }) {
        AndroidView({ view }, Modifier.fillMaxSize()) { drawer.draw(here, marks, picked, car, pins, pins.values.flatten().mapNotNull { p -> PinShots.all[p.id]?.let { p.id to it } }.toMap()) }
        for ((s, a) in marks) key(a.id, a.sure) {
            // Where it is on the screen, once the map is there.
            var at by remember { mutableStateOf<IntOffset?>(null) }
            LaunchedEffect(Unit) { while (at == null) { at = drawer.place(s); delay(200) } }
            at?.let { p -> Pulse(a, Modifier.offset { p - IntOffset(20.dp.roundToPx(), 20.dp.roundToPx()) }.size(40.dp)) }
        }
        LaunchedEffect(center) { if (center > 0) drawer.map?.animateCamera(CameraUpdateFactory.newLatLngZoom(LatLng(here.latitude, here.longitude), 14.6)) }
        if (height != null) Credit(Modifier.align(Alignment.BottomEnd).padding(6.dp))
    }
}
@Composable
fun Credit(modifier: Modifier = Modifier) = Box(modifier.background(Ink.copy(alpha = 0.7f), RoundedCornerShape(4.dp)).padding(horizontal = 6.dp, vertical = 2.dp)) { Say("\u00a9 OpenStreetMap", 11, Quiet, lines = 1) }
/** A button on top of the map. */
@Composable
fun Round(icon: androidx.compose.ui.graphics.vector.ImageVector, what: String, tap: () -> Unit) = Box(Modifier.size(46.dp).clip(CircleShape).background(Ink.copy(alpha = 0.85f)).clickable(role = Role.Button, onClick = tap).semantics { contentDescription = what }, Alignment.Center) { Icon(icon, null, tint = Sky) }

private class Drawer(private var here: Location, private val density: Float) {
    private var pins: Map<Spot, List<Pin>> = mapOf()
    private var shots: Map<String, android.graphics.Bitmap> = mapOf()
    private val nice = GeoJsonSource("pins")
    private val drawn = mutableSetOf<String>()
    var map: MapLibreMap? = null
    private var ready = false
    private var marks: Map<Spot, Alert> = mapOf()
    private var picked: Spot? = null
    private var car: uniffi.murmur_phone.Place? = null
    private val parked = GeoJsonSource("car")
    private val grid = GeoJsonSource("grid"); private val squares = GeoJsonSource("squares"); private val edges = GeoJsonSource("edges"); private val you = GeoJsonSource("you"); private val chosen = GeoJsonSource("chosen")

    private fun cell(v: Double) = floor(v * 1000).toInt()
    private fun corner(s: Spot) = Point.fromLngLat((cell(here.longitude) + s.east) / 1000.0, (cell(here.latitude) + s.north) / 1000.0)
    fun middle(s: Spot) = corner(s).let { LatLng(it.latitude() + 0.0005, it.longitude() + 0.0005) }
    fun place(s: Spot) = if (ready) map?.projection?.toScreenLocation(middle(s))?.let { IntOffset(it.x.toInt(), it.y.toInt()) } else null
    fun spot(l: LatLng) = Spot(cell(l.longitude) - cell(here.longitude), cell(l.latitude) - cell(here.latitude))
    private fun outline(s: Spot) = Polygon.fromLngLats(listOf(listOf(s, Spot(s.east + 1, s.north), Spot(s.east + 1, s.north + 1), Spot(s.east, s.north + 1), s).map(::corner)))

    private fun dashes(a: Point, b: Point): List<Feature> {
        fun at(t: Double) = Point.fromLngLat(a.longitude() + (b.longitude() - a.longitude()) * t, a.latitude() + (b.latitude() - a.latitude()) * t)
        return (0..4).map { i -> Feature.fromGeometry(LineString.fromLngLats(listOf(at((i + 0.2) / 5), at((i + 0.8) / 5)))) }
    }

    fun dress(style: Style) {
        for (s in listOf(grid, squares, edges, you, chosen, parked, nice)) style.addSource(s)
        val sure = eq(get("sure"), literal(true)); val unsure = eq(get("sure"), literal(false))
        fun names(id: String, on: org.maplibre.android.style.expressions.Expression, color: String) = SymbolLayer(id, "squares").withFilter(on).withProperties(textField(get("name")), textFont(arrayOf("noto")), textSize(13f), textColor(color), textAllowOverlap(true), textIgnorePlacement(true))
        for (l in listOf(
            LineLayer("grid", "grid").withProperties(lineColor("#A3AEBB"), lineOpacity(0.22f)).apply { minZoom = 13.5f },
            // A tint, so the streets under it stay readable.
            FillLayer("chosen", "chosen").withProperties(fillColor("#FFB224"), fillOpacity(0.3f)),
            LineLayer("chosen-edge", "chosen").withProperties(lineColor("#FFB224"), lineWidth(3f)),
            // Under the warnings, which matter more.
            SymbolLayer("pins", "pins").withProperties(iconImage(get("icon")), iconAllowOverlap(true), iconIgnorePlacement(true)),
            FillLayer("sure", "squares").withFilter(sure).withProperties(fillColor(switchCase(eq(get("safe"), literal(true)), literal("#6FDDA6"), literal("#FFB224"))), fillOpacity(0.9f)),
            FillLayer("maybe", "squares").withFilter(unsure).withProperties(fillColor("#10141A"), fillOpacity(0.7f)),
            LineLayer("maybe-edge", "edges").withProperties(lineColor("#F2F4F7"), lineWidth(2f)),
            names("sure-name", sure, "#1F1400"), names("maybe-name", unsure, "#F2F4F7"),
            CircleLayer("car", "car").withProperties(circleRadius(17f), circleColor("#F2F4F7"), circleStrokeColor("#10141A"), circleStrokeWidth(3f)),
            SymbolLayer("car-name", "car").withProperties(textField("Car"), textFont(arrayOf("noto")), textSize(12f), textColor("#10141A"), textAllowOverlap(true)),
            CircleLayer("ring", "you").withProperties(circleRadius(18f), circleColor("#7CC4FF"), circleOpacity(0.25f)),
            CircleLayer("dot", "you").withProperties(circleRadius(8f), circleColor("#7CC4FF"), circleStrokeColor("#10141A"), circleStrokeWidth(3f)),
        )) style.addLayer(l)
        ready = true
        drawn.clear()
        draw(here, marks, picked, car, pins, shots)
    }
    fun draw(here: Location, marks: Map<Spot, Alert>, picked: Spot?, car: uniffi.murmur_phone.Place?, pins: Map<Spot, List<Pin>>, shots: Map<String, android.graphics.Bitmap>) {
        this.here = here; this.marks = marks; this.picked = picked; this.car = car; this.pins = pins; this.shots = shots
        if (!ready || map == null) return
        chosen.setGeoJson(FeatureCollection.fromFeatures(listOfNotNull(picked?.let { Feature.fromGeometry(outline(it)) })))
        squares.setGeoJson(FeatureCollection.fromFeatures(marks.map { (s, a) -> Feature.fromGeometry(outline(s)).apply { addBooleanProperty("sure", a.sure); addBooleanProperty("safe", a.danger == Danger.SAFE); addStringProperty("name", (a.danger?.short ?: "Go") + if (a.sure) "" else "?") } }))
        // Real dashes rather than the library's, which need more from the graphics chip.
        edges.setGeoJson(FeatureCollection.fromFeatures(marks.filter { !it.value.sure }.keys.flatMap { s -> outline(s).coordinates()[0].zipWithNext().flatMap { (a, b) -> dashes(a, b) } }))
        parked.setGeoJson(FeatureCollection.fromFeatures(listOfNotNull(car?.let { Feature.fromGeometry(Point.fromLngLat(it.lon, it.lat)) })))
        map?.style?.let { style ->
            nice.setGeoJson(FeatureCollection.fromFeatures(pins.map { (s, all) ->
                // People we've met first.
                val p = all.firstOrNull { it.met } ?: all.first()
                val photo = shots[p.id]
                val icon = "pin-${p.id}-${photo != null}-${all.size}"
                if (drawn.add(icon)) style.addImage(icon, pinImage(photo, p.color, if (!p.met) "" else if (p.mine) "You" else p.from, all.size - 1, density))
                val at = middle(s)
                // Beside a warning rather than behind it.
                Feature.fromGeometry(Point.fromLngLat(at.longitude, at.latitude + if (s in marks) 0.0008 else 0.0)).apply { addStringProperty("icon", icon) }
            }))
        }
        you.setGeoJson(Point.fromLngLat(here.longitude, here.latitude))
        val r = 12
        grid.setGeoJson(FeatureCollection.fromFeatures((-r..r + 1).flatMap { i -> listOf(listOf(Spot(i, -r), Spot(i, r + 1)), listOf(Spot(-r, i), Spot(r + 1, i))) }.map { Feature.fromGeometry(LineString.fromLngLats(it.map(::corner))) }))
    }
}
