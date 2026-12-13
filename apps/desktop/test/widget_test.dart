import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show Int64List;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:super_context_menu/super_context_menu.dart';

import 'package:kanalib_desktop/main.dart';
import 'package:kanalib_desktop/src/app.dart';
import 'package:kanalib_desktop/src/rust/api/types.dart';
import 'package:kanalib_desktop/src/state/app_controller.dart';
import 'package:kanalib_desktop/src/state/library_backend.dart';
import 'package:kanalib_desktop/src/views/inspector_panel.dart';
import 'package:kanalib_desktop/src/views/sidebar.dart';
import 'package:kanalib_desktop/src/views/tag_gallery.dart';
import 'package:kanalib_desktop/src/wall/camera_controller.dart';
import 'package:kanalib_desktop/src/wall/infinite_wall.dart';
import 'package:kanalib_desktop/src/wall/image_pool.dart';
import 'package:kanalib_desktop/src/wall/world_layout.dart';

void main() {
  testWidgets('bootstrap error screen explains a missing DLL', (tester) async {
    await tester.pumpWidget(
      const BootstrapErrorApp(message: 'kanalib_ffi.dll not found'),
    );

    expect(find.byIcon(Icons.error_outline_rounded), findsOneWidget);
    expect(find.text('Kanalib 启动失败'), findsOneWidget);
    expect(find.text('kanalib_ffi.dll not found'), findsOneWidget);
  });

  testWidgets('boots into the wall with items from the backend', (
    tester,
  ) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(
        items: <WallItemDto>[
          _item('a', title: '晨雾'),
          _item('b', title: '海岸'),
          _item('c', title: '街角'),
        ],
      ),
    );

    expect(find.byType(InfiniteWallWidget), findsOneWidget);
    final wall = tester.widget<InfiniteWallWidget>(
      find.byType(InfiniteWallWidget),
    );
    expect(wall.items, hasLength(3));
    expect(
      wall.items.map((item) => item.title),
      containsAll(<String>['晨雾', '海岸', '街角']),
    );
    expect(harness.controller.totalItems, 3);
    expect(harness.backend.log, contains('initLibrary'));
    expect(find.text('图库还是空的'), findsNothing);
    expect(find.byType(ContextMenuWidget), findsNothing);
    expect(harness.controller.sidebarExpanded, isTrue);
    expect(tester.getSize(find.byType(Sidebar)).width, 156);
    expect(find.text('首页'), findsOneWidget);
  });

  testWidgets('opens the command palette with Ctrl+K and closes with Escape', (
    tester,
  ) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(items: <WallItemDto>[_item('a'), _item('b')]),
    );

    await _openPalette(tester);
    expect(harness.controller.paletteOpen, isTrue);
    expect(find.text('搜索名称、标签、分组，或输入命令…'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    expect(harness.controller.paletteOpen, isFalse);
    expect(find.text('搜索名称、标签、分组，或输入命令…'), findsNothing);
  });

  testWidgets('navigates to the tag gallery and back to the wall', (
    tester,
  ) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(
        items: <WallItemDto>[
          _item('a', tags: <TagItemDto>[_tag('风景')]),
          _item('b', tags: <TagItemDto>[_tag('人物')]),
        ],
      ),
    );

    await tester.tap(
      find.descendant(of: find.byType(Sidebar), matching: find.text('标签')),
    );
    await tester.pumpAndSettle();

    expect(harness.controller.route.kind, AppRouteKind.tags);
    expect(find.byType(TagGallery), findsOneWidget);
    expect(find.text('风景'), findsWidgets);

    await tester.tap(
      find.descendant(of: find.byType(Sidebar), matching: find.text('首页')),
    );
    await tester.pumpAndSettle();

    expect(harness.controller.route.kind, AppRouteKind.wall);
    expect(find.byType(InfiniteWallWidget), findsOneWidget);
    expect(find.byType(TagGallery), findsNothing);
  });

  testWidgets('inspector mirrors the web layout and drops desktop actions', (
    tester,
  ) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(
        items: <WallItemDto>[
          _item(
            'a',
            star: 3,
            tags: <TagItemDto>[
              _tag('风景'),
              _tag('hero', category: 'character'),
            ],
          ),
          _item('b'),
        ],
      ),
    );

    harness.controller.selectItem(harness.controller.items.first);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.keyI);
    await tester.pumpAndSettle();

    expect(harness.controller.inspectorOpen, isTrue);
    final inspector = find.byType(InspectorPanel);
    expect(inspector, findsOneWidget);
    expect(tester.getSize(inspector).width, 300);
    expect(
      find.descendant(of: inspector, matching: find.text('详情')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('尺寸')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('1920 × 1080（16:9）')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('★★★')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('收藏')),
      findsNothing,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('打开原图')),
      findsNothing,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('移入回收站')),
      findsNothing,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('+ 添加标签')),
      findsNothing,
    );
    expect(
      find.descendant(
        of: inspector,
        matching: find.byIcon(Icons.star_border_rounded),
      ),
      findsNothing,
    );
    expect(
      find.descendant(of: inspector, matching: find.byIcon(Icons.star_rounded)),
      findsNothing,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('返回列表')),
      findsNothing,
    );
  });

  testWidgets('inspector copies comma-separated non-rating tags', (
    tester,
  ) async {
    MethodCall? clipboardCall;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') clipboardCall = call;
        return null;
      },
    );
    addTearDown(() {
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      );
    });

    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(
        items: <WallItemDto>[
          _item(
            'a',
            tags: <TagItemDto>[
              _tag('风景'),
              _tag('hero', category: 'character'),
              _tag('G', category: 'rating'),
            ],
          ),
        ],
      ),
    );

    harness.controller.selectItem(harness.controller.items.first);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.keyI);
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey<String>('inspector-copy-tags')));
    await tester.pump();

    expect(clipboardCall?.arguments['text'], '风景, hero');
    expect(find.text('✓ 已复制'), findsOneWidget);
  });

  testWidgets('single-key shortcuts do not fire while typing in a TextField', (
    tester,
  ) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(items: <WallItemDto>[_item('a'), _item('b')]),
    );

    final selected = harness.controller.items.first;
    harness.controller.selectItem(selected);
    await tester.pump();
    await _openPalette(tester);

    final field = find.byType(TextField);
    await tester.enterText(field, '中文 f 5');
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyEvent(LogicalKeyboardKey.digit5);
    await tester.pumpAndSettle();

    final current = harness.controller.selectedItem;
    expect(current?.path, selected.path);
    expect(current?.favorite, isFalse);
    expect(current?.star, 0);
    expect(harness.backend.log, isNot(contains('setFavorite')));
    expect(harness.backend.log, isNot(contains('setStar')));
    expect(tester.widget<TextField>(field).controller?.text, '中文 f 5');
  });

  testWidgets('palette blocks background shortcuts without text focus', (
    tester,
  ) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(items: <WallItemDto>[_item('a'), _item('b')]),
    );

    final selected = harness.controller.items.first;
    harness.controller.selectItem(selected);
    await tester.pump();
    await _openPalette(tester);
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyEvent(LogicalKeyboardKey.digit5);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.sendKeyEvent(LogicalKeyboardKey.delete);
    await tester.pumpAndSettle();

    expect(harness.controller.selectedItem?.path, selected.path);
    expect(harness.controller.selectedItem?.favorite, isFalse);
    expect(harness.controller.selectedItem?.star, 0);
    expect(harness.backend.log, isNot(contains('setFavorite')));
    expect(harness.backend.log, isNot(contains('setStar')));
    expect(harness.backend.log, isNot(contains('moveToTrash')));
  });

  testWidgets('wheel pans the wall and Ctrl+wheel zooms at the cursor', (
    tester,
  ) async {
    final camera = WallCameraController(
      viewport: const Size(800, 600),
      cellSize: const Size(1200, 800),
    );
    addTearDown(camera.dispose);
    final pool = WallImagePool();
    addTearDown(pool.dispose);
    final items = <WallItemDto>[
      for (var index = 0; index < 9; index += 1) _item('wheel-$index'),
    ];

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 800,
            height: 600,
            child: InfiniteWallWidget(
              items: items,
              controller: camera,
              imagePool: pool,
              onSelect: (_) {},
              onOpenDetail: (_, _, _) {},
              onLoadMore: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    final center = tester.getCenter(find.byType(InfiniteWallWidget));
    await tester.sendEventToBinding(
      PointerScrollEvent(
        position: center,
        scrollDelta: const Offset(0, 120),
        kind: PointerDeviceKind.mouse,
      ),
    );
    await tester.pump();

    expect(camera.zoom, closeTo(1, 1e-9));
    expect(camera.y, closeTo(120, 1e-6));

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    final zoomBefore = camera.zoom;
    await tester.sendEventToBinding(
      PointerScrollEvent(
        position: center,
        scrollDelta: const Offset(0, -120),
        kind: PointerDeviceKind.mouse,
      ),
    );
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();

    expect(camera.zoom, greaterThan(zoomBefore));
  });

  testWidgets('wall repaints when items arrive after an empty first frame', (
    tester,
  ) async {
    final camera = WallCameraController(viewport: const Size(800, 600));
    addTearDown(camera.dispose);
    final pool = WallImagePool();
    addTearDown(pool.dispose);
    var items = <WallItemDto>[];
    late StateSetter setHostState;

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 800,
            height: 600,
            child: StatefulBuilder(
              builder: (context, setState) {
                setHostState = setState;
                return InfiniteWallWidget(
                  items: items,
                  controller: camera,
                  imagePool: pool,
                  onSelect: (_) {},
                  onOpenDetail: (_, _, _) {},
                  onLoadMore: () {},
                );
              },
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    final wallPaint = find.descendant(
      of: find.byType(InfiniteWallWidget),
      matching: find.byType(CustomPaint),
    );
    final before = tester.widget<CustomPaint>(wallPaint.first).painter;
    expect(before, isNotNull);

    setHostState(() {
      items = <WallItemDto>[
        for (var index = 0; index < 14; index += 1) _item('arrive-$index'),
      ];
    });
    await tester.pump();

    final after = tester.widget<CustomPaint>(wallPaint.first).painter;
    expect(after, isNotNull);
    expect(after!.shouldRepaint(before!), isTrue);
  });

  testWidgets(
    'wall focuses on single click, opens on second click, and Space toggles summary',
    (tester) async {
      final camera = WallCameraController(viewport: const Size(900, 700));
      addTearDown(camera.dispose);
      final pool = WallImagePool();
      addTearDown(pool.dispose);
      final items = <WallItemDto>[
        for (var index = 0; index < 9; index += 1)
          _item('focus-$index', title: '聚焦 $index'),
      ];
      String? openedPath;

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 900,
              height: 700,
              child: InfiniteWallWidget(
                items: items,
                controller: camera,
                imagePool: pool,
                infinite: false,
                onSelect: (_) {},
                onOpenDetail: (item, index, rect) => openedPath = item.path,
                onLoadMore: () {},
              ),
            ),
          ),
        ),
      );
      await tester.pump();

      final geometry = measureWorld(
        items,
        const WorldOptions(width: 1180, gap: 4, targetHeight: 268),
      );
      final laid = layoutWorldRange(
        items,
        const WorldOptions(width: 1180, gap: 4, targetHeight: 268),
        geometry,
        0,
        1,
      );
      final first = laid.first;
      final state = tester.state<InfiniteWallWidgetState>(
        find.byType(InfiniteWallWidget),
      );

      await tester.tapAt(Offset(first.rect.centerX, first.rect.centerY));
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pump(const Duration(milliseconds: 320));
      expect(state.focusedItem?.id, first.item.id);
      expect(state.focusProgress, closeTo(1, 0.001));
      final lifted = state.focusedDisplayRect;
      expect(lifted, isNotNull);
      expect(lifted!.w, greaterThan(first.rect.w * 1.7));

      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pumpAndSettle();
      expect(state.summaryVisible, isTrue);
      expect(
        find.byKey(const ValueKey<String>('wall-summary-overlay')),
        findsOneWidget,
      );
      expect(find.text('聚焦 0'), findsWidgets);

      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pumpAndSettle();
      expect(state.summaryVisible, isFalse);
      expect(
        find.byKey(const ValueKey<String>('wall-summary-overlay')),
        findsNothing,
      );

      final target = state.focusedDisplayRect!;
      await tester.tapAt(Offset(target.centerX, target.centerY));
      await tester.pumpAndSettle();
      expect(openedPath, first.item.path);
    },
  );

  testWidgets('rapid double click opens detail without focusing first', (
    tester,
  ) async {
    final camera = WallCameraController(viewport: const Size(900, 700));
    addTearDown(camera.dispose);
    final pool = WallImagePool();
    addTearDown(pool.dispose);
    final items = <WallItemDto>[
      for (var index = 0; index < 9; index += 1)
        _item('double-$index', title: '双击 $index'),
    ];
    String? openedPath;

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 900,
            height: 700,
            child: InfiniteWallWidget(
              items: items,
              controller: camera,
              imagePool: pool,
              infinite: false,
              onSelect: (_) {},
              onOpenDetail: (item, index, rect) => openedPath = item.path,
              onLoadMore: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    final geometry = measureWorld(
      items,
      const WorldOptions(width: 1180, gap: 4, targetHeight: 268),
    );
    final laid = layoutWorldRange(
      items,
      const WorldOptions(width: 1180, gap: 4, targetHeight: 268),
      geometry,
      0,
      1,
    );
    final first = laid.first;
    final state = tester.state<InfiniteWallWidgetState>(
      find.byType(InfiniteWallWidget),
    );

    final center = Offset(first.rect.centerX, first.rect.centerY);
    await tester.tapAt(center);
    await tester.pump(const Duration(milliseconds: 60));
    await tester.tapAt(center);
    await tester.pumpAndSettle();

    expect(openedPath, first.item.path);
    expect(state.focusedItem, isNull);
    expect(state.focusProgress, 0);
  });

  testWidgets('palette Backspace edits the query instead of closing', (
    tester,
  ) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(items: <WallItemDto>[_item('a'), _item('b')]),
    );

    await _openPalette(tester);
    await tester.enterText(find.byType(TextField), 'ab');
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    await tester.pump();

    expect(harness.controller.paletteOpen, isTrue);
    expect(tester.widget<TextField>(find.byType(TextField)).controller?.text, 'a');
  });

  testWidgets('Esc dismisses an open dialog without closing the workspace', (
    tester,
  ) async {
    final backend = FakeLibraryBackend(
      items: <WallItemDto>[_item('a'), _item('b')],
    );
    final harness = await _pumpApp(
      tester,
      backend,
    );
    harness.controller.openDedup();
    await tester.pumpAndSettle();

    await tester.tap(
      find.byKey(const ValueKey<String>('dedup-kind-similar')),
    );
    await tester.pumpAndSettle();
    backend.dedupGroups = <DedupGroupDto>[
      _dedupGroup(item: _item('a'), keeper: _item('b')),
    ];
    await tester.tap(
      find.byKey(const ValueKey<String>('dedup-batch-trash')),
    );
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);
    expect(harness.controller.dedupOpen, isTrue);
  });

  testWidgets('collapsed sidebar keeps its popover open across polls', (
    tester,
  ) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(items: <WallItemDto>[_item('a')]),
    );
    harness.controller.setSidebarCollapsed(true);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('关于'));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey<String>('about-open-settings')),
      findsOneWidget,
    );

    harness.controller.selectItem(harness.controller.items.first);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey<String>('about-open-settings')),
      findsOneWidget,
    );
  });

  testWidgets('inspector groups tags and related grid switches selection', (
    tester,
  ) async {
    final tags = <TagItemDto>[
      for (var index = 0; index < 8; index += 1) _tag('general_$index'),
      _tag('hero', category: 'character'),
      _tag('series', category: 'copyright'),
      _tag('painter', category: 'artist'),
    ];
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(
        items: <WallItemDto>[
          _item('a', title: '主图', tags: tags),
          for (var index = 0; index < 7; index += 1)
            _item(
              'related-$index',
              title: '相关 $index',
              tags: <TagItemDto>[_tag('hero', category: 'character')],
            ),
        ],
      ),
    );

    harness.controller.selectItem(harness.controller.items.first);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.keyI);
    await tester.pumpAndSettle();

    final inspector = find.byType(InspectorPanel);
    expect(
      find.descendant(
        of: inspector,
        matching: find.byKey(
          const ValueKey<String>('inspector-tag-group-character'),
        ),
      ),
      findsOneWidget,
    );
    expect(
      find.descendant(
        of: inspector,
        matching: find.byKey(
          const ValueKey<String>('inspector-tag-group-copyright'),
        ),
      ),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey<String>('inspector-tag-more-general')),
      findsOneWidget,
    );
    expect(find.text('展开 11 个标签'), findsOneWidget);

    final toggle = find.byKey(const ValueKey<String>('inspector-tag-toggle'));
    await tester.ensureVisible(toggle);
    await tester.pumpAndSettle();
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(find.text('收起标签'), findsOneWidget);

    final grid = find.byKey(const ValueKey<String>('inspector-related-grid'));
    expect(grid, findsOneWidget);
    for (var index = 0; index < 6; index += 1) {
      expect(
        find.byKey(ValueKey<String>('related-item-related-$index')),
        findsOneWidget,
      );
    }

    final related = find.byKey(
      const ValueKey<String>('related-item-related-0'),
    );
    await tester.ensureVisible(related);
    await tester.pumpAndSettle();
    await tester.tap(related);
    await tester.pumpAndSettle();

    expect(harness.controller.selectedItem?.id, 'related-0');
    expect(harness.controller.route.kind, AppRouteKind.wall);
  });

  testWidgets('command palette matching image opens detail directly', (
    tester,
  ) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(
        items: <WallItemDto>[
          _item('a', title: '晨雾森林'),
          _item('b', title: '海岸日落'),
        ],
      ),
    );

    await _openPalette(tester);
    await tester.enterText(find.byType(TextField), '晨雾');
    await tester.pumpAndSettle();

    final row = find.byKey(const ValueKey<String>('palette-image-a'));
    expect(row, findsOneWidget);
    expect(find.text('匹配图片'), findsOneWidget);
    await tester.tap(row);
    await tester.pumpAndSettle();

    expect(harness.controller.paletteOpen, isFalse);
    expect(harness.controller.route.kind, AppRouteKind.detail);
    expect(harness.controller.route.detailPath, 'C:\\library\\a.jpg');
    expect(harness.controller.selectedItem?.id, 'a');
  });

  testWidgets(
    'detail slideshow advances on its timer and pauses on navigation',
    (tester) async {
      final harness = await _pumpApp(
        tester,
        FakeLibraryBackend(
          items: <WallItemDto>[
            _item('a', title: '晨雾'),
            _item('b', title: '海岸'),
            _item('c', title: '街角'),
          ],
        ),
      );
      harness.controller.openDetail(harness.controller.items.first, 0);
      await tester.pumpAndSettle();
      expect(harness.controller.inspectorOpen, isFalse);

      final toggle = find.byKey(
        const ValueKey<String>('detail-slideshow-toggle'),
      );
      expect(toggle, findsOneWidget);
      await tester.tap(toggle);
      await tester.pump();
      expect(
        find.descendant(of: toggle, matching: find.byIcon(Icons.pause_rounded)),
        findsOneWidget,
      );

      await tester.pump(const Duration(seconds: 4));
      await tester.pumpAndSettle();
      expect(harness.controller.selectedItem?.id, 'b');

      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expect(harness.controller.selectedItem?.id, 'c');
      expect(
        find.descendant(
          of: toggle,
          matching: find.byIcon(Icons.play_arrow_rounded),
        ),
        findsOneWidget,
      );
    },
  );

  testWidgets('detail chrome follows the web layout and filmstrip jumps', (
    tester,
  ) async {
    final items = <WallItemDto>[
      for (var index = 0; index < 20; index += 1)
        _item('item-$index', title: '作品 $index'),
    ];
    final harness = await _pumpApp(tester, FakeLibraryBackend(items: items));

    harness.controller.openDetail(harness.controller.items[5], 5);
    await tester.pumpAndSettle();
    harness.controller.openInspector();
    await tester.pumpAndSettle();

    final topbar = find.byKey(const ValueKey<String>('detail-topbar'));
    expect(topbar, findsOneWidget);
    expect(tester.getTopLeft(topbar).dy, 48);
    expect(tester.getTopRight(topbar).dx, 1280 - 318);
    expect(
      tester.getTopRight(find.byKey(const ValueKey<String>('detail-next'))).dx,
      1280 - 318,
    );

    for (final key in <String>[
      'detail-slideshow-toggle',
      'detail-matte-toggle',
      'detail-mono-toggle',
      'detail-immersive-toggle',
      'detail-info-toggle',
      'detail-fullscreen-toggle',
      'detail-close',
    ]) {
      expect(find.byKey(ValueKey<String>(key)), findsOneWidget);
    }
    expect(
      find.descendant(
        of: topbar,
        matching: find.byIcon(Icons.favorite_border_rounded),
      ),
      findsNothing,
    );
    expect(
      find.descendant(
        of: topbar,
        matching: find.byIcon(Icons.star_border_rounded),
      ),
      findsNothing,
    );
    expect(
      find.descendant(
        of: topbar,
        matching: find.byIcon(Icons.delete_outline_rounded),
      ),
      findsNothing,
    );
    expect(
      find.descendant(
        of: topbar,
        matching: find.byIcon(Icons.open_in_new_rounded),
      ),
      findsNothing,
    );
    expect(find.textContaining('← → 切换'), findsNothing);

    final caption = find.byKey(const ValueKey<String>('detail-caption'));
    expect(caption, findsOneWidget);
    expect(tester.getTopLeft(caption).dx, 156 + 24);
    expect(
      find.descendant(of: caption, matching: find.textContaining('06 / 20')),
      findsOneWidget,
    );
    expect(
      find.descendant(
        of: caption,
        matching: find.textContaining('1920 × 1080'),
      ),
      findsOneWidget,
    );

    final filmstrip = find.byKey(const ValueKey<String>('detail-filmstrip'));
    expect(filmstrip, findsOneWidget);
    expect(
      tester.getTopLeft(find.byKey(const ValueKey<String>('detail-prev'))).dx,
      156 + 18,
    );

    harness.controller.closeInspector();
    await tester.pumpAndSettle();
    expect(tester.getTopRight(topbar).dx, 1280 - 18);
    expect(
      tester.getTopRight(find.byKey(const ValueKey<String>('detail-next'))).dx,
      1280 - 18,
    );

    final target = find.byKey(
      const ValueKey<String>('detail-filmstrip-item-item-8'),
    );
    await tester.ensureVisible(target);
    await tester.pumpAndSettle();
    await tester.tap(target);
    await tester.pumpAndSettle();
    expect(harness.controller.selectedItem?.id, 'item-8');
  });

  testWidgets('detail immersive hides chrome and shows only the exit pill', (
    tester,
  ) async {
    final items = <WallItemDto>[
      for (var index = 0; index < 5; index += 1) _item('imm-$index'),
    ];
    final harness = await _pumpApp(tester, FakeLibraryBackend(items: items));

    harness.controller.openDetail(harness.controller.items[2], 2);
    await tester.pumpAndSettle();
    expect(harness.controller.inspectorOpen, isFalse);
    expect(find.byKey(const ValueKey<String>('detail-topbar')), findsOneWidget);
    expect(
      find.byKey(const ValueKey<String>('detail-filmstrip')),
      findsOneWidget,
    );

    await tester.sendKeyEvent(LogicalKeyboardKey.keyH);
    await tester.pumpAndSettle();

    expect(harness.controller.immersive, isTrue);
    expect(find.byKey(const ValueKey<String>('detail-topbar')), findsNothing);
    expect(find.byKey(const ValueKey<String>('detail-caption')), findsNothing);
    expect(
      find.byKey(const ValueKey<String>('detail-filmstrip')),
      findsNothing,
    );
    expect(find.byKey(const ValueKey<String>('detail-prev')), findsNothing);
    expect(find.byKey(const ValueKey<String>('detail-next')), findsNothing);
    expect(find.byType(Sidebar), findsNothing);
    expect(find.text('沉浸模式 · 退出'), findsOneWidget);

    await tester.tap(
      find.byKey(const ValueKey<String>('detail-immersive-exit')),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey<String>('detail-topbar')), findsOneWidget);
    expect(find.byType(Sidebar), findsOneWidget);
  });

  testWidgets('inspector scrim closes the panel', (tester) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(items: <WallItemDto>[_item('a'), _item('b')]),
    );

    harness.controller.openDetail(harness.controller.items.first, 0);
    await tester.pumpAndSettle();
    harness.controller.openInspector();
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey<String>('inspector-scrim')),
      findsOneWidget,
    );
    expect(find.byType(InspectorPanel), findsOneWidget);

    await tester.tapAt(const Offset(20, 400));
    await tester.pumpAndSettle();

    expect(harness.controller.inspectorOpen, isFalse);
    expect(find.byType(InspectorPanel), findsNothing);
    expect(find.byKey(const ValueKey<String>('inspector-scrim')), findsNothing);
  });

  testWidgets('inspector detail actions match the web inspector', (
    tester,
  ) async {
    final harness = await _pumpApp(
      tester,
      FakeLibraryBackend(items: <WallItemDto>[_item('a'), _item('b')]),
    );

    harness.controller.openDetail(harness.controller.items.first, 0);
    await tester.pumpAndSettle();
    harness.controller.openInspector();
    await tester.pumpAndSettle();

    final inspector = find.byType(InspectorPanel);
    expect(
      find.descendant(of: inspector, matching: find.text('返回列表')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('复制路径')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('全屏（F）')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: inspector, matching: find.text('原图')),
      findsOneWidget,
    );

    await tester.tap(find.byKey(const ValueKey<String>('inspector-original')));
    await tester.pumpAndSettle();
    expect(harness.backend.log, contains('openExternally'));

    await tester.tap(find.byKey(const ValueKey<String>('inspector-back')));
    await tester.pumpAndSettle();
    expect(harness.controller.route.kind, AppRouteKind.wall);
    expect(harness.controller.inspectorOpen, isFalse);
  });
}

