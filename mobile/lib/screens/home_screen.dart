import 'package:flutter/material.dart';
import 'package:netnodus_mobile/network/protocol.dart';
import 'package:netnodus_mobile/screens/remote_screen.dart';
import 'package:netnodus_mobile/state/app_controller.dart';
import 'package:netnodus_mobile/theme/neon_theme.dart';

/// Main control hub: connect to NetNodus server, enter target PC's 9-digit code,
/// check Online/Offline status, wake PC via WoL, or open live remote desktop.
class HomeScreen extends StatefulWidget {
  final AppController controller;

  const HomeScreen({super.key, required this.controller});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  final TextEditingController _codeCtrl = TextEditingController();
  late final TextEditingController _serverCtrl;
  bool _navigatedToRemote = false;

  AppController get _ctrl => widget.controller;

  @override
  void initState() {
    super.initState();
    _serverCtrl = TextEditingController(text: _ctrl.serverUrl);
    _ctrl.addListener(_onStateChanged);
  }

  void _onStateChanged() {
    if (!mounted) return;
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
    _serverCtrl.dispose();
    super.dispose();
  }

  void _openServerDialog() {
    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: NeonTheme.bgCard,
        title: const Text('Сервер NetNodus'),
        content: TextField(
          controller: _serverCtrl,
          decoration: const InputDecoration(
            labelText: 'WebSocket URL',
            hintText: 'ws://192.168.1.50:8080/ws',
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
            child: const Text('Подключиться'),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final target = _ctrl.targetStatus;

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
      body: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          // Server connection card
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
                              ? 'ID телефона: ${formatDeviceId(_ctrl.ownDeviceId!)}'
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
                    onPressed: _ctrl.connectingToServer
                        ? null
                        : _openServerDialog,
                    child: Text(_ctrl.serverConnected ? 'Изменить' : 'Войти'),
                  ),
                ],
              ),
            ),
          ),

          const SizedBox(height: 16),

          // Target PC 9-digit code card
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
                          style: const TextStyle(
                            fontSize: 20,
                            fontWeight: FontWeight.w700,
                            letterSpacing: 2.0,
                          ),
                          decoration: const InputDecoration(
                            hintText: '482 915 307',
                            prefixIcon: Icon(
                              Icons.desktop_windows_rounded,
                              color: NeonTheme.neonGreen,
                            ),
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
                                      : 'ПК ВЫКЛЮЧЕН — включите по WoL',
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
                  // Screen access ONLY enabled when PC is verified Online!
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

          const SizedBox(height: 16),

          // Location reporting card (Find My Phone from PC)
          Card(
            child: ListTile(
              contentPadding: const EdgeInsets.symmetric(
                horizontal: 16,
                vertical: 8,
              ),
              leading: const CircleAvatar(
                backgroundColor: NeonTheme.bgSurface,
                child: Icon(
                  Icons.my_location_rounded,
                  color: NeonTheme.neonGreen,
                ),
              ),
              title: const Text(
                'Поиск телефона с ПК',
                style: TextStyle(fontWeight: FontWeight.w700),
              ),
              subtitle: const Text(
                'Отправляет геопозицию на сервер, чтобы найти телефон с ПК',
                style: TextStyle(fontSize: 12, color: NeonTheme.textSecondary),
              ),
              trailing: IconButton(
                icon: const Icon(Icons.send_rounded, color: NeonTheme.neonGreen),
                onPressed: _ctrl.serverConnected
                    ? () => _ctrl.reportPhoneLocation(
                          lat: 55.7558,
                          lng: 37.6173,
                          accuracy: 10.0,
                          battery: 85,
                        )
                    : null,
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
      ),
    );
  }
}
