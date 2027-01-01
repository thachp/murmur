package io.github.thachp.murmur

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.graphics.Paint
import android.media.ExifInterface
import android.net.Uri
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
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.BrokenImage
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Photo as PhotoIcon
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Videocam
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.murmur_phone.Line
import uniffi.murmur_phone.Photo
import uniffi.murmur_phone.maxPhoto
import uniffi.murmur_phone.videoSeconds
import java.io.ByteArrayOutputStream

/** A photo or video about to be sent, already as small as it will travel. `image`: of a video, its first picture. `cut`: it was longer than what gets sent. */
class Shot(val file: ByteArray, val image: Bitmap, val video: Boolean = false, val cut: Boolean = false)

/** Drawn anew at a small size, so nothing else in the file comes along. The core strips it again. */
private fun shrink(from: Bitmap, turn: Matrix, most: Int): Shot? {
    for ((side, quality) in listOf(960 to 50, 800 to 45, 800 to 30, 640 to 40, 640 to 25, 480 to 30, 360 to 30, 240 to 20)) {
        val s = minOf(1f, side.toFloat() / maxOf(from.width, from.height))
        val m = Matrix(turn).apply { postScale(s, s) }
        val box = android.graphics.RectF(0f, 0f, from.width.toFloat(), from.height.toFloat())
        m.mapRect(box)
        m.postTranslate(-box.left, -box.top)
        val small = Bitmap.createBitmap(maxOf(1, box.width().toInt()), maxOf(1, box.height().toInt()), Bitmap.Config.ARGB_8888)
        android.graphics.Canvas(small).apply { drawColor(android.graphics.Color.WHITE); drawBitmap(from, m, Paint(Paint.FILTER_BITMAP_FLAG)) }
        val out = ByteArrayOutputStream()
        if (small.compress(Bitmap.CompressFormat.JPEG, quality, out) && out.size() <= most) return Shot(out.toByteArray(), small)
    }
    return null
}
private fun shrink(c: Context, at: Uri, most: Int): Shot? {
    val b = c.contentResolver.openInputStream(at)?.use { it.readBytes() } ?: return null
    // Its size first, so a huge picture is never opened whole.
    val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(b, 0, b.size, o)
    if (o.outWidth <= 0 || o.outHeight <= 0) return null
    var less = 1
    while (maxOf(o.outWidth, o.outHeight) / (less * 2) >= 960) less *= 2
    val image = BitmapFactory.decodeByteArray(b, 0, b.size, BitmapFactory.Options().apply { inSampleSize = less }) ?: return null
    val turn = Matrix()
    when (runCatching { ExifInterface(b.inputStream()).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1) }.getOrDefault(1)) {
        2 -> turn.setScale(-1f, 1f)
        3 -> turn.setRotate(180f)
        4 -> turn.setScale(1f, -1f)
        5 -> { turn.setRotate(90f); turn.postScale(-1f, 1f) }
        6 -> turn.setRotate(90f)
        7 -> { turn.setRotate(-90f); turn.postScale(-1f, 1f) }
        8 -> turn.setRotate(-90f)
    }
    return shrink(image, turn, most)
}

