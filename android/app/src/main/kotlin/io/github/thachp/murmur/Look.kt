package io.github.thachp.murmur

import android.text.format.DateUtils
import android.view.inputmethod.EditorInfo
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Logout
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Lightbulb
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.PersonAdd
import androidx.compose.material.icons.filled.QuestionMark
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.Circle
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.PlatformTextInputMethodRequest
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.*
import androidx.compose.ui.unit.*
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.murmur_phone.Alert
import uniffi.murmur_phone.Contact
import uniffi.murmur_phone.Danger

val Ink = Color(0xFF10141A); val Panel = Color(0xFF161C24); val Raised = Color(0xFF222B36); val Edge = Color(0xFF465362)
val Paper = Color(0xFFF2F4F7); val Quiet = Color(0xFFA3AEBB)
val Amber = Color(0xFFFFB224); val OnAmber = Color(0xFF1F1400)
val Mint = Color(0xFF6FDDA6)
val Sky = Color(0xFF7CC4FF); val OnSky = Color(0xFF071625)
val Coral = Color(0xFFFF6B5E); val OnCoral = Color(0xFF1C0603)

@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun Murmur(content: @Composable () -> Unit) {
    MaterialTheme(darkColorScheme(primary = Sky, onPrimary = OnSky, background = Ink, onBackground = Paper, surface = Ink, onSurface = Paper, onSurfaceVariant = Quiet, surfaceContainer = Panel, surfaceContainerLow = Panel, surfaceContainerHigh = Panel, surfaceContainerHighest = Raised, outline = Edge, outlineVariant = Raised, error = Coral)) {
        // Asks the keyboard not to learn what's typed here.
        InterceptPlatformTextInput(interceptor = { request, next ->
            next.startInputMethod(PlatformTextInputMethodRequest { out -> request.createInputConnection(out).also { out.imeOptions = out.imeOptions or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING } })
        }) { CompositionLocalProvider(LocalContentColor provides Paper, content = content) }
    }
}

@Composable
fun Say(text: String, size: Int = 16, color: Color = Color.Unspecified, bold: Boolean = false, modifier: Modifier = Modifier, lines: Int = Int.MAX_VALUE) =
    Text(text, modifier, color = color, fontSize = size.sp, fontWeight = if (bold) FontWeight.Bold else null, lineHeight = (size * 1.35).sp, maxLines = lines)

private val colours = listOf(0xFFA34A5E, 0xFF91582A, 0xFF6B6A24, 0xFF2F7350, 0xFF1F7078, 0xFF3F62A8, 0xFF6A54B0, 0xFF944A94).map { Color(it) }
/** Someone we've met: their colour, with their first letter or the emoji we picked. */
@Composable
fun Who(c: Contact, size: Int = 40) = Box(Modifier.size(size.dp).background(colours[c.colour.toInt() % colours.size], CircleShape).clearAndSetSemantics {}, Alignment.Center) {
    // A whole character, even if it's an emoji.
    if (c.look.isEmpty()) Say(if (c.name.isEmpty()) "" else String(Character.toChars(c.name.codePointAt(0))).uppercase(), size * 42 / 100, Paper, bold = true, lines = 1)
    else Say(c.look, size / 2, Paper, lines = 1)
}

@Composable
fun Big(text: String, fill: Color = Paper, ink: Color = Ink, on: Boolean = true, icon: ImageVector? = null, modifier: Modifier = Modifier, tap: () -> Unit) =
    Button(tap, modifier.fillMaxWidth().heightIn(min = 54.dp).alpha(if (on) 1f else 0.4f), enabled = on, shape = RoundedCornerShape(14.dp), colors = ButtonDefaults.buttonColors(fill, ink, fill, ink)) {
        if (icon != null) { Icon(icon, null); Spacer(Modifier.width(10.dp)) }
        Say(text, 17, bold = true)
    }
