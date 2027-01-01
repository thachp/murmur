package io.github.thachp.murmur

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.view.HapticFeedbackConstants
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import uniffi.murmur_phone.Voice
import uniffi.murmur_phone.talkSeconds
import java.io.ByteArrayOutputStream
import java.io.File
import kotlin.concurrent.thread

/** The microphone: for typing by speaking, where the sound becomes text on this phone and is gone, and for voice messages. */
class Ear(private val app: Context) {
    enum class Doing { NOTHING, LISTENING, WRITING }
    var doing by mutableStateOf(Doing.NOTHING)
        private set
    var seconds by mutableIntStateOf(0)
        private set
    /** It's going to be a voice message, rather than text. */
    var talking by mutableStateOf(false)
        private set
    val left get() = (if (talking) talkSeconds().toInt() else LONGEST) - seconds
    private var mic: Recording? = null
    private var voice: Deferred<Voice>? = null
    private var clock: Job? = null
    private val scope = MainScope()

    /** Someone who writes over their own memory when done. */
    private class Sound : ByteArrayOutputStream(32_000 * (LONGEST + 2)) { fun take() = toByteArray().also { buf.fill(0); reset() } }
    @SuppressLint("MissingPermission")
    private class Recording {
        private val sound = Sound()
        @Volatile private var on = true
        private val r = AudioRecord(MediaRecorder.AudioSource.VOICE_RECOGNITION, RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, maxOf(16_000, AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)))
        private val t: Thread
        init {
            if (r.state != AudioRecord.STATE_INITIALIZED) { r.release(); throw IllegalStateException() }
            r.startRecording()
            t = thread(name = "ear") {
                val b = ByteArray(3200)
                while (on) { val n = r.read(b, 0, b.size); if (n <= 0) break; sound.write(b, 0, n) }
                b.fill(0)
                r.stop(); r.release()
            }
        }
        fun stop(): ByteArray { on = false; t.join(1000); return sound.take() }
    }

    fun start(full: () -> Unit) {
        if (doing != Doing.NOTHING) return
        Speaker.stop()
        mic = try { Recording() } catch (e: Exception) { return Model.say("The microphone didn't start.") }
        doing = Doing.LISTENING
        seconds = 0
        talking = false
        clock = scope.launch { while (true) { delay(1000); seconds++; if (left <= 0) { full(); return@launch } } }
    }
    /** It's for typing. Ready by the time they've finished speaking. */
    fun type() { if (doing == Doing.LISTENING && voice == null && !talking) voice = scope.async(Dispatchers.IO + SupervisorJob()) { Voice.load(file("words.pack"), file("speech.pack")) } }
    fun talk() { if (doing == Doing.LISTENING && voice == null) talking = true }
    /** Stop listening. The voice message, or null if it's too short to be one. */
    suspend fun said(): Said? {
        val m = mic ?: return null
        if (doing != Doing.LISTENING || !talking) return null
        clear()
        doing = Doing.NOTHING
        val sound = withContext(Dispatchers.IO) { m.stop() }
        try {
            if (sound.size <= 24_000) { Model.say("That was too short. Hold the microphone while you speak."); return null }
            return withContext(Dispatchers.Default) { pack(app, sound) }.also { if (it == null) Model.say("That couldn't be recorded. Try again.") }
        } finally { sound.fill(0) }
    }
    /** The core reads files, and what's inside an app isn't one. */
    fun file(name: String): String {
        val f = File(app.noBackupFilesDir, name)
        if (!f.exists()) { val part = File(f.path + ".part"); app.assets.open(name).use { i -> part.outputStream().use { i.copyTo(it) } }; part.renameTo(f) }
        return f.path
    }
    /** Stop listening. The words, or null if there weren't any. */
    suspend fun finish(): String? {
        type()
        val (m, v) = (mic ?: return null) to (voice ?: return null)
        if (doing != Doing.LISTENING) return null
        clear()
        doing = Doing.WRITING
        try {
            val sound = withContext(Dispatchers.IO) { m.stop() }
            val t = v.await().use { withContext(Dispatchers.Default) { it.text(sound, "en") } }
            sound.fill(0)
            if (t.isEmpty()) Model.say("No words heard. Tap the microphone, then speak.")
            return t.ifEmpty { null }
        } catch (e: CancellationException) { throw e } catch (e: Exception) { Model.say((e as? uniffi.murmur_phone.Oops.Say)?.text ?: "That couldn't be written down."); return null } finally { doing = Doing.NOTHING }
    }
    fun cancel() { if (doing != Doing.LISTENING) return; val (m, v) = mic to voice; clear(); doing = Doing.NOTHING; scope.launch(Dispatchers.IO) { m?.stop(); runCatching { v?.await()?.close() } } }
    private fun clear() { clock?.cancel(); mic = null; voice = null }
    companion object { const val LONGEST = 60; private const val RATE = 16_000 }
}

