package io.github.thachp.murmur

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.Flag
import androidx.compose.material.icons.filled.Groups
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.*
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import uniffi.murmur_phone.*

/** Messages, with warnings and plans in between. Those are for everyone, so not in private chats. */
private class Entry(val id: String, val at: ULong, val what: Any)

@Composable
fun Chat() {
    val now = Model.now
    // Null: everyone we've met.
    var toCode by remember { mutableStateOf<String?>(null) }
    var text by remember { mutableStateOf("") }
    val c = LocalContext.current
    val ear = remember { Ear(c.applicationContext) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { ear.cancel() }
    DisposableEffect(Unit) { onDispose { ear.cancel() } }
    val to = now.contacts.find { it.code == toCode }
    // They're gone. What was meant for them alone must not go to everyone.
    if (toCode != null && to == null) { toCode = null; text = ""; ear.cancel() }
    val lines = remember(now, toCode) {
        val all = now.chat.filter { it.only == to?.name }.map { Entry("l" + it.id, it.at, it) }.toMutableList()
        if (to == null) {
            // A stranger's only once confirmed, or anyone could fill the chat.
            val met = now.contacts.map { it.name }.toSet()
            fun ours(from: String, sure: Boolean) = sure || from.isEmpty() || from in met
            now.alerts.filter { ours(it.from, it.sure) }.mapTo(all) { Entry("a" + it.id, it.at, it) }
            now.plans.filter { ours(it.from, it.sure) }.mapTo(all) { Entry("p" + it.id, it.at, it) }
        }
        all.sortedByDescending { it.at }
    }
    val ready = text.isNotBlank() && now.contacts.isNotEmpty()
    fun send() {
        if (!ready) return
        val (t, code) = text to toCode
        Model.go {
            val away = act { it.chat(t, code) } ?: return@go
            text = ""
            if (away > 0u) say(if (away == 1u) "One person can't get it yet. They will if they turn up within the hour." else "$away people can't get it yet. They will if they turn up within the hour.")
        }
    }
    Column {
        Header("Chat", "Erased after 3 hours")
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 12.dp), Arrangement.spacedBy(8.dp)) {
            Chip("Everyone you've met", toCode == null, Icons.Filled.Groups) { toCode = null }
            now.contacts.forEach { c -> Chip(c.name, toCode == c.code) { toCode = c.code } }
        }
        HorizontalDivider()
        if (lines.isEmpty()) Say(if (now.contacts.isEmpty()) "Meet someone first: tap +, then Meet someone." else if (to == null) "Only people you've met can read this." else "Only the two of you can read this.", color = Quiet, modifier = Modifier.weight(1f).fillMaxWidth().padding(horizontal = 40.dp, vertical = 60.dp))
        else {
            val list = rememberLazyListState()
            // Newest at the bottom, and stay there as more come in.
            LaunchedEffect(lines.first().id) { if (list.firstVisibleItemIndex <= 1) list.scrollToItem(0) }
            LazyColumn(Modifier.weight(1f).fillMaxWidth(), list, PaddingValues(16.dp), reverseLayout = true, verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.Bottom)) {
                items(lines, { it.id }) { e -> when (val w = e.what) { is Line -> Bubble(w); is Alert -> AlertRow(w) { Model.tab = Tab.AROUND }; is Plan -> PlanLine(w) } }
            }
        }
        Row(Modifier.padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 26.dp), Arrangement.spacedBy(8.dp), Alignment.Bottom) {
            if (ear.doing == Ear.Doing.NOTHING) Field(text, if (to != null) "Message only ${to.name}" else "Message ${now.contacts.size} people you've met", Modifier.weight(1f), one = false, round = 24) { text = it }
            else Row(Modifier.weight(1f).heightIn(min = 50.dp).background(Panel, RoundedCornerShape(24.dp)).border(1.dp, Edge, RoundedCornerShape(24.dp)).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Say(if (ear.doing == Ear.Doing.WRITING) "Writing it down..." else "Listening, ${Ear.LONGEST - ear.seconds} seconds left", 16, modifier = Modifier.weight(1f))
                if (ear.doing == Ear.Doing.LISTENING) Link("Cancel") { ear.cancel() }
            }
            val was = toCode
            if (text.isEmpty()) Microphone(ear, now.contacts.isNotEmpty()) { if (was == null || was == toCode) text = it }
            else Box(Modifier.size(50.dp).alpha(if (ready) 1f else 0.4f).clip(CircleShape).background(Sky).clickable(ready, role = Role.Button, onClick = ::send).semantics { contentDescription = "Send" }, Alignment.Center) { Icon(Icons.Filled.ArrowUpward, null, tint = OnSky) }
        }
    }
}

@Composable
private fun Chip(name: String, on: Boolean, icon: ImageVector? = null, tap: () -> Unit) = Box(Modifier.heightIn(min = 46.dp).clip(CircleShape).then(if (on) Modifier.background(Paper) else Modifier.border(1.dp, Edge, CircleShape)).clickable(onClick = tap).semantics { selected = on }.padding(horizontal = 16.dp), Alignment.Center) {
    if (icon != null) Icon(icon, name, Modifier.size(26.dp), if (on) Ink else Paper) else Say(name, 15, if (on) Ink else Paper, bold = true, lines = 1)
}

@Composable
private fun Bubble(l: Line) = Column(Modifier.fillMaxWidth().padding(start = if (l.mine) 50.dp else 0.dp, end = if (l.mine) 0.dp else 50.dp).semantics(true) {}, horizontalAlignment = if (l.mine) Alignment.End else Alignment.Start) {
    if (!l.mine) Say(l.from, 13, Sky, bold = true, modifier = Modifier.padding(start = 14.dp, bottom = 3.dp))
    Box(Modifier.background(if (l.mine) Sky else Raised, RoundedCornerShape(18.dp)).padding(horizontal = 14.dp, vertical = 10.dp)) { Say(l.text, 17, if (l.mine) OnSky else Paper) }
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
