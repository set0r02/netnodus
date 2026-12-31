package com.netnodus.netnodus_mobile

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.location.Location
import android.location.LocationManager
import android.media.AudioManager
import android.media.ToneGenerator
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.provider.Settings
import androidx.core.content.ContextCompat
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONObject
import java.security.MessageDigest
import java.util.concurrent.TimeUnit

class NetNodusBackgroundService : Service() {
    companion object {
        const val ACTION_UI_ATTACHED = "com.netnodus.ACTION_UI_ATTACHED"
        const val ACTION_UI_DETACHED = "com.netnodus.ACTION_UI_DETACHED"
        private const val PREFS_NAME = "netnodus_prefs"
        private const val CHANNEL_ID = "netnodus_bg_channel"
        private const val NOTIF_ID = 8080
        private const val DEFAULT_SERVER_URL = "wss://netnodus.duckdns.org/ws"

        @Volatile
        private var instance: NetNodusBackgroundService? = null

        @Volatile
        private var desiredUiActive: Boolean = false

        fun setUiActive(active: Boolean) {
            desiredUiActive = active
            instance?.applyUiState(active)
        }
    }

    private val handler = Handler(Looper.getMainLooper())
    private val httpClient = OkHttpClient.Builder()
        .pingInterval(20, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .build()

    @Volatile
    private var uiActive = false
    private var ws: WebSocket? = null

    private val telemetryRunnable = object : Runnable {
        override fun run() {
            if (!uiActive && ws != null) {
                sendTelemetry()
                handler.postDelayed(this, 30_000L)
            }
        }
    }

    private val reconnectRunnable = Runnable {
        if (!uiActive && ws == null) {
            connectBackgroundSocket()
        }
    }

    override fun onCreate() {
        super.onCreate()
        instance = this
        createNotificationChannel()
        startForegroundCompat()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        instance = this
        startForegroundCompat()
        when (intent?.action) {
            ACTION_UI_ATTACHED -> applyUiState(true)
            ACTION_UI_DETACHED -> applyUiState(false)
            null -> applyUiState(desiredUiActive)
        }
        return START_STICKY
    }

    private fun applyUiState(active: Boolean) {
        handler.post {
            uiActive = active
            if (active) {
                stopBackgroundSocket()
            } else if (ws == null) {
                connectBackgroundSocket()
            }
        }
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        super.onTaskRemoved(rootIntent)
        desiredUiActive = false
        applyUiState(false)
    }

    override fun onDestroy() {
        if (instance === this) instance = null
        stopBackgroundSocket()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun startForegroundCompat() {
        val notif = buildNotification()
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val type = if (hasLocationPermission()) {
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION or ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
                } else {
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
                }
                startForeground(NOTIF_ID, notif, type)
            } else {
                startForeground(NOTIF_ID, notif)
            }
        } catch (_: Exception) {
            try { startForeground(NOTIF_ID, notif) } catch (_: Exception) {}
        }
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val mgr = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
            val channel = NotificationChannel(
                CHANNEL_ID,
                "NetNodus — фоновая работа",
                NotificationManager.IMPORTANCE_LOW
            ).apply {
                description = "Поддерживает телефон в сети для сигнала и вспышки"
                setShowBadge(false)
            }
            mgr.createNotificationChannel(channel)
        }
    }

    private fun buildNotification(): Notification {
        val launchIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val piFlags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        } else {
            PendingIntent.FLAG_UPDATE_CURRENT
        }
        val pending = PendingIntent.getActivity(this, 0, launchIntent, piFlags)

        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }

        return builder
            .setContentTitle("NetNodus активен")
            .setContentText("Устройство в сети • сигнал и вспышка готовы")
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentIntent(pending)
            .setOngoing(true)
            .build()
    }

    private fun connectBackgroundSocket() {
        if (uiActive) return
        handler.removeCallbacks(reconnectRunnable)
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val savedUrl = prefs.getString("server_url", null).orEmpty()
        val url = if (savedUrl.isNotBlank() && !savedUrl.contains("192.168.") && !savedUrl.contains("127.0.0.1")) {
            savedUrl
        } else {
            DEFAULT_SERVER_URL
        }
        val savedId = prefs.getString("device_id", null).orEmpty()
        val savedSecret = prefs.getString("device_secret", null).orEmpty()
        val hwId = getStableHardwareId()

        val req = try {
            Request.Builder().url(url).build()
        } catch (_: Exception) {
            scheduleReconnect()
            return
        }

        ws = httpClient.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                val payload = JSONObject().apply {
                    put("device_name", "NetNodus Phone")
                    put("platform", "android")
                    put("hardware_id", hwId)
                    if (savedId.isNotBlank()) put("device_id", savedId)
                    if (savedSecret.isNotBlank()) put("device_secret", savedSecret)
                }
                val env = JSONObject().apply {
                    put("type", "register")
                    put("payload", payload)
                }
                webSocket.send(env.toString())
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                try {
                    val obj = JSONObject(text)
                    val type = obj.optString("type")
                    val payload = obj.optJSONObject("payload")
                    when (type) {
                        "registered" -> {
                            val id = payload?.optString("device_id").orEmpty()
                            val sec = payload?.optString("device_secret").orEmpty()
                            val ed = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
                            if (id.isNotBlank()) ed.putString("device_id", id)
                            if (sec.isNotBlank()) ed.putString("device_secret", sec)
                            ed.apply()
                            handler.removeCallbacks(telemetryRunnable)
                            handler.post(telemetryRunnable)
                        }
                        "ring_phone" -> {
                            val ms = (payload?.optInt("duration_ms", 500) ?: 500).coerceIn(50, 3000)
                            handler.post { playAcousticBeep(ms) }
                        }
                        "flash_phone" -> {
                            val ms = (payload?.optInt("duration_ms", 500) ?: 500).coerceIn(100, 3000)
                            handler.post { flashCameraTorch(ms) }
                        }
                    }
                } catch (_: Exception) {}
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                if (ws == webSocket) ws = null
                handler.removeCallbacks(telemetryRunnable)
                if (!uiActive) scheduleReconnect()
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                if (ws == webSocket) ws = null
                handler.removeCallbacks(telemetryRunnable)
                if (!uiActive) scheduleReconnect()
            }
        })
    }

    private fun stopBackgroundSocket() {
        handler.removeCallbacks(telemetryRunnable)
        handler.removeCallbacks(reconnectRunnable)
        try { ws?.close(1000, "ui_attached") } catch (_: Exception) {}
        ws = null
    }

    private fun scheduleReconnect() {
        handler.removeCallbacks(reconnectRunnable)
        handler.postDelayed(reconnectRunnable, 5_000L)
    }

    private fun sendTelemetry() {
        val socket = ws ?: return
        val loc = readBestLastLocation() ?: return
        val bm = getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
        val bat = bm?.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY) ?: 0

        val payload = JSONObject().apply {
            put("lat", loc.latitude)
            put("lng", loc.longitude)
            put("accuracy", loc.accuracy.toDouble())
            put("battery", bat)
        }
        val env = JSONObject().apply {
            put("type", "location_update")
            put("payload", payload)
        }
        socket.send(env.toString())
    }

    private fun hasLocationPermission(): Boolean {
        val fine = ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
        val coarse = ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED
        return fine || coarse
    }

    @Suppress("MissingPermission")
    private fun readBestLastLocation(): Location? {
        if (!hasLocationPermission()) return null
        val lm = getSystemService(Context.LOCATION_SERVICE) as? LocationManager ?: return null
        var best: Location? = null
        for (p in lm.getProviders(true)) {
            val loc = try { lm.getLastKnownLocation(p) } catch (_: Exception) { null } ?: continue
            if (best == null || loc.time > best.time) best = loc
        }
        return best
    }

    private fun getStableHardwareId(): String {
        val androidId = Settings.Secure.getString(contentResolver, Settings.Secure.ANDROID_ID) ?: "unknown-android"
        val digest = MessageDigest.getInstance("SHA-256").digest("nodus-device-android:$androidId".toByteArray())
        return digest.joinToString("") { "%02x".format(it) }
    }

    private fun playAcousticBeep(durationMs: Int) {
        try {
            val tone = ToneGenerator(AudioManager.STREAM_ALARM, 100)
            tone.startTone(ToneGenerator.TONE_CDMA_ALERT_CALL_GUARD, durationMs)
            handler.postDelayed({
                try {
                    tone.stopTone()
                    tone.release()
                } catch (_: Exception) {}
            }, (durationMs + 150).toLong())
        } catch (_: Exception) {}
    }

    private fun flashCameraTorch(durationMs: Int) {
        try {
            val cm = getSystemService(Context.CAMERA_SERVICE) as? CameraManager ?: return
            val camId = cm.cameraIdList.firstOrNull { id ->
                val chars = cm.getCameraCharacteristics(id)
                chars.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true &&
                    chars.get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_BACK
            } ?: return
            cm.setTorchMode(camId, true)
            handler.postDelayed({
                try { cm.setTorchMode(camId, false) } catch (_: Exception) {}
            }, durationMs.toLong())
        } catch (_: Exception) {}
    }
}
