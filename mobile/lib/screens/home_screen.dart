import 'package:flutter/material.dart';
import 'package:netnodus_mobile/network/protocol.dart';
import 'package:netnodus_mobile/screens/remote_screen.dart';
import 'package:netnodus_mobile/state/app_controller.dart';
import 'package:netnodus_mobile/theme/neon_theme.dart';

/// Main mobile hub with 2 clean tabs:
/// 1) PC Control (9-digit code, status, Connect to Screen, smart Wake/Shutdown button)
/// 2) Find Phone (locate another phone by its 9-digit ID, open on map, 0.1s beep)
class HomeScreen extends StatefulWidget {
  final AppController controller;

  const HomeScreen({super.key, required this.controller});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  final TextEditingController _codeCtrl = TextEditingController();
  final TextEditingController _otherPhoneCtrl = TextEditingController();
  late final TextEditingController _serverCtrl;
  int _tabIndex = 0;
  bool _navigatedToRemote = false;

  AppController get _ctrl => widget.controller;

  @override
  void initState() {
    super.initState();
    _serverCtrl = TextEditingController(text: _ctrl.serverUrl);
    if (_ctrl.targetCode.isNotEmpty) {
      _codeCtrl.text = formatDeviceId(_ctrl.targetCode);
    }
    _ctrl.addListener(_onStateChanged);
  }

  void _onStateChanged() {
    if (!mounted) return;
    if (_serverCtrl.text != _ctrl.serverUrl && !_ctrl.connectingToServer) {
      _serverCtrl.text = _ctrl.serverUrl;
    }
    if (_codeCtrl.text.isEmpty && _ctrl.targetCode.isNotEmpty) {
      _codeCtrl.text = formatDeviceId(_ctrl.targetCode);
    }
    setState(() {});
    if (_ctrl.isInSession && !_navigatedToRemote) {
      _navigatedToRemote = true;
      Navigator.of(context)
          .push(
            MaterialPageRoute<void>(
              builder: (_) => RemoteScreen(controller: _ctrl),
            ),
          )
          .then((_) {
            _navigatedToRemote = false;
          });
    }
  }

  @override
  void dispose() {
    _ctrl.removeListener(_onStateChanged);
    _codeCtrl.dispose();
    _otherPhoneCtrl.dispose();
    _serverCtrl.dispose();
    super.dispose();
  }

