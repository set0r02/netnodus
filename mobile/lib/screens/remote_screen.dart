import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:netnodus_mobile/state/app_controller.dart';
import 'package:netnodus_mobile/theme/neon_theme.dart';

/// Live remote-desktop viewer & controller:
/// - Smooth pinch-to-zoom (1x to 5x) and pan with InteractiveViewer
/// - Pixel-accurate direct touch behaving identically to a real PC mouse:
///     * 1 tap = instant left-click (opens/focuses open apps & taskbar items)
///     * 2 quick taps = 2 real left-clicks (opens closed desktop apps like Chrome/Steam)
///     * Long press = right-click (context menu)
/// - Toggleable Trackpad mode (relative precision cursor)
/// - Toggleable on-screen keyboard (Russian & English Unicode typing) + special keys strip
/// - Remote Power menu (Shutdown / Restart / Sleep) & Disconnect / Switch PC
class RemoteScreen extends StatefulWidget {
  final AppController controller;

  const RemoteScreen({super.key, required this.controller});

  @override
  State<RemoteScreen> createState() => _RemoteScreenState();
}

class _RemoteScreenState extends State<RemoteScreen> {
  bool _trackpadMode = false;
  bool _keyboardVisible = false;
  double _currentScale = 1.0;

  final TransformationController _zoomCtrl = TransformationController();
  final TextEditingController _textCtrl = TextEditingController();
  final FocusNode _textFocus = FocusNode();

  AppController get _ctrl => widget.controller;

  @override
  void initState() {
    super.initState();
    _ctrl.addListener(_onUpdate);
    _zoomCtrl.addListener(_onZoomChanged);
  }

  void _onZoomChanged() {
    final s = _zoomCtrl.value.getMaxScaleOnAxis();
    if ((s - _currentScale).abs() > 0.05) {
      setState(() => _currentScale = s);
    }
  }

  void _resetZoom() {
    _zoomCtrl.value = Matrix4.identity();
    setState(() => _currentScale = 1.0);
  }

  void _onUpdate() {
    if (!mounted) return;
    if (!_ctrl.isInSession) {
      Navigator.of(context).maybePop();
      return;
    }
    setState(() {});
  }

  @override
  void dispose() {
    _ctrl.removeListener(_onUpdate);
    _zoomCtrl.removeListener(_onZoomChanged);
    _zoomCtrl.dispose();
    _textCtrl.dispose();
    _textFocus.dispose();
    super.dispose();
  }

  void _toggleKeyboard() {
    setState(() {
      _keyboardVisible = !_keyboardVisible;
    });
    if (_keyboardVisible) {
      Future.microtask(() => _textFocus.requestFocus());
    } else {
      _textFocus.unfocus();
    }
  }

  void _sendTypedText() {
    final text = _textCtrl.text;
    if (text.isNotEmpty) {
      _ctrl.sendTextInput(text);
      _textCtrl.clear();
    }
  }

