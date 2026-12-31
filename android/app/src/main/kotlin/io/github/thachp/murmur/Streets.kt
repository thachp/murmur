package io.github.thachp.murmur

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.location.Location
import android.net.Uri
import android.view.Gravity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MyLocation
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
import uniffi.murmur_phone.*
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.text.SimpleDateFormat
import java.util.*
import kotlin.math.floor

/** The street map kept on this phone: one file, cut out of a map of the world. */
object Streets {
    var covers by mutableStateOf<Bounds?>(null)
        private set
    /** From 0 to 1 while saving. */
    var progress by mutableStateOf<Double?>(null)
        private set
    var megabytes by mutableIntStateOf(0)
        private set
    /** Goes up when the file changes, so the map is drawn anew. */
    var version by mutableIntStateOf(0)
        private set
    private var job: Job? = null
    private lateinit var app: Context
    val file get() = File(app.filesDir, "streets.pmtiles")
    private val coming get() = File(app.filesDir, "streets.part")
    // Free daily maps by the Protomaps project. Fine for a prototype; a real release needs its own copy.
    private const val SERVER = "https://build.protomaps.com/"

    fun open(c: Context) { app = c.applicationContext; covers = mapBounds(file.path) }
    fun has(l: Location) = covers?.let { l.latitude in it.south..it.north && l.longitude in it.west..it.east } ?: false

    fun save(l: Location) {
        if (job != null) return
        progress = 0.0
        megabytes = 0
        Model.go {
            coroutineScope {
                job = launch {
                    try {
                        withContext(Dispatchers.IO) { fetch(MapCutter(l.latitude, l.longitude, coming.path)) }
                        keep()
                        say("The street map is saved. It works without internet from now on.")
                    } catch (e: CancellationException) { } catch (e: Oops.Say) { say(e.text) } catch (e: Exception) { say("The map couldn't be downloaded. Check your internet and try again.") }
                }
            }
            coming.delete()
            progress = null
            job = null
        }
    }
    fun stop() { job?.cancel() }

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
        try {
            val good = withContext(Dispatchers.IO) { app.contentResolver.openInputStream(given)!!.use { i -> coming.outputStream().use { i.copyTo(it) } }; mapBounds(coming.path) != null }
            if (good) { keep(); say("The map is ready.") } else say("That isn't a street map.")
        } catch (e: Exception) { say("That file couldn't be read.") }
        coming.delete()
    }
    private fun keep() { if (!coming.renameTo(file)) throw IOException("storage"); covers = mapBounds(file.path); version++ }
    fun delete() { file.delete(); covers = null; version++ }
    fun share(c: Context) {
        val u = FileProvider.getUriForFile(c, "${c.packageName}.files", file)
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

/** Offers to save the map of this area, and shows how far along it is. */
@Composable
fun SaveStreets(here: Location) = Column(Modifier.padding(vertical = 8.dp), Arrangement.spacedBy(10.dp)) {
    val open = opener()
    val p = Streets.progress
    if (p != null) {
        Say(if (Streets.megabytes == 0) "Finding your streets..." else "Saving the map, ${Streets.megabytes} MB", 18, bold = true)
        LinearProgressIndicator({ p.toFloat() }, Modifier.fillMaxWidth())
        Small("Stop") { Streets.stop() }
    } else {
        Say("Save the streets here", 18, bold = true)
        Say("Needs internet once. The map server sees your internet address and which 20 km area you're in.", 15, Quiet)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Small("Save", Paper, Ink) { Streets.save(here) }; Small("I have the file", tap = open) }
    }
}
@Composable
fun MapOptions(here: Location) = Box {
    var shown by remember { mutableStateOf(false) }
    val c = LocalContext.current
    val open = opener()
    Link("Map options") { shown = true }
    DropdownMenu(shown, { shown = false }) {
        for ((t, f) in listOf("Give this map to someone" to { Streets.share(c) }, "Open a map file" to open, "Save this area again" to { Streets.save(here) }, "Delete the map" to { Streets.delete() }))
            DropdownMenuItem({ Say(t, 16, if (t.startsWith("Delete")) Coral else Paper) }, { shown = false; f() })
    }
}