  void _openServerDialog() {
    _serverCtrl.text = _ctrl.serverUrl;
    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: NeonTheme.bgCard,
        title: const Text('Сервер NetNodus'),
        content: TextField(
          controller: _serverCtrl,
          decoration: const InputDecoration(
            labelText: 'WebSocket URL (сохраняется автоматически)',
            hintText: 'ws://192.168.1.138:8080/ws',
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(),
            child: const Text('Отмена'),
          ),
          ElevatedButton(
            onPressed: () {
              Navigator.of(ctx).pop();
              _ctrl.connectToServer(_serverCtrl.text);
            },
            child: const Text('Сохранить и войти'),
          ),
        ],
      ),
    );
  }

  void _confirmShutdownPc() {
    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: NeonTheme.bgCard,
        title: const Text('Выключить ПК?'),
        content: Text(
          'Компьютер ${_ctrl.targetStatus?.deviceName ?? ""} будет выключен через 5 секунд.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(),
            child: const Text('Отмена'),
          ),
          ElevatedButton(
            style: ElevatedButton.styleFrom(backgroundColor: NeonTheme.danger),
            onPressed: () {
              Navigator.of(ctx).pop();
              _ctrl.powerOffTargetPc();
            },
            child: const Text('Выключить'),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: Row(
          children: [
            ClipRRect(
              borderRadius: BorderRadius.circular(8),
              child: Image.asset(
                'assets/icon/app_icon.png',
                width: 30,
                height: 30,
                errorBuilder: (_, __, ___) =>
                    const Icon(Icons.hub_rounded, color: NeonTheme.neonGreen),
              ),
            ),
            const SizedBox(width: 10),
            const Text(
              'NetNodus',
              style: TextStyle(fontWeight: FontWeight.w800, letterSpacing: 1.0),
            ),
          ],
        ),
        actions: [
          IconButton(
            tooltip: 'Настройки сервера',
            icon: Icon(
              _ctrl.serverConnected ? Icons.cloud_done : Icons.cloud_off,
              color: _ctrl.serverConnected
                  ? NeonTheme.neonGreen
                  : NeonTheme.danger,
            ),
            onPressed: _openServerDialog,
          ),
        ],
      ),
      body: _tabIndex == 0 ? _buildPcTab() : _buildFindPhoneTab(),
      bottomNavigationBar: NavigationBar(
        backgroundColor: NeonTheme.bgSurface,
        indicatorColor: NeonTheme.neonGreen.withValues(alpha: 0.18),
        selectedIndex: _tabIndex,
        onDestinationSelected: (i) => setState(() => _tabIndex = i),
        destinations: const [
          NavigationDestination(
            icon: Icon(Icons.desktop_windows_outlined),
            selectedIcon: Icon(
              Icons.desktop_windows_rounded,
              color: NeonTheme.neonGreen,
            ),
            label: 'ПК',
          ),
          NavigationDestination(
            icon: Icon(Icons.location_searching_rounded),
            selectedIcon: Icon(
              Icons.my_location_rounded,
              color: NeonTheme.neonGreen,
            ),
            label: 'Найти телефон',
          ),
        ],
      ),
    );
  }

  Widget _buildPcTab() {
    final target = _ctrl.targetStatus;

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        if (_ctrl.availableUpdateVersion != null) ...[
          Card(
            color: NeonTheme.bgCard,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(14),
              side: const BorderSide(color: NeonTheme.neonGreen),
            ),
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Row(
                    children: [
                      const Icon(Icons.system_update_rounded, color: NeonTheme.neonGreen),
                      const SizedBox(width: 10),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              _ctrl.updatingNow
                                  ? 'Загрузка обновления ${_ctrl.updateProgressPct}%...'
                                  : 'Доступно обновление v${_ctrl.availableUpdateVersion}',
                              style: const TextStyle(fontWeight: FontWeight.w700),
                            ),
                            if (!_ctrl.updatingNow && _ctrl.availableUpdateNotes != null)
                              Text(
                                _ctrl.availableUpdateNotes!,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(fontSize: 12, color: Colors.white70),
                              ),
                          ],
                        ),
                      ),
                      const SizedBox(width: 8),
                      ElevatedButton(
                        onPressed: _ctrl.updatingNow ? null : _ctrl.installAvailableUpdate,
                        child: Text(_ctrl.updatingNow ? '${_ctrl.updateProgressPct}%' : 'Обновить'),
                      ),
                    ],
                  ),
                  if (_ctrl.updatingNow) ...[
                    const SizedBox(height: 10),
                    LinearProgressIndicator(
                      value: _ctrl.updateProgressPct > 0 ? _ctrl.updateProgressPct / 100.0 : null,
                      color: NeonTheme.neonGreen,
                    ),
                  ],
                ],
              ),
            ),
          ),
          const SizedBox(height: 10),
        ],
        // Server + Permanent Phone ID Card
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Row(
              children: [
                Container(
                  width: 12,
                  height: 12,
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    color: _ctrl.serverConnected
                        ? NeonTheme.neonGreen
                        : NeonTheme.danger,
                    boxShadow: [
                      BoxShadow(
                        color: (_ctrl.serverConnected
                                ? NeonTheme.neonGreen
                                : NeonTheme.danger)
                            .withValues(alpha: 0.7),
                        blurRadius: 10,
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        _ctrl.serverConnected
                            ? 'Сервер подключён'
                            : 'Сервер не подключён',
                        style: const TextStyle(
                          fontWeight: FontWeight.w700,
                          fontSize: 15,
                        ),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        _ctrl.ownDeviceId != null
                            ? 'Постоянный ID: ${formatDeviceId(_ctrl.ownDeviceId!)}'
                            : _ctrl.serverUrl,
                        style: const TextStyle(
                          color: NeonTheme.textSecondary,
                          fontSize: 12,
                        ),
                      ),
                    ],
                  ),
                ),
                TextButton(
                  onPressed: _ctrl.connectingToServer ? null : _openServerDialog,
                  child: Text(_ctrl.serverConnected ? 'Сервер' : 'Войти'),
                ),
              ],
            ),
          ),
        ),

        const SizedBox(height: 16),

        // Target PC Card
        Card(
          child: Padding(
            padding: const EdgeInsets.all(18),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                const Text(
                  'Подключение к ПК',
                  style: TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
                ),
                const SizedBox(height: 6),
                const Text(
                  'Введите постоянный 9-значный код вашего ПК или ПК друга',
                  style: TextStyle(
                    color: NeonTheme.textSecondary,
                    fontSize: 13,
                  ),
                ),
                const SizedBox(height: 14),
                Row(
                  children: [
                    Expanded(
                      child: TextField(
                        controller: _codeCtrl,
                        keyboardType: TextInputType.number,
                        textAlign: TextAlign.center,
                        style: const TextStyle(
                          fontSize: 20,
                          fontWeight: FontWeight.w700,
                          letterSpacing: 2.0,
                        ),
                        decoration: const InputDecoration(
                          hintText: '482 915 307',
                        ),
                        onSubmitted: _ctrl.checkTargetStatus,
                      ),
                    ),
                    const SizedBox(width: 10),
                    IconButton.filled(
                      style: IconButton.styleFrom(
                        backgroundColor: NeonTheme.neonGreen,
                        foregroundColor: NeonTheme.bgDeep,
                        padding: const EdgeInsets.all(15),
                      ),
                      tooltip: 'Проверить статус ПК',
                      onPressed: _ctrl.checkingStatus
                          ? null
                          : () => _ctrl.checkTargetStatus(_codeCtrl.text),
                      icon: _ctrl.checkingStatus
                          ? const SizedBox(
                              width: 20,
                              height: 20,
                              child: CircularProgressIndicator(
                                strokeWidth: 2,
                                color: NeonTheme.bgDeep,
                              ),
                            )
                          : const Icon(Icons.search_rounded),
                    ),
                  ],
                ),
                if (target != null) ...[
                  const SizedBox(height: 16),
                  Container(
                    padding: const EdgeInsets.all(14),
                    decoration: BoxDecoration(
                      color: NeonTheme.bgSurface,
                      borderRadius: BorderRadius.circular(14),
                      border: Border.all(
                        color: (target.online
                                ? NeonTheme.neonGreen
                                : NeonTheme.warning)
                            .withValues(alpha: 0.4),
                      ),
                    ),
                    child: Row(
                      children: [
                        Icon(
                          target.online
                              ? Icons.power_settings_new_rounded
                              : Icons.power_off_rounded,
                          color: target.online
                              ? NeonTheme.neonGreen
                              : NeonTheme.warning,
                          size: 28,
                        ),
                        const SizedBox(width: 12),
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                target.deviceName,
                                style: const TextStyle(
                                  fontWeight: FontWeight.w700,
                                  fontSize: 15,
                                ),
                              ),
                              Text(
                                target.online
                                    ? 'ПК ВКЛЮЧЁН — экран доступен'
                                    : 'ПК ВЫКЛЮЧЕН — можно включить по WoL',
                                style: TextStyle(
                                  fontSize: 12,
                                  color: target.online
                                      ? NeonTheme.neonGreen
                                      : NeonTheme.warning,
                                ),
                              ),
                            ],
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
                const SizedBox(height: 16),
                ElevatedButton.icon(
                  onPressed: (_ctrl.isTargetOnline && !_ctrl.waitingForAccept)
                      ? _ctrl.requestRemoteAccess
                      : null,
                  icon: const Icon(Icons.screen_share_rounded),
                  label: Text(
                    _ctrl.waitingForAccept
                        ? 'Ожидание подтверждения...'
                        : 'Подключиться к экрану',
                  ),
                ),
                const SizedBox(height: 10),
                // Smart Power Button: Shutdown when ON, Wake-on-LAN when OFF!
                if (_ctrl.isTargetOnline)
                  OutlinedButton.icon(
                    style: OutlinedButton.styleFrom(
                      foregroundColor: NeonTheme.danger,
                      side: BorderSide(
                        color: NeonTheme.danger.withValues(alpha: 0.6),
                      ),
                      padding: const EdgeInsets.symmetric(vertical: 14),
                      shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(14),
                      ),
                    ),
                    onPressed: _confirmShutdownPc,
                    icon: const Icon(Icons.power_settings_new_rounded),
                    label: const Text('Выключить ПК'),
                  )
                else
                  OutlinedButton.icon(
                    style: OutlinedButton.styleFrom(
                      foregroundColor: NeonTheme.neonGreen,
                      side: BorderSide(
                        color: NeonTheme.neonGreen.withValues(alpha: 0.5),
                      ),
                      padding: const EdgeInsets.symmetric(vertical: 14),
                      shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(14),
                      ),
                    ),
                    onPressed: _ctrl.serverConnected
                        ? () {
                            if (_ctrl.targetCode !=
                                normalizeDeviceId(_codeCtrl.text)) {
                              _ctrl.targetCode =
                                  normalizeDeviceId(_codeCtrl.text);
                            }
                            _ctrl.wakeTargetPc();
                          }
                        : null,
                    icon: const Icon(Icons.bolt_rounded),
                    label: const Text('Включить ПК (Wake-on-LAN)'),
                  ),
              ],
            ),
          ),
        ),

        if (_ctrl.statusBanner != null) ...[
          const SizedBox(height: 12),
          Text(
            _ctrl.statusBanner!,
            textAlign: TextAlign.center,
            style: const TextStyle(color: NeonTheme.neonGreen, fontSize: 13),
          ),
        ],
        if (_ctrl.lastError != null) ...[
          const SizedBox(height: 8),
          Text(
            _ctrl.lastError!,
            textAlign: TextAlign.center,
            style: const TextStyle(color: NeonTheme.danger, fontSize: 13),
          ),
        ],
      ],
    );
  }

  Widget _buildFindPhoneTab() {
    final loc = _ctrl.foundPhone;

    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        Card(
          child: Padding(
            padding: const EdgeInsets.all(18),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                const Text(
                  'Найти другой телефон',
                  style: TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
                ),
                const SizedBox(height: 6),
                const Text(
                  'Введите постоянный 9-значный ID телефона с установленным NetNodus',
                  style: TextStyle(
                    color: NeonTheme.textSecondary,
                    fontSize: 13,
                  ),
                ),
                const SizedBox(height: 14),
                TextField(
                  controller: _otherPhoneCtrl,
                  keyboardType: TextInputType.number,
                  textAlign: TextAlign.center,
                  style: const TextStyle(
                    fontSize: 20,
                    fontWeight: FontWeight.w700,
                    letterSpacing: 2.0,
                  ),
                  decoration: const InputDecoration(
                    hintText: '564 514 728',
                  ),
                  onSubmitted: _ctrl.locateOtherPhone,
                ),
                const SizedBox(height: 14),
                Row(
                  children: [
                    Expanded(
                      child: ElevatedButton.icon(
                        onPressed: _ctrl.serverConnected
                            ? () => _ctrl.locateOtherPhone(_otherPhoneCtrl.text)
                            : null,
                        icon: const Icon(Icons.my_location_rounded),
                        label: const Text('Найти'),
                      ),
                    ),
                    const SizedBox(width: 10),
                    Expanded(
                      child: OutlinedButton.icon(
                        style: OutlinedButton.styleFrom(
                          foregroundColor: NeonTheme.neonGreen,
                          side: BorderSide(
                            color: NeonTheme.neonGreen.withValues(alpha: 0.5),
                          ),
                          padding: const EdgeInsets.symmetric(vertical: 14),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(14),
                          ),
                        ),
                        onPressed: _ctrl.serverConnected
                            ? () => _ctrl.ringOtherPhone(_otherPhoneCtrl.text)
                            : null,
                        icon: const Icon(Icons.volume_up_rounded),
                        label: const Text('Сигнал'),
                      ),
                    ),
                  ],
                ),
                if (_ctrl.findPhoneError != null) ...[
                  const SizedBox(height: 12),
                  Text(
                    _ctrl.findPhoneError!,
                    textAlign: TextAlign.center,
                    style: const TextStyle(
                      color: NeonTheme.warning,
                      fontSize: 13,
                    ),
                  ),
                ],
                if (loc != null) ...[
                  const SizedBox(height: 18),
                  Container(
                    padding: const EdgeInsets.all(14),
                    decoration: BoxDecoration(
                      color: NeonTheme.bgSurface,
                      borderRadius: BorderRadius.circular(14),
                      border: Border.all(
                        color: NeonTheme.neonGreen.withValues(alpha: 0.35),
                      ),
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Text(
                          '${loc.online ? "● В сети" : "● Оффлайн"}  •  Батарея ${loc.battery}%  •  ±${loc.accuracy.toStringAsFixed(0)} м',
                          style: TextStyle(
                            fontWeight: FontWeight.w700,
                            color: loc.online
                                ? NeonTheme.neonGreen
                                : NeonTheme.warning,
                          ),
                        ),
                        const SizedBox(height: 6),
                        Text(
                          'Координаты: ${loc.lat.toStringAsFixed(6)}, ${loc.lng.toStringAsFixed(6)}',
                          style: const TextStyle(
                            fontSize: 13,
                            color: NeonTheme.textPrimary,
                          ),
                        ),
                        const SizedBox(height: 12),
                        ElevatedButton.icon(
                          onPressed: () => _ctrl.openMapUrl(loc.lat, loc.lng),
                          icon: const Icon(Icons.map_rounded),
                          label: const Text('Открыть на карте'),
                        ),
                      ],
                    ),
                  ),
                ],
              ],
            ),
          ),
        ),
      ],
    );
  }
}
