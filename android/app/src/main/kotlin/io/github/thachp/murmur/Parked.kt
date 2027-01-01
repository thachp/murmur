package io.github.thachp.murmur

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.DirectionsCar
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.murmur_phone.Parked
import uniffi.murmur_phone.Place
import uniffi.murmur_phone.wayTo

/** On the map screen: where the car is, or a way to save that. Stays on this phone until it's shared. */
@Composable
fun ParkedCard() {
    var saving by remember { mutableStateOf(Main.demo == "park") }
    val p = Model.now.parked
    if (p != null) Car(p) else Small("Save where I parked") { saving = true }
    if (saving) Park { saving = false }
}

@Composable
private fun Car(p: Parked) {
    var image by remember { mutableStateOf<Bitmap?>(null) }
    var large by remember { mutableStateOf(false) }
    var sharing by remember { mutableStateOf(false) }
    var leaving by remember { mutableStateOf(false) }
    var going by remember { mutableStateOf(false) }
    val people = Model.now.contacts
    LaunchedEffect(p) {
        val b = if (p.photo) Model.parkedPhoto() else null
        image = withContext(Dispatchers.Default) { b?.let { BitmapFactory.decodeByteArray(it, 0, it.size) } }
    }
    fun share(code: String?, name: String) {
        sharing = false
        Model.go {
            val away = act { it.shareParked(code) } ?: return@go
            say(if (away == 0u) "Sent to $name." else "Sent. Whoever is out of reach gets it if they come near within the hour.")
        }
    }
    Column(Modifier.fillMaxWidth().background(Panel, RoundedCornerShape(14.dp)).padding(14.dp), Arrangement.spacedBy(12.dp)) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            val i = image
            if (i != null) Image(i.asImageBitmap(), "Photo of where you parked", Modifier.size(56.dp).clip(RoundedCornerShape(10.dp)).clickable(role = Role.Button) { large = true }, contentScale = ContentScale.Crop)
            else Box(Modifier.size(44.dp).background(Paper, CircleShape), Alignment.Center) { Icon(Icons.Filled.DirectionsCar, null, Modifier.size(26.dp), Ink) }
            Column(Modifier.weight(1f)) {
                val here = Model.here
                val at = p.place
                val way = if (here != null && at != null) wayTo(at, here.latitude, here.longitude) else null
                Say(if (way == null) "Your car" else "Your car, $way", 17, bold = true)
                if (p.note.isNotEmpty()) Say(p.note, 16)
                Say("Parked ${clock(p.at)}", 15, Quiet)
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (p.place != null) Small("Find it", Paper, Ink) { going = true }
            if (people.isNotEmpty()) Box {
                Small("Share with...") { sharing = true }
                DropdownMenu(sharing, { sharing = false }, containerColor = Raised) {
                    for (c in people) DropdownMenuItem({ Say(c.name, 16, Paper) }, { share(c.code, c.name) })
                    if (people.size > 1) DropdownMenuItem({ Say("Everyone you've met", 16, Paper) }, { share(null, "everyone you've met") })
                }
            }
            Small("Found it") { leaving = true }
        }
    }
    val i = image
    if (large && i != null) Large(i) { large = false }
    if (going) ToCar { going = false }
    if (leaving) Ask("Erase this parking spot?", "Erase it" to { Model.go { act { it.unpark() } } }) { leaving = false }
}

/** Just before walking away from the car. */
@Composable
fun Park(close: () -> Unit) = Over("Where you parked", close) {
    var note by remember { mutableStateOf("") }
    var shot by remember { mutableStateOf<Shot?>(null) }
    var busy by remember { mutableStateOf(false) }
    val here = Model.here
    Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(14.dp)) {
        Say(if (here != null) "Your place on the map is saved with it." else "Your phone doesn't know where you are yet. Add a note or a photo.", 16, if (here != null) Quiet else Amber)
        Field(note, "Level, row or number") { note = it }
        val s = shot
        if (s != null) {
            Image(s.image.asImageBitmap(), "Photo of where you parked", Modifier.fillMaxWidth().height(200.dp).clip(RoundedCornerShape(14.dp)), contentScale = ContentScale.Crop)
            Link("Remove photo") { shot = null }
        } else Attach("Add a photo of the sign") { shot = it }
        Say("In a garage the map can't tell which level you're on. A note or a photo of the sign can. Only this phone has it, until you share it.", 15, Quiet)
    }
    Box(Modifier.padding(16.dp)) {
        Big("Save", on = !busy && (here != null || shot != null || note.isNotBlank())) {
            busy = true
            val place = here?.let { Place(it.latitude, it.longitude) }
            val photo = shot?.file
            val words = note
            Model.go { if (act { it.park(place, words, photo) } != null) close(); busy = false }
        }
    }
}
