import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'package:kanalib_desktop/src/app.dart';
import 'package:kanalib_desktop/src/rust/api/types.dart';
import 'package:kanalib_desktop/src/state/app_controller.dart';
import 'package:kanalib_desktop/src/views/detail_view.dart';
import 'package:kanalib_desktop/src/views/inspector_panel.dart';
import 'package:kanalib_desktop/src/views/organize_workspace.dart';

import 'app_controller_test.dart' as fixtures;

void main() {
  group('Phase 2B organize workspace', () {
    testWidgets('Ctrl+B toggles organize mode and runs batch actions', (
      tester,
    ) async {
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[_wallItem('a'), _wallItem('b'), _wallItem('c')],
      );
      final controller = await _pumpShell(tester, backend);

      expect(PaintingBinding.instance.imageCache.maximumSizeBytes, 256 << 20);
      expect(controller.organizeMode, isFalse);
      expect(find.byType(OrganizeWorkspace), findsNothing);

      await _sendCtrlB(tester);
      expect(controller.organizeMode, isTrue);
      expect(find.byType(OrganizeWorkspace), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('organize-batch-bar')),
        findsNothing,
      );

      await tester.tap(find.byKey(const ValueKey<String>('organize-item-a')));
      await tester.pumpAndSettle();
      expect(controller.organizeSelection, hasLength(1));
      expect(
        find.byKey(const ValueKey<String>('organize-batch-bar')),
        findsOneWidget,
      );

      await tester.tap(
        find.byKey(const ValueKey<String>('organize-batch-favorite')),
      );
      await tester.pumpAndSettle();
      expect(backend.log, contains('batchSetFavorite'));
      expect(
        controller.items.firstWhere((item) => item.id == 'a').favorite,
        isTrue,
      );

      await tester.tap(
        find.byKey(const ValueKey<String>('organize-select-all')),
      );
      await tester.pumpAndSettle();
      expect(controller.organizeSelection, hasLength(3));

      await tester.tap(
        find.byKey(const ValueKey<String>('organize-batch-trash')),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('确定将选中的 3 张图片'), findsOneWidget);
      expect(backend.log.where((entry) => entry == 'moveToTrash'), isEmpty);

      await tester.tap(
        find.byKey(const ValueKey<String>('organize-trash-confirm')),
      );
      await tester.pumpAndSettle();
      expect(backend.log, contains('moveToTrash'));
      expect(controller.items, isEmpty);
      expect(controller.organizeSelection, isEmpty);

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(controller.organizeMode, isFalse);
      expect(find.byType(OrganizeWorkspace), findsNothing);
    });

    testWidgets('home wall keeps zero checkboxes outside organize mode', (
      tester,
    ) async {
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[_wallItem('a'), _wallItem('b')],
      );
      await _pumpShell(tester, backend);

      expect(find.byType(Checkbox), findsNothing);
      expect(find.byType(OrganizeWorkspace), findsNothing);
      expect(
        find.byKey(const ValueKey<String>('organize-batch-bar')),
        findsNothing,
      );
    });

    testWidgets('command palette exposes organize mode and manual albums', (
      tester,
    ) async {
      final item = _wallItem('a');
      final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[item]);
      backend.collectionNames[3] = '旅行';
      backend.collectionPaths[3] = <String>{item.path};
      await _pumpShell(tester, backend);

      await _sendCtrlK(tester);
      await tester.enterText(find.byType(TextField), '批量整理');
      await tester.pumpAndSettle();
      expect(find.text('进入批量整理模式 (Ctrl+B)'), findsOneWidget);

      await tester.enterText(find.byType(TextField), '旅行');
      await tester.pumpAndSettle();
      expect(find.text('手动相册'), findsOneWidget);
      expect(
        find.descendant(of: find.byType(ListView), matching: find.text('旅行')),
        findsOneWidget,
      );
    });
  });

  group('Phase 2B inspector edit toggle', () {
    testWidgets('defaults to read-only and enables clean editing controls', (
      tester,
    ) async {
      final item = _wallItem('a');
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[item, _wallItem('b')],
      );
      backend.collectionNames[7] = '旅行';
      backend.collectionPaths[7] = <String>{};
      final controller = await _pumpShell(tester, backend);

      controller.selectItem(controller.items.firstWhere((e) => e.id == 'a'));
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.keyI);
      await tester.pumpAndSettle();

      expect(find.byType(InspectorPanel), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('inspector-edit-toggle')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey<String>('inspector-tag-field')),
        findsNothing,
      );
      expect(find.byIcon(Icons.star_rounded), findsNothing);

      await tester.tap(
        find.byKey(const ValueKey<String>('inspector-edit-toggle')),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey<String>('inspector-tag-field')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey<String>('inspector-star-5')),
        findsOneWidget,
      );

      await tester.tap(
        find.byKey(const ValueKey<String>('inspector-edit-favorite')),
      );
      await tester.pumpAndSettle();
      expect(backend.log, contains('setFavorite'));
      expect(controller.selectedItem?.favorite, isTrue);

      await tester.tap(find.byKey(const ValueKey<String>('inspector-star-4')));
      await tester.pumpAndSettle();
      expect(backend.log, contains('setStar'));
      expect(controller.selectedItem?.star, 4);

      await tester.enterText(
        find.byKey(const ValueKey<String>('inspector-tag-field')),
        '手动标签',
      );
      await tester.tap(find.byKey(const ValueKey<String>('inspector-tag-add')));
      await tester.pumpAndSettle();
      expect(backend.log, contains('addTag'));
      expect(
        controller.selectedItem?.tags.map((tag) => tag.name),
        contains('手动标签'),
      );

      await tester.tap(find.byKey(const ValueKey<String>('inspector-album-7')));
      await tester.pumpAndSettle();
      expect(backend.log, contains('addAssetsToCollection'));

      await tester.tap(
        find.byKey(const ValueKey<String>('inspector-edit-toggle')),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey<String>('inspector-tag-field')),
        findsNothing,
      );
      expect(find.byIcon(Icons.star_rounded), findsNothing);
    });
  });

  group('Phase 2B detail guards', () {
    testWidgets('>100MP image shows the load-original guard', (tester) async {
      final huge = _wallItem(
        'huge',
        width: 20000,
        height: 6000,
        thumb256: 'C:\\library\\huge-thumb.jpg',
      );
      final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[huge]);
      final controller = await _pumpShell(tester, backend);

      controller.openDetailItem(controller.items.single);
      await tester.pumpAndSettle();

      expect(find.byType(DetailView), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('detail-huge-load')),
        findsOneWidget,
      );
      expect(find.textContaining('超大图'), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey<String>('detail-huge-load')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey<String>('detail-huge-load')),
        findsNothing,
      );
    });

    testWidgets('video assets render a system-player fallback', (tester) async {
      final video = _wallItem(
        'clip',
        path: 'C:\\library\\clip.mp4',
        width: 1920,
        height: 1080,
      );
      final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[video]);
      final controller = await _pumpShell(tester, backend);

      controller.openDetailItem(controller.items.single);
      await tester.pumpAndSettle();

      expect(
        find.byKey(const ValueKey<String>('detail-video-open')),
        findsOneWidget,
      );
      expect(find.text('用系统播放器打开'), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey<String>('detail-video-open')));
      await tester.pumpAndSettle();
      expect(backend.log, contains('openExternally:C:\\library\\clip.mp4'));
    });
  });

  group('Phase 2B collections', () {
    test(
      'collection CRUD and wall filter are wired through the controller',
      () async {
        final backend = fixtures.FakeLibraryBackend(
          items: <WallItemDto>[_wallItem('a'), _wallItem('b')],
        );
        final controller = AppController(backend, autoPoll: false);
        addTearDown(controller.dispose);
        await controller.init();

        final created = await controller.createCollection('旅行');
        expect(created, isNotNull);
        expect(controller.collections, hasLength(1));
        expect(backend.log, contains('createCollection'));

        final path = controller.items.firstWhere((item) => item.id == 'a').path;
        await controller.addPathsToCollection(created!.id, <String>[path]);
        expect(controller.collections.single.count, BigInt.one);
        expect(backend.log, contains('addAssetsToCollection'));

        await controller.openCollection(controller.collections.single);
        expect(backend.lastQuery?.collectionId, created.id);
        expect(controller.items.map((item) => item.id), <String>['a']);

        await controller.renameCollection(created.id, '周末');
        expect(controller.collections.single.name, '周末');
        expect(backend.log, contains('renameCollection'));

        await controller.deleteCollection(created.id);
        expect(controller.collections, isEmpty);
        expect(controller.activeCollectionId, isNull);
        expect(backend.log, contains('deleteCollection'));
        expect(controller.items, hasLength(2));
      },
    );
  });
}

