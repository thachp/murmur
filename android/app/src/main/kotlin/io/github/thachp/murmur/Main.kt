package io.github.thachp.murmur

import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.*
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Logout
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.*
import androidx.compose.ui.zIndex
import java.lang.ref.WeakReference

class Main : ComponentActivity() {
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        current = WeakReference(this)
        Model.open(this)
        if (BuildConfig.DEBUG) { demo = intent.getStringExtra("demo"); slide = intent.getIntExtra("slide", 0) }
        // No screenshots, and nothing to see in the list of recent apps.
        if (!BuildConfig.DEBUG) window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
        if (BuildConfig.DEBUG && saved == null) { demo?.let(Model::demo); if (intent.hasExtra("autostart")) { Model.start(null, 2); tryVoice(this) } }
        if (demo == null && !(BuildConfig.DEBUG && intent.hasExtra("autostart"))) Model.comeUp()
        if (saved == null && intent.getBooleanExtra("chat", false)) Model.tab = Tab.CHAT
        enableEdgeToEdge(androidx.activity.SystemBarStyle.dark(0), androidx.activity.SystemBarStyle.dark(0))
        setContent { Murmur { Root() } }
    }
    /** A notice about a message leads to the chat. */
    override fun onNewIntent(i: android.content.Intent) { super.onNewIntent(i); if (i.getBooleanExtra("chat", false)) Model.tab = Tab.CHAT }
    override fun onStart() { super.onStart(); Model.returned(); Where.watch(this) }
    override fun onStop() { super.onStop(); Where.stop(); if (!isChangingConfigurations) Model.left() }

    companion object {
        private var current = WeakReference<Main>(null)
        val shown get() = current.get()
        /** For pictures. */
        var demo: String? = null
        var slide = 0
    }
}

@Composable
fun Root() {
    val m = Model
    val c = LocalContext.current as Main
    LaunchedEffect(m.stayAwake, m.running) { if (m.stayAwake && m.running) c.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) else c.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) }
    Box(Modifier.fillMaxSize().background(Ink).safeDrawingPadding()) {
        // What's covered is still there, but not for a screen reader.
        Box(if (overs.isEmpty()) Modifier.fillMaxSize() else Modifier.fillMaxSize().clearAndSetSemantics {}) {
            when { m.waiting -> LockScreen(); m.opening -> {}; (m.introduced || m.running) && !m.agreed && Main.demo == null -> Rules(m::agree); !m.running -> Welcome(); m.now.locked -> LockScreen(); else -> Tabs() }
        }
        for (a in overs) key(a) {
            BackHandler(onBack = a.close)
            // Taps on empty places must not reach what's underneath.
            Box(Modifier.fillMaxSize().background(Ink).pointerInput(Unit) { detectTapGestures { } }) { a.content() }
        }
        AnimatedVisibility(m.note != null, Modifier.zIndex(5f), enter = slideInVertically { -it } + fadeIn(), exit = fadeOut()) {
            var last by remember { mutableStateOf("") }
            m.note?.let { last = it }
            // Never over the button that wipes, in the corner.
            Box(Modifier.padding(start = 12.dp, top = 12.dp, end = if (m.highRisk) 156.dp else 12.dp, bottom = 12.dp).fillMaxWidth().background(Raised, RoundedCornerShape(14.dp)).border(1.dp, Edge, RoundedCornerShape(14.dp)).clickable { m.note = null }.padding(14.dp).semantics { liveRegion = LiveRegionMode.Polite }) { Say(last, 15) }
        }
    }
}

