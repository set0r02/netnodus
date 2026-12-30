import 'package:flutter/material.dart';

/// NetNodus dark obsidian + neon-green visual design system.
class NeonTheme {
  static const Color bgDeep = Color(0xFF060A08);
  static const Color bgSurface = Color(0xFF0D1511);
  static const Color bgCard = Color(0xFF121D18);
  static const Color neonGreen = Color(0xFF00FF88);
  static const Color neonBright = Color(0xFF39FF14);
  static const Color neonDim = Color(0xFF0E6B40);
  static const Color danger = Color(0xFFFF4D6D);
  static const Color warning = Color(0xFFFFB703);
  static const Color textPrimary = Color(0xFFE8FFF2);
  static const Color textSecondary = Color(0xFF7FA692);

  static ThemeData build() {
    return ThemeData(
      useMaterial3: true,
      brightness: Brightness.dark,
      scaffoldBackgroundColor: bgDeep,
      colorScheme: const ColorScheme.dark(
        primary: neonGreen,
        secondary: neonBright,
        surface: bgSurface,
        error: danger,
        onPrimary: bgDeep,
        onSurface: textPrimary,
      ),
      appBarTheme: const AppBarTheme(
        backgroundColor: bgDeep,
        foregroundColor: textPrimary,
        elevation: 0,
        centerTitle: false,
      ),
      cardTheme: CardThemeData(
        color: bgCard,
        elevation: 0,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(18),
          side: BorderSide(color: neonGreen.withValues(alpha: 0.18)),
        ),
      ),
      inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: bgSurface,
        hintStyle: const TextStyle(color: textSecondary),
        labelStyle: const TextStyle(color: textSecondary),
        border: OutlineInputBorder(
          borderRadius: BorderRadius.circular(14),
          borderSide: BorderSide(color: neonGreen.withValues(alpha: 0.25)),
        ),
        enabledBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(14),
          borderSide: BorderSide(color: neonGreen.withValues(alpha: 0.25)),
        ),
        focusedBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(14),
          borderSide: const BorderSide(color: neonGreen, width: 1.6),
        ),
      ),
      elevatedButtonTheme: ElevatedButtonThemeData(
        style: ElevatedButton.styleFrom(
          backgroundColor: neonGreen,
          foregroundColor: bgDeep,
          disabledBackgroundColor: bgSurface,
          disabledForegroundColor: textSecondary,
          padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 14),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(14),
          ),
          textStyle: const TextStyle(
            fontWeight: FontWeight.w700,
            fontSize: 15,
            letterSpacing: 0.4,
          ),
        ),
      ),
    );
  }
}
