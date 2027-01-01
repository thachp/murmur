package io.github.thachp.murmur

import android.Manifest
import android.content.pm.PackageManager
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageCapture
import androidx.camera.core.ImageCaptureException
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.Cameraswitch
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.Mood
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.onLongClick
import uniffi.murmur_phone.Note
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Photo
import androidx.compose.material.icons.filled.People
import androidx.compose.material.icons.filled.PhotoLibrary
import androidx.compose.material.icons.filled.Public
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LocalLifecycleOwner
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Shader
import android.graphics.Typeface
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.BrokenImage
import androidx.compose.material.icons.filled.LocationOn
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.murmur_phone.Pin
import uniffi.murmur_phone.maxPhoto
import uniffi.murmur_phone.maxPinPhoto
import uniffi.murmur_phone.squareAt

val Lilac = Color(0xFFC7A6FF)

/** Sharing shows where you were, so not in high-risk mode. */
val Model.social get() = !highRisk
/** What people point out on the map. From strangers, only with the public chat on. */
val Model.pins: List<Pin> get() = if (highRisk) listOf() else now.pins.filter { it.met || publicOn }
/** One from someone we've met that we haven't looked at. */
val Model.fresh get() = now.newPin && !highRisk
/** From people we've met, or from anyone. */
val Pin.color get() = if (met) Sky else Lilac

/** Photos on pins, once they're here. */
object PinShots {
    val all = mutableStateMapOf<String, Bitmap>()
    /** Those still on the map get their photo, and the others lose it. */
    suspend fun fill(pins: List<Pin>) {
        all.keys.toList().forEach { id -> if (pins.none { it.id == id }) all.remove(id) }
        for (p in pins) {
            val f = p.photo ?: continue
            if (f.have != f.of || p.id in all) continue
            val b = Model.pinPhoto(p.id) ?: continue
            withContext(Dispatchers.Default) { BitmapFactory.decodeByteArray(b, 0, b.size) }?.let { all[p.id] = it }
        }
    }
}

private fun place(p: Pin) = Where.away(p.square)?.words?.let { if (it == "here") "Right here" else it } ?: "Place unknown"
private fun credit(p: Pin) = "${if (!p.mine) p.from else if (p.met) "You, to people you've met" else "You, to everyone nearby"}, ${ago(p.at)}"