@Composable
fun Tabs() {
    val m = Model
    var menu by remember { mutableStateOf(Main.demo == "menu") }
    var warning by remember { mutableStateOf(if (Main.demo == "warn") Spot(1, 2) else null) }
    var planning by remember { mutableStateOf(Main.demo == "newplan") }
    var meeting by remember { mutableStateOf(Main.demo in listOf("scan", "mycode", "asked", "found", "together", "same")) }
    var inviting by remember { mutableStateOf(false) }
    var choosing by remember { mutableStateOf(false) }
    var parking by remember { mutableStateOf(false) }
    var sharing by remember { mutableStateOf(Main.demo == "sharepin") }
    var signaling by remember { mutableStateOf(Main.demo == "signal") }
    var toCar by remember { mutableStateOf(Main.demo == "car") }
    // Asked for once Crowdhum is running, when it's clear what for.
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { m.checked() }
    val c = LocalContext.current
    LaunchedEffect(Unit) {
        // The pretend friends of the demo need nothing.
        if (m.trial != null) return@LaunchedEffect
        val missing = (bluetoothPermissions + if (Build.VERSION.SDK_INT >= 33) listOf(android.Manifest.permission.POST_NOTIFICATIONS) else listOf()).filterNot(c::may)
        if (missing.isNotEmpty() && Main.demo == null) ask.launch(missing.toTypedArray())
    }
    // Someone may follow our position now. Not from the background, where the phone no longer says when we move.
    val followed = !m.highRisk && m.now.sought.any { it.agreed }
    Guiding(followed)
    LaunchedEffect(followed) {
        while (followed) {
            m.here?.takeIf { m.onScreen }?.let { l -> m.act { it.here(uniffi.murmur_phone.Place(l.latitude, l.longitude), if (l.hasAccuracy()) l.accuracy.toDouble() else 50.0) } }
            kotlinx.coroutines.delay(5000)
        }
    }
    // So the pretend friends can warn about places around here. It stays on this phone.
    LaunchedEffect(m.trial, m.here == null) { m.here?.let { m.trial?.around(uniffi.murmur_phone.Place(it.latitude, it.longitude)) } }
    // Again now and then, as the internet comes and goes.
    LaunchedEffect(m.savesMaps, m.here == null) { if (Main.demo == null) while (true) { Streets.auto(); kotlinx.coroutines.delay(20_000) } }
    LaunchedEffect(m.now.asking.size) { if (m.now.asking.isNotEmpty() && !meeting) m.say("Someone scanned your code. Tap +, then Meet someone, to add them.") }
    BackHandler(m.tab != Tab.AROUND) { m.tab = Tab.AROUND }
    val typing = keyboardUp()
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            if (m.trial != null) DemoBar()
            m.now.quiet?.let { Hushed(it) }
            // In high-risk mode nobody gets to follow a signal to us.
            val sought = m.now.sought.firstOrNull()
            if (sought != null && m.now.quiet == null && !m.highRisk) LookedFor(sought)
            else if (m.now.quiet == null && !m.highRisk) m.now.staying.find { it.lost || !it.agreed && !it.mine }?.let { StayBar(it) }
            if (m.now.crowds.size > 1) CrowdBar()
            Box(Modifier.weight(1f)) {
                when (m.tab) { Tab.AROUND -> Around { warning = it }; Tab.CHAT -> key(m.crowd?.id) { Chat() }; Tab.PLANS -> Plans(); Tab.PEOPLE -> People() }
            }
            if (!typing) Bar(menu) { if (m.now.quiet == null) menu = true else m.say("You're in quiet time. Tap Come back now first.") }
        }
        AnimatedVisibility(menu, enter = fadeIn(), exit = fadeOut()) { Choices({ menu = false }, { warning = Spot() }, { planning = true }, { meeting = true }, { inviting = true }, { choosing = true }, { if (m.now.parked == null) parking = true else toCar = true }, { signaling = true }, { sharing = true }) }
    }
    warning?.let { Warn(it) { warning = null } }
    if (m.now.seeking != null) Finding()
    if (choosing) FindWho { choosing = false }
    if (signaling) Signals { signaling = false }
    if (sharing) Share(Spot()) { sharing = false }
    // From the map or the chat.
    m.pinOpen?.let { id -> PinPage(id) { m.pinOpen = null } }
    LaunchedEffect(m.pins.map { it.id to it.photo?.have }) { PinShots.fill(m.pins) }
    if (parking) Park { parking = false }
    if (toCar) ToCar { toCar = false }
    if (planning) NewPlanScreen { planning = false }
    if (meeting) Meet { meeting = false }
    if (inviting) Invite { inviting = false }
    if (m.leaving) m.crowd?.let { c ->
        val code = if (c.code == null) "" else " You'll need its code to come back."
        Ask(if (m.now.crowds.size > 1) "Leave ${c.name}?$code Its messages are erased from this phone." else "Leave this crowd and go back to people nearby?$code\n\nThe people you've met stay on your list, but you can only reach each other in the same crowd.",
            "Leave ${c.name}" to { m.go { leave(c) } }) { m.leaving = false }
    }
    if (m.moving) OwnCrowd({ m.moving = false }) { m.moving = false; inviting = true }
}
/** Always there, so nobody takes the pretend friends or their warnings for real. */
@Composable
private fun DemoBar() = Row(Modifier.fillMaxWidth().background(Sky).padding(start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
    Say("Demo. Everyone here is pretend.", 15, OnSky, bold = true, modifier = Modifier.weight(1f))
    Box(Modifier.heightIn(min = 48.dp).clip(CircleShape).clickable(role = Role.Button) { Model.go { endTrial() } }.padding(horizontal = 12.dp), Alignment.Center) { Say("End demo", 15, OnSky, bold = true) }
}
/** All crowds we're in. The one picked is what every screen shows, and where everything goes. */
@Composable
private fun CrowdBar() = Column {
    val all = Model.now.crowds
    val scroll = androidx.compose.foundation.lazy.rememberLazyListState()
    LaunchedEffect(Model.crowd?.id) { all.indexOfFirst { it.here }.takeIf { it >= 0 }?.let { scroll.animateScrollToItem(it) } }
    androidx.compose.foundation.lazy.LazyRow(Modifier.fillMaxWidth().padding(vertical = 6.dp), scroll, PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(all.size, { all[it].id.toInt() }) { i ->
            val c = all[i]
            val ink = if (c.here) OnSky else Paper
            Row(Modifier.heightIn(min = 46.dp).widthIn(max = 230.dp).clip(CircleShape).background(if (c.here) Sky else Raised).selectable(c.here, Role.Tab) { Model.go { show(c) } }.padding(horizontal = 14.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
                Icon(if (c.danger) Icons.Filled.Warning else if (c.code == null) Icons.Filled.Public else Icons.Filled.Groups, if (c.danger) "New warning" else null, Modifier.size(20.dp), if (c.danger) Amber else if (c.here) OnSky else Quiet)
                Text(c.name, Modifier.weight(1f, false), ink, 15.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                // Of the one on screen, the chat says it already.
                if (c.unread > 0u && !c.here) Box(Modifier.heightIn(min = 22.dp).widthIn(min = 22.dp).background(Paper, CircleShape).padding(horizontal = 6.dp).semantics { contentDescription = "${c.unread} unread" }, Alignment.Center) { Say(if (c.unread > 99u) "99+" else "${c.unread}", 12, Ink, bold = true) }
            }
        }
    }
    Box(Modifier.fillMaxWidth().height(1.dp).background(Raised))
}
/** Where something goes that's about to be sent. Only said when there's a choice. */
@Composable
fun GoesTo() {
    if (Model.now.crowds.size > 1) Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(if (Model.now.crowd == null) Icons.Filled.Public else Icons.Filled.Groups, null, Modifier.size(20.dp), Sky); Say("Goes to ${Model.now.crowdName}", 15, Sky, bold = true)
    }
}
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun keyboardUp(): Boolean = WindowInsets.isImeVisible

/** Impossible to miss, since no warnings get through. */
@Composable
private fun Hushed(until: ULong) = Column(Modifier.fillMaxWidth().background(Amber).padding(16.dp), Arrangement.spacedBy(10.dp)) {
    var coming by remember { mutableStateOf(false) }
    Say("Quiet until ${clock(until).removePrefix("today at ")}", 18, OnAmber, bold = true)
    Say("No warnings or messages reach you. After that, you're back as someone new.", 15, OnAmber)
    Big("Come back now", Ink, Paper, on = !coming) { coming = true; Model.go { act { it.comeBack() }; coming = false } }
}

@Composable
private fun Bar(menu: Boolean, plus: () -> Unit) = Box(Modifier.zIndex(1f)) {
    Row(Modifier.fillMaxWidth().border(1.dp, Raised).padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Item(Tab.AROUND, "Map", Icons.Filled.Map, Icons.Outlined.Map)
        Item(Tab.CHAT, "Chat", Icons.Filled.ChatBubble, Icons.Outlined.ChatBubbleOutline)
        Spacer(Modifier.width(88.dp))
        Item(Tab.PLANS, "Plans", Icons.Filled.Flag, Icons.Outlined.Flag)
        Item(Tab.PEOPLE, "People", Icons.Filled.People, Icons.Outlined.People)
    }
    // The menu's close button takes its place.
    if (!menu) Box(Modifier.align(Alignment.TopCenter).offset(y = (-20).dp).size(76.dp)) {
        val near = Model.now.nearby.isNotEmpty() || Model.now.asking.isNotEmpty()
        Box(Modifier.fillMaxSize().background(Ink, CircleShape).padding(5.dp).clip(CircleShape).background(Sky).clickable(role = Role.Button, onClick = plus).semantics { contentDescription = "Warn, plan, meet, or bring a crowd together" + if (near) ". Someone nearby is showing their code" else "" }, Alignment.Center) {
            Icon(Icons.Filled.Add, null, Modifier.size(36.dp), OnSky)
        }
        if (near) Dot(16, Modifier.align(Alignment.TopEnd).padding(4.dp))
    }
}
@Composable
private fun RowScope.Item(t: Tab, name: String, on: ImageVector, off: ImageVector) {
    val here = Model.tab == t
    val new = t == Tab.CHAT && (Model.now.unread.isNotEmpty() || Model.fresh)
    Column(Modifier.weight(1f).clip(RoundedCornerShape(12.dp)).selectable(here, role = Role.Tab) { Model.tab = t }.padding(vertical = 6.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Box { Icon(if (here) on else off, null, Modifier.size(26.dp), if (here) Sky else Quiet); if (new) Dot(12, Modifier.align(Alignment.TopEnd).offset(4.dp, (-2).dp).semantics { contentDescription = "New messages" }) }
        Say(name, 12, if (here) Sky else Quiet, lines = 1)
    }
}
/** Something new: a message, or someone nearby showing their code. */
@Composable
fun Dot(size: Int, modifier: Modifier, fill: Color = Paper) = Box(modifier.size(size.dp).background(fill, CircleShape).border(2.dp, Ink, CircleShape))
private fun Modifier.selectable(on: Boolean, role: Role, tap: () -> Unit) = clickable(role = role, onClick = tap).semantics { selected = on }

@Composable
private fun RowScope.Wide(name: String, icon: ImageVector, on: Boolean, tap: () -> Unit) = Row(Modifier.weight(1f).fillMaxHeight().heightIn(min = 58.dp).clip(RoundedCornerShape(18.dp)).background(Raised).clickable(on, role = Role.Button, onClick = tap).padding(horizontal = 8.dp), Arrangement.Center, Alignment.CenterVertically) {
    val ink = if (on) Paper else Quiet
    Icon(icon, null, Modifier.size(20.dp), ink); Spacer(Modifier.width(8.dp)); Say(name, 15, ink, bold = true)
}
/** Right above the thumb, with the warning first and in its own color, as it can't wait. Biggest in high-risk mode. */
@Composable
private fun Choices(close: () -> Unit, warn: () -> Unit, plan: () -> Unit, meet: () -> Unit, invite: () -> Unit, find: () -> Unit, car: () -> Unit, signal: () -> Unit, share: () -> Unit) {
    BackHandler(onBack = close)
    val lonely = Model.now.contacts.isEmpty()
    // The center button turns into the one that closes this. Not in high-risk mode, where only warnings move.
    var turned by remember { mutableStateOf(Model.highRisk) }
    LaunchedEffect(Unit) { turned = true }
    val t by animateFloatAsState(if (turned) 1f else 0f, spring(0.65f, Spring.StiffnessMediumLow), label = "menu")
    Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.65f)).clickable(remember { MutableInteractionSource() }, null, onClick = close)) {
        Column(Modifier.align(Alignment.BottomCenter).padding(start = 16.dp, end = 16.dp, bottom = 23.dp).offset { IntOffset(0, ((1f - t) * 14.dp.toPx()).toInt()) }, Arrangement.spacedBy(10.dp), Alignment.CenterHorizontally) {
            Row(Modifier.fillMaxWidth().heightIn(min = if (Model.highRisk) 92.dp else 58.dp).clip(RoundedCornerShape(18.dp)).background(Amber).clickable(role = Role.Button) { close(); warn() }, Arrangement.Center, Alignment.CenterVertically) {
                Icon(Icons.Filled.Warning, null, Modifier.size(if (Model.highRisk) 28.dp else 22.dp), OnAmber); Spacer(Modifier.width(10.dp)); Say("Send a warning", if (Model.highRisk) 22 else 17, OnAmber, bold = true)
            }
            // It shows where you were, so not in high-risk mode.
            if (!Model.highRisk) Row(Modifier.height(IntrinsicSize.Max)) { Wide("Share something nice", Icons.Filled.PhotoCamera, true) { close(); share() } }
            Row(Modifier.height(IntrinsicSize.Max), Arrangement.spacedBy(10.dp)) {
                Choice("Propose a plan", Icons.Filled.Flag, !lonely) { close(); plan() }
                Choice("Meet someone", Icons.Filled.QrCodeScanner, true, Model.now.nearby.isNotEmpty() || Model.now.asking.isNotEmpty()) { close(); meet() }
                // An open crowd has no code to pass on.
                if (Model.now.crowd != null) Choice("Invite to crowd", Icons.Filled.PersonAdd, true) { close(); invite() }
            }
            // In high-risk mode neither people nor places can be followed.
            if (!Model.highRisk) Row(Modifier.height(IntrinsicSize.Max), Arrangement.spacedBy(10.dp)) {
                Wide("Find someone", Icons.Filled.Navigation, !lonely) { close(); find() }
                Wide(if (Model.now.parked == null) "Save where I parked" else "Find my car", Icons.Filled.DirectionsCar, true) { close(); car() }
            }
            // Lighting up can make someone a target there.
            if (!Model.highRisk) Row(Modifier.height(IntrinsicSize.Max)) { Wide("Signal with my screen", Icons.Filled.Flare, true) { close(); signal() } }
            Box(Modifier.size(66.dp).clip(CircleShape).background(lerp(Sky, Raised, t.coerceIn(0f, 1f))).clickable(role = Role.Button, onClick = close).semantics { contentDescription = "Close" }, Alignment.Center) { Icon(Icons.Filled.Add, null, Modifier.size(36.dp).rotate(45f * t), lerp(OnSky, Paper, t.coerceIn(0f, 1f))) }
        }
    }
}
@Composable
private fun RowScope.Choice(name: String, icon: ImageVector, on: Boolean, dot: Boolean = false, go: () -> Unit) =
    Box(Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(18.dp)).background(Raised).clickable(on, role = Role.Button, onClick = go).alpha(if (on) 1f else 0.4f)) {
        Column(Modifier.fillMaxWidth().heightIn(min = 96.dp).padding(10.dp).align(Alignment.Center), Arrangement.Center, Alignment.CenterHorizontally) {
            Icon(icon, null, Modifier.size(26.dp)); Spacer(Modifier.height(6.dp)); Text(name, fontSize = 15.sp, lineHeight = 20.sp, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center)
        }
        if (dot) Dot(12, Modifier.align(Alignment.TopEnd).padding(10.dp).semantics { contentDescription = "Code shown nearby" })
    }
