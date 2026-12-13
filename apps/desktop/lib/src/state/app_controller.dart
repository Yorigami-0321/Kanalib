import 'dart:async';
import 'dart:collection';
import 'dart:math';

import 'package:flutter/foundation.dart';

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
  final Random _random = Random();

  LibrarySummaryDto? _summary;
  ScanStatusDto? _scanStatus;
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
  String? _toastMessage;
  int _totalItems = 0;
  bool _hasMore = false;
  bool _loading = false;
  bool _loadingMore = false;
  bool _busy = false;
  bool _initializing = false;
  bool _polling = false;
  bool _disposed = false;
  String? _errorMessage;
  int _generation = 0;
  Timer? _pollTimer;
  Timer? _toastTimer;

  UnmodifiableListView<WallItemDto> get items => UnmodifiableListView(_items);
  LibrarySummaryDto? get summary => _summary;
  ScanStatusDto? get scanStatus => _scanStatus;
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
  bool get isScanning => _scanStatus?.scanning ?? _summary?.scanning ?? false;
  String get statusText =>
      _scanStatus?.statusText ?? _summary?.statusText ?? '等待图库活动';

  double? get scanProgress {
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
        final status = await backend.getScanStatus();
        _scanStatus = status;
        _lastScanRevision = status.revision;
      } catch (error) {
        _errorMessage = '扫描状态不可用：$error';
      }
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
    await _reloadFirstPage();
  }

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
    _notify();
    await _reloadFirstPage();
  }

  Future<void> _go(AppRouteKind kind, [String? arg]) async {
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
  }

  Future<void> removeRoot(String root) => _runAction(
    () => backend.removeLibraryRoot(root: root),
    fallback: '已移除图库目录',
  );

  Future<void> triggerScan() async {
    if (_busy) return;
    _busy = true;
    _notify();
    try {
      await backend.triggerScan();
      await _refreshSummaryAndPage();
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
      final status = await backend.getScanStatus();
      if (_disposed) return;
      final previous = _scanStatus;
      final visibleChange =
          previous == null ||
          previous.revision != status.revision ||
          previous.scanning != status.scanning ||
          previous.statusText != status.statusText ||
          previous.processed != status.processed;
      final revisionChanged =
          _lastScanRevision != null && status.revision != _lastScanRevision;
      _scanStatus = status;
      _lastScanRevision = status.revision;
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
      if (index >= 0) _items.removeAt(index);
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
    if (_sortMode == SortMode.resolution) {
      _items.sort((left, right) {
        final byArea = (right.width * right.height).compareTo(
          left.width * left.height,
        );
        if (byArea != 0) return byArea;
        return right.mtime.compareTo(left.mtime);
      });
      return;
    }
    if (_sortMode == SortMode.aspect) {
      _items.sort((left, right) {
        final leftRatio = left.width / max(1, left.height);
        final rightRatio = right.width / max(1, right.height);
        return rightRatio.compareTo(leftRatio);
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
