import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'package:kanalib_desktop/src/rust/api/types.dart';
import 'package:kanalib_desktop/src/state/app_controller.dart';
import 'package:kanalib_desktop/src/views/inspector_panel.dart';
import 'package:kanalib_desktop/src/views/organize_workspace.dart';
import 'package:kanalib_desktop/src/views/settings_modal.dart';

import 'app_controller_test.dart' as fixtures;

void main() {
  group('Wave 3 organize workspace', () {
    testWidgets('scrolling near the bottom loads the next page', (tester) async {
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[
          for (var index = 0; index < 300; index += 1) _wallItem('img-$index'),
        ],
      );
      final controller = await _boot(backend);
      controller.enterOrganizeMode();

      await tester.binding.setSurfaceSize(const Size(1280, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(body: OrganizeWorkspace(controller: controller)),
        ),
      );
      await tester.pumpAndSettle();
      expect(controller.items, hasLength(240));

      final before = backend.queryCalls;
      await tester.drag(
        find.byKey(const ValueKey<String>('organize-grid')),
        const Offset(0, -12000),
      );
      await tester.pumpAndSettle();

      expect(backend.queryCalls, greaterThan(before));
      expect(controller.items.length, greaterThan(240));
    });

    test('partial trash only clears the paths that disappeared', () async {
      final backend = _PartialTrashBackend(
        items: <WallItemDto>[_wallItem('a'), _wallItem('b'), _wallItem('c')],
      );
      final controller = await _boot(backend);
      controller.enterOrganizeMode();
      controller.toggleOrganizeSelect(_path('a'));
      controller.toggleOrganizeSelect(_path('b'));
      expect(controller.organizeSelection, hasLength(2));

      await controller.batchTrash();

      expect(controller.organizeSelection, contains(_path('b')));
      expect(controller.organizeSelection, isNot(contains(_path('a'))));
    });
  });

  group('Wave 3 settings modal', () {
    testWidgets('800x600 renders and removal asks for confirmation', (
      tester,
    ) async {
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[_wallItem('a')],
        roots: <String>['C:\\library'],
      );
      final controller = await _boot(backend);
      controller.openSettings();

      await tester.binding.setSurfaceSize(const Size(800, 600));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(body: SettingsModal(controller: controller)),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.byKey(const ValueKey<String>('settings-center')), findsOneWidget);
      expect(tester.takeException(), isNull);

      final remove = find.byKey(
        const ValueKey<String>('settings-remove-root-C:\\library'),
      );
      await tester.ensureVisible(remove);
      await tester.tap(remove);
      await tester.pumpAndSettle();

      expect(
        find.byKey(const ValueKey<String>('settings-remove-root-confirm')),
        findsOneWidget,
      );
      expect(backend.log, isNot(contains('removeLibraryRoot')));

      await tester.tap(
        find.byKey(const ValueKey<String>('settings-remove-root-confirm')),
      );
      await tester.pumpAndSettle();
      expect(backend.log, contains('removeLibraryRoot'));
      expect(tester.takeException(), isNull);
    });
  });

  group('Wave 3 sort order', () {
    test('resolution and aspect honor ascending', () async {
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[
          _wallItem('small', width: 800, height: 600),
          _wallItem('wide', width: 1920, height: 1080),
          _wallItem('tall', width: 1080, height: 1920),
        ],
      );
      final controller = await _boot(backend);

      await controller.setSort(SortMode.resolution, ascending: true);
      expect(
        controller.items.map((item) => item.id),
        <String>['small', 'wide', 'tall'],
      );

      await controller.setSort(SortMode.resolution, ascending: false);
      expect(
        controller.items.map((item) => item.id),
        <String>['tall', 'wide', 'small'],
      );

      await controller.setSort(SortMode.aspect, ascending: true);
      expect(controller.items.first.id, 'tall');
      expect(controller.items.last.id, 'wide');

      await controller.setSort(SortMode.aspect, ascending: false);
      expect(controller.items.first.id, 'wide');
      expect(controller.items.last.id, 'tall');
    });
  });

  group('Wave 3 compare keeper', () {
    test('dedup compare writes the keeper through to the backend', () async {
      final a = _wallItem('a');
      final b = _wallItem('b');
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[a, b],
      );
      backend.dedupGroups = <DedupGroupDto>[
        DedupGroupDto(
          groupKey: 'exact-ab',
          kind: 'exact',
          status: 'pending',
          keeperPath: a.path,
          reclaimableBytes: BigInt.from(1024),
          items: <DedupItemDto>[
            DedupItemDto(
              item: a,
              isKeeper: true,
              isProtected: false,
              distance: 0,
            ),
            DedupItemDto(
              item: b,
              isKeeper: false,
              isProtected: false,
              distance: 0,
            ),
          ],
        ),
      ];
      final controller = await _boot(backend);
      controller.openCompare(
        <WallItemDto>[a, b],
        dedupKind: 'exact',
        dedupGroupKey: 'exact-ab',
        keeperPath: a.path,
      );

      await controller.setCompareKeeper(b);

      expect(controller.compareKeeperPath, b.path);
      expect(
        backend.log,
        contains('setDedupKeeper:exact-ab:${b.path}'),
      );
      expect(backend.dedupGroups.single.keeperPath, b.path);
    });
  });

  group('Wave 3 inspector', () {
    testWidgets('tag expansion survives switching items', (tester) async {
      final tags = <TagItemDto>[
        for (var index = 0; index < 20; index += 1)
          _tag('tag-$index', category: 'general'),
      ];
      final backend = fixtures.FakeLibraryBackend(
        items: <WallItemDto>[
          _wallItem('a', tags: tags),
          _wallItem('b', tags: tags),
        ],
      );
      final controller = await _boot(backend);
      controller.selectItem(controller.items.first);

      await tester.binding.setSurfaceSize(const Size(1280, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(body: InspectorPanel(controller: controller)),
        ),
      );
      await tester.pumpAndSettle();

      final toggle = find.byKey(
        const ValueKey<String>('inspector-tag-toggle'),
      );
      await tester.ensureVisible(toggle);
      await tester.tap(toggle);
      await tester.pumpAndSettle();
      expect(find.text('收起标签'), findsOneWidget);

      controller.selectItem(controller.items.last);
      await tester.pumpAndSettle();
      expect(find.text('收起标签'), findsOneWidget);
    });
  });
}

