import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:kanalib_desktop/src/rust/api/types.dart';
import 'package:kanalib_desktop/src/wall/image_pool.dart';

void main() {
  testWidgets('clear disposes every cached GPU image', (tester) async {
    await tester.runAsync(() async {
      final dir = await Directory.systemTemp.createTemp('kanalib-pool-clear');
      addTearDown(() => dir.delete(recursive: true));
      final item = await _writePngItem(dir, 'image.png');
      final pool = WallImagePool();
      addTearDown(pool.dispose);

      final image = await pool.load(item, 'original');
      expect(image, isNotNull);
      expect(pool.cacheCount, 1);
      expect(image!.debugDisposed, isFalse);

      pool.clear();
      expect(pool.cacheCount, 0);
      expect(pool.cacheBytes, 0);
      expect(image.debugDisposed, isTrue);
    });
  });

  testWidgets('dispose releases cached images and inflight work', (
    tester,
  ) async {
    await tester.runAsync(() async {
      final dir = await Directory.systemTemp.createTemp('kanalib-pool-dispose');
      addTearDown(() => dir.delete(recursive: true));
      final item = await _writePngItem(dir, 'image.png');
      final pool = WallImagePool();

      final image = await pool.load(item, 't512');
      expect(image, isNotNull);
      expect(image!.debugDisposed, isFalse);

      pool.dispose();
      expect(image.debugDisposed, isTrue);
    });
  });

  testWidgets(
    'resolvePath falls back to the original when thumbs are missing',
    (tester) async {
      await tester.runAsync(() async {
        final dir = await Directory.systemTemp.createTemp(
          'kanalib-pool-fallback',
        );
        addTearDown(() => dir.delete(recursive: true));
        final item = await _writePngItem(
          dir,
          'original.png',
          thumb256: '${dir.path}${Platform.pathSeparator}missing-256.png',
          thumb512: '${dir.path}${Platform.pathSeparator}missing-512.png',
        );
        final pool = WallImagePool();
        addTearDown(pool.dispose);

        expect(pool.resolvePath(item, 't256'), item.path);
        expect(pool.resolvePath(item, 't512'), item.path);
        expect(pool.resolvePath(item, 'original'), item.path);

        final image = await pool.load(item, 't256');
        expect(image, isNotNull);
        expect(pool.cacheCount, 1);
      });
    },
  );
}

Future<WallItemDto> _writePngItem(
  Directory dir,
  String name, {
  String? thumb256,
  String? thumb512,
}) async {
  final file = File('${dir.path}${Platform.pathSeparator}$name');
  await file.writeAsBytes(await _pngBytes());
  return WallItemDto(
    id: file.path,
    path: file.path,
    title: name,
    width: 4,
    height: 4,
    group: '',
    rating: '',
    star: 0,
    favorite: false,
    bytes: BigInt.from(await file.length()),
    mtime: BigInt.zero,
    thumb256: thumb256,
    thumb512: thumb512,
    tags: const <TagItemDto>[],
    metadataJson: '{}',
    libraryRoot: dir.path,
  );
}

Future<Uint8List> _pngBytes() async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  canvas.drawRect(
    const ui.Rect.fromLTWH(0, 0, 4, 4),
    ui.Paint()..color = const ui.Color(0xFF33AA77),
  );
  final picture = recorder.endRecording();
  final image = await picture.toImage(4, 4);
  final data = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  picture.dispose();
  return data!.buffer.asUint8List();
}
