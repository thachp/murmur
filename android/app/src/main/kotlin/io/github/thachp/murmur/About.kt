package io.github.thachp.murmur

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** What can go wrong, and what to do about it. */
@Composable
fun Help(close: () -> Unit) = Over("Help", close, leave = "Done") {
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(24.dp)) {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) { Say("What Crowdhum may use", 18, bold = true, modifier = Modifier.semantics { heading() }); Permissions() }
        Point(Icons.Filled.Bluetooth, "Can't find each other", "Both phones need Bluetooth on, Crowdhum open on the screen, and the same crowd. Stand close together and give it up to a minute.")
        Point(Icons.Filled.ChatBubble, "Messages don't arrive", "You may be out of range. A message waits for an hour, and arrives if they come near, or if phones in between can pass it on.")
        Point(Icons.Filled.Mic, "Talk instead of typing", "In a chat, hold the microphone to send a voice message of up to ${uniffi.murmur_phone.talkSeconds()} seconds. Let go to send, or slide left to cancel. Tap it once to have your words written down instead.")
        Point(Icons.Filled.Notifications, "No alerts", "Check that Notifications is on, above. While Crowdhum is locked, nothing can alert you.")
        Point(Icons.Filled.Navigation, "The arrow is off", "Step outside, hold the phone flat and turn around once. Indoors, the phone is often wrong about where it is.")
        Point(Icons.Filled.TouchApp, "Point at a place", "Hold a spot on the map to send a warning about it" + if (Model.highRisk) "." else ", or to share something nice there.")
        Point(Icons.Filled.LightMode, "Signal with your screen", "Your whole screen lights up so people close by can see you. Nothing is sent, and it doesn't call for help.")
        Point(Icons.Filled.Map, "The map is empty", "Streets need the internet once. After that they're saved on your phone.")
        Point(Icons.Filled.BatteryAlert, "Battery runs down", "Looking for phones nearby uses power. Turn off Keep the screen on in Settings, or close Crowdhum when you don't need it.")
        Big("Check Bluetooth", Raised, Paper) { Model.go { act { it.status() } } }
    }
}

@Composable
fun About(close: () -> Unit) {
    var terms by remember { mutableStateOf(false) }
    var rules by remember { mutableStateOf(false) }
    About(close, { rules = true }) { terms = true }
    if (terms) Licenses { terms = false }
    if (rules) Over("Rules", { rules = false }, leave = "Back") { Rules(null) }
}
@Composable
private fun About(close: () -> Unit, rules: () -> Unit, terms: () -> Unit) = Over("About", close, leave = "Done") {
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(14.dp)) {
        Column(Modifier.fillMaxWidth().padding(bottom = 14.dp), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) { Flock(100); Say("Crowdhum", 32, bold = true); Say("Version ${BuildConfig.VERSION_NAME}", 16, Quiet) }
        Say("Still being tested. Don't rely on it in an emergency.", 16, Amber, bold = true)
        Say("Your privacy", 18, bold = true, modifier = Modifier.padding(top = 10.dp).semantics { heading() })
        Say("No account, no phone number, and no company in the middle. Phones talk to each other directly.", 16, Quiet)
        Say("What you write to people you've met is locked so that only they can read it, even when other phones pass it on.", 16, Quiet)
        Say("Public chat and warnings can be read by anyone in the crowd.", 16, Quiet)
        Say("Only maps come from the internet. The map server sees your internet address and which 20 km area you're in. Your network can tell it's a map for Crowdhum.", 16, Quiet)
        Say("Help and rules", 18, bold = true, modifier = Modifier.padding(top = 10.dp).semantics { heading() })
        Say("To report someone, hold their message, or use the menu on a pin or warning. For anything else, write to us.", 16, Quiet)
        Big("Rules", Raised, Paper, tap = rules)
        val c = LocalContext.current
        Big(Us.MAIL, Raised, Paper) { c.write("No email app here. Write to ${Us.MAIL}.") }
        Papers()
        Say("Made with", 18, bold = true, modifier = Modifier.padding(top = 10.dp).semantics { heading() })
        Say("Streets: © OpenStreetMap contributors, from Protomaps, drawn with MapLibre. Voice typing: TinyASR and Silero.", 16, Quiet)
        Big("Licenses", Raised, Paper, tap = terms)
        Box(Modifier.fillMaxWidth().padding(top = 20.dp), Alignment.Center) { Say("© ${java.time.Year.now()}, A Patrick Project", 13, Quiet) }
    }
}
