import 'package:flutter/services.dart';
import 'package:netnodus_mobile/network/protocol.dart';
import 'package:netnodus_mobile/network/signaling_client.dart';

/// Native device telemetry & alert bridge (real GPS, real battery %, 0.1s acoustic beep).
class LocationReporter {
  static const MethodChannel _channel = MethodChannel('netnodus/device');
  final SignalingClient _client;

  LocationReporter(this._client);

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
    } catch (_) {
      // Silently ignore on unsupported platforms or during widget tests.
    }
  }

  /// Plays a crisp short acoustic beep (default 100ms / 0.1s) on the phone.
  Future<void> playBeep({int durationMs = 100}) async {
    try {
      await _channel.invokeMethod<bool>('playBeep', {'duration_ms': durationMs});
    } catch (_) {}
  }
}
