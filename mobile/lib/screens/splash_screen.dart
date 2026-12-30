import 'dart:async';
import 'dart:math';

import 'package:flutter/material.dart';
import 'package:netnodus_mobile/screens/home_screen.dart';
import 'package:netnodus_mobile/state/app_controller.dart';
import 'package:netnodus_mobile/theme/neon_theme.dart';

/// Animated launch screen with neon-green app icon and a cyber-matrix
/// glyph-decode typewriter animation spelling out "NetNodus".
class SplashScreen extends StatefulWidget {
  final AppController controller;
  final Duration totalDuration;

  const SplashScreen({
    super.key,
    required this.controller,
    this.totalDuration = const Duration(milliseconds: 2600),
  });

  @override
  State<SplashScreen> createState() => _SplashScreenState();
}

class _SplashScreenState extends State<SplashScreen>
    with TickerProviderStateMixin {
  static const String _targetWord = 'NetNodus';
  static const String _glyphPool = '01#@%&*+=<>∆◇λΩ░▒▓';

  late final AnimationController _pulseCtrl;
  late final AnimationController _beamCtrl;
  final Random _rng = Random();

  Timer? _decodeTimer;
  Timer? _navTimer;

  int _lockedChars = 0;
  int _tick = 0;
  String _renderedText = '';
  bool _subtitleVisible = false;

  @override
  void initState() {
    super.initState();

    _pulseCtrl = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 1400),
    )..repeat(reverse: true);

    _beamCtrl = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 900),
    );

    // Every 55ms scramble the next unlocked character through cyber glyphs,
    // locking one real letter of "NetNodus" every 3 ticks (~165ms per letter).
    _decodeTimer = Timer.periodic(const Duration(milliseconds: 55), (timer) {
      if (!mounted) {
        timer.cancel();
        return;
      }
      _tick++;
      if (_tick % 3 == 0 && _lockedChars < _targetWord.length) {
        _lockedChars++;
      }

      final buf = StringBuffer();
      for (var i = 0; i < _targetWord.length; i++) {
        if (i < _lockedChars) {
          buf.write(_targetWord[i]);
        } else if (i == _lockedChars) {
          buf.write(_glyphPool[_rng.nextInt(_glyphPool.length)]);
        } else if (i == _lockedChars + 1 && _lockedChars > 0) {
          buf.write(_glyphPool[_rng.nextInt(_glyphPool.length)]);
        }
      }

      setState(() {
        _renderedText = buf.toString();
        if (_lockedChars >= _targetWord.length && !_subtitleVisible) {
          _subtitleVisible = true;
          _beamCtrl.forward();
        }
      });

      if (_lockedChars >= _targetWord.length) {
        timer.cancel();
      }
    });

    _navTimer = Timer(widget.totalDuration, _goHome);
  }

  void _goHome() {
    if (!mounted) return;
    Navigator.of(context).pushReplacement(
      PageRouteBuilder<void>(
        transitionDuration: const Duration(milliseconds: 550),
        pageBuilder: (_, __, ___) => HomeScreen(controller: widget.controller),
        transitionsBuilder: (_, animation, __, child) {
          return FadeTransition(opacity: animation, child: child);
        },
      ),
    );
  }

  @override
  void dispose() {
    _decodeTimer?.cancel();
    _navTimer?.cancel();
    _pulseCtrl.dispose();
    _beamCtrl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: NeonTheme.bgDeep,
      body: Stack(
        fit: StackFit.expand,
        children: [
          CustomPaint(painter: _NeonGridPainter()),
          Center(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                AnimatedBuilder(
                  animation: _pulseCtrl,
                  builder: (_, child) {
                    final glow = 16.0 + _pulseCtrl.value * 18.0;
                    return Container(
                      width: 112,
                      height: 112,
                      decoration: BoxDecoration(
                        borderRadius: BorderRadius.circular(28),
                        border: Border.all(
                          color: NeonTheme.neonGreen.withValues(alpha: 0.7),
                          width: 1.8,
                        ),
                        boxShadow: [
                          BoxShadow(
                            color: NeonTheme.neonGreen.withValues(alpha: 0.35),
                            blurRadius: glow,
                            spreadRadius: 2,
                          ),
                        ],
                      ),
                      clipBehavior: Clip.antiAlias,
                      child: child,
                    );
                  },
                  child: Image.asset(
                    'assets/icon/app_icon.png',
                    fit: BoxFit.cover,
                    errorBuilder: (_, __, ___) => const Icon(
                      Icons.hub_rounded,
                      size: 62,
                      color: NeonTheme.neonGreen,
                    ),
                  ),
                ),
                const SizedBox(height: 32),
                Row(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.center,
                  children: [
                    Text(
                      _renderedText,
                      style: TextStyle(
                        fontSize: 40,
                        fontWeight: FontWeight.w800,
                        letterSpacing: 3.0,
                        color: NeonTheme.textPrimary,
                        shadows: [
                          Shadow(
                            color: NeonTheme.neonGreen.withValues(alpha: 0.85),
                            blurRadius: 18,
                          ),
                          Shadow(
                            color: NeonTheme.neonBright.withValues(alpha: 0.45),
                            blurRadius: 34,
                          ),
                        ],
                      ),
                    ),
                    if (_lockedChars < _targetWord.length)
                      Container(
                        width: 14,
                        height: 36,
                        margin: const EdgeInsets.only(left: 4),
                        decoration: BoxDecoration(
                          color: NeonTheme.neonGreen,
                          borderRadius: BorderRadius.circular(2),
                          boxShadow: [
                            BoxShadow(
                              color: NeonTheme.neonGreen.withValues(alpha: 0.9),
                              blurRadius: 14,
                            ),
                          ],
                        ),
                      ),
                  ],
                ),
                const SizedBox(height: 12),
                AnimatedBuilder(
                  animation: _beamCtrl,
                  builder: (_, __) {
                    return Container(
                      width: 190 * _beamCtrl.value,
                      height: 2.5,
                      decoration: BoxDecoration(
                        gradient: const LinearGradient(
                          colors: [
                            Colors.transparent,
                            NeonTheme.neonGreen,
                            NeonTheme.neonBright,
                            NeonTheme.neonGreen,
                            Colors.transparent,
                          ],
                        ),
                        boxShadow: [
                          BoxShadow(
                            color: NeonTheme.neonGreen.withValues(alpha: 0.8),
                            blurRadius: 10,
                          ),
                        ],
                      ),
                    );
                  },
                ),
                const SizedBox(height: 14),
                AnimatedOpacity(
                  opacity: _subtitleVisible ? 1.0 : 0.0,
                  duration: const Duration(milliseconds: 500),
                  child: const Text(
                    'REMOTE ACCESS  •  WAKE  •  LOCATE',
                    style: TextStyle(
                      fontSize: 11,
                      fontWeight: FontWeight.w600,
                      letterSpacing: 2.6,
                      color: NeonTheme.textSecondary,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _NeonGridPainter extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final bgGlow = Paint()
      ..shader = RadialGradient(
        colors: [
          NeonTheme.neonGreen.withValues(alpha: 0.14),
          Colors.transparent,
        ],
        radius: 0.75,
      ).createShader(Rect.fromLTWH(0, 0, size.width, size.height));
    canvas.drawRect(Offset.zero & size, bgGlow);

    final gridPaint = Paint()
      ..color = NeonTheme.neonGreen.withValues(alpha: 0.05)
      ..strokeWidth = 1;

    const step = 36.0;
    for (double x = 0; x < size.width; x += step) {
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), gridPaint);
    }
    for (double y = 0; y < size.height; y += step) {
      canvas.drawLine(Offset(0, y), Offset(size.width, y), gridPaint);
    }
  }

  @override
  bool shouldRepaint(covariant CustomPainter oldDelegate) => false;
}
