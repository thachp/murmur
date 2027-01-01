package io.github.thachp.murmur

import android.graphics.Bitmap
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.DirectionsWalk
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Place
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Flag
import androidx.compose.material.icons.filled.Groups
import androidx.compose.material.icons.filled.Public
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import uniffi.murmur_phone.*

/** Messages, with warnings and plans in between. Those are for everyone, so not in private chats. */
private class Entry(val id: String, val at: ULong, val what: Any)

/** Everyone we've met, anyone in the crowd, or one person by their code. */
private sealed interface To {
    data object Met : To
    data object Anyone : To
    data class One(val code: String) : To
}
private fun tags(text: String): Set<String> = if ('#' in text) splitTags(text).mapNotNull { it.tag }.toSet() else setOf()

@Composable
fun Chat() {
    val now = Model.now
    val still = Model.highRisk
    var to by remember { mutableStateOf<To>(Model.calling?.also { Model.calling = null }?.let { To.One(it) } ?: if (Main.demo == "public" || (Model.nearby && !Model.highRisk && Model.publicOn)) To.Anyone else To.Met) }
    // Only messages with this hashtag.
    var tag by remember { mutableStateOf<String?>(null) }
    var text by remember { mutableStateOf("") }
    // About to be sent, to whoever is in front. Never kept for later.
    var shot by remember { mutableStateOf<Shot?>(null) }
    // A voice message that couldn't go.
    var unsent by remember { mutableStateOf<Said?>(null) }
    // The message being answered, by id.
    var answering by remember { mutableStateOf<String?>(null) }
    val typing = remember { FocusRequester() }
    val focus = LocalFocusManager.current
    // The tabs are hidden while typing, so tapping the messages is a way out.
    val away = Modifier.pointerInput(Unit) { detectTapGestures { focus.clearFocus() } }
    // What's typed stays with whom it was for, so it can't go to strangers by mistake.
    val drafts = remember { mutableMapOf<To, String>() }
    val c = LocalContext.current
    val ear = remember { Ear(c.applicationContext) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { ear.cancel(); Speaker.stop() }
    DisposableEffect(Unit) { onDispose { ear.cancel(); Speaker.stop() } }
    val person = (to as? To.One)?.let { t -> now.contacts.find { it.code == t.code } }
    fun go(next: To) {
        if (next != to) { ear.cancel(); answering = null; shot = null; unsent = null; drafts[to] = text; text = drafts[next] ?: ""; to = next }
        tag = null
    }
    // They're gone. What was meant for them alone must not go to everyone. And in high-risk mode there's no
    // public chat: strangers could use it to send people into a trap.
    if (to is To.One && person == null || to == To.Anyone && (still || !Model.publicOn)) { text = ""; shot = null; unsent = null; drafts.remove(to); to = To.Met; tag = null; ear.cancel() }
    if (still || !Model.publicOn) drafts.remove(To.Anyone)
    val said = if (to == To.Anyone) now.posts else now.chat.filter { it.only == person?.name }
    val lines = remember(now, to, tag, Model.highRisk) {
        val t = tag
        val all = (if (t == null) said else said.filter { t in tags(it.text) }).map { Entry("l" + it.id, it.at, it) }.toMutableList()
        if (to == To.Met && t == null) {
            // A stranger's only once confirmed, or anyone could fill the chat.
            val met = now.contacts.map { it.name }.toSet()
            fun ours(from: String, sure: Boolean) = sure || from.isEmpty() || from in met
            now.alerts.filter { ours(it.from, it.sure) }.mapTo(all) { Entry("a" + it.id, it.at, it) }
            now.plans.filter { ours(it.from, it.sure) }.mapTo(all) { Entry("p" + it.id, it.at, it) }
            // Strangers' stay on the map.
            Model.pins.filter { it.met }.mapTo(all) { Entry("n" + it.id, it.at, it) }
        }
        all.sortedByDescending { it.at }
    }
    // Hashtags in use here, those from the most people first, so one person can't fill the row.
    val tagged = remember(now, to) {
        said.flatMap { l -> tags(l.text).map { it to l } }.groupBy({ it.first }, { it.second }).entries
            .sortedWith(compareByDescending<Map.Entry<String, List<Line>>> { e -> e.value.map { it.from }.toSet().size }.thenByDescending { e -> e.value.maxOf { it.at } }).take(8).map { it.key }
    }
    // The chat in front, if it has new messages: they're being read now.
    val looking = when (val t = to) { To.Met -> ""; is To.One -> t.code; To.Anyone -> null }?.takeIf { tag == null && (it in now.unread || it.isEmpty() && Model.fresh) }
    LaunchedEffect(looking) { if (looking != null) Model.act { it.read(looking.ifEmpty { null }) } }
    // Gone if it's erased meanwhile.
    val answered = said.find { it.id == answering }
    // Is there anyone it could go to?
    val heard = to == To.Anyone || now.contacts.isNotEmpty()
    val ready = (text.isNotBlank() || shot != null) && heard
    // Asking first, as it gives away exactly where we are.
    var meeting by remember { mutableStateOf(false) }
    // One quick message is on its way, so a second tap doesn't send it twice.
    var quick by remember { mutableStateOf(false) }
    // Where a message says to meet, with the arrow on screen.
    var going by remember { mutableStateOf<uniffi.murmur_phone.Place?>(null) }
    fun reached(away: UInt) { if (away > 0u) Model.say(if (away == 1u) "One person is out of reach. They'll get it if they come near within the hour." else "$away people are out of reach. They'll get it if they come near within the hour.") }
    /** Sent at once, whatever's being written stays. With a place: meet there. */
    fun quickly(t: String, place: uniffi.murmur_phone.Place? = null) {
        val whom = to
        if (whom == To.Anyone || quick) return
        quick = true
        val who = (whom as? To.One)?.code
        val re = answered?.id
        Model.go {
            val away = act { if (place != null) it.meetHere(place, who) else it.chat(t, who, re) }
            if (away != null) {
                if (place == null && answering == re) answering = null
                tag = null
                reached(away)
                kotlinx.coroutines.delay(1000)
            }
            quick = false
        }
    }
    val askWhere = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions()) {
        if (c.may(android.Manifest.permission.ACCESS_FINE_LOCATION)) Where.watch(c) else Model.say("Location is off for Crowdhum. Turn it on in the phone's settings.")
    }
    fun meet() {
        if (!c.may(android.Manifest.permission.ACCESS_FINE_LOCATION) && Main.demo == null) askWhere.launch(arrayOf(android.Manifest.permission.ACCESS_FINE_LOCATION, android.Manifest.permission.ACCESS_COARSE_LOCATION))
        else if (Model.here != null) meeting = true
        else { Where.watch(c); Model.say("Your phone doesn't know where you are yet. Try again in a moment.") }
    }
    // Exactly, and as of now, by the time it's sent.
    Guiding(meeting)
    if (meeting) Ask(if (person == null) "Send exactly where you are to everyone you've met here?" else "Send exactly where you are to ${person.name}?", "Send it" to { Model.here?.let { quickly("", uniffi.murmur_phone.Place(it.latitude, it.longitude)) } }) { meeting = false }
    going?.let { ToSpot(it) { going = null } }
    /** A voice message goes as soon as the microphone is let go. */
    fun talk(s: Said) {
        val whom = to
        if (whom == To.Anyone) return
        unsent = null
        val re = answered?.id
        Model.go {
            // Kept if it couldn't go, e.g. as a photo is still on its way.
            val away = act { it.sendTalk(s.file, s.seconds.toUInt(), (whom as? To.One)?.code, re) } ?: run { if (to == whom) unsent = s; return@go }
            if (answering == re) answering = null
            tag = null
            reached(away)
        }
    }
    // Takes a moment for everyone nearby, which keeps spam down.
    var posting by remember { mutableStateOf(false) }
    fun send() {
        if (!ready || posting) return
        val (t, whom) = text to to
        val re = answered?.id
        val pic = shot
        // Taken away first, so a second tap can't send it twice.
        shot = null
        Model.go {
            var away = 0u
            if (pic != null && whom != To.Anyone) away = act { val who = (whom as? To.One)?.code; if (pic.video) it.sendVideo(pic.file, who, re) else it.sendPhoto(pic.file, who, re) } ?: run { if (to == whom) shot = pic; return@go }
            if (t.isNotBlank()) away = if (whom == To.Anyone) { posting = true; try { act { it.post(t, re) } ?: return@go } finally { posting = false }; 0u } else act { it.chat(t, (whom as? To.One)?.code, if (pic == null) re else null) } ?: return@go
            if (answering == re) answering = null
            // Unless they went on writing meanwhile.
            if (to == whom) { if (text == t) text = "" } else drafts.remove(whom)
            // Or it would look as if it wasn't sent.
            if (tag != null && tag !in tags(t)) tag = null
            reached(away)
        }
    }
    Column {
        // The wipe button has to be easy to hit, so it isn't squeezed in next to the people.
        if (still) Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 8.dp), Arrangement.spacedBy(8.dp, Alignment.End), Alignment.CenterVertically) { Modes(); HoldToWipe() }
        Row(Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 10.dp)) {
            // More people than fit fade out, rather than being cut off.
            Row(Modifier.weight(1f).graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen).drawWithContent {
                drawContent()
                val w = 20.dp.toPx()
                drawRect(Brush.horizontalGradient(listOf(Color.Black, Color.Transparent), size.width - w, size.width), Offset(size.width - w, 0f), Size(w, size.height), blendMode = BlendMode.DstIn)
            }.horizontalScroll(rememberScrollState()).padding(start = 8.dp, end = 20.dp), Arrangement.spacedBy(4.dp)) {
                Face("Everyone", to == To.Met, Icons.Filled.Groups, to != To.Met && ("" in now.unread || Model.fresh), spoken = "Everyone you've met") { go(To.Met) }
                // Strangers could use it to send people into a trap, so not when that matters.
                if (!still && Model.publicOn) Face("Public", to == To.Anyone, Icons.Filled.Public) { go(To.Anyone) }
                now.contacts.forEach { c -> Face(c.name, to == To.One(c.code), who = c, new = to != To.One(c.code) && c.code in now.unread) { go(To.One(c.code)) } }
            }
            if (!still) Box(Modifier.padding(start = 8.dp, end = 8.dp, top = 3.dp)) { Modes(plain = true) }
        }
        HorizontalDivider()
        if (tagged.isNotEmpty() || tag != null) Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 2.dp), Arrangement.spacedBy(4.dp)) { (listOfNotNull(tag.takeIf { it !in tagged }) + tagged).forEach { t -> Label(t, tag == t) { tag = if (tag == t) null else t } } }
        // With nobody met yet, strangers are who's left to talk to.
        if (lines.isEmpty() && tag == null && now.contacts.isEmpty() && !Model.publicOn && !still) TurnOn(Modifier.weight(1f).then(away)) { Model.public(true); go(To.Anyone) }
        else if (lines.isEmpty()) Say(when { tag != null -> "Nothing with this hashtag any more."; to == To.Anyone -> "No messages yet. They're erased after 3 hours."; now.contacts.isEmpty() -> "Meet someone first: tap +, then Meet someone."; to == To.Met -> "Only people you've met can read this. Messages are erased after 3 hours."; else -> "Only the two of you can read this. Messages are erased after 3 hours." },
            color = Quiet, modifier = Modifier.weight(1f).fillMaxWidth().then(away).padding(horizontal = 40.dp, vertical = 60.dp))
        // Another chat is another list, not lots of messages coming in.
        else key(to, tag) {
            val list = rememberLazyListState()
            // Newest at the bottom, and stay there as more come in.
            LaunchedEffect(lines.first().id) { if (list.firstVisibleItemIndex <= 1) { if (still) list.scrollToItem(0) else list.animateScrollToItem(0) } }
            LazyColumn(Modifier.weight(1f).fillMaxWidth().then(away), list, PaddingValues(16.dp), reverseLayout = true, verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.Bottom)) {
                items(lines, { it.id }) { e ->
                    Box(if (still) Modifier else Modifier.animateItem()) {
                        when (val w = e.what) {
                            is Line -> Bubble(w, if (to == To.Anyone && !w.mine) ({ Model.go { act { it.hide(w.id) } } }) else null, { answering = w.id; runCatching { typing.requestFocus() } }, if (to == To.Anyone) null else news(w, said, to == To.Met), { going = w.place }) { tag = it }
                            is Alert -> AlertRow(w) { Model.tab = Tab.AROUND }
                            is Plan -> PlanLine(w)
                            is uniffi.murmur_phone.Pin -> PinLine(w)
                        }
                    }
                }
            }
        }
        if (to == To.Anyone) Row(Modifier.padding(start = 20.dp, end = 8.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            Icon(Icons.Filled.Public, null, Modifier.size(16.dp), Amber)
            Say(if (now.crowd == null) "Anyone nearby can read and write here" else "Anyone in your crowd can read and write here", 13, Amber, bold = true, modifier = Modifier.weight(1f))
            Link("Turn off") { focus.clearFocus(); answering = null; Model.public(false) }
        }
        // They aren't in this crowd right now, but in another one of ours.
        val there = person?.let { p -> now.crowds.find { it.id == p.elsewhere } }
        if (person != null && there != null) Row(Modifier.padding(start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Say("${person.name} is in ${there.name} now", 13, Amber, bold = true, modifier = Modifier.weight(1f))
            Link("Write there") { Model.go { show(there, person.code) } }
        }
        if (answered != null) Row(Modifier.padding(start = 20.dp, end = 8.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Quoted(Quote(answered.from, answered.mine, answered.photo?.name ?: answered.text), Paper, Sky, Modifier.weight(1f))
            Box(Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button) { answering = null }.semantics { contentDescription = "Don't reply to this" }, Alignment.Center) { Icon(Icons.Filled.Close, null, Modifier.size(20.dp), Quiet) }
        }
        shot?.let { Waiting(it, if (person != null) "Only for ${person.name}" else "For everyone you've met") { shot = null } }
        unsent?.takeIf { to != To.Anyone }?.let { s ->
            Row(Modifier.padding(start = 20.dp, end = 8.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Say("Voice message not sent yet", 15, Quiet, modifier = Modifier.weight(1f))
                Link("Send again") { talk(s) }
                Box(Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button) { unsent = null }.semantics { contentDescription = "Don't send this voice message" }, Alignment.Center) { Icon(Icons.Filled.Close, null, Modifier.size(20.dp), Quiet) }
            }
        }
        // Everything inside one box, so the words get the width. Once there's something to send, only the arrow is left.
        val shape = RoundedCornerShape(24.dp)
        val quiet = ear.doing == Ear.Doing.NOTHING
        if (to != To.Anyone && heard && !keyboardUp() && text.isEmpty() && shot == null && unsent == null && quiet) Row(Modifier.fillMaxWidth().padding(top = 8.dp).horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), Arrangement.spacedBy(6.dp)) {
            Quick("I'm OK", Icons.Filled.Check, !quick) { quickly("I'm OK.") }
            Quick("On my way", Icons.AutoMirrored.Filled.DirectionsWalk, !quick) { quickly("On my way.") }
            // In high-risk mode a place never leaves the phone this easily.
            if (!still) Quick("Meet back here", Icons.Filled.Place, !quick) { meet() }
        }
        Row(Modifier.padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = if (keyboardUp()) 8.dp else 26.dp).fillMaxWidth().background(Panel, shape).border(1.dp, if (to == To.Anyone && quiet) Amber else Edge, shape).padding(start = 18.dp, end = 4.dp), verticalAlignment = Alignment.Bottom) {
            if (quiet) Field(text, when { to == To.Anyone -> "Message everyone nearby"; person != null -> "Message only ${person.name}"; else -> "Message ${now.contacts.size} people you've met" }, Modifier.weight(1f).focusRequester(typing), one = false, bare = true) { text = it }
            else Row(Modifier.weight(1f).heightIn(min = 50.dp), verticalAlignment = Alignment.CenterVertically) {
                Say(if (ear.doing == Ear.Doing.WRITING) "Writing it down..." else if (ear.talking) "${ear.left} s left. Slide left to cancel" else "Listening, ${ear.left} seconds left", 16, lines = 1, modifier = Modifier.weight(1f))
                if (ear.doing == Ear.Doing.LISTENING && (!ear.talking || touring(c))) Link("Cancel") { ear.cancel() }
            }
            val was = to
            if (text.isEmpty() && shot == null) {
                // Strangers can't be sent pictures, or send them.
                if (to != To.Anyone && heard && quiet) Attach { if (was == to) shot = it }
                Microphone(ear, heard, if (to == To.Anyone) null else ({ s -> if (was == to) talk(s) })) { if (was == to) text = it }
            } else Box(Modifier.size(44.dp, 50.dp).alpha(if (ready) 1f else 0.4f).clickable(ready, role = Role.Button, onClick = ::send).semantics { contentDescription = "Send" }, Alignment.Center) {
                Box(Modifier.size(32.dp).background(Sky, CircleShape), Alignment.Center) { if (posting) androidx.compose.material3.CircularProgressIndicator(Modifier.size(18.dp), OnSky, 2.dp) else Icon(Icons.Filled.ArrowUpward, null, Modifier.size(20.dp), OnSky) }
            }
        }
    }
}

