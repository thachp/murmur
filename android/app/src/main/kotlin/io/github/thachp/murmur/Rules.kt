package io.github.thachp.murmur

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** Who makes this, and how to reach them. */
object Us {
    const val MAIL = "hello@crowdhum.dev"
    /** Pages on our website. */
    val papers = listOf("Terms of use" to "https://crowdhum.dev/terms", "Privacy policy" to "https://crowdhum.dev/privacy", "Child safety" to "https://crowdhum.dev/child-safety")
}

/** False if there's no app for it. */
fun Context.visit(link: String, how: String = Intent.ACTION_VIEW) = try { startActivity(Intent(how, Uri.parse(link)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); true } catch (_: ActivityNotFoundException) { false }
fun Context.write(text: String) { if (!visit("mailto:${Us.MAIL}", Intent.ACTION_SENDTO)) Model.say(text) }

/** They open in the browser. */
@Composable
fun Papers() = Column(Modifier.offset(x = (-12).dp)) {
    val c = LocalContext.current
    for ((name, page) in Us.papers) Link(name) { if (!c.visit(page)) Model.say("No browser here. It's at ${page.removePrefix("https://")}.") }
}

/** What everyone agrees to, once, before using it. Also under About, without `agree`. */
@Composable
fun Rules(agree: (() -> Unit)?) = Column(Modifier.fillMaxSize()) {
    Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(22.dp)) {
        if (agree != null) Say("Before you start", 32, bold = true, modifier = Modifier.padding(top = 24.dp).semantics { heading() })
        Say(if (agree == null) "Everyone who uses Crowdhum agrees to these." else "Crowdhum connects you with people around you. These rules are for everyone.", 16, Quiet)
        Point(Icons.Filled.Favorite, "Be decent", "No threats, hate, harassment or sexual content. There's no tolerance for abuse.")
        Point(Icons.Filled.Verified, "Tell the truth", "Never send a warning or a call for help that you know is false.")
        Point(Icons.Filled.HowToReg, "Respect others", "Don't follow anyone who doesn't want it, and don't share their photos or details without asking.")
        Point(Icons.Filled.Phone, "In an emergency, call for help", "Crowdhum doesn't reach police, fire or medical services.")
        Point(Icons.Filled.People, "You're 13 or older", "If you aren't an adult yet, ask a parent first.")
        Say("You can hide and report anyone who breaks these rules. Messages go straight from phone to phone, so the makers of Crowdhum can't see them, check them or delete them.", 15, Quiet)
        Papers()
    }
    if (agree != null) Box(Modifier.padding(horizontal = 24.dp, vertical = 12.dp)) { Big("I agree", Sky, OnSky, tap = agree) }
}

/** Something someone wrote or shared, to tell the makers about. `what`: "message", "pin", "comment" or "warning". `hide` stops showing things from whoever it was, or only this if it's a warning, as strangers' can't be told apart; null for people we've met, as they can be removed. */
class Report(val what: String, val from: String, val text: String, val at: ULong, val hide: (() -> Unit)?)

@Composable
fun Reporting(r: Report, close: () -> Unit) {
    val c = LocalContext.current
    fun send(why: String) {
        val text = "Reason: $why\nWhat: a ${r.what} from ${if (r.hide == null) "someone I've met" else if (isStranger(r.from)) "someone I haven't met" else r.from}\nWhen: ${java.time.Instant.ofEpochSecond(r.at.toLong())}\nText: ${r.text.ifEmpty { "(none)" }}\n\nAnything to add, such as what a photo shows:\n"
        r.hide?.invoke()
        if (!c.visit("mailto:${Us.MAIL}?subject=${Uri.encode("Crowdhum report: $why")}&body=${Uri.encode(text)}", Intent.ACTION_SENDTO)) {
            c.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Report", text))
            Model.say("No email app here. The report is copied, so you can send it to ${Us.MAIL} yourself.")
        }
    }
    val end = if (r.hide == null) "To stop hearing from ${r.from}, remove them under People." else if (r.what == "warning") "This warning is hidden right away. Strangers' warnings carry no name, so the same person's others can still show." else "${r.from} is hidden right away."
    Ask("What's wrong with it?\n\nThis opens an email to the makers of Crowdhum with this ${r.what} in it. They only get it if you send it, and then they see your email address. $end",
        *listOf("Hate or threats", "Sexual content", "Private details or photos of someone", "Spam or a lie", "Something else").map { it to { send(it) } }.toTypedArray(), close = close)
}
