import 'package:netnodus_mobile/network/protocol.dart';
import 'package:netnodus_mobile/network/signaling_client.dart';

/// Reports the phone's geographic position to the NetNodus server
/// so the PC app can locate this phone and compute distance.
class LocationReporter {
  final SignalingClient _client;

  LocationReporter(this._client);

  void report({
    required double lat,
    required double lng,
    double accuracy = 10.0,
    int battery = 100,
  }) {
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
  }
}