/** Tap once to start typing by speaking, and once to stop. Hold it for a voice message, if there's anyone to send one to. Otherwise holding it types too. */
@Composable
fun Microphone(ear: Ear, on: Boolean, talk: ((Said) -> Unit)? = null, words: (String) -> Unit) {
    val scope = rememberCoroutineScope()
    val view = LocalView.current
    val c = LocalContext.current
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { if (!it) Model.say("Turn on the microphone for Crowdhum in Settings.") }
    val busy = ear.doing == Ear.Doing.LISTENING
    val now by rememberUpdatedState(words)
    val can by rememberUpdatedState(on)
    val sending by rememberUpdatedState(talk)
    var held by remember { mutableStateOf(false) }
    val big by animateFloatAsState(if (held && busy) 1.25f else 1f, label = "mic")
    // Outlives this button, which goes away once there are words.
    fun stop() { if (ear.talking) { val to = sending; Model.go { ear.said()?.let { to?.invoke(it) } } } else { val to = now; Model.go { ear.finish()?.let(to) } } }
    fun start() { if (c.may(Manifest.permission.RECORD_AUDIO)) ear.start(::stop) else ask.launch(Manifest.permission.RECORD_AUDIO) }
    Box(Modifier.size(44.dp, 50.dp).alpha(if (on) 1f else 0.4f)
        .pointerInput(Unit) { awaitEachGesture {
            val down = awaitFirstDown()
            down.consume()
            if (!can) return@awaitEachGesture
            held = true
            val since = System.currentTimeMillis()
            val stopping = ear.doing != Ear.Doing.NOTHING
            if (stopping) stop() else { start(); if (sending == null) ear.type() }
            // Held for long enough, it's a voice message.
            val soon = if (stopping || sending == null) null else scope.launch { delay(500); ear.talk(); if (ear.talking && !Model.highRisk) view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS) }
            // Not if something else took over the screen, e.g. a call.
            var ok = false
            try {
                while (true) {
                    val p = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                    val taken = p.isConsumed
                    p.consume()
                    if (!p.pressed) { ok = !taken; break }
                    // Slid away from it, so it isn't sent.
                    if (!stopping && ear.talking && down.position.x - p.position.x > 90.dp.toPx()) ear.cancel()
                }
            } finally {
                soon?.cancel()
                held = false
                // A quick tap leaves it on.
                if (!stopping) { if (!ok) ear.cancel() else if (ear.talking || sending == null && System.currentTimeMillis() - since > 600) { if (ear.doing == Ear.Doing.LISTENING) stop() } else ear.type() }
            }
        } }
        .semantics { role = Role.Button; contentDescription = if (busy) { if (ear.talking) "Send voice message" else "Stop and write it down" } else "Type by speaking"; onClick { if (can) { if (ear.doing == Ear.Doing.LISTENING) stop() else { start(); ear.type() } }; true }
            if (talk != null) onLongClick("Record a voice message") { if (can && ear.doing == Ear.Doing.NOTHING) { start(); ear.talk() }; true } }, Alignment.Center) {
        if (ear.doing == Ear.Doing.WRITING) CircularProgressIndicator(Modifier.size(22.dp), Quiet)
        else Box(Modifier.size(32.dp).scale(big).background(if (busy) Coral else Color.Transparent, CircleShape), Alignment.Center) { Icon(if (busy && !ear.talking) Icons.Filled.Stop else Icons.Filled.Mic, null, Modifier.size(if (busy) 20.dp else 24.dp), if (busy) OnCoral else Quiet) }
    }
}

/** For the pretend phone, which has no voice to listen to: a sound file instead. */
fun tryVoice(c: Context) = Model.go {
    val f = File(c.getExternalFilesDir(null), "speech.wav")
    if (!f.exists()) return@go
    val t = System.currentTimeMillis()
    val said = withContext(Dispatchers.IO) { val b = f.readBytes(); Voice.load(Ear(c).file("words.pack"), Ear(c).file("speech.pack")).use { it.text(b.copyOfRange(78, b.size), "en") } }
    android.util.Log.i("murmur", "said in ${System.currentTimeMillis() - t} ms: $said")
}
