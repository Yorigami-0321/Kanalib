import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:math';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show PlatformInt64;

import '../rust/api/types.dart';
import 'library_backend.dart';

/// The views the desktop shell can show.
enum AppRouteKind {
  wall,
  tags,
  tag,
  favs,
  fav,
  ratings,
  rating,
  groups,
  group,
  detail,
}

/// Immutable navigation state. Detail routes keep the originating route so
/// closing or back-navigation restores the previous filter.
@immutable
class AppRoute {
  const AppRoute({
    required this.kind,
    this.arg,
    this.detailPath,
    this.previous,
  });

  const AppRoute.wall()
    : kind = AppRouteKind.wall,
      arg = null,
      detailPath = null,
      previous = null;

  final AppRouteKind kind;
  final String? arg;
  final String? detailPath;
  final AppRoute? previous;

  @override
  int get hashCode => Object.hash(kind, arg, detailPath, previous);

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is AppRoute &&
          kind == other.kind &&
          arg == other.arg &&
          detailPath == other.detailPath &&
          previous == other.previous;

  @override
  String toString() => 'AppRoute($kind, arg: $arg)';
}

/// Sort modes exposed by the Web rail.
enum SortMode {
  random('random', '随机（每次打开重排）'),
  time('time', '发布时间（新→旧）'),
  stars('stars', '星级（高→低）'),
  resolution('resolution', '分辨率（高→低）'),
  aspect('aspect', '画幅比例（横→竖）'),
  name('name', '文件名');

  const SortMode(this.wire, this.label);

  final String wire;
  final String label;

  static SortMode fromWire(String wire) => values.firstWhere(
    (mode) => mode.wire == wire,
    orElse: () => SortMode.random,
  );

  bool get defaultAscending => this == SortMode.name;
}

/// Application state controller for the Flutter desktop shell.
class AppController extends ChangeNotifier {
  AppController(
    this.backend, {
    this.autoPoll = true,
    this.scanInterval = const Duration(milliseconds: 1500),
    this.idleInterval = const Duration(seconds: 3),
    this.pageSize = 240,
  });

  final LibraryBackend backend;
  final bool autoPoll;
  final Duration scanInterval;
  final Duration idleInterval;
  final int pageSize;

  final List<WallItemDto> _items = <WallItemDto>[];
  UnmodifiableListView<WallItemDto>? _itemsView;
  final Random _random = Random();

  LibrarySummaryDto? _summary;
  ScanStatusDto? _scanStatus;
  StatusBarSnapshotDto? _statusSnapshot;
  BigInt? _lastScanRevision;
  AppRoute _route = const AppRoute.wall();
  String? _selectedPath;
  WallItemDto? _detailItem;
  int _detailIndex = 0;
  String _searchQuery = '';
  SortMode _sortMode = SortMode.random;
  bool _ascending = false;
  int _randomSeed = Random().nextInt(1 << 31);
  bool _inspectorOpen = false;
  bool _sidebarCollapsed = false;
  bool _mono = false;
  bool _matte = false;
  bool _immersive = false;
  bool _paletteOpen = false;
  bool _settingsOpen = false;
  int _settingsInitialTab = 0;
  bool _dedupOpen = false;
  bool _taggingOpen = false;
  bool _tagVocabOpen = false;
  bool _importLabOpen = false;
  WallItemDto? _similarAnchor;
  List<WallItemDto> _compareItems = const <WallItemDto>[];
  String? _compareDedupKind;
  String? _compareDedupGroupKey;
  String? _compareKeeperPath;
  String _filterKind = 'all';
  String? _sourceRoot;
  final List<String> _searchHistory = <String>[];
  final List<SavedSearchDto> _savedSearches = <SavedSearchDto>[];
  final List<CollectionDto> _collections = <CollectionDto>[];
  final Set<String> _organizeSelection = <String>{};
  String? _toastMessage;
  PlatformInt64? _activeCollectionId;
  int _totalItems = 0;
  bool _hasMore = false;
  bool _loading = false;
  bool _loadingMore = false;
  bool _busy = false;
  bool _organizeMode = false;
  bool _initializing = false;
  bool _polling = false;
  bool _disposed = false;
  String? _errorMessage;
  int _generation = 0;
  Timer? _pollTimer;
  Timer? _toastTimer;

  UnmodifiableListView<WallItemDto> get items =>
      _itemsView ??= UnmodifiableListView<WallItemDto>(_items);

  void _invalidateItemsView() => _itemsView = null;

  LibrarySummaryDto? get summary => _summary;
  ScanStatusDto? get scanStatus => _scanStatus;
  StatusBarSnapshotDto? get statusSnapshot => _statusSnapshot;
  AppRoute get route => _route;
  String? get selectedPath => _selectedPath;
  int get detailIndex => _detailIndex;
  String get searchQuery => _searchQuery;
  SortMode get sortMode => _sortMode;
  bool get ascending => _ascending;
  int get randomSeed => _randomSeed;
  bool get inspectorOpen => _inspectorOpen;
  bool get sidebarCollapsed => _sidebarCollapsed;
  bool get sidebarExpanded => !_sidebarCollapsed;
  bool get mono => _mono;
  bool get matte => _matte;
  bool get immersive => _immersive;
  bool get paletteOpen => _paletteOpen;
  bool get settingsOpen => _settingsOpen;
  int get settingsInitialTab => _settingsInitialTab;
  bool get dedupOpen => _dedupOpen;
  bool get taggingOpen => _taggingOpen;
  bool get tagVocabOpen => _tagVocabOpen;
  bool get importLabOpen => _importLabOpen;
  WallItemDto? get similarAnchor => _similarAnchor;
  bool get similarOpen => _similarAnchor != null;
  List<WallItemDto> get compareItems =>
      List<WallItemDto>.unmodifiable(_compareItems);
  bool get compareOpen => _compareItems.isNotEmpty;
  String? get compareDedupKind => _compareDedupKind;
  String? get compareKeeperPath => _compareKeeperPath;
  String get filterKind => _filterKind;
  String? get sourceRoot => _sourceRoot;
  UnmodifiableListView<String> get searchHistory =>
      UnmodifiableListView(_searchHistory);
  UnmodifiableListView<SavedSearchDto> get savedSearches =>
      UnmodifiableListView(_savedSearches);
  UnmodifiableListView<CollectionDto> get collections =>
      UnmodifiableListView(_collections);
  PlatformInt64? get activeCollectionId => _activeCollectionId;
  CollectionDto? get activeCollection {
    for (final collection in _collections) {
      if (collection.id == _activeCollectionId) return collection;
    }
    return null;
  }

