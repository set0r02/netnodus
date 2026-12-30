import 'dart:io';
import 'dart:typed_data';

/// Pure-Dart Wake-on-LAN Magic Packet builder and UDP broadcast sender.
class WakeOnLan {
  /// Parses a MAC address ("AA:BB:CC:DD:EE:FF" or "AA-BB-CC-DD-EE-FF") into 6 bytes.
  static Uint8List parseMac(String mac) {
    final clean = mac.trim().replaceAll('-', ':');
    final parts = clean.split(':');
    if (parts.length != 6) {
      throw FormatException('Invalid MAC address: $mac');
    }
    final bytes = Uint8List(6);
    for (var i = 0; i < 6; i++) {
      if (parts[i].length != 2) {
        throw FormatException('Invalid MAC byte: ${parts[i]}');
      }
      bytes[i] = int.parse(parts[i], radix: 16);
    }
    return bytes;
  }

  /// Builds a standard 102-byte Wake-on-LAN Magic Packet (6x 0xFF + 16x MAC).
  static Uint8List buildMagicPacket(String macAddress) {
    final mac = parseMac(macAddress);
    final packet = Uint8List(102);
    for (var i = 0; i < 6; i++) {
      packet[i] = 0xFF;
    }
    for (var rep = 0; rep < 16; rep++) {
      final offset = 6 + rep * 6;
      for (var j = 0; j < 6; j++) {
        packet[offset + j] = mac[j];
      }
    }
    return packet;
  }

  /// Sends a Wake-on-LAN Magic Packet over UDP broadcast (255.255.255.255:9).
  static Future<void> wake(String macAddress) async {
    final packet = buildMagicPacket(macAddress);
    final socket = await RawDatagramSocket.bind(InternetAddress.anyIPv4, 0);
    try {
      socket.broadcastEnabled = true;
      socket.send(packet, InternetAddress('255.255.255.255'), 9);
    } finally {
      socket.close();
    }
  }
}