/** Streets with the warning squares on top. `picked`: the square being warned about, if choosing one. */
@SuppressLint("ClickableViewAccessibility")
@Composable
fun StreetMap(here: Location, marks: Map<Spot, Alert>, picked: Spot?, height: Int, tap: (Spot) -> Unit) = key(Streets.version) {
    val c = LocalContext.current
    val owner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    val drawer = remember {
        // First, or nothing of the map can be made.
        MapLibre.getInstance(c)
        // Everything it needs is on the phone.
        MapLibre.setConnected(false)
        Drawer(here, picked != null)
    }
    val now by rememberUpdatedState(tap)
    val view = remember {
        MapView(c, MapLibreMapOptions.createFromAttributes(c).textureMode(true).logoEnabled(false).attributionEnabled(false).compassEnabled(true).compassGravity(Gravity.TOP or Gravity.START).tiltGesturesEnabled(false).minZoomPreference(10.0).maxZoomPreference(18.0)
            .foregroundLoadColor(0xFF10141A.toInt()).camera(CameraPosition.Builder().target(picked?.let(drawer::middle) ?: LatLng(here.latitude, here.longitude)).zoom(if (picked == null) 14.6 else 15.2).build())).apply {
            onCreate(null)
            // Or the page would scroll instead of the map.
            setOnTouchListener { v, _ -> v.parent.requestDisallowInterceptTouchEvent(true); false }
            getMapAsync { m ->
                drawer.map = m
                m.addOnMapClickListener { drawer.spot(it).let { s -> now(s) }; true }
                val style = c.assets.open("streets.json").bufferedReader().readText().replace("\"GLYPHS\"", "\"asset://noto-{range}.pbf\"").replace("\"STREETS\"", "\"pmtiles://file://${Streets.file.path}\"")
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
    Box(Modifier.fillMaxWidth().height(height.dp).clip(RoundedCornerShape(14.dp)).semantics { contentDescription = "Street map. Tap a place to warn about it" }) {
        AndroidView({ view }, Modifier.fillMaxSize()) { drawer.draw(here, marks, picked) }
        for ((s, a) in marks) key(a.id, a.sure) {
            // Where it is on the screen, once the map is there.
            var at by remember { mutableStateOf<IntOffset?>(null) }
            LaunchedEffect(Unit) { while (at == null) { at = drawer.place(s); delay(200) } }
            at?.let { p -> Pulse(a, Modifier.offset { p - IntOffset(20.dp.roundToPx(), 20.dp.roundToPx()) }.size(40.dp)) }
        }
        if (picked == null) Box(Modifier.align(Alignment.TopEnd).padding(8.dp).size(46.dp).clip(CircleShape).background(Ink.copy(alpha = 0.85f)).clickable(role = Role.Button) { drawer.map?.animateCamera(CameraUpdateFactory.newLatLngZoom(LatLng(here.latitude, here.longitude), 14.6)) }.semantics { contentDescription = "Back to where you are" }, Alignment.Center) { Icon(Icons.Filled.MyLocation, null, tint = Sky) }
        Box(Modifier.align(Alignment.BottomEnd).padding(6.dp).background(Ink.copy(alpha = 0.7f), RoundedCornerShape(4.dp)).padding(horizontal = 6.dp, vertical = 2.dp)) { Say("\u00a9 OpenStreetMap", 11, Quiet, lines = 1) }
    }
}

private class Drawer(private var here: Location, private val choosing: Boolean) {
    var map: MapLibreMap? = null
    private var ready = false
    private var marks: Map<Spot, Alert> = mapOf()
    private var picked: Spot? = null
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
        for (s in listOf(grid, squares, edges, you, chosen)) style.addSource(s)
        val sure = eq(get("sure"), literal(true)); val unsure = eq(get("sure"), literal(false))
        fun names(id: String, on: org.maplibre.android.style.expressions.Expression, color: String) = SymbolLayer(id, "squares").withFilter(on).withProperties(textField(get("name")), textFont(arrayOf("noto")), textSize(13f), textColor(color), textAllowOverlap(true), textIgnorePlacement(true))
        for (l in listOf(
            LineLayer("grid", "grid").withProperties(lineColor("#A3AEBB"), lineOpacity(0.22f)).apply { minZoom = 13.5f },
            // A tint, so the streets under it stay readable.
            FillLayer("chosen", "chosen").withProperties(fillColor("#FFB224"), fillOpacity(0.3f)),
            LineLayer("chosen-edge", "chosen").withProperties(lineColor("#FFB224"), lineWidth(3f)),
            FillLayer("sure", "squares").withFilter(sure).withProperties(fillColor(switchCase(eq(get("safe"), literal(true)), literal("#6FDDA6"), literal("#FFB224"))), fillOpacity(0.9f)),
            FillLayer("maybe", "squares").withFilter(unsure).withProperties(fillColor("#10141A"), fillOpacity(0.7f)),
            LineLayer("maybe-edge", "edges").withProperties(lineColor("#F2F4F7"), lineWidth(2f)),
            names("sure-name", sure, "#1F1400"), names("maybe-name", unsure, "#F2F4F7"),
            CircleLayer("ring", "you").withProperties(circleRadius(18f), circleColor("#7CC4FF"), circleOpacity(0.25f)),
            CircleLayer("dot", "you").withProperties(circleRadius(8f), circleColor("#7CC4FF"), circleStrokeColor("#10141A"), circleStrokeWidth(3f)),
        )) style.addLayer(l)
        ready = true
        draw(here, marks, picked)
    }
    fun draw(here: Location, marks: Map<Spot, Alert>, picked: Spot?) {
        this.here = here; this.marks = marks; this.picked = picked
        if (!ready || map == null) return
        chosen.setGeoJson(FeatureCollection.fromFeatures(listOfNotNull(if (choosing) picked?.let { Feature.fromGeometry(outline(it)) } else null)))
        squares.setGeoJson(FeatureCollection.fromFeatures(marks.map { (s, a) -> Feature.fromGeometry(outline(s)).apply { addBooleanProperty("sure", a.sure); addBooleanProperty("safe", a.danger == Danger.SAFE); addStringProperty("name", (a.danger?.short ?: "Go") + if (a.sure) "" else "?") } }))
        // Real dashes rather than the library's, which need more from the graphics chip.
        edges.setGeoJson(FeatureCollection.fromFeatures(marks.filter { !it.value.sure }.keys.flatMap { s -> outline(s).coordinates()[0].zipWithNext().flatMap { (a, b) -> dashes(a, b) } }))
        you.setGeoJson(Point.fromLngLat(here.longitude, here.latitude))
        val r = 12
        grid.setGeoJson(FeatureCollection.fromFeatures((-r..r + 1).flatMap { i -> listOf(listOf(Spot(i, -r), Spot(i, r + 1)), listOf(Spot(-r, i), Spot(r + 1, i))) }.map { Feature.fromGeometry(LineString.fromLngLats(it.map(::corner))) }))
    }
}