  bool get organizeMode => _organizeMode;
  Set<String> get organizeSelection =>
      Set<String>.unmodifiable(_organizeSelection);
  List<WallItemDto> get organizeSelectedItems => _items
      .where((item) => _organizeSelection.contains(item.path))
      .toList(growable: false);
  String? get toastMessage => _toastMessage;
  int get totalItems => _totalItems;
  bool get hasMore => _hasMore;
  bool get isLoading => _loading;
  bool get isLoadingMore => _loadingMore;
  bool get isBusy => _busy;
  bool get isInitializing => _initializing;
  String? get errorMessage => _errorMessage;
  bool get canUndo => _summary?.canUndo ?? false;
  String? get undoLabel => _summary?.undoLabel;
  bool get isScanning =>
      _statusSnapshot?.scanning ??
      _scanStatus?.scanning ??
      _summary?.scanning ??
      false;
  String get statusText =>
      _statusSnapshot?.statusText ??
      _scanStatus?.statusText ??
      _summary?.statusText ??
      '等待图库活动';

  double? get scanProgress {
    final snapshot = _statusSnapshot;
    if (snapshot != null) {
      final total = snapshot.scanTotal.toInt();
      if (total <= 0) return null;
      return (snapshot.processed.toInt() / total).clamp(0.0, 1.0);
    }
    final status = _scanStatus;
    if (status == null) return null;
    final total = status.total.toInt();
    if (total <= 0) return null;
    return (status.processed.toInt() / total).clamp(0.0, 1.0);
  }

  WallItemDto? get selectedItem {
    final path = _selectedPath;
    if (path == null) return null;
    for (final item in _items) {
      if (item.path == path) return item;
    }
    return _detailItem;
  }

  AppRoute get _queryRoute {
    if (_route.kind == AppRouteKind.detail) {
      return _route.previous ?? const AppRoute.wall();
    }
    return _route;
  }

  /// Builds the current Rust query, including the active route filters.
  WallQueryDto buildQuery({int offset = 0, int? limit}) {
    final route = _queryRoute;
    final q = _searchQuery.trim();
    final favoriteOnly =
        route.kind == AppRouteKind.favs || route.kind == AppRouteKind.fav;
    return WallQueryDto(
      q: q.isEmpty ? null : q,
      tag: route.kind == AppRouteKind.tag ? route.arg : null,
      group: route.kind == AppRouteKind.group ? route.arg : null,
      rating: route.kind == AppRouteKind.rating ? route.arg : null,
      favoriteOnly: favoriteOnly,
      sort: _sortMode.wire,
      ascending: _ascending,
      seed: _randomSeed,
      offset: offset,
      limit: limit ?? pageSize,
      filterKind: _filterKind == 'all' ? null : _filterKind,
      sourceRoot: _sourceRoot,
      collectionId: _activeCollectionId,
    );
  }

  /// Initializes the Rust library and loads the first wall page.
  Future<void> init({String? folder, String? rulesFile}) async {
    _initializing = true;
    _errorMessage = null;
    _notify();
    try {
      _summary = await backend.initLibrary(
        folder: folder,
        rulesFile: rulesFile,
      );
      await _reloadFirstPage(notifyLoading: false);
      try {
        final snapshot = await backend.getStatusBarSnapshot();
        _applyStatusSnapshot(snapshot);
      } catch (error) {
        _errorMessage = '扫描状态不可用：$error';
      }
      await _loadSearchHistory();
      await refreshSavedSearches();
      await refreshCollections();
    } catch (error) {
      _errorMessage = '$error';
      _showToast('初始化失败：$error');
    } finally {
      _initializing = false;
      _notify();
      _schedulePoll();
    }
  }

  Future<void> _reloadFirstPage({bool notifyLoading = true}) async {
    final generation = ++_generation;
    if (notifyLoading) {
      _loading = true;
      _notify();
    }
    try {
      final page = await backend.queryWall(query: buildQuery());
      if (_disposed || generation != _generation) return;
      _items
        ..clear()
        ..addAll(page.items);
      _invalidateItemsView();
      _applyClientOrder();
      _totalItems = page.total;
      _hasMore = page.hasMore;
      _detailIndex = _resolveDetailIndex();
      _errorMessage = null;
    } catch (error) {
      if (_disposed || generation != _generation) return;
      _errorMessage = '$error';
    } finally {
      if (!_disposed && generation == _generation) {
        _loading = false;
        _notify();
      }
    }
  }

  /// Appends the next page without dropping any already loaded tiles.
  Future<void> loadMore() async {
    if (_loading || _loadingMore || !_hasMore) return;
    _loadingMore = true;
    final generation = _generation;
    _notify();
    try {
      final page = await backend.queryWall(
        query: buildQuery(offset: _items.length),
      );
      if (_disposed || generation != _generation) return;
      final known = _items.map((item) => item.path).toSet();
      _items.addAll(page.items.where((item) => !known.contains(item.path)));
      _invalidateItemsView();
      _applyClientOrder();
      _totalItems = page.total;
      _hasMore = page.hasMore;
      _errorMessage = null;
    } catch (error) {
      if (_disposed || generation != _generation) return;
      _errorMessage = '$error';
    } finally {
      if (!_disposed) {
        _loadingMore = false;
        _notify();
      }
    }
  }

  Future<void> setSearchQuery(String value) async {
    if (_searchQuery == value) return;
    _searchQuery = value;
    _notify();
    await recordSearchHistory(value);
    await _reloadFirstPage();
  }

  /// Re-runs the first page query after an empty/error wall so the recovery
  /// CTA can recover in place without restarting the app.
  Future<void> retryLoad() => _reloadFirstPage();

  Future<void> setSort(SortMode mode, {bool? ascending}) async {
    _sortMode = mode;
    _ascending = ascending ?? mode.defaultAscending;
    _notify();
    await _reloadFirstPage();
  }

  Future<void> toggleAscending() async {
    _ascending = !_ascending;
    _notify();
    await _reloadFirstPage();
  }

  Future<void> reshuffle([int? seed]) async {
    _randomSeed = seed ?? _random.nextInt(1 << 31);
    _sortMode = SortMode.random;
    _ascending = false;
    _notify();
    await _reloadFirstPage();
  }

  Future<void> rerollRandom([int? seed]) => reshuffle(seed);

  Future<void> clearFiltersAndSort() async {
    _searchQuery = '';
    _sortMode = SortMode.random;
    _ascending = false;
    _filterKind = 'all';
    _sourceRoot = null;
    _activeCollectionId = null;
    _route = const AppRoute.wall();
    _selectedPath = null;
    _detailItem = null;
    _inspectorOpen = false;
    _immersive = false;
    _organizeSelection.clear();
    _notify();
    await _reloadFirstPage();
  }

