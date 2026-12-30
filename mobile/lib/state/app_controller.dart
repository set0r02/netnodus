import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:netnodus_mobile/location/location_reporter.dart';
import 'package:netnodus_mobile/network/protocol.dart';
import 'package:netnodus_mobile/network/signaling_client.dart';
import 'package:netnodus_mobile/wol/wake_on_lan.dart';

/// Central application state coordinating server connection, target PC status,
/// Wake-on-LAN, remote desktop frames, input events, and remote power control.
class AppController extends ChangeNotifier {
  final SignalingClient _client = SignalingClient();
  late final LocationReporter _locationReporter;

  StreamSubscription<Envelope>? _msgSub;
  StreamSubscription<bool>? _connSub;
  Timer? _statusPollTimer;
  Timer? _reconnectTimer;
  Timer? _locationTimer;
  bool _hasConnectedOnce = false;

  String serverUrl = 'ws://192.168.1.2:8080/ws';
  bool serverConnected = false;
  bool connectingToServer = false;
  String? ownDeviceId;
  String? ownDeviceSecret;

  String targetCode = '';
  DeviceStatus? targetStatus;
  bool checkingStatus = false;

  String? activeSessionId;
  bool waitingForAccept = false;
  Uint8List? latestFrame;
  int frameWidth = 1920;
  int frameHeight = 1080;
  int framesReceived = 0;

  String? statusBanner;
  String? lastError;

  AppController() {
    _locationReporter = LocationReporter(_client);
    _msgSub = _client.messages.listen(_onEnvelope);
    _connSub = _client.connectionState.listen((connected) {
      serverConnected = connected;
      if (connected) {
        _reconnectTimer?.cancel();
      } else {
        activeSessionId = null;
        waitingForAccept = false;
        latestFrame = null;
        if (_hasConnectedOnce) {
          statusBanner = 'Переподключение к серверу...';
          _scheduleAutoReconnect();
        }
      }
      notifyListeners();
    });
  }

  bool get isInSession => activeSessionId != null;
  bool get isTargetOnline => targetStatus?.online ?? false;

  Future<void> connectToServer(String url) async {
    serverUrl = url.trim();
    connectingToServer = true;
    lastError = null;
    statusBanner = 'Подключение к серверу...';
    notifyListeners();

    try {
      await _client.connect(serverUrl);
      _hasConnectedOnce = true;
      _reconnectTimer?.cancel();
      _client.send(
        Envelope(
          type: MsgType.register,
          payload: {
            if (ownDeviceId != null) 'device_id': ownDeviceId,
            if (ownDeviceSecret != null) 'device_secret': ownDeviceSecret,
            'device_name': 'NetNodus Phone',
            'platform': Platform.operatingSystem,
          },
        ),
      );
    } catch (e) {
      lastError = 'Не удалось подключиться к серверу: $e';
      statusBanner = null;
    } finally {
      connectingToServer = false;
      notifyListeners();
    }
  }

  /// Checks whether the target PC (by 9-digit ID) is currently powered ON (online) or OFF (offline).
  void checkTargetStatus(String code) {
    final clean = normalizeDeviceId(code);
    targetCode = clean;
    if (clean.length != 9) {
      lastError = 'Введите 9-значный код ПК';
      notifyListeners();
      return;
    }
    if (!serverConnected) {
      lastError = 'Сначала подключитесь к серверу NetNodus';
      notifyListeners();
      return;
    }
    lastError = null;
    checkingStatus = true;
    notifyListeners();
    _client.send(
      Envelope(
        type: MsgType.deviceStatusRequest,
        payload: {'target_id': clean},
      ),
    );
  }

  /// Requests remote screen access to the target PC (only allowed when PC is online).
  void requestRemoteAccess() {
    if (!serverConnected) {
      lastError = 'Нет подключения к серверу';
      notifyListeners();
      return;
    }
    if (targetCode.length != 9) {
      lastError = 'Введите 9-значный код ПК';
      notifyListeners();
      return;
    }
    if (!isTargetOnline) {
      lastError = 'ПК выключен — сначала включите его кнопкой Wake-on-LAN';
      notifyListeners();
      return;
    }
    lastError = null;
    waitingForAccept = true;
    statusBanner = 'Ожидание подтверждения на ПК...';
    notifyListeners();
    _client.send(
      Envelope(
        type: MsgType.connectRequest,
        payload: {'target_id': targetCode},
      ),
    );
  }

