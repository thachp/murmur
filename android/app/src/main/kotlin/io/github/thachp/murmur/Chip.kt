package io.github.thachp.murmur

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.*
import android.bluetooth.le.*
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.ParcelUuid
import uniffi.murmur_phone.Air
import uniffi.murmur_phone.Antenna
import uniffi.murmur_phone.Call
import java.util.UUID
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlin.random.Random

/** Signals from a phone within a step or so are stronger than this. */
private const val CLOSE = -65

/** What Bluetooth needs on this version of Android. */
val bluetoothPermissions: List<String> =
    if (Build.VERSION.SDK_INT >= 31) listOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_ADVERTISE, Manifest.permission.BLUETOOTH_CONNECT)
    else listOf(Manifest.permission.ACCESS_FINE_LOCATION)

fun Context.may(p: String) = checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED

/** The Bluetooth chip: being found, finding others, and carrying chunks. What they mean is decided in the core. */
@SuppressLint("MissingPermission")
class Chip(private val app: Context) : Antenna {
    private val bluetooth = app.getSystemService(BluetoothManager::class.java)
    // Everything that starts or stops something happens on this one thread.
    private val hand = Handler(HandlerThread("bluetooth").apply { start() }.looper)
    private val wifi = app.getSystemService(WifiManager::class.java)?.createMulticastLock("murmur")?.apply { setReferenceCounted(false) }

    // Read on Bluetooth's own threads too, and replaced when we move to another crowd.
    @Volatile private lateinit var air: Air
    @Volatile private lateinit var service: UUID
    @Volatile private lateinit var inbox: UUID
    @Volatile private lateinit var outbox: UUID
    @Volatile private var wanted = false
    @Volatile private var running = false
    private var server: BluetoothGattServer? = null
    private var scanning = 0
    private var scanSince = 0L
    /** Another phone is being held next to this one, since then. */
    @Volatile private var nearSince = 0L

    /** Devices we're talking to, or leaving alone until then. */
    private val until = ConcurrentHashMap<String, Long>()
    private val calls = Semaphore(5)
    // Phones handle one connection attempt at a time badly enough.
    private val connecting = Semaphore(1)

