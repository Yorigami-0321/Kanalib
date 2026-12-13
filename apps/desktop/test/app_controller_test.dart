import 'dart:math' as math;

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show Int64List;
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

    test('items view is cached until the list actually mutates', () async {
      final backend = FakeLibraryBackend(items: [_item('a'), _item('b')]);
      final controller = await _boot(backend);

      final first = controller.items;
      expect(identical(controller.items, first), isTrue);

      await controller.pollScanStatus();
      expect(identical(controller.items, first), isTrue);

      await controller.setSort(SortMode.name);
      expect(identical(controller.items, first), isFalse);

      final afterSort = controller.items;
      await controller.pollScanStatus();
      expect(identical(controller.items, afterSort), isTrue);
    });

    test('addRoots immediately refreshes the status snapshot', () async {
      final backend = FakeLibraryBackend(items: [_item('a')]);
      final controller = await _boot(backend);
      backend.scanning = true;
      backend.scanRevision = 42;

      await controller.addRoots(<String>['D:\\new-root']);
      expect(controller.statusSnapshot?.scanning, isTrue);
      expect(controller.isScanning, isTrue);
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
  String? statusLastError;
  String? statusPendingRestoreHint;
  int summaryCalls = 0;
  int queryCalls = 0;
  final List<SourceInfoDto> remoteSources = <SourceInfoDto>[];
  final Set<String> apiKeys = <String>{};
  final List<SavedSearchDto> savedSearches = <SavedSearchDto>[];
  final Map<int, String> collectionNames = <int, String>{};
  final Map<int, Set<String>> collectionPaths = <int, Set<String>>{};
  List<DedupGroupDto> dedupGroups = <DedupGroupDto>[];
  List<SimilarMatchDto> similarMatches = <SimilarMatchDto>[];
  int similarThreshold = 12;
  bool similarScanning = false;
  int similarScanStarts = 0;
  final List<int> previewThresholds = <int>[];
  TagQueueStatusDto tagQueueStatus = _defaultTagQueueStatus();
  bool allowCpuTagging = true;
  TagThresholdsDto tagThresholds = _defaultTagThresholds();
  List<TagReviewAssetDto> pendingTagReviews = <TagReviewAssetDto>[];
  List<TagJobErrorDto> tagJobErrors = <TagJobErrorDto>[];
  IngestConfigDto ingestConfig = _defaultIngestConfig();
  IngestSnapshotDto ingestSnapshot = _defaultIngestSnapshot();
  List<IngestReviewItemDto> ingestReviews = <IngestReviewItemDto>[];
  LocalTaggerHealthDto localTaggerHealth = _defaultTaggerHealth();
  ImportLabStatusDto importLabStatus = _defaultImportLabStatus();
  List<WallItemDto> recentImports = <WallItemDto>[];
  List<TagVocabularyItemDto> tagVocabulary = <TagVocabularyItemDto>[];
  int _nextSourceId = 10;
  int _nextSavedId = 1;
  int _nextCollectionId = 1;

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
      if (query.collectionId != null &&
          !(collectionPaths[query.collectionId] ?? const <String>{}).contains(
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

  @override
  Future<StatusBarSnapshotDto> getStatusBarSnapshot() async {
    final total = _items.length;
    final tagged = _items.where((item) => item.tags.isNotEmpty).length;
    return StatusBarSnapshotDto(
      total: total,
      tagged: tagged,
      untagged: total - tagged,
      failed: 0,
      damaged: 0,
      scanning: scanning,
      phase: scanning ? 'scan' : 'idle',
      discovered: BigInt.from(total),
      processed: BigInt.from(total),
      scanTotal: BigInt.from(total),
      statusText: scanning ? '正在扫描' : '空闲',
      undoDepth: canUndo ? 1 : 0,
      undoLabel: undoLabel,
      lastError: statusLastError,
      pendingRestoreHint: statusPendingRestoreHint,
      revision: BigInt.from(scanRevision),
    );
  }

  @override
  Future<void> stopScan() async {
    log.add('stopScan');
    scanning = false;
    _bump();
  }

  @override
  Future<ActionResultDto> retryFailed() async {
    log.add('retryFailed');
    _bump();
    return ActionResultDto(
      affected: 1,
      canUndo: false,
      message: '已重新排队失败任务',
      revision: BigInt.from(revision),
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
      for (final source in remoteSources)
        _copySource(source, hasApiKey: apiKeys.contains('${source.id}')),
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
    settings['alias:$root'] = alias;
  }

  @override
  Future<SourceInfoDto> addImmichSource({
    required String name,
    required String baseUrl,
  }) async {
    log.add('addImmichSource');
    final source = SourceInfoDto(
      id: _nextSourceId++,
      kind: 'immich',
      name: name,
      locator: baseUrl,
      readOnly: true,
      hasApiKey: false,
    );
    remoteSources.add(source);
    return source;
  }

  @override
  Future<SourceInfoDto> addWebdavSource({
    required String name,
    required String baseUrl,
  }) async {
    log.add('addWebdavSource');
    final source = SourceInfoDto(
      id: _nextSourceId++,
      kind: 'webdav',
      name: name,
      locator: baseUrl,
      readOnly: true,
      hasApiKey: false,
    );
    remoteSources.add(source);
    return source;
  }

  @override
  Future<void> removeRemoteSource({required int id}) async {
    log.add('removeRemoteSource');
    remoteSources.removeWhere((source) => source.id == id);
  }

  @override
  Future<void> setSourceApiKey({
    required int id,
    required String apiKey,
  }) async {
    log.add('setSourceApiKey');
    apiKeys.add('$id');
  }

  @override
  Future<void> clearSourceApiKey({required int id}) async {
    log.add('clearSourceApiKey');
    apiKeys.remove('$id');
  }

  @override
  Future<SourceStatusDto> testRemoteSource({required int id}) async {
    log.add('testRemoteSource');
    final source = remoteSources.where((entry) => entry.id == id).first;
    return SourceStatusDto(
      kind: source.kind,
      locator: source.locator,
      online: true,
      assetCount: 0,
    );
  }

  @override
  Future<SourceSyncReportDto> syncRemoteSource({required int id}) async {
    log.add('syncRemoteSource');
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
    log.add('applyScanFilter');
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
  }) async {
    log.add('addIgnoredGlob');
    return true;
  }

  @override
  Future<int> restoreIgnoredPaths({required List<String> paths}) async {
    return paths.length;
  }

  @override
  Future<int> restoreIgnoredHashes({required List<String> hashes}) async {
    return hashes.length;
  }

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
  Future<void> removeProtectedPath({required String path}) async {
    log.add('removeProtectedPath');
  }

  @override
  Future<ActionResultDto> removeFromLibraryWithHash({
    required List<String> paths,
  }) => removeFromLibrary(paths: paths);

  @override
  Future<BackupPlanDto> getBackupPlan() async {
    return const BackupPlanDto(enabled: true, frequency: 'daily', keepFiles: 5);
  }

  @override
  Future<void> setBackupPlan({required BackupPlanDto plan}) async {
    log.add('setBackupPlan');
  }

  @override
  Future<BackupStatusDto> getBackupStatus() async {
    final hint = statusPendingRestoreHint;
    return BackupStatusDto(
      plan: const BackupPlanDto(
        enabled: true,
        frequency: 'daily',
        keepFiles: 5,
      ),
      running: false,
      pendingRestore: hint == null
          ? null
          : PendingRestoreDto(candidate: hint, staged: hint, userVersion: 1),
    );
  }

  @override
  Future<BackupReportDto> backupNow() async {
    log.add('backupNow');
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
    log.add('restoreBackup');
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
  Future<bool> cancelPendingRestore() async {
    log.add('cancelPendingRestore');
    final had = statusPendingRestoreHint != null;
    statusPendingRestoreHint = null;
    return had;
  }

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

  @override
  Future<List<SavedSearchDto>> listSavedSearches() async {
    return List<SavedSearchDto>.of(savedSearches);
  }

  @override
  Future<SavedSearchDto> saveSavedSearch({
    required String name,
    required String filterKind,
    String? filterValue,
    required String query,
    SavedSearchViewDto? view,
  }) async {
    log.add('saveSavedSearch');
    final saved = SavedSearchDto(
      id: _nextSavedId++,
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
      position: savedSearches.length,
      updatedAt: 0,
    );
    savedSearches.add(saved);
    _bump();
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
    log.add('updateSavedSearch');
    final index = savedSearches.indexWhere((saved) => saved.id == id);
    final current = savedSearches[index];
    final updated = SavedSearchDto(
      id: current.id,
      name: current.name,
      filterKind: filterKind,
      filterValue: filterValue,
      query: query,
      view: view ?? current.view,
      pinned: current.pinned,
      position: current.position,
      updatedAt: current.updatedAt + 1,
    );
    savedSearches[index] = updated;
    _bump();
    return updated;
  }

  @override
  Future<SavedSearchDto> renameSavedSearch({
    required int id,
    required String name,
  }) async {
    log.add('renameSavedSearch');
    final index = savedSearches.indexWhere((saved) => saved.id == id);
    final updated = SavedSearchDto(
      id: savedSearches[index].id,
      name: name,
      filterKind: savedSearches[index].filterKind,
      filterValue: savedSearches[index].filterValue,
      query: savedSearches[index].query,
      view: savedSearches[index].view,
      pinned: savedSearches[index].pinned,
      position: savedSearches[index].position,
      updatedAt: savedSearches[index].updatedAt + 1,
    );
    savedSearches[index] = updated;
    _bump();
    return updated;
  }

  @override
  Future<SavedSearchDto> setSavedSearchPinned({
    required int id,
    required bool pinned,
  }) async {
    log.add('setSavedSearchPinned');
    final index = savedSearches.indexWhere((saved) => saved.id == id);
    final current = savedSearches[index];
    final updated = _copySavedSearch(current, pinned: pinned);
    savedSearches[index] = updated;
    _bump();
    return updated;
  }

  @override
  Future<void> reorderSavedSearches({required Int64List orderedIds}) async {
    log.add('reorderSavedSearches');
    final byId = <int, SavedSearchDto>{
      for (final saved in savedSearches) saved.id: saved,
    };
    savedSearches.clear();
    for (final id in orderedIds) {
      final saved = byId[id.toInt()];
      if (saved != null) savedSearches.add(saved);
    }
    _bump();
  }

  @override
  Future<void> deleteSavedSearch({required int id}) async {
    log.add('deleteSavedSearch');
    savedSearches.removeWhere((saved) => saved.id == id);
    _bump();
  }

  @override
  Future<List<CollectionDto>> listCollections() async {
    final ids = collectionNames.keys.toList()..sort();
    return <CollectionDto>[for (final id in ids) _collectionDto(id)];
  }

  @override
  Future<CollectionDto> createCollection({required String name}) async {
    log.add('createCollection');
    final id = _nextCollectionId++;
    collectionNames[id] = name.trim();
    collectionPaths[id] = <String>{};
    _bump();
    return _collectionDto(id);
  }

  @override
  Future<void> renameCollection({required int id, required String name}) async {
    log.add('renameCollection');
    if (collectionNames.containsKey(id)) {
      collectionNames[id] = name.trim();
      _bump();
    }
  }

  @override
  Future<void> deleteCollection({required int id}) async {
    log.add('deleteCollection');
    collectionNames.remove(id);
    collectionPaths.remove(id);
    _bump();
  }

  @override
  Future<Int64List> getAssetCollections({required String path}) async {
    final ids = <int>[
      for (final entry in collectionPaths.entries)
        if (entry.value.contains(path)) entry.key,
    ];
    return Int64List.fromList(ids);
  }

  @override
  Future<BigInt> addAssetsToCollection({
    required int id,
    required List<String> paths,
  }) async {
    log.add('addAssetsToCollection');
    final members = collectionPaths.putIfAbsent(id, () => <String>{});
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
    log.add('removeAssetsFromCollection');
    final members = collectionPaths.putIfAbsent(id, () => <String>{});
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
  }) async {
    log.add('exportCollectionPaths');
    return BigInt.from(collectionPaths[id]?.length ?? 0);
  }

  @override
  Future<BigInt> batchSetFavorite({
    required List<String> paths,
    required bool favorite,
  }) async {
    log.add('batchSetFavorite');
    _replaceWhere(paths, (item) => _copyItem(item, favorite: favorite));
    _bump();
    return BigInt.from(paths.length);
  }

  @override
  Future<BigInt> batchSetStar({
    required List<String> paths,
    required int star,
  }) async {
    log.add('batchSetStar');
    _replaceWhere(paths, (item) => _copyItem(item, star: star));
    _bump();
    return BigInt.from(paths.length);
  }

  @override
  Future<BigInt> batchAddTag({
    required List<String> paths,
    required String tag,
  }) async {
    log.add('batchAddTag');
    _replaceWhere(paths, (item) {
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
    log.add('batchRemoveTag');
    _replaceWhere(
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
  }) async {
    log.add('exportAssets:$format');
    return BigInt.from(paths.length);
  }

  @override
  Future<String> repairAsset({required String path}) async {
    log.add('repairAsset');
    return '已修复原文件';
  }

  @override
  Future<String> exportRepairedCopy({
    required String path,
    required String outputPath,
  }) async {
    log.add('exportRepairedCopy');
    return '已导出修复副本';
  }

  @override
  Future<bool> ffmpegAvailable() async => true;

  @override
  Future<DedupSummaryDto> getDedupSummary({required String kind}) async {
    final groups = dedupGroups.where((group) => group.kind == kind).toList();
    var pending = 0;
    var ignored = 0;
    var done = 0;
    var preselected = 0;
    var items = 0;
    var reclaimable = BigInt.zero;
    for (final group in groups) {
      items += group.items.length;
      switch (group.status) {
        case 'pending':
          pending++;
          reclaimable += group.reclaimableBytes;
          if (group.keeperPath != null) preselected++;
          break;
        case 'ignored':
          ignored++;
          break;
        case 'done':
          done++;
          break;
      }
    }
    return DedupSummaryDto(
      kind: kind,
      groupCount: BigInt.from(groups.length),
      itemCount: BigInt.from(items),
      pendingCount: BigInt.from(pending),
      ignoredCount: BigInt.from(ignored),
      doneCount: BigInt.from(done),
      preselectedCount: BigInt.from(preselected),
      reclaimableBytes: reclaimable,
      similarThreshold: similarThreshold,
      similarScanning: similarScanning,
      similarProgressText: similarScanning ? '正在计算相似组…' : '',
    );
  }

  @override
  Future<List<DedupGroupDto>> listDedupGroups({
    required String kind,
    required String query,
    required String statusFilter,
    required String sort,
  }) async {
    log.add('listDedupGroups:$kind:$statusFilter:$query');
    final term = query.trim().toLowerCase();
    var groups = dedupGroups.where((group) {
      if (group.kind != kind) return false;
      if (statusFilter != 'all' && group.status != statusFilter) return false;
      if (term.isEmpty) return true;
      if (group.groupKey.toLowerCase().contains(term)) return true;
      return group.items.any(
        (entry) =>
            entry.item.title.toLowerCase().contains(term) ||
            entry.item.path.toLowerCase().contains(term),
      );
    }).toList();
    if (sort == '-size' || sort == 'size') {
      groups = [...groups]
        ..sort(
          (left, right) =>
              left.reclaimableBytes.compareTo(right.reclaimableBytes),
        );
      if (sort == '-size') groups = groups.reversed.toList();
    }
    return groups;
  }

  @override
  Future<void> setDedupKeeper({
    required String kind,
    required String groupKey,
    required String keeperPath,
  }) async {
    log.add('setDedupKeeper:$groupKey:$keeperPath');
    final index = dedupGroups.indexWhere((group) => group.groupKey == groupKey);
    if (index < 0) throw StateError('group not found');
    final group = dedupGroups[index];
    dedupGroups[index] = _copyDedupGroup(
      group,
      keeperPath: keeperPath,
      items: group.items
          .map(
            (entry) =>
                _copyDedupItem(entry, isKeeper: entry.item.path == keeperPath),
          )
          .toList(),
    );
  }

  @override
  Future<BigInt> preselectDedup({required String kind}) async {
    log.add('preselectDedup:$kind');
    var count = 0;
    for (var index = 0; index < dedupGroups.length; index++) {
      final group = dedupGroups[index];
      if (group.kind != kind || group.status != 'pending') continue;
      count++;
      if (group.items.isEmpty) continue;
      final keeperPath = group.keeperPath ?? group.items.first.item.path;
      dedupGroups[index] = _copyDedupGroup(
        group,
        keeperPath: keeperPath,
        items: group.items
            .map(
              (entry) => _copyDedupItem(
                entry,
                isKeeper: entry.item.path == keeperPath,
              ),
            )
            .toList(),
      );
    }
    return BigInt.from(count);
  }

  @override
  Future<void> markDedupGroup({
    required String kind,
    required String groupKey,
    required String status,
  }) async {
    log.add('markDedupGroup:$groupKey:$status');
    final index = dedupGroups.indexWhere((group) => group.groupKey == groupKey);
    if (index < 0) throw StateError('group not found');
    dedupGroups[index] = _copyDedupGroup(dedupGroups[index], status: status);
  }

  @override
  Future<BigInt> trashDedupGroup({
    required String kind,
    required String groupKey,
  }) async {
    log.add('trashDedupGroup:$groupKey');
    final index = dedupGroups.indexWhere((group) => group.groupKey == groupKey);
    if (index < 0) return BigInt.zero;
    final group = dedupGroups[index];
    final removed = group.items
        .where((entry) => !entry.isKeeper && !entry.isProtected)
        .map((entry) => entry.item.path)
        .toList();
    _items.removeWhere((item) => removed.contains(item.path));
    final remaining = group.items
        .where((entry) => !removed.contains(entry.item.path))
        .toList();
    if (remaining.isEmpty) {
      dedupGroups.removeAt(index);
    } else {
      dedupGroups[index] = _copyDedupGroup(
        group,
        status: 'done',
        items: remaining,
        keeperPath: remaining.first.item.path,
      );
    }
    _bump();
    return BigInt.from(removed.length);
  }

  @override
  Future<BigInt> trashPreselectedDedup({required String kind}) async {
    log.add('trashPreselectedDedup:$kind');
    var moved = 0;
    final pending = dedupGroups
        .where((group) => group.kind == kind && group.status == 'pending')
        .toList();
    for (final group in pending) {
      final removed = await trashDedupGroup(
        kind: kind,
        groupKey: group.groupKey,
      );
      moved += removed.toInt();
    }
    return BigInt.from(moved);
  }

  @override
  Future<void> startSimilarScan() async {
    log.add('startSimilarScan');
    similarScanStarts++;
  }

  @override
  Future<SimilarThresholdPreviewDto> previewSimilarThreshold({
    required int threshold,
  }) async {
    previewThresholds.add(threshold);
    final groups = dedupGroups
        .where((group) => group.kind == 'similar' && group.status == 'pending')
        .toList();
    final items = groups.fold<int>(0, (sum, group) => sum + group.items.length);
    final bytes = groups.fold<BigInt>(
      BigInt.zero,
      (sum, group) => sum + group.reclaimableBytes,
    );
    return SimilarThresholdPreviewDto(
      threshold: threshold,
      groupCount: BigInt.from(groups.length),
      itemCount: BigInt.from(items),
      reclaimableBytes: bytes,
    );
  }

  @override
  Future<void> setSimilarThreshold({required int threshold}) async {
    log.add('setSimilarThreshold:$threshold');
    similarThreshold = threshold;
  }

  @override
  Future<List<SimilarMatchDto>> findSimilar({
    required String anchorPath,
    required int threshold,
    required int limit,
  }) async {
    log.add('findSimilar:$anchorPath:$threshold');
    return similarMatches
        .where((match) => match.distance <= threshold)
        .take(limit)
        .toList();
  }

  @override
  Future<List<WallItemDto>> getItemsDetail({
    required List<String> paths,
  }) async {
    log.add('getItemsDetail');
    return <WallItemDto>[
      for (final path in paths)
        for (final item in _items)
          if (item.path == path) item,
    ];
  }

  @override
  Future<TagQueueStatusDto> getTagQueueStatus() async {
    log.add('getTagQueueStatus');
    return tagQueueStatus;
  }

  @override
  Future<void> pauseTagQueue() async {
    log.add('pauseTagQueue');
    tagQueueStatus = _copyQueueStatus(tagQueueStatus, paused: true);
  }

  @override
  Future<void> resumeTagQueue() async {
    log.add('resumeTagQueue');
    tagQueueStatus = _copyQueueStatus(tagQueueStatus, paused: false);
  }

  @override
  Future<void> cancelTagQueue() async {
    log.add('cancelTagQueue');
    tagQueueStatus = _copyQueueStatus(
      tagQueueStatus,
      cancelling: true,
      pending: 0,
      message: '已取消',
    );
  }

  @override
  Future<BigInt> retagPaths({required List<String> paths}) async {
    log.add('retagPaths');
    return BigInt.from(paths.length);
  }

  @override
  Future<BigInt> prioritizeTagJobs({required List<String> paths}) async {
    log.add('prioritizeTagJobs');
    return BigInt.from(paths.length);
  }

  @override
  Future<List<TagJobErrorDto>> getTagJobErrors({required int limit}) async {
    log.add('getTagJobErrors');
    return tagJobErrors.take(limit).toList();
  }

  @override
  Future<bool> getAllowCpuTagging() async {
    log.add('getAllowCpuTagging');
    return allowCpuTagging;
  }

  @override
  Future<void> setAllowCpuTagging({required bool allow}) async {
    log.add('setAllowCpuTagging:$allow');
    allowCpuTagging = allow;
  }

  @override
  Future<TagThresholdsDto> getTagThresholds() async {
    log.add('getTagThresholds');
    return tagThresholds;
  }

  @override
  Future<void> setCategoryThreshold({
    required String category,
    required double threshold,
  }) async {
    log.add('setCategoryThreshold:$category=$threshold');
    final categories = <TagThresholdOverrideDto>[
      for (final entry in tagThresholds.categories)
        if (entry.name == category)
          TagThresholdOverrideDto(name: category, threshold: threshold)
        else
          entry,
    ];
    if (!categories.any((entry) => entry.name == category)) {
      categories.add(
        TagThresholdOverrideDto(name: category, threshold: threshold),
      );
    }
    tagThresholds = TagThresholdsDto(
      categories: categories,
      overrides: tagThresholds.overrides,
    );
  }

  @override
  Future<void> setTagThreshold({required String tag, double? threshold}) async {
    log.add('setTagThreshold:$tag=$threshold');
    final overrides = <TagThresholdOverrideDto>[
      for (final entry in tagThresholds.overrides)
        if (entry.name != tag) entry,
    ];
    if (threshold != null) {
      overrides.add(TagThresholdOverrideDto(name: tag, threshold: threshold));
    }
    tagThresholds = TagThresholdsDto(
      categories: tagThresholds.categories,
      overrides: overrides,
    );
  }

  @override
  Future<BigInt> recomputeTagThresholds({required List<String> paths}) async {
    log.add('recomputeTagThresholds:${paths.length}');
    return BigInt.from(paths.length);
  }

  @override
  Future<List<TagReviewAssetDto>> getPendingTagReviews({
    required int limit,
  }) async {
    log.add('getPendingTagReviews');
    return pendingTagReviews.take(limit).toList();
  }

  @override
  Future<void> reviewTagCandidate({
    required String path,
    required String tag,
    required String state,
  }) async {
    log.add('reviewTagCandidate:$path:$tag:$state');
    pendingTagReviews = <TagReviewAssetDto>[
      for (final asset in pendingTagReviews)
        if (asset.path == path)
          TagReviewAssetDto(
            path: asset.path,
            title: asset.title,
            candidates: asset.candidates
                .where((candidate) => candidate.tag != tag)
                .toList(),
          )
        else
          asset,
    ].where((asset) => asset.candidates.isNotEmpty).toList();
  }

  @override
  Future<void> reviewAssetCandidates({
    required String path,
    required String state,
  }) async {
    log.add('reviewAssetCandidates:$path:$state');
    pendingTagReviews = pendingTagReviews
        .where((asset) => asset.path != path)
        .toList();
  }

  @override
  Future<IngestConfigDto> getIngestConfig() async {
    log.add('getIngestConfig');
    return ingestConfig;
  }

  @override
  Future<void> setIngestConnection({
    required String endpoint,
    String? token,
  }) async {
    log.add('setIngestConnection:$endpoint');
    ingestConfig = IngestConfigDto(
      endpoint: endpoint,
      hasToken: ingestConfig.hasToken || (token?.trim().isNotEmpty ?? false),
    );
    ingestSnapshot = _copyIngestSnapshot(
      ingestSnapshot,
      configured: true,
      endpoint: endpoint,
    );
  }

  @override
  Future<void> clearIngestToken() async {
    log.add('clearIngestToken');
    ingestConfig = IngestConfigDto(
      endpoint: ingestConfig.endpoint,
      hasToken: false,
    );
  }

  @override
  Future<IngestSnapshotDto> fetchIngestSnapshot() async {
    log.add('fetchIngestSnapshot');
    return ingestSnapshot;
  }

  @override
  Future<List<IngestReviewItemDto>> fetchIngestReviews() async {
    log.add('fetchIngestReviews');
    return List<IngestReviewItemDto>.of(ingestReviews);
  }

  @override
  Future<void> setIngestQueue({required bool enabled}) async {
    log.add('setIngestQueue:$enabled');
    ingestSnapshot = _copyIngestSnapshot(ingestSnapshot, enabled: enabled);
  }

  @override
  Future<BigInt> requeueIngestReviews({required List<String> ids}) async {
    log.add('requeueIngestReviews:${ids.length}');
    ingestReviews = ingestReviews
        .where((review) => !ids.contains(review.id))
        .toList();
    ingestSnapshot = _copyIngestSnapshot(
      ingestSnapshot,
      pending: ingestReviews.length,
    );
    return BigInt.from(ids.length);
  }

  @override
  Future<LocalTaggerHealthDto> probeLocalTagger() async {
    log.add('probeLocalTagger');
    return localTaggerHealth;
  }

  @override
  Future<bool> startTaggerSupervisor() async {
    log.add('startTaggerSupervisor');
    final wasRunning = localTaggerHealth.running;
    localTaggerHealth = LocalTaggerHealthDto(
      running: true,
      status: 'ready',
      device: localTaggerHealth.device,
      classCount: localTaggerHealth.classCount,
      detail: '已启动',
    );
    return !wasRunning;
  }

  @override
  Future<void> stopTaggerSupervisor() async {
    log.add('stopTaggerSupervisor');
    localTaggerHealth = LocalTaggerHealthDto(
      running: false,
      status: 'stopped',
      device: localTaggerHealth.device,
      classCount: localTaggerHealth.classCount,
      detail: '已停止',
    );
  }

  @override
  Future<ImportLabStatusDto> getImportLabStatus() async {
    log.add('getImportLabStatus');
    return importLabStatus;
  }

  @override
  Future<List<WallItemDto>> getRecentImports({required int limit}) async {
    log.add('getRecentImports');
    return recentImports.take(limit).toList();
  }

  @override
  Future<List<TagVocabularyItemDto>> listTagVocabulary() async {
    log.add('listTagVocabulary');
    return List<TagVocabularyItemDto>.of(tagVocabulary);
  }

  @override
  Future<void> setTagBlocked({
    required String name,
    required bool blocked,
  }) async {
    log.add('setTagBlocked:$name:$blocked');
    tagVocabulary = <TagVocabularyItemDto>[
      for (final item in tagVocabulary)
        if (item.name == name)
          TagVocabularyItemDto(
            name: item.name,
            category: item.category,
            count: item.count,
            manualCount: item.manualCount,
            blocked: blocked,
          )
        else
          item,
    ];
  }

  @override
  Future<BigInt> renameTag({
    required String oldName,
    required String newName,
  }) async {
    log.add('renameTag:$oldName:$newName');
    var affected = 0;
    tagVocabulary = <TagVocabularyItemDto>[
      for (final item in tagVocabulary)
        if (item.name == oldName)
          TagVocabularyItemDto(
            name: newName,
            category: item.category,
            count: item.count,
            manualCount: item.manualCount,
            blocked: item.blocked,
          )
        else
          item,
    ];
    for (var index = 0; index < _items.length; index++) {
      final item = _items[index];
      if (!item.tags.any((tag) => tag.name == oldName)) continue;
      affected++;
      _items[index] = _copyItem(
        item,
        tags: <TagItemDto>[
          for (final tag in item.tags)
            if (tag.name == oldName)
              TagItemDto(
                name: newName,
                category: tag.category,
                score: tag.score,
                manual: tag.manual,
              )
            else
              tag,
        ],
      );
    }
    _bump();
    return BigInt.from(affected);
  }

  @override
  Future<BigInt> mergeTags({
    required String source,
    required String target,
  }) async {
    log.add('mergeTags:$source:$target');
    var affected = 0;
    tagVocabulary = tagVocabulary.where((item) => item.name != source).toList();
    for (var index = 0; index < _items.length; index++) {
      final item = _items[index];
      if (!item.tags.any((tag) => tag.name == source)) continue;
      affected++;
      final tags = <TagItemDto>[];
      for (final tag in item.tags) {
        if (tag.name == source) {
          if (!tags.any((entry) => entry.name == target)) {
            tags.add(
              TagItemDto(
                name: target,
                category: tag.category,
                score: tag.score,
                manual: tag.manual,
              ),
            );
          }
        } else if (!tags.any((entry) => entry.name == tag.name)) {
          tags.add(tag);
        }
      }
      _items[index] = _copyItem(item, tags: tags);
    }
    _bump();
    return BigInt.from(affected);
  }

  CollectionDto _collectionDto(int id) {
    final members = collectionPaths[id] ?? const <String>{};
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
      name: collectionNames[id] ?? '相册 $id',
      count: BigInt.from(members.length),
      coverPath: cover?.path,
      coverThumb256: cover?.thumb256,
      coverThumb512: cover?.thumb512,
    );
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

TagQueueStatusDto _defaultTagQueueStatus() {
  return TagQueueStatusDto(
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
}

TagQueueStatusDto _copyQueueStatus(
  TagQueueStatusDto status, {
  bool? paused,
  bool? cancelling,
  int? pending,
  String? message,
}) {
  return TagQueueStatusDto(
    paused: paused ?? status.paused,
    cancelling: cancelling ?? status.cancelling,
    pending: pending ?? status.pending,
    running: status.running,
    error: status.error,
    done: status.done,
    total: status.total,
    completed: status.completed,
    failed: status.failed,
    elapsedSecs: status.elapsedSecs,
    throughputPerSec: status.throughputPerSec,
    etaSecs: status.etaSecs,
    lastError: status.lastError,
    lastErrorPath: status.lastErrorPath,
    device: status.device,
    gpuAvailable: status.gpuAvailable,
    message: message ?? status.message,
  );
}

TagThresholdsDto _defaultTagThresholds() {
  return const TagThresholdsDto(
    categories: <TagThresholdOverrideDto>[],
    overrides: <TagThresholdOverrideDto>[],
  );
}

IngestConfigDto _defaultIngestConfig() {
  return const IngestConfigDto(endpoint: '', hasToken: false);
}

IngestSnapshotDto _defaultIngestSnapshot() {
  return IngestSnapshotDto(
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
}

IngestSnapshotDto _copyIngestSnapshot(
  IngestSnapshotDto snapshot, {
  bool? enabled,
  bool? configured,
  String? endpoint,
  int? pending,
}) {
  return IngestSnapshotDto(
    enabled: enabled ?? snapshot.enabled,
    configured: configured ?? snapshot.configured,
    endpoint: endpoint ?? snapshot.endpoint,
    pending: pending ?? snapshot.pending,
    pendingItems: snapshot.pendingItems,
    taggerRequestsTotal: snapshot.taggerRequestsTotal,
    modelErrorsTotal: snapshot.modelErrorsTotal,
    modelErrorStreak: snapshot.modelErrorStreak,
    taggerUnavailableReviews: snapshot.taggerUnavailableReviews,
    reviewTotal: snapshot.reviewTotal,
    sources: snapshot.sources,
  );
}

LocalTaggerHealthDto _defaultTaggerHealth() {
  return const LocalTaggerHealthDto(
    running: false,
    status: 'stopped',
    device: 'cpu',
    classCount: 0,
    detail: '未启动',
  );
}

ImportLabStatusDto _defaultImportLabStatus() {
  return ImportLabStatusDto(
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

DedupGroupDto _copyDedupGroup(
  DedupGroupDto group, {
  String? status,
  String? keeperPath,
  List<DedupItemDto>? items,
}) {
  return DedupGroupDto(
    groupKey: group.groupKey,
    kind: group.kind,
    status: status ?? group.status,
    keeperPath: keeperPath ?? group.keeperPath,
    reclaimableBytes: group.reclaimableBytes,
    items: items ?? group.items,
  );
}

DedupItemDto _copyDedupItem(DedupItemDto entry, {bool? isKeeper}) {
  return DedupItemDto(
    item: entry.item,
    isKeeper: isKeeper ?? entry.isKeeper,
    isProtected: entry.isProtected,
    distance: entry.distance,
  );
}

SourceInfoDto _copySource(SourceInfoDto source, {bool? hasApiKey}) {
  return SourceInfoDto(
    id: source.id,
    kind: source.kind,
    name: source.name,
    alias: source.alias,
    locator: source.locator,
    readOnly: source.readOnly,
    hasApiKey: hasApiKey ?? source.hasApiKey,
    lastSyncAt: source.lastSyncAt,
    syncCursor: source.syncCursor,
  );
}

SavedSearchDto _copySavedSearch(SavedSearchDto saved, {bool? pinned}) {
  return SavedSearchDto(
    id: saved.id,
    name: saved.name,
    filterKind: saved.filterKind,
    filterValue: saved.filterValue,
    query: saved.query,
    view: saved.view,
    pinned: pinned ?? saved.pinned,
    position: saved.position,
    updatedAt: saved.updatedAt,
  );
}
