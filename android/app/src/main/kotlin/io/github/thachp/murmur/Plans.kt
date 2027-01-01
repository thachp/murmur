package io.github.thachp.murmur

import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.text.format.DateFormat
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Flag
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.outlined.Mood
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Place
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Switch
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.*
import androidx.compose.foundation.selection.toggleable
import uniffi.murmur_phone.*
import java.util.Calendar

@Composable
fun Plans() {
    val now = Model.now
    Column {
        Header("Plans")
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(14.dp)) {
            if (now.plans.isEmpty()) Say((if (now.contacts.isEmpty()) "Meet someone first, then tap + to propose a plan. " else "Tap + to propose one. ") + "Everyone sees what and when. The exact place appears shortly before it starts.", color = Quiet)
            now.plans.forEach { p -> key(p.id) { Card(p) } }
            // The same for every plan, so only once. At a party or a conference there's nothing to explain.
            if (Model.highRisk && now.plans.isNotEmpty()) {
                var how by remember { mutableStateOf(false) }
                HorizontalDivider()
                Box(Modifier.fillMaxWidth().clickable { how = !how }.padding(vertical = 10.dp)) { Say(if (how) "How plans work  \u2212" else "How plans work  +", 15, Sky, bold = true) }
                if (how) Say("Several people each hold a piece of the key. Their phones release the pieces when it's time. Arresting the organizer neither stops it nor reveals the place.", 15, Quiet)
            }
        }
    }
}