/** Something nice at a place, and who pointed it out. A tap opens its page. */
@Composable
fun PinCard(p: Pin) {
    val shape = RoundedCornerShape(16.dp)
    val image = PinShots.all[p.id]
    Row(Modifier.fillMaxWidth().clip(shape).background(Panel).clickable(role = Role.Button, onClickLabel = "Open") { Model.pinOpen = p.id }.border(1.dp, p.color.copy(alpha = 0.5f), shape).padding(14.dp), Arrangement.spacedBy(12.dp)) {
        val f = p.photo
        if (f == null) Box(Modifier.size(46.dp).background(p.color.copy(alpha = 0.16f), CircleShape), Alignment.Center) { Icon(Icons.Filled.Star, null, Modifier.size(24.dp), p.color) }
        else if (image != null) Image(image.asImageBitmap(), "Photo", Modifier.size(84.dp).clip(RoundedCornerShape(12.dp)), contentScale = ContentScale.Crop)
        else Column(Modifier.size(84.dp).background(Raised, RoundedCornerShape(12.dp)), Arrangement.spacedBy(6.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
            if (f.lost) { Icon(Icons.Filled.BrokenImage, null, Modifier.size(24.dp), Quiet); Say("Didn't arrive", 12, Quiet) }
            else { LinearProgressIndicator({ f.have.toFloat() / maxOf(1f, f.of.toFloat()) }, Modifier.width(52.dp), color = p.color); Say("Arriving", 12, Quiet) }
        }
        Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
            if (p.text.isNotEmpty()) Say(p.text, 17, bold = true)
            Say(place(p), 15, bold = true)
            Say(credit(p), 15, Quiet)
            if (f != null && f.sending > 0u) Say("Sending. Keep Crowdhum open for a moment.", 13, Quiet)
            Row(Modifier.padding(top = 4.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                if (p.reacts.isNotEmpty()) Chips(p.reacts) { Model.pinOpen = p.id }
                val n = p.notes.size
                val said = if (n == 0) "Comment" else if (n == 1) "1 comment" else "$n comments"
                Icon(Icons.Outlined.ChatBubbleOutline, null, Modifier.size(18.dp), p.color)
                Say(if (n > 0 && p.reacts.isNotEmpty()) "$n" else said, 15, p.color, bold = true, modifier = Modifier.semantics { contentDescription = said })
            }
        }
        PinMenu(p)
    }
}
/** The same in the chat with everyone we've met, so it isn't missed by those who don't look at the map. */
@Composable
fun PinLine(p: Pin) = Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Panel).clickable(role = Role.Button) { Model.pinOpen = p.id }.padding(12.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
    val image = PinShots.all[p.id]
    if (image != null) Image(image.asImageBitmap(), null, Modifier.size(52.dp).clip(RoundedCornerShape(10.dp)), contentScale = ContentScale.Crop)
    else Box(Modifier.size(52.dp).background(p.color.copy(alpha = 0.16f), RoundedCornerShape(10.dp)), Alignment.Center) { Icon(if (p.photo == null) Icons.Filled.Star else Icons.Filled.Photo, null, Modifier.size(24.dp), p.color) }
    Column(Modifier.weight(1f)) {
        Say(if (p.mine) "You shared a pin" else "${p.from} shared a pin", 13, p.color, bold = true)
        if (p.text.isNotEmpty()) Say(p.text, 17, bold = true, lines = 2)
        Say(place(p) + if (p.notes.isEmpty()) "" else if (p.notes.size == 1) ", 1 comment" else ", ${p.notes.size} comments", 15, Quiet)
    }
    Icon(Icons.Filled.ChevronRight, null, Modifier.size(20.dp), Quiet)
}
@Composable
private fun PinMenu(p: Pin) {
    var more by remember { mutableStateOf(false) }
    var report by remember { mutableStateOf<Report?>(null) }
    report?.let { Reporting(it) { report = null } }
    Box {
        Box(Modifier.size(44.dp).clip(CircleShape).clickable(role = Role.Button) { more = true }.semantics { contentDescription = "More about this" }, Alignment.Center) { Icon(Icons.Filled.MoreHoriz, null, tint = Quiet) }
        DropdownMenu(more, { more = false }, containerColor = Raised) {
            fun hide(all: Boolean) { more = false; Model.go { act { it.hidePin(p.id, all) } } }
            DropdownMenuItem({ Say("Hide this", 16, bold = true) }, { hide(false) })
            if (!p.mine && !p.met) DropdownMenuItem({ Say("Hide everything from ${p.from}", 16, Coral, bold = true) }, { hide(true) })
            if (!p.mine) DropdownMenuItem({ Say("Report", 16, Coral, bold = true) }, { more = false; report = Report("pin", p.from, p.text, p.at, if (p.met) null else ({ hide(true) })) })
        }
    }
}

