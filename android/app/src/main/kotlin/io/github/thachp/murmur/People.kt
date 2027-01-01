package io.github.thachp.murmur

import android.content.Intent
import android.os.Build
import android.net.Uri
import android.provider.Settings
import android.view.HapticFeedbackConstants
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.*
import kotlinx.coroutines.launch
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.*
import kotlinx.coroutines.delay
import uniffi.murmur_phone.*

@Composable
fun People() {
    val m = Model
    val now = m.now
    val c = LocalContext.current
    var removing by remember { mutableStateOf<Contact?>(null) }
    // Whose picture we're choosing, by code.
    var dressing by remember { mutableStateOf<String?>(null) }
    val can = remember(m.permissions) { bluetoothPermissions.all(c::may) }
    Column {
        Header("People", if (now.contacts.size == 1) "1 person you've met" else "${now.contacts.size} people you've met")
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(top = 8.dp, bottom = 30.dp), Arrangement.spacedBy(16.dp)) {
            if (!can && Main.demo == null) Section {
                Say("Crowdhum isn't allowed to use Bluetooth. Without it, only people on the same Wi-Fi can reach you.", color = Coral, modifier = Modifier.padding(16.dp))
                Act("Open Settings") { c.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", c.packageName, null))) }
            }
            if (now.contacts.isEmpty()) Section { Say("Tap + to meet someone. Hold your phones together, or scan a code.", 16, Quiet, modifier = Modifier.padding(16.dp)) }
            if (now.contacts.isNotEmpty()) Section {
                now.contacts.forEach { p ->
                    Row(Modifier.fillMaxWidth().padding(start = 10.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.size(52.dp).clip(CircleShape).clickable(role = Role.Button) { dressing = p.code }.semantics { contentDescription = "Choose a picture for ${p.name}" }, Alignment.Center) { Who(p) }
                        Say(p.name, 16, modifier = Modifier.weight(1f).padding(start = 8.dp))
                        val s = m.staying(p)
                        if (s != null && !s.lost) { Icon(Icons.Filled.Group, null, Modifier.size(18.dp), if (s.agreed) Mint else Quiet); Say(if (s.agreed) "Together" else "Asked", 15, if (s.agreed) Mint else Quiet, modifier = Modifier.padding(start = 6.dp)) }
                        else if (!p.reachable) Say(m.away(p), 15, Quiet)
                        Box {
                            var more by remember { mutableStateOf(false) }
                            Box(Modifier.size(52.dp).clip(CircleShape).clickable(role = Role.Button) { more = true }.semantics { contentDescription = "More for ${p.name}" }, Alignment.Center) { Icon(Icons.Filled.MoreHoriz, null, Modifier.size(24.dp), Quiet) }
                            androidx.compose.material3.DropdownMenu(more, { more = false }, containerColor = Raised) {
                                @Composable fun Pick(what: String, icon: androidx.compose.ui.graphics.vector.ImageVector, ink: androidx.compose.ui.graphics.Color = Paper, tap: () -> Unit) =
                                    androidx.compose.material3.DropdownMenuItem({ Say(what, 16, ink, bold = true) }, { more = false; tap() }, leadingIcon = { Icon(icon, null, Modifier.size(22.dp), ink) })
                                Pick("Message", Icons.Filled.ChatBubble) { m.go { write(p) } }
                                if ((p.reachable || p.elsewhere != null) && !m.highRisk) Pick("Find", Icons.Filled.Navigation) { m.go { act { it.find(p.code) } } }
                                if (s != null) Pick("Stop staying together", Icons.Filled.Group) { m.go { act { it.letStay(p.code, false) } } }
                                else if ((p.reachable || p.elsewhere != null) && !m.highRisk) Pick("Stay together", Icons.Filled.Group) { m.go { if (act { it.stay(p.code) } != null) say("Asked ${p.name}. Once they say yes, you both get an alert if your phones lose each other.") } }
                                Pick("Choose a picture", Icons.Filled.Mood) { dressing = p.code }
                                Pick("Remove", Icons.Filled.PersonRemove, Coral) { removing = p }
                            }
                        }
                    }
                }
            }
            if (now.contacts.any { !it.reachable && it.elsewhere == null }) Say("If someone can't be reached, check that you're both in the same crowd and have added each other.", 14, Quiet, modifier = Modifier.padding(horizontal = 16.dp))
        }
    }
    now.contacts.find { it.code == dressing }?.let { p -> Dress(p) { dressing = null } }
    removing?.let { p ->
        Ask("Remove ${p.name}? Their warnings stop counting for you, and your messages with them are erased from this phone. They aren't told. To undo it, meet again.",
            "Remove ${p.name}" to { m.go { if (act { it.remove(p.code) } != null) say("${p.name} is removed.") } }) { removing = null }
    }
}

