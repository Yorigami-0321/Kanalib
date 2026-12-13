import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'package:kanalib_desktop/src/app.dart';
import 'package:kanalib_desktop/src/rust/api/types.dart';
import 'package:kanalib_desktop/src/state/app_controller.dart';
import 'package:kanalib_desktop/src/views/sidebar.dart';
import 'package:kanalib_desktop/src/views/status_pill.dart';

import 'app_controller_test.dart' as fixtures;

void main() {
  group('Phase 1B settings center', () {
    testWidgets('Ctrl+, opens settings, all five tabs render, Esc closes', (
      tester,
    ) async {
      final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[]);
      final controller = await _pumpShell(tester, backend);

      expect(find.byKey(const ValueKey<String>('status-pill')), findsNothing);

      await _sendCtrlComma(tester);
      expect(controller.settingsOpen, isTrue);
      expect(
        find.byKey(const ValueKey<String>('settings-center')),
        findsOneWidget,
      );
      expect(find.text('本地图库'), findsOneWidget);
      expect(tester.takeException(), isNull);

      const expectedContent = <String>[
        '排除 glob（每行一个）',
        '规则文件',
        '缩略图缓存',
        '数据路径',
      ];
      for (var tab = 1; tab < 5; tab += 1) {
        await tester.tap(
          find.byKey(ValueKey<String>('settings-tab-$tab')),
        );
        await tester.pumpAndSettle();
        expect(find.text(expectedContent[tab - 1]), findsOneWidget);
        expect(tester.takeException(), isNull);
      }

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(controller.settingsOpen, isFalse);
      expect(find.byKey(const ValueKey<String>('settings-center')), findsNothing);
    });

    testWidgets('sidebar keeps the web rail and only about links settings', (
      tester,
    ) async {
      final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[]);
      final controller = await _pumpShell(tester, backend);

      expect(tester.getSize(find.byType(Sidebar)).width, 156);
      expect(
        find.byKey(const ValueKey<String>('about-open-settings')),
        findsNothing,
      );
      expect(find.byTooltip('设置'), findsNothing);

      await tester.tap(find.byIcon(Icons.info_outline_rounded));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey<String>('about-open-settings')),
        findsOneWidget,
      );
      expect(find.byType(Sidebar), findsOneWidget);
      expect(tester.getSize(find.byType(Sidebar)).width, 156);

      await tester.tap(
        find.byKey(const ValueKey<String>('about-open-settings')),
      );
      await tester.pumpAndSettle();
      expect(controller.settingsOpen, isTrue);
      expect(
        find.byKey(const ValueKey<String>('settings-center')),
        findsOneWidget,
      );
    });
  });

  group('Phase 1B status pill', () {
    testWidgets('is absent when idle and appears for scan, error, restore', (
      tester,
    ) async {
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[_wallItem('a')],
      );
      final controller = AppController(backend, autoPoll: false);
      addTearDown(controller.dispose);
      await controller.init();

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AnimatedBuilder(
              animation: controller,
              builder: (context, child) =>
                  StatusPill(controller: controller),
            ),
          ),
        ),
      );
      expect(find.byKey(const ValueKey<String>('status-pill')), findsNothing);

      backend.scanning = true;
      await controller.pollScanStatus();
      await tester.pump();
      expect(
        find.byKey(const ValueKey<String>('status-pill')),
        findsOneWidget,
      );
      expect(find.textContaining('扫描中'), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('status-pill-stop')),
        findsOneWidget,
      );

      backend.scanning = false;
      backend.statusLastError = '打标服务不可用';
      await controller.pollScanStatus();
      await tester.pump();
      expect(find.text('重试'), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('status-pill-retry')),
        findsOneWidget,
      );

      backend.statusLastError = null;
      backend.statusPendingRestoreHint = '重启后将应用备份';
      await controller.pollScanStatus();
      await tester.pump();
      expect(find.text('取消'), findsOneWidget);
      expect(
        find.byKey(
          const ValueKey<String>('status-pill-cancel-restore'),
        ),
        findsOneWidget,
      );

      backend.statusPendingRestoreHint = null;
      await controller.pollScanStatus();
      await tester.pump();
      expect(find.byKey(const ValueKey<String>('status-pill')), findsNothing);
    });
  });

  group('Phase 1B search history and smart collections', () {
    test('search history persists ten entries and clears', () async {
      final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[]);
      final controller = AppController(backend, autoPoll: false);
      addTearDown(controller.dispose);
      await controller.init();

      for (var index = 0; index < 12; index += 1) {
        await controller.recordSearchHistory('query-$index');
      }
      expect(controller.searchHistory, hasLength(10));
      expect(controller.searchHistory.first, 'query-11');
      expect(controller.searchHistory.last, 'query-2');
      expect(backend.settings['search.history'], isNotNull);

      final restored = AppController(backend, autoPoll: false);
      addTearDown(restored.dispose);
      await restored.init();
      expect(restored.searchHistory, hasLength(10));
      expect(restored.searchHistory.first, 'query-11');

      await restored.clearSearchHistory();
      expect(restored.searchHistory, isEmpty);
      expect(backend.settings['search.history'], '[]');
    });

    test('saves, pins, applies and deletes the current smart collection', () async {
      final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[]);
      final controller = AppController(backend, autoPoll: false);
      addTearDown(controller.dispose);
      await controller.init();

      await controller.setSearchQuery('cat');
      await controller.setFilterKind('untagged');
      await controller.saveCurrentAsSmartCollection('未打标猫');

      expect(controller.savedSearches, hasLength(1));
      final saved = controller.savedSearches.single;
      expect(saved.name, '未打标猫');
      expect(saved.query, 'cat');
      expect(saved.filterKind, 'untagged');
      expect(backend.log, contains('saveSavedSearch'));

      await controller.clearFiltersAndSort();
      expect(controller.searchQuery, isEmpty);
      expect(controller.filterKind, 'all');

      await controller.applySmartCollection(saved);
      expect(controller.searchQuery, 'cat');
      expect(controller.filterKind, 'untagged');
      expect(backend.lastQuery?.q, 'cat');
      expect(backend.lastQuery?.filterKind, 'untagged');

      await controller.togglePinSmartCollection(saved);
      expect(controller.savedSearches.single.pinned, isTrue);

      await controller.deleteSmartCollection('${saved.id}');
      expect(controller.savedSearches, isEmpty);
      expect(backend.log, contains('deleteSavedSearch'));
    });
  });
}

Future<void> _sendCtrlComma(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.comma);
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

WallItemDto _wallItem(String id) {
  return WallItemDto(
    id: id,
    path: 'C:\\library\\$id.jpg',
    title: id,
    width: 1920,
    height: 1080,
    group: '',
    rating: '',
    star: 0,
    favorite: false,
    bytes: BigInt.from(1024),
    mtime: BigInt.from(1700000000),
    tags: const <TagItemDto>[],
    metadataJson: '{}',
    libraryRoot: 'C:\\library',
  );
}