/** All about one pin, and what people say about it. Whoever can see the pin can see that too. */
@Composable
fun PinPage(id: String, close: () -> Unit) {
    val p = Model.pins.find { it.id == id }
    // Hidden, or its 3 hours are over.
    LaunchedEffect(p == null) { if (p == null) close() }
    var large by remember { mutableStateOf(false) }
    Full(close) { Model.pins.find { it.id == id }?.let { PinAll(it, close) { large = true } } }
    val image = PinShots.all[id]
    if (large && image != null) Large(image) { large = false }
}
@Composable
private fun PinAll(p: Pin, close: () -> Unit, enlarge: () -> Unit) = Column(Modifier.fillMaxSize()) {
    var text by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var picking by remember { mutableStateOf(false) }
    val scroll = rememberScrollState()
    // Ours is the newest: show it.
    var had by remember { mutableIntStateOf(p.notes.size) }
    LaunchedEffect(p.notes.size) { if (p.notes.size > had && p.notes.last().mine) { withFrameNanos {}; scroll.animateScrollTo(scroll.maxValue) }; had = p.notes.size }
    fun send() {
        val t = text
        if (t.isBlank() || busy) return
        busy = true
        Model.go {
            act { it.comment(p.id, t) }?.let { away ->
                // Unless they went on writing meanwhile.
                if (text == t) text = ""
                if (away > 0u) say("$away of the people you've met can't be reached now, and get it if they come near within the hour.")
            }
            busy = false
        }
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Disc(Icons.Filled.Close, "Close", tap = close)
        Row(Modifier.weight(1f), Arrangement.Center, Alignment.CenterVertically) { Icon(if (p.met) Icons.Filled.People else Icons.Filled.Public, null, Modifier.size(20.dp), p.color); Say(if (p.met) "People you've met" else "Everyone nearby", 15, p.color, bold = true, modifier = Modifier.padding(start = 6.dp)) }
        PinMenu(p)
    }
    Column(Modifier.weight(1f).verticalScroll(scroll).padding(16.dp), Arrangement.spacedBy(14.dp)) {
        val f = p.photo
        val image = PinShots.all[p.id]
        if (f != null && image != null) Image(image.asImageBitmap(), "Photo, make it large", Modifier.align(Alignment.CenterHorizontally).heightIn(max = 420.dp).aspectRatio(image.width.toFloat() / image.height, image.height > image.width).clip(RoundedCornerShape(18.dp)).clickable(role = Role.Button, onClick = enlarge), contentScale = ContentScale.Fit)
        else if (f != null) Column(Modifier.fillMaxWidth().height(180.dp).background(Panel, RoundedCornerShape(18.dp)), Arrangement.spacedBy(10.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
            if (f.lost) { Icon(Icons.Filled.BrokenImage, null, Modifier.size(30.dp), Quiet); Say("The photo didn't arrive", 15, Quiet) }
            else { LinearProgressIndicator({ f.have.toFloat() / maxOf(1f, f.of.toFloat()) }, Modifier.width(120.dp), color = p.color); Say("The photo is arriving", 15, Quiet) }
        }
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            if (p.text.isNotEmpty()) Say(p.text, 22, bold = true)
            Row(verticalAlignment = Alignment.CenterVertically) { Icon(Icons.Filled.LocationOn, null, Modifier.size(20.dp), Paper); Say(place(p), 17, bold = true, modifier = Modifier.padding(start = 6.dp)) }
            Say(credit(p), 15, Quiet)
            if (f != null && f.sending > 0u) Say("Sending. Keep Crowdhum open for a moment.", 13, Quiet)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Box {
                Box(Modifier.size(46.dp).clip(CircleShape).background(Raised).clickable(role = Role.Button) { picking = true }, Alignment.Center) { Icon(Icons.Outlined.Mood, "React", Modifier.size(24.dp), Quiet) }
                DropdownMenu(picking, { picking = false }, containerColor = Raised) { Faces(p.id, p.reacts) { picking = false } }
            }
            if (p.reacts.isNotEmpty()) Chips(p.reacts) { picking = true }
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(Edge))
        if (p.notes.isEmpty()) Say("No comments yet", color = Quiet)
        for (n in p.notes) key(n.id) { Comment(p, n) }
    }
    Row(Modifier.fillMaxWidth().padding(12.dp).background(Panel, RoundedCornerShape(25.dp)).border(1.dp, Edge, RoundedCornerShape(25.dp)).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.Bottom) {
        Field(text, if (p.met) "Comment, for people you've met" else "Comment, for everyone nearby", Modifier.weight(1f), one = false, bare = true) { text = it }
        Box(Modifier.size(44.dp, 50.dp).alpha(if (text.isNotBlank()) 1f else 0.4f).clickable(text.isNotBlank() && !busy, role = Role.Button, onClick = ::send).semantics { contentDescription = "Send" }, Alignment.Center) {
            Box(Modifier.size(32.dp).background(p.color, CircleShape), Alignment.Center) { if (busy) CircularProgressIndicator(Modifier.size(18.dp), Ink, 2.dp) else Icon(Icons.Filled.ArrowUpward, null, Modifier.size(20.dp), Ink) }
        }
    }
}
/** Held down, one from someone else can be hidden. */
@Composable
private fun Comment(p: Pin, n: Note) = Box {
    var more by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().then(if (n.mine) Modifier else Modifier.pointerInput(n.id) { detectTapGestures(onLongPress = { more = true }) }.semantics { onLongClick("Hide") { more = true; true } }), Arrangement.spacedBy(2.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Say(if (n.mine) "You" else n.from, 15, if (n.mine) Paper else p.color, bold = true); Say(ago(n.at), 15, Quiet) }
        Say(n.text, 17)
    }
    var report by remember { mutableStateOf<Report?>(null) }
    report?.let { Reporting(it) { report = null } }
    DropdownMenu(more, { more = false }, containerColor = Raised) {
        fun hide() { more = false; Model.go { act { it.hideNote(n.id) } } }
        DropdownMenuItem({ Say(if (p.met) "Hide this comment" else "Hide everything from ${n.from}", 16, Coral, bold = true) }, ::hide)
        DropdownMenuItem({ Say("Report", 16, Coral, bold = true) }, { more = false; report = Report("comment", n.from, n.text, n.at, if (p.met) null else ::hide) })
    }
}