  Future<void> setFilterKind(String kind) async {
    final normalized = switch (kind.trim().toLowerCase()) {
      'untagged' => 'untagged',
      'failed' => 'failed',
      'damaged' => 'damaged',
      _ => 'all',
    };
    if (_filterKind == normalized && _route.kind == AppRouteKind.wall) return;
    _filterKind = normalized;
    _activeCollectionId = null;
    _route = const AppRoute.wall();
    _selectedPath = null;
    _detailItem = null;
    _inspectorOpen = false;
    _notify();
    await _reloadFirstPage();
  }

  Future<void> setSourceRoot(String? root) async {
    final normalized = (root == null || root.trim().isEmpty) ? null : root;
    if (_sourceRoot == normalized && _route.kind == AppRouteKind.wall) return;
    _sourceRoot = normalized;
    _activeCollectionId = null;
    _route = const AppRoute.wall();
    _selectedPath = null;
    _detailItem = null;
    _inspectorOpen = false;
    _notify();
    await _reloadFirstPage();
  }

  Future<void> _go(AppRouteKind kind, [String? arg]) async {
    _activeCollectionId = null;
    _organizeSelection.clear();
    _route = AppRoute(kind: kind, arg: arg);
    _selectedPath = null;
    _detailItem = null;
    _inspectorOpen = false;
    if (_route.kind == AppRouteKind.detail || _immersive) _immersive = false;
    _notify();
    await _reloadFirstPage();
  }

  Future<void> goWall() => _go(AppRouteKind.wall);
  Future<void> goTags() => _go(AppRouteKind.tags);
  Future<void> goTag(String tag) => _go(AppRouteKind.tag, tag);
  Future<void> goFavs() => _go(AppRouteKind.favs);
  Future<void> goFav() => _go(AppRouteKind.fav);
  Future<void> goRatings() => _go(AppRouteKind.ratings);
  Future<void> goRating(String rating) => _go(AppRouteKind.rating, rating);
  Future<void> goGroups() => _go(AppRouteKind.groups);
  Future<void> goGroup(String group) => _go(AppRouteKind.group, group);

  void openDetail(WallItemDto item, int index) {
    final enteringDetail = _route.kind != AppRouteKind.detail;
    final previous = _route.kind == AppRouteKind.detail
        ? _route.previous
        : _route;
    _route = AppRoute(
      kind: AppRouteKind.detail,
      arg: item.path,
      detailPath: item.path,
      previous: previous ?? const AppRoute.wall(),
    );
    _selectedPath = item.path;
    _detailItem = item;
    _detailIndex = index < 0 ? 0 : index;
    if (enteringDetail) _inspectorOpen = false;
    _notify();
  }

  /// Opens detail for [item] using its index in the current wall page.
  void openDetailItem(WallItemDto item) {
    final index = _items.indexWhere((entry) => entry.path == item.path);
    openDetail(item, index < 0 ? 0 : index);
  }

  /// Selects a wall item without changing the active route.
  void selectItem(WallItemDto item) {
    final index = _items.indexWhere((entry) => entry.path == item.path);
    _selectedPath = item.path;
    _detailItem = item;
    _detailIndex = index < 0 ? _detailIndex : index;
    _notify();
  }

  /// Clears the selected wall item without touching the active route.
  void clearSelection() {
    if (_selectedPath == null && _detailItem == null) return;
    _selectedPath = null;
    _detailItem = null;
    _notify();
  }

  void closeDetail() {
    if (_route.kind != AppRouteKind.detail) {
      _inspectorOpen = false;
      _notify();
      return;
    }
    _route = _route.previous ?? const AppRoute.wall();
    _selectedPath = null;
    _detailItem = null;
    _inspectorOpen = false;
    _immersive = false;
    _notify();
  }

  void stepDetail(int delta) {
    if (_items.isEmpty || _selectedPath == null) return;
    final current = _items.indexWhere((item) => item.path == _selectedPath);
    final start = current < 0 ? _detailIndex : current;
    final next = (start + delta).clamp(0, _items.length - 1);
    if (next == start) return;
    final item = _items[next];
    final previous = _route.kind == AppRouteKind.detail
        ? _route.previous
        : _route;
    _route = AppRoute(
      kind: AppRouteKind.detail,
      arg: item.path,
      detailPath: item.path,
      previous: previous ?? const AppRoute.wall(),
    );
    _selectedPath = item.path;
    _detailItem = item;
    _detailIndex = next;
    _notify();
  }

  void toggleInspector() {
    _inspectorOpen = !_inspectorOpen;
    _notify();
  }

  void openInspector() {
    if (_inspectorOpen) return;
    _inspectorOpen = true;
    _notify();
  }

  void closeInspector() {
    if (!_inspectorOpen) return;
    _inspectorOpen = false;
    _notify();
  }

  void toggleSidebar() {
    _sidebarCollapsed = !_sidebarCollapsed;
    _notify();
  }

  void setSidebarCollapsed(bool value) {
    if (_sidebarCollapsed == value) return;
    _sidebarCollapsed = value;
    _notify();
  }

  void toggleMono() {
    _mono = !_mono;
    _notify();
  }

  void toggleMatte() {
    _matte = !_matte;
    _notify();
  }

  void toggleImmersive() {
    if (_route.kind != AppRouteKind.detail) {
      if (!_immersive) return;
      _immersive = false;
      _notify();
      return;
    }
    _immersive = !_immersive;
    _notify();
  }

  void openPalette() {
    if (_paletteOpen) return;
    _paletteOpen = true;
    _notify();
  }

  void closePalette() {
    if (!_paletteOpen) return;
    _paletteOpen = false;
    _notify();
  }

  void togglePalette() {
    _paletteOpen = !_paletteOpen;
    _notify();
  }

  void openSettings({int initialTab = 0}) {
    _paletteOpen = false;
    _settingsInitialTab = initialTab.clamp(0, 4);
    _settingsOpen = true;
    _notify();
  }

  void closeSettings() {
    if (!_settingsOpen) return;
    _settingsOpen = false;
    _notify();
  }

  void toggleSettings() {
    if (_settingsOpen) {
      closeSettings();
    } else {
      openSettings();
    }
  }

  void _dismissWorkspaces() {
    _dedupOpen = false;
    _similarAnchor = null;
    _compareItems = const <WallItemDto>[];
    _compareDedupKind = null;
    _compareDedupGroupKey = null;
    _compareKeeperPath = null;
    _organizeMode = false;
    _organizeSelection.clear();
    _inspectorOpen = false;
  }

  /// Opens the AI tagging / ingest-box workspace.
  void openTagging() {
    _dismissWorkspaces();
    _taggingOpen = true;
    _tagVocabOpen = false;
    _importLabOpen = false;
    _paletteOpen = false;
    _settingsOpen = false;
    _notify();
  }

  void closeTagging() {
    if (!_taggingOpen) return;
    _taggingOpen = false;
    _notify();
  }

