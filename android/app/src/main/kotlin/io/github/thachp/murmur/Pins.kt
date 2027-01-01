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
import androidx.compose.material.icons.filled.Cameraswitch
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.PhotoLibrary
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
import uniffi.murmur_phone.maxPinPhoto
import uniffi.murmur_phone.squareAt

val Lilac = Color(0xFFC7A6FF)

/** What people point out on the map. Strangers can, so it goes with the public chat. */
val Model.social get() = publicOn && !highRisk
val Model.pins: List<Pin> get() = if (social) now.pins else listOf()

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

/** Something nice at a place, and who pointed it out. */
@Composable
fun PinCard(p: Pin) {
    var large by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(16.dp)
    val image = PinShots.all[p.id]
    Row(Modifier.fillMaxWidth().clip(shape).background(Panel).border(1.dp, Lilac.copy(alpha = 0.5f), shape).padding(14.dp), Arrangement.spacedBy(12.dp)) {
        val f = p.photo
        if (f == null) Box(Modifier.size(46.dp).background(Lilac.copy(alpha = 0.16f), CircleShape), Alignment.Center) { Icon(Icons.Filled.Star, null, Modifier.size(24.dp), Lilac) }
        else if (image != null) Image(image.asImageBitmap(), "Photo, open it", Modifier.size(84.dp).clip(RoundedCornerShape(12.dp)).clickable(role = Role.Button) { large = true }, contentScale = ContentScale.Crop)
        else Column(Modifier.size(84.dp).background(Raised, RoundedCornerShape(12.dp)), Arrangement.spacedBy(6.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
            if (f.lost) { Icon(Icons.Filled.BrokenImage, null, Modifier.size(24.dp), Quiet); Say("Didn't arrive", 12, Quiet) }
            else { LinearProgressIndicator({ f.have.toFloat() / maxOf(1f, f.of.toFloat()) }, Modifier.width(52.dp), color = Lilac); Say("Arriving", 12, Quiet) }
        }
        Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
            if (p.text.isNotEmpty()) Say(p.text, 17, bold = true)
            Say(Where.away(p.square)?.words?.let { if (it == "here") "Right here" else it } ?: "Place unknown", 15, bold = true)
            Say("${if (p.mine) "Shared by you" else p.from}, ${ago(p.at)}", 15, Quiet)
            if (f != null && f.sending > 0u) Say("Sending. Keep Crowdhum open for a moment.", 13, Quiet)
        }
        Box {
            Box(Modifier.size(44.dp).clip(CircleShape).clickable(role = Role.Button) { more = true }.semantics { contentDescription = "More about this" }, Alignment.Center) { Icon(Icons.Filled.MoreHoriz, null, tint = Quiet) }
            DropdownMenu(more, { more = false }, containerColor = Raised) {
                fun hide(all: Boolean) { more = false; Model.go { act { it.hidePin(p.id, all) } } }
                DropdownMenuItem({ Say("Hide this", 16, bold = true) }, { hide(false) })
                if (!p.mine) DropdownMenuItem({ Say("Hide everything from ${p.from}", 16, Coral, bold = true) }, { hide(true) })
            }
        }
    }
    if (large && image != null) Large(image) { large = false }
}