/** Point something out on the map, for people we've met or everyone nearby. Straight to the camera, with the words on the same screen. */
@Composable
fun Share(first: Spot, close: () -> Unit) = Full(close) {
    val c = LocalContext.current
    var spot by remember { mutableStateOf(first) }
    var text by remember { mutableStateOf("") }
    // As it goes to people we've met, and smaller for everyone, as every phone around carries that.
    var shots by remember { mutableStateOf<Pair<Shot, Shot>?>(null) }
    val lonely = Model.now.contacts.isEmpty()
    // To strangers too. None: still to be picked.
    var everyone by remember { mutableStateOf(if (!lonely) false else if (Model.publicOn) true else null) }
    // Strangers are off until asked for.
    var opening by remember { mutableStateOf(false) }
    val shot = if (everyone == true) shots?.second else shots?.first
    var busy by remember { mutableStateOf(false) }
    var allowed by remember { mutableStateOf(c.may(Manifest.permission.CAMERA)) }
    var back by remember { mutableStateOf(true) }
    val has = remember { c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }
    val both = remember { c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA) && c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_FRONT) }
    val (most, less) = remember { maxPhoto().toInt() to maxPinPhoto().toInt() }
    val shoot = remember { ImageCapture.Builder().setResolutionSelector(small()).build() }
    // Closed meanwhile: then the picture isn't wanted.
    val open = remember { booleanArrayOf(true) }
    DisposableEffect(Unit) { onDispose { open[0] = false } }
    fun use(load: (Int) -> Shot?) {
        busy = true
        Model.go {
            val s = withContext(Dispatchers.Default) { try { load(most)?.let { a -> load(less)?.let { a to it } } } catch (e: Exception) { null } catch (e: OutOfMemoryError) { null } }
            busy = false
            if (s != null) shots = s else say("That photo can't be used. Try another.")
        }
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed = it }
    LaunchedEffect(Unit) { if (!allowed && has) ask.launch(Manifest.permission.CAMERA) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { at -> if (at != null) use { shrink(c.applicationContext, at, it) } }
    // The square stays where it is when we walk on. "Where you are" comes along.
    Walked { now, was -> if (spot != Spot()) spot = spot.from(now, was) }
    val here = Model.here
    val can = has && allowed
    fun send() {
        val all = everyone ?: return
        val at = here?.let { squareAt(it.latitude, it.longitude, spot.east, spot.north) } ?: return
        val words = text.trim()
        val photo = shot?.file
        busy = true
        Model.go {
            act { it.pin(words, at, photo, all) }?.let { away ->
                say(if (all) "Shared with everyone nearby." else if (away == 0u) "Shared with the people you've met." else "Shared. $away of them can't be reached now, and get it if they come near within the hour.")
                close()
            }
            busy = false
        }
    }
    fun take() {
        busy = true
        shoot.takePicture(c.mainExecutor, object : ImageCapture.OnImageCapturedCallback() {
            override fun onCaptureSuccess(image: ImageProxy) {
                val turned = image.imageInfo.rotationDegrees.toFloat()
                val b = runCatching { image.toBitmap() }.getOrNull()
                image.close()
                if (open[0]) use { size -> b?.let { shrink(it, Matrix().apply { setRotate(turned) }, size) } }
            }
            override fun onError(exception: ImageCaptureException) { busy = false; Model.say("That didn't work. Try again.") }
        })
    }
    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp, vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Disc(Icons.Filled.Close, "Close", tap = close)
            Row(Modifier.weight(1f), Arrangement.Center, Alignment.CenterVertically) { Icon(Icons.Filled.LocationOn, null, Modifier.size(20.dp), Paper); Say(if (spot == Spot()) "Where you are" else words(spot) + " of you", 15, Paper, bold = true, modifier = Modifier.padding(start = 6.dp)) }
            if (shot == null && can && both) Disc(Icons.Filled.Cameraswitch, "Switch camera", !busy) { back = !back } else Spacer(Modifier.size(48.dp))
        }
        GoesTo()
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Audience("People you've met", Icons.Filled.People, everyone == false, Sky, !lonely) { everyone = false }
            Audience("Everyone nearby", Icons.Filled.Public, everyone == true, Lilac) { if (Model.publicOn) everyone = true else opening = true }
        }
        // All of what will be sent, with nothing cut off at the sides.
        Box(Modifier.weight(1f).fillMaxWidth(), Alignment.Center) {
            val s = shot
            if (s != null) Image(s.image.asImageBitmap(), "Photo to share", Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
            else if (can) Finder(back, shoot)
            else Say(if (has) "Turn on the camera for Crowdhum in Settings, or choose a photo." else "No camera here. Choose a photo, or just write something.", 16, Quiet)
            if (busy) CircularProgressIndicator(Modifier.size(40.dp), Paper)
        }
        if (here == null) Say("Your location is needed, so others know where this is. Turn it on from the map.", 15, Amber)
        Field(text, "Say something, like: Best peaches, $4", one = false) { text = it }
        if (shot != null) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(Modifier.width(130.dp)) { Big("Retake", Raised, Paper, on = !busy) { shots = null } }
            Box(Modifier.weight(1f)) { Big("Share", on = !busy && here != null && everyone != null) { send() } }
        } else Box(Modifier.fillMaxWidth().heightIn(min = 72.dp), Alignment.Center) {
            Box(Modifier.align(Alignment.CenterStart)) { Disc(Icons.Filled.PhotoLibrary, "Choose a photo", !busy) {
                Model.stepping = true
                try { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) } catch (e: Exception) { Model.stepping = false; Model.say("There's no app to choose photos with.") }
            } }
            if (can) Box(Modifier.size(72.dp).alpha(if (busy) 0.4f else 1f).border(4.dp, Paper, CircleShape).padding(8.dp).clip(CircleShape).background(Paper).clickable(!busy, role = Role.Button) { take() }.semantics { contentDescription = "Take a photo" })
            if (text.isNotBlank()) Box(Modifier.align(Alignment.CenterEnd)) { Small("Words only", Paper, Ink, on = !busy && here != null && everyone != null) { send() } }
        }
        Text(when (everyone) {
            null -> "You haven't met anyone yet. Meet someone first, or share with everyone nearby."
            true -> "Everyone nearby can see this for up to 3 hours. You can't take it back. Your name isn't on it, but a photo can show who you are."
            false -> "Only people you've met can see this, with your name on it, for up to 3 hours. You can't take it back."
        }, color = Quiet, fontSize = 13.sp, lineHeight = 18.sp, textAlign = TextAlign.Center)
    }
    if (opening) Ask("Share with everyone nearby?\n\nThis goes with the public chat: strangers see what you share, and you see what they do. You can turn that off in Settings.", "Turn on Public" to { Model.public(true); everyone = true }, ink = Sky) { opening = false }
}
@Composable
private fun RowScope.Audience(name: String, icon: ImageVector, on: Boolean, color: Color, can: Boolean = true, tap: () -> Unit) =
    Row(Modifier.weight(1f).heightIn(min = 46.dp).alpha(if (can) 1f else 0.4f).clip(CircleShape).background(if (on) color else Raised).selectable(on, can, Role.RadioButton, onClick = tap).padding(horizontal = 10.dp), Arrangement.Center, Alignment.CenterVertically) {
        Icon(icon, null, Modifier.size(18.dp), if (on) Ink else Paper); Say(name, 14, if (on) Ink else Paper, bold = true, modifier = Modifier.padding(start = 6.dp))
    }
