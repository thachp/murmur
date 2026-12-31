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
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Flag
import androidx.compose.material.icons.filled.Groups
import androidx.compose.material.icons.filled.KeyboardHide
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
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
    var to by remember { mutableStateOf<To>(if (Main.demo == "public" || (Model.nearby && !Model.highRisk)) To.Anyone else To.Met) }
    // Only messages with this hashtag.
    var tag by remember { mutableStateOf<String?>(null) }
    var text by remember { mutableStateOf("") }
    // About to be sent, to whoever is in front. Never kept for later.
    var shot by remember { mutableStateOf<Shot?>(null) }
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
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { ear.cancel() }
    DisposableEffect(Unit) { onDispose { ear.cancel() } }
    val person = (to as? To.One)?.let { t -> now.contacts.find { it.code == t.code } }
    fun go(next: To) {
        if (next != to) { ear.cancel(); answering = null; shot = null; drafts[to] = text; text = drafts[next] ?: ""; to = next }
        tag = null
    }
    // They're gone. What was meant for them alone must not go to everyone. And in high-risk mode there's no
    // public chat: strangers could use it to send people into a trap.
    if (to is To.One && person == null || to == To.Anyone && still) { text = ""; shot = null; drafts.remove(to); to = To.Met; tag = null; ear.cancel() }
    if (still) drafts.remove(To.Anyone)
    val said = if (to == To.Anyone) now.posts else now.chat.filter { it.only == person?.name }
    val lines = remember(now, to, tag) {
        val t = tag
        val all = (if (t == null) said else said.filter { t in tags(it.text) }).map { Entry("l" + it.id, it.at, it) }.toMutableList()
        if (to == To.Met && t == null) {
            // A stranger's only once confirmed, or anyone could fill the chat.
            val met = now.contacts.map { it.name }.toSet()
            fun ours(from: String, sure: Boolean) = sure || from.isEmpty() || from in met
            now.alerts.filter { ours(it.from, it.sure) }.mapTo(all) { Entry("a" + it.id, it.at, it) }
            now.plans.filter { ours(it.from, it.sure) }.mapTo(all) { Entry("p" + it.id, it.at, it) }
        }
        all.sortedByDescending { it.at }
    }
    // Hashtags in use here, those from the most people first, so one person can't fill the row.
    val tagged = remember(now, to) {
        said.flatMap { l -> tags(l.text).map { it to l } }.groupBy({ it.first }, { it.second }).entries
            .sortedWith(compareByDescending<Map.Entry<String, List<Line>>> { e -> e.value.map { it.from }.toSet().size }.thenByDescending { e -> e.value.maxOf { it.at } }).take(8).map { it.key }
    }
    // The chat in front, if it has new messages: they're being read now.
    val looking = when (val t = to) { To.Met -> ""; is To.One -> t.code; To.Anyone -> null }?.takeIf { tag == null && it in now.unread }
    LaunchedEffect(looking) { if (looking != null) Model.act { it.read(looking.ifEmpty { null }) } }
    // Gone if it's erased meanwhile.
    val answered = said.find { it.id == answering }
    // Is there anyone it could go to?
    val heard = to == To.Anyone || now.contacts.isNotEmpty()
    val ready = (text.isNotBlank() || shot != null) && heard
    fun send() {
        if (!ready) return
        val (t, whom) = text to to
        val re = answered?.id
        val pic = shot
        // Taken away first, so a second tap can't send it twice.
        shot = null
        Model.go {
            var away = 0u
            if (pic != null && whom != To.Anyone) away = act { it.sendPhoto(pic.jpeg, (whom as? To.One)?.code, re) } ?: run { if (to == whom) shot = pic; return@go }
            if (t.isNotBlank()) away = if (whom == To.Anyone) { act { it.post(t, re) } ?: return@go; 0u } else act { it.chat(t, (whom as? To.One)?.code, if (pic == null) re else null) } ?: return@go
            if (answering == re) answering = null
            if (to == whom) text = "" else drafts.remove(whom)
            // Or it would look as if it wasn't sent.
            if (tag != null && tag !in tags(t)) tag = null
            if (away > 0u) say(if (away == 1u) "One person is out of reach. They'll get it if they come near within the hour." else "$away people are out of reach. They'll get it if they come near within the hour.")
        }
    }
    Column {
        Header("Chat", if (said.isEmpty()) "None yet" else if (said.size == 1) "1 message" else "${said.size} messages")
        Chips {
            Chip("Everyone you've met", to == To.Met, Icons.Filled.Groups, new = to != To.Met && "" in now.unread) { go(To.Met) }
            if (!still) Chip("Public", to == To.Anyone, Icons.Filled.Public, true) { go(To.Anyone) }
            now.contacts.forEach { c -> Chip(c.name, to == To.One(c.code), new = to != To.One(c.code) && c.code in now.unread) { go(To.One(c.code)) } }
        }
        if (tagged.isNotEmpty() || tag != null) Chips { (listOfNotNull(tag.takeIf { it !in tagged }) + tagged).forEach { t -> Label(t, tag == t) { tag = if (tag == t) null else t } } }
        HorizontalDivider()
        if (lines.isEmpty()) Say(when { tag != null -> "Nothing with this hashtag any more."; to == To.Anyone -> "No messages yet. They're erased after 3 hours."; now.contacts.isEmpty() -> "Meet someone first: tap +, then Meet someone."; to == To.Met -> "Only people you've met can read this. Messages are erased after 3 hours."; else -> "Only the two of you can read this. Messages are erased after 3 hours." },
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
                            is Line -> Bubble(w, if (to == To.Anyone && !w.mine) ({ Model.go { act { it.hide(w.id) } } }) else null, { answering = w.id; runCatching { typing.requestFocus() } }, if (to == To.Anyone) null else news(w, said, to == To.Met)) { tag = it }
                            is Alert -> AlertRow(w) { Model.tab = Tab.AROUND }
                            is Plan -> PlanLine(w)
                        }
                    }
                }
            }
        }
        if (to == To.Anyone) Row(Modifier.padding(start = 20.dp, end = 20.dp, top = 8.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            Icon(Icons.Filled.Public, null, Modifier.size(16.dp), Amber)
            Say(if (now.crowd == null) "Anyone nearby can read and write here" else "Anyone in your crowd can read and write here", 13, Amber, bold = true)
        }
        if (answered != null) Row(Modifier.padding(start = 20.dp, end = 8.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Quoted(Quote(answered.from, answered.mine, if (answered.photo == null) answered.text else "Photo"), Paper, Sky, Modifier.weight(1f))
            Box(Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button) { answering = null }.semantics { contentDescription = "Don't reply to this" }, Alignment.Center) { Icon(Icons.Filled.Close, null, Modifier.size(20.dp), Quiet) }
        }
        shot?.let { Waiting(it, if (person != null) "Only for ${person.name}" else "For everyone you've met") { shot = null } }
        Row(Modifier.padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 26.dp), Arrangement.spacedBy(8.dp), Alignment.Bottom) {
            if (keyboardUp() && ear.doing == Ear.Doing.NOTHING) Box(Modifier.size(44.dp, 50.dp).clip(CircleShape).clickable(role = Role.Button) { focus.clearFocus() }.semantics { contentDescription = "Put the keyboard away" }, Alignment.Center) { Icon(Icons.Filled.KeyboardHide, null, Modifier.size(24.dp), Quiet) }
            // Strangers can't be sent pictures, or send them.
            if (to != To.Anyone && heard && ear.doing == Ear.Doing.NOTHING) { val whom = to; Attach { if (whom == to) shot = it } }
            if (ear.doing == Ear.Doing.NOTHING) Field(text, when { to == To.Anyone -> "Message everyone nearby"; person != null -> "Message only ${person.name}"; else -> "Message ${now.contacts.size} people you've met" }, Modifier.weight(1f).focusRequester(typing), one = false, round = 24, edge = if (to == To.Anyone) Amber else Edge) { text = it }
            else Row(Modifier.weight(1f).heightIn(min = 50.dp).background(Panel, RoundedCornerShape(24.dp)).border(1.dp, Edge, RoundedCornerShape(24.dp)).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Say(if (ear.doing == Ear.Doing.WRITING) "Writing it down..." else "Listening, ${Ear.LONGEST - ear.seconds} seconds left", 16, modifier = Modifier.weight(1f))
                if (ear.doing == Ear.Doing.LISTENING) Link("Cancel") { ear.cancel() }
            }
            val was = to
            if (text.isEmpty() && shot == null) Microphone(ear, heard) { if (was == to) text = it }
            else Box(Modifier.size(50.dp).alpha(if (ready) 1f else 0.4f).clip(CircleShape).background(Sky).clickable(ready, role = Role.Button, onClick = ::send).semantics { contentDescription = "Send" }, Alignment.Center) { Icon(Icons.Filled.ArrowUpward, null, tint = OnSky) }
        }
    }
}

