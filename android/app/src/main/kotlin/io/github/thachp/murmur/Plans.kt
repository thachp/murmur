package io.github.thachp.murmur

import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.text.format.DateFormat
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Switch
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.*
import androidx.compose.foundation.selection.toggleable
import uniffi.murmur_phone.*
import java.util.Calendar

@Composable
fun Plans(make: () -> Unit) {
    val now = Model.now
    Column {
        Header("Plans", if (now.plans.isEmpty()) "None yet" else "${now.plans.size} live")
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(14.dp)) {
            if (now.plans.isEmpty()) Say("Everyone sees what and when. The exact place appears shortly before it starts.", color = Quiet)
            now.plans.forEachIndexed { i, p -> if (i > 0) HorizontalDivider(); key(p.id) { Card(p) } }
        }
        Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 28.dp)) {
            if (now.contacts.isEmpty()) Say("Meet someone first", 14, Quiet, modifier = Modifier.padding(bottom = 8.dp))
            Big("Propose a plan", on = now.contacts.isNotEmpty(), tap = make)
        }
    }
}

@Composable
private fun Card(p: Plan) = Column(Modifier.fillMaxWidth().padding(vertical = 6.dp), Arrangement.spacedBy(12.dp)) {
    var how by remember { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Say(p.what, 20, bold = true, modifier = Modifier.weight(1f))
        Box(Modifier.background(if (p.sure) Amber else Raised, CircleShape).padding(horizontal = 10.dp, vertical = 4.dp)) { Say(if (p.sure) "Confirmed" else "Unconfirmed", 13, if (p.sure) OnAmber else Quiet, bold = true) }
    }
    Say("${p.area}, ${clock(p.starts)}. From ${p.from.ifEmpty { "you" }}", color = Quiet)
    p.trouble?.let { Say(it, 16, Coral, bold = true) }
    val spot = p.spot
    if (spot != null) Column { Say("Meet here", 15, Quiet); Say(spot, 20, Amber, bold = true) }
    else if (!p.sure) Say("The place stays hidden until enough people you've met back this.")
    else if (p.opens.toLong() > System.currentTimeMillis() / 1000) Say("Place appears ${clock(p.opens)}", bold = true)
    else Say("Waiting for a few more pieces of the place.")
    if (!p.backed && p.trouble == null) Small("Back this plan", Paper, Ink) { Model.go { act { it.back(p.id) } } }
    Box(Modifier.fillMaxWidth().clickable { how = !how }.padding(vertical = 10.dp)) { Say(if (how) "How this works  \u2212" else "How this works  +", 15, Sky, bold = true) }
    if (how) {
        Say("Several people each hold a piece of the key. Their phones release the pieces when it's time. Arresting the organizer neither stops it nor reveals the place.", 15, Quiet)
        if (p.holding) { Say("Your phone holds a piece.", 15, bold = true); Small("Wipe my piece", Raised, Coral) { Model.go { act { it.refuse(p.id) } } } }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun NewPlanScreen(close: () -> Unit) {
    val c = LocalContext.current
    val contacts = Model.now.contacts
    var what by remember { mutableStateOf("") }
    var area by remember { mutableStateOf("") }
    var spot by remember { mutableStateOf("") }
    var starts by remember { mutableLongStateOf(System.currentTimeMillis() + 2 * 3_600_000) }
    var before by remember { mutableIntStateOf(30) }
    var holders by remember { mutableStateOf(setOf<String>()) }
    var me by remember { mutableStateOf(true) }
    val count = holders.size + if (me) 1 else 0
    fun change(f: Calendar.() -> Unit) { starts = Calendar.getInstance().apply { timeInMillis = starts; f() }.timeInMillis }
    fun send() {
        val s = (starts / 1000).toULong()
        val p = NewPlan(what, area, spot, s, s - (before * 60).toULong(), holders.toList(), me)
        Model.go { if (act { it.plan(p) } != null) { spot = ""; close() } }
    }
    Over("Propose a plan", close, { if (what.isNotBlank() && area.isNotBlank() && spot.isNotBlank() && count in 2..10) Link("Send") { send() } }) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(12.dp)) {
            Field(what, "What, like: silent vigil") { what = it }
            Field(area, "Roughly where, like: old bazaar") { area = it }
            Say("Everyone who gets the plan can read this, so keep the place vague.", 14, Quiet)
            Row(Modifier.fillMaxWidth().padding(top = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Say("Starts ${clock((starts / 1000).toULong())}", 16, bold = true, modifier = Modifier.weight(1f))
                val t = Calendar.getInstance().apply { timeInMillis = starts }
                Small("Day") { DatePickerDialog(c, android.R.style.Theme_Material_Dialog, { _, y, m, d -> change { set(y, m, d) } }, t[Calendar.YEAR], t[Calendar.MONTH], t[Calendar.DAY_OF_MONTH]).show() }
                Small("Time") { TimePickerDialog(c, android.R.style.Theme_Material_Dialog, { _, h, m -> change { set(Calendar.HOUR_OF_DAY, h); set(Calendar.MINUTE, m) } }, t[Calendar.HOUR_OF_DAY], t[Calendar.MINUTE], DateFormat.is24HourFormat(c)).show() }
            }
            Say("Show the exact place", 16, bold = true, modifier = Modifier.padding(top = 8.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                for (m in listOf(1, 10, 20, 30, 60, 120)) Small(when (m) { 120 -> "2 hours before"; 60 -> "1 hour before"; else -> "$m min before" }, if (before == m) Paper else Raised, if (before == m) Ink else Paper) { before = m }
            }
            Field(spot, "Exact place, like: courtyard steps", Modifier.padding(top = 8.dp)) { spot = it }
            Say("Locked as soon as you send it. Nobody can see it early, not even you.", 14, Quiet)
            Say("Who holds a piece of the key?", 16, bold = true, modifier = Modifier.padding(top = 8.dp))
            Column(Modifier.clip(RoundedCornerShape(14.dp)).background(Panel)) {
                Toggle("Me", me) { me = it }
                contacts.forEach { k -> Toggle(if (k.reachable) k.name else "${k.name} (can't be reached now)", k.code in holders, k.reachable) { on -> holders = if (on) holders + k.code else holders - k.code } }
            }
            Say(if (count < 2) "Pick at least 2, you included." else if (count == 2) "Both are needed. If one is arrested or away, the place never appears. 3 or more is safer." else "Any ${count / 2 + 1} of these $count are enough to show the place.", 14, Quiet)
        }
    }
}
@Composable
fun Toggle(text: String, on: Boolean, can: Boolean = true, change: (Boolean) -> Unit) = Row(Modifier.fillMaxWidth().alpha(if (can) 1f else 0.4f).toggleable(on, can, Role.Switch, change).padding(horizontal = 16.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
    Say(text, 16, modifier = Modifier.weight(1f)); Switch(on, null, enabled = can)
}