  void toggleTagging() {
    if (_taggingOpen) {
      closeTagging();
    } else {
      openTagging();
    }
  }

  /// Opens the full-stage tag vocabulary manager.
  void openTagVocab() {
    _dismissWorkspaces();
    _taggingOpen = false;
    _tagVocabOpen = true;
    _importLabOpen = false;
    _paletteOpen = false;
    _settingsOpen = false;
    _notify();
  }

  void closeTagVocab() {
    if (!_tagVocabOpen) return;
    _tagVocabOpen = false;
    _notify();
  }

  void toggleTagVocab() {
    if (_tagVocabOpen) {
      closeTagVocab();
    } else {
      openTagVocab();
    }
  }

  /// Opens the import lightbox over the active wall.
  void openImportLab() {
    _dismissWorkspaces();
    _taggingOpen = false;
    _tagVocabOpen = false;
    _importLabOpen = true;
    _paletteOpen = false;
    _settingsOpen = false;
    _notify();
  }

  void closeImportLab() {
    if (!_importLabOpen) return;
    _importLabOpen = false;
    _notify();
  }

  /// Opens the dedup workspace and dismisses every other workspace surface.
  void openDedup() {
    _dismissWorkspaces();
    _taggingOpen = false;
    _tagVocabOpen = false;
    _importLabOpen = false;
    _dedupOpen = true;
    _paletteOpen = false;
    _settingsOpen = false;
    _notify();
  }

  void closeDedup() {
    if (!_dedupOpen) return;
    _dedupOpen = false;
    _notify();
  }

  void toggleDedup() {
    if (_dedupOpen) {
      closeDedup();
    } else {
      openDedup();
    }
  }

  /// Opens the anchor-based similar-image workspace.
  void openSimilar(WallItemDto item) {
    _dismissWorkspaces();
    _taggingOpen = false;
    _tagVocabOpen = false;
    _importLabOpen = false;
    _dedupOpen = false;
    _similarAnchor = item;
    _paletteOpen = false;
    _settingsOpen = false;
    _notify();
  }

  void closeSimilar() {
    if (_similarAnchor == null) return;
    _similarAnchor = null;
    _notify();
  }

  /// Opens up to four items in the synchronized comparison workspace.
  void openCompare(
    List<WallItemDto> items, {
    bool keepSimilar = false,
    String? dedupKind,
    String? dedupGroupKey,
    String? keeperPath,
  }) {
    if (items.length < 2) {
      _showToast('并排对比至少需要 2 张图片');
      return;
    }
    final anchor = keepSimilar ? _similarAnchor : null;
    _dismissWorkspaces();
    _taggingOpen = false;
    _tagVocabOpen = false;
    _importLabOpen = false;
    _dedupOpen = false;
    _similarAnchor = anchor;
    _compareItems = items.take(4).toList(growable: false);
    _compareDedupKind = dedupKind;
    _compareDedupGroupKey = dedupGroupKey;
    _compareKeeperPath = keeperPath;
    _paletteOpen = false;
    _settingsOpen = false;
    _notify();
  }

  /// Resolves current item details for [paths], then opens comparison.
  Future<void> openComparePaths(List<String> paths) async {
    final unique = <String>[];
    for (final path in paths) {
      if (path.trim().isNotEmpty && !unique.contains(path)) unique.add(path);
    }
    if (unique.length < 2) {
      _showToast('并排对比至少需要 2 张图片');
      return;
    }
    try {
      final items = await backend.getItemsDetail(
        paths: unique.take(4).toList(),
      );
      if (_disposed) return;
      if (items.length < 2) {
        _showToast('找不到足够的图片用于并排对比');
        return;
      }
      openCompare(items);
    } catch (error) {
      _errorMessage = '$error';
      _showToast('加载对比图片失败：$error');
    }
  }

  void closeCompare() {
    if (_compareItems.isEmpty) return;
    _compareItems = const <WallItemDto>[];
    _compareDedupKind = null;
    _compareDedupGroupKey = null;
    _compareKeeperPath = null;
    _notify();
  }

  /// Persists the keeper picked inside [CompareView].
  ///
  /// When the view was opened from the dedup workspace the choice is written
  /// back through `setDedupKeeper`; otherwise "keeper" maps to favourite.
  Future<void> setCompareKeeper(WallItemDto item) async {
    final kind = _compareDedupKind;
    final groupKey = _compareDedupGroupKey;
    if (kind != null && groupKey != null) {
      try {
        await backend.setDedupKeeper(
          kind: kind,
          groupKey: groupKey,
          keeperPath: item.path,
        );
        _compareKeeperPath = item.path;
        _showToast('已设为保留项');
        _notify();
      } catch (error) {
        _errorMessage = '$error';
        _showToast('设置保留项失败：$error');
      }
      return;
    }
    _compareKeeperPath = item.path;
    await toggleFavorite(item);
  }

  Future<void> recordSearchHistory(String value) async {
    final query = value.trim();
    if (query.isEmpty) return;
    final existing = _searchHistory.indexWhere(
      (entry) => entry.toLowerCase() == query.toLowerCase(),
    );
    if (existing >= 0) _searchHistory.removeAt(existing);
    _searchHistory.insert(0, query);
    if (_searchHistory.length > 10) {
      _searchHistory.removeRange(10, _searchHistory.length);
    }
    _notify();
    try {
      await backend.setSetting(
        key: 'search.history',
        value: jsonEncode(_searchHistory),
      );
    } catch (error) {
      _errorMessage = '$error';
    }
  }

  Future<void> clearSearchHistory() async {
    if (_searchHistory.isEmpty) return;
    _searchHistory.clear();
    _notify();
    try {
      await backend.setSetting(key: 'search.history', value: '[]');
    } catch (error) {
      _errorMessage = '$error';
    }
  }

  Future<void> _loadSearchHistory() async {
    try {
      final raw = await backend.getSetting(key: 'search.history');
      if (raw == null || raw.trim().isEmpty) return;
      final decoded = jsonDecode(raw);
      if (decoded is! List) return;
      final entries = decoded
          .whereType<String>()
          .map((entry) => entry.trim())
          .where((entry) => entry.isNotEmpty)
          .take(10);
      _searchHistory
        ..clear()
        ..addAll(entries);
      _notify();
    } catch (error) {
      _errorMessage = '搜索历史不可用：$error';
    }
  }

  Future<void> refreshSavedSearches() async {
    try {
      final saved = await backend.listSavedSearches();
      _savedSearches
        ..clear()
        ..addAll(saved);
      _sortSavedSearches();
      _notify();
    } catch (error) {
      _errorMessage = '智能收藏夹不可用：$error';
    }
  }

  void _sortSavedSearches() {
    _savedSearches.sort((left, right) {
      if (left.pinned != right.pinned) return left.pinned ? -1 : 1;
      final byPosition = left.position.compareTo(right.position);
      if (byPosition != 0) return byPosition;
      return left.id.compareTo(right.id);
    });
  }