@Composable
fun Small(text: String, fill: Color = Raised, ink: Color = Paper, on: Boolean = true, tap: () -> Unit) =
    Button(tap, Modifier.heightIn(min = 46.dp).alpha(if (on) 1f else 0.4f), enabled = on, shape = RoundedCornerShape(12.dp), contentPadding = PaddingValues(horizontal = 16.dp), colors = ButtonDefaults.buttonColors(fill, ink, fill, ink)) { Say(text, 15, bold = true) }
@Composable
fun Link(text: String, color: Color = Sky, tap: () -> Unit) = TextButton(tap, Modifier.heightIn(min = 48.dp)) { Say(text, 16, color, bold = true) }

/** Text that others may see gets no suggestions, so the phone doesn't learn it. `bare`: whatever it's in draws the box. */
@Composable
fun Field(value: String, hint: String, modifier: Modifier = Modifier, secret: Boolean = false, one: Boolean = true, capitals: Boolean = false, bare: Boolean = false, done: () -> Unit = {}, change: (String) -> Unit) {
    BasicTextField(value, change, modifier.fillMaxWidth(), textStyle = TextStyle(Paper, 17.sp), cursorBrush = SolidColor(Sky), singleLine = one, maxLines = if (one) 1 else 5,
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = if (secret) KeyboardType.Password else KeyboardType.Text, capitalization = when { capitals -> KeyboardCapitalization.Characters; secret -> KeyboardCapitalization.None; else -> KeyboardCapitalization.Sentences }, imeAction = if (one) ImeAction.Done else ImeAction.Default),
        keyboardActions = KeyboardActions(onDone = { done(); defaultKeyboardAction(ImeAction.Done) }),
        decorationBox = { inner -> Box(if (bare) Modifier.padding(vertical = 14.dp) else Modifier.background(Panel, RoundedCornerShape(14.dp)).border(1.dp, Edge, RoundedCornerShape(14.dp)).padding(horizontal = 16.dp, vertical = 14.dp)) { if (value.isEmpty()) Say(hint, 17, Quiet, lines = 1); inner() } })
}

/** Title, a quiet line under it, and the way out. */
@Composable
fun Header(title: String, under: String? = null) = Row(
    // The menu stays in the same place as in Chat.
    Modifier.fillMaxWidth().padding(start = 20.dp, end = if (Model.highRisk) 20.dp else 8.dp, top = 10.dp, bottom = 6.dp).heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
    Column(Modifier.weight(1f)) { Say(title, 22, bold = true, modifier = Modifier.semantics { heading() }); if (under != null) Say(under, 13, Quiet) }
    Modes(plain = !Model.highRisk)
    if (Model.highRisk) { Spacer(Modifier.width(8.dp)); HoldToWipe() }
}

/** Everything that isn't needed every day. `plain`: without the circle, where it's next to other circles. */
@Composable
fun Modes(plain: Boolean = false) {
    var menu by remember { mutableStateOf(Main.demo == "menu3") }
    var open by remember { mutableStateOf(Main.demo?.takeIf { it in listOf("how", "settings", "help", "about") }) }
    Box {
        Box(Modifier.size(46.dp).clip(CircleShape).background(if (plain) Color.Transparent else Raised).clickable(role = Role.Button) { menu = true }.semantics { contentDescription = "Menu" }, Alignment.Center) { Icon(Icons.Filled.Menu, null, Modifier.size(32.dp), Paper) }
        androidx.compose.material3.DropdownMenu(menu, { menu = false }, containerColor = Raised) {
            @Composable fun Pick(what: String, icon: ImageVector, page: String) =
                androidx.compose.material3.DropdownMenuItem({ Say(what, 16, bold = true) }, { menu = false; open = page }, leadingIcon = { Icon(icon, null, Modifier.size(22.dp), Paper) })
            // An open crowd has no code to pass on.
            if (Model.now.crowd != null) Pick("Invite to crowd", Icons.Filled.PersonAdd, "invite")
            // In high-risk mode it's one crowd, and there's no public chat to go back to.
            if (Model.now.quiet == null) {
                @Composable fun Do(what: String, icon: ImageVector, ink: Color = Paper, tap: () -> Unit) =
                    androidx.compose.material3.DropdownMenuItem({ Say(what, 16, ink, bold = true) }, { menu = false; tap() }, leadingIcon = { Icon(icon, null, Modifier.size(22.dp), ink) })
                if (Model.now.crowd == null || !Model.highRisk) Do(if (Model.now.crowd == null) "Start or join a crowd" else "Start or join another crowd", Icons.Filled.Groups) { Model.another() }
                if (!Model.highRisk && (Model.now.crowd != null || Model.now.crowds.size > 1)) Do("Leave this crowd", Icons.AutoMirrored.Filled.Logout, Coral) { Model.leaving = true }
            }
            androidx.compose.material3.HorizontalDivider(color = Edge)
            Pick("How it works", Icons.Filled.Lightbulb, "how")
            Pick("Settings", Icons.Filled.Settings, "settings")
            Pick("Help", Icons.Filled.QuestionMark, "help")
            Pick("About", Icons.Filled.Info, "about")
        }
    }
    val close = { open = null }
    when (open) { "invite" -> Invite(close); "how" -> Full(close) { Intro("Done", close) }; "settings" -> Options(close); "help" -> Help(close); "about" -> About(close) }
}

