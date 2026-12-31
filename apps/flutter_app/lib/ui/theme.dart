import 'package:material_ui/material_ui.dart';

/// Cores e letra iguais às da versão web (`apps/web/src/styles.css`).
class NexoraColors extends ThemeExtension<NexoraColors> {
  final Color ground, surface, ink, soft, line, blue, onBlue, mango, danger;
  const NexoraColors({
    required this.ground,
    required this.surface,
    required this.ink,
    required this.soft,
    required this.line,
    required this.blue,
    required this.onBlue,
    required this.mango,
    required this.danger,
  });

  static const light = NexoraColors(
    ground: Color(0xffdfe8fb), surface: Color(0xffffffff), ink: Color(0xff131f4a), soft: Color(0xff48557f), //
    line: Color(0xffb9c8ec), blue: Color(0xff1d3fc4), onBlue: Color(0xffffffff), mango: Color(0xffffc22e),
    danger: Color(0xffa8203a),
  );
  static const dark = NexoraColors(
    ground: Color(0xff0f1838), surface: Color(0xff1a2650), ink: Color(0xffe8eeff), soft: Color(0xffa9b6de), //
    line: Color(0xff34437a), blue: Color(0xff8fa9ff), onBlue: Color(0xff0f1838), mango: Color(0xffb97f00),
    danger: Color(0xffff9dad),
  );

  static NexoraColors of(BuildContext context) => Theme.of(context).extension<NexoraColors>()!;

  @override
  NexoraColors copyWith() => this;
  @override
  NexoraColors lerp(NexoraColors? other, double t) => t < 0.5 || other == null ? this : other;
}

const weight600 = [FontVariation('wght', 600)];

ThemeData nexoraTheme(Brightness brightness) {
  final c = brightness == Brightness.light ? NexoraColors.light : NexoraColors.dark;
  final scheme = ColorScheme.fromSeed(seedColor: c.blue, brightness: brightness).copyWith(
    primary: c.blue,
    onPrimary: c.onBlue,
    surface: c.ground,
    onSurface: c.ink,
    onSurfaceVariant: c.soft,
    outline: c.line,
    error: c.danger,
  );
  TextStyle text(double size, {bool strong = false, double height = 1.4}) => TextStyle(
    fontFamily: 'Gabarito',
    fontSize: size,
    height: height,
    color: c.ink,
    fontWeight: strong ? FontWeight.w600 : FontWeight.w400,
    fontVariations: strong ? weight600 : null,
  );
  final button = text(17, strong: true).copyWith(color: null);
  final shape = RoundedRectangleBorder(borderRadius: BorderRadius.circular(10));
  return ThemeData(
    colorScheme: scheme,
    scaffoldBackgroundColor: c.ground,
    extensions: [c],
    textTheme: TextTheme(
      headlineLarge: text(31, strong: true, height: 1.1),
      titleLarge: text(24, strong: true, height: 1.2),
      titleMedium: text(20, strong: true, height: 1.2),
      bodyLarge: text(17),
      bodyMedium: text(17),
      labelLarge: button,
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(minimumSize: const Size(48, 50), shape: shape, textStyle: button),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        minimumSize: const Size(48, 50),
        shape: shape,
        textStyle: button,
        side: BorderSide(color: c.blue, width: 2),
      ),
    ),
    textButtonTheme: TextButtonThemeData(style: TextButton.styleFrom(minimumSize: const Size(48, 48), textStyle: button)),
    inputDecorationTheme: InputDecorationTheme(
      labelStyle: TextStyle(color: c.soft),
      enabledBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(10),
        borderSide: BorderSide(color: c.line, width: 2),
      ),
      border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
    ),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: c.surface,
      modalBackgroundColor: c.surface,
      shape: const RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(18))),
    ),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      backgroundColor: c.ink,
      contentTextStyle: text(17).copyWith(color: c.ground),
    ),
  );
}