@Composable
private fun Chips(chips: @Composable RowScope.() -> Unit) = Row(Modifier.horizontalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 12.dp), Arrangement.spacedBy(8.dp), content = chips)
/** `title`: the name too, next to the icon. */
@Composable
private fun Chip(name: String, on: Boolean, icon: ImageVector? = null, title: Boolean = false, new: Boolean = false, tap: () -> Unit) = Box { Row(Modifier.heightIn(min = 46.dp).clip(CircleShape).then(if (on) Modifier.background(Paper) else Modifier.border(1.dp, Edge, CircleShape)).clickable(onClick = tap).semantics { selected = on }.padding(horizontal = 16.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
    if (icon != null) Icon(icon, if (title) null else name, Modifier.size(if (title) 20.dp else 26.dp), if (on) Ink else Paper)
    if (icon == null || title) Say(name, 15, if (on) Ink else Paper, bold = true, lines = 1)
}
    if (new) Dot(14, Modifier.align(Alignment.TopEnd).semantics { contentDescription = "New messages" })
}
@Composable
private fun Label(tag: String, on: Boolean, tap: () -> Unit) = Row(Modifier.heightIn(min = 40.dp).clip(CircleShape).background(if (on) Sky else Raised).clickable(onClick = tap).semantics { selected = on }.padding(horizontal = 14.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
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

/** Held down, it offers to answer. `hide`: for messages from strangers, not to show them any more. */
@Composable
private fun Bubble(l: Line, hide: (() -> Unit)?, answer: () -> Unit, news: String?, tag: (String) -> Unit) = Column(Modifier.fillMaxWidth().padding(start = if (l.mine) 50.dp else 0.dp, end = if (l.mine) 0.dp else 50.dp).semantics(true) {}, horizontalAlignment = if (l.mine) Alignment.End else Alignment.Start) {
    var asking by remember { mutableStateOf(false) }
    var image by remember { mutableStateOf<Bitmap?>(null) }
    var large by remember { mutableStateOf(false) }
    val find by rememberUpdatedState(tag)
    if (!l.mine) Say(l.from, 13, if (hide == null) Sky else Quiet, bold = true, modifier = Modifier.padding(start = 14.dp, bottom = 3.dp))
    val held = Modifier.pointerInput(l.id) { detectTapGestures(onTap = { if (image != null) large = true }, onLongPress = { asking = true }) }.semantics {
        onLongClick("Reply and more") { asking = true; true }
        if (image != null) onClick("Make it large") { large = true; true }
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
            if (p != null) Picture(l, p) { image = it }
            else Text(words, color = if (l.mine) OnSky else Paper, fontSize = 17.sp, lineHeight = 23.sp)
        }
        DropdownMenu(asking, { asking = false }, containerColor = Raised) {
            DropdownMenuItem({ Say("Reply", 16, Paper, bold = true) }, { asking = false; answer() })
            if (hide != null) DropdownMenuItem({ Say("Hide ${l.from}", 16, Coral, bold = true) }, { asking = false; hide() })
        }
    }
    if (news != null) Say(news, 12, Quiet, modifier = Modifier.padding(top = 3.dp, end = 6.dp))
    val i = image
    if (large && i != null) Large(i) { large = false }
}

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
