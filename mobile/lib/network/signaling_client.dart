import 'dart:async';
import 'dart:io';

import 'package:netnodus_mobile/network/protocol.dart';

/// Async WebSocket client speaking the NetNodus v1 protocol.
class SignalingClient {
  WebSocket? _socket;
  final StreamController<Envelope> _messages =
      StreamController<Envelope>.broadcast();
  final StreamController<bool> _connectionState =
      StreamController<bool>.broadcast();
  Timer? _pingTimer;

  Stream<Envelope> get messages => _messages.stream;
  Stream<bool> get connectionState => _connectionState.stream;
  bool get isConnected =>
      _socket != null && _socket!.readyState == WebSocket.open;

  Future<void> connect(String url) async {
    await disconnect();
    final socket = await WebSocket.connect(url).timeout(
      const Duration(seconds: 8),
    );
    _socket = socket;
    _connectionState.add(true);

    socket.listen(
      (dynamic data) {
        if (data is String) {
          try {
            _messages.add(Envelope.decode(data));
          } catch (_) {
            // Ignore malformed frames.
          }
        }
      },
      onDone: () {
        _pingTimer?.cancel();
        _socket = null;
        _connectionState.add(false);
      },
      onError: (_) {
        _pingTimer?.cancel();
        _socket = null;
        _connectionState.add(false);
      },
      cancelOnError: true,
    );

    _pingTimer?.cancel();
    _pingTimer = Timer.periodic(const Duration(seconds: 25), (_) {
      if (isConnected) {
        send(const Envelope(type: MsgType.ping));
      }
    });
  }

  void send(Envelope envelope) {
    final socket = _socket;
    if (socket == null || socket.readyState != WebSocket.open) {
      throw StateError('Not connected to NetNodus server');
    }
    socket.add(envelope.encode());
  }

  Future<void> disconnect() async {
    _pingTimer?.cancel();
    _pingTimer = null;
    final socket = _socket;
    _socket = null;
    if (socket != null) {
      await socket.close();
      _connectionState.add(false);
    }
  }

  Future<void> dispose() async {
    await disconnect();
    await _messages.close();
    await _connectionState.close();
  }
}
