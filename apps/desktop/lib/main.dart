import 'dart:async';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:material_ui/material_ui.dart';

import 'src/app.dart';
import 'src/desktop/window_shell.dart';
import 'src/rust/frb_generated.dart';
import 'src/state/library_backend.dart';
import 'src/theme/kanalib_theme.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();

  DesktopWindowLifecycle? lifecycle;
  try {
    await RustLib.init(
      externalLibrary: ExternalLibrary.open('kanalib_ffi.dll'),
    );
    const backend = FrbLibraryBackend();
    await backend.initLibrary();
    lifecycle = await DesktopWindowLifecycle.attach(
      backend: backend,
      onShutdown: backend.shutdownLibrary,
    );
    runApp(const KanalibDesktopApp(backend: backend));
    lifecycle.show();
  } catch (error, stack) {
    debugPrint('Kanalib bootstrap failed: $error\n$stack');
    runApp(BootstrapErrorApp(message: '$error'));
    lifecycle?.show();
  }
}

/// Minimal dark error surface shown when the native library cannot start.
class BootstrapErrorApp extends StatelessWidget {
  const BootstrapErrorApp({super.key, required this.message});

  final String message;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      debugShowCheckedModeBanner: false,
      title: 'Kanalib',
      theme: buildKanalibTheme(),
      home: Scaffold(
        backgroundColor: KanalibColors.canvas,
        body: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 720),
            child: Padding(
              padding: const EdgeInsets.all(32),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  const Icon(
                    Icons.error_outline_rounded,
                    color: Color(0xFFFF8FA3),
                    size: 38,
                  ),
                  const SizedBox(height: 16),
                  const Text(
                    'Kanalib 启动失败',
                    style: TextStyle(
                      color: KanalibColors.ink,
                      fontSize: 22,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: 10),
                  const Text(
                    '请确认 kanalib_ffi.dll 已与可执行文件放在同一目录。',
                    style: TextStyle(color: KanalibColors.muted, fontSize: 13),
                  ),
                  const SizedBox(height: 18),
                  SelectableText(
                    message,
                    style: const TextStyle(
                      color: Color(0xFFFFC2CC),
                      fontSize: 12,
                      height: 1.5,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