Future<void> _sendCtrlB(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyB);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

Future<void> _sendCtrlK(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

Future<AppController> _pumpShell(
  WidgetTester tester,
  fixtures.FakeLibraryBackend backend,
) async {
  await tester.binding.setSurfaceSize(const Size(1280, 800));
  addTearDown(() async {
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.binding.setSurfaceSize(null);
  });

  await tester.pumpWidget(
    KanalibDesktopApp(backend: backend, enableWindowChrome: false),
  );
  final scope = tester.widget<DesktopShellScope>(
    find.byType(DesktopShellScope),
  );
  final controller = scope.controller;
  for (var attempt = 0; attempt < 20; attempt += 1) {
    if (!controller.isInitializing && controller.summary != null) break;
    await tester.pump(const Duration(milliseconds: 20));
  }
  await tester.pumpAndSettle();
  return controller;
}

WallItemDto _wallItem(
  String id, {
  String? path,
  int width = 1920,
  int height = 1080,
  String? thumb256,
  String? thumb512,
}) {
  return WallItemDto(
    id: id,
    path: path ?? 'C:\\library\\$id.jpg',
    title: id,
    width: width,
    height: height,
    group: '',
    rating: '',
    star: 0,
    favorite: false,
    bytes: BigInt.from(1024),
    mtime: BigInt.from(1700000000),
    thumb256: thumb256,
    thumb512: thumb512,
    tags: const <TagItemDto>[],
    metadataJson: '{}',
    libraryRoot: 'C:\\library',
  );
}