  String _currentSavedFilterKind() {
    final route = _route.kind == AppRouteKind.detail
        ? _route.previous ?? const AppRoute.wall()
        : _route;
    switch (route.kind) {
      case AppRouteKind.favs:
      case AppRouteKind.fav:
        return 'favorites';
      case AppRouteKind.tag:
        return 'tag';
      case AppRouteKind.group:
        return 'group';
      case AppRouteKind.rating:
        return 'rating';
      case AppRouteKind.tags:
      case AppRouteKind.ratings:
      case AppRouteKind.groups:
      case AppRouteKind.wall:
      case AppRouteKind.detail:
        if (_filterKind != 'all') return _filterKind;
        if (_sourceRoot != null) return 'source';
        return 'all';
    }
  }

  String? _currentSavedFilterValue() {
    final route = _route.kind == AppRouteKind.detail
        ? _route.previous ?? const AppRoute.wall()
        : _route;
    switch (route.kind) {
      case AppRouteKind.tag:
      case AppRouteKind.group:
      case AppRouteKind.rating:
        return route.arg;
      case AppRouteKind.wall:
      case AppRouteKind.tags:
      case AppRouteKind.favs:
      case AppRouteKind.fav:
      case AppRouteKind.ratings:
      case AppRouteKind.groups:
      case AppRouteKind.detail:
        return _filterKind == 'all' ? _sourceRoot : null;
    }
  }

  SavedSearchViewDto _currentSavedView() {
    return SavedSearchViewDto(
      sortKey: _sortMode.wire,
      sortAscending: _ascending,
      viewMode: 'wall',
      paneMode: 'wall',
      showSidebar: !_sidebarCollapsed,
      showExtensions: false,
    );
  }

  Future<void> saveCurrentAsSmartCollection(String name) async {
    final trimmed = name.trim();
    final fallback = _searchQuery.trim();
    final label = trimmed.isNotEmpty
        ? trimmed
        : (fallback.isNotEmpty ? fallback : '未命名收藏夹');
    try {
      await backend.saveSavedSearch(
        name: label,
        filterKind: _currentSavedFilterKind(),
        filterValue: _currentSavedFilterValue(),
        query: _searchQuery.trim(),
        view: _currentSavedView(),
      );
      await refreshSavedSearches();
      _showToast('已保存智能收藏夹「$label」');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('保存收藏夹失败：$error');
    }
  }

  Future<void> applySmartCollection(SavedSearchDto saved) async {
    _searchQuery = saved.query;
    _filterKind = 'all';
    _sourceRoot = null;
    final kind = saved.filterKind.trim().toLowerCase();
    final value = saved.filterValue?.trim();
    switch (kind) {
      case 'favorites':
      case 'favorite':
      case 'favs':
        _route = const AppRoute(kind: AppRouteKind.favs);
        break;
      case 'tag':
        if (value != null && value.isNotEmpty) {
          _route = AppRoute(kind: AppRouteKind.tag, arg: value);
        } else {
          _route = const AppRoute.wall();
        }
        break;
      case 'group':
        if (value != null && value.isNotEmpty) {
          _route = AppRoute(kind: AppRouteKind.group, arg: value);
        } else {
          _route = const AppRoute.wall();
        }
        break;
      case 'rating':
        if (value != null && value.isNotEmpty) {
          _route = AppRoute(kind: AppRouteKind.rating, arg: value);
        } else {
          _route = const AppRoute.wall();
        }
        break;
      case 'source':
        _route = const AppRoute.wall();
        _sourceRoot = value;
        break;
      case 'untagged':
      case 'failed':
      case 'damaged':
        _route = const AppRoute.wall();
        _filterKind = kind;
        break;
      default:
        _route = const AppRoute.wall();
        break;
    }
    _sortMode = SortMode.fromWire(saved.view.sortKey);
    _ascending = saved.view.sortAscending;
    _selectedPath = null;
    _detailItem = null;
    _inspectorOpen = false;
    _immersive = false;
    _settingsOpen = false;
    _notify();
    await _reloadFirstPage();
    _showToast('已应用收藏夹「${saved.name}」');
  }

  Future<void> deleteSmartCollection(String id) async {
    final target = _savedSearches.where((saved) => '${saved.id}' == id);
    if (target.isEmpty) return;
    try {
      await backend.deleteSavedSearch(id: target.first.id);
      await refreshSavedSearches();
      _showToast('已删除收藏夹');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('删除收藏夹失败：$error');
    }
  }

  Future<void> togglePinSmartCollection(SavedSearchDto saved) async {
    try {
      await backend.setSavedSearchPinned(id: saved.id, pinned: !saved.pinned);
      await refreshSavedSearches();
      _showToast(saved.pinned ? '已取消置顶' : '已置顶收藏夹');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('更新收藏夹失败：$error');
    }
  }

  Future<void> refreshCollections() async {
    try {
      final collections = await backend.listCollections();
      _collections
        ..clear()
        ..addAll(collections);
      _collections.sort((left, right) {
        final byName = left.name.toLowerCase().compareTo(
          right.name.toLowerCase(),
        );
        return byName != 0 ? byName : left.id.compareTo(right.id);
      });
      if (_activeCollectionId != null &&
          !_collections.any((entry) => entry.id == _activeCollectionId)) {
        _activeCollectionId = null;
      }
      _notify();
    } catch (error) {
      _errorMessage = '手动相册不可用：$error';
    }
  }

  Future<CollectionDto?> createCollection(String name) async {
    final value = name.trim();
    if (value.isEmpty) return null;
    try {
      final created = await backend.createCollection(name: value);
      await refreshCollections();
      _showToast('已创建相册「${created.name}」');
      return created;
    } catch (error) {
      _errorMessage = '$error';
      _showToast('创建相册失败：$error');
      return null;
    }
  }

  Future<void> renameCollection(PlatformInt64 id, String name) async {
    final value = name.trim();
    if (value.isEmpty) return;
    try {
      await backend.renameCollection(id: id, name: value);
      await refreshCollections();
      _showToast('已重命名相册');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('重命名相册失败：$error');
    }
  }

  Future<void> deleteCollection(PlatformInt64 id) async {
    final wasActive = _activeCollectionId == id;
    try {
      await backend.deleteCollection(id: id);
      if (wasActive) _activeCollectionId = null;
      await refreshCollections();
      if (wasActive) await _reloadFirstPage();
      _showToast('已删除相册');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('删除相册失败：$error');
    }
  }

