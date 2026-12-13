import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'package:kanalib_desktop/src/app.dart';
import 'package:kanalib_desktop/src/rust/api/types.dart';
import 'package:kanalib_desktop/src/state/app_controller.dart';
import 'package:kanalib_desktop/src/views/compare_view.dart';
import 'package:kanalib_desktop/src/views/dedup_workspace.dart';
import 'package:kanalib_desktop/src/views/organize_workspace.dart';
import 'package:kanalib_desktop/src/views/similar_view.dart';

import 'app_controller_test.dart' as fixtures;

void main() {
  group('Phase 3B dedup workspace', () {
    testWidgets(
      'Ctrl+Shift+D, kind toggle, debounced threshold, protected badge, '
      'trash confirmation and Esc close',
      (tester) async {
        final a = _wallItem('a');
        final b = _wallItem('b', width: 1280, height: 720, bytes: 2048);
        final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[a, b]);
        backend.dedupGroups = <DedupGroupDto>[
          _group(
            key: 'exact-a',
            kind: 'exact',
            items: <DedupItemDto>[_dedupItem(a, keeper: true), _dedupItem(b)],
          ),
          _group(
            key: 'similar-a',
            kind: 'similar',
            items: <DedupItemDto>[
              _dedupItem(a, keeper: true, distance: 0),
              _dedupItem(b, distance: 5, protected: true),
            ],
          ),
        ];
        final controller = await _pumpShell(tester, backend);

        await _sendCtrlShiftD(tester);
        expect(controller.dedupOpen, isTrue);
        expect(find.byType(DedupWorkspace), findsOneWidget);
        expect(find.text('去重中心'), findsOneWidget);
        expect(controller.similarOpen, isFalse);
        expect(controller.compareOpen, isFalse);

        await tester.tap(
          find.byKey(const ValueKey<String>('dedup-kind-similar')),
        );
        await tester.pumpAndSettle();
        expect(
          find.byKey(const ValueKey<String>('dedup-threshold-slider')),
          findsOneWidget,
        );
        expect(find.text('相似图片'), findsWidgets);

        backend.previewThresholds.clear();
        await tester.drag(
          find.byKey(const ValueKey<String>('dedup-threshold-slider')),
          const Offset(64, 0),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 250));
        expect(backend.previewThresholds, isEmpty);
        await tester.pump(const Duration(milliseconds: 80));
        expect(backend.previewThresholds, isNotEmpty);
        expect(
          find.byKey(const ValueKey<String>('dedup-threshold-preview')),
          findsOneWidget,
        );

        await tester.tap(
          find.byKey(const ValueKey<String>('dedup-group-similar-a')),
        );
        await tester.pumpAndSettle();
        expect(
          find.byKey(const ValueKey<String>('dedup-protected-b')),
          findsOneWidget,
        );
        expect(
          find.descendant(
            of: find.byKey(const ValueKey<String>('dedup-protected-b')),
            matching: find.text('受保护'),
          ),
          findsOneWidget,
        );

        await tester.tap(
          find.byKey(const ValueKey<String>('dedup-batch-trash')),
        );
        await tester.pumpAndSettle();
        expect(find.textContaining('1 个重复组'), findsOneWidget);
        expect(find.textContaining('1 个非保留文件'), findsOneWidget);
        expect(find.textContaining('预计可释放 1.00 KB'), findsOneWidget);
        expect(
          backend.log.where((entry) => entry.startsWith('trash')).length,
          0,
        );

        await tester.tap(
          find.byKey(const ValueKey<String>('dedup-batch-trash-cancel')),
        );
        await tester.pumpAndSettle();

        // Esc must still close the workspace while the search field has focus.
        await tester.enterText(
          find.byKey(const ValueKey<String>('dedup-search')),
          'a',
        );
        await tester.pumpAndSettle();
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        expect(controller.dedupOpen, isFalse);
        expect(find.byType(DedupWorkspace), findsNothing);
      },
    );
  });

  group('Phase 3B similar view', () {
    testWidgets('renders matches and opens CompareView', (tester) async {
      final anchor = _wallItem('anchor');
      final match = _wallItem('match', width: 1280, height: 720, bytes: 4096);
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[anchor, match],
      );
      backend.similarMatches = <SimilarMatchDto>[
        SimilarMatchDto(item: match, distance: 5),
      ];
      final controller = await _pumpShell(tester, backend);

      controller.openSimilar(anchor);
      await tester.pumpAndSettle();

      expect(find.byType(SimilarView), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('similar-match-match')),
        findsOneWidget,
      );
      expect(find.text('距离 5'), findsOneWidget);

      await tester.tap(
        find.byKey(const ValueKey<String>('similar-compare-match')),
      );
      await tester.pumpAndSettle();

      expect(controller.similarOpen, isTrue);
      expect(controller.compareItems, hasLength(2));
      expect(find.byType(CompareView), findsOneWidget);
      expect(find.byType(SimilarView), findsOneWidget);
    });
  });

  group('Phase 3B compare view', () {
    testWidgets(
      'synchronizes zoom and pan, highlights diffs, bounds decode size and '
      'evicts full-res providers',
      (tester) async {
        final a = _wallItem('a', width: 1920, height: 1080, bytes: 8192);
        final b = _wallItem('b', width: 1280, height: 720, bytes: 2048);
        final backend = fixtures.FakeLibraryBackend(items: <WallItemDto>[a, b]);
        final controller = await _pumpShell(tester, backend);

        controller.openCompare(<WallItemDto>[a, b]);
        await tester.pumpAndSettle();
        expect(find.byType(CompareView), findsOneWidget);

        Matrix4 transformOf(String id) {
          return tester
              .widget<Transform>(
                find.byKey(ValueKey<String>('compare-transform-$id')),
              )
              .transform;
        }

        expect(transformOf('a').storage[0], 1.0);
        expect(transformOf('b').storage[0], 1.0);

        await tester.tap(find.byKey(const ValueKey<String>('compare-zoom-in')));
        await tester.pumpAndSettle();
        final zoomedA = transformOf('a');
        final zoomedB = transformOf('b');
        expect(zoomedA.storage[0], greaterThan(1.0));
        expect(zoomedA.storage[0], zoomedB.storage[0]);

        await tester.drag(
          find.byKey(const ValueKey<String>('compare-pane-a')),
          const Offset(28, 18),
        );
        await tester.pumpAndSettle();
        final pannedA = transformOf('a');
        final pannedB = transformOf('b');
        expect(pannedA.storage[12], isNot(0.0));
        expect(pannedA.storage[13], isNot(0.0));
        expect(pannedA.storage[12], closeTo(pannedB.storage[12], 0.5));
        expect(pannedA.storage[13], closeTo(pannedB.storage[13], 0.5));

        expect(
          find.byKey(const ValueKey<String>('compare-diff-分辨率')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey<String>('compare-diff-大小')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey<String>('compare-diff-路径')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey<String>('compare-diff-星级')),
          findsNothing,
        );

        expect(
          find.byKey(const ValueKey<String>('compare-thumb-a')),
          findsOneWidget,
        );
        final fullA = tester.widget<Image>(
          find.byKey(const ValueKey<String>('compare-full-a')),
        );
        final fullB = tester.widget<Image>(
          find.byKey(const ValueKey<String>('compare-full-b')),
        );
        final resizedA = fullA.image as ResizeImage;
        final resizedB = fullB.image as ResizeImage;
        for (final resized in <ResizeImage>[resizedA, resizedB]) {
          expect(resized.width, isNotNull);
          expect(resized.height, isNotNull);
          expect(resized.width!, greaterThanOrEqualTo(1));
          expect(resized.height!, greaterThanOrEqualTo(1));
          expect(resized.width!, lessThanOrEqualTo(2048));
          expect(resized.height!, lessThanOrEqualTo(2048));
          expect(resized.allowUpscaling, isFalse);
        }

        CompareView.debugEvictedFullResProviders = 0;
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pump();
        expect(CompareView.debugEvictedFullResProviders, greaterThan(0));
      },
    );
  });

  group('Phase 3B organize compare entry', () {
    testWidgets('2–4 selected items open CompareView', (tester) async {
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[_wallItem('a'), _wallItem('b'), _wallItem('c')],
      );
      final controller = await _pumpShell(tester, backend);

      await _sendCtrlB(tester);
      expect(controller.organizeMode, isTrue);

      await tester.tap(find.byKey(const ValueKey<String>('organize-item-a')));
      await tester.pumpAndSettle();
      final compareButton = find.byKey(
        const ValueKey<String>('organize-batch-compare'),
      );
      expect(compareButton, findsOneWidget);
      await tester.ensureVisible(compareButton);
      await tester.pumpAndSettle();
      await tester.tap(compareButton);
      await tester.pumpAndSettle();
      expect(controller.compareOpen, isFalse);
      expect(find.byType(CompareView), findsNothing);

      await tester.tap(find.byKey(const ValueKey<String>('organize-item-b')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(compareButton);
      await tester.pumpAndSettle();
      await tester.tap(compareButton);
      await tester.pumpAndSettle();

      expect(controller.compareItems, hasLength(2));
      expect(find.byType(CompareView), findsOneWidget);
      expect(controller.organizeMode, isFalse);
      expect(find.byType(OrganizeWorkspace), findsNothing);
    });
  });
}

