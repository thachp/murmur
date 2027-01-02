package io.github.thachp.murmur

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.os.Build
import android.os.IBinder
import android.os.PowerManager

/** Keeps Crowdhum running with the screen off. Android insists on showing a notice for it. */
class Stay : Service() {
    private var awake: PowerManager.WakeLock? = null
    override fun onBind(i: Intent?): IBinder? = null
    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        // After a crash there's nothing left to keep running.
        if (!Model.running) { stopSelf(); return START_NOT_STICKY }
        channels(this)
        // Stopping can't be undone when nothing is kept, so then it takes a second tap.
        val ask = i?.action == STOP && Model.forgets
        if (i?.action == STOP && !ask || i?.action == FORGET) { Model.stop(); return START_NOT_STICKY }
        val n = Notification.Builder(this, ON).setSmallIcon(R.drawable.bird).setContentIntent(open(this)).setOngoing(true).apply {
            if (ask) {
                setContentTitle("Stop and forget everything?").setStyle(Notification.BigTextStyle().bigText("In high-risk mode without a lock, your people and messages are gone once Crowdhum stops."))
                addAction(button("Stop and forget", FORGET)); addAction(button("Keep it on", KEEP, false))
            } else { setContentTitle("Crowdhum is on"); addAction(button("Stop", STOP, !Model.forgets)) }
        }.build()
        try { if (Build.VERSION.SDK_INT >= 29) startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE) else startForeground(1, n) } catch (e: Exception) { stopSelf(); return START_NOT_STICKY }
        // Links to others die within seconds if the processor sleeps.
        if (awake == null) awake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "murmur:near").apply { acquire() }
        return START_NOT_STICKY
    }
    /** `ends`: not from a locked phone, as a tap in a pocket would silence every warning. Android then closes the
     *  list of notices first, so a button that only asks goes without, or nobody would see the question. */
    private fun button(name: String, what: String, ends: Boolean = true) = Notification.Action.Builder(null as Icon?, name, PendingIntent.getService(this, 0, Intent(this, Stay::class.java).setAction(what), PendingIntent.FLAG_IMMUTABLE))
        .apply { if (Build.VERSION.SDK_INT >= 31) setAuthenticationRequired(ends) }.build()
    override fun onDestroy() { awake?.release(); super.onDestroy() }

    companion object {
        private const val ON = "on"
        private const val STOP = "stop"
        private const val FORGET = "forget"
        private const val KEEP = "keep"
        const val NEWS = "news"
        const val MESSAGES = "messages"
        fun start(c: Context) = runCatching { c.startForegroundService(Intent(c, Stay::class.java)) }
        fun open(c: Context, chat: Boolean = false): PendingIntent = PendingIntent.getActivity(c, if (chat) 1 else 0, Intent(c, Main::class.java).putExtra("chat", chat), PendingIntent.FLAG_IMMUTABLE)
        fun channels(c: Context) {
            val m = c.getSystemService(NotificationManager::class.java)
            m.createNotificationChannel(NotificationChannel(ON, "Running", NotificationManager.IMPORTANCE_LOW))
            // We do the buzzing ourselves, so danger feels different.
            m.createNotificationChannel(NotificationChannel(NEWS, "Something new", NotificationManager.IMPORTANCE_HIGH).apply { enableVibration(false); setSound(null, null) })
            m.createNotificationChannel(NotificationChannel(MESSAGES, "Messages", NotificationManager.IMPORTANCE_HIGH).apply { enableVibration(true); vibrationPattern = longArrayOf(0, 90); setSound(null, null) })
        }
    }
}