/** Pick an emoji for someone, or go back to their letter. */
@Composable
private fun Dress(p: Contact, close: () -> Unit) = Over(p.name, close, leave = "Done") {
    fun pick(l: String?) = Model.go { if (act { it.setLook(p.code, l) } != null) close() }
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(20.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
        Who(p, 88)
        Say("Only you see this.", 16, Quiet)
        for (row in remember { looks() }.chunked(6)) Row(Modifier.fillMaxWidth(), Arrangement.SpaceEvenly) {
            for (l in row) Box(Modifier.size(50.dp).clip(CircleShape).background(if (p.look == l) Sky else androidx.compose.ui.graphics.Color.Transparent).clickable(role = Role.Button) { pick(l) }.semantics { selected = p.look == l }, Alignment.Center) { Say(l, 28, lines = 1) }
        }
        if (p.look.isNotEmpty()) Link("Use their letter") { pick(null) }
    }
}

/** Settings, from the menu. */
@Composable
fun Options(close: () -> Unit) {
    val m = Model
    val now = m.now
    val canPhone = remember(m.permissions) { m.canPhoneLock }
    var locking by remember { mutableStateOf(false) }
    var burning by remember { mutableStateOf(false) }
    var erasing by remember { mutableStateOf(false) }
    var narrowing by remember { mutableStateOf(false) }
    Over("Settings", close, leave = "Done") {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp).padding(bottom = 14.dp), Arrangement.spacedBy(16.dp)) {
            Section { Toggle("High-risk mode", m.highRisk) { if (it && now.crowds.size > 1) narrowing = true else m.risk(it) } }
            if (narrowing) Ask("High-risk mode uses one crowd. Only ${now.crowdName}, the one on screen, stays. You leave the others, and their messages are erased from this phone.", "Turn it on" to { m.risk(true) }) { narrowing = false }
            Say("Hold to wipe on every screen, no public chat.", 14, Quiet)
            if (!m.highRisk) { MyName(); Say("Filled in for people you meet. Nobody else sees it.", 14, Quiet) }
            Section {
                if (now.canLock) {
                    Act("Lock now") { m.byHand = true; m.go { act { it.lock() } } }
                    Toggle("Lock when I leave the app", m.lockOnLeaving) { m.lockOnLeaving = it }
                }
                // Someone can hold a phone up to your face or finger, so not offered in high-risk mode.
                if (canPhone && !m.highRisk && !(now.canLock && m.phoneLocked)) Act(if (now.canLock) "Unlock with fingerprint, face or PIN instead" else "Lock with fingerprint, face or PIN") { m.go { lockWithPhone() } }
                if (!now.canLock || m.phoneLocked) Act(if (now.canLock) "Use a passphrase instead" else "Lock with a passphrase") { locking = true }
            }
            Say(if (!now.canLock && m.highRisk) "Without a lock, everything is gone when Crowdhum closes." else if (!now.canLock) "Saved on this phone, encrypted: your people, crowd and messages. Anyone who can open your phone can open Crowdhum too, unless you lock it." else "Saved on this phone, encrypted. Crowdhum keeps running with the screen off, which uses more battery." +
                (if (!m.phoneLocked) "" else if (m.highRisk) " Someone could make you unlock with your face or finger. A passphrase is safer." else " If you turn off your phone's lock, what's saved can't be opened again."), 14, Quiet)
            if (!m.highRisk) {
                Section { Toggle("Public chat and pins", m.publicOn) { m.public(it) } }
                Say("Read and write with anyone around, strangers too. They see a made-up name, not yours. Off, you don't see those messages or pins. Pins from people you've met show either way. Warnings reach you either way." + if (now.crowds.size > 1) " This counts for all your crowds." else "", 14, Quiet)
                Section { Toggle("Message alerts", m.messageAlerts) { m.alertMessages(it) } }
                Say("A soft buzz and who it's from, for people you've met. Not for Public or reactions. Warnings always alert you." + (if (now.canLock && m.lockOnLeaving) " While Crowdhum is locked, nothing can alert you." else ""), 14, Quiet)
            }
            Section { Toggle("Save maps automatically", m.saveMaps, !m.highRisk) { m.mapsByThemselves(it) } }
            Say("The street map around you, and the next one near its edge. About 20 MB each, also over mobile data. The map server sees your internet address and which 20 km area you're in. Never by itself in high-risk mode.", 14, Quiet)
            Section {
                var picking by remember { mutableStateOf(false) }
                Box {
                    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).clickable(role = androidx.compose.ui.semantics.Role.DropdownList) { picking = true }.padding(horizontal = 16.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) { Say("Voice typing", modifier = Modifier.weight(1f)); Say(m.tongue.title, color = Sky, bold = true) }
                    androidx.compose.material3.DropdownMenu(picking, { picking = false }, containerColor = Raised) { for (t in Tongue.entries) androidx.compose.material3.DropdownMenuItem({ Say(t.title, 16, if (t == m.tongue) Sky else Paper, bold = true) }, { picking = false; m.speak(t) }) }
                }
            }
            Say("The language you speak when you tap the microphone. It works without internet.", 14, Quiet)
            Section {
                Toggle("Keep the screen on", m.stayAwake) { m.stayAwake = it }
                Act("Bluetooth status") { m.go { act { it.status() } } }
            }
            Section {
                Act("Become someone new", Coral) { burning = true }
                Act("Erase everything", Coral) { erasing = true }
            }
        }
    }
    if (burning) Ask("Forget everyone you've met and every message? People near you are told to stop trusting the old you.\n\nThen Crowdhum goes quiet for about 20 minutes, so it's harder to link the new you to the old. No warnings reach you in that time.",
        "Become someone new" to { close(); m.go { burn(true) } }, "Skip the quiet time" to { close(); m.go { burn(false) } }) { burning = false }
    if (erasing) Ask("Erase everything and close Crowdhum? It can't be undone.", "Erase everything" to { m.wipe() }) { erasing = false }
    if (locking) Passphrase { locking = false }
}
@Composable
fun Invite(close: () -> Unit) {
    // The one this was opened for: a tapped notice can switch crowds meanwhile.
    val crowd = remember { Model.now.crowd ?: "" }
    fun made(n: String) = n.startsWith("Crowd ")
    var name by remember { mutableStateOf(Model.now.crowdName.takeUnless(::made) ?: "") }
    Over("Invite", {
        val n = name.trim()
        if (crowd == Model.now.crowd && n != Model.now.crowdName && !(n.isEmpty() && made(Model.now.crowdName))) Model.go { act { it.nameCrowd(n) } }
        close()
    }, leave = "Done") {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(20.dp), Alignment.CenterHorizontally) {
            Field(name, "Name this crowd, e.g. Family") { name = it }
            Qr(crowdQr(crowd, name.trim()), 280)
            Text(crowd, color = Paper, fontSize = 20.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold)
            Text("Anyone with this code can see who is nearby. Only show it to people you'd bring along.", color = Quiet, fontSize = 15.sp, textAlign = TextAlign.Center)
        }
    }
}
/** One more crowd, without closing the app. `started`: a new one, so now it's time to invite people. */
@Composable
fun OwnCrowd(close: () -> Unit, started: () -> Unit) {
    val m = Model
    var code by remember { mutableStateOf("") }
    var scanning by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    fun go(c: String?, name: String = "", then: () -> Unit) {
        if (busy) return
        busy = true
        m.go { val ok = join(c, name); busy = false; if (ok) then() }
    }
    fun join(c: String, name: String = "") = go(c, name) { close(); m.say("You're in. The people you've met can reach you here once they join too.") }
    // Decided once: joining changes it while this is still on screen.
    val title = remember { if (m.now.crowd != null || m.now.crowds.size > 1) "Another crowd" else "Your own crowd" }
    val open = remember { m.now.crowds.any { it.code == null } }
    Over(title, { if (!busy) close() }) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
            Say(if (m.highRisk) "You'll leave the crowd you're in. The people you've met stay on your list, but you can only reach each other once they join the same crowd." else "You stay in the crowds you're in, up to three. Switch at the top of the screen. What you send goes only to the one you picked.", color = Quiet, modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp))
            Big("Start a new crowd", Sky, OnSky, on = !busy) { go(newCrowdCode(), then = started) }
            Say("Or join one", 18, bold = true, modifier = Modifier.fillMaxWidth().padding(top = 20.dp))
            // In high-risk mode there's no public chat.
            if (!m.highRisk && !open) Big("People nearby", Raised, Paper, on = !busy) { go(null, then = close) }
            Big("Scan an invitation", Raised, Paper, on = !busy) { scanning = true }
            Field(code, "Crowd code", capitals = true) { code = it }
            Big("Join", Raised, Paper, on = code.isNotBlank() && !busy) { join(code) }
            if (busy) CircularProgressIndicator()
        }
    }
    if (scanning) Over("Scan the invitation", { scanning = false }) {
        Lens { t -> val s = readQr(t); if (s is Scanned.Crowd) { scanning = false; join(s.code, s.name) } else m.say("That's a different kind of code.") }
    }
}
@Composable
private fun Section(content: @Composable ColumnScope.() -> Unit) = Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Panel), content = content)
@Composable
private fun Act(text: String, color: androidx.compose.ui.graphics.Color = Sky, tap: () -> Unit) = Box(Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = tap).padding(16.dp)) { Say(text, 16, color) }