/** Needs a full second, so a pocket can't do it. */
@Composable
fun HoldToWipe() {
    var holding by remember { mutableStateOf(false) }
    var asking by remember { mutableStateOf(false) }
    val full by animateFloatAsState(if (holding) 1f else 0f, if (holding) tween(1000) else snap(), label = "wipe")
    Box(Modifier.heightIn(min = 46.dp).clip(CircleShape).background(Coral.copy(alpha = 0.75f)).drawBehind { drawRect(Coral, size = Size(size.width * full, size.height)) }
        .pointerInput(Unit) { detectTapGestures(onPress = { holding = true; if (withTimeoutOrNull(1000) { tryAwaitRelease() } == null) Model.wipe(); holding = false }) }
        .clearAndSetSemantics { contentDescription = "Wipe everything"; role = Role.Button; onClick { asking = true; true } }
        .padding(horizontal = 16.dp), Alignment.Center) { Say("Hold to wipe", 15, OnCoral, bold = true) }
    if (asking) Ask("Erase everything and close Crowdhum? It can't be undone.", "Wipe everything" to { Model.wipe() }) { asking = false }
}

/** A question with one or more dangerous answers. */
@Composable
fun Ask(text: String, vararg answers: Pair<String, () -> Unit>, ink: Color = Coral, close: () -> Unit) = AlertDialog(close, containerColor = Panel, text = { Say(text, 16, Paper) },
    confirmButton = { Column(horizontalAlignment = Alignment.End) { answers.forEach { (t, f) -> Link(t, ink) { close(); f() } }; Link("Cancel", tap = close) } })

@Composable
fun Flock(size: Int) = Image(painterResource(R.drawable.flock), null, Modifier.size(size.dp).graphicsLayer(scaleX = 1.6f, scaleY = 1.6f))

fun Modifier.dashed(color: Color, corner: Dp) = drawBehind { drawRoundRect(color, cornerRadius = CornerRadius(corner.toPx()), style = Stroke(1.5.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 5.dp.toPx())))) }

/** Groups of four, easy to read out loud. */
fun spaced(code: String) = code.chunked(4).joinToString(" ")
private const val CLOCK = DateUtils.FORMAT_SHOW_TIME
/** Who something is from, in the middle of a sentence. */
fun isStranger(name: String) = name == "Someone you haven't met"
fun sender(name: String) = if (name.isEmpty()) "you" else if (isStranger(name)) "someone you haven't met" else name
/** "today at 18:00", "tomorrow at 18:00" or "Fri, 2 Jan at 18:00". */
@Composable
fun clock(t: ULong): String {
    val c = LocalContext.current
    val ms = t.toLong() * 1000
    val at = DateUtils.formatDateTime(c, ms, CLOCK)
    return when { DateUtils.isToday(ms) -> "today at $at"; DateUtils.isToday(ms - 86_400_000) -> "tomorrow at $at"
        else -> DateUtils.formatDateTime(c, ms, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_WEEKDAY or DateUtils.FORMAT_ABBREV_ALL or DateUtils.FORMAT_NO_YEAR) + " at $at" }
}
fun ago(t: ULong): String { val m = (System.currentTimeMillis() / 1000 - t.toLong()) / 60; return if (m < 1) "now" else "$m min" }

