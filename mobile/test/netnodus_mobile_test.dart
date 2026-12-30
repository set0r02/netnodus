import 'package:flutter_test/flutter_test.dart';
import 'package:netnodus_mobile/main.dart';
import 'package:netnodus_mobile/network/protocol.dart';
import 'package:netnodus_mobile/wol/wake_on_lan.dart';

void main() {
  group('Protocol helpers', () {
    test('normalizes and formats 9-digit device IDs', () {
      expect(normalizeDeviceId('482 915-307'), '482915307');
      expect(formatDeviceId('482915307'), '482 915 307');
    });

    test('encodes and decodes JSON envelopes', () {
      const env = Envelope(
        type: MsgType.connectRequest,
        payload: {'target_id': '482915307'},
      );
      final decoded = Envelope.decode(env.encode());
      expect(decoded.type, MsgType.connectRequest);
      expect(decoded.payload?['target_id'], '482915307');
    });
  });

  group('WakeOnLan', () {
    test('builds valid 102-byte Magic Packet', () {
      final pkt = WakeOnLan.buildMagicPacket('AA:BB:CC:11:22:33');
      expect(pkt.length, 102);
      for (var i = 0; i < 6; i++) {
        expect(pkt[i], 0xFF);
      }
      expect(pkt.sublist(6, 12), [0xAA, 0xBB, 0xCC, 0x11, 0x22, 0x33]);
      expect(pkt.sublist(96, 102), [0xAA, 0xBB, 0xCC, 0x11, 0x22, 0x33]);
    });

    test('rejects invalid MAC address', () {
      expect(
        () => WakeOnLan.buildMagicPacket('invalid-mac'),
        throwsFormatException,
      );
    });
  });

  testWidgets('Splash animation transitions smoothly to HomeScreen',
      (WidgetTester tester) async {
    await tester.pumpWidget(
      const NetNodusApp(splashDuration: Duration(milliseconds: 1600)),
    );

    // During splash decode animation, subtitle & neon UI are rendered.
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('REMOTE ACCESS  •  WAKE  •  LOCATE'), findsOneWidget);

    // After splash finishes, HomeScreen appears with PC code input & controls.
    await tester.pump(const Duration(milliseconds: 1400));
    await tester.pumpAndSettle();

    expect(find.text('Подключение к ПК'), findsOneWidget);
    expect(find.text('Подключиться к экрану'), findsOneWidget);
    expect(find.text('Включить ПК (Wake-on-LAN)'), findsOneWidget);
  });
}