@Composable
fun Passphrase(close: () -> Unit) {
    var one by remember { mutableStateOf("") }
    var two by remember { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    fun save() { val p = one; saving = true; Model.go { val ok = lockWith(p); saving = false; if (ok) { one = ""; two = ""; close() } } }
    Over("Passphrase", close, { if (one.length >= 10 && one == two && !saving) Link("Set") { save() } }) {
        Column(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp)) {
            Field(one, "Passphrase", secret = true) { one = it }
            Field(two, "The same again", secret = true) { two = it }
            Say(if (two.isNotEmpty() && one != two) "They don't match yet." else "At least 10 letters; a few random words is best. It can't be recovered, and 5 wrong tries wipe everything.", 14, Quiet)
        }
    }
}

private enum class Way { TOGETHER, SCAN, MINE }

/** Ways to meet someone: hold the phones together, scan theirs, show yours. */
@Composable
fun Meet(close: () -> Unit) = Full(close) {
    val m = Model
    var way by remember { mutableStateOf(if (Main.demo == "mycode" || Main.demo == "asked") Way.MINE else if (m.highRisk || Main.demo == "scan") Way.SCAN else Way.TOGETHER) }
    var found by remember { mutableStateOf(if (Main.demo == "found") Someone("x", "Liz") else null) }
    // Both are done, unless someone else is waiting.
    var leaving by remember { mutableStateOf(false) }
    var laptop by remember { mutableStateOf(false) }
    var cheering by remember { mutableStateOf(false) }
    fun scanned(a: Added) {
        found = null
        if (a == Added.ELSEWHERE) return close()
        cheering = !m.highRisk
        if (a == Added.ASKED) leaving = true else way = Way.MINE
    }
    val view = LocalView.current
    if (cheering) LaunchedEffect(Unit) {
        view.performHapticFeedback(if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.LONG_PRESS)
        delay(1300)
        cheering = false
    }
    if (leaving) LaunchedEffect(Unit) { if (!m.highRisk) delay(1300); leaving = false; if (m.now.asking.isEmpty() && found == null) close() }
    if (m.now.locked) LaunchedEffect(Unit) { close() }
    LaunchedEffect(m.now.together) { val n = m.now.together; if (n != null) { m.say("You and $n have added each other."); cheering = !m.highRisk; leaving = true } }
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            Row(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                Row(Modifier.weight(1f).background(Panel, RoundedCornerShape(12.dp)).padding(4.dp)) {
                    for ((t, v) in (if (m.highRisk) listOf<Pair<String, Way>>() else listOf("Together" to Way.TOGETHER)) + listOf("Scan" to Way.SCAN, "My code" to Way.MINE)) Box(Modifier.weight(1f).heightIn(min = 44.dp).clip(RoundedCornerShape(9.dp)).background(if (way == v) Raised else Panel).clickable { way = v }.semantics { selected = way == v }, Alignment.Center) { Say(t, 16, Paper, bold = true) }
                }
                Box(Modifier.size(48.dp).clip(CircleShape).background(Raised).clickable(role = Role.Button, onClick = close).semantics { contentDescription = "Close" }, Alignment.Center) { Icon(Icons.Filled.Close, null, tint = Paper) }
            }
            val f = found
            // Not in high-risk mode, where a buzz should only ever mean danger.
            val a = m.now.asking.firstOrNull()
            if (f != null) Name(f, false, { scanned(it) }) { found = null }
            else if (a != null) key(a.code) { Name(Someone(a.code, a.name, touched = a.touched), true, { cheering = !m.highRisk; leaving = true }) { m.go { act { it.turnDown(a.code) } } } }
            else if (way == Way.TOGETHER && !m.highRisk) Together { way = Way.SCAN }
            else if (way == Way.MINE) Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(20.dp), Alignment.CenterHorizontally) {
                var card by remember { mutableStateOf<String?>(null) }
                // A new secret now and then, and at once when the name changes.
                LaunchedEffect(m.now.myName, m.highRisk) {
                    val plain = personQr(m.now.myCode)
                    while (true) { card = if (m.highRisk) plain else m.act { it.myQr() } ?: plain; delay(300_000) }
                }
                if (!m.highRisk) MyName()
                val q = card
                if (q != null) Qr(q, 300) else Spacer(Modifier.size(300.dp))
                Say(if (m.highRisk) "Let them scan this, face to face" else "Let them scan this, face to face. Then you tap Add too.", color = Quiet)
                if (laptop) Column(verticalArrangement = Arrangement.spacedBy(10.dp)) { Say("Sent to laptops nearby. Every letter must match on their screen:", 15, Paper); Code(m.now.myCode) }
                Small(if (laptop) "Send it again" else "They're on a laptop") {
                    laptop = true
                    m.go { val n = act { it.showCode() } ?: return@go; say(if (n == 0u) "Nobody is connected yet. It goes to anyone who connects in the next 2 minutes." else "Sent to ${if (n == 1u) "1 device" else "$n devices"}.") }
                }
            } else Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
                Box(Modifier.weight(1f).fillMaxWidth().clip(RoundedCornerShape(20.dp))) {
                    Lens { t ->
                        when (val s = readQr(t)) {
                            is Scanned.Person -> if (s.code == m.now.myCode) m.say("That's your own code.") else found = Someone(s.code, s.name, s.ticket)
                            is Scanned.Crowd -> m.say("That's a crowd invitation. Tap the menu at the top, then Start or join ${if (m.now.crowd == null) "a crowd" else "another crowd"}.")
                            is Scanned.Other -> m.say("That isn't a Crowdhum code.")
                        }
                    }
                }
                Say("Scan the code on their phone or laptop", color = Quiet)
                m.now.nearby.take(2).forEach { k -> Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) { Say("Shown nearby. Does every letter match their screen?", 15, Paper, bold = true); Code(k); Small("It matches") { found = Someone(k, "") } } }
            }
        }
        AnimatedVisibility(cheering, Modifier.align(Alignment.Center), enter = scaleIn(spring(0.55f), 0.3f) + fadeIn(), exit = fadeOut()) { Icon(Icons.Filled.CheckCircle, null, Modifier.background(Ink, CircleShape).size(150.dp), Mint) }
    }
}
@Composable
private fun Code(c: String) = Text(spaced(c), color = Paper, fontSize = 16.sp, fontFamily = FontFamily.Monospace)

