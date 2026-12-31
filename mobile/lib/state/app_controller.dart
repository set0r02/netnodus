import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:netnodus_mobile/location/location_reporter.dart';
import 'package:netnodus_mobile/network/protocol.dart';
import 'package:netnodus_mobile/network/signaling_client.dart';
import 'package:netnodus_mobile/wol/wake_on_lan.dart';

class PhoneLocationResult {
  final String targetId;
  final bool online;
  final double lat;
  final double lng;
  final double accuracy;
  final int battery;
  final String updatedAt;

  const PhoneLocationResult({
    required this.targetId,
    required this.online,
    required this.lat,
    required this.lng,
    required this.accuracy,
    required this.battery,
    required this.updatedAt,
  });

  factory PhoneLocationResult.fromJson(Map<String, dynamic> json) {
    return PhoneLocationResult(
      targetId: json['target_id'] as String? ?? '',
      online: json['online'] as bool? ?? false,
      lat: (json['lat'] as num?)?.toDouble() ?? 0.0,
      lng: (json['lng'] as num?)?.toDouble() ?? 0.0,
      accuracy: (json['accuracy'] as num?)?.toDouble() ?? 0.0,
      battery: (json['battery'] as num?)?.toInt() ?? 0,
      updatedAt: json['updated_at'] as String? ?? '',
    );
  }
}

/// Central application state coordinating server connection, permanent phone identity,
/// saved server URL, target PC status, Wake-on-LAN, remote desktop, power, and Find Phone.
class AppController extends ChangeNotifier {
  final SignalingClient _client = SignalingClient();
  late final LocationReporter _deviceBridge;

  StreamSubscription<Envelope>? _msgSub;
  StreamSubscription<bool>? _connSub;
  Timer? _statusPollTimer;
  Timer? _reconnectTimer;
  Timer? _locationTimer;
  bool _hasConnectedOnce = false;

  String serverUrl = 'wss://netnodus.duckdns.org/ws';
  bool serverConnected = false;
  bool connectingToServer = false;
  String? hardwareId;
  String? ownDeviceId;
  String? ownDeviceSecret;

  String appVersion = '0.2.2';
  String? availableUpdateVersion;
  String? availableUpdateNotes;
  String? _availableUpdateUrl;
  bool updatingNow = false;
  int updateProgressPct = 0;

  String targetCode = '';
  DeviceStatus? targetStatus;
  bool checkingStatus = false;

  PhoneLocationResult? foundPhone;
  String? findPhoneError;

  String? activeSessionId;
  bool waitingForAccept = false;
  Uint8List? latestFrame;
  int frameWidth = 1920;
  int frameHeight = 1080;
  int framesReceived = 0;

  String? statusBanner;
  String? lastError;

  AppController() {
    _deviceBridge = LocationReporter(_client);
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
    _bootstrap();
  }

  Future<void> _bootstrap() async {
    _deviceBridge.setUpdateProgressListener((pct) {
      updateProgressPct = pct;
      notifyListeners();
    });
    appVersion = await _deviceBridge.getAppVersion();
    hardwareId = await _deviceBridge.getHardwareId();
    final prefs = await _deviceBridge.loadPrefs();
    final savedUrl = prefs['server_url'] ?? '';
    final savedId = prefs['device_id'] ?? '';
    final savedSecret = prefs['device_secret'] ?? '';
    final savedTarget = prefs['last_target_code'] ?? '';

    if (savedId.isNotEmpty) ownDeviceId = savedId;
    if (savedSecret.isNotEmpty) ownDeviceSecret = savedSecret;
    if (savedTarget.isNotEmpty) targetCode = savedTarget;

    if (savedUrl.isNotEmpty &&
        !savedUrl.contains('192.168.') &&
        !savedUrl.contains('127.0.0.1') &&
        !savedUrl.contains('trycloudflare.com')) {
      serverUrl = savedUrl;
    } else {
      serverUrl = 'wss://netnodus.duckdns.org/ws';
      await _deviceBridge.savePref('server_url', serverUrl);
    }
    notifyListeners();
    await connectToServer(serverUrl);
  }

  String _serverHttpBase() {
    var base = serverUrl.trim();
    if (base.startsWith('wss://')) {
      base = 'https://${base.substring(6)}';
    } else if (base.startsWith('ws://')) {
      base = 'http://${base.substring(5)}';
    }
    if (base.endsWith('/ws')) {
      base = base.substring(0, base.length - 3);
    }
    return base.replaceAll(RegExp(r'/+$'), '');
  }

