package io.github.thachp.murmur

import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import android.location.Location
import android.media.AudioAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.*
import uniffi.murmur_phone.*
import java.util.concurrent.Executors

enum class Tab { AROUND, CHAT, PLANS, PEOPLE }

/** Holds what the core last said, and passes on what the person does. Lives as long as the app does. */
object Model {
    private val nothing = Snapshot(false, 0u, false, 0u, 0u, null, "", "", null, "", listOf(), listOf(), listOf(), listOf(), listOf(), null, null, listOf(), listOf(), listOf(), listOf(), listOf(), listOf(), 0u, null)
    var now by mutableStateOf(nothing)
    var running by mutableStateOf(false)
    var starting by mutableStateOf(false)
    var tab by mutableStateOf(Tab.AROUND)
    /** Strangers' messages, only for those who ask for them. Warnings come in either way. */
    var publicOn by mutableStateOf(false)
        private set
    /** The pin whose page is open. */
    var pinOpen by mutableStateOf<String?>(null)
    fun public(on: Boolean) { publicOn = on; settings.edit().putBoolean("publicOn", on).apply() }
    /** Came in to chat with people nearby, so chat begins in public, if that's on. */
    var nearby = false
    var note by mutableStateOf<String?>(null)
    /** Closed earlier with a passphrase set; it has to be typed to go on. */
    var waiting by mutableStateOf(false)
    /** Closed earlier in everyday mode, and coming back by itself. */
    var opening by mutableStateOf(false)
        private set
    /** The lock is the phone's own, not a passphrase. Only means something once there's a lock. */
    var phoneLocked by mutableStateOf(false)
        private set
    /** Locked with the button just now, so it shouldn't offer to open straight away. */
    var byHand = false
    /** Lock on leaving the app, once there's a passphrase. Otherwise it stays open and can buzz. */
    var lockOnLeaving by mutableStateOf(true)
    var stayAwake by mutableStateOf(true)
    /** Puts the wipe button on every screen. Remembered, or it would be gone just when the phone has closed Crowdhum. */
    var highRisk by mutableStateOf(false)
        private set
    private val settings get() = app.getSharedPreferences("murmur", Context.MODE_PRIVATE)
    fun risk(on: Boolean) {
        highRisk = on
        settings.edit().putBoolean("highRisk", on).apply()
        // Everyday mode keeps people without a lock. Here that's erased at once.
        go { act { it.remember(!on) } }
        // The same signals in several crowds would give away that it's one phone.
        if (on && now.staying.isNotEmpty()) go { act { it.stayWithNobody() } }
        if (on && now.crowds.size > 1) go { act { it.onlyHere() } }
        say(if (on) "High-risk mode. Hold the red button for a second to erase everything." + (if (now.canLock && phoneLocked) " Someone could make you unlock with your face or finger, so set a passphrase in Settings." else "") + (if (now.canLock) "" else " Without a lock, Crowdhum now forgets everyone when it closes.") else "Everyday mode. Erasing everything is in Settings now.")
    }
    /** How it works has been shown. Not a secret, and gone after a wipe. */
    var introduced by mutableStateOf(false)
        private set
    fun gotIt() { introduced = true; settings.edit().putBoolean("introduced", true).apply() }
    /** To the rules. */
    var agreed by mutableStateOf(false)
        private set
    fun agree() { agreed = true; settings.edit().putBoolean("agreed", true).apply() }
    /** One more crowd, and on to it. In high-risk mode, in place of the one we're in. False if it didn't work. null: the open one. */
    suspend fun join(crowd: String?, name: String = ""): Boolean {
        val alone = highRisk
        nearby = crowd == null && !alone
        return act { if (alone) { it.moveTo(crowd); if (name.isNotEmpty()) it.nameCrowd(name) } else it.joinCrowd(crowd, name); true } == true
    }
    /** Look at another crowd we're in. Everything we send goes there from then on. `person`: open the chat with them. */
    suspend fun show(c: Joined, person: String? = null) {
        // First, as the chat starts afresh the moment the crowd changes.
        nearby = c.code == null && c.unread == 0u && person == null && !highRisk
        calling = person
        act { it.showCrowd(c.id) }
    }
    /** Whose chat to open once the crowd has changed. */
    var calling: String? = null
    /** Open the chat with them, in the crowd where they are now. */
    suspend fun write(c: Contact) {
        val there = now.crowds.find { it.id == c.elsewhere }
        if (there != null) show(there, c.code) else calling = c.code
        tab = Tab.CHAT
    }
    /** The crowd on screen. */
    val crowd get() = now.crowds.find { it.here }
    suspend fun leave(c: Joined) {
        val last = now.crowds.size < 2
        nearby = last
        if (act { it.leaveCrowd(c.id); true } != true) { nearby = false; return }
        say(if (last) "You're back with people nearby." else "You've left ${c.name}.")
    }
    /** Why someone can't be written to right now. */
    /** Joining and leaving a crowd, asked for from the menu on any screen. */
    var moving by mutableStateOf(false)
    var leaving by mutableStateOf(false)
    fun another() { if (now.crowds.size < 3) moving = true else say("You can be in three crowds at once. Leave one first.") }
    /** The one we stay together with, or asked to. */
    fun staying(c: Contact) = if (highRisk) null else now.staying.find { it.code == c.code && (it.agreed || it.mine) }
    fun away(c: Contact) = now.crowds.find { it.id == c.elsewhere }?.let { "In ${it.name}" } ?: "Can't reach them now"
    /** Say so when someone we've met writes. Never in high-risk mode, where a buzz should only mean danger. */
    var messageAlerts by mutableStateOf(true)
        private set
    fun mapHeld() { if (!heldMap) { heldMap = true; settings.edit().putBoolean("heldMap", true).apply() } }
    fun alertMessages(on: Boolean) { messageAlerts = on; settings.edit().putBoolean("messageAlerts", on).apply() }
    /** Get the street map here without being asked. */
    var saveMaps by mutableStateOf(true)
        private set
    /** Has held the map once, so no more tips about it. */
    var heldMap by mutableStateOf(false)
        private set
    fun mapsByThemselves(on: Boolean) { saveMaps = on; Streets.again(); settings.edit().putBoolean("saveMaps", on).apply() }
    /** It tells a server roughly where we are, so never in high-risk mode, nor while becoming someone new. */
    val savesMaps get() = saveMaps && !highRisk && now.quiet == null
    private val seen = mutableSetOf<String>()
    /** True once for each fresh warning, and once more when it's confirmed. */
    fun unseen(a: Alert) = System.currentTimeMillis() / 1000 - a.at.toLong() < 300 && seen.add("${a.id}${a.sure}")
    /** Goes up when a permission may have changed. */
    var permissions by mutableIntStateOf(0)
    var here by mutableStateOf<Location?>(null)
    var onScreen = false
    /** Off to pick or share a file, and coming right back. */
    var stepping = false

