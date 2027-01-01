package io.github.thachp.murmur

import android.text.format.DateUtils
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import uniffi.murmur_phone.Staying

/** Someone asks to stay together, or we may have lost them. Above every screen, as both can't wait. */
@Composable
fun StayBar(who: Staying) {
    val m = Model
    val c = LocalContext.current
    fun answer(yes: Boolean) { m.go { act { it.letStay(who.code, yes) } } }
    Column(Modifier.fillMaxWidth().background(Panel).drawBehind { if (who.agreed) drawRect(Amber, size = Size(4.dp.toPx(), size.height)) }.padding(16.dp), Arrangement.spacedBy(10.dp)) {
        Say(if (who.agreed) "You may have lost ${who.name}" else "${who.name} wants to stay together", 18, Paper, bold = true)
        if (who.agreed) {
            who.last?.let { Say("Last in reach at ${DateUtils.formatDateTime(c, it.toLong() * 1000, DateUtils.FORMAT_SHOW_TIME)}. You'll see it here when they're back.", 15, Quiet) }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Small("Find") { m.go { act { it.find(who.code) } } }; Link("Stop watching") { answer(false) } }
        } else {
            Say("If you say yes, you both get an alert when your phones lose each other. It doesn't show where you are.", 15, Quiet)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Small("Stay together") { answer(true) }; Link("Not now") { answer(false) } }
        }
    }
}