@Composable
private fun Disc(icon: ImageVector, name: String, on: Boolean = true, tap: () -> Unit) = Box(Modifier.size(48.dp).clip(CircleShape).background(Raised).clickable(on, role = Role.Button, onClick = tap).semantics { contentDescription = name }, Alignment.Center) { Icon(icon, null, tint = Paper) }
private fun small() = ResolutionSelector.Builder().setResolutionStrategy(ResolutionStrategy(Size(1280, 960), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER)).build()

/** What the camera sees. Nothing it takes is saved on the phone. */
@Composable
private fun Finder(back: Boolean, shoot: ImageCapture) {
    val c = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val view = remember { PreviewView(c).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE; scaleType = PreviewView.ScaleType.FIT_CENTER } }
    DisposableEffect(owner, back) {
        var open = true
        val coming = ProcessCameraProvider.getInstance(c)
        coming.addListener({
            if (open) runCatching {
                val p = coming.get()
                val (one, other) = if (back) CameraSelector.DEFAULT_BACK_CAMERA to CameraSelector.DEFAULT_FRONT_CAMERA else CameraSelector.DEFAULT_FRONT_CAMERA to CameraSelector.DEFAULT_BACK_CAMERA
                p.unbindAll()
                p.bindToLifecycle(owner, if (p.hasCamera(one)) one else other, Preview.Builder().setResolutionSelector(small()).build().apply { surfaceProvider = view.surfaceProvider }, shoot)
            }.onFailure { Model.say("The camera didn't start.") }
        }, c.mainExecutor)
        onDispose { open = false; if (coming.isDone) runCatching { coming.get().unbindAll() } }
    }
    AndroidView({ view }, Modifier.fillMaxSize())
}