    private lateinit var app: Context
    private val main = MainScope()
    // One at a time, off the screen's thread; some calls take up to a second.
    private val work = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
    private var phone: Phone? = null
    /** Trying it alone, with pretend friends. Nobody else is reached, and nothing is kept. */
    var trial by mutableStateOf<uniffi.murmur_phone.Trial?>(null)
        private set
    private var before = false to false
    private var chip: Chip? = null

    fun open(c: Context) {
        if (::app.isInitialized) return
        app = c.applicationContext
        sweepFilms(app)
        Streets.open(app)
        highRisk = settings.getBoolean("highRisk", false)
        saveMaps = settings.getBoolean("saveMaps", true)
        messageAlerts = settings.getBoolean("messageAlerts", true)
        heldMap = settings.getBoolean("heldMap", false)
        introduced = settings.getBoolean("introduced", false)
        agreed = settings.getBoolean("agreed", false)
        publicOn = settings.getBoolean("publicOn", false)
        phoneLocked = Safe.hasKey(app)
        val k = Safe.keep(app) ?: return
        kept(k)?.let { waiting = true; now = now.copy(triesLeft = it) }
    }
    /** Comes back by itself after being closed in everyday mode. */
    fun comeUp() {
        if (phone != null || starting || opening || waiting) return
        val k = Safe.keep(app) ?: return
        // Only there if Crowdhum was closed in the middle of switching.
        if (highRisk) return forget(k)
        if (!remembered(k)) return
        opening = true
        main.launch {
            try {
                val c = Chip(app)
                when (val got = withContext(work) { reopen(k, Eyes, c) }) {
                    is Resumed.Open -> { phone = got.phone; up(c) }
                    is Resumed.Failed -> say(got.text)
                    else -> {}
                }
            } catch (e: Exception) { tell(e) }
            opening = false
        }
    }
    fun later(f: Model.() -> Unit) { main.launch { f() } }