/** The button in the text box. `name`: written out, where it isn't in one. Only photos there. `most`: bytes, if not as much as to someone we've met. */
@Composable
fun Attach(name: String? = null, most: Int = maxPhoto().toInt(), took: (Shot) -> Unit) {
    val c = LocalContext.current
    val now by rememberUpdatedState(took)
    var asking by remember { mutableStateOf(false) }
    var snapping by remember { mutableStateOf(false) }
    var filming by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    fun use(load: () -> Shot?) {
        busy = true
        val to = now
        Model.go {
            val s = withContext(Dispatchers.Default) { try { load() } catch (e: Exception) { null } catch (e: OutOfMemoryError) { null } }
            busy = false
            if (s != null) to(s) else say("That photo can't be used. Try another.")
        }
    }
    /** `done`: called once it isn't needed any more. */
    fun useFilm(at: Uri, done: () -> Unit = {}) {
        busy = true
        val to = now
        Model.go {
            val s = try { squeeze(c.applicationContext, at) } catch (e: Exception) { null } finally { done(); busy = false }
            if (s != null) to(s) else say("That video can't be used. Try another.")
        }
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { at ->
        if (at == null) return@rememberLauncherForActivityResult
        if (c.contentResolver.getType(at)?.startsWith("video/") == true) useFilm(at) else use { shrink(c.applicationContext, at, most) }
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { if (it) snapping = true else Model.say("Turn on the camera for Crowdhum in Settings.") }
    // Without the microphone it's recorded without sound.
    val askBoth = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { if (c.may(Manifest.permission.CAMERA)) filming = true else Model.say("Turn on the camera for Crowdhum in Settings.") }
    val has = remember { c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }
    Box(if (name != null) Modifier.fillMaxWidth() else Modifier.size(width = 40.dp, height = 50.dp).clip(CircleShape).clickable(!busy, role = Role.Button) { asking = true }.semantics { contentDescription = "Send a photo or video" }, Alignment.Center) {
        if (name != null) Big(if (busy) "One moment..." else name, Raised, Paper, on = !busy) { asking = true }
        else if (busy) CircularProgressIndicator(Modifier.size(22.dp), Quiet) else Icon(Icons.Filled.PhotoIcon, null, Modifier.size(26.dp), Quiet)
        DropdownMenu(asking, { asking = false }, containerColor = Raised) {
            if (has) DropdownMenuItem({ Say("Take a photo", 16, Paper, bold = true) }, { asking = false; if (c.may(Manifest.permission.CAMERA)) snapping = true else ask.launch(Manifest.permission.CAMERA) })
            if (has && name == null) DropdownMenuItem({ Say("Record ${videoSeconds()} seconds", 16, Paper, bold = true) }, {
                asking = false
                if (c.may(Manifest.permission.CAMERA) && c.may(Manifest.permission.RECORD_AUDIO)) filming = true else askBoth.launch(arrayOf(Manifest.permission.CAMERA, Manifest.permission.RECORD_AUDIO))
            })
            DropdownMenuItem({ Say(if (name == null) "Choose a photo or video" else "Choose a photo", 16, Paper, bold = true) }, {
                asking = false
                Model.stepping = true
                try { pick.launch(PickVisualMediaRequest(if (name == null) ActivityResultContracts.PickVisualMedia.ImageAndVideo else ActivityResultContracts.PickVisualMedia.ImageOnly)) } catch (e: Exception) { Model.stepping = false; Model.say("There's no app here to choose photos with.") }
            })
        }
    }
    if (filming) Filming({ filming = false }) { f -> filming = false; useFilm(Uri.fromFile(f)) { f.delete() } }
    if (snapping) Shutter({ snapping = false }) { image, turned ->
        snapping = false
        use { shrink(image, Matrix().apply { setRotate(turned.toFloat()) }, most) }
    }
}

/** Our own camera, so the picture is never saved on the phone or seen by another app. */
@Composable
private fun Shutter(close: () -> Unit, took: (Bitmap, Int) -> Unit) = Over("Take a photo", close) {
    val c = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val view = remember { PreviewView(c).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE } }
    val shoot = remember { ImageCapture.Builder().setResolutionSelector(ResolutionSelector.Builder().setResolutionStrategy(ResolutionStrategy(Size(1280, 960), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER)).build()).build() }
    var ready by remember { mutableStateOf(false) }
    // Closed meanwhile: then the picture isn't wanted.
    val open = remember { booleanArrayOf(true) }
    DisposableEffect(owner) {
        val coming = ProcessCameraProvider.getInstance(c)
        coming.addListener({
            if (!open[0]) return@addListener
            runCatching {
                val p = coming.get()
                p.unbindAll()
                p.bindToLifecycle(owner, if (p.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA)) CameraSelector.DEFAULT_BACK_CAMERA else CameraSelector.DEFAULT_FRONT_CAMERA, Preview.Builder().build().apply { surfaceProvider = view.surfaceProvider }, shoot)
                ready = true
            }.onFailure { Model.say("The camera didn't start.") }
        }, c.mainExecutor)
        onDispose { open[0] = false; if (coming.isDone) runCatching { coming.get().unbindAll() } }
    }
    Box(Modifier.weight(1f).fillMaxWidth()) { AndroidView({ view }, Modifier.fillMaxSize()) }
    Box(Modifier.fillMaxWidth().padding(vertical = 24.dp), Alignment.Center) {
        Box(Modifier.size(76.dp).alpha(if (ready) 1f else 0.4f).border(4.dp, Paper, CircleShape).padding(8.dp).clip(CircleShape).background(Paper).clickable(ready, role = Role.Button) {
            ready = false
            shoot.takePicture(c.mainExecutor, object : ImageCapture.OnImageCapturedCallback() {
                override fun onCaptureSuccess(image: ImageProxy) {
                    val turned = image.imageInfo.rotationDegrees
                    val b = runCatching { image.toBitmap() }.getOrNull()
                    image.close()
                    if (!open[0]) return
                    if (b != null) took(b, turned) else { ready = true; Model.say("That didn't work. Try again.") }
                }
                override fun onError(exception: ImageCaptureException) { ready = true; Model.say("That didn't work. Try again.") }
            })
        }.semantics { contentDescription = "Take the photo" })
    }
}