    override fun ready(air: Air) {
        name(air)
        val f = IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED)
        val heard = object : BroadcastReceiver() { override fun onReceive(c: Context, i: Intent) { hand.post(::settle) } }
        if (Build.VERSION.SDK_INT >= 33) app.registerReceiver(heard, f, Context.RECEIVER_NOT_EXPORTED) else app.registerReceiver(heard, f)
        hand.post(::watch)
    }
    private fun name(air: Air) {
        this.air = air
        val n = air.names()
        service = UUID.fromString(n.service); inbox = UUID.fromString(n.inbox); outbox = UUID.fromString(n.outbox)
    }
    /** Stop under the old names, start under the new. */
    override fun moved(air: Air) {
        hand.post {
            if (running) { running = false; end() }
            name(air)
            settle()
        }
    }
    override fun power(on: Boolean) { wanted = on; hand.post(::settle) }
    override fun near(on: Boolean) {
        hand.post {
            nearSince = if (on) System.currentTimeMillis() else 0L
            // Those we were leaving alone for a while could be the one.
            if (on) until.entries.removeAll { it.value != Long.MAX_VALUE }
            if (running) runCatching { look() }
        }
    }
    override fun wifi() = true
    /** After a permission was given, for example. */
    fun check() { if (::air.isInitialized) hand.post(::settle) }

    /** Make things as they should be. */
    private fun settle() {
        if (wanted) wifi?.acquire() else if (wifi?.isHeld == true) wifi.release()
        val can = wanted && bluetooth?.adapter?.isEnabled == true && bluetoothPermissions.all(app::may)
        if (can == running) return
        running = can
        try { if (can) begin() else end() } catch (e: Exception) { Model.later { say("Bluetooth had a problem: ${e.message}") } }
    }
    private fun begin() {
        until.clear()
        beFound()
        look()
    }
    private fun end() {
        val a = bluetooth?.adapter
        runCatching { a?.bluetoothLeAdvertiser?.stopAdvertising(shown) }
        runCatching { a?.bluetoothLeScanner?.stopScan(seen) }
        scanning = 0
        runCatching { server?.close() }
        server = null
    }
    /** Android stops very long searches, and searching hard is only worth the battery while alone. */
    private fun watch() {
        hand.postDelayed(::watch, 15_000)
        if (!running) return
        val now = System.currentTimeMillis()
        until.entries.removeAll { it.value < now }
        val mode = mode()
        if (mode != scanning || now - scanSince > 600_000) runCatching { look() }
    }

    // --- Being found, and being called.

    private fun beFound() {
        val s = bluetooth.openGattServer(app, called) ?: return Model.later { say("Others can't find this phone by Bluetooth. It can still find them.") }
        server = s
        s.addService(BluetoothGattService(service, BluetoothGattService.SERVICE_TYPE_PRIMARY).apply {
            addCharacteristic(BluetoothGattCharacteristic(inbox, BluetoothGattCharacteristic.PROPERTY_WRITE, BluetoothGattCharacteristic.PERMISSION_WRITE))
            addCharacteristic(BluetoothGattCharacteristic(outbox, BluetoothGattCharacteristic.PROPERTY_READ, BluetoothGattCharacteristic.PERMISSION_READ))
        })
    }
    private val shown = object : AdvertiseCallback() {
        override fun onStartFailure(code: Int) { if (code != ADVERTISE_FAILED_ALREADY_STARTED) Model.later { say("Others can't find this phone by Bluetooth (reason $code). It can still find them.") } }
    }
    private val called = object : BluetoothGattServerCallback() {
        /** Long answers are fetched in parts, which must all be of the same answer. */
        private val last = ConcurrentHashMap<String, ByteArray>()
        // Only once callers would find something there.
        override fun onServiceAdded(status: Int, s: BluetoothGattService) {
            hand.post {
                if (running) bluetooth.adapter.bluetoothLeAdvertiser?.startAdvertising(
                    AdvertiseSettings.Builder().setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_BALANCED).setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_HIGH).setConnectable(true).setTimeout(0).build(),
                    // Never the phone's name.
                    AdvertiseData.Builder().setIncludeDeviceName(false).addServiceUuid(ParcelUuid(service)).build(), shown)
            }
        }
        override fun onConnectionStateChange(d: BluetoothDevice, status: Int, state: Int) { if (state == BluetoothProfile.STATE_DISCONNECTED) last.remove(d.address) }
        override fun onCharacteristicWriteRequest(d: BluetoothDevice, id: Int, c: BluetoothGattCharacteristic, prepared: Boolean, answer: Boolean, offset: Int, value: ByteArray) {
            if (prepared || offset != 0 || c.uuid != inbox) { if (answer) server?.sendResponse(d, id, BluetoothGatt.GATT_REQUEST_NOT_SUPPORTED, offset, null); return }
            // First pass it on: the next thing they do is read the answer.
            if (running) air.written(d.address, value)
            if (answer) server?.sendResponse(d, id, BluetoothGatt.GATT_SUCCESS, 0, null)
        }
        override fun onCharacteristicReadRequest(d: BluetoothDevice, id: Int, offset: Int, c: BluetoothGattCharacteristic) {
            if (c.uuid != outbox || !running) { server?.sendResponse(d, id, BluetoothGatt.GATT_FAILURE, offset, null); return }
            val all = if (offset == 0) air.read(d.address).also { last[d.address] = it } else last[d.address] ?: ByteArray(0)
            server?.sendResponse(d, id, BluetoothGatt.GATT_SUCCESS, offset, if (offset >= all.size) ByteArray(0) else all.copyOfRange(offset, all.size))
        }
    }

    // --- Finding others, and calling them.

    private fun mode() = if (air.alone() || nearSince != 0L) ScanSettings.SCAN_MODE_LOW_LATENCY else ScanSettings.SCAN_MODE_LOW_POWER
    private fun look() {
        val s = bluetooth.adapter.bluetoothLeScanner ?: return
        if (scanning != 0) s.stopScan(seen)
        scanning = mode()
        scanSince = System.currentTimeMillis()
        s.startScan(listOf(ScanFilter.Builder().setServiceUuid(ParcelUuid(service)).build()), ScanSettings.Builder().setScanMode(scanning).build(), seen)
    }
    private val seen = object : ScanCallback() {
        override fun onScanResult(type: Int, r: ScanResult) {
            val who = r.device.address
            // First only those close by. Anyone, if that finds nobody.
            if (nearSince != 0L && r.rssi < CLOSE && System.currentTimeMillis() - nearSince < 6_000) return
            if (!running || (until[who] ?: 0) > System.currentTimeMillis() || !calls.tryAcquire()) return
            until[who] = Long.MAX_VALUE
            thread(name = "call") {
                val rest = try { Talk(r.device).run() } catch (e: Exception) { 20 } finally { calls.release() }
                until[who] = System.currentTimeMillis() + rest * 1000L
            }
        }
        override fun onScanFailed(code: Int) { scanning = 0; if (code != SCAN_FAILED_ALREADY_STARTED) Model.later { say("Can't look for others by Bluetooth (reason $code).") } }
    }

    /** One call to another device. */
    private inner class Talk(private val device: BluetoothDevice) : BluetoothGattCallback(), Call {
        /** Android answers later, on another thread. One question at a time. */
        private val answers = ArrayBlockingQueue<Result<ByteArray>>(16)
        /** Apart, so one that comes late isn't taken for the answer to something else. */
        private val strengths = ArrayBlockingQueue<Short>(4)
        @Volatile private var dead = false
        private lateinit var gatt: BluetoothGatt
        private lateinit var inn: BluetoothGattCharacteristic
        private lateinit var out: BluetoothGattCharacteristic
        private var room = 20

        /** Seconds to leave them alone. */
        fun run(): Int {
            if (!connecting.tryAcquire(30, TimeUnit.SECONDS)) return 5
            var ok = false
            try { ok = connect() } finally { connecting.release() }
            try { return if (ok && running) air.called(this, room.toUInt()).toInt() else Random.nextInt(5, 20) } finally { if (::gatt.isInitialized) { runCatching { gatt.disconnect() }; Thread.sleep(200); runCatching { gatt.close() } } }
        }
        private fun connect(): Boolean {
            gatt = device.connectGatt(app, false, this, BluetoothDevice.TRANSPORT_LE) ?: return false
            answer(20) ?: return false
            // Bigger chunks, if they can. Without it, twenty bytes at a time.
            if (gatt.requestMtu(247)) answer(5)?.let { room = (it[0].toInt() and 255 shl 8 or (it[1].toInt() and 255)) - 3 }
            if (dead || !gatt.discoverServices() || answer(15) == null) return false
            val s = gatt.getService(service) ?: return false
            inn = s.getCharacteristic(inbox) ?: return false
            out = s.getCharacteristic(outbox) ?: return false
            return true
        }
        private fun answer(seconds: Long): ByteArray? = answers.poll(seconds, TimeUnit.SECONDS)?.getOrNull()
        private fun put(ok: Boolean, value: ByteArray = ByteArray(0)) { answers.offer(if (ok) Result.success(value) else Result.failure(Exception())) }

        @Suppress("DEPRECATION")
        override fun write(chunk: ByteArray): Boolean {
            if (dead || !running) return false
            val started = if (Build.VERSION.SDK_INT >= 33) gatt.writeCharacteristic(inn, chunk, BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT) == BluetoothStatusCodes.SUCCESS
            else { inn.writeType = BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT; inn.value = chunk; gatt.writeCharacteristic(inn) }
            return started && answer(8) != null
        }
        override fun read(): ByteArray? = if (dead || !running || !gatt.readCharacteristic(out)) null else answer(8)

        override fun strength(): Short? {
            strengths.clear()
            if (dead || !running || !gatt.readRemoteRssi()) return null
            return strengths.poll(2, TimeUnit.SECONDS)
        }
        override fun onReadRemoteRssi(g: BluetoothGatt, rssi: Int, status: Int) { if (status == BluetoothGatt.GATT_SUCCESS) strengths.offer(rssi.coerceIn(-127, 0).toShort()) }

        override fun onConnectionStateChange(g: BluetoothGatt, status: Int, state: Int) {
            if (state == BluetoothProfile.STATE_CONNECTED && status == BluetoothGatt.GATT_SUCCESS) put(true)
            else if (state == BluetoothProfile.STATE_DISCONNECTED || status != BluetoothGatt.GATT_SUCCESS) { dead = true; put(false) }
        }
        override fun onMtuChanged(g: BluetoothGatt, mtu: Int, status: Int) = put(status == BluetoothGatt.GATT_SUCCESS, byteArrayOf((mtu shr 8).toByte(), mtu.toByte()))
        override fun onServicesDiscovered(g: BluetoothGatt, status: Int) = put(status == BluetoothGatt.GATT_SUCCESS)
        override fun onCharacteristicWrite(g: BluetoothGatt, c: BluetoothGattCharacteristic, status: Int) = put(status == BluetoothGatt.GATT_SUCCESS)
        override fun onCharacteristicRead(g: BluetoothGatt, c: BluetoothGattCharacteristic, value: ByteArray, status: Int) = put(status == BluetoothGatt.GATT_SUCCESS, value)
        @Deprecated("Before Android 13") @Suppress("DEPRECATION")
        override fun onCharacteristicRead(g: BluetoothGatt, c: BluetoothGattCharacteristic, status: Int) { if (Build.VERSION.SDK_INT < 33) put(status == BluetoothGatt.GATT_SUCCESS, c.value ?: ByteArray(0)) }
    }
}
