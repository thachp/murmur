package io.github.thachp.murmur

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Shader
import android.graphics.Typeface
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.BrokenImage
import androidx.compose.material.icons.filled.LocationOn
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.murmur_phone.Pin
import uniffi.murmur_phone.maxPinPhoto
import uniffi.murmur_phone.squareAt

val Lilac = Color(0xFFC7A6FF)

/** What people point out on the map. Strangers can, so it goes with the public chat. */
val Model.social get() = publicOn && !highRisk
val Model.pins: List<Pin> get() = if (social) now.pins else listOf()

/** Photos on pins, once they're here. */
object PinShots {
    val all = mutableStateMapOf<String, Bitmap>()
    /** Those still on the map get their photo, and the others lose it. */
    suspend fun fill(pins: List<Pin>) {
        all.keys.toList().forEach { id -> if (pins.none { it.id == id }) all.remove(id) }
        for (p in pins) {
            val f = p.photo ?: continue
            if (f.have != f.of || p.id in all) continue
            val b = Model.pinPhoto(p.id) ?: continue
            withContext(Dispatchers.Default) { BitmapFactory.decodeByteArray(b, 0, b.size) }?.let { all[p.id] = it }
        }
    }
}

/** Something nice at a place, and who pointed it out. */
@Composable
fun PinCard(p: Pin) {
    var large by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(16.dp)
    val image = PinShots.all[p.id]
    Row(Modifier.fillMaxWidth().clip(shape).background(Panel).border(1.dp, Lilac.copy(alpha = 0.5f), shape).padding(14.dp), Arrangement.spacedBy(12.dp)) {
        val f = p.photo
        if (f == null) Box(Modifier.size(46.dp).background(Lilac.copy(alpha = 0.16f), CircleShape), Alignment.Center) { Icon(Icons.Filled.Star, null, Modifier.size(24.dp), Lilac) }
        else if (image != null) Image(image.asImageBitmap(), "Photo, open it", Modifier.size(84.dp).clip(RoundedCornerShape(12.dp)).clickable(role = Role.Button) { large = true }, contentScale = ContentScale.Crop)
        else Column(Modifier.size(84.dp).background(Raised, RoundedCornerShape(12.dp)), Arrangement.spacedBy(6.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
            if (f.lost) { Icon(Icons.Filled.BrokenImage, null, Modifier.size(24.dp), Quiet); Say("Didn't arrive", 12, Quiet) }
            else { LinearProgressIndicator({ f.have.toFloat() / maxOf(1f, f.of.toFloat()) }, Modifier.width(52.dp), color = Lilac); Say("Arriving", 12, Quiet) }
        }
        Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
            if (p.text.isNotEmpty()) Say(p.text, 17, bold = true)
            Say(Where.away(p.square)?.words?.let { if (it == "here") "Right here" else it } ?: "Place unknown", 15, bold = true)
            Say("${if (p.mine) "Shared by you" else p.from}, ${ago(p.at)}", 15, Quiet)
            if (f != null && f.sending > 0u) Say("Sending. Keep Crowdhum open for a moment.", 13, Quiet)
        }
        Box {
            Box(Modifier.size(44.dp).clip(CircleShape).clickable(role = Role.Button) { more = true }.semantics { contentDescription = "More about this" }, Alignment.Center) { Icon(Icons.Filled.MoreHoriz, null, tint = Quiet) }
            DropdownMenu(more, { more = false }, containerColor = Raised) {
                fun hide(all: Boolean) { more = false; Model.go { act { it.hidePin(p.id, all) } } }
                DropdownMenuItem({ Say("Hide this", 16, bold = true) }, { hide(false) })
                if (!p.mine) DropdownMenuItem({ Say("Hide everything from ${p.from}", 16, Coral, bold = true) }, { hide(true) })
            }
        }
    }
    if (large && image != null) Large(image) { large = false }
}

/** Point something out on the map, for everyone nearby. */
@Composable
fun Share(first: Spot, close: () -> Unit) = Over("Share something", close) {
    var spot by remember { mutableStateOf(first) }
    var text by remember { mutableStateOf("") }
    var shot by remember { mutableStateOf<Shot?>(null) }
    var busy by remember { mutableStateOf(false) }
    // The square stays where it is when we walk on. "Where you are" comes along.
    Walked { now, was -> if (spot != Spot()) spot = spot.from(now, was) }
    val here = Model.here
    Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(14.dp)) {
        GoesTo()
        Row(verticalAlignment = Alignment.CenterVertically) { Icon(Icons.Filled.LocationOn, null, Modifier.size(22.dp), Paper); Say(if (spot == Spot()) "Where you are" else words(spot) + " of you", 17, bold = true, modifier = Modifier.padding(start = 6.dp)) }
        val s = shot
        if (s != null) {
            Image(s.image.asImageBitmap(), "Photo to share", Modifier.fillMaxWidth().height(220.dp).clip(RoundedCornerShape(14.dp)), contentScale = ContentScale.Crop)
            Link("Remove photo") { shot = null }
        } else Attach("Add a photo", maxPinPhoto().toInt()) { shot = it }
        Field(text, "Like: Best peaches, $4", one = false) { text = it }
        Say("Anyone nearby can see this for up to 3 hours, strangers too. You can't take it back. Your name isn't on it, but a photo can show who you are and where you were.", 15, Quiet)
    }
    Box(Modifier.padding(16.dp)) {
        Big("Share with everyone nearby", on = !busy && here != null && (shot != null || text.isNotBlank())) {
            val at = here?.let { squareAt(it.latitude, it.longitude, spot.east, spot.north) } ?: return@Big
            val words = text.trim()
            val photo = shot?.file
            busy = true
            Model.go { if (act { it.pin(words, at, photo) } != null) close(); busy = false }
        }
    }
}

/** How a pin looks on the map: round, so nobody takes it for a warning. `more`: how many others are in the same place. `d`: dots in one dp. */
fun pinImage(photo: Bitmap?, more: Int, d: Float): Bitmap {
    val side = 50 * d
    val out = Bitmap.createBitmap((58 * d).toInt(), (58 * d).toInt(), Bitmap.Config.ARGB_8888)
    val c = Canvas(out)
    val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    val mid = 29 * d
    fun disc(x: Float, y: Float, r: Float, color: Color) { p.shader = null; p.color = color.toArgb(); c.drawCircle(x, y, r, p) }
    fun write(t: String, size: Float, x: Float, y: Float) {
        p.shader = null; p.color = Ink.toArgb(); p.textSize = size; p.textAlign = Paint.Align.CENTER; p.typeface = Typeface.DEFAULT_BOLD
        c.drawText(t, x, y - (p.ascent() + p.descent()) / 2, p)
    }
    disc(mid, mid, side / 2 + 2 * d, Ink)
    disc(mid, mid, side / 2, Lilac)
    if (photo != null) {
        val r = side / 2 - 3 * d
        val k = maxOf(2 * r / photo.width, 2 * r / photo.height)
        p.color = 0xFF000000.toInt()
        p.shader = BitmapShader(photo, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply { setLocalMatrix(Matrix().apply { setScale(k, k); postTranslate(mid - photo.width * k / 2, mid - photo.height * k / 2) }) }
        c.drawCircle(mid, mid, r, p)
    } else write("\u2605", 26 * d, mid, mid)
    if (more > 0) { disc(47 * d, 11 * d, 11 * d, Ink); disc(47 * d, 11 * d, 9 * d, Lilac); write("${more + 1}", 12 * d, 47 * d, 11 * d) }
    return out
}