/** Point something out on the map, for everyone nearby. Straight to the camera, with the words on the same screen. */
@Composable
fun Share(first: Spot, close: () -> Unit) = Full(close) {
    val c = LocalContext.current
    var spot by remember { mutableStateOf(first) }
    var text by remember { mutableStateOf("") }
    var shot by remember { mutableStateOf<Shot?>(null) }
    var busy by remember { mutableStateOf(false) }
    var allowed by remember { mutableStateOf(c.may(Manifest.permission.CAMERA)) }
    var back by remember { mutableStateOf(true) }
    val has = remember { c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }
    val both = remember { c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA) && c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_FRONT) }
    val most = remember { maxPinPhoto().toInt() }
    val shoot = remember { ImageCapture.Builder().setResolutionSelector(small()).build() }
    // Closed meanwhile: then the picture isn't wanted.
    val open = remember { booleanArrayOf(true) }
    DisposableEffect(Unit) { onDispose { open[0] = false } }
    fun use(load: () -> Shot?) {
        busy = true
        Model.go {
            val s = withContext(Dispatchers.Default) { try { load() } catch (e: Exception) { null } catch (e: OutOfMemoryError) { null } }
            busy = false
            if (s != null) shot = s else say("That photo can't be used. Try another.")
        }
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed = it }
    LaunchedEffect(Unit) { if (!allowed && has) ask.launch(Manifest.permission.CAMERA) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { at -> if (at != null) use { shrink(c.applicationContext, at, most) } }
    // The square stays where it is when we walk on. "Where you are" comes along.
    Walked { now, was -> if (spot != Spot()) spot = spot.from(now, was) }
    val here = Model.here
    val can = has && allowed
    fun send() {
        val at = here?.let { squareAt(it.latitude, it.longitude, spot.east, spot.north) } ?: return
        val words = text.trim()
        val photo = shot?.file
        busy = true
        Model.go { if (act { it.pin(words, at, photo) } != null) { say("Shared with everyone nearby."); close() }; busy = false }
    }
    fun take() {
        busy = true
        shoot.takePicture(c.mainExecutor, object : ImageCapture.OnImageCapturedCallback() {
            override fun onCaptureSuccess(image: ImageProxy) {
                val turned = image.imageInfo.rotationDegrees.toFloat()
                val b = runCatching { image.toBitmap() }.getOrNull()
                image.close()
                if (open[0]) use { b?.let { shrink(it, Matrix().apply { setRotate(turned) }, most) } }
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
            Box(Modifier.width(130.dp)) { Big("Retake", Raised, Paper, on = !busy) { shot = null } }
            Box(Modifier.weight(1f)) { Big("Share", on = !busy && here != null) { send() } }
        } else Box(Modifier.fillMaxWidth().heightIn(min = 72.dp), Alignment.Center) {
            Box(Modifier.align(Alignment.CenterStart)) { Disc(Icons.Filled.PhotoLibrary, "Choose a photo", !busy) {
                Model.stepping = true
                try { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) } catch (e: Exception) { Model.stepping = false; Model.say("There's no app to choose photos with.") }
            } }
            if (can) Box(Modifier.size(72.dp).alpha(if (busy) 0.4f else 1f).border(4.dp, Paper, CircleShape).padding(8.dp).clip(CircleShape).background(Paper).clickable(!busy, role = Role.Button) { take() }.semantics { contentDescription = "Take a photo" })
            if (text.isNotBlank()) Box(Modifier.align(Alignment.CenterEnd)) { Small("Words only", Paper, Ink, on = !busy && here != null) { send() } }
        }
        Text("Everyone nearby can see this for up to 3 hours. You can't take it back. Your name isn't on it, but a photo can show who you are.", color = Quiet, fontSize = 13.sp, lineHeight = 18.sp, textAlign = TextAlign.Center)
    }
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

/** How a pin looks on the map: round, so nobody takes it for a warning. `more`: how many others are in the same place. `d`: dots in one dp. */
fun pinImage(photo: Bitmap?, more: Int, d: Float): Bitmap {
    val side = 50 * d
    val out = Bitmap.createBitmap((58 * d).toInt(), (58 * d).toInt(), Bitmap.Config.ARGB_8888)
    val c = Canvas(out)
    val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    val mid = 29 * d
    fun disc(x: Float, y: Float, r: Float, color: Color) { p.shader = null; p.color = color.toArgb(); c.drawCircle(x, y, r, p) }
    fun write(t: String, size: Float, x: Float, y: Float) {
        p.shader = null; p.color = Ink.toArgb(); p.textSize = size; p.textAlign = Paint.Align.CENTER; p.typeface = Typeface.DEFAULT_BOLD
        c.drawText(t, x, y - (p.ascent() + p.descent()) / 2, p)
    }
    disc(mid, mid, side / 2 + 2 * d, Ink)
    disc(mid, mid, side / 2, Lilac)
    if (photo != null) {
        val r = side / 2 - 3 * d
        val k = maxOf(2 * r / photo.width, 2 * r / photo.height)
        p.color = 0xFF000000.toInt()
        p.shader = BitmapShader(photo, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply { setLocalMatrix(Matrix().apply { setScale(k, k); postTranslate(mid - photo.width * k / 2, mid - photo.height * k / 2) }) }
        c.drawCircle(mid, mid, r, p)
    } else write("\u2605", 26 * d, mid, mid)
    if (more > 0) { disc(47 * d, 11 * d, 11 * d, Ink); disc(47 * d, 11 * d, 9 * d, Lilac); write("${more + 1}", 12 * d, 47 * d, 11 * d) }
    return out
}
