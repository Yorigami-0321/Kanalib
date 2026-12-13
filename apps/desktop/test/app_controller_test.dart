import 'dart:math' as math;

import 'package:flutter_test/flutter_test.dart';
import 'package:kanalib_desktop/src/rust/api/types.dart';
import 'package:kanalib_desktop/src/state/app_controller.dart';
import 'package:kanalib_desktop/src/state/library_backend.dart';

void main() {
  group('AppController', () {
    test('initializes summary and first wall page', () async {
      final backend = FakeLibraryBackend(
        items: [_item('a'), _item('b'), _item('c')],
      );
      final controller = await _boot(backend);

      expect(controller.summary?.totalItems, 3);
      expect(controller.items, hasLength(3));
      expect(controller.totalItems, 3);
      expect(controller.hasMore, isFalse);
      expect(controller.sortMode, SortMode.random);
      expect(controller.ascending, isFalse);
      final query = backend.lastQuery!;
      expect(query.offset, 0);
      expect(query.limit, 240);
      expect(query.sort, 'random');
      expect(query.ascending, isFalse);
      expect(backend.log, contains('initLibrary'));
    });

    test('sidebar starts expanded and toggles collapsed', () async {
      final backend = FakeLibraryBackend(items: [_item('a')]);
      final controller = await _boot(backend);

      expect(controller.sidebarExpanded, isTrue);
      controller.toggleSidebar();
      expect(controller.sidebarExpanded, isFalse);
      controller.toggleSidebar();
      expect(controller.sidebarExpanded, isTrue);
    });

    test('navigates tags, favorites and resets to the wall', () async {
      final backend = FakeLibraryBackend(
        items: [
          _item('a', tags: [_tag('风景', manual: false)]),
          _item('b', tags: [_tag('人物', manual: true)]),
          _item('c', favorite: true),
        ],
      );
      final controller = await _boot(backend);

      await controller.goTag('风景');
      expect(controller.route.kind, AppRouteKind.tag);
      expect(controller.route.arg, '风景');
      expect(backend.lastQuery?.tag, '风景');
      expect(controller.items.map((item) => item.id), ['a']);

      await controller.goFavs();
      expect(controller.route.kind, AppRouteKind.favs);
      expect(backend.lastQuery?.favoriteOnly, isTrue);
      expect(controller.items.map((item) => item.id), ['c']);

      await controller.goWall();
      expect(controller.route.kind, AppRouteKind.wall);
      expect(backend.lastQuery?.tag, isNull);
      expect(backend.lastQuery?.favoriteOnly, isFalse);
    });

    test('search and sort mutate the wall query', () async {
      final backend = FakeLibraryBackend(
        items: [
          _item('cat', title: 'cat portrait'),
          _item('dog', title: 'dog portrait', star: 5),
          _item('cat-2', title: 'another cat'),
        ],
      );
      final controller = await _boot(backend);

      await controller.setSearchQuery('cat');
      expect(backend.lastQuery?.q, 'cat');
      expect(controller.items, hasLength(2));

      await controller.setSort(SortMode.stars, ascending: true);
      expect(backend.lastQuery?.sort, 'stars');
      expect(backend.lastQuery?.ascending, isTrue);
      expect(controller.sortMode, SortMode.stars);
      expect(controller.ascending, isTrue);

      await controller.rerollRandom(1234);
      expect(backend.lastQuery?.sort, 'random');
      expect(backend.lastQuery?.seed, 1234);
    });

    test('loadMore appends the next page without duplicates', () async {
      final backend = FakeLibraryBackend(
        items: [for (var index = 0; index < 250; index++) _item('img-$index')],
      );
      final controller = await _boot(backend);

      expect(controller.items, hasLength(240));
      expect(controller.totalItems, 250);
      expect(controller.hasMore, isTrue);

      await controller.loadMore();
      expect(controller.items, hasLength(250));
      expect(controller.totalItems, 250);
      expect(controller.hasMore, isFalse);
      expect(backend.lastQuery?.offset, 240);
    });

    test('favorite, star, tag and undo mutations refresh state', () async {
      final backend = FakeLibraryBackend(items: [_item('a')]);
      final controller = await _boot(backend);
      var item = controller.items.single;

      await controller.toggleFavorite(item);
      item = controller.items.single;
      expect(item.favorite, isTrue);
      expect(controller.summary?.favoriteCount, 1);
      expect(controller.toastMessage, contains('收藏'));
      expect(backend.log, contains('setFavorite'));

      await controller.setStar(item, 4);
      item = controller.items.single;
      expect(item.star, 4);
      expect(backend.log, contains('setStar'));

      await controller.addTag(item, '新标签');
      item = controller.items.single;
      expect(item.tags.map((tag) => tag.name), contains('新标签'));
      expect(backend.log, contains('addTag'));

      await controller.removeTag(item, '新标签');
      item = controller.items.single;
      expect(item.tags.map((tag) => tag.name), isNot(contains('新标签')));
      expect(backend.log, contains('removeTag'));

      backend.canUndo = true;
      await controller.undo();
      expect(backend.log, contains('undoLast'));
      expect(controller.toastMessage, contains('撤销'));
      expect(controller.summary?.canUndo, isFalse);
    });

    test(
      'watcher revision change refreshes summary and active query',
      () async {
        final backend = FakeLibraryBackend(items: [_item('a'), _item('b')]);
        final controller = await _boot(backend);
        await controller.pollScanStatus();
        expect(controller.summary?.totalItems, 2);

        final summaryCalls = backend.summaryCalls;
        final queryCalls = backend.queryCalls;
        backend.appendExternal(_item('watcher'));

        await controller.pollScanStatus();
        expect(backend.scanRevision, 1);
        expect(controller.summary?.totalItems, 3);
        expect(controller.items, hasLength(3));
        expect(backend.summaryCalls, greaterThan(summaryCalls));
        expect(backend.queryCalls, greaterThan(queryCalls));
      },
    );

    test('detail navigation steps and closes back to the wall', () async {
      final backend = FakeLibraryBackend(
        items: [_item('a'), _item('b'), _item('c')],
      );
      final controller = await _boot(backend);
      final first = controller.items[0];
      final second = controller.items[1];

      controller.openDetail(first, 0);
      expect(controller.route.kind, AppRouteKind.detail);
      expect(controller.inspectorOpen, isFalse);
      expect(controller.selectedItem?.id, first.id);

      controller.openInspector();
      expect(controller.inspectorOpen, isTrue);

      controller.stepDetail(1);
      expect(controller.selectedItem?.id, second.id);
      expect(controller.detailIndex, 1);
      expect(controller.inspectorOpen, isTrue);

      controller.closeDetail();
      expect(controller.route.kind, AppRouteKind.wall);
      expect(controller.inspectorOpen, isFalse);
      expect(controller.selectedItem, isNull);
    });

    test('trashing the selected item closes the inspector', () async {
      final backend = FakeLibraryBackend(items: [_item('a'), _item('b')]);
      final controller = await _boot(backend);

      final selected = controller.items[0];
      final remaining = controller.items[1].id;
      controller.openDetail(selected, 0);
      controller.openInspector();
      expect(controller.inspectorOpen, isTrue);
      await controller.trashItems([selected]);

      expect(backend.log, contains('moveToTrash'));
      expect(controller.items.map((item) => item.id), [remaining]);
      expect(controller.inspectorOpen, isFalse);
      expect(controller.route.kind, AppRouteKind.wall);
      expect(controller.selectedItem, isNull);
    });
  });
}