  /// Sends a Wake-on-LAN request for the target PC and polls until it comes online.
  void wakeTargetPc() {
    if (!serverConnected || targetCode.length != 9) {
      lastError = 'Введите 9-значный код ПК и подключитесь к серверу';
      notifyListeners();
      return;
    }
    lastError = null;
    statusBanner = 'Запрос MAC-адреса и отправка Wake-on-LAN...';
    notifyListeners();
    _client.send(
      Envelope(
        type: MsgType.wolRequest,
        payload: {'target_id': targetCode},
      ),
    );
  }

  /// Disconnects from the current PC so the user can switch to another PC.
  void disconnectSession() {
    final sid = activeSessionId;
    activeSessionId = null;
    waitingForAccept = false;
    latestFrame = null;
    framesReceived = 0;
    statusBanner = 'Отключено от ПК';
    if (sid != null && serverConnected) {
      _client.send(
        Envelope(
          type: MsgType.disconnect,
          payload: {'session_id': sid, 'reason': 'user_closed'},
        ),
      );
    }
    notifyListeners();
  }

  void sendMouseMoveAbsolute(double xNorm, double yNorm) {
    _sendInput({
      'kind': 'mouse_move_absolute',
      'x_norm': xNorm.clamp(0.0, 1.0),
      'y_norm': yNorm.clamp(0.0, 1.0),
    });
  }

  void sendMouseMoveRelative(int dx, int dy) {
    _sendInput({'kind': 'mouse_move_relative', 'dx': dx, 'dy': dy});
  }

  void sendMouseClick({String button = 'left'}) {
    _sendInput({'kind': 'mouse_click', 'button': button});
  }

  void sendMouseDoubleClick({String button = 'left'}) {
    _sendInput({'kind': 'mouse_double_click', 'button': button});
  }

  void sendMouseScroll(int dx, int dy) {
    _sendInput({'kind': 'mouse_scroll', 'dx': dx, 'dy': dy});
  }

  void sendKeyTap(int vkCode) {
    _sendInput({'kind': 'key_down', 'key_code': vkCode});
    _sendInput({'kind': 'key_up', 'key_code': vkCode});
  }

  void sendTextInput(String text) {
    if (text.isEmpty) return;
    _sendInput({'kind': 'text_input', 'text': text});
  }

  /// Sends remote power command ("shutdown" | "restart" | "sleep") inside the active session.
  void sendPowerAction(String action) {
    final sid = activeSessionId;
    if (sid == null || !serverConnected) return;
    _client.send(
      Envelope(
        type: MsgType.signal,
        payload: {
          'session_id': sid,
          'signal_type': 'power',
          'data': {'action': action},
        },
      ),
    );
    statusBanner = 'Команда питания ($action) отправлена на ПК';
    notifyListeners();
  }

  void _sendInput(Map<String, dynamic> event) {
    final sid = activeSessionId;
    if (sid == null || !serverConnected) return;
    _client.send(
      Envelope(
        type: MsgType.signal,
        payload: {
          'session_id': sid,
          'signal_type': 'input',
          'data': event,
        },
      ),
    );
  }