  Future<void> openCollection(CollectionDto collection) async {
    _activeCollectionId = collection.id;
    _route = const AppRoute.wall();
    _filterKind = 'all';
    _sourceRoot = null;
    _selectedPath = null;
    _detailItem = null;
    _inspectorOpen = false;
    _immersive = false;
    _organizeSelection.clear();
    _notify();
    await _reloadFirstPage();
  }

  Future<void> clearCollectionFilter() async {
    if (_activeCollectionId == null) return;
    _activeCollectionId = null;
    _organizeSelection.clear();
    _notify();
    await _reloadFirstPage();
  }

  Future<void> addPathsToCollection(
    PlatformInt64 id,
    List<String> paths,
  ) async {
    if (paths.isEmpty) return;
    try {
      final added = await backend.addAssetsToCollection(id: id, paths: paths);
      await refreshCollections();
      if (_activeCollectionId == id) {
        await _reloadFirstPage(notifyLoading: false);
      }
      _showToast(added > BigInt.zero ? '已加入 ${added.toInt()} 张到相册' : '图片已在相册中');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('加入相册失败：$error');
    }
  }

  Future<void> removePathsFromCollection(
    PlatformInt64 id,
    List<String> paths,
  ) async {
    if (paths.isEmpty) return;
    try {
      final removed = await backend.removeAssetsFromCollection(
        id: id,
        paths: paths,
      );
      await refreshCollections();
      if (_activeCollectionId == id) {
        await _reloadFirstPage(notifyLoading: false);
      }
      _showToast('已从相册移除 ${removed.toInt()} 张');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('移出相册失败：$error');
    }
  }

  Future<Set<int>> assetCollectionIds(String path) async {
    final ids = await backend.getAssetCollections(path: path);
    return ids.map((id) => id.toInt()).toSet();
  }

  Future<void> exportCollectionPaths(CollectionDto collection) async {
    final dest = await FilePicker.saveFile(
      dialogTitle: '导出相册路径',
      fileName: '${_safeFileName(collection.name)}-paths.csv',
      type: FileType.custom,
      allowedExtensions: const <String>['csv'],
    );
    if (dest == null) return;
    try {
      final exported = await backend.exportCollectionPaths(
        id: collection.id,
        destPath: dest,
      );
      _showToast('已导出 ${exported.toInt()} 条路径');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('导出相册失败：$error');
    }
  }

  void enterOrganizeMode() {
    _taggingOpen = false;
    _tagVocabOpen = false;
    _importLabOpen = false;
    _organizeMode = true;
    _paletteOpen = false;
    _settingsOpen = false;
    _dedupOpen = false;
    _similarAnchor = null;
    _compareItems = const <WallItemDto>[];
    _inspectorOpen = false;
    _selectedPath = null;
    _detailItem = null;
    _immersive = false;
    if (_route.kind == AppRouteKind.detail) {
      _route = _route.previous ?? const AppRoute.wall();
    }
    _notify();
  }

  void exitOrganizeMode() {
    if (!_organizeMode) return;
    _organizeMode = false;
    _organizeSelection.clear();
    _notify();
  }

  void toggleOrganizeMode() {
    if (_organizeMode) {
      exitOrganizeMode();
    } else {
      enterOrganizeMode();
    }
  }

  void toggleOrganizeSelect(String path) {
    if (!_organizeMode) return;
    if (!_organizeSelection.remove(path)) {
      _organizeSelection.add(path);
    }
    _notify();
  }

  void selectOrganizeRange(List<String> paths) {
    if (!_organizeMode || paths.isEmpty) return;
    _organizeSelection.addAll(paths);
    _notify();
  }

  void selectAllOrganize() {
    if (!_organizeMode) return;
    _organizeSelection.addAll(_items.map((item) => item.path));
    _notify();
  }

  void clearOrganizeSelection() {
    if (_organizeSelection.isEmpty) return;
    _organizeSelection.clear();
    _notify();
  }

  Future<void> openRecycleBin() async {
    try {
      await backend.openRecycleBin();
      _showToast('已打开系统回收站');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('打开回收站失败：$error');
    }
  }

  /// Shows a transient status message in the desktop toast surface.
  void showToast(String message) => _showToast(message);

  void clearToast() {
    _toastTimer?.cancel();
    if (_toastMessage == null) return;
    _toastMessage = null;
    _notify();
  }

  Future<void> addRoots(List<String> paths) async {
    if (paths.isEmpty) return;
    await _runAction(
      () => backend.addLibraryRoots(paths: paths),
      fallback: '已添加 ${paths.length} 个文件夹',
    );
    try {
      final snapshot = await backend.getStatusBarSnapshot();
      if (!_disposed) _applyStatusSnapshot(snapshot);
    } catch (error) {
      _errorMessage = '扫描状态不可用：$error';
    } finally {
      _notify();
      _schedulePoll();
    }
  }

  Future<void> removeRoot(String root) async {
    final result = await _runAction(
      () => backend.removeLibraryRoot(root: root),
      fallback: '已移除图库目录',
    );
    if (result != null && _sourceRoot == root) {
      _sourceRoot = null;
      _activeCollectionId = null;
      if (_route.kind == AppRouteKind.wall) {
        _route = const AppRoute.wall();
      }
      _notify();
      await _reloadFirstPage();
    }
  }

  Future<void> triggerScan() async {
    if (_busy) return;
    _busy = true;
    _notify();
    try {
      await backend.triggerScan();
      await _refreshSummaryAndPage();
      final snapshot = await backend.getStatusBarSnapshot();
      if (!_disposed) _applyStatusSnapshot(snapshot);
      _showToast('已触发扫描');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('扫描启动失败：$error');
    } finally {
      _busy = false;
      _notify();
      _schedulePoll();
    }
  }

  Future<void> stopScan() async {
    try {
      await backend.stopScan();
      _showToast('已请求停止扫描');
      final snapshot = await backend.getStatusBarSnapshot();
      if (!_disposed) _applyStatusSnapshot(snapshot);
      _notify();
      _schedulePoll();
    } catch (error) {
      _errorMessage = '$error';
      _showToast('停止扫描失败：$error');
    }
  }

  Future<void> retryFailed() async {
    if (_busy) return;
    _busy = true;
    _notify();
    try {
      final result = await backend.retryFailed();
      _lastScanRevision = result.revision;
      await _refreshSummaryAndPage();
      final snapshot = await backend.getStatusBarSnapshot();
      if (!_disposed) _applyStatusSnapshot(snapshot);
      _showToast(result.message.isNotEmpty ? result.message : '已重新排队失败任务');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('重试失败：$error');
    } finally {
      _busy = false;
      _notify();
      _schedulePoll();
    }
  }

  Future<void> cancelPendingRestore() async {
    try {
      final cancelled = await backend.cancelPendingRestore();
      final snapshot = await backend.getStatusBarSnapshot();
      if (!_disposed) _applyStatusSnapshot(snapshot);
      _notify();
      _showToast(cancelled ? '已取消待恢复的备份' : '没有待恢复的备份');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('取消恢复失败：$error');
    }
  }

