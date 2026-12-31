import 'dart:convert';

/// Wire message type constants matching docs/protocol.md, Go server, and Rust desktop.
class MsgType {
  static const String register = 'register';
  static const String registered = 'registered';
  static const String ping = 'ping';
  static const String pong = 'pong';
  static const String deviceStatusRequest = 'device_status_request';
  static const String deviceStatus = 'device_status';
  static const String connectRequest = 'connect_request';
  static const String incomingConnection = 'incoming_connection';
  static const String connectResponse = 'connect_response';
  static const String signal = 'signal';
  static const String disconnect = 'disconnect';
  static const String locationUpdate = 'location_update';
  static const String locationRequest = 'location_request';
  static const String locationResponse = 'location_response';
  static const String wolRequest = 'wol_request';
  static const String wolInfo = 'wol_info';
  static const String ringRequest = 'ring_request';
  static const String ringPhone = 'ring_phone';
  static const String flashRequest = 'flash_request';
  static const String flashPhone = 'flash_phone';
  static const String powerRequest = 'power_request';
  static const String error = 'error';
}

/// Strips spaces and dashes from user-entered 9-digit device IDs.
String normalizeDeviceId(String raw) {
  return raw.trim().replaceAll(' ', '').replaceAll('-', '');
}

/// Formats a 9-digit ID as "482 915 307".
String formatDeviceId(String raw) {
  final clean = normalizeDeviceId(raw);
  if (clean.length == 9) {
    return '${clean.substring(0, 3)} ${clean.substring(3, 6)} ${clean.substring(6, 9)}';
  }
  return clean;
}

class Envelope {
  final String type;
  final Map<String, dynamic>? payload;

  const Envelope({required this.type, this.payload});

  String encode() {
    final map = <String, dynamic>{'type': type};
    if (payload != null) {
      map['payload'] = payload;
    }
    return jsonEncode(map);
  }

  factory Envelope.decode(String raw) {
    final map = jsonDecode(raw) as Map<String, dynamic>;
    return Envelope(
      type: map['type'] as String? ?? '',
      payload: map['payload'] is Map<String, dynamic>
          ? map['payload'] as Map<String, dynamic>
          : null,
    );
  }
}

class DeviceStatus {
  final String targetId;
  final bool online;
  final String deviceName;
  final String platform;
  final String macAddress;
  final String lastSeenAt;

  const DeviceStatus({
    required this.targetId,
    required this.online,
    required this.deviceName,
    required this.platform,
    required this.macAddress,
    required this.lastSeenAt,
  });

  factory DeviceStatus.fromJson(Map<String, dynamic> json) {
    return DeviceStatus(
      targetId: json['target_id'] as String? ?? '',
      online: json['online'] as bool? ?? false,
      deviceName: json['device_name'] as String? ?? 'Unknown PC',
      platform: json['platform'] as String? ?? 'windows',
      macAddress: json['mac_address'] as String? ?? '',
      lastSeenAt: json['last_seen_at'] as String? ?? '',
    );
  }
}