Future<AppController> _boot(FakeLibraryBackend backend) async {
  final controller = AppController(backend, autoPoll: false);
  addTearDown(controller.dispose);
  await controller.init();
  return controller;
}

WallItemDto _item(
  String id, {
  String? title,
  bool favorite = false,
  int star = 0,
  String rating = '',
  String group = '',
  List<TagItemDto> tags = const [],
}) {
  return WallItemDto(
    id: id,
    path: 'C:\\library\\$id.jpg',
    title: title ?? id,
    width: 1920,
    height: 1080,
    group: group,
    rating: rating,
    star: star,
    favorite: favorite,
    bytes: BigInt.from(1024 * 1024),
    mtime: BigInt.from(1700000000),
    capturedAt: BigInt.from(1699900000),
    thumb256: null,
    thumb512: null,
    tags: tags,
    metadataJson: '{"Make":"Canon","Model":"EOS R5","FNumber":2.8}',
    phash: null,
    libraryRoot: 'C:\\library',
  );
}

TagItemDto _tag(
  String name, {
  bool manual = false,
  String category = 'general',
  double score = 0.91,
}) {
  return TagItemDto(
    name: name,
    category: category,
    score: score,
    manual: manual,
  );
}

class FakeLibraryBackend implements LibraryBackend {
  FakeLibraryBackend({List<WallItemDto>? items, List<String>? roots})
    : _items = [...?items],
      _roots = [
        ...(roots ?? const ['C:\\library']),
      ];