    fun start(crowd: String?, need: Int, name: String = "") = main.launch {
        if (phone != null || starting) return@launch
        starting = true
        try {
            val c = Chip(app)
            val keeps = !highRisk
            phone = withContext(work) { Phone.start(crowd, need.toUInt(), Eyes, Safe.keep(app), c).also { it.remember(keeps); if (name.isNotEmpty()) runCatching { it.nameCrowd(name) } } }
            nearby = crowd == null && !highRisk
            tab = if (nearby) Tab.CHAT else Tab.PEOPLE
            up(c)
        } catch (e: Exception) { tell(e) }
        starting = false
    }
    fun tryAlone() = main.launch {
        if (phone != null || starting) return@launch
        starting = true
        try {
            val t = withContext(work) { uniffi.murmur_phone.Trial.start(Eyes) }
            before = publicOn to highRisk
            phone = t.phone()
            trial = t
            nearby = false
            tab = Tab.CHAT
            running = true
        } catch (e: Exception) { tell(e) }
        starting = false
    }
    /** Back to the start, as if it never happened. */
    suspend fun endTrial() {
        val t = trial ?: return
        withContext(work) { t.end() }
        if (trial == null) return
        running = false
        trial = null
        phone = null
        now = nothing
        pinOpen = null
        seen.clear()
        // There was no lock yet, or there'd be a real crowd to open.
        Safe.dropKey(app)
        phoneLocked = false
        publicOn = before.first
        highRisk = before.second
        settings.edit().putBoolean("publicOn", publicOn).putBoolean("highRisk", highRisk).apply()
        note = null
        app.getSystemService(NotificationManager::class.java).cancelAll()
    }
    private fun up(c: Chip) {
        chip = c
        running = true
        waiting = false
        Stay.start(app)
        Log.i("murmur", "core started")
    }
    /** The phone's question can cover us for a moment, which isn't leaving. */
    private suspend fun <T> asking(f: suspend () -> T): T {
        stepping = true
        return try { f() } finally { stepping = false }
    }
    val canPhoneLock get() = Safe.phoneLock(app)
    /** Lock with the phone's own lock, in place of any passphrase. */
    suspend fun lockWithPhone() {
        val a = Main.shown ?: return
        val key = asking { Safe.newKey(a) }
        if (key == null) {
            say("Nothing changed. Crowdhum couldn't use your phone's lock.")
            // They may have left meanwhile.
            if (!onScreen) left()
            return
        }
        if (act { it.setPassphrase(key); true } != true) return Safe.dropKey(app)
        phoneLocked = true
        say("Done. Crowdhum opens with your fingerprint, face or PIN now.")
        if (!onScreen) left()
    }
    /** Lock with a passphrase, in place of the phone's lock. */
    suspend fun lockWith(pass: String): Boolean {
        if (act { it.setPassphrase(pass); true } != true) return false
        Safe.dropKey(app)
        phoneLocked = false
        return true
    }
    suspend fun unlockWithPhone() {
        val a = Main.shown ?: return
        val got = asking { Safe.key(a) }
        if (got.gone) return say("Your phone's lock was turned off, so what was saved can't be opened. Wipe to start over.")
        // Closed halfway through changing the lock: the passphrase is still the one.
        if (got.key != null && unlock(got.key)) { Safe.dropKey(app); phoneLocked = false }
    }
    /** The passphrase, on the lock screen. True if it was wrong. */
    suspend fun unlock(pass: String): Boolean {
        val left: UInt
        val k = Safe.keep(app)
        if (waiting && k != null) {
            val c = Chip(app)
            when (val got = withContext(work) { resume(k, pass, Eyes, c) }) {
                is Resumed.Open -> { phone = got.phone; up(c); return false }
                is Resumed.Wrong -> left = got.left
                is Resumed.Wiped -> { wipe(); return false }
                is Resumed.Failed -> { say(got.text); return false }
            }
            now = now.copy(triesLeft = left)
        } else when (val got = act { it.unlock(pass) }) {
            is Unlocked.Wrong -> left = got.left
            is Unlocked.Wiped -> { wipe(); return false }
            else -> return false
        }
        say(if (left == 1u) "Wrong. One more wrong try wipes everything." else "Wrong. $left tries left.")
        return true
    }