val dangers = listOf(Danger.POLICE, Danger.KETTLE, Danger.ARRESTS, Danger.GAS, Danger.WATER, Danger.GUNFIRE, Danger.CRUSH, Danger.BLOCKED, Danger.FIRE, Danger.HURT, Danger.HELP, Danger.SAFE)
/** What can happen at a party or a conference. The rest can still arrive from others. */
val everydayDangers = listOf(Danger.CRUSH, Danger.HURT, Danger.FIRE, Danger.BLOCKED, Danger.POLICE, Danger.GUNFIRE, Danger.HELP, Danger.SAFE)
val Danger.title get() = when (this) { Danger.POLICE -> "Police"; Danger.GAS -> "Tear gas"; Danger.GUNFIRE -> "Shooting"; Danger.BLOCKED -> "Road blocked"; Danger.CRUSH -> "Crowd crush"; Danger.ARRESTS -> "Arrests"; Danger.WATER -> "Water cannon"; Danger.FIRE -> "Fire"; Danger.HURT -> "Someone hurt"; Danger.KETTLE -> "Boxed in"; Danger.SAFE -> "Safe here"; Danger.HELP -> "Need help" }
val Danger.icon get() = when (this) { Danger.POLICE -> Icons.Filled.Shield; Danger.GAS -> Icons.Filled.Cloud; Danger.GUNFIRE -> Icons.Filled.Flare; Danger.BLOCKED -> Icons.Filled.Dangerous; Danger.CRUSH -> Icons.Filled.Groups; Danger.ARRESTS -> Icons.Filled.PersonOff; Danger.WATER -> Icons.Filled.WaterDrop; Danger.FIRE -> Icons.Filled.LocalFireDepartment; Danger.HURT -> Icons.Filled.MedicalServices; Danger.KETTLE -> Icons.Filled.SelectAll; Danger.SAFE -> Icons.Filled.CheckCircle; Danger.HELP -> Icons.Filled.PanTool }
/** Fits inside a square on the map. */
val Danger.short get() = when (this) { Danger.POLICE -> "Police"; Danger.GAS -> "Gas"; Danger.GUNFIRE -> "Shots"; Danger.BLOCKED -> "Road"; Danger.CRUSH -> "Crush"; Danger.ARRESTS -> "Arrest"; Danger.WATER -> "Water"; Danger.FIRE -> "Fire"; Danger.HURT -> "Hurt"; Danger.KETTLE -> "Boxed"; Danger.SAFE -> "Safe"; Danger.HELP -> "Help" }
/** Everything is amber except the one good thing. */
val Danger.fill get() = if (this == Danger.SAFE) Mint else Amber

/** A ring that spreads three times from a warning nobody here has seen yet, then stops. Stays away if the phone has animations off. */
@Composable
fun Pulse(a: Alert, modifier: Modifier = Modifier) {
    val wide = remember(a.id, a.sure) { Animatable(1f) }
    LaunchedEffect(a.id, a.sure) { if (Model.unseen(a)) repeat(3) { wide.snapTo(0f); wide.animateTo(1f, tween(1000, easing = LinearOutSlowInEasing)) } }
    Box(modifier.graphicsLayer { val w = wide.value; scaleX = 1f + 1.4f * w; scaleY = scaleX; alpha = 1f - w }.border(4.dp, if (a.danger == Danger.SAFE) Mint else Amber, RoundedCornerShape(8.dp)))
}