/** Two phones held next to each other, both on this screen. People compare the pictures, as anyone near could be at the other end. */
@Composable
private fun Together(scan: () -> Unit) {
    val m = Model
    var slow by remember { mutableStateOf(false) }
    // The name is part of what we promise them, so start over when it changes.
    LifecycleEventEffect(Lifecycle.Event.ON_START) { m.go { act { it.touch(true) } } }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { m.go { act { it.touch(false) } } }
    LaunchedEffect(m.now.myName) { m.act { it.touch(true) } }
    DisposableEffect(Unit) { onDispose { m.go { act { it.touch(false) } } } }
    LaunchedEffect(Unit) { delay(12_000); slow = true }
    val found = m.now.touching
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(top = 24.dp, bottom = 80.dp), Arrangement.spacedBy(20.dp), Alignment.CenterHorizontally) {
        if (found.isEmpty()) {
            CircularProgressIndicator(Modifier.padding(vertical = 24.dp).size(64.dp), Sky)
            Say("Hold your phones together", 24, Paper, bold = true)
            Say("Both of you open this screen. Then the same three pictures show up on both phones.", 16, Quiet)
            MyName()
            if (slow) {
                Say("Nothing yet? Check that Bluetooth is on and you're both in the same crowd. Or scan a code instead.", 15, Quiet)
                Small("Scan a code") { scan() }
            }
        } else {
            Say(if (found.size == 1) "Same pictures on both phones?" else "Which pictures are on their phone?", 24, Paper, bold = true)
            found.forEach { t ->
                key(t.id) {
                    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(20.dp)).background(Panel).padding(20.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
                        Row(horizontalArrangement = Arrangement.spacedBy(18.dp)) { t.pictures.forEach { Text(it, fontSize = 60.sp) } }
                        if (t.waiting) Say("Now they tap Same too", 16, Quiet)
                        else {
                            Big("Same") { m.go { act { it.same(t.id, true) } } }
                            Link("Different") { m.go { act { it.same(t.id, false) } } }
                        }
                    }
                }
            }
            Say("Look at their screen before you tap. Anyone nearby could be meeting someone too.", 15, Quiet)
        }
    }
}

