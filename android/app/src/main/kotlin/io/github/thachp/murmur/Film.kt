package io.github.thachp.murmur

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.SurfaceTexture
import android.media.AudioAttributes
import android.media.MediaDataSource
import android.media.MediaMetadataRetriever
import android.media.MediaPlayer
import android.net.Uri
import android.view.Surface
import android.view.TextureView
import androidx.annotation.OptIn
import androidx.camera.core.CameraSelector
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.video.FallbackStrategy
import androidx.camera.video.FileOutputOptions
import androidx.camera.video.Quality
import androidx.camera.video.QualitySelector
import androidx.camera.video.Recorder
import androidx.camera.video.Recording
import androidx.camera.video.VideoCapture
import androidx.camera.video.VideoRecordEvent
import androidx.camera.view.PreviewView
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Replay
import androidx.compose.material3.Icon
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.audio.ChannelMixingAudioProcessor
import androidx.media3.common.audio.ChannelMixingMatrix
import androidx.media3.common.audio.SonicAudioProcessor
import androidx.media3.common.util.UnstableApi
import androidx.media3.effect.FrameDropEffect
import androidx.media3.effect.Presentation
import androidx.media3.transformer.AudioEncoderSettings
import androidx.media3.transformer.Composition
import androidx.media3.transformer.DefaultEncoderFactory
import androidx.media3.transformer.EditedMediaItem
import androidx.media3.transformer.EditedMediaItemSequence
import androidx.media3.transformer.Effects
import androidx.media3.transformer.ExportException
import androidx.media3.transformer.ExportResult
import androidx.media3.transformer.Transformer
import androidx.media3.transformer.VideoEncoderSettings
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import uniffi.murmur_phone.maxVideo
import uniffi.murmur_phone.videoSeconds
import java.io.File
import kotlin.coroutines.resume

private const val NAME = "film"
fun scrap(c: Context) = File.createTempFile(NAME, ".mp4", c.cacheDir)
/** Videos and voice messages left behind if the app was stopped halfway. */
fun sweepFilms(c: Context) { c.cacheDir.listFiles()?.filter { it.name.startsWith(NAME) && it.name.endsWith(".mp4") }?.forEach { it.delete() } }

/** A video in memory, so it never lies around on the phone unencrypted. */
class Kept(val b: ByteArray) : MediaDataSource() {
    override fun getSize() = b.size.toLong()
    override fun readAt(at: Long, to: ByteArray, from: Int, n: Int): Int {
        if (at >= b.size) return -1
        val some = minOf(n.toLong(), b.size - at).toInt()
        b.copyInto(to, from, at.toInt(), at.toInt() + some)
        return some
    }
    override fun close() {}
}
/** Its first picture. */
fun firstPicture(film: ByteArray): Bitmap? {
    val r = MediaMetadataRetriever()
    return try { r.setDataSource(Kept(film)); r.getFrameAtTime(0) } catch (e: Exception) { null } finally { runCatching { r.release() } }
}

/** The first seconds of a video, small enough to go by Bluetooth: a little picture, 15 times a second, with sound.
 *  The core then takes everything out that isn't picture or sound. Call it on the screen's thread. */
suspend fun squeeze(c: Context, from: Uri): Shot? {
    val (length, wide, tall) = withContext(Dispatchers.IO) {
        val r = MediaMetadataRetriever()
        try {
            r.setDataSource(c, from)
            fun n(key: Int) = r.extractMetadata(key)?.toLongOrNull() ?: 0
            val (w, h) = n(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH) to n(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)
            val turned = n(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION) % 180 != 0L
            Triple(n(MediaMetadataRetriever.METADATA_KEY_DURATION), if (turned) h else w, if (turned) w else h)
        } catch (e: Exception) { Triple(0L, 0L, 0L) } finally { runCatching { r.release() } }
    }
    if (length < 300 || wide <= 0 || tall <= 0) return null
    val most = videoSeconds().toLong() * 1000
    // Busy pictures can come out bigger than asked for, so again with less.
    for ((side, rate) in listOf(320 to 82_000, 320 to 58_000, 256 to 38_000, 192 to 22_000)) {
        val s = minOf(1.0, side.toDouble() / maxOf(wide, tall))
        // Video is stored in blocks of 16.
        fun fit(n: Long) = maxOf(16, Math.round(n * s / 16).toInt() * 16)
        val to = scrap(c)
        try {
            if (!encode(c, from, to, minOf(most, length), fit(wide), fit(tall), rate)) continue
            val b = withContext(Dispatchers.IO) { to.readBytes() }
            if (b.size > maxVideo().toInt()) continue
            return Shot(b, withContext(Dispatchers.Default) { firstPicture(b) } ?: return null, video = true, cut = length > most + 500)
        } finally { to.delete() }
    }
    return null
}

