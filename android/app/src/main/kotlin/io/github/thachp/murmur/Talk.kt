package io.github.thachp.murmur

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaMuxer
import android.media.MediaPlayer
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.MicOff
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import uniffi.murmur_phone.*
import java.io.File
import kotlin.math.ceil
import kotlin.math.roundToInt

/** A voice message about to be sent, as small as it will travel. */
class Said(val file: ByteArray, val seconds: Int)

private const val RATE = 16_000
private const val SECOND = RATE * 2

/** Sound from the microphone as a small file. It only touches the disk for as long as that takes. */
fun pack(c: Context, sound: ByteArray): Said? {
    val most = minOf(sound.size, talkSeconds().toInt() * SECOND) and 1.inv()
    val cut = sound.copyOf(most)
    val pcm = louder(cut)
    cut.fill(0)
    val to = scrap(c)
    var codec: MediaCodec? = null
    var file: MediaMuxer? = null
    return try {
        val how = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, RATE, 1).apply {
            setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
            setInteger(MediaFormat.KEY_BIT_RATE, 16_000)
        }
        val e = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC).also { codec = it }
        e.configure(how, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        e.start()
        val m = MediaMuxer(to.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4).also { file = it }
        val info = MediaCodec.BufferInfo()
        var (at, track) = 0 to -1
        var (fed, over) = false to false
        // An encoder that hangs shouldn't hold up the chat.
        val late = System.currentTimeMillis() + 15_000
        while (!over) {
            check(System.currentTimeMillis() < late)
            if (!fed) {
                val i = e.dequeueInputBuffer(10_000)
                if (i >= 0) {
                    val b = e.getInputBuffer(i)!!
                    val n = minOf(b.remaining(), pcm.size - at) and 1.inv()
                    b.put(pcm, at, n)
                    fed = at + n >= pcm.size
                    e.queueInputBuffer(i, 0, n, at * 1_000_000L / SECOND, if (fed) MediaCodec.BUFFER_FLAG_END_OF_STREAM else 0)
                    at += n
                }
            }
            val o = e.dequeueOutputBuffer(info, 10_000)
            if (o == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) { track = m.addTrack(e.outputFormat); m.start() }
            else if (o >= 0) {
                if (info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) m.writeSampleData(track, e.getOutputBuffer(o)!!, info)
                e.releaseOutputBuffer(o, false)
                over = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
            }
        }
        // Only complete once it's stopped.
        m.stop()
        Said(to.readBytes(), maxOf(1, (pcm.size / SECOND.toDouble()).roundToInt()))
    } catch (e: Exception) { null } finally {
        runCatching { codec?.release() }
        runCatching { file?.release() }
        pcm.fill(0)
        to.delete()
    }
}

/** Plays voice messages, one at a time, straight from memory. */
object Speaker {
    var id by mutableStateOf<String?>(null)
        private set
    var going by mutableStateOf(false)
        private set
    private var player: MediaPlayer? = null
    /** How far it is, from 0 to 1. */
    fun done(of: String): Float { val p = player; return if (of != id || p == null) 0f else runCatching { p.currentPosition.toFloat() / p.duration }.getOrDefault(0f).let { if (it.isFinite()) it.coerceIn(0f, 1f) else 0f } }
    fun tap(c: Context, l: String) {
        val p = player
        if (l == id && p != null) { if (going) { runCatching { p.pause() }; going = false } else play(c, p); return }
        stop()
        id = l
        Model.go {
            val b = Model.photo(l)
            // Another one was tapped meanwhile, or the chat was left.
            if (id != l || player != null) return@go
            val n = MediaPlayer()
            player = n
            runCatching {
                n.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build())
                n.setDataSource(Kept(b!!))
                n.setOnCompletionListener { if (player === n) stop() }
                n.setOnErrorListener { _, _, _ -> if (player === n) { stop(); Model.say("This voice message can't be played.") }; true }
                n.setOnPreparedListener { if (player === n) play(c, n) }
                n.prepareAsync()
            }.onFailure { stop(); Model.say("This voice message can't be played.") }
        }
    }
    private fun play(c: Context, p: MediaPlayer) {
        // In high-risk mode a phone on silent stays silent.
        if (Model.highRisk && c.getSystemService(AudioManager::class.java).ringerMode != AudioManager.RINGER_MODE_NORMAL) { stop(); return Model.say("Your phone is on silent, so this isn't played.") }
        going = runCatching { p.start() }.isSuccess
    }
    fun stop() { val p = player; player = null; id = null; going = false; runCatching { p?.release() } }
}

/** A voice message in the chat, or how much of it is here. */
@Composable
fun Spoken(l: Line, p: Photo) = Column(Modifier.padding(end = 6.dp), Arrangement.spacedBy(6.dp)) {
    val c = LocalContext.current
    val ink = if (l.mine) OnSky else Paper
    val on = Speaker.id == l.id
    val playing = on && Speaker.going
    var part by remember(l.id) { mutableFloatStateOf(0f) }
    LaunchedEffect(on, playing) { part = Speaker.done(l.id); while (playing) { delay(100); part = Speaker.done(l.id) } }
    // Erased, or another chat.
    DisposableEffect(l.id) { onDispose { if (Speaker.id == l.id) Speaker.stop() } }
    if (p.have == p.of) Row(Modifier.clip(RoundedCornerShape(12.dp)).clickable(role = Role.Button) { Speaker.tap(c, l.id) }.clearAndSetSemantics {
        contentDescription = if (playing) "Pause" else "Play voice message, ${p.talk} seconds"
        role = Role.Button
        onClick { Speaker.tap(c, l.id); true }
    }, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Box(Modifier.size(44.dp).background(if (l.mine) OnSky else Sky, CircleShape), Alignment.Center) { Icon(if (playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, null, Modifier.size(26.dp), if (l.mine) Sky else OnSky) }
        Box(Modifier.size(110.dp, 4.dp).clip(CircleShape).background(ink.copy(alpha = 0.3f))) { Box(Modifier.fillMaxHeight().fillMaxWidth(part).background(ink)) }
        val left = if (on) ceil(p.talk.toInt() * (1 - part)).toInt() else p.talk.toInt()
        Say("%d:%02d".format(left / 60, left % 60), 15, ink, lines = 1)
    } else Row(Modifier.padding(6.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Icon(if (p.lost) Icons.Filled.MicOff else Icons.Filled.Mic, null, Modifier.size(24.dp), ink)
        if (p.lost) Say(if (l.mine) "This voice message is gone" else "This voice message didn't fully arrive", 15, ink)
        else Column(verticalArrangement = Arrangement.spacedBy(6.dp)) { Say("Voice message arriving", 15, ink); LinearProgressIndicator({ p.have.toFloat() / p.of.toFloat() }, Modifier.width(170.dp)) }
    }
    if (p.sending > 0u) Say("Sending. Stay close for a few seconds.", 13, ink)
}

/** What it is, for the line above an answer. */
val Photo.name get() = if (talk > 0u) "Voice message" else if (video) "Video" else "Photo"
