import 'package:flutter/services.dart';
import 'package:netnodus_mobile/network/protocol.dart';
import 'package:netnodus_mobile/network/signaling_client.dart';

/// Native device bridge: hardware ID, SharedPreferences, real GPS, real battery %, 0.1s beep, openUrl.
class LocationReporter {
  static const MethodChannel _channel = MethodChannel('netnodus/device');
  final SignalingClient _client;

  LocationReporter(this._client);

  Future<String?> getHardwareId() async {
    try {
      return await _channel.invokeMethod<String>('getHardwareId');
    } catch (_) {
      return null;
    }
  }

  Future<Map<String, String>> loadPrefs() async {
    try {
      final raw = await _channel.invokeMapMethod<String, dynamic>('getPrefs');
      if (raw == null) return const {};
      return raw.map((k, v) => MapEntry(k, (v ?? '').toString()));
    } catch (_) {
      return const {};
    }
  }

  Future<void> savePref(String key, String value) async {
    try {
      await _channel.invokeMethod<bool>('savePref', {'key': key, 'value': value});
    } catch (_) {}
  }

  Future<void> openUrl(String url) async {
    try {
      await _channel.invokeMethod<bool>('openUrl', {'url': url});
    } catch (_) {}
  }

  /// Reads real Android GPS coordinates + real battery % and sends them to the server.
  Future<void> reportCurrentDeviceState() async {
    if (!_client.isConnected) return;
    try {
      final loc = await _channel.invokeMapMethod<String, dynamic>('getLocation');
      if (loc == null) return;
      final lat = (loc['lat'] as num?)?.toDouble();
      final lng = (loc['lng'] as num?)?.toDouble();
      final accuracy = (loc['accuracy'] as num?)?.toDouble() ?? 15.0;
      if (lat == null || lng == null) return;

      final battery =
          await _channel.invokeMethod<int>('getBatteryLevel') ?? 0;

      if (!_client.isConnected) return;
      _client.send(
        Envelope(
          type: MsgType.locationUpdate,
          payload: {
            'lat': lat,
            'lng': lng,
            'accuracy': accuracy,
            'battery': battery,
          },
        ),
      );
    } catch (_) {}
  }

  /// Plays a crisp short acoustic beep (default 500ms / 0.5s) on the phone.
  Future<void> playBeep({int durationMs = 500}) async {
    try {
      await _channel.invokeMethod<bool>('playBeep', {'duration_ms': durationMs});
    } catch (_) {}
  }

  /// Flashes the rear camera torch (default 500ms / 0.5s) on the phone.
  Future<void> flashTorch({int durationMs = 500}) async {
    try {
      await _channel.invokeMethod<bool>('flashTorch', {'duration_ms': durationMs});
    } catch (_) {}
  }

  Future<String> getAppVersion() async {
    try {
      final ver = await _channel.invokeMethod<String>('getAppVersion');
      if (ver != null && ver.trim().isNotEmpty) return ver.trim();
    } catch (_) {}
    return '0.2.0';
  }

  Future<bool> downloadAndInstallApk(String url) async {
    try {
      final ok = await _channel.invokeMethod<bool>('downloadAndInstallApk', {'url': url});
      return ok == true;
    } catch (_) {
      return false;
    }
  }

  void setUpdateProgressListener(void Function(int pct)? onProgress) {
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'onUpdateProgress' && call.arguments is num) {
        onProgress?.call((call.arguments as num).toInt().clamp(0, 100));
      }
      return null;
    });
  }
}