  bool _isNewerVersion(String remote, String current) {
    List<int> parse(String v) => v
        .trim()
        .replaceFirst(RegExp(r'^[vV]'), '')
        .split('+')
        .first
        .split('.')
        .map((e) => int.tryParse(e) ?? 0)
        .toList();
    final r = parse(remote);
    final c = parse(current);
    final len = r.length > c.length ? r.length : c.length;
    for (var i = 0; i < len; i++) {
      final rv = i < r.length ? r[i] : 0;
      final cv = i < c.length ? c[i] : 0;
      if (rv > cv) return true;
      if (rv < cv) return false;
    }
    return false;
  }

  Future<void> checkForUpdate() async {
    final base = _serverHttpBase();
    if (base.isEmpty) return;
    final client = HttpClient()..connectionTimeout = const Duration(seconds: 6);
    try {
      final req = await client.getUrl(Uri.parse('$base/api/version'));
      final res = await req.close().timeout(const Duration(seconds: 8));
      if (res.statusCode != 200) return;
      final body = await res.transform(utf8.decoder).join();
      final data = jsonDecode(body);
      if (data is! Map<String, dynamic>) return;

      final redirectRaw = (data['redirect_server_url'] as String? ?? '').trim();
      if (redirectRaw.isNotEmpty && redirectRaw != serverUrl) {
        await connectToServer(redirectRaw);
        return;
      }

      final android = data['android'] as Map<String, dynamic>?;
      if (android != null && android['has_file'] == true) {
        final remoteVer = (android['version'] as String? ?? '').trim();
        final path = (android['download_path'] as String? ?? '/updates/NetNodus.apk').trim();
        final notes = (android['notes'] as String? ?? '').trim();
        if (remoteVer.isNotEmpty && _isNewerVersion(remoteVer, appVersion)) {
          availableUpdateVersion = remoteVer;
          availableUpdateNotes = notes.isNotEmpty ? notes : null;
          _availableUpdateUrl = '$base$path';
          notifyListeners();
        }
      }
    } catch (_) {
    } finally {
      client.close(force: true);
    }
  }

  Future<void> installAvailableUpdate() async {
    final url = _availableUpdateUrl;
    if (url == null || url.isEmpty || updatingNow) return;
    updatingNow = true;
    updateProgressPct = 0;
    lastError = null;
    notifyListeners();
    final ok = Platform.isAndroid
        ? await _deviceBridge.downloadAndInstallApk(url)
        : false;
    updatingNow = false;
    if (!ok) {
      lastError = 'Не удалось загрузить обновление NetNodus';
    }
    notifyListeners();
  }

  bool get isInSession => activeSessionId != null;
  bool get isTargetOnline => targetStatus?.online ?? false;