class _Harness {
  const _Harness({required this.backend, required this.controller});

  final FakeLibraryBackend backend;
  final AppController controller;
}

Future<_Harness> _pumpApp(
  WidgetTester tester,
  FakeLibraryBackend backend,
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
  for (var attempt = 0; attempt < 12; attempt += 1) {
    if (!controller.isInitializing && controller.items.isNotEmpty) break;
    await tester.pump(const Duration(milliseconds: 20));
  }
  await tester.pumpAndSettle();
  return _Harness(backend: backend, controller: controller);
}

Future<void> _openPalette(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

WallItemDto _item(
  String id, {
  String? title,
  bool favorite = false,
  int star = 0,
  List<TagItemDto> tags = const <TagItemDto>[],
}) {
  return WallItemDto(
    id: id,
    path: 'C:\\library\\$id.jpg',
    title: title ?? id,
    width: 1920,
    height: 1080,
    group: '',
    rating: '',
    star: star,
    favorite: favorite,
    bytes: BigInt.from(1024 * 1024),
    mtime: BigInt.from(1700000000),
    capturedAt: BigInt.from(1699900000),
    thumb256: null,
    thumb512: null,
    tags: tags,
    metadataJson: '{"Make":"Canon","Model":"EOS R5"}',
    phash: null,
    libraryRoot: 'C:\\library',
  );
}

TagItemDto _tag(String name, {String category = 'general'}) {
  return TagItemDto(name: name, category: category, score: 0.9, manual: false);
}

DedupGroupDto _dedupGroup({
  required WallItemDto item,
  required WallItemDto keeper,
}) {
  return DedupGroupDto(
    groupKey: 'wave1b-dialog',
    kind: 'similar',
    status: 'pending',
    keeperPath: keeper.path,
    reclaimableBytes: item.bytes,
    items: <DedupItemDto>[
      DedupItemDto(
        item: keeper,
        isKeeper: true,
        isProtected: false,
        distance: 0,
      ),
      DedupItemDto(
        item: item,
        isKeeper: false,
        isProtected: false,
        distance: 4,
      ),
    ],
  );
}

class FakeLibraryBackend implements LibraryBackend {
  FakeLibraryBackend({List<WallItemDto>? items, List<String>? roots})
    : _items = <WallItemDto>[...?items],
      _roots = <String>[
        ...(roots ?? const <String>['C:\\library']),
      ];

  final List<WallItemDto> _items;
  final List<String> _roots;
  final List<String> log = <String>[];
  final Map<String, String> settings = <String, String>{};
  List<DedupGroupDto> dedupGroups = <DedupGroupDto>[];

  int _revision = 0;
  bool _canUndo = false;
  String? _undoLabel;
  final Map<int, String> _collectionNames = <int, String>{};
  final Map<int, Set<String>> _collectionPaths = <int, Set<String>>{};
  int _nextCollectionId = 1;

  @override
  Future<LibrarySummaryDto> initLibrary({
    String? folder,
    String? rulesFile,
  }) async {
    log.add('initLibrary');
    return _summary();
  }

  @override
  Future<LibrarySummaryDto> getLibrarySummary() async => _summary();

  @override
  Future<WallPageDto> queryWall({required WallQueryDto query}) async {
    var items = _items.where((item) {
      if (query.favoriteOnly && !item.favorite) return false;
      if (query.tag != null && !item.tags.any((tag) => tag.name == query.tag)) {
        return false;
      }
      if (query.group != null && item.group != query.group) return false;
      if (query.rating != null && item.rating != query.rating) return false;
      if (query.collectionId != null &&
          !(_collectionPaths[query.collectionId] ?? const <String>{}).contains(
            item.path,
          )) {
        return false;
      }
      final term = query.q?.toLowerCase();
      if (term != null &&
          term.isNotEmpty &&
          !item.title.toLowerCase().contains(term) &&
          !item.path.toLowerCase().contains(term)) {
        return false;
      }
      return true;
    }).toList();
    if (query.sort == 'name') {
      items.sort((left, right) => left.title.compareTo(right.title));
      if (!query.ascending) items = items.reversed.toList();
    }
    final total = items.length;
    final start = query.offset.clamp(0, total);
    final end = math.min(total, start + query.limit);
    return WallPageDto(
      items: items.sublist(start, end),
      total: total,
      hasMore: end < total,
      revision: BigInt.from(_revision),
    );
  }

  @override
  Future<WallItemDto?> getItemDetail({required String path}) async {
    for (final item in _items) {
      if (item.path == path) return item;
    }
    return null;
  }

  @override
  Future<ScanStatusDto> getScanStatus() async {
    return ScanStatusDto(
      scanning: false,
      phase: 'idle',
      discovered: BigInt.from(_items.length),
      processed: BigInt.from(_items.length),
      total: BigInt.from(_items.length),
      statusText: '空闲',
      revision: BigInt.from(_revision),
    );
  }

  @override
  Future<LibrarySummaryDto> reloadRules({String? rulesFile}) async {
    log.add('reloadRules');
    _bump();
    return _summary();
  }

  @override
  Future<void> shutdownLibrary() async {
    log.add('shutdownLibrary');
  }

  @override
  Future<ActionResultDto> addLibraryRoots({required List<String> paths}) async {
    log.add('addLibraryRoots');
    for (final path in paths) {
      if (!_roots.contains(path)) _roots.add(path);
    }
    return _finish('已添加 ${paths.length} 个文件夹');
  }

  @override
  Future<ActionResultDto> removeLibraryRoot({required String root}) async {
    log.add('removeLibraryRoot');
    _roots.remove(root);
    return _finish('已移除图库目录');
  }

  @override
  Future<void> triggerScan() async {
    log.add('triggerScan');
    _bump();
  }

  @override
  Future<ActionResultDto> setFavorite({
    required List<String> paths,
    required bool favorite,
  }) async {
    log.add('setFavorite');
    _replace(paths, (item) => _copyItem(item, favorite: favorite));
    return _finish(favorite ? '已收藏' : '已取消收藏');
  }

  @override
  Future<ActionResultDto> setStar({
    required List<String> paths,
    required int star,
  }) async {
    log.add('setStar');
    _replace(paths, (item) => _copyItem(item, star: star));
    return _finish('已设置为 $star 星');
  }

  @override
  Future<ActionResultDto> addTag({
    required List<String> paths,
    required String tag,
  }) async {
    log.add('addTag');
    _replace(paths, (item) {
      if (item.tags.any((entry) => entry.name == tag)) return item;
      return _copyItem(
        item,
        tags: <TagItemDto>[
          ...item.tags,
          TagItemDto(name: tag, category: 'manual', score: 0, manual: true),
        ],
      );
    });
    return _finish('已添加标签');
  }

  @override
  Future<ActionResultDto> removeTag({
    required List<String> paths,
    required String tag,
  }) async {
    log.add('removeTag');
    _replace(
      paths,
      (item) => _copyItem(
        item,
        tags: item.tags.where((entry) => entry.name != tag).toList(),
      ),
    );
    return _finish('已移除标签');
  }

  @override
  Future<ActionResultDto> undoLast() async {
    log.add('undoLast');
    _canUndo = false;
    _undoLabel = null;
    _bump();
    return ActionResultDto(
      affected: 1,
      canUndo: false,
      message: '已撤销上一步',
      revision: BigInt.from(_revision),
    );
  }

  @override
  Future<ActionResultDto> removeFromLibrary({
    required List<String> paths,
  }) async {
    log.add('removeFromLibrary');
    _items.removeWhere((item) => paths.contains(item.path));
    return _finish('已移出图库');
  }

  @override
  Future<ActionResultDto> moveToTrash({required List<String> paths}) async {
    log.add('moveToTrash');
    _items.removeWhere((item) => paths.contains(item.path));
    return _finish('已移入回收站');
  }

  @override
  Future<void> openExternally({required String path}) async {
    log.add('openExternally');
  }

  @override
  Future<void> revealInExplorer({required String path}) async {
    log.add('revealInExplorer');
  }

  @override
  Future<String?> getSetting({required String key}) async => settings[key];

  @override
  Future<void> setSetting({required String key, required String value}) async {
    settings[key] = value;
  }

  @override
  Future<StatusBarSnapshotDto> getStatusBarSnapshot() async {
    return StatusBarSnapshotDto(
      total: _items.length,
      tagged: _items.where((item) => item.tags.isNotEmpty).length,
      untagged: _items.where((item) => item.tags.isEmpty).length,
      failed: 0,
      damaged: 0,
      scanning: false,
      phase: 'idle',
      discovered: BigInt.from(_items.length),
      processed: BigInt.from(_items.length),
      scanTotal: BigInt.from(_items.length),
      statusText: '空闲',
      undoDepth: _canUndo ? 1 : 0,
      undoLabel: _undoLabel,
      revision: BigInt.from(_revision),
    );
  }

  @override
  Future<void> stopScan() async {
    log.add('stopScan');
  }

  @override
  Future<ActionResultDto> retryFailed() async {
    log.add('retryFailed');
    return ActionResultDto(
      affected: 0,
      canUndo: false,
      message: '没有失败任务',
      revision: BigInt.from(_revision),
    );
  }

  @override
  Future<List<SourceInfoDto>> listSources() async {
    return <SourceInfoDto>[
      for (final root in _roots)
        SourceInfoDto(
          kind: 'local',
          name: root,
          locator: root,
          readOnly: false,
          hasApiKey: false,
        ),
    ];
  }

  @override
  Future<void> rescanRoot({required String root}) async {
    log.add('rescanRoot');
  }

  @override
  Future<void> setSourceAlias({
    required String root,
    required String alias,
  }) async {
    log.add('setSourceAlias');
  }

  @override
  Future<SourceInfoDto> addImmichSource({
    required String name,
    required String baseUrl,
  }) async {
    return SourceInfoDto(
      id: 1,
      kind: 'immich',
      name: name,
      locator: baseUrl,
      readOnly: true,
      hasApiKey: false,
    );
  }

  @override
  Future<SourceInfoDto> addWebdavSource({
    required String name,
    required String baseUrl,
  }) async {
    return SourceInfoDto(
      id: 2,
      kind: 'webdav',
      name: name,
      locator: baseUrl,
      readOnly: true,
      hasApiKey: false,
    );
  }

  @override
  Future<void> removeRemoteSource({required int id}) async {}

  @override
  Future<void> setSourceApiKey({
    required int id,
    required String apiKey,
  }) async {}

  @override
  Future<void> clearSourceApiKey({required int id}) async {}

  @override
  Future<SourceStatusDto> testRemoteSource({required int id}) async {
    return const SourceStatusDto(
      kind: 'immich',
      locator: '',
      online: false,
      assetCount: 0,
    );
  }

  @override
  Future<SourceSyncReportDto> syncRemoteSource({required int id}) async {
    return SourceSyncReportDto(
      sourceId: id,
      discovered: 0,
      imported: 0,
      updated: 0,
      skipped: 0,
      failed: 0,
      thumbnailsDownloaded: 0,
      thumbnailsReused: 0,
      cancelled: false,
      warnings: const <String>[],
    );
  }

  @override
  Future<ScanFilterDto> getScanFilter({required String root}) async {
    return const ScanFilterDto(excludeGlobs: <String>[], includeHidden: false);
  }

  @override
  Future<ScanFilterPreviewDto> previewScanFilter({
    required String root,
    required ScanFilterDto filter,
  }) async {
    return const ScanFilterPreviewDto(
      matched: 0,
      excluded: 0,
      sampleExcluded: <String>[],
    );
  }

  @override
  Future<ScanFilterApplyDto> applyScanFilter({
    required String root,
    required ScanFilterDto filter,
    required bool removeExcluded,
  }) async {
    return ScanFilterApplyDto(
      root: root,
      indexed: _items.length,
      kept: _items.length,
      excluded: 0,
      removed: 0,
      sampleExcluded: const <String>[],
    );
  }

  @override
  Future<IgnoreRulesDto> getIgnoreRules() async {
    return const IgnoreRulesDto(
      paths: <String>[],
      sha1: <String>[],
      globs: <IgnoreGlobDto>[],
    );
  }

  @override
  Future<bool> addIgnoredGlob({
    required String root,
    required String pattern,
  }) async => true;

  @override
  Future<int> restoreIgnoredPaths({required List<String> paths}) async =>
      paths.length;

  @override
  Future<int> restoreIgnoredHashes({required List<String> hashes}) async =>
      hashes.length;

  @override
  Future<bool> restoreIgnoredGlob({
    required String root,
    required String pattern,
  }) async => true;

  @override
  Future<CacheStatsDto> getCacheStats() async {
    return CacheStatsDto(
      files: 0,
      bytes: BigInt.zero,
      orphanFiles: 0,
      orphanBytes: BigInt.zero,
    );
  }

  @override
  Future<CacheCleanupDto> cleanupOrphanThumbs() async {
    return CacheCleanupDto(removed: 0, bytes: BigInt.zero);
  }

  @override
  Future<List<ProtectedPathDto>> listProtectedPaths() async {
    return const <ProtectedPathDto>[];
  }

  @override
  Future<ProtectedPreviewDto> previewProtectedEntry({
    required String entry,
  }) async {
    return const ProtectedPreviewDto(matched: 0, total: 0);
  }

  @override
  Future<ProtectedPreviewDto> addProtectedEntry({required String entry}) async {
    return const ProtectedPreviewDto(matched: 0, total: 0);
  }

  @override
  Future<void> removeProtectedPath({required String path}) async {}

  @override
  Future<ActionResultDto> removeFromLibraryWithHash({
    required List<String> paths,
  }) => removeFromLibrary(paths: paths);

  @override
  Future<BackupPlanDto> getBackupPlan() async {
    return const BackupPlanDto(enabled: true, frequency: 'daily', keepFiles: 5);
  }

  @override
  Future<void> setBackupPlan({required BackupPlanDto plan}) async {}

  @override
  Future<BackupStatusDto> getBackupStatus() async {
    return const BackupStatusDto(
      plan: BackupPlanDto(enabled: true, frequency: 'daily', keepFiles: 5),
      running: false,
    );
  }

  @override
  Future<BackupReportDto> backupNow() async {
    return BackupReportDto(
      source: 'test.db',
      destination: 'test-backup.db',
      bytes: BigInt.zero,
      elapsedMs: BigInt.zero,
      tables: const <BackupTableCountDto>[],
      integrityOk: true,
      warnings: const <String>[],
    );
  }

  @override
  Future<RestoreReportDto> restoreBackup({required String candidate}) async {
    return RestoreReportDto(
      candidate: candidate,
      staged: candidate,
      tables: const <BackupTableCountDto>[],
      userVersion: 1,
      warnings: const <String>[],
      requiresRestart: true,
    );
  }

  @override
  Future<bool> cancelPendingRestore() async => false;

  @override
  Future<DataPathsDto> getDataPaths() async {
    return const DataPathsDto(
      dataDir: 'C:\\data',
      dbPath: 'C:\\data\\kanalib.db',
      thumbCacheDir: 'C:\\data\\thumbs',
      logPath: 'C:\\data\\kanalib.log',
      backupDir: 'C:\\data\\backups',
    );
  }

  @override
  Future<String> getDiagnosticsReport() async => 'diagnostics';

  @override
  Future<void> openRecycleBin() async {
    log.add('openRecycleBin');
  }

  final List<SavedSearchDto> _savedSearches = <SavedSearchDto>[];

  @override
  Future<List<SavedSearchDto>> listSavedSearches() async {
    return List<SavedSearchDto>.of(_savedSearches);
  }

  @override
  Future<SavedSearchDto> saveSavedSearch({
    required String name,
    required String filterKind,
    String? filterValue,
    required String query,
    SavedSearchViewDto? view,
  }) async {
    final saved = SavedSearchDto(
      id: _savedSearches.length + 1,
      name: name,
      filterKind: filterKind,
      filterValue: filterValue,
      query: query,
      view:
          view ??
          const SavedSearchViewDto(
            sortKey: 'random',
            sortAscending: false,
            viewMode: 'wall',
            paneMode: 'wall',
            showSidebar: true,
            showExtensions: false,
          ),
      pinned: false,
      position: _savedSearches.length,
      updatedAt: 0,
    );
    _savedSearches.add(saved);
    return saved;
  }

  @override
  Future<SavedSearchDto> updateSavedSearch({
    required int id,
    required String filterKind,
    String? filterValue,
    required String query,
    SavedSearchViewDto? view,
  }) async {
    return _savedSearches.firstWhere((saved) => saved.id == id);
  }

  @override
  Future<SavedSearchDto> renameSavedSearch({
    required int id,
    required String name,
  }) async {
    return _savedSearches.firstWhere((saved) => saved.id == id);
  }

  @override
  Future<SavedSearchDto> setSavedSearchPinned({
    required int id,
    required bool pinned,
  }) async {
    return _savedSearches.firstWhere((saved) => saved.id == id);
  }

  @override
  Future<void> reorderSavedSearches({required Int64List orderedIds}) async {}

  @override
  Future<void> deleteSavedSearch({required int id}) async {
    _savedSearches.removeWhere((saved) => saved.id == id);
  }

  @override
  Future<List<CollectionDto>> listCollections() async {
    final ids = _collectionNames.keys.toList()..sort();
    return <CollectionDto>[for (final id in ids) _collectionDto(id)];
  }

  @override
  Future<CollectionDto> createCollection({required String name}) async {
    final id = _nextCollectionId++;
    _collectionNames[id] = name.trim();
    _collectionPaths[id] = <String>{};
    _bump();
    return _collectionDto(id);
  }

  @override
  Future<void> renameCollection({required int id, required String name}) async {
    if (_collectionNames.containsKey(id)) _collectionNames[id] = name.trim();
  }

  @override
  Future<void> deleteCollection({required int id}) async {
    _collectionNames.remove(id);
    _collectionPaths.remove(id);
  }

  @override
  Future<Int64List> getAssetCollections({required String path}) async {
    return Int64List.fromList(<int>[
      for (final entry in _collectionPaths.entries)
        if (entry.value.contains(path)) entry.key,
    ]);
  }

  @override
  Future<BigInt> addAssetsToCollection({
    required int id,
    required List<String> paths,
  }) async {
    final members = _collectionPaths.putIfAbsent(id, () => <String>{});
    var added = 0;
    for (final path in paths) {
      if (members.add(path)) added++;
    }
    _bump();
    return BigInt.from(added);
  }

  @override
  Future<BigInt> removeAssetsFromCollection({
    required int id,
    required List<String> paths,
  }) async {
    final members = _collectionPaths.putIfAbsent(id, () => <String>{});
    var removed = 0;
    for (final path in paths) {
      if (members.remove(path)) removed++;
    }
    _bump();
    return BigInt.from(removed);
  }

  @override
  Future<BigInt> exportCollectionPaths({
    required int id,
    required String destPath,
  }) async => BigInt.from(_collectionPaths[id]?.length ?? 0);

  @override
  Future<BigInt> batchSetFavorite({
    required List<String> paths,
    required bool favorite,
  }) async {
    _replace(paths, (item) => _copyItem(item, favorite: favorite));
    _bump();
    return BigInt.from(paths.length);
  }

  @override
  Future<BigInt> batchSetStar({
    required List<String> paths,
    required int star,
  }) async {
    _replace(paths, (item) => _copyItem(item, star: star));
    _bump();
    return BigInt.from(paths.length);
  }

  @override
  Future<BigInt> batchAddTag({
    required List<String> paths,
    required String tag,
  }) async {
    _replace(paths, (item) {
      if (item.tags.any((entry) => entry.name == tag)) return item;
      return _copyItem(
        item,
        tags: <TagItemDto>[
          ...item.tags,
          TagItemDto(name: tag, category: 'manual', score: 0, manual: true),
        ],
      );
    });
    _bump();
    return BigInt.from(paths.length);
  }

  @override
  Future<BigInt> batchRemoveTag({
    required List<String> paths,
    required String tag,
  }) async {
    _replace(
      paths,
      (item) => _copyItem(
        item,
        tags: item.tags.where((entry) => entry.name != tag).toList(),
      ),
    );
    _bump();
    return BigInt.from(paths.length);
  }

  @override
  Future<BigInt> exportAssets({
    required List<String> paths,
    required String format,
    required String destPath,
  }) async => BigInt.from(paths.length);

  @override
  Future<String> repairAsset({required String path}) async => '已修复原文件';

  @override
  Future<String> exportRepairedCopy({
    required String path,
    required String outputPath,
  }) async => '已导出修复副本';

  @override
  Future<bool> ffmpegAvailable() async => true;

  @override
  Future<DedupSummaryDto> getDedupSummary({required String kind}) async {
    return DedupSummaryDto(
      kind: kind,
      groupCount: BigInt.zero,
      itemCount: BigInt.zero,
      pendingCount: BigInt.zero,
      ignoredCount: BigInt.zero,
      doneCount: BigInt.zero,
      preselectedCount: BigInt.zero,
      reclaimableBytes: BigInt.zero,
      similarThreshold: 12,
      similarScanning: false,
      similarProgressText: '',
    );
  }

  @override
  Future<List<DedupGroupDto>> listDedupGroups({
    required String kind,
    required String query,
    required String statusFilter,
    required String sort,
  }) async => statusFilter == 'pending' ? dedupGroups : const <DedupGroupDto>[];

  @override
  Future<void> setDedupKeeper({
    required String kind,
    required String groupKey,
    required String keeperPath,
  }) async {}

  @override
  Future<BigInt> preselectDedup({required String kind}) async => BigInt.zero;

  @override
  Future<void> markDedupGroup({
    required String kind,
    required String groupKey,
    required String status,
  }) async {}

  @override
  Future<BigInt> trashDedupGroup({
    required String kind,
    required String groupKey,
  }) async => BigInt.zero;

  @override
  Future<BigInt> trashPreselectedDedup({required String kind}) async =>
      BigInt.zero;

  @override
  Future<void> startSimilarScan() async {}

  @override
  Future<SimilarThresholdPreviewDto> previewSimilarThreshold({
    required int threshold,
  }) async => SimilarThresholdPreviewDto(
    threshold: threshold,
    groupCount: BigInt.zero,
    itemCount: BigInt.zero,
    reclaimableBytes: BigInt.zero,
  );

  @override
  Future<void> setSimilarThreshold({required int threshold}) async {}

  @override
  Future<List<SimilarMatchDto>> findSimilar({
    required String anchorPath,
    required int threshold,
    required int limit,
  }) async => const <SimilarMatchDto>[];

  @override
  Future<List<WallItemDto>> getItemsDetail({
    required List<String> paths,
  }) async => <WallItemDto>[
    for (final path in paths)
      for (final item in _items)
        if (item.path == path) item,
  ];

  @override
  Future<TagQueueStatusDto> getTagQueueStatus() async => TagQueueStatusDto(
    paused: false,
    cancelling: false,
    pending: 0,
    running: 0,
    error: 0,
    done: 0,
    total: 0,
    completed: 0,
    failed: 0,
    elapsedSecs: 0,
    throughputPerSec: 0,
    etaSecs: null,
    lastError: null,
    lastErrorPath: null,
    device: null,
    gpuAvailable: null,
    message: null,
  );

  @override
  Future<void> pauseTagQueue() async {}

  @override
  Future<void> resumeTagQueue() async {}

  @override
  Future<void> cancelTagQueue() async {}

  @override
  Future<BigInt> retagPaths({required List<String> paths}) async =>
      BigInt.from(paths.length);

  @override
  Future<BigInt> prioritizeTagJobs({required List<String> paths}) async =>
      BigInt.from(paths.length);

  @override
  Future<List<TagJobErrorDto>> getTagJobErrors({required int limit}) async =>
      const <TagJobErrorDto>[];

  @override
  Future<bool> getAllowCpuTagging() async => true;

  @override
  Future<void> setAllowCpuTagging({required bool allow}) async {}

  @override
  Future<TagThresholdsDto> getTagThresholds() async => const TagThresholdsDto(
    categories: <TagThresholdOverrideDto>[],
    overrides: <TagThresholdOverrideDto>[],
  );

  @override
  Future<void> setCategoryThreshold({
    required String category,
    required double threshold,
  }) async {}

  @override
  Future<void> setTagThreshold({
    required String tag,
    double? threshold,
  }) async {}

  @override
  Future<BigInt> recomputeTagThresholds({required List<String> paths}) async =>
      BigInt.from(paths.length);

  @override
  Future<List<TagReviewAssetDto>> getPendingTagReviews({
    required int limit,
  }) async => const <TagReviewAssetDto>[];

  @override
  Future<void> reviewTagCandidate({
    required String path,
    required String tag,
    required String state,
  }) async {}

  @override
  Future<void> reviewAssetCandidates({
    required String path,
    required String state,
  }) async {}

  @override
  Future<IngestConfigDto> getIngestConfig() async =>
      const IngestConfigDto(endpoint: '', hasToken: false);

  @override
  Future<void> setIngestConnection({
    required String endpoint,
    String? token,
  }) async {}

  @override
  Future<void> clearIngestToken() async {}

  @override
  Future<IngestSnapshotDto> fetchIngestSnapshot() async => IngestSnapshotDto(
    enabled: false,
    configured: false,
    endpoint: null,
    pending: 0,
    pendingItems: const <IngestReviewItemDto>[],
    taggerRequestsTotal: BigInt.zero,
    modelErrorsTotal: BigInt.zero,
    modelErrorStreak: BigInt.zero,
    taggerUnavailableReviews: 0,
    reviewTotal: 0,
    sources: const <IngestSourceDto>[],
  );

  @override
  Future<List<IngestReviewItemDto>> fetchIngestReviews() async =>
      const <IngestReviewItemDto>[];

  @override
  Future<void> setIngestQueue({required bool enabled}) async {}

  @override
  Future<BigInt> requeueIngestReviews({required List<String> ids}) async =>
      BigInt.from(ids.length);

  @override
  Future<LocalTaggerHealthDto> probeLocalTagger() async =>
      const LocalTaggerHealthDto(
        running: false,
        status: 'stopped',
        device: 'cpu',
        classCount: 0,
        detail: '未启动',
      );

  @override
  Future<bool> startTaggerSupervisor() async => true;

  @override
  Future<void> stopTaggerSupervisor() async {}

  @override
  Future<ImportLabStatusDto> getImportLabStatus() async => ImportLabStatusDto(
    scanning: false,
    phase: 'idle',
    discovered: BigInt.zero,
    processed: BigInt.zero,
    total: BigInt.zero,
    throughput: 0,
    etaSecs: null,
    sourceName: '',
    sourceIndex: 0,
    sourceTotal: 0,
    statusText: '空闲',
    hasSummary: false,
    imported: 0,
    updated: 0,
    skipped: 0,
    removed: 0,
    failed: 0,
    elapsedSecs: 0,
    cancelled: false,
  );

  @override
  Future<List<WallItemDto>> getRecentImports({required int limit}) async =>
      const <WallItemDto>[];

  @override
  Future<List<TagVocabularyItemDto>> listTagVocabulary() async =>
      const <TagVocabularyItemDto>[];

  @override
  Future<void> setTagBlocked({
    required String name,
    required bool blocked,
  }) async {}

  @override
  Future<BigInt> renameTag({
    required String oldName,
    required String newName,
  }) async => BigInt.zero;

  @override
  Future<BigInt> mergeTags({
    required String source,
    required String target,
  }) async => BigInt.zero;

  CollectionDto _collectionDto(int id) {
    final members = _collectionPaths[id] ?? const <String>{};
    final ordered = members.toList()..sort();
    WallItemDto? cover;
    for (final path in ordered) {
      for (final item in _items) {
        if (item.path == path) {
          cover = item;
          break;
        }
      }
      if (cover != null) break;
    }
    return CollectionDto(
      id: id,
      name: _collectionNames[id] ?? '相册 $id',
      count: BigInt.from(members.length),
      coverPath: cover?.path,
      coverThumb256: cover?.thumb256,
      coverThumb512: cover?.thumb512,
    );
  }

  void _replace(
    List<String> paths,
    WallItemDto Function(WallItemDto item) update,
  ) {
    for (var index = 0; index < _items.length; index += 1) {
      if (paths.contains(_items[index].path)) {
        _items[index] = update(_items[index]);
      }
    }
  }

  ActionResultDto _finish(String message) {
    _bump();
    _canUndo = true;
    _undoLabel = message;
    return ActionResultDto(
      affected: 1,
      canUndo: _canUndo,
      undoLabel: _undoLabel,
      message: message,
      revision: BigInt.from(_revision),
    );
  }

  void _bump() {
    _revision += 1;
  }

  LibrarySummaryDto _summary() {
    final counts = <String, int>{};
    final facets = <String, TagFacetDto>{};
    for (final item in _items) {
      for (final tag in item.tags) {
        final key = '${tag.category}|${tag.name}';
        counts[tag.name] = (counts[tag.name] ?? 0) + 1;
        facets[key] = TagFacetDto(
          name: tag.name,
          category: tag.category,
          count: counts[tag.name]!,
          coverPath: item.path,
          coverThumb: item.thumb256,
        );
      }
    }
    return LibrarySummaryDto(
      totalItems: _items.length,
      favoriteCount: _items.where((item) => item.favorite).length,
      roots: List<String>.of(_roots),
      ratingCounts: const <BucketFacetDto>[],
      groupFacets: const <BucketFacetDto>[],
      tagFacets: facets.values.toList(),
      canUndo: _canUndo,
      undoLabel: _undoLabel,
      scanning: false,
      statusText: '空闲',
      revision: BigInt.from(_revision),
    );
  }
}

WallItemDto _copyItem(
  WallItemDto item, {
  bool? favorite,
  int? star,
  List<TagItemDto>? tags,
}) {
  return WallItemDto(
    id: item.id,
    path: item.path,
    title: item.title,
    width: item.width,
    height: item.height,
    group: item.group,
    rating: item.rating,
    star: star ?? item.star,
    favorite: favorite ?? item.favorite,
    bytes: item.bytes,
    mtime: item.mtime,
    capturedAt: item.capturedAt,
    thumb256: item.thumb256,
    thumb512: item.thumb512,
    tags: tags ?? item.tags,
    metadataJson: item.metadataJson,
    phash: item.phash,
    libraryRoot: item.libraryRoot,
  );
}
