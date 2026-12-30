import 'package:flutter/material.dart';
import 'package:netnodus_mobile/screens/splash_screen.dart';
import 'package:netnodus_mobile/state/app_controller.dart';
import 'package:netnodus_mobile/theme/neon_theme.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const NetNodusApp());
}

class NetNodusApp extends StatefulWidget {
  final Duration splashDuration;

  const NetNodusApp({
    super.key,
    this.splashDuration = const Duration(milliseconds: 2600),
  });

  @override
  State<NetNodusApp> createState() => _NetNodusAppState();
}

class _NetNodusAppState extends State<NetNodusApp> {
  final AppController _controller = AppController();

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'NetNodus',
      debugShowCheckedModeBanner: false,
      theme: NeonTheme.build(),
      home: SplashScreen(
        controller: _controller,
        totalDuration: widget.splashDuration,
      ),
    );
  }
}