/** Is the screen being read aloud? Then there's no sliding. */
private fun touring(c: android.content.Context) = c.getSystemService(android.view.accessibility.AccessibilityManager::class.java).isTouchExplorationEnabled
@Composable
private fun Quick(text: String, icon: ImageVector, on: Boolean, tap: () -> Unit) = Row(Modifier.heightIn(min = 46.dp).clip(CircleShape).background(Raised).alpha(if (on) 1f else 0.5f).clickable(on, role = Role.Button, onClick = tap).padding(horizontal = 11.dp), Arrangement.spacedBy(5.dp), Alignment.CenterVertically) {
    Icon(icon, null, Modifier.size(18.dp), Paper)
    Say(text, 15, Paper, bold = true, lines = 1)
}
@Composable
private fun TurnOn(modifier: Modifier, tap: () -> Unit) = Column(modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 32.dp, vertical = 60.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
    @Composable fun Middle(t: String) = androidx.compose.material3.Text(t, color = Quiet, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
    Middle("Meet someone first: tap +, then Meet someone.")
    Say("Or chat in Public", 20, bold = true, modifier = Modifier.padding(top = 22.dp))
    Middle("Read and write with anyone around, strangers too. They see a made-up name, not yours.")
    Big("Turn on Public", Raised, Paper, tap = tap)
}
/** Someone to talk to, with the name under it. */
@Composable
private fun Face(name: String, on: Boolean, icon: ImageVector? = null, new: Boolean = false, who: Contact? = null, spoken: String = name, tap: () -> Unit) = Column(
    Modifier.width(66.dp).clip(RoundedCornerShape(12.dp)).clickable(role = Role.Button, onClick = tap).clearAndSetSemantics { contentDescription = if (new) "$spoken, new messages" else spoken; selected = on; role = Role.Button; onClick { tap(); true } }.padding(top = 2.dp, bottom = 2.dp),
    Arrangement.spacedBy(4.dp), Alignment.CenterHorizontally) {
    Box {
        // A gap inside the ring, so it shows on every colour.
        val size = if (on) 41 else 50
        Box(Modifier.size(50.dp).then(if (on) Modifier.border(2.5.dp, Sky, CircleShape) else Modifier), Alignment.Center) {
            if (who != null) Who(who, size)
            else if (icon != null) Box(Modifier.size(size.dp).background(Raised, CircleShape), Alignment.Center) { Icon(icon, null, Modifier.size(26.dp), Paper) }
        }
        if (new) Dot(14, Modifier.align(Alignment.TopEnd), Sky)
    }
    Say(name, 12, if (on) Paper else Quiet, bold = on, lines = 1)
}
@Composable
private fun Label(tag: String, on: Boolean, tap: () -> Unit) = Row(Modifier.heightIn(min = 40.dp).clip(CircleShape).background(if (on) Sky else Color.Transparent).clickable(onClick = tap).semantics { selected = on }.padding(horizontal = 10.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
    Say("#$tag", 15, if (on) OnSky else Sky, bold = true, lines = 1)
    if (on) Icon(Icons.Filled.Close, null, Modifier.size(16.dp), OnSky)
}

/** What a message answers: who, and how it began. */
@Composable
private fun Quoted(q: Quote, ink: Color, name: Color, modifier: Modifier = Modifier) = Row(modifier.height(IntrinsicSize.Min), Arrangement.spacedBy(8.dp)) {
    Box(Modifier.width(3.dp).fillMaxHeight().background(name, CircleShape))
    val t = q.text
    if (t == null) Say("A message you can't see", 15, ink.copy(alpha = 0.8f))
    else Column { Say(if (q.mine) "You" else q.from, 13, name, bold = true, lines = 1); Say(t, 15, ink.copy(alpha = 0.8f), lines = 1) }
}

/** Under our last message that arrived, and any that haven't. Not in public, where we're anonymous. */
private fun news(l: Line, said: List<Line>, all: Boolean): String? = when {
    !l.mine || (l.photo?.sending ?: 0u) > 0u || l.photo?.lost == true -> null
    l.got == 0u -> "Sent"
    l.id != said.last { it.mine && it.got > 0u }.id -> null
    else -> if (all) "Delivered to ${l.got}" else "Delivered"
}

/** Held down, it offers to react and to answer. `hide`: for messages from strangers, not to show them any more. */
@Composable
private fun Bubble(l: Line, hide: (() -> Unit)?, answer: () -> Unit, news: String?, way: () -> Unit, tag: (String) -> Unit) = Column(Modifier.fillMaxWidth().padding(start = if (l.mine) 50.dp else 0.dp, end = if (l.mine) 0.dp else 50.dp).semantics(true) {}, horizontalAlignment = if (l.mine) Alignment.End else Alignment.Start) {
    var asking by remember { mutableStateOf(false) }
    var image by remember { mutableStateOf<Bitmap?>(null) }
    var film by remember { mutableStateOf<ByteArray?>(null) }
    var large by remember { mutableStateOf(false) }
    var replacing by remember { mutableStateOf(false) }
    var report by remember { mutableStateOf<Report?>(null) }
    if (replacing) Ask("Replace the parking spot you saved?", "Replace it" to { keep(l) }) { replacing = false }
    report?.let { Reporting(it) { report = null } }
    val find by rememberUpdatedState(tag)
    if (!l.mine) Say(l.from, 13, if (hide == null) Sky else Quiet, bold = true, modifier = Modifier.padding(start = 14.dp, bottom = 3.dp))
    val held = Modifier.pointerInput(l.id) { detectTapGestures(onTap = { if (image != null) large = true }, onLongPress = { asking = true }) }.semantics {
        onLongClick("React or reply") { asking = true; true }
        if (image != null) onClick(if (film != null) "Play" else "Make it large") { large = true; true }
    }
    Box(Modifier.background(if (l.mine) Sky else Raised, RoundedCornerShape(18.dp)).then(held).padding(horizontal = if (l.photo == null) 14.dp else 8.dp, vertical = if (l.photo == null) 10.dp else 8.dp)) {
        val words = remember(l.text, l.mine) {
            buildAnnotatedString {
                for (b in splitTags(l.text)) {
                    val t = b.tag
                    if (t == null) append(b.text)
                    else withLink(LinkAnnotation.Clickable(t, TextLinkStyles(SpanStyle(if (l.mine) OnSky else Sky, fontWeight = FontWeight.Bold, textDecoration = if (l.mine) TextDecoration.Underline else null))) { find(t) }) { append(b.text) }
                }
            }
        }
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            l.re?.let { Quoted(it, if (l.mine) OnSky else Paper, if (l.mine) OnSky else if (hide == null) Sky else Quiet) }
            val p = l.photo
            if (p != null && p.talk > 0u) Spoken(l, p)
            else if (p != null) Picture(l, p) { i, f -> film = f; image = i }
            else Text(words, color = if (l.mine) OnSky else Paper, fontSize = 17.sp, lineHeight = 23.sp)
            if (l.meet && !Model.highRisk) Small("Show the way", if (l.mine) OnSky else Panel, tap = way)
            else if (l.place != null && !l.mine && !Model.highRisk) Small("Save on my map", Panel) { if (Model.now.parked == null) keep(l) else replacing = true }
        }
        DropdownMenu(asking, { asking = false }, containerColor = Raised) {
            Faces(l.id, l.reacts) { asking = false }
            HorizontalDivider()
            DropdownMenuItem({ Say("Reply", 16, Paper, bold = true) }, { asking = false; answer() })
            if (hide != null) DropdownMenuItem({ Say("Hide ${l.from}", 16, Coral, bold = true) }, { asking = false; hide() })
            if (!l.mine && !Model.highRisk) DropdownMenuItem({ Say("Report", 16, Coral, bold = true) }, { asking = false; report = Report("message", l.from, l.text, l.at, hide) })
        }
    }
    // On the corner of the message.
    if (l.reacts.isNotEmpty()) Chips(l.reacts, Modifier.offset(y = (-8).dp).padding(horizontal = 10.dp)) { asking = true }
    if (news != null) Say(news, 12, Quiet, modifier = Modifier.padding(top = 3.dp, end = 6.dp))
    val i = image
    if (large && i != null) Large(i, film) { large = false }
}

/** Someone else's parking spot, as ours. */
private fun keep(l: Line) = Model.go { if (act { it.keepParked(l.id) } != null) say("Saved. It's on your map.") }

@Composable
private fun PlanLine(p: Plan) = Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Panel).clickable { Model.tab = Tab.PLANS }.padding(14.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
    Icon(Icons.Filled.Flag, null, tint = if (p.sure) Amber else Quiet)
    Column(Modifier.weight(1f)) {
        Say(p.what, 17, bold = true)
        Say("${p.area}, ${clock(p.starts)}", 15, Quiet)
        p.spot?.let { Say("Meet at $it", 15, Amber, bold = true) }
    }
    if (!p.backed && p.trouble == null) Small("Back it") { Model.go { act { it.back(p.id) } } }
}

