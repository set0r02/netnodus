package com.netnodus.netnodus_mobile

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.location.Location
import android.location.LocationManager
import android.media.AudioManager
import android.media.ToneGenerator
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

class MainActivity : FlutterActivity() {
    private val channelName = "netnodus/device"
    private val locationPermCode = 4001
    private val prefsName = "netnodus_prefs"
    private var methodChannel: MethodChannel? = null
    private val mainHandler = Handler(Looper.getMainLooper())

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                ActivityCompat.requestPermissions(this, arrayOf(Manifest.permission.POST_NOTIFICATIONS), 4002)
            }
        }
        NetNodusBackgroundService.setUiActive(true)
        val intent = Intent(this, NetNodusBackgroundService::class.java).apply {
            action = NetNodusBackgroundService.ACTION_UI_ATTACHED
        }
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) startForegroundService(intent) else startService(intent)
        } catch (_: Exception) {}
    }

    override fun onResume() {
        super.onResume()
        NetNodusBackgroundService.setUiActive(true)
    }

    override fun onDestroy() {
        NetNodusBackgroundService.setUiActive(false)
        super.onDestroy()
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)

        val ch = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, channelName)
        methodChannel = ch
        ch.setMethodCallHandler { call, result ->
                when (call.method) {
                    "getHardwareId" -> {
                        val androidId = Settings.Secure.getString(
                            contentResolver,
                            Settings.Secure.ANDROID_ID
                        ) ?: "unknown-android"
                        val digest = MessageDigest.getInstance("SHA-256")
                            .digest("nodus-device-android:$androidId".toByteArray())
                        val hex = digest.joinToString("") { "%02x".format(it) }
                        result.success(hex)
                    }
                    "getAppVersion" -> {
                        val ver = try {
                            packageManager.getPackageInfo(packageName, 0).versionName ?: "0.2.0"
                        } catch (_: Exception) {
                            "0.2.0"
                        }
                        result.success(ver)
                    }
                    "downloadAndInstallApk" -> {
                        val url = call.argument<String>("url")
                        if (url.isNullOrBlank()) {
                            result.success(false)
                        } else {
                            downloadAndInstallApk(url, result)
                        }
                    }
                    "getPrefs" -> {
                        val prefs = getSharedPreferences(prefsName, Context.MODE_PRIVATE)
                        result.success(
                            mapOf(
                                "server_url" to (prefs.getString("server_url", "") ?: ""),
                                "device_id" to (prefs.getString("device_id", "") ?: ""),
                                "device_secret" to (prefs.getString("device_secret", "") ?: ""),
                                "last_target_code" to (prefs.getString("last_target_code", "") ?: "")
                            )
                        )
                    }
                    "savePref" -> {
                        val key = call.argument<String>("key")
                        val value = call.argument<String>("value") ?: ""
                        if (key != null) {
                            getSharedPreferences(prefsName, Context.MODE_PRIVATE)
                                .edit()
                                .putString(key, value)
                                .apply()
                        }
                        result.success(true)
                    }
                    "getBatteryLevel" -> {
                        val bm = getSystemService(Context.BATTERY_SERVICE) as BatteryManager
                        val level = bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
                        result.success(level)
                    }
                    "getLocation" -> {
                        val fine = ContextCompat.checkSelfPermission(
                            this,
                            Manifest.permission.ACCESS_FINE_LOCATION
                        ) == PackageManager.PERMISSION_GRANTED
                        val coarse = ContextCompat.checkSelfPermission(
                            this,
                            Manifest.permission.ACCESS_COARSE_LOCATION
                        ) == PackageManager.PERMISSION_GRANTED

                        if (!fine && !coarse) {
                            ActivityCompat.requestPermissions(
                                this,
                                arrayOf(
                                    Manifest.permission.ACCESS_FINE_LOCATION,
                                    Manifest.permission.ACCESS_COARSE_LOCATION
                                ),
                                locationPermCode
                            )
                            result.success(null)
                            return@setMethodCallHandler
                        }

                        val loc = getBestLastKnownLocation()
                        if (loc != null) {
                            result.success(
                                mapOf(
                                    "lat" to loc.latitude,
                                    "lng" to loc.longitude,
                                    "accuracy" to loc.accuracy.toDouble()
                                )
                            )
                        } else {
                            result.success(null)
                        }
                    }
                    "playBeep" -> {
                        val durationMs = (call.argument<Int>("duration_ms") ?: 500).coerceIn(50, 3000)
                        try {
                            val tg = ToneGenerator(AudioManager.STREAM_ALARM, 100)
                            tg.startTone(ToneGenerator.TONE_CDMA_ALERT_CALL_GUARD, durationMs)
                            mainHandler.postDelayed({
                                try {
                                    tg.stopTone()
                                    tg.release()
                                } catch (_: Exception) {}
                            }, (durationMs + 150).toLong())
                            result.success(true)
                        } catch (e: Exception) {
                            result.success(false)
                        }
                    }
                    "flashTorch" -> {
                        val durationMs = (call.argument<Int>("duration_ms") ?: 500).coerceIn(100, 3000)
                        result.success(flashCameraTorch(durationMs))
                    }
                    "openUrl" -> {
                        val url = call.argument<String>("url")
                        if (url != null) {
                            try {
                                val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
                                startActivity(intent)
                                result.success(true)
                            } catch (e: Exception) {
                                result.success(false)
                            }
                        } else {
                            result.success(false)
                        }
                    }
                    else -> result.notImplemented()
                }
            }
    }

    @Suppress("MissingPermission")
    private fun getBestLastKnownLocation(): Location? {
        val lm = getSystemService(Context.LOCATION_SERVICE) as LocationManager
        val providers = lm.getProviders(true)
        var best: Location? = null
        for (provider in providers) {
            val l = try {
                lm.getLastKnownLocation(provider)
            } catch (_: Exception) {
                null
            } ?: continue
            if (best == null || l.accuracy < best.accuracy || l.time > best.time) {
                best = l
            }
        }
        return best
    }

    private fun flashCameraTorch(durationMs: Int): Boolean {
        return try {
            val cm = getSystemService(Context.CAMERA_SERVICE) as? CameraManager ?: return false
            val camId = cm.cameraIdList.firstOrNull { id ->
                val chars = cm.getCameraCharacteristics(id)
                chars.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true &&
                    chars.get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_BACK
            } ?: return false
            cm.setTorchMode(camId, true)
            mainHandler.postDelayed({
                try { cm.setTorchMode(camId, false) } catch (_: Exception) {}
            }, durationMs.toLong())
            true
        } catch (_: Exception) {
            false
        }
    }

    private fun downloadAndInstallApk(apkUrl: String, result: MethodChannel.Result) {
        Thread {
            try {
                val updatesDir = File(cacheDir, "updates")
                if (!updatesDir.exists()) updatesDir.mkdirs()
                val outFile = File(updatesDir, "NetNodus-update.apk")

                val conn = (URL(apkUrl).openConnection() as HttpURLConnection).apply {
                    connectTimeout = 15_000
                    readTimeout = 60_000
                    instanceFollowRedirects = true
                }
                if (conn.responseCode !in 200..299) {
                    conn.disconnect()
                    mainHandler.post { result.success(false) }
                    return@Thread
                }
                val totalBytes = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                    conn.contentLengthLong
                } else {
                    conn.contentLength.toLong()
                }
                var downloaded = 0L
                var lastPct = -1
                mainHandler.post { methodChannel?.invokeMethod("onUpdateProgress", 0) }
                conn.inputStream.use { input ->
                    FileOutputStream(outFile).use { output ->
                        val buf = ByteArray(16 * 1024)
                        while (true) {
                            val read = input.read(buf)
                            if (read <= 0) break
                            output.write(buf, 0, read)
                            downloaded += read
                            if (totalBytes > 0) {
                                val pct = ((downloaded * 100L) / totalBytes).toInt().coerceIn(0, 100)
                                if (pct != lastPct && (pct == 100 || pct - lastPct >= 2)) {
                                    lastPct = pct
                                    mainHandler.post { methodChannel?.invokeMethod("onUpdateProgress", pct) }
                                }
                            }
                        }
                    }
                }
                conn.disconnect()
                mainHandler.post { methodChannel?.invokeMethod("onUpdateProgress", 100) }

                mainHandler.post {
                    try {
                        val uri = FileProvider.getUriForFile(this, "$packageName.fileprovider", outFile)
                        val installIntent = Intent(Intent.ACTION_VIEW).apply {
                            setDataAndType(uri, "application/vnd.android.package-archive")
                            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                        }
                        startActivity(installIntent)
                        result.success(true)
                    } catch (_: Exception) {
                        result.success(false)
                    }
                }
            } catch (_: Exception) {
                mainHandler.post { result.success(false) }
            }
        }.start()
    }
}