  void _onEnvelope(Envelope env) {
    final p = env.payload ?? const <String, dynamic>{};

    switch (env.type) {
      case MsgType.registered:
        ownDeviceId = p['device_id'] as String?;
        ownDeviceSecret = p['device_secret'] as String?;
        statusBanner =
            'Подключено к серверу • ID: ${formatDeviceId(ownDeviceId ?? '')}';
        lastError = null;
        if (targetCode.length == 9) {
          checkTargetStatus(targetCode);
        }
        // Automatically report real GPS + real battery % on launch & periodically.
        _locationReporter.reportCurrentDeviceState();
        _locationTimer?.cancel();
        _locationTimer = Timer.periodic(
          const Duration(seconds: 30),
          (_) => _locationReporter.reportCurrentDeviceState(),
        );
        notifyListeners();
        break;

      case MsgType.deviceStatus:
        checkingStatus = false;
        targetStatus = DeviceStatus.fromJson(p);
        if (targetStatus!.online) {
          _statusPollTimer?.cancel();
          statusBanner = '${targetStatus!.deviceName} в сети — можно подключаться';
        } else {
          statusBanner = '${targetStatus!.deviceName} выключен (можно включить по WoL)';
        }
        notifyListeners();
        break;

      case MsgType.connectResponse:
        waitingForAccept = false;
        final accepted = p['accepted'] as bool? ?? false;
        if (accepted) {
          activeSessionId = p['session_id'] as String?;
          framesReceived = 0;
          statusBanner = 'Сессия активна';
          lastError = null;
        } else {
          lastError = 'ПК отклонил подключение: ${p['reason'] ?? 'отказ'}';
          statusBanner = null;
        }
        notifyListeners();
        break;

      case MsgType.signal:
        if (p['signal_type'] == 'frame' && p['data'] is Map<String, dynamic>) {
          final data = p['data'] as Map<String, dynamic>;
          final b64 = data['jpeg_b64'] as String?;
          if (b64 != null && b64.isNotEmpty) {
            try {
              latestFrame = base64Decode(b64);
              frameWidth = (data['width'] as num?)?.toInt() ?? frameWidth;
              frameHeight = (data['height'] as num?)?.toInt() ?? frameHeight;
              framesReceived++;
              notifyListeners();
            } catch (_) {}
          }
        }
        break;

      case MsgType.disconnect:
        activeSessionId = null;
        waitingForAccept = false;
        latestFrame = null;
        statusBanner = 'ПК завершил сессию (${p['reason'] ?? 'disconnect'})';
        if (targetCode.length == 9) {
          checkTargetStatus(targetCode);
        }
        notifyListeners();
        break;

      case MsgType.wolInfo:
        final mac = p['mac_address'] as String? ?? '';
        final online = p['online'] as bool? ?? false;
        if (online) {
          statusBanner = 'ПК уже включён!';
          checkTargetStatus(targetCode);
          notifyListeners();
        } else if (mac.isEmpty) {
          lastError = 'У этого ПК не сохранён MAC-адрес для Wake-on-LAN';
          notifyListeners();
        } else {
          WakeOnLan.wake(mac).then((_) {
            statusBanner =
                'Magic Packet отправлен на $mac — ждём включения ПК...';
            _startPollingUntilOnline();
            notifyListeners();
          }).catchError((Object e) {
            lastError = 'Ошибка отправки WoL: $e';
            notifyListeners();
          });
        }
        break;

      case MsgType.ringPhone:
        final dur = (p['duration_ms'] as num?)?.toInt() ?? 100;
        _locationReporter.playBeep(durationMs: dur);
        break;

      case MsgType.error:
        checkingStatus = false;
        waitingForAccept = false;
        lastError = '${p['code'] ?? 'error'}: ${p['message'] ?? ''}';
        notifyListeners();
        break;
    }
  }

  void _startPollingUntilOnline() {
    _statusPollTimer?.cancel();
    var attempts = 0;
    _statusPollTimer = Timer.periodic(const Duration(seconds: 3), (timer) {
      attempts++;
      if (!serverConnected || targetCode.length != 9 || attempts > 20) {
        timer.cancel();
        return;
      }
      checkTargetStatus(targetCode);
    });
  }

  void _scheduleAutoReconnect() {
    _reconnectTimer?.cancel();
    _reconnectTimer = Timer.periodic(const Duration(seconds: 3), (timer) {
      if (serverConnected || connectingToServer) {
        timer.cancel();
        return;
      }
      connectToServer(serverUrl);
    });
  }

  @override
  void dispose() {
    _locationTimer?.cancel();
    _reconnectTimer?.cancel();
    _statusPollTimer?.cancel();
    _msgSub?.cancel();
    _connSub?.cancel();
    _client.dispose();
    super.dispose();
  }
}