@OptIn(UnstableApi::class)
private suspend fun encode(c: Context, from: Uri, to: File, length: Long, wide: Int, tall: Int, rate: Int): Boolean = suspendCancellableCoroutine { k ->
    val item = MediaItem.Builder().setUri(from).setClippingConfiguration(MediaItem.ClippingConfiguration.Builder().setEndPositionMs(length).build()).build()
    val one = ChannelMixingAudioProcessor().apply { for (n in 1..2) putChannelMixingMatrix(ChannelMixingMatrix.create(n, 1)) }
    val slow = SonicAudioProcessor().apply { setOutputSampleRateHz(16_000) }
    val edited = EditedMediaItem.Builder(item).setEffects(Effects(listOf(one, slow), listOf(FrameDropEffect.createDefaultFrameDropEffect(15f), Presentation.createForWidthAndHeight(wide, tall, Presentation.LAYOUT_STRETCH_TO_FIT)))).build()
    val t = Transformer.Builder(c)
        .setVideoMimeType(MimeTypes.VIDEO_H264).setAudioMimeType(MimeTypes.AUDIO_AAC)
        .setEncoderFactory(DefaultEncoderFactory.Builder(c)
            .setRequestedVideoEncoderSettings(VideoEncoderSettings.Builder().setBitrate(rate).setiFrameIntervalSeconds(5f).build())
            .setRequestedAudioEncoderSettings(AudioEncoderSettings.Builder().setBitrate(20_000).build()).build())
        .addListener(object : Transformer.Listener {
            override fun onCompleted(composition: Composition, result: ExportResult) { if (k.isActive) k.resume(true) }
            override fun onError(composition: Composition, result: ExportResult, e: ExportException) { if (k.isActive) k.resume(false) }
        }).build()
    k.invokeOnCancellation { runCatching { t.cancel() } }
    // Bright HDR recordings would come out gray.
    val all = Composition.Builder(EditedMediaItemSequence.Builder(edited).build()).setHdrMode(Composition.HDR_MODE_TONE_MAP_HDR_TO_SDR_USING_OPEN_GL).build()
    try { t.start(all, to.path) } catch (e: Exception) { if (k.isActive) k.resume(false) }
}