class _PartialTrashBackend extends fixtures.FakeLibraryBackend {
  _PartialTrashBackend({required super.items});

  @override
  Future<ActionResultDto> moveToTrash({required List<String> paths}) {
    return super.moveToTrash(
      paths: paths.where((path) => path.endsWith('a.jpg')).toList(),
    );
  }
}

Future<AppController> _boot(fixtures.FakeLibraryBackend backend) async {
  final controller = AppController(backend, autoPoll: false);
  addTearDown(controller.dispose);
  await controller.init();
  return controller;
}

String _path(String id) => 'C:\\library\\$id.jpg';

WallItemDto _wallItem(
  String id, {
  int width = 1920,
  int height = 1080,
  List<TagItemDto> tags = const <TagItemDto>[],
}) {
  return WallItemDto(
    id: id,
    path: _path(id),
    title: id,
    width: width,
    height: height,
    group: '',
    rating: '',
    star: 0,
    favorite: false,
    bytes: BigInt.from(1024),
    mtime: BigInt.from(1700000000),
    capturedAt: BigInt.from(1699900000),
    thumb256: null,
    thumb512: null,
    tags: tags,
    metadataJson: '{}',
    phash: null,
    libraryRoot: 'C:\\library',
  );
}

TagItemDto _tag(String name, {String category = 'general'}) {
  return TagItemDto(
    name: name,
    category: category,
    score: 0.9,
    manual: false,
  );
}