/** Someone whose code we have. `touched`: not by scanning, both said the pictures are the same. */
private class Someone(val code: String, val name: String, val ticket: String? = null, val touched: Boolean = false)

/** What we call ourselves. Goes into our code and nowhere else. */
@Composable
fun MyName() {
    val m = Model
    val focus = LocalFocusManager.current
    var name by remember(m.now.myName) { mutableStateOf(m.now.myName) }
    fun save() { val n = name; focus.clearFocus(); m.go { act { it.setName(n) } } }
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Field(name, "Your name, so they needn't type it", Modifier.weight(1f), done = { save() }) { name = it }
        if (name.trim() != m.now.myName) Small("Save") { save() }
    }
}

/** `asking`: they scanned us, rather than we them. */
@Composable
private fun Name(who: Someone, asking: Boolean, done: (Added) -> Unit, cancel: () -> Unit) {
    val code = who.code
    var name by remember { mutableStateOf(who.name) }
    val focus = remember { FocusRequester() }
    // With a name filled in, one tap is enough.
    LaunchedEffect(Unit) { if (who.name.isEmpty()) focus.requestFocus() }
    // One person must never count as two, or they could confirm a warning alone.
    var twice by remember { mutableStateOf(false) }
    fun save(again: Boolean = false) {
        val n = name
        if (!again && Model.now.contacts.any { it.name.equals(n.trim(), true) && it.code != code }) { twice = true; return }
        if (n.isBlank()) return
        val back = !Model.highRisk
        Model.go {
            if (asking) {
                if (act { if (again) it.meetAgain(code, n) else it.meet(code, n) } != null) { say("You and $n have added each other."); done(Added.ASKED) }
                return@go
            }
            val got = act { it.meetScanned(code, n, again, who.ticket, back) } ?: return@go
            say(when (got) {
                Added.ASKED -> "$n is added. Now they tap Add on their phone."
                Added.SCAN_BACK -> "$n is added. Now let them scan yours."
                Added.ELSEWHERE -> "$n is added, but you're in different crowds. Join the same one to reach each other."
            })
            done(got)
        }
    }
    if (twice) Ask("You already know someone called $name. Is this the same person? They get a new code when they erase Crowdhum, or when it closes without a lock in high-risk mode.",
        "Same person, new code" to { save(true) }, "Someone else, I'll pick another name" to { focus.requestFocus() }) { twice = false }
    Column(Modifier.padding(20.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
        Say(if (asking && !who.touched) "${who.name.ifEmpty { "Someone" }} scanned your code" else if (who.name.isEmpty()) "What will you call them?" else "Add ${who.name}?", 24, Paper, bold = true, modifier = Modifier.fillMaxWidth())
        if (asking && !who.touched) Say("Only add them if you just saw them scan it.", 16, Quiet, modifier = Modifier.fillMaxWidth())
        Field(name, "Nickname, only you see it", Modifier.focusRequester(focus), done = { save() }) { name = it }
        Big("Add them", on = name.isNotBlank(), tap = { save() })
        Link(if (asking) "Don't add them" else "Cancel", tap = cancel)
    }
}

@Composable
fun Welcome() {
    val m = Model
    if (!m.introduced) { Intro("Get started") { m.gotIt() }; return }
    var joining by remember { mutableStateOf(false) }
    var scanning by remember { mutableStateOf(false) }
    var code by remember { mutableStateOf("") }
    var need by remember { mutableIntStateOf(3) }
    fun go(crowd: String?, name: String = "") { if (!m.starting) m.start(crowd, need, name) }
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
        Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
            Row(Modifier.fillMaxWidth().padding(top = 60.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) { Flock(64); Say("Crowdhum", 44, bold = true) }
            Say("Chat and warnings without internet.", 20, Quiet, modifier = Modifier.fillMaxWidth().padding(bottom = 36.dp))
            if (joining) {
                Field(code, "Crowd code", capitals = true) { code = it }
                Big("Join", on = code.isNotBlank()) { go(code) }
                Big("Scan an invitation", Raised, Paper) { scanning = true }
                Link("Go back") { joining = false; code = "" }
            } else {
                // In high-risk mode there's no public chat, and a crowd with a code is safer.
                if (!m.highRisk) {
                    Big("Chat with people nearby", Sky, OnSky, icon = Icons.Filled.Public, modifier = Modifier.heightIn(min = 68.dp)) { go(null) }
                    Say("No code needed. Public chat is off until you turn it on.", 15, Quiet, modifier = Modifier.padding(bottom = 22.dp))
                }
                Big("Join with a crowd code", if (m.highRisk) Paper else Raised, if (m.highRisk) Ink else Paper) { joining = true }
                Big("Start a new crowd", Raised, Paper) { go(newCrowdCode()) }
                if (m.highRisk) Link("Open crowd, visible to anyone with Crowdhum") { go(null) }
                Row(Modifier.padding(top = 20.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    Say("$need people to confirm a warning", modifier = Modifier.weight(1f))
                    Small("\u2212", on = need > 2) { need-- }
                    Small("+", on = need < 6) { need++ }
                }
            }
            Say("Still being tested. Don't rely on it in an emergency.", 14, Quiet, modifier = Modifier.fillMaxWidth().padding(top = 8.dp))
        }
        // Not above the keyboard.
        if (!joining) Text("© ${java.time.Year.now()}, A Patrick Project", Modifier.fillMaxWidth().padding(vertical = 8.dp), color = Quiet, fontSize = 12.sp, textAlign = TextAlign.Center)
        }
        if (m.starting) CircularProgressIndicator(Modifier.align(Alignment.Center))
    }
    if (scanning) Over("Scan the invitation", { scanning = false }) {
        Lens { t -> val s = readQr(t); if (s is Scanned.Crowd) { scanning = false; go(s.code, s.name) } else m.say("That's a different kind of code.") }
    }
}