/** What's about to be sent, and to whom. */
@Composable
fun Waiting(shot: Shot, whom: String, drop: () -> Unit) = Row(Modifier.padding(start = 20.dp, end = 8.dp, top = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
    Box(contentAlignment = Alignment.Center) {
        Image(shot.image.asImageBitmap(), if (shot.video) "Video to send" else "Photo to send", Modifier.size(72.dp).clip(RoundedCornerShape(12.dp)), contentScale = ContentScale.Crop)
        if (shot.video) Play(32)
    }
    Column(Modifier.weight(1f)) { Say(whom, 15, Quiet); if (shot.cut) Say("Only the first ${videoSeconds()} seconds", 15, Quiet) }
    Box(Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button, onClick = drop).semantics { contentDescription = if (shot.video) "Don't send this video" else "Don't send this photo" }, Alignment.Center) { Icon(Icons.Filled.Close, null, Modifier.size(20.dp), Quiet) }
}

@Composable
private fun Play(size: Int) = Box(Modifier.size(size.dp).background(Raised.copy(alpha = 0.85f), CircleShape), Alignment.Center) { Icon(Icons.Filled.PlayArrow, null, Modifier.size((size * 0.6).dp), Paper) }

/** A photo or video in the chat, or how much of it is here. `shown`: called with it, once it's here, and with the video if it is one. */
@Composable
fun Picture(l: Line, p: Photo, shown: (Bitmap, ByteArray?) -> Unit) {
    val what = if (p.video) "video" else "photo"
    val here = p.have == p.of
    val ink = if (l.mine) OnSky else Paper
    var image by remember(l.id) { mutableStateOf<Bitmap?>(null) }
    var broken by remember(l.id) { mutableStateOf(false) }
    LaunchedEffect(l.id, here) {
        if (!here || image != null) return@LaunchedEffect
        val b = Model.photo(l.id)
        image = withContext(Dispatchers.Default) { b?.let { if (p.video) firstPicture(it) else BitmapFactory.decodeByteArray(it, 0, it.size) } }
        broken = image == null
        image?.let { shown(it, if (p.video) b else null) }
    }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        val i = image
        if (i != null) Box(contentAlignment = Alignment.Center) { Image(i.asImageBitmap(), if (p.video) "Video" else "Photo", Modifier.widthIn(max = 240.dp).heightIn(max = 300.dp).aspectRatio(i.width.toFloat() / i.height, i.height > i.width).clip(RoundedCornerShape(12.dp))); if (p.video) Play(56) }
        else Column(Modifier.size(width = 200.dp, height = 150.dp), Arrangement.spacedBy(10.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
            Icon(if (p.lost || broken) Icons.Filled.BrokenImage else if (p.video) Icons.Filled.Videocam else Icons.Filled.PhotoIcon, null, Modifier.size(32.dp), ink)
            if (broken) Say("This $what can't be shown", 15, ink)
            else if (p.lost) Say(if (l.mine) "This $what is gone" else "This $what didn't fully arrive", 15, ink)
            else if (!here) { Say(if (p.video) "Video arriving" else "Photo arriving", 15, ink); LinearProgressIndicator({ p.have.toFloat() / p.of.toFloat() }, Modifier.width(130.dp)) }
        }
        if (p.sending > 0u) Say(if (p.video) "Sending. Stay close for about a minute." else "Sending. Stay close for a few seconds.", 13, ink)
    }
}

/** The whole screen for one photo or video. */
@Composable
fun Large(image: Bitmap, film: ByteArray? = null, close: () -> Unit) = Full(close) {
    Box(Modifier.fillMaxSize()) {
        if (film != null) Reel(film, image.width.toFloat() / image.height, Modifier.fillMaxSize())
        else Image(image.asImageBitmap(), "Photo", Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
        if (Model.highRisk) Box(Modifier.align(Alignment.TopStart).padding(16.dp)) { HoldToWipe() }
        Box(Modifier.align(Alignment.TopEnd).padding(16.dp).size(48.dp).clip(CircleShape).background(Raised).clickable(role = Role.Button, onClick = close).semantics { contentDescription = "Close" }, Alignment.Center) { Icon(Icons.Filled.Close, null, tint = Color.White) }
    }
}
