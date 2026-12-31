package io.github.thachp.murmur

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.*
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import androidx.compose.ui.viewinterop.AndroidView
import com.google.zxing.*
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import com.google.zxing.qrcode.QRCodeWriter
import java.util.concurrent.Executors

@Composable
fun Qr(text: String, size: Int) {
    val m = remember(text) { QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 0, 0, mapOf(EncodeHintType.MARGIN to 0)) }
    Canvas(Modifier.size(size.dp).background(Color.White, RoundedCornerShape(14.dp)).padding(16.dp).semantics { contentDescription = "QR code" }) {
        val s = this.size.width / m.width
        // A hair bigger, or thin light lines show between the squares.
        for (y in 0 until m.height) for (x in 0 until m.width) if (m[x, y]) drawRect(Color.Black, Offset(x * s, y * s), androidx.compose.ui.geometry.Size(s + 0.5f, s + 0.5f))
    }
}

/** The camera, looking for QR codes, or why there isn't one. */
@Composable
fun Lens(seen: (String) -> Unit) {
    val c = LocalContext.current
    var may by remember { mutableStateOf(c.may(Manifest.permission.CAMERA)) }
    var asked by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { may = it; asked = true }
    val has = remember { c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }
    Box(Modifier.fillMaxSize().background(Panel), Alignment.Center) {
        when {
            !has -> Say("No camera here", color = Quiet)
            may -> Camera(seen)
            asked -> Column(Modifier.padding(30.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) { Say("Turn on the camera for Crowdhum in Settings.", color = Paper); Small("Open Settings") { c.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", c.packageName, null))) } }
            else -> LaunchedEffect(Unit) { ask.launch(Manifest.permission.CAMERA) }
        }
        Canvas(Modifier.size(230.dp)) {
            val (w, l) = size.width to size.width * 0.2f
            for ((x, y, dx, dy) in listOf(listOf(0f, 0f, l, l), listOf(w, 0f, -l, l), listOf(w, w, -l, -l), listOf(0f, w, l, -l)))
                drawPath(Path().apply { moveTo(x, y + dy); lineTo(x, y); lineTo(x + dx, y) }, Sky, style = Stroke(5.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

@Composable
private fun Camera(seen: (String) -> Unit) {
    val c = LocalContext.current
    val owner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    val now by rememberUpdatedState(seen)
    val back = remember { Executors.newSingleThreadExecutor() }
    val view = remember { PreviewView(c).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE } }
    DisposableEffect(owner) {
        val ready = ProcessCameraProvider.getInstance(c)
        val main = c.mainExecutor
        var gone = false
        ready.addListener({
            if (gone) return@addListener
            val look = ImageAnalysis.Builder().setResolutionSelector(ResolutionSelector.Builder().setResolutionStrategy(ResolutionStrategy(Size(1280, 720), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER)).build()).build()
            val reader = QRCodeReader()
            var last = ""
            look.setAnalyzer(back) { image ->
                val t = image.use { runCatching { reader.decode(BinaryBitmap(HybridBinarizer(it.light()))).text }.getOrNull() }
                reader.reset()
                if (t != null && t != last) { last = t; main.execute { now(t) } }
            }
            runCatching {
                val p = ready.get()
                p.unbindAll()
                p.bindToLifecycle(owner, if (p.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA)) CameraSelector.DEFAULT_BACK_CAMERA else CameraSelector.DEFAULT_FRONT_CAMERA, Preview.Builder().build().apply { surfaceProvider = view.surfaceProvider }, look)
            }.onFailure { Model.say("The camera didn't start.") }
        }, main)
        onDispose { gone = true; if (ready.isDone) runCatching { ready.get().unbindAll() }; back.shutdown() }
    }
    AndroidView({ view }, Modifier.fillMaxSize())
}
/** Only the brightness, which is all a QR code needs. */
private fun ImageProxy.light(): LuminanceSource {
    val p = planes[0]
    val b = ByteArray(p.buffer.remaining()).also { p.buffer.get(it) }
    return PlanarYUVLuminanceSource(b, p.rowStride, b.size / p.rowStride, 0, 0, minOf(width, p.rowStride), minOf(height, b.size / p.rowStride), false)
}