  void _confirmPowerAction(String action, String label) {
    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: NeonTheme.bgCard,
        title: Text('$label ПК?'),
        content: Text(
          'На удалённый ПК будет отправлена команда «$label». Продолжить?',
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
              _ctrl.sendPowerAction(action);
            },
            child: Text(label),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final frame = _ctrl.latestFrame;
    final aspect = (_ctrl.frameWidth > 0 && _ctrl.frameHeight > 0)
        ? _ctrl.frameWidth / _ctrl.frameHeight
        : 16.0 / 9.0;

    return Scaffold(
      backgroundColor: Colors.black,
      appBar: AppBar(
        backgroundColor: NeonTheme.bgDeep,
        leading: IconButton(
          tooltip: 'Отключиться / выбрать другой ПК',
          icon: const Icon(Icons.close_rounded, color: NeonTheme.danger),
          onPressed: () {
            _ctrl.disconnectSession();
            Navigator.of(context).maybePop();
          },
        ),
        title: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              _ctrl.targetStatus?.deviceName ?? 'Удалённый ПК',
              style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w700),
            ),
            Text(
              '${_ctrl.frameWidth}×${_ctrl.frameHeight} • ${_currentScale.toStringAsFixed(1)}x • ${_trackpadMode ? "Тачпад" : "Мышь"}',
              style: const TextStyle(
                fontSize: 11,
                color: NeonTheme.neonGreen,
              ),
            ),
          ],
        ),
        actions: [
          if (_currentScale > 1.05)
            IconButton(
              tooltip: 'Сбросить масштаб (1x)',
              icon: const Icon(
                Icons.zoom_out_map_rounded,
                color: NeonTheme.neonGreen,
              ),
              onPressed: _resetZoom,
            ),
          IconButton(
            tooltip: _trackpadMode ? 'Режим мыши (тап)' : 'Режим тачпада',
            icon: Icon(
              _trackpadMode ? Icons.touch_app_rounded : Icons.mouse_rounded,
              color: NeonTheme.neonGreen,
            ),
            onPressed: () => setState(() => _trackpadMode = !_trackpadMode),
          ),
          IconButton(
            tooltip: 'Включить/выключить клавиатуру',
            icon: Icon(
              _keyboardVisible
                  ? Icons.keyboard_hide_rounded
                  : Icons.keyboard_rounded,
              color: _keyboardVisible
                  ? NeonTheme.neonBright
                  : NeonTheme.textPrimary,
            ),
            onPressed: _toggleKeyboard,
          ),
          PopupMenuButton<String>(
            tooltip: 'Питание ПК',
            icon: const Icon(
              Icons.power_settings_new_rounded,
              color: NeonTheme.warning,
            ),
            color: NeonTheme.bgCard,
            onSelected: (value) {
              switch (value) {
                case 'shutdown':
                  _confirmPowerAction('shutdown', 'Выключить');
                  break;
                case 'restart':
                  _confirmPowerAction('restart', 'Перезагрузить');
                  break;
                case 'sleep':
                  _confirmPowerAction('sleep', 'Сон');
                  break;
              }
            },
            itemBuilder: (_) => const [
              PopupMenuItem(value: 'shutdown', child: Text('Выключить ПК')),
              PopupMenuItem(value: 'restart', child: Text('Перезагрузить ПК')),
              PopupMenuItem(value: 'sleep', child: Text('Спящий режим')),
            ],
          ),
        ],
      ),
      body: Column(
        children: [
          Expanded(
            child: frame == null
                ? const Center(
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        CircularProgressIndicator(color: NeonTheme.neonGreen),
                        SizedBox(height: 16),
                        Text(
                          'Ожидание онлайн-видеопотока с ПК...',
                          style: TextStyle(color: NeonTheme.textSecondary),
                        ),
                      ],
                    ),
                  )
                : _trackpadMode
                    ? _buildTrackpadView(frame)
                    : _buildZoomableMouseView(frame, aspect),
          ),
          if (_keyboardVisible) _buildKeyboardDock(),
        ],
      ),
    );
  }

  /// Direct mouse mode inside InteractiveViewer:
  /// - Pinch with 2 fingers to zoom 1x..5x & pan when zoomed
  /// - Single tap = instant left click (zero double-tap delay!)
  /// - Two quick taps = two real left clicks -> Windows opens closed desktop shortcuts (Chrome/Steam)
  /// - Long press = right click (context menu)
  Widget _buildZoomableMouseView(Uint8List frame, double aspect) {
    return InteractiveViewer(
      transformationController: _zoomCtrl,
      minScale: 1.0,
      maxScale: 5.0,
      panEnabled: _currentScale > 1.02,
      scaleEnabled: true,
      boundaryMargin: const EdgeInsets.all(24),
      child: Center(
        child: AspectRatio(
          aspectRatio: aspect,
          child: LayoutBuilder(
            builder: (context, constraints) {
              return GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTapUp: (details) {
                  final x = (details.localPosition.dx / constraints.maxWidth)
                      .clamp(0.0, 1.0);
                  final y = (details.localPosition.dy / constraints.maxHeight)
                      .clamp(0.0, 1.0);
                  _ctrl.sendMouseMoveAbsolute(x, y);
                  _ctrl.sendMouseClick(button: 'left');
                },
                onLongPressStart: (details) {
                  final x = (details.localPosition.dx / constraints.maxWidth)
                      .clamp(0.0, 1.0);
                  final y = (details.localPosition.dy / constraints.maxHeight)
                      .clamp(0.0, 1.0);
                  _ctrl.sendMouseMoveAbsolute(x, y);
                  _ctrl.sendMouseClick(button: 'right');
                },
                child: Image.memory(
                  frame,
                  gaplessPlayback: true,
                  fit: BoxFit.fill,
                  width: constraints.maxWidth,
                  height: constraints.maxHeight,
                ),
              );
            },
          ),
        ),
      ),
    );
  }

  /// Trackpad mode: drag finger to move PC cursor relatively, tap = left click, long-press = right click.
  Widget _buildTrackpadView(Uint8List frame) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () => _ctrl.sendMouseClick(button: 'left'),
      onLongPress: () => _ctrl.sendMouseClick(button: 'right'),
      onPanUpdate: (details) {
        _ctrl.sendMouseMoveRelative(
          (details.delta.dx * 1.8).round(),
          (details.delta.dy * 1.8).round(),
        );
      },
      child: Center(
        child: Image.memory(
          frame,
          gaplessPlayback: true,
          fit: BoxFit.contain,
        ),
      ),
    );
  }

  Widget _buildKeyboardDock() {
    const specialKeys = <(String, int)>[
      ('Esc', 0x1B),
      ('Tab', 0x09),
      ('Win', 0x5B),
      ('Enter', 0x0D),
      ('Bksp', 0x08),
      ('Del', 0x2E),
      ('←', 0x25),
      ('↑', 0x26),
      ('↓', 0x28),
      ('→', 0x27),
    ];

    return Container(
      color: NeonTheme.bgSurface,
      padding: const EdgeInsets.fromLTRB(10, 8, 10, 10),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(
            height: 36,
            child: ListView.separated(
              scrollDirection: Axis.horizontal,
              itemCount: specialKeys.length,
              separatorBuilder: (_, __) => const SizedBox(width: 6),
              itemBuilder: (_, index) {
                final (label, vk) = specialKeys[index];
                return ActionChip(
                  backgroundColor: NeonTheme.bgCard,
                  side: BorderSide(
                    color: NeonTheme.neonGreen.withValues(alpha: 0.35),
                  ),
                  label: Text(
                    label,
                    style: const TextStyle(
                      color: NeonTheme.neonGreen,
                      fontWeight: FontWeight.w600,
                      fontSize: 12,
                    ),
                  ),
                  onPressed: () => _ctrl.sendKeyTap(vk),
                );
              },
            ),
          ),
          const SizedBox(height: 8),
          Row(
            children: [
              Expanded(
                child: TextField(
                  controller: _textCtrl,
                  focusNode: _textFocus,
                  decoration: const InputDecoration(
                    hintText: 'Введите текст (рус/eng) для печати на ПК...',
                    isDense: true,
                    contentPadding: EdgeInsets.symmetric(
                      horizontal: 12,
                      vertical: 10,
                    ),
                  ),
                  onSubmitted: (_) => _sendTypedText(),
                ),
              ),
              const SizedBox(width: 8),
              IconButton.filled(
                style: IconButton.styleFrom(
                  backgroundColor: NeonTheme.neonGreen,
                  foregroundColor: NeonTheme.bgDeep,
                ),
                onPressed: _sendTypedText,
                icon: const Icon(Icons.send_rounded),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