Future<void> _sendCtrlShiftD(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyD);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

Future<void> _sendCtrlB(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyB);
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
  int width = 1920,
  int height = 1080,
  int bytes = 1024,
}) {
  return WallItemDto(
    id: id,
    path: 'C:\\library\\$id.jpg',
    title: id,
    width: width,
    height: height,
    group: '',
    rating: '',
    star: 0,
    favorite: false,
    bytes: BigInt.from(bytes),
    mtime: BigInt.from(1700000000),
    tags: const <TagItemDto>[],
    metadataJson: '{}',
    libraryRoot: 'C:\\library',
  );
}

DedupItemDto _dedupItem(
  WallItemDto item, {
  bool keeper = false,
  bool protected = false,
  int distance = 0,
}) {
  return DedupItemDto(
    item: item,
    isKeeper: keeper,
    isProtected: protected,
    distance: distance,
  );
}

DedupGroupDto _group({
  required String key,
  required String kind,
  required List<DedupItemDto> items,
  String status = 'pending',
  BigInt? reclaimableBytes,
}) {
  DedupItemDto? keeper;
  for (final entry in items) {
    if (entry.isKeeper) {
      keeper = entry;
      break;
    }
  }
  return DedupGroupDto(
    groupKey: key,
    kind: kind,
    status: status,
    keeperPath: keeper?.item.path,
    reclaimableBytes: reclaimableBytes ?? BigInt.from(1024),
    items: items,
  );
}