  Future<void> connectToServer(String url) async {
    serverUrl = url.trim();
    if (serverUrl.isEmpty) return;
    await _deviceBridge.savePref('server_url', serverUrl);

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
            if (ownDeviceId != null && ownDeviceId!.isNotEmpty)
              'device_id': ownDeviceId,
            if (ownDeviceSecret != null && ownDeviceSecret!.isNotEmpty)
              'device_secret': ownDeviceSecret,
            if (hardwareId != null && hardwareId!.isNotEmpty)
              'hardware_id': hardwareId,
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

  void checkTargetStatus(String code) {
    final clean = normalizeDeviceId(code);
    targetCode = clean;
    if (clean.length != 9) {
      lastError = 'Введите 9-значный код ПК';
      notifyListeners();
      return;
    }
    _deviceBridge.savePref('last_target_code', clean);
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

  void wakeTargetPc() {
    if (!serverConnected || targetCode.length != 9) {
      lastError = 'Введите 9-значный код ПК и подключитесь к серверу';
      notifyListeners();
      return;
    }
    lastError = null;
    statusBanner = 'Отправка Wake-on-LAN...';
    notifyListeners();
    _client.send(
      Envelope(
        type: MsgType.wolRequest,
        payload: {'target_id': targetCode},
      ),
    );
  }

  /// Sends a direct shutdown command to an online PC right from the HomeScreen.
  void powerOffTargetPc() {
    if (!serverConnected || targetCode.length != 9) {
      lastError = 'Нет подключения к серверу';
      notifyListeners();
      return;
    }
    lastError = null;
    statusBanner = 'Команда выключения отправлена на ПК';
    _client.send(
      Envelope(
        type: MsgType.powerRequest,
        payload: {'target_id': targetCode, 'action': 'shutdown'},
      ),
    );
    notifyListeners();
  }

  /// Requests GPS location & battery % of another phone by its 9-digit ID.
  void locateOtherPhone(String code) {
    final clean = normalizeDeviceId(code);
    if (clean.length != 9) {
      findPhoneError = 'Введите 9-значный ID телефона';
      notifyListeners();
      return;
    }
    if (!serverConnected) {
      findPhoneError = 'Сначала подключитесь к серверу';
      notifyListeners();
      return;
    }
    findPhoneError = null;
    _client.send(
      Envelope(
        type: MsgType.locationRequest,
        payload: {'target_id': clean},
      ),
    );
    notifyListeners();
  }

  /// Sends a 0.5s acoustic alert beep to another phone by its 9-digit ID.
  void ringOtherPhone(String code) {
    final clean = normalizeDeviceId(code);
    if (clean.length != 9) {
      findPhoneError = 'Введите 9-значный ID телефона';
      notifyListeners();
      return;
    }
    if (!serverConnected) {
      findPhoneError = 'Сначала подключитесь к серверу';
      notifyListeners();
      return;
    }
    findPhoneError = null;
    statusBanner = 'Звуковой сигнал (0.5 сек) отправлен на телефон';
    _client.send(
      Envelope(
        type: MsgType.ringRequest,
        payload: {'target_id': clean, 'duration_ms': 500},
      ),
    );
    notifyListeners();
  }

  /// Sends a 0.5s camera flashlight pulse to another phone by its 9-digit ID.
  void flashOtherPhone(String code) {
    final clean = normalizeDeviceId(code);
    if (clean.length != 9) {
      findPhoneError = 'Введите 9-значный ID телефона';
      notifyListeners();
      return;
    }
    if (!serverConnected) {
      findPhoneError = 'Сначала подключитесь к серверу';
      notifyListeners();
      return;
    }
    findPhoneError = null;
    statusBanner = 'Вспышка (0.5 сек) отправлена на телефон';
    _client.send(
      Envelope(
        type: MsgType.flashRequest,
        payload: {'target_id': clean, 'duration_ms': 500},
      ),
    );
    notifyListeners();
  }

  Future<void> openMapUrl(double lat, double lng) async {
    final url =
        'https://www.openstreetmap.org/?mlat=$lat&mlon=$lng#map=16/$lat/$lng';
    await _deviceBridge.openUrl(url);
  }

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
        if (ownDeviceId != null) {
          _deviceBridge.savePref('device_id', ownDeviceId!);
        }
        if (ownDeviceSecret != null) {
          _deviceBridge.savePref('device_secret', ownDeviceSecret!);
        }
        statusBanner =
            'Подключено • ID телефона: ${formatDeviceId(ownDeviceId ?? '')}';
        lastError = null;
        if (targetCode.length == 9) {
          checkTargetStatus(targetCode);
        }
        unawaited(checkForUpdate());
        _deviceBridge.reportCurrentDeviceState();
        _locationTimer?.cancel();
        _locationTimer = Timer.periodic(
          const Duration(seconds: 30),
          (_) => _deviceBridge.reportCurrentDeviceState(),
        );
        notifyListeners();
        break;

      case MsgType.deviceStatus:
        checkingStatus = false;
        targetStatus = DeviceStatus.fromJson(p);
        if (targetStatus!.online) {
          _statusPollTimer?.cancel();
          statusBanner = '${targetStatus!.deviceName} включён — экран доступен';
        } else {
          statusBanner = '${targetStatus!.deviceName} выключен';
        }
        notifyListeners();
        break;

      case MsgType.locationResponse:
        findPhoneError = null;
        foundPhone = PhoneLocationResult.fromJson(p);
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
        statusBanner = 'ПК завершил сессию';
        if (targetCode.length == 9) {
          checkTargetStatus(targetCode);
        }
        unawaited(checkForUpdate());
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
        final dur = (p['duration_ms'] as num?)?.toInt() ?? 500;
        _deviceBridge.playBeep(durationMs: dur);
        break;

      case MsgType.flashPhone:
        final dur = (p['duration_ms'] as num?)?.toInt() ?? 500;
        _deviceBridge.flashTorch(durationMs: dur);
        break;

      case MsgType.error:
        checkingStatus = false;
        waitingForAccept = false;
        final code = p['code'] as String? ?? 'error';
        final msg = p['message'] as String? ?? '';
        if (code == 'no_location') {
          findPhoneError = 'Этот телефон ещё не передал свои координаты';
        } else {
          lastError = '$code: $msg';
        }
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