/** Once, before anything else, and again from the menu: what it's for, in four slides. `end`: on the button that ends it. */
@Composable
fun Intro(end: String, done: () -> Unit) = Column(Modifier.fillMaxSize()) {
    val last = 3
    val pages = androidx.compose.foundation.pager.rememberPagerState(Main.slide) { last + 1 }
    val page = pages.currentPage
    val move = rememberCoroutineScope()
    androidx.activity.compose.BackHandler(page > 0) { move.launch { pages.animateScrollToPage(page - 1) } }
    Row(Modifier.fillMaxWidth().height(48.dp).padding(horizontal = 12.dp), Arrangement.End) { if (page < last) Link("Skip", Quiet, done) }
    androidx.compose.foundation.pager.HorizontalPager(pages, Modifier.weight(1f)) { n ->
        when (n) {
            0 -> Slide("Together, even without a network", "Crowdhum links phones directly, over Bluetooth and Wi-Fi. No internet, no account.", { Flock(132) }) {
                val all = listOf(Icons.Filled.MusicNote to "Festivals, concerts", Icons.Filled.Stadium to "Stadiums", Icons.Filled.Terrain to "Hikes, ski trips", Icons.Filled.DirectionsBoat to "Cruises", Icons.Filled.ShoppingCart to "Big stores", Icons.Filled.FlashOff to "Power cuts, storms")
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    for (row in all.chunked(2)) Row(Modifier.height(IntrinsicSize.Max), Arrangement.spacedBy(10.dp)) {
                        for ((icon, name) in row) Row(Modifier.weight(1f).fillMaxHeight().heightIn(min = 54.dp).background(Panel, RoundedCornerShape(14.dp)).padding(horizontal = 12.dp, vertical = 6.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) { Icon(icon, null, Modifier.size(24.dp), Sky); Say(name, 15, bold = true) }
                    }
                }
            }
            1 -> Slide("Find your people", "When the signal is jammed and nobody gets your texts.", { Round(Icons.Filled.Navigation, Sky) }) {
                Point(Icons.Filled.ChatBubble, "Chat with your group", "Words, photos and 5-second videos. Hold your phones together once to add each other.")
                Point(Icons.Filled.Navigation, "Find a friend", "An arrow points the way, once they say yes.")
                Point(Icons.Filled.DirectionsCar, "Find your car", "Save where you parked, and share it.")
            }
            2 -> Slide("Look out for each other", "What people near you see, on your map.", { Round(Icons.Filled.Warning, Amber) }) {
                Point(Icons.Filled.Warning, "Warn people nearby", "One person can be wrong, so a warning is confirmed once several people say they see it.")
                Point(Icons.Filled.Flag, "Agree on a meeting place", "Propose a plan, and see who backs it.")
            }
            else -> Slide("Pick your crowd", "You can be in up to three at once.", { Round(Icons.Filled.Groups, Mint) }) {
                Point(Icons.Filled.Public, "People nearby", "Anyone around with Crowdhum. Public chat with them is off until you turn it on.")
                Point(Icons.Filled.PersonAdd, "Your own crowd", "Family, friends or a club. Only people you invite.")
                Point(Icons.Filled.Bluetooth, "Keep Crowdhum running", "Phones in between pass messages on, so the more there are, the further you reach.")
            }
        }
    }
    Column(Modifier.padding(start = 24.dp, end = 24.dp, top = 8.dp, bottom = 20.dp), Arrangement.spacedBy(18.dp), Alignment.CenterHorizontally) {
        Row(Modifier.clearAndSetSemantics { contentDescription = "Slide ${page + 1} of ${last + 1}" }, Arrangement.spacedBy(8.dp)) { for (i in 0..last) Box(Modifier.size(if (i == page) 24.dp else 8.dp, 8.dp).background(if (i == page) Sky else Edge, CircleShape)) }
        Big(if (page < last) "Next" else end, Sky, OnSky) { if (page < last) move.launch { pages.animateScrollToPage(page + 1) } else done() }
    }
}
@Composable
private fun Slide(title: String, text: String, picture: @Composable () -> Unit, below: @Composable ColumnScope.() -> Unit) = Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 16.dp), Arrangement.spacedBy(22.dp)) {
    Box(Modifier.fillMaxWidth().height(150.dp), Alignment.Center) { picture() }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) { Say(title, 32, bold = true, modifier = Modifier.semantics { heading() }); Say(text, 19, Quiet) }
    below()
}
@Composable
private fun Round(icon: androidx.compose.ui.graphics.vector.ImageVector, ink: androidx.compose.ui.graphics.Color) = Box(Modifier.size(132.dp).background(Raised, CircleShape), Alignment.Center) { Icon(icon, null, Modifier.size(64.dp), ink) }
@Composable
fun Point(icon: androidx.compose.ui.graphics.vector.ImageVector, title: String, text: String) = Row(Modifier.fillMaxWidth().semantics(true) {}, Arrangement.spacedBy(16.dp)) {
    Icon(icon, null, Modifier.size(28.dp), Sky)
    Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) { Say(title, 18, bold = true); Say(text, 16, Quiet) }
}