/** How a pin looks on the map: round, so nobody takes it for a warning. `name`: under it, for someone we've met. `more`: how many others are in the same place. `d`: dots in one dp. */
fun pinImage(photo: Bitmap?, color: Color, name: String, more: Int, d: Float): Bitmap {
    val side = 50 * d
    val label = if (name.length > 12) name.take(11) + "\u2026" else name
    val long = Paint().apply { textSize = 12 * d; typeface = Typeface.DEFAULT_BOLD }.measureText(label)
    val wide = maxOf(58 * d, if (label.isEmpty()) 0f else long + 16 * d)
    val out = Bitmap.createBitmap(wide.toInt(), ((if (label.isEmpty()) 58 else 78) * d).toInt(), Bitmap.Config.ARGB_8888)
    val c = Canvas(out)
    val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    val mid = 29 * d
    val x = wide / 2
    fun disc(x: Float, y: Float, r: Float, color: Color) { p.shader = null; p.color = color.toArgb(); c.drawCircle(x, y, r, p) }
    fun write(t: String, size: Float, x: Float, y: Float, ink: Color = Ink) {
        p.shader = null; p.color = ink.toArgb(); p.textSize = size; p.textAlign = Paint.Align.CENTER; p.typeface = Typeface.DEFAULT_BOLD
        c.drawText(t, x, y - (p.ascent() + p.descent()) / 2, p)
    }
    disc(x, mid, side / 2 + 2 * d, Ink)
    disc(x, mid, side / 2, color)
    if (photo != null) {
        val r = side / 2 - 3 * d
        val k = maxOf(2 * r / photo.width, 2 * r / photo.height)
        p.color = 0xFF000000.toInt()
        p.shader = BitmapShader(photo, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply { setLocalMatrix(Matrix().apply { setScale(k, k); postTranslate(x - photo.width * k / 2, mid - photo.height * k / 2) }) }
        c.drawCircle(x, mid, r, p)
    } else write("\u2605", 26 * d, x, mid)
    if (label.isNotEmpty()) {
        p.shader = null; p.color = Ink.copy(alpha = 0.85f).toArgb()
        c.drawRoundRect(x - long / 2 - 7 * d, 58 * d, x + long / 2 + 7 * d, 77 * d, 9.5f * d, 9.5f * d, p)
        write(label, 12 * d, x, 67.5f * d, Paper)
    }
    if (more > 0) { disc(x + 18 * d, 11 * d, 11 * d, Ink); disc(x + 18 * d, 11 * d, 9 * d, color); write("${more + 1}", 12 * d, x + 18 * d, 11 * d) }
    return out
}
