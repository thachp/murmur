package io.github.thachp.murmur

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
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
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import uniffi.murmur_phone.Voice
import java.io.ByteArrayOutputStream
import java.io.File
import kotlin.concurrent.thread

/** What `words.pack` can write down. Each in its own words, for whoever can't read the rest. */
enum class Tongue(val code: String, val title: String) {
    EN("en", "English"), ES("es", "Español"), IT("it", "Italiano"), PT("pt", "Português");
    companion object {
        /** The phone's own language, if it's one of these. */
        val usual get() = of(java.util.Locale.getDefault().language) ?: EN
        fun of(code: String?) = entries.find { it.code == code }
    }
}

/** Typing by speaking. The sound stays in memory, becomes text on this phone, and is gone. */
class Ear(private val app: Context) {
    enum class Doing { NOTHING, LISTENING, WRITING }
    var doing by mutableStateOf(Doing.NOTHING)
        private set
    var seconds by mutableIntStateOf(0)
        private set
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
        mic = try { Recording() } catch (e: Exception) { return Model.say("The microphone didn't start.") }
        doing = Doing.LISTENING
        seconds = 0
        // Ready by the time they've finished speaking.
        voice = scope.async(Dispatchers.IO + SupervisorJob()) { Voice.load(file("words.pack"), file("speech.pack")) }
        clock = scope.launch { while (true) { delay(1000); seconds++; if (seconds >= LONGEST) { full(); return@launch } } }
    }
    /** The core reads files, and what's inside an app isn't one. */
    fun file(name: String): String {
        val f = File(app.noBackupFilesDir, name)
        if (!f.exists()) { val part = File(f.path + ".part"); app.assets.open(name).use { i -> part.outputStream().use { i.copyTo(it) } }; part.renameTo(f) }
        return f.path
    }
    /** Stop listening. The words, or null if there weren't any. */
    suspend fun finish(): String? {
        val (m, v) = (mic ?: return null) to (voice ?: return null)
        if (doing != Doing.LISTENING) return null
        clear()
        doing = Doing.WRITING
        try {
            val sound = withContext(Dispatchers.IO) { m.stop() }
            val tongue = Model.tongue
            val t = v.await().use { withContext(Dispatchers.Default) { it.text(sound, tongue.code) } }
            sound.fill(0)
            if (t.isEmpty()) Model.say("No ${tongue.title} words heard. Hold the button while you speak. You can change the language in Settings.")
            return t.ifEmpty { null }
        } catch (e: CancellationException) { throw e } catch (e: Exception) { Model.say((e as? uniffi.murmur_phone.Oops.Say)?.text ?: "That couldn't be written down."); return null } finally { doing = Doing.NOTHING }
    }
    fun cancel() { if (doing != Doing.LISTENING) return; val (m, v) = mic to voice; clear(); doing = Doing.NOTHING; scope.launch(Dispatchers.IO) { m?.stop(); runCatching { v?.await()?.close() } } }
    private fun clear() { clock?.cancel(); mic = null; voice = null }
    companion object { const val LONGEST = 60; private const val RATE = 16_000 }
}

/** Hold it while speaking, or tap once to start and once to stop. */
@Composable
fun Microphone(ear: Ear, on: Boolean, words: (String) -> Unit) {
    val c = LocalContext.current
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { if (!it) Model.say("Turn on the microphone for Crowdhum in Settings to type by speaking.") }
    val busy = ear.doing == Ear.Doing.LISTENING
    val now by rememberUpdatedState(words)
    val can by rememberUpdatedState(on)
    var held by remember { mutableStateOf(false) }
    val big by animateFloatAsState(if (held && busy) 1.25f else 1f, label = "mic")
    // Outlives this button, which goes away once there are words.
    fun stop() { val to = now; Model.go { ear.finish()?.let(to) } }
    fun start() { if (c.may(Manifest.permission.RECORD_AUDIO)) ear.start(::stop) else ask.launch(Manifest.permission.RECORD_AUDIO) }
    Box(Modifier.size(44.dp, 50.dp).alpha(if (on) 1f else 0.4f)
        .pointerInput(Unit) { awaitEachGesture {
            awaitFirstDown().consume()
            if (!can) return@awaitEachGesture
            held = true
            val since = System.currentTimeMillis()
            val stopping = ear.doing != Ear.Doing.NOTHING
            if (stopping) stop() else start()
            waitForUpOrCancellation()
            held = false
            // A quick tap leaves it on.
            if (!stopping && System.currentTimeMillis() - since > 600) stop()
        } }
        .semantics { role = Role.Button; contentDescription = if (busy) "Stop and write it down" else "Type by speaking"; onClick { if (can) { if (ear.doing == Ear.Doing.LISTENING) stop() else start() }; true } }, Alignment.Center) {
        if (ear.doing == Ear.Doing.WRITING) CircularProgressIndicator(Modifier.size(22.dp), Quiet)
        else Box(Modifier.size(32.dp).scale(big).background(if (busy) Coral else Color.Transparent, CircleShape), Alignment.Center) { Icon(if (busy) Icons.Filled.Stop else Icons.Filled.Mic, null, Modifier.size(if (busy) 20.dp else 24.dp), if (busy) OnCoral else Quiet) }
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