    /** Do something with the core. Shows a note and returns null if it couldn't be done. */
    suspend fun <T> act(f: (Phone) -> T): T? {
        val p = phone ?: return null
        return try { withContext(work) { f(p) } } catch (e: Exception) { tell(e); null }
    }
    /** The photo in this message, once all of it is here. */
    suspend fun photo(id: String): ByteArray? = if (phone == null && BuildConfig.DEBUG) sunset() else act { it.photo(id) }
    suspend fun pinPhoto(id: String): ByteArray? = if (phone == null && BuildConfig.DEBUG) sunset() else act { it.pinPhoto(id) }
    /** The photo of where we parked. */
    suspend fun parkedPhoto(): ByteArray? = if (phone == null && BuildConfig.DEBUG) sunset() else act { it.parkedPhoto() }
    fun go(f: suspend Model.() -> Unit) { main.launch { f() } }
    private fun tell(e: Exception) = say((e as? Oops.Say)?.text ?: e.message ?: "Something went wrong.")
    fun say(text: String) {
        note = text
        main.launch { delay(6000); if (note == text) note = null }
    }

    /** Become someone new. `quiet`: off the air for about 20 minutes first. */
    suspend fun burn(quiet: Boolean) {
        val told = act { it.burn(quiet) } ?: return
        say(if (told == 0u) "You're someone new. Nobody was near to be told." else "You're someone new. The people near you are told to stop trusting the old you.")
    }

    fun checked() { permissions++; chip?.check() }
    fun returned() { onScreen = true; app.getSystemService(NotificationManager::class.java).apply { cancel(2); cancel(3); cancel(4) }; stepping = false; checked(); go { act { it.resumed() } } }
    fun left() {
        onScreen = false
        // A lock or high-risk mode changes what its Stop button does.
        if (running && trial == null) Stay.start(app)
        if (stepping || now.locked || phone == null) return
        val lock = now.canLock && lockOnLeaving
        if (lock) now = nothing.copy(locked = true, canLock = true, near = now.near, triesLeft = 5u)
        go { act { if (lock) it.lock() else it.save() } }
    }
    /** Nothing is kept once Crowdhum closes. */
    val forgets get() = highRisk && !now.canLock
    /** Save and close, until it's opened again. Nothing is passed on or received meanwhile. */
    fun stop() {
        Main.shown?.finishAndRemoveTask()
        Thread {
            // In case the core is busy, leave anyway.
            val t = Thread { runCatching { phone?.save() } }.apply { isDaemon = true; start() }
            // Long enough for the screen to go too, or Android opens it again.
            Thread.sleep(700)
            t.join(2000)
            app.getSystemService(NotificationManager::class.java).cancelAll()
            android.os.Process.killProcess(android.os.Process.myPid())
        }.start()
    }
    /** Erase everything and close. Ending the app also clears what the screens held in memory. */
    fun wipe() {
        if (trial != null) { go { endTrial(); say("The demo is over. In your own crowd, this erases everything and closes Crowdhum.") }; return }
        now = nothing
        Thread {
            // In case the core is busy, leave anyway.
            val t = Thread { runCatching { phone?.wipe() } }.apply { isDaemon = true; start() }
            t.join(1000)
            Streets.eraseDisk(app)
            settings.edit().clear().commit()
            app.getSystemService(NotificationManager::class.java).cancelAll()
            android.os.Process.killProcess(android.os.Process.myPid())
        }.start()
        Main.shown?.finishAndRemoveTask()
    }