  Future<void> toggleFavorite(WallItemDto item) => _runAction(
    () => backend.setFavorite(paths: [item.path], favorite: !item.favorite),
    fallback: item.favorite ? '已取消收藏' : '已收藏',
    touchPaths: [item.path],
  );

  Future<void> setStar(WallItemDto item, int star) => _runAction(
    () => backend.setStar(paths: [item.path], star: star.clamp(0, 5)),
    fallback: '已更新星级',
    touchPaths: [item.path],
  );

  Future<void> addTag(WallItemDto item, String tag) {
    final value = tag.trim();
    if (value.isEmpty) return Future<void>.value();
    return _runAction(
      () => backend.addTag(paths: [item.path], tag: value),
      fallback: '已添加标签',
      touchPaths: [item.path],
    );
  }

  Future<void> removeTag(WallItemDto item, String tag) {
    final value = tag.trim();
    if (value.isEmpty) return Future<void>.value();
    return _runAction(
      () => backend.removeTag(paths: [item.path], tag: value),
      fallback: '已移除标签',
      touchPaths: [item.path],
    );
  }

  Future<void> undo() => _runAction(backend.undoLast, fallback: '已撤销上一步');

  Future<void> trashItems(List<WallItemDto> targets) {
    if (targets.isEmpty) return Future<void>.value();
    return _runAction(
      () =>
          backend.moveToTrash(paths: targets.map((item) => item.path).toList()),
      fallback: '已移入回收站',
      touchPaths: targets.map((item) => item.path).toList(),
    );
  }

  Future<void> batchFavorite({required bool favorite}) {
    return _runBatch(
      () => backend.batchSetFavorite(
        paths: organizeSelection.toList(growable: false),
        favorite: favorite,
      ),
      fallback: favorite ? '已收藏' : '已取消收藏',
    );
  }

  Future<void> batchStar(int star) {
    return _runBatch(
      () => backend.batchSetStar(
        paths: organizeSelection.toList(growable: false),
        star: star.clamp(0, 5),
      ),
      fallback: '已更新星级',
    );
  }

  Future<void> batchAddTag(String tag) {
    final value = tag.trim();
    if (value.isEmpty) return Future<void>.value();
    return _runBatch(
      () => backend.batchAddTag(
        paths: organizeSelection.toList(growable: false),
        tag: value,
      ),
      fallback: '已批量打标',
    );
  }

  Future<void> batchRemoveTag(String tag) {
    final value = tag.trim();
    if (value.isEmpty) return Future<void>.value();
    return _runBatch(
      () => backend.batchRemoveTag(
        paths: organizeSelection.toList(growable: false),
        tag: value,
      ),
      fallback: '已批量移除标签',
    );
  }

  Future<void> batchTrash() async {
    final targets = organizeSelectedItems;
    if (targets.isEmpty) return;
    await trashItems(targets);
    final remainingPaths = _items.map((item) => item.path).toSet();
    final vanished = targets
        .where((item) => !remainingPaths.contains(item.path))
        .map((item) => item.path)
        .toList(growable: false);
    if (vanished.isNotEmpty) {
      _organizeSelection.removeAll(vanished);
      _notify();
    }
  }

  Future<void> exportSelectedAssets(String format) async {
    if (_organizeSelection.isEmpty) return;
    final normalized = format.trim().toLowerCase() == 'json' ? 'json' : 'csv';
    final dest = await FilePicker.saveFile(
      dialogTitle: '导出选中图片信息',
      fileName: 'kanalib-selection.$normalized',
      type: FileType.custom,
      allowedExtensions: <String>[normalized],
    );
    if (dest == null) return;
    try {
      final exported = await backend.exportAssets(
        paths: organizeSelection.toList(growable: false),
        format: normalized,
        destPath: dest,
      );
      _showToast('已导出 ${exported.toInt()} 项');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('导出失败：$error');
    }
  }

  Future<void> repairAsset(String path) async {
    if (path.isEmpty) return;
    try {
      final message = await backend.repairAsset(path: path);
      await _refreshSummaryAndPage();
      await _refreshSelectedItem(extraPaths: <String>[path]);
      _showToast(message.isNotEmpty ? message : '已修复原文件');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('修复失败：$error');
    }
  }

  Future<void> exportRepairedCopy(String path, String outputPath) async {
    if (path.isEmpty || outputPath.isEmpty) return;
    try {
      final message = await backend.exportRepairedCopy(
        path: path,
        outputPath: outputPath,
      );
      _showToast(message.isNotEmpty ? message : '已导出修复副本');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('导出修复副本失败：$error');
    }
  }

  Future<void> exportRepairedCopyWithDialog(String path) async {
    final base = _safeFileName(path.split(RegExp(r'[\\/]')).last);
    final dot = base.lastIndexOf('.');
    final stem = dot > 0 ? base.substring(0, dot) : base;
    final extension = dot > 0 ? base.substring(dot) : '';
    final dest = await FilePicker.saveFile(
      dialogTitle: '导出修复副本',
      fileName: '$stem-repaired$extension',
      type: FileType.any,
    );
    if (dest == null) return;
    await exportRepairedCopy(path, dest);
  }

  Future<void> removeFromLibrary(List<WallItemDto> targets) {
    if (targets.isEmpty) return Future<void>.value();
    return _runAction(
      () => backend.removeFromLibrary(
        paths: targets.map((item) => item.path).toList(),
      ),
      fallback: '已移出图库',
      touchPaths: targets.map((item) => item.path).toList(),
    );
  }

  Future<void> openExternally(WallItemDto item) async {
    try {
      await backend.openExternally(path: item.path);
      await _refreshSummaryAndPage();
      _showToast('已用外部程序打开');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('打开失败：$error');
    }
  }

  Future<void> openExternallyPath(String path) async {
    if (path.isEmpty) return;
    try {
      await backend.openExternally(path: path);
      _showToast('已用外部程序打开');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('打开失败：$error');
    }
  }

  Future<void> revealInExplorer(WallItemDto item) async {
    try {
      await backend.revealInExplorer(path: item.path);
      await _refreshSummaryAndPage();
      _showToast('已在资源管理器中定位');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('定位失败：$error');
    }
  }

  Future<void> reloadRules({String? rulesFile}) async {
    if (_busy) return;
    _busy = true;
    _notify();
    try {
      _summary = await backend.reloadRules(rulesFile: rulesFile);
      _lastScanRevision = _summary?.revision ?? _lastScanRevision;
      await _reloadFirstPage();
      await _refreshSelectedItem();
      _showToast('规则已重载');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('规则重载失败：$error');
    } finally {
      _busy = false;
      _notify();
    }
  }