/** Our own camera, filming, so the video is never saved with the phone's own or seen by another app. */
@SuppressLint("MissingPermission")
@Composable
fun Filming(close: () -> Unit, took: (File) -> Unit) = Over("Record a video", close) {
    val c = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val most = remember { videoSeconds().toInt() }
    val view = remember { PreviewView(c).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE } }
    val film = remember { VideoCapture.withOutput(Recorder.Builder().setQualitySelector(QualitySelector.from(Quality.SD, FallbackStrategy.higherQualityOrLowerThan(Quality.SD))).build()) }
    var ready by remember { mutableStateOf(false) }
    var going by remember { mutableStateOf<Recording?>(null) }
    var left by remember { mutableIntStateOf(most) }
    val open = remember { booleanArrayOf(true) }
    DisposableEffect(owner) {
        val coming = ProcessCameraProvider.getInstance(c)
        coming.addListener({
            if (!open[0]) return@addListener
            runCatching {
                val p = coming.get()
                p.unbindAll()
                p.bindToLifecycle(owner, if (p.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA)) CameraSelector.DEFAULT_BACK_CAMERA else CameraSelector.DEFAULT_FRONT_CAMERA, Preview.Builder().build().apply { surfaceProvider = view.surfaceProvider }, film)
                ready = true
            }.onFailure { Model.say("The camera didn't start.") }
        }, c.mainExecutor)
        onDispose { open[0] = false; going?.stop(); if (coming.isDone) runCatching { coming.get().unbindAll() } }
    }
    LaunchedEffect(going) {
        val r = going ?: return@LaunchedEffect
        for (n in most downTo 1) { left = n; delay(1000) }
        // A little more, as it starts with a delay. What's over is cut off.
        delay(300)
        r.stop()
    }
    fun start() {
        val to = scrap(c)
        var r = film.output.prepareRecording(c, FileOutputOptions.Builder(to).build())
        if (c.may(Manifest.permission.RECORD_AUDIO)) r = r.withAudioEnabled()
        going = r.start(c.mainExecutor) { e ->
            if (e !is VideoRecordEvent.Finalize) return@start
            going = null
            left = most
            // Closed meanwhile: then it isn't wanted.
            if (!open[0]) to.delete()
            else if (e.hasError()) { to.delete(); Model.say("That didn't work. Try again.") }
            else took(to)
        }
    }
    Box(Modifier.weight(1f).fillMaxWidth()) { AndroidView({ view }, Modifier.fillMaxSize()) }
    Column(Modifier.fillMaxWidth().padding(vertical = 20.dp), Arrangement.spacedBy(10.dp), Alignment.CenterHorizontally) {
        Say(if (going != null) "$left" else "Up to $most seconds, with sound", 16, Paper, bold = going != null)
        Box(Modifier.size(76.dp).alpha(if (ready) 1f else 0.4f).border(4.dp, Paper, CircleShape).clip(CircleShape).clickable(ready, role = Role.Button) { val r = going; if (r != null) r.stop() else start() }
            .semantics { contentDescription = if (going != null) "Stop" else "Start recording" }, Alignment.Center) {
            if (going != null) Box(Modifier.size(30.dp).background(Coral, RoundedCornerShape(6.dp))) else Box(Modifier.size(58.dp).background(Coral, CircleShape))
        }
    }
}

/** Plays once with sound, then again when tapped. */
@Composable
fun Reel(film: ByteArray, shape: Float, modifier: Modifier = Modifier) {
    var over by remember { mutableStateOf(false) }
    val player = remember(film) { MediaPlayer() }
    DisposableEffect(player) {
        runCatching {
            player.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build())
            player.setDataSource(Kept(film))
            player.setOnCompletionListener { over = true }
            player.setOnErrorListener { _, _, _ -> Model.say("This video can't be played."); true }
            player.setOnPreparedListener { it.start() }
        }.onFailure { Model.say("This video can't be played.") }
        onDispose { runCatching { player.release() } }
    }
    // Not while the app is out of sight.
    androidx.lifecycle.compose.LifecycleEventEffect(androidx.lifecycle.Lifecycle.Event.ON_PAUSE) { runCatching { if (player.isPlaying) { player.pause(); over = true } } }
    Box(modifier.clickable(role = Role.Button) { over = false; runCatching { player.seekTo(0); player.start() } }.semantics { contentDescription = "Video. Tap to play it again" }, Alignment.Center) {
        AndroidView({ c ->
            TextureView(c).apply {
                surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                    override fun onSurfaceTextureAvailable(t: SurfaceTexture, w: Int, h: Int) { runCatching { player.setSurface(Surface(t)); player.prepareAsync() } }
                    override fun onSurfaceTextureSizeChanged(t: SurfaceTexture, w: Int, h: Int) {}
                    override fun onSurfaceTextureDestroyed(t: SurfaceTexture): Boolean { runCatching { player.setSurface(null) }; return true }
                    override fun onSurfaceTextureUpdated(t: SurfaceTexture) {}
                }
            }
        }, Modifier.aspectRatio(shape))
        if (over) Box(Modifier.size(76.dp).background(Raised.copy(alpha = 0.9f), CircleShape), Alignment.Center) { Icon(Icons.Filled.Replay, null, Modifier.size(34.dp), Paper) }
    }
}