    /** Three long for danger, two when a meeting place opens, one for anything else. */
    fun buzz(why: Buzz, crowd: String?) {
        if (crowd != null && onScreen) say(if (why is Buzz.Danger) "Warning in $crowd" else "Something new in $crowd")
        val at = here
        // Far away, it's worth knowing but no reason to jump.
        val far = why is Buzz.Danger && at != null && (away(why.at, at.latitude, at.longitude)?.meters ?: 0u) > 1500u
        val beat = when { why is Buzz.Danger && !far -> longArrayOf(0, 600, 200, 600, 200, 600); why is Buzz.PlaceOpen -> longArrayOf(0, 250, 200, 250); else -> longArrayOf(0, 250) }
        @Suppress("DEPRECATION")
        app.getSystemService(Vibrator::class.java)?.vibrate(VibrationEffect.createWaveform(beat, -1), AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).build())
        if (onScreen) return
        // Says nothing about what it is: it's readable on a locked phone.
        Stay.channels(app)
        app.getSystemService(NotificationManager::class.java).notify(2, Notification.Builder(app, Stay.NEWS).setSmallIcon(R.drawable.bird).setContentTitle("Something new").setContentIntent(Stay.open(app)).setAutoCancel(true).build())
    }

    /** One soft buzz, and who it's from. Not what they wrote: it's readable on a locked phone. */
    fun message(from: String, code: String, crowd: String?) {
        if (!messageAlerts || highRisk) return
        val text = "New message from $from" + if (crowd != null) " in $crowd" else ""
        if (onScreen) {
            main.launch {
                // Looking at that chat already: then it's read within a moment.
                delay(700)
                if (crowd == null && code !in now.unread) return@launch
                @Suppress("DEPRECATION")
                app.getSystemService(Vibrator::class.java)?.vibrate(VibrationEffect.createOneShot(90, VibrationEffect.DEFAULT_AMPLITUDE), AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION).build())
                say(text)
            }
            return
        }
        main.launch {
            // What's unread is counted right after this.
            delay(300)
            if (onScreen) return@launch
            Stay.channels(app)
            app.getSystemService(NotificationManager::class.java).notify(3, Notification.Builder(app, Stay.MESSAGES).setSmallIcon(R.drawable.bird).setContentTitle(text).setNumber(now.unreadCount.toInt().coerceAtLeast(1)).setContentIntent(Stay.open(app, true)).setAutoCancel(true).build())
        }
    }

    /** Someone waits for an answer, so a full buzz, and not only for those who want message alerts. */
    fun sought(from: String) = call("$from is looking for you", 4)
    fun stays(from: String) = call("$from wants to stay together", 5)
    fun lost(who: String) = call("You may have lost $who", 6, 0, 300, 200, 300)
    private fun call(text: String, id: Int, vararg buzz: Long = longArrayOf(0, 300)) {
        if (highRisk) return
        @Suppress("DEPRECATION")
        app.getSystemService(Vibrator::class.java)?.vibrate(VibrationEffect.createWaveform(buzz, -1), AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).build())
        if (onScreen) return
        Stay.channels(app)
        app.getSystemService(NotificationManager::class.java).notify(id, Notification.Builder(app, Stay.NEWS).setSmallIcon(R.drawable.bird).setContentTitle(text).setContentIntent(Stay.open(app)).setAutoCancel(true).build())
    }

    /** Called by the core, from its own thread. */
    private object Eyes : Watcher {
        override fun changed(now: Snapshot) = later {
            if (BuildConfig.DEBUG && now.near != this.now.near) { Log.i("murmur", "near: ${now.near}"); go { act { it.status() } } }
            this.now = now
        }
        override fun buzz(why: Buzz, crowd: String?) = later { this.buzz(why, crowd) }
        override fun sought(from: String) = later { this.sought(from) }
        override fun stays(from: String) = later { this.stays(from) }
        override fun lost(who: String) = later { this.lost(who) }
        override fun message(from: String, code: String, crowd: String?) = later { this.message(from, code, crowd) }
        override fun note(text: String) = later { if (BuildConfig.DEBUG) Log.i("murmur", text); say(text) }
    }

    private fun sunset(): ByteArray {
        val b = android.graphics.Bitmap.createBitmap(640, 440, android.graphics.Bitmap.Config.ARGB_8888)
        val p = android.graphics.Paint()
        android.graphics.Canvas(b).apply {
            p.shader = android.graphics.LinearGradient(0f, 0f, 0f, 440f, 0xFF5856D6.toInt(), 0xFFFF9500.toInt(), android.graphics.Shader.TileMode.CLAMP); drawPaint(p); p.shader = null
            p.color = 0xFFFFD000.toInt(); drawCircle(320f, 290f, 60f, p)
            for ((ink, points) in listOf(0xFF5C3873 to listOf(0 to 340, 130 to 250, 230 to 320, 380 to 290, 500 to 230, 640 to 330), 0xFF211A38 to listOf(0 to 370, 180 to 330, 330 to 390, 480 to 345, 640 to 380))) {
                p.color = ink.toInt(); drawPath(android.graphics.Path().apply { moveTo(0f, 440f); points.forEach { (x, y) -> lineTo(x.toFloat(), y.toFloat()) }; lineTo(640f, 440f); close() }, p)
            }
        }
        return java.io.ByteArrayOutputStream().also { b.compress(android.graphics.Bitmap.CompressFormat.JPEG, 60, it) }.toByteArray()
    }
    /** Made-up content for pictures: `--es demo chat`. */
    fun demo(show: String) {
        val t = System.currentTimeMillis() / 1000
        fun at(s: Long) = (t + s).toULong()
        val code = "K7QJ2MBXW4TN6PZDRC3YHV5LSGAEFUIO2W7XK4MTB6QJNPZR3YDH"
        here = Location("demo").apply { latitude = 35.6892; longitude = 51.389 }
        fun sq(e: Int, n: Int) = squareAt(35.6892, 51.389, e, n)
        now = Snapshot(show == "lock", 5u, true, if (show == "quiet") 0u else 4u, 3u, if (show == "quiet") at(1140) else null, code, "Patrick", "K7QJ-2MBX-W4TN-6PZD", "Family", if (show == "crowds") listOf(Joined(1u, "People nearby", null, 6u, 3u, true, false), Joined(2u, "Family", "K7QJ-2MBX-W4TN-6PZD", 4u, 1u, false, true), Joined(3u, "Hiking club", "W4TN-6PZD-K7QJ-2MBX", 2u, 0u, false, false)) else listOf(),
            listOf("Leila", "Omid", "Sara").map { Contact(it, it, it != "Sara", if (show == "crowds" && it == "Sara") 1u else null, (if (it == "Leila") 0 else if (it == "Omid") 4 else 6).toUByte(), "") }, listOf(code), if (show == "asked") listOf(Asking("z", "Liz", false)) else listOf(), if (show == "same") listOf(Touching(1u, listOf("🐘", "🍋", "🚲"), false)) else listOf(), null, null, listOf(),
            listOf(Line("1", "Leila", false, null, "Is anyone near the #station?", at(-300), null, null, 0u), Line("2", "", true, null, "Two streets from the #station. It's quiet here.", at(-240), null, null, 2u, listOf(Reaction("👍", 2u, false, listOf("Leila", "Omid")), Reaction("❤️", 1u, false, listOf("Sara")))), Line("3", "Omid", false, null, "Don't take the bridge, it's packed.", at(-60), null, null, 0u, listOf(Reaction("😮", 2u, true, listOf("Sara")))), Line("7", "Leila", false, null, "", at(-20), null, Photo(15u, 15u, 0u, false), 0u), Line("8", "Omid", false, "Omid", "", at(-15), null, Photo(6u, 15u, 0u, false), 0u)),
            listOf(Line("4", "Guest K7QJ", false, null, "Best spot for the #fireworks?", at(-400), null, null, 0u), Line("5", "Guest WX4T", false, null, "By the clock tower. There's #food there too.", at(-340), null, null, 0u, listOf(Reaction("👍", 12u, true, listOf()))), Line("6", "", true, null, "Thanks! Heading there for the #fireworks.", at(-200), Quote("Guest WX4T", false, "By the clock tower. There's #food there too."), null, 2u)),
            listOf(Alert("a", Danger.POLICE, sq(0, 2), true, "two vans by the fountain", "Leila", at(-120), true), Alert("c", Danger.SAFE, sq(-2, -1), true, "metro gate open", "Sara", at(-90), true), Alert("h", Danger.HELP, sq(1, -1), false, "", "Leila", at(-20), false), Alert("b", Danger.GAS, sq(2, 0), false, "", "Omid", at(-30), false)),
            listOf(Plan("p", "Silent vigil", "old bazaar", at(5400), at(3600), null, true, "Omid", true, true, null, at(-150)), Plan("q", "March downtown", "river side", at(90000), at(88200), null, false, "Someone you haven't met", false, false, "The organizer gave you a useless piece of the key. The place may never open, and it may be a trick. Warn the others.", at(-20))), listOf("Omid"), 1u, if (show == "parked") Parked(Place(35.6905, 51.3878), "Level 3, row C12", at(-5400), true) else null)
        if (show == "public" || show == "streetspins") publicOn = true
        tab = when (show) { "chat", "public", "crowds" -> Tab.CHAT; "plans", "newplan" -> Tab.PLANS; "people", "scan", "mycode", "together", "same", "risk" -> Tab.PEOPLE; else -> Tab.AROUND }
        running = true
        highRisk = show == "risk"
        fun pin(id: String, text: String, e: Int, n: Int, photo: Boolean, ago: Long, mine: Boolean = false, met: String? = null) = Pin(id, if (mine) "" else met ?: "Guest K7QJ", mine, text, sq(e, n)!!, at(-ago), if (photo) Photo(5u, 5u, 0u, false, false) else null, met != null)
        now = now.copy(pins = listOf(pin("x", "Best peaches, \$4", 2, 3, true, 240, met = "Sara"), pin("y", "Live music by the fountain", -2, 2, false, 900), pin("z", "Tiny book shop, go inside", -2, 2, true, 1800), pin("w", "Fresh bread until 5", -1, -3, false, 2400, mine = true, met = "")))
        if (show == "streetsquiet") now = now.copy(alerts = listOf())
        if (show.startsWith("store")) store(show, t)
        if (show.startsWith("streets") || show == "storemap") here?.let(Streets::save)
    }
    /** A day out with friends, for the pictures in the stores: `--es demo storechat`. */
    private fun store(show: String, t: Long) {
        here = Location("demo").apply { latitude = 47.6212; longitude = -122.3510 }
        fun line(id: String, from: String, text: String, ago: Long, photo: Photo? = null, reacts: List<Reaction> = listOf()) = Line(id, from, from.isEmpty(), null, text, (t - ago).toULong(), null, photo, if (from.isEmpty()) 3u else 0u, reacts)
        fun sq(e: Int, n: Int) = squareAt(47.6212, -122.3510, e, n)
        val today = java.time.ZonedDateTime.now().withHour(18).withMinute(30).withSecond(0)
        val evening = (if (today.toEpochSecond() > t) today else today.plusDays(1)).toEpochSecond()
        fun plan(id: String, what: String, area: String, starts: Long, from: String, backed: Boolean, reacts: List<Reaction> = listOf()) = Plan(id, what, area, starts.toULong(), (starts - 1800).toULong(), null, backed, from, backed, true, null, (t - 400).toULong(), reacts)
        fun pin(id: String, from: String, text: String, e: Int, n: Int, photo: Boolean) = Pin(id, from, false, text, sq(e, n)!!, (t - 600).toULong(), if (photo) Photo(5u, 5u, 0u, false, false) else null, true)
        now = now.copy(crowdName = "Festival friends", unread = listOf(), unreadCount = 0u,
            contacts = listOf("Maya" to 0, "Jonas" to 4, "Priya" to 6).map { (n, c) -> Contact(n, n, true, null, c.toUByte(), "") },
            chat = listOf(line("1", "Maya", "Where did everyone go?", 300), line("2", "", "Left of the stage, by the lemonade stand", 240), line("3", "Jonas", "", 180, Photo(15u, 15u, 0u, false)), line("4", "", "", 90, Photo(9u, 9u, 0u, false, talk = 6u)), line("5", "Priya", "On my way!", 20)),
            plans = listOf(plan("p", "Dinner at the food trucks", "north gate", evening, "Priya", true), plan("q", "Watch the sunset", "hill by the fountain", evening + 7200, "Jonas", false)),
            alerts = listOf(Alert("a", Danger.BLOCKED, sq(2, 2), true, "gate 2 is closed, use gate 3", "Jonas", (t - 120).toULong(), true)),
            pins = listOf(pin("x", "Priya", "Best view of the sunset", -2, 1, true), pin("y", "Maya", "Free water refills", 1, -2, false)))
        if (show == "storechat") now = now.copy(alerts = listOf(), pins = listOf(), plans = listOf())
        if (show == "storearrow") now = now.copy(seeking = Seeking("Maya", "Maya", true, 1u, 0, Place(47.6220, -122.3500), t.toULong(), 8u))
        tab = when (show) { "storechat" -> Tab.CHAT; "storeplans" -> Tab.PLANS; "storepeople" -> Tab.PEOPLE; else -> Tab.AROUND }
    }
}
