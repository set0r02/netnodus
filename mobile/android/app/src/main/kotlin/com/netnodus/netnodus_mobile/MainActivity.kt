package com.netnodus.netnodus_mobile

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationManager
import android.media.AudioManager
import android.media.ToneGenerator
import android.os.BatteryManager
import android.os.Handler
import android.os.Looper
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    private val channelName = "netnodus/device"
    private val locationPermCode = 4001

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)

        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, channelName)
            .setMethodCallHandler { call, result ->
                when (call.method) {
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
                        val durationMs = (call.argument<Int>("duration_ms") ?: 100).coerceIn(50, 2000)
                        try {
                            val tg = ToneGenerator(AudioManager.STREAM_ALARM, 100)
                            tg.startTone(ToneGenerator.TONE_CDMA_ALERT_CALL_GUARD, durationMs)
                            Handler(Looper.getMainLooper()).postDelayed({
                                tg.release()
                            }, (durationMs + 150).toLong())
                            result.success(true)
                        } catch (e: Exception) {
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
}