  Future<void> shutdown() async {
    _pollTimer?.cancel();
    try {
      await backend.shutdownLibrary();
    } finally {
      if (!_disposed) _notify();
    }
  }

  /// Polls scan status. A revision change means the watcher or a scan changed
  /// the library, so summary and the active wall page are refreshed together.
  Future<void> pollScanStatus() async {
    if (_disposed || _polling) return;
    _polling = true;
    try {
      final snapshot = await backend.getStatusBarSnapshot();
      if (_disposed) return;
      final previous = _statusSnapshot;
      final visibleChange =
          previous == null ||
          previous.revision != snapshot.revision ||
          previous.scanning != snapshot.scanning ||
          previous.statusText != snapshot.statusText ||
          previous.processed != snapshot.processed ||
          previous.lastError != snapshot.lastError ||
          previous.pendingRestoreHint != snapshot.pendingRestoreHint;
      final revisionChanged =
          _lastScanRevision != null && snapshot.revision != _lastScanRevision;
      _applyStatusSnapshot(snapshot);
      if (revisionChanged) {
        try {
          _summary = await backend.getLibrarySummary();
        } catch (error) {
          _errorMessage = '$error';
        }
        await _reloadFirstPage(notifyLoading: false);
        await _refreshSelectedItem();
      }
      if (visibleChange || revisionChanged) _notify();
    } catch (error) {
      if (!_disposed) {
        _errorMessage = '扫描状态不可用：$error';
        _notify();
      }
    } finally {
      _polling = false;
      _schedulePoll();
    }
  }

  void _applyStatusSnapshot(StatusBarSnapshotDto snapshot) {
    _statusSnapshot = snapshot;
    _scanStatus = ScanStatusDto(
      scanning: snapshot.scanning,
      phase: snapshot.phase,
      discovered: snapshot.discovered,
      processed: snapshot.processed,
      total: snapshot.scanTotal,
      statusText: snapshot.statusText,
      revision: snapshot.revision,
    );
    _lastScanRevision = snapshot.revision;
  }

  Future<ActionResultDto?> _runAction(
    Future<ActionResultDto> Function() operation, {
    String? fallback,
    List<String> touchPaths = const [],
  }) async {
    if (_busy) return null;
    _busy = true;
    _notify();
    try {
      final result = await operation();
      _lastScanRevision = result.revision;
      await _refreshSummaryAndPage();
      await _refreshSelectedItem(extraPaths: touchPaths);
      _showToast(
        result.message.isNotEmpty ? result.message : (fallback ?? '操作完成'),
      );
      return result;
    } catch (error) {
      _errorMessage = '$error';
      _showToast('操作失败：$error');
      return null;
    } finally {
      _busy = false;
      _notify();
    }
  }

  Future<void> _runBatch(
    Future<BigInt> Function() operation, {
    String? fallback,
  }) async {
    if (_busy || _organizeSelection.isEmpty) return;
    _busy = true;
    final paths = _organizeSelection.toList(growable: false);
    _notify();
    try {
      final affected = await operation();
      await _refreshSummaryAndPage();
      await _refreshSelectedItem(extraPaths: paths);
      _showToast('${fallback ?? '操作完成'} ${affected.toInt()} 项');
    } catch (error) {
      _errorMessage = '$error';
      _showToast('批量操作失败：$error');
    } finally {
      _busy = false;
      _notify();
    }
  }

  Future<void> _refreshSummaryAndPage() async {
    try {
      _summary = await backend.getLibrarySummary();
    } catch (error) {
      _errorMessage = '$error';
    }
    await _reloadFirstPage(notifyLoading: false);
  }

  Future<void> _refreshSelectedItem({
    List<String> extraPaths = const [],
  }) async {
    final paths = <String>{...extraPaths};
    if (_selectedPath != null) paths.add(_selectedPath!);
    for (final path in paths) {
      try {
        final latest = await backend.getItemDetail(path: path);
        if (_disposed) return;
        _applyItemSnapshot(path, latest);
      } catch (error) {
        _errorMessage = '$error';
      }
    }
  }

  void _applyItemSnapshot(String path, WallItemDto? latest) {
    final index = _items.indexWhere((item) => item.path == path);
    if (latest == null) {
      if (index >= 0) {
        _items.removeAt(index);
        _invalidateItemsView();
      }
      if (_selectedPath == path) {
        _route = _route.previous ?? const AppRoute.wall();
        _selectedPath = null;
        _detailItem = null;
        _inspectorOpen = false;
        _immersive = false;
      }
      _detailIndex = _resolveDetailIndex();
      _notify();
      return;
    }
    if (index >= 0) {
      _items[index] = latest;
      _invalidateItemsView();
    }
    if (_selectedPath == path) {
      _detailItem = latest;
      _detailIndex = index >= 0 ? index : _detailIndex;
    }
    _notify();
  }

  int _resolveDetailIndex() {
    final path = _selectedPath;
    if (path == null) return 0;
    final index = _items.indexWhere((item) => item.path == path);
    return index < 0 ? _detailIndex : index;
  }

  /// Web applies resolution/aspect ordering to the loaded page on the client.
  void _applyClientOrder() {
    _invalidateItemsView();
    if (_sortMode == SortMode.resolution) {
      _items.sort((left, right) {
        final leftArea = left.width * left.height;
        final rightArea = right.width * right.height;
        final byArea = _ascending
            ? leftArea.compareTo(rightArea)
            : rightArea.compareTo(leftArea);
        if (byArea != 0) return byArea;
        return _ascending
            ? left.mtime.compareTo(right.mtime)
            : right.mtime.compareTo(left.mtime);
      });
      return;
    }
    if (_sortMode == SortMode.aspect) {
      _items.sort((left, right) {
        final leftRatio = left.width / max(1, left.height);
        final rightRatio = right.width / max(1, right.height);
        return _ascending
            ? leftRatio.compareTo(rightRatio)
            : rightRatio.compareTo(leftRatio);
      });
    }
  }

  void _showToast(String message) {
    _toastTimer?.cancel();
    _toastMessage = message;
    _toastTimer = Timer(const Duration(milliseconds: 2800), () {
      if (_disposed) return;
      _toastMessage = null;
      _notify();
    });
    _notify();
  }

  void _schedulePoll() {
    if (!autoPoll || _disposed) return;
    _pollTimer?.cancel();
    final interval = isScanning ? scanInterval : idleInterval;
    _pollTimer = Timer(interval, () => unawaited(pollScanStatus()));
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _pollTimer?.cancel();
    _toastTimer?.cancel();
    super.dispose();
  }
}

String _safeFileName(String name) {
  final sanitized = name.replaceAll(RegExp(r'[<>:"/\\|?*]'), '_').trim();
  return sanitized.isEmpty ? 'export' : sanitized;
}