  final List<WallItemDto> _items;
  final List<String> _roots;
  final List<String> log = [];
  final List<WallQueryDto> queries = [];
  final Map<String, String> settings = {};

  int revision = 0;
  int scanRevision = 0;
  bool scanning = false;
  bool canUndo = false;
  String? undoLabel;
  int summaryCalls = 0;
  int queryCalls = 0;

  WallQueryDto? get lastQuery => queries.isEmpty ? null : queries.last;

  @override
  Future<LibrarySummaryDto> initLibrary({
    String? folder,
    String? rulesFile,
  }) async {
    log.add('initLibrary');
    return _summary();
  }

  @override
  Future<LibrarySummaryDto> getLibrarySummary() async {
    summaryCalls++;
    return _summary();
  }

  @override
  Future<WallPageDto> queryWall({required WallQueryDto query}) async {
    queryCalls++;
    queries.add(query);
    var items = _items.where((item) {
      if (query.favoriteOnly && !item.favorite) return false;
      if (query.tag != null && !item.tags.any((tag) => tag.name == query.tag)) {
        return false;
      }
      if (query.group != null && item.group != query.group) return false;
      if (query.rating != null && item.rating != query.rating) return false;
      final term = query.q?.toLowerCase();
      if (term != null &&
          term.isNotEmpty &&
          !item.title.toLowerCase().contains(term) &&
          !item.path.toLowerCase().contains(term)) {
        return false;
      }
      return true;
    }).toList();

    items = _sorted(items, query);
    final total = items.length;
    final start = query.offset.clamp(0, total);
    final end = math.min(total, start + query.limit);
    return WallPageDto(
      items: items.sublist(start, end),
      total: total,
      hasMore: end < total,
      revision: BigInt.from(revision),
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
      scanning: scanning,
      phase: scanning ? 'scan' : 'idle',
      discovered: BigInt.from(_items.length),
      processed: BigInt.from(_items.length),
      total: BigInt.from(_items.length),
      statusText: scanning ? '正在扫描' : '空闲',
      revision: BigInt.from(scanRevision),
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
    scanning = true;
    scanRevision++;
  }

  @override
  Future<ActionResultDto> setFavorite({
    required List<String> paths,
    required bool favorite,
  }) async {
    log.add('setFavorite');
    _replaceWhere(paths, (item) => _copyItem(item, favorite: favorite));
    return _finish(favorite ? '已收藏' : '已取消收藏');
  }

  @override
  Future<ActionResultDto> setStar({
    required List<String> paths,
    required int star,
  }) async {
    log.add('setStar');
    _replaceWhere(paths, (item) => _copyItem(item, star: star));
    return _finish('已设置为 $star 星');
  }

  @override
  Future<ActionResultDto> addTag({
    required List<String> paths,
    required String tag,
  }) async {
    log.add('addTag');
    _replaceWhere(paths, (item) {
      if (item.tags.any((entry) => entry.name == tag)) return item;
      return _copyItem(
        item,
        tags: [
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
    _replaceWhere(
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
    canUndo = false;
    undoLabel = null;
    _bump();
    return ActionResultDto(
      affected: 1,
      canUndo: false,
      message: '已撤销上一步',
      revision: BigInt.from(revision),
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
    log.add('openExternally:$path');
  }

  @override
  Future<void> revealInExplorer({required String path}) async {
    log.add('revealInExplorer:$path');
  }

  @override
  Future<String?> getSetting({required String key}) async => settings[key];

  @override
  Future<void> setSetting({required String key, required String value}) async {
    settings[key] = value;
  }

  void appendExternal(WallItemDto item) {
    _items.add(item);
    _bump();
  }

  void _replaceWhere(
    List<String> paths,
    WallItemDto Function(WallItemDto item) update,
  ) {
    for (var index = 0; index < _items.length; index++) {
      if (paths.contains(_items[index].path)) {
        _items[index] = update(_items[index]);
      }
    }
  }

  ActionResultDto _finish(String message) {
    _bump();
    canUndo = true;
    undoLabel = message;
    return ActionResultDto(
      affected: 1,
      canUndo: canUndo,
      undoLabel: undoLabel,
      message: message,
      revision: BigInt.from(revision),
    );
  }

  void _bump() {
    revision++;
    scanRevision = revision;
  }

  LibrarySummaryDto _summary() {
    final groups = <String, int>{};
    final tags = <String, TagFacetDto>{};
    for (final item in _items) {
      if (item.group.isNotEmpty) {
        groups[item.group] = (groups[item.group] ?? 0) + 1;
      }
      for (final tag in item.tags) {
        final key = '${tag.category}|${tag.name}';
        final existing = tags[key];
        tags[key] = TagFacetDto(
          name: tag.name,
          category: tag.category,
          count: (existing?.count ?? 0) + 1,
          coverPath: existing?.coverPath ?? item.path,
          coverThumb: existing?.coverThumb ?? item.thumb256,
        );
      }
    }
    const ratings = <String, String>{
      'G': 'G 一般',
      'S': 'S 敏感',
      'Q': 'Q 存疑',
      'E': 'E 限制',
    };
    return LibrarySummaryDto(
      totalItems: _items.length,
      favoriteCount: _items.where((item) => item.favorite).length,
      roots: List.of(_roots),
      ratingCounts: [
        for (final entry in ratings.entries)
          BucketFacetDto(
            key: entry.key,
            label: entry.value,
            count: _items.where((item) => item.rating == entry.key).length,
          ),
      ],
      groupFacets: [
        for (final entry in groups.entries)
          BucketFacetDto(key: entry.key, label: entry.key, count: entry.value),
      ],
      tagFacets: tags.values.toList(),
      canUndo: canUndo,
      undoLabel: undoLabel,
      scanning: scanning,
      statusText: scanning ? '正在扫描' : '空闲',
      revision: BigInt.from(revision),
    );
  }
}

List<WallItemDto> _sorted(List<WallItemDto> items, WallQueryDto query) {
  var result = [...items];
  int compare(WallItemDto a, WallItemDto b) {
    switch (query.sort) {
      case 'name':
        return a.title.compareTo(b.title);
      case 'stars':
        return a.star.compareTo(b.star);
      case 'resolution':
        return (a.width * a.height).compareTo(b.width * b.height);
      case 'aspect':
        return (a.width / a.height).compareTo(b.width / b.height);
      case 'random':
        return a.id.compareTo(b.id);
      case 'time':
      default:
        return a.mtime.compareTo(b.mtime);
    }
  }

  result.sort(compare);
  if (!query.ascending) result = result.reversed.toList();
  return result;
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