@Composable
fun LockScreen() {
    val m = Model
    var pass by remember { mutableStateOf("") }
    var trying by remember { mutableStateOf(false) }
    fun open() { val p = pass; if (p.isEmpty() || trying) return; pass = ""; trying = true; m.go { unlock(p); trying = false } }
    // Asked by itself once, not again each time it's turned down.
    var asked by remember { mutableStateOf(m.byHand) }
    LaunchedEffect(Unit) { m.byHand = false }
    fun phone() { if (trying) return; asked = true; trying = true; m.go { unlockWithPhone(); trying = false } }
    // Held up to your face by someone else, it shouldn't just open.
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { if (m.phoneLocked && !m.highRisk && !asked) phone() }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { if (!trying) asked = false }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
        Spacer(Modifier.height(40.dp))
        Flock(100)
        Say("Locked", 32, bold = true)
        if (m.phoneLocked) {
            Spacer(Modifier.height(20.dp))
            Big(if (trying) "Checking..." else "Unlock", on = !trying, tap = ::phone)
            Say("With your fingerprint, face or PIN", 14, Quiet)
        } else {
        Field(pass, "Passphrase", Modifier.padding(top = 20.dp), secret = true, done = ::open) { pass = it }
        Say(if (m.now.triesLeft == 1u) "One more wrong try wipes everything" else "${m.now.triesLeft} wrong tries wipe everything", 14, Quiet)
        Big(if (trying) "Checking..." else "Unlock", on = pass.isNotEmpty() && !trying, tap = ::open)
        }
        Spacer(Modifier.height(30.dp))
        HoldToWipe()
    }
}
