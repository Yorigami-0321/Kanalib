import 'dart:ui' as ui;

import 'package:material_ui/material_ui.dart';

/// Shared inspector width; floating chrome offsets derive from this.
const double kInspectorWidth = 300;

/// The dark gallery palette shared by the wall and detail views.
abstract final class KanalibColors {
  static const canvas = Color(0xFF070707);
  static const surface = Color(0xFF0C0C0C);
  static const elevated = Color(0xFF161616);
  static const hairline = Color(0x14F7F4EE);
  static const ink = Color(0xFFF7F4EE);
  static const muted = Color(0x8CF7F4EE);
  static const accent = Color(0xFF8F8F92);
  static const favorite = Color(0xFFF46B7A);
  static const favoriteRose = favorite;
  static const star = Color(0xFFF5C451);
  static const starGold = star;

  static const ratingG = Color(0xFF62D6A3);
  static const ratingS = Color(0xFF7C9CFF);
  static const ratingQ = Color(0xFFF5C451);
  static const ratingE = Color(0xFFF46B7A);

  /// Hairline against the obsidian canvas, used inside frosted surfaces.
  static const hairlineStrong = Color(0x1FF7F4EE);

  static Color rating(String value) {
    switch (value.trim().toUpperCase()) {
      case 'G':
        return ratingG;
      case 'S':
        return ratingS;
      case 'Q':
        return ratingQ;
      case 'E':
        return ratingE;
      default:
        return muted;
    }
  }

  static String ratingLabel(String value) {
    const labels = <String, String>{
      'G': 'G 一般',
      'S': 'S 敏感',
      'Q': 'Q 可疑',
      'E': 'E 成人',
    };
    final trimmed = value.trim().toUpperCase();
    return labels[trimmed] ?? (trimmed.isEmpty ? '未分级' : trimmed);
  }
}

/// A small frosted-glass surface used by the floating HUDs.
class FrostedSurface extends StatelessWidget {
  const FrostedSurface({
    super.key,
    required this.child,
    this.borderRadius = const BorderRadius.all(Radius.circular(16)),
    this.blur = 18,
    this.padding,
    this.tint = const Color(0xB80C0C0C),
    this.borderColor = const Color(0x1AF7F4EE),
    this.boxShadow,
  });

  final Widget child;
  final BorderRadius borderRadius;
  final double blur;
  final EdgeInsetsGeometry? padding;
  final Color tint;
  final Color borderColor;
  final List<BoxShadow>? boxShadow;

  @override
  Widget build(BuildContext context) {
    return Container(
      decoration: BoxDecoration(
        borderRadius: borderRadius,
        boxShadow: boxShadow,
      ),
      child: ClipRRect(
        borderRadius: borderRadius,
        child: BackdropFilter(
          filter: ui.ImageFilter.blur(sigmaX: blur, sigmaY: blur),
          child: Container(
            padding: padding,
            decoration: BoxDecoration(
              color: tint,
              borderRadius: borderRadius,
              border: Border.all(color: borderColor),
            ),
            child: child,
          ),
        ),
      ),
    );
  }
}

/// Builds the application's dark, CJK-friendly Material theme.
ThemeData buildKanalibTheme() {
  const fallback = <String>[
    'Microsoft YaHei UI',
    'Microsoft YaHei',
    'Segoe UI',
  ];

  const scheme = ColorScheme.dark(
    primary: KanalibColors.accent,
    onPrimary: Color(0xFF081022),
    secondary: KanalibColors.star,
    onSecondary: Color(0xFF1A1404),
    surface: KanalibColors.surface,
    onSurface: KanalibColors.ink,
    error: KanalibColors.favorite,
    onError: Color(0xFF21070A),
  );

  const textTheme = TextTheme(
    headlineLarge: TextStyle(
      color: KanalibColors.ink,
      fontSize: 30,
      fontWeight: FontWeight.w600,
      letterSpacing: -0.6,
    ),
    headlineMedium: TextStyle(
      color: KanalibColors.ink,
      fontSize: 24,
      fontWeight: FontWeight.w600,
      letterSpacing: -0.3,
    ),
    headlineSmall: TextStyle(
      color: KanalibColors.ink,
      fontSize: 20,
      fontWeight: FontWeight.w600,
    ),
    titleLarge: TextStyle(
      color: KanalibColors.ink,
      fontSize: 18,
      fontWeight: FontWeight.w600,
    ),
    titleMedium: TextStyle(
      color: KanalibColors.ink,
      fontSize: 15,
      fontWeight: FontWeight.w600,
    ),
    titleSmall: TextStyle(
      color: KanalibColors.ink,
      fontSize: 13,
      fontWeight: FontWeight.w600,
    ),
    bodyLarge: TextStyle(color: KanalibColors.ink, fontSize: 15, height: 1.45),
    bodyMedium: TextStyle(color: KanalibColors.ink, fontSize: 13, height: 1.45),
    bodySmall: TextStyle(color: KanalibColors.muted, fontSize: 12, height: 1.4),
    labelLarge: TextStyle(
      color: KanalibColors.ink,
      fontSize: 13,
      fontWeight: FontWeight.w600,
    ),
    labelMedium: TextStyle(
      color: KanalibColors.muted,
      fontSize: 11,
      fontWeight: FontWeight.w600,
      letterSpacing: 0.4,
    ),
    labelSmall: TextStyle(
      color: KanalibColors.muted,
      fontSize: 10,
      letterSpacing: 0.5,
    ),
  );

  return ThemeData(
    useMaterial3: true,
    brightness: Brightness.dark,
    fontFamily: 'Segoe UI',
    fontFamilyFallback: fallback,
    scaffoldBackgroundColor: KanalibColors.canvas,
    canvasColor: KanalibColors.canvas,
    cardColor: KanalibColors.surface,
    dividerColor: KanalibColors.hairline,
    colorScheme: scheme,
    textTheme: textTheme,
    splashFactory: NoSplash.splashFactory,
    visualDensity: VisualDensity.standard,
    iconTheme: const IconThemeData(color: KanalibColors.ink, size: 20),
    tooltipTheme: TooltipThemeData(
      decoration: BoxDecoration(
        color: const Color(0xEE1F1F26),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: KanalibColors.hairline),
      ),
      textStyle: const TextStyle(color: KanalibColors.ink, fontSize: 12),
      waitDuration: const Duration(milliseconds: 360),
    ),
    focusColor: KanalibColors.accent.withValues(alpha: 0.18),
    hoverColor: KanalibColors.ink.withValues(alpha: 0.06),
    highlightColor: KanalibColors.ink.withValues(alpha: 0.04),
  );
}