@Composable
private fun Card(p: Plan) = Column(Modifier.fillMaxWidth().background(Panel, RoundedCornerShape(14.dp)).padding(16.dp), Arrangement.spacedBy(14.dp)) {
    var wiping by remember { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Say(p.what, 20, bold = true, modifier = Modifier.weight(1f))
        Box(Modifier.background(if (p.sure) Amber else Raised, CircleShape).padding(horizontal = 10.dp, vertical = 4.dp)) { Say(if (p.sure) "Confirmed" else "Unconfirmed", 13, if (p.sure) OnAmber else Quiet, bold = true) }
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Fact(Icons.Outlined.Schedule, clock(p.starts))
        Fact(Icons.Outlined.Place, p.area)
        Fact(Icons.Outlined.Person, "From ${sender(p.from)}")
    }
    p.trouble?.let { Say(it, 16, Coral, bold = true) }
    val spot = p.spot
    // The one thing everybody waits for, so it has a box of its own.
    Row(Modifier.fillMaxWidth().background(Raised, RoundedCornerShape(10.dp)).padding(12.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Icon(if (spot == null) Icons.Filled.Lock else Icons.Filled.Flag, null, Modifier.size(20.dp), if (spot == null) Quiet else Amber)
        if (spot != null) Column { Say("Meet here", 15, Quiet); Say(spot, 20, Amber, bold = true) }
        else if (!p.sure) Say("The exact place stays hidden until enough people you've met back this.", 15)
        else if (p.opens.toLong() > System.currentTimeMillis() / 1000) Column { Say("Exact place", 15, Quiet); Say("Appears ${clock(p.opens)}", 16, bold = true) }
        else Say("Waiting for more phones to unlock the exact place.", 15)
    }
    if (!p.backed && p.trouble == null) Big("Back this plan", Paper, Ink) { Model.go { act { it.back(p.id) } } }
    if (p.holding && !Model.highRisk) {
        if (spot == null) Say("Your phone helps show the place when it's time, so keep Crowdhum open.", 15, Quiet)
    } else if (p.holding) Row(verticalAlignment = Alignment.CenterVertically) {
        Say("Your phone holds a piece of the key.", 15, Quiet, modifier = Modifier.weight(1f))
        Link("Wipe my piece", Coral) { wiping = true }
    }
    // Just what people think of it. Only backing it counts.
    var picking by remember { mutableStateOf(false) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Box {
            Box(Modifier.size(46.dp).clip(CircleShape).background(Raised).clickable(role = Role.Button) { picking = true }, Alignment.Center) { Icon(Icons.Outlined.Mood, "React", Modifier.size(24.dp), Quiet) }
            androidx.compose.material3.DropdownMenu(picking, { picking = false }, containerColor = Raised) { Faces(p.id, p.reacts) { picking = false } }
        }
        if (p.reacts.isNotEmpty()) Chips(p.reacts) { picking = true }
    }
    if (wiping) Ask("Wipe your piece of the key? It can't be undone. If too few pieces are left, the place never appears.", "Wipe my piece" to { Model.go { act { it.refuse(p.id) } } }) { wiping = false }
}

@Composable
private fun Fact(icon: ImageVector, text: String) = Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) { Icon(icon, null, Modifier.padding(top = 1.dp).size(20.dp), Quiet); Say(text.replaceFirstChar(Char::uppercase), 16) }

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun NewPlanScreen(close: () -> Unit) {
    val c = LocalContext.current
    val contacts = Model.now.contacts
    val ear = remember { Ear(c.applicationContext) }
    DisposableEffect(Unit) { onDispose { ear.cancel() } }
    // What we made of it, so they can see what was misheard.
    var heard by remember { mutableStateOf("") }
    var what by remember { mutableStateOf("") }
    var area by remember { mutableStateOf("") }
    var spot by remember { mutableStateOf("") }
    var starts by remember { mutableLongStateOf(System.currentTimeMillis() + 2 * 3_600_000) }
    var before by remember { mutableIntStateOf(30) }
    // Who helps, once someone picked them. Until then a few people in reach.
    // Who holds a piece matters more in high-risk mode, so there they're always picked by hand.
    var chosen by remember { mutableStateOf<Set<String>?>(null) }
    val holders = chosen ?: if (Model.highRisk) setOf() else contacts.filter { it.reachable }.take(4).map { it.code }.toSet()
    var me by remember { mutableStateOf(true) }
    var more by remember { mutableStateOf(false) }
    val count = holders.size + if (me) 1 else 0
    fun change(f: Calendar.() -> Unit) { starts = Calendar.getInstance().apply { timeInMillis = starts; f() }.timeInMillis }
    fun at(day: Int, hour: Int, minute: Int) = Calendar.getInstance().apply { add(Calendar.DAY_OF_YEAR, day); set(Calendar.HOUR_OF_DAY, hour); set(Calendar.MINUTE, minute); set(Calendar.SECOND, 0) }.timeInMillis
    /** Only what was said. The rest stays as it was. */
    fun fill(said: String) {
        // When and where are only picked out of English.
        if (Model.tongue != Tongue.EN) { heard = said; what = said; return }
        val now = Calendar.getInstance()
        val p = hearPlan(said, ((now[Calendar.DAY_OF_WEEK] + 5) % 7).toUInt(), (now[Calendar.HOUR_OF_DAY] * 60 + now[Calendar.MINUTE]).toUInt())
        heard = said
        if (p.what.isNotEmpty()) what = p.what
        if (p.area.isNotEmpty()) area = p.area
        if (p.spot.isNotEmpty()) spot = p.spot
        p.starts?.let { starts = at(it.day.toInt(), it.minute.toInt() / 60, it.minute.toInt() % 60).coerceIn(now.timeInMillis + 120_000, now.timeInMillis + 14 * 86_400_000L - 60_000) }
    }
    fun send() {
        val s = (starts / 1000).toULong()
        val p = NewPlan(what, area, spot, s, s - (before * 60).toULong(), holders.toList(), me)
        Model.go { if (act { it.plan(p) } != null) { spot = ""; heard = ""; close() } }
    }
    val enough = if (count < 2) "Pick at least 2, you included." else if (count == 2) "Both phones are needed. If one is ${if (Model.highRisk) "arrested" else "off"} or away, the place never appears. 3 or more is safer." else "Any ${count / 2 + 1} of $count phones are enough to show it."
    fun early(m: Int) = when (m) { 120 -> "2 hours before"; 60 -> "1 hour before"; else -> "$m min before" }
    Over("Propose a plan", close, { if (what.isNotBlank() && spot.isNotBlank() && count in 2..10 && ear.doing == Ear.Doing.NOTHING) Link("Send") { send() } }) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(12.dp)) {
            GoesTo()
            Row(Modifier.fillMaxWidth().background(Panel, RoundedCornerShape(14.dp)).border(1.dp, Edge, RoundedCornerShape(14.dp)).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Field(what, if (Model.highRisk) "What, e.g. silent vigil" else "What, e.g. watch the fireworks", Modifier.weight(1f), bare = true) { what = it }
                Microphone(ear, ear.doing != Ear.Doing.WRITING, ::fill)
            }
            Say(when {
                ear.doing == Ear.Doing.LISTENING -> "Listening. Tap again when you're done."
                ear.doing == Ear.Doing.WRITING -> "Writing it down."
                heard.isNotEmpty() -> "Heard: \"$heard\" Check it below."
                Model.tongue != Tongue.EN -> "Or tap the mic and say what it is in ${Model.tongue.title}. Fill in when and where below."
                Model.highRisk -> "Or tap the mic and say it all: \"Silent vigil tomorrow at 6, meet at the courtyard steps\""
                else -> "Or tap the mic and say it all: \"Watch the fireworks by the river at 9, meet under the clock tower\""
            }, 14, Quiet)
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(top = 8.dp), Arrangement.spacedBy(6.dp)) {
                Small("In 30 min") { starts = System.currentTimeMillis() + 1_800_000 }
                Small("1 hour") { starts = System.currentTimeMillis() + 3_600_000 }
                if (at(0, 20, 0) - System.currentTimeMillis() > 3_600_000) Small("Tonight") { starts = at(0, 20, 0) }
                Small("Tomorrow") { starts = at(1, 12, 0) }
            }
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Say("Starts ${clock((starts / 1000).toULong())}", 16, bold = true, modifier = Modifier.weight(1f))
                val t = Calendar.getInstance().apply { timeInMillis = starts }
                Small("Day") { DatePickerDialog(c, android.R.style.Theme_Material_Dialog, { _, y, m, d -> change { set(y, m, d) } }, t[Calendar.YEAR], t[Calendar.MONTH], t[Calendar.DAY_OF_MONTH]).show() }
                Small("Time") { TimePickerDialog(c, android.R.style.Theme_Material_Dialog, { _, h, m -> change { set(Calendar.HOUR_OF_DAY, h); set(Calendar.MINUTE, m) } }, t[Calendar.HOUR_OF_DAY], t[Calendar.MINUTE], DateFormat.is24HourFormat(c)).show() }
            }
            Field(spot, if (Model.highRisk) "Exact place, e.g. courtyard steps" else "Exact place, e.g. under the clock tower", Modifier.padding(top = 8.dp)) { spot = it }
            Say("Hidden until shortly before it starts. Nobody can see it early, not even you.", 14, Quiet)
            Field(area, "Roughly where, if you like", Modifier.padding(top = 8.dp)) { area = it }
            Say("Everyone who gets the plan can read this right away.", 14, Quiet)
            if (!Model.highRisk) {
                Link(if (more) "Fewer options" else "More options") { more = !more }
                if (!more) {
                    if (count < 2) Say("Nobody you've met is in reach right now. A plan needs at least one of them.", 14, Coral)
                    else Say((if (starts - before * 60_000L <= System.currentTimeMillis()) "The exact place appears as soon as enough people back the plan. " else "The exact place appears ${early(before)}. ") + enough, 14, Quiet)
                }
            }
            if (more || Model.highRisk) {
                Say("Show the exact place", 16, bold = true, modifier = Modifier.padding(top = 8.dp))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    for (m in listOf(1, 10, 20, 30, 60, 120)) Small(early(m), if (before == m) Paper else Raised, if (before == m) Ink else Paper) { before = m }
                }
                Say(if (Model.highRisk) "Who holds a piece of the key?" else "Whose phones help show the place?", 16, bold = true, modifier = Modifier.padding(top = 8.dp))
                Column(Modifier.clip(RoundedCornerShape(14.dp)).background(Panel)) {
                    Toggle("Me", me) { me = it }
                    contacts.forEach { k -> Toggle(if (k.reachable) k.name else "${k.name} (${if (k.elsewhere == null) "can't be reached now" else Model.away(k)})", k.code in holders, k.reachable || k.code in holders) { on -> chosen = if (on) holders + k.code else holders - k.code } }
                }
                Say(enough, 14, if (count < 2) Coral else Quiet)
            }
        }
    }
}
@Composable
fun Toggle(text: String, on: Boolean, can: Boolean = true, change: (Boolean) -> Unit) = Row(Modifier.fillMaxWidth().alpha(if (can) 1f else 0.4f).toggleable(on, can, Role.Switch, change).padding(horizontal = 16.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
    Say(text, 16, modifier = Modifier.weight(1f)); Switch(on, null, enabled = can)
}