/** The reactions something has, on a message or a plan. */
@Composable
fun Chips(reacts: List<Reaction>, modifier: Modifier = Modifier, tap: () -> Unit) = Row(modifier.clickable(role = Role.Button, onClick = tap), Arrangement.spacedBy(4.dp)) {
    for (r in reacts) Row(Modifier.heightIn(min = 28.dp).background(Panel, CircleShape).border(2.dp, if (r.mine) Sky else Ink, CircleShape).padding(horizontal = 8.dp, vertical = 3.dp), Arrangement.spacedBy(3.dp), Alignment.CenterVertically) {
        Say(r.face, 15, lines = 1)
        if (r.count > 1u) Say("${r.count}", 13, Paper, bold = true, lines = 1)
    }
}
/** To pick one from, and who picked what. */
@Composable
fun Faces(id: String, reacts: List<Reaction>, done: () -> Unit) {
    Row(Modifier.padding(horizontal = 8.dp)) {
        for (f in remember { faces() }) {
            val on = reacts.any { it.face == f && it.mine }
            Box(Modifier.size(46.dp).clip(CircleShape).background(if (on) Sky else Color.Transparent).clickable(role = Role.Button) { done(); Model.go { act { it.react(id, if (on) null else f) } } }.semantics { selected = on }, Alignment.Center) { Say(f, 26, lines = 1) }
        }
    }
    // In public there are no names to show.
    if (reacts.any { it.who.isNotEmpty() }) Column(Modifier.padding(horizontal = 16.dp, vertical = 6.dp)) {
        for (r in reacts) Say("${r.face}  ${((if (r.mine) listOf("You") else listOf<String>()) + r.who).joinToString(", ")}", 15, Paper, modifier = Modifier.widthIn(max = 260.dp))
    }
}
