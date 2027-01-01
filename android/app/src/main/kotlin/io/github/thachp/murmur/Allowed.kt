package io.github.thachp.murmur

import android.Manifest
import android.bluetooth.BluetoothManager
import android.content.Context
import android.content.Intent
import android.location.LocationManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect

/** `off`: allowed, but the phone's own switch for it is off, and where that is. */
private class Use(val name: String, val why: String, val icon: ImageVector, val needs: List<String>, val on: Boolean, val off: String? = null, val warn: String? = null)

/** What the phone lets Crowdhum do, for the list at the top of Help. */
@Composable
fun Permissions() {
    val c = LocalContext.current
    // Asked already and still not allowed: the phone won't ask again, so only its settings help.
    var asked by remember { mutableStateOf(setOf<String>()) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { got ->
        Model.checked()
        if (c.may(Manifest.permission.ACCESS_FINE_LOCATION)) Where.watch(c)
        if (got.values.any { !it }) asked = asked + got.keys
    }
    // Back from the phone's settings.
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { Model.checked() }
    val all = remember(Model.permissions) { uses(c) }
    fun open(i: Intent) { runCatching { c.startActivity(i) }.onFailure { Model.say("Open the phone's settings, and look for Crowdhum.") } }
    Column(Modifier.fillMaxWidth().background(Panel, RoundedCornerShape(14.dp)).padding(horizontal = 16.dp)) {
        all.forEachIndexed { i, u ->
            if (i > 0) HorizontalDivider(color = Raised)
            val fine = u.on && u.off == null
            Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                Icon(u.icon, null, Modifier.size(24.dp), Sky)
                Column(Modifier.weight(1f).semantics(true) {}, Arrangement.spacedBy(2.dp)) { Say(u.name, 17, bold = true); Say(u.warn ?: u.why, 15, if (u.warn == null) Quiet else Amber) }
                if (fine) Icon(Icons.Filled.CheckCircle, "On", Modifier.size(28.dp), Mint)
                else Small("Turn on", Sky, OnSky) {
                    val missing = u.needs.filterNot(c::may)
                    when {
                        u.on && u.off != null -> open(Intent(u.off))
                        missing.isEmpty() || missing.any { it in asked } -> open(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", c.packageName, null)))
                        else -> ask.launch(u.needs.toTypedArray())
                    }
                }
            }
        }
    }
}
private fun uses(c: Context): List<Use> {
    val precise = c.may(Manifest.permission.ACCESS_FINE_LOCATION)
    val radio = c.getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled == true
    val finds = c.getSystemService(LocationManager::class.java)?.isLocationEnabled2() == true
    return listOf(
        Use("Bluetooth", "Without it, you can't reach phones around you.", Icons.Filled.Bluetooth, bluetoothPermissions, bluetoothPermissions.all(c::may), if (radio) null else Settings.ACTION_BLUETOOTH_SETTINGS, if (bluetoothPermissions.all(c::may) && !radio) "Bluetooth is off on this phone." else null),
        Use("Location", "For the map, warnings near you, and the arrow.", Icons.Filled.LocationOn, listOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION), precise, if (finds) null else Settings.ACTION_LOCATION_SOURCE_SETTINGS,
            if (precise && !finds) "Location is off on this phone." else if (!precise && c.may(Manifest.permission.ACCESS_COARSE_LOCATION)) "Precise location is off, so the arrow can't point the way." else null),
        Use("Notifications", "Without them, warnings don't show while you're in another app.", Icons.Filled.Notifications, if (Build.VERSION.SDK_INT >= 33) listOf(Manifest.permission.POST_NOTIFICATIONS) else listOf(), NotificationManagerCompat.from(c).areNotificationsEnabled()),
        Use("Microphone", "For voice messages, typing by speaking, and sound in videos.", Icons.Filled.Mic, listOf(Manifest.permission.RECORD_AUDIO), c.may(Manifest.permission.RECORD_AUDIO)),
        Use("Camera", "To scan codes, and take photos and videos.", Icons.Filled.PhotoCamera, listOf(Manifest.permission.CAMERA), c.may(Manifest.permission.CAMERA)))
}
