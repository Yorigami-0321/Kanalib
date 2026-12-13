import 'dart:async';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:super_context_menu/super_context_menu.dart';
import 'package:window_manager/window_manager.dart';

import 'desktop/native_actions.dart';
import 'desktop/window_shell.dart';
import 'rust/api/types.dart';
import 'state/app_controller.dart';
import 'state/library_backend.dart';
import 'theme/kanalib_theme.dart';
import 'views/bucket_gallery.dart';
import 'views/command_palette.dart';
import 'views/compare_view.dart';
import 'views/dedup_workspace.dart';
import 'views/detail_view.dart';
import 'views/inspector_panel.dart';
import 'views/import_lab_modal.dart';
import 'views/organize_workspace.dart';
import 'views/settings_modal.dart';
import 'views/sidebar.dart';
import 'views/similar_view.dart';
import 'views/status_pill.dart';
import 'views/tag_gallery.dart';
import 'views/tag_vocab_workspace.dart';
import 'views/tagging_workspace.dart';
import 'wall/camera_controller.dart';
import 'wall/image_pool.dart';
import 'wall/infinite_wall.dart';
import 'wall/world_layout.dart';

/// Exposes the live controller to descendants and integration tests.
class DesktopShellScope extends InheritedNotifier<AppController> {
  const DesktopShellScope({
    super.key,
    required AppController controller,
    required super.child,
  }) : super(notifier: controller);

  AppController get controller => notifier!;
}

/// Full Kanalib desktop app; tests mount this with [enableWindowChrome] false.
class KanalibDesktopApp extends StatefulWidget {
  const KanalibDesktopApp({
    super.key,
    required this.backend,
    this.enableWindowChrome = true,
  });

  final LibraryBackend backend;
  final bool enableWindowChrome;

  @override
  State<KanalibDesktopApp> createState() => _KanalibDesktopAppState();
}

class _KanalibDesktopAppState extends State<KanalibDesktopApp> {
  @override
  void initState() {
    super.initState();
    PaintingBinding.instance.imageCache.maximumSizeBytes = 256 << 20;
  }

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      debugShowCheckedModeBanner: false,
      title: 'Kanalib',
      theme: buildKanalibTheme(),
      home: DesktopShell(
        backend: widget.backend,
        enableWindowChrome: widget.enableWindowChrome,
      ),
    );
  }
}

class DesktopShell extends StatefulWidget {
  const DesktopShell({
    super.key,
    required this.backend,
    required this.enableWindowChrome,
  });

  final LibraryBackend backend;
  final bool enableWindowChrome;

  @override
  State<DesktopShell> createState() => _DesktopShellState();
}

class _DesktopShellState extends State<DesktopShell>
    with TickerProviderStateMixin {
  static const Offset _homeCameraOrigin = Offset.zero;

  late final AppController _controller;
  late final WallCameraController _camera;
  late final WallImagePool _imagePool;
  late final DetailZoomController _detailZoom = DetailZoomController();
  late AppRoute _lastRoute;

  Window? _window;
  ListenerId? _windowListenerId;
  bool _isMaximized = false;
  bool _isFullscreen = false;
  bool _slideshowPlaying = false;
  bool _slideshowAdvancing = false;
  String? _lastDetailPath;
  Timer? _slideshowTimer;
  final WallHitTester _wallHitTester = WallHitTester();
  final SidebarHandle _sidebarHandle = SidebarHandle();
  Map<String, int> _tagCountsCache = const <String, int>{};
  Object? _tagCountsSource;
  final Map<String, _WallCameraSnapshot> _cameraSnapshots =
      <String, _WallCameraSnapshot>{};

  @override
  void initState() {
    super.initState();
    _controller = AppController(
      widget.backend,
      autoPoll: widget.enableWindowChrome,
    );
    _controller.addListener(_handleControllerChanged);
    _lastRoute = _controller.route;
    _camera = WallCameraController(infinite: true);
    _camera.attachTicker(this);
    _imagePool = WallImagePool();
    HardwareKeyboard.instance.addHandler(_handleGlobalKey);

    if (widget.enableWindowChrome) {
      _window = WindowManager.instance.getCurrent();
      _isMaximized = _window?.isMaximized ?? false;
      _windowListenerId = WindowManager.instance.addListener(
        _handleWindowEvent,
      );
    }

    unawaited(_controller.init());
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_handleGlobalKey);
    final listenerId = _windowListenerId;
    if (listenerId != null) {
      WindowManager.instance.removeListener(listenerId);
    }
    _controller.removeListener(_handleControllerChanged);
    _slideshowTimer?.cancel();
    _camera.detachTicker();
    _camera.dispose();
    _imagePool.dispose();
    _detailZoom.dispose();
    _controller.dispose();
    super.dispose();
  }

  void _handleControllerChanged() {
    final route = _controller.route;
    _syncCameraForRoute(_lastRoute, route);
    if (_lastRoute.kind == AppRouteKind.detail &&
        route.kind != AppRouteKind.detail) {
      final origin = _lastRoute.previous ?? const AppRoute.wall();
      if (route == origin) {
        _camera.pullBack();
      } else {
        _camera.cancelPush();
      }
      if (_isFullscreen) {
        unawaited(_setFullscreen(false));
      }
    }
    if (route.kind == AppRouteKind.detail) {
      if (_lastDetailPath != route.detailPath) {
        if (_slideshowPlaying && !_slideshowAdvancing) {
          _pauseSlideshow();
        }
        _lastDetailPath = route.detailPath;
      }
    } else {
      _lastDetailPath = null;
      if (_slideshowPlaying) _pauseSlideshow();
    }
    _lastRoute = route;
  }

  AppRoute? _wallRouteOf(AppRoute route) {
    if (route.kind == AppRouteKind.detail) {
      return route.previous ?? const AppRoute.wall();
    }
    switch (route.kind) {
      case AppRouteKind.wall:
      case AppRouteKind.tag:
      case AppRouteKind.fav:
      case AppRouteKind.rating:
      case AppRouteKind.group:
        return route;
      case AppRouteKind.tags:
      case AppRouteKind.favs:
      case AppRouteKind.ratings:
      case AppRouteKind.groups:
      case AppRouteKind.detail:
        return null;
    }
  }

  String? _cameraKeyFor(AppRoute route) {
    final wall = _wallRouteOf(route);
    if (wall == null) return null;
    return '${wall.kind.name}:${wall.arg ?? ''}'
        '|root=${_controller.sourceRoot ?? ''}'
        '|collection=${_controller.activeCollectionId ?? ''}'
        '|filter=${_controller.filterKind}'
        '|q=${_controller.searchQuery.trim()}';
  }

  void _syncCameraForRoute(AppRoute previous, AppRoute next) {
    final previousKey = _cameraKeyFor(previous);
    final nextKey = _cameraKeyFor(next);
    if (previousKey == nextKey) return;
    if (previousKey != null) {
      _cameraSnapshots[previousKey] = _WallCameraSnapshot(
        origin: _camera.origin,
        x: _camera.x,
        y: _camera.y,
        zoom: _camera.zoom,
      );
    }
    if (nextKey == null) return;
    final snapshot = _cameraSnapshots[nextKey];
    if (snapshot != null) {
      _camera.setCamera(
        origin: snapshot.origin,
        x: snapshot.x,
        y: snapshot.y,
        zoom: snapshot.zoom,
      );
      return;
    }
    _camera.setCamera(
      origin: _homeCameraOrigin,
      x: 0,
      y: 0,
      zoom: 1,
    );
  }

  void _pauseSlideshow() {
    _slideshowTimer?.cancel();
    _slideshowTimer = null;
    if (!_slideshowPlaying) return;
    if (mounted) {
      setState(() => _slideshowPlaying = false);
    } else {
      _slideshowPlaying = false;
    }
  }

  void _toggleSlideshow() {
    if (_controller.route.kind != AppRouteKind.detail) return;
    if (_slideshowPlaying) {
      _pauseSlideshow();
      return;
    }
    setState(() => _slideshowPlaying = true);
    _slideshowTimer?.cancel();
    _slideshowTimer = Timer.periodic(const Duration(seconds: 4), (_) {
      if (!mounted ||
          !_slideshowPlaying ||
          _controller.route.kind != AppRouteKind.detail) {
        _pauseSlideshow();
        return;
      }
      if (_controller.detailIndex + 1 >= _controller.items.length) {
        // Loop back to the first image instead of stopping at the end.
        _slideshowAdvancing = true;
        _controller.openDetail(_controller.items.first, 0);
        _slideshowAdvancing = false;
        return;
      }
      _slideshowAdvancing = true;
      _controller.stepDetail(1);
      _slideshowAdvancing = false;
    });
  }

  Future<void> _toggleFullscreen() => _setFullscreen(!_isFullscreen);

  Future<void> _setFullscreen(bool next) async {
    if (_isFullscreen == next) return;
    if (next && !widget.enableWindowChrome) return;
    if (widget.enableWindowChrome) {
      final window = _window ??= WindowManager.instance.getCurrent();
      window?.isFullScreen = next;
    }
    if (!mounted) return;
    setState(() => _isFullscreen = next);
  }

  void _handleWindowEvent(WindowEvent event) {
    if (event is! WindowMaximizedEvent && event is! WindowRestoredEvent) {
      return;
    }
    if (!mounted) return;
    setState(() {
      _isMaximized = _window?.isMaximized ?? false;
    });
  }

  bool get _hasEditableFocus {
    final context = FocusManager.instance.primaryFocus?.context;
    if (context == null) return false;
    if (context.widget is EditableText) return true;
    return context.findAncestorStateOfType<EditableTextState>() != null;
  }

  bool get _hasOpenDialog => Navigator.of(context).canPop();

  bool _handleGlobalKey(KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return false;
    final key = event.logicalKey;
    final control =
        HardwareKeyboard.instance.isControlPressed ||
        HardwareKeyboard.instance.isMetaPressed;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    final editing = _hasEditableFocus;

    if (control && shift && key == LogicalKeyboardKey.keyD && !editing) {
      if (event is KeyDownEvent) _controller.toggleDedup();
      return true;
    }

    if (control && shift && key == LogicalKeyboardKey.keyA && !editing) {
      if (event is KeyDownEvent) _controller.toggleTagging();
      return true;
    }

    if (control && shift && key == LogicalKeyboardKey.keyT && !editing) {
      if (event is KeyDownEvent) _controller.toggleTagVocab();
      return true;
    }

    if (control && key == LogicalKeyboardKey.keyK && !editing) {
      if (event is KeyDownEvent) _controller.togglePalette();
      return true;
    }

    if (control &&
        key == LogicalKeyboardKey.comma &&
        !editing &&
        !_controller.paletteOpen) {
      if (event is KeyDownEvent) _controller.toggleSettings();
      return true;
    }

    if (control &&
        key == LogicalKeyboardKey.keyB &&
        !editing &&
        !_controller.paletteOpen &&
        !_controller.settingsOpen) {
      if (event is KeyDownEvent) _controller.toggleOrganizeMode();
      return true;
    }

    if (_controller.paletteOpen) {
      if (key == LogicalKeyboardKey.escape) {
        if (_hasOpenDialog) return false;
        if (event is KeyDownEvent) _handleEscape();
        return true;
      }
      // The palette field owns editing keys; only app-level shortcuts are
      // swallowed while it is open.
      final paletteShortcut =
          control &&
          (key == LogicalKeyboardKey.keyK ||
              key == LogicalKeyboardKey.comma ||
              (shift &&
                  (key == LogicalKeyboardKey.keyD ||
                      key == LogicalKeyboardKey.keyA ||
                      key == LogicalKeyboardKey.keyT)));
      if (paletteShortcut) return true;
      return false;
    }

    if (_controller.settingsOpen) {
      if (key == LogicalKeyboardKey.escape) {
        if (_hasOpenDialog) return false;
        if (event is KeyDownEvent) _handleEscape();
        return true;
      }
      return false;
    }

    if (_controller.compareOpen) {
      if (key == LogicalKeyboardKey.escape) {
        if (_hasOpenDialog) return false;
        if (event is KeyDownEvent) _handleEscape();
        return true;
      }
      // Let the focused CompareView handle +/-/0 and other local keys.
      return false;
    }

    if (_controller.taggingOpen ||
        _controller.tagVocabOpen ||
        _controller.importLabOpen) {
      if (key == LogicalKeyboardKey.escape) {
        if (_hasOpenDialog) return false;
        if (event is KeyDownEvent) _handleEscape();
        return true;
      }
      return false;
    }

    if (control &&
        key == LogicalKeyboardKey.keyA &&
        !editing &&
        _controller.organizeMode) {
      if (event is KeyDownEvent) _controller.selectAllOrganize();
      return true;
    }

    if (control && key == LogicalKeyboardKey.keyZ && !editing) {
      if (event is KeyDownEvent) unawaited(_controller.undo());
      return true;
    }

    if (event is! KeyDownEvent) return false;

    if (key == LogicalKeyboardKey.escape) {
      // Workspace overlays own Esc even when their search field has focus;
      // plain text fields keep the key so they can clear/cancel on their own.
      if (_hasOpenDialog) return false;
      if (_sidebarHandle.closePanel()) return true;
      final workspaceOpen =
          _controller.dedupOpen ||
          _controller.similarOpen ||
          _controller.taggingOpen ||
          _controller.tagVocabOpen ||
          _controller.importLabOpen;
      if (editing && !workspaceOpen) return false;
      _handleEscape();
      return true;
    }

    if (editing) return false;

    if (key == LogicalKeyboardKey.bracketLeft) {
      _controller.setSidebarCollapsed(true);
      return true;
    }
    if (key == LogicalKeyboardKey.bracketRight) {
      _controller.setSidebarCollapsed(false);
      return true;
    }
    if (key == LogicalKeyboardKey.slash) {
      _controller.openPalette();
      return true;
    }

    if (key == LogicalKeyboardKey.keyN) {
      _controller.toggleMono();
      return true;
    }
    if (key == LogicalKeyboardKey.keyM) {
      _controller.toggleMatte();
      return true;
    }

    if (key == LogicalKeyboardKey.keyI) {
      _controller.toggleInspector();
      return true;
    }

    if (key == LogicalKeyboardKey.delete) {
      final item = _controller.selectedItem;
      if (item == null) return false;
      unawaited(_controller.trashItems(<WallItemDto>[item]));
      return true;
    }

    if (_controller.route.kind == AppRouteKind.detail) {
      if (key == LogicalKeyboardKey.keyH) {
        _controller.toggleImmersive();
        return true;
      }
      if (key == LogicalKeyboardKey.keyP) {
        _toggleSlideshow();
        return true;
      }
      if (key == LogicalKeyboardKey.keyF) {
        unawaited(_toggleFullscreen());
        return true;
      }
      if (key == LogicalKeyboardKey.arrowLeft) {
        _pauseSlideshow();
        _controller.stepDetail(-1);
        return true;
      }
      if (key == LogicalKeyboardKey.arrowRight) {
        _pauseSlideshow();
        _controller.stepDetail(1);
        return true;
      }
      if (key == LogicalKeyboardKey.equal ||
          key == LogicalKeyboardKey.add ||
          key == LogicalKeyboardKey.numpadAdd) {
        _detailZoom.zoomIn();
        return true;
      }
      if (key == LogicalKeyboardKey.minus ||
          key == LogicalKeyboardKey.numpadSubtract) {
        _detailZoom.zoomOut();
        return true;
      }
      if (key == LogicalKeyboardKey.digit0 ||
          key == LogicalKeyboardKey.numpad0) {
        _detailZoom.reset();
        return true;
      }
    }

    if (key == LogicalKeyboardKey.keyF) {
      final item = _controller.selectedItem;
      if (item == null) return false;
      unawaited(_controller.toggleFavorite(item));
      return true;
    }

    if (_isWallCanvas) {
      if (key == LogicalKeyboardKey.home) {
        _camera.goHome();
        return true;
      }
      if (key == LogicalKeyboardKey.equal ||
          key == LogicalKeyboardKey.add ||
          key == LogicalKeyboardKey.numpadAdd) {
        _camera.zoomBy(1.25);
        return true;
      }
      if (key == LogicalKeyboardKey.minus ||
          key == LogicalKeyboardKey.numpadSubtract) {
        _camera.zoomBy(0.8);
        return true;
      }
      if (control &&
          (key == LogicalKeyboardKey.digit0 ||
              key == LogicalKeyboardKey.numpad0)) {
        _camera.zoomReset();
        return true;
      }
      if (key == LogicalKeyboardKey.keyR && _isInfiniteWall) {
        _camera.jumpRandom(DateTime.now().millisecondsSinceEpoch);
        return true;
      }
    }

    final star = _starForKey(key);
    if (star != null) {
      if (control) return false;
      final item = _controller.selectedItem;
      if (item == null) return false;
      unawaited(_controller.setStar(item, star));
      return true;
    }

    return false;
  }

  bool get _isWallCanvas {
    final route = _controller.route;
    if (route.kind == AppRouteKind.detail) return false;
    final kind = route.kind;
    return kind == AppRouteKind.wall ||
        kind == AppRouteKind.tag ||
        kind == AppRouteKind.fav ||
        kind == AppRouteKind.rating ||
        kind == AppRouteKind.group;
  }

  /// Web infinite-wall rule: random sort, no search, at least 8 items.
  /// Only the home wall and single-tag wall can go infinite; deterministic
  /// sorts and the favourite/rating/group walls stay finite.
  bool _infiniteFor(AppRoute route) {
    if (route.kind != AppRouteKind.wall && route.kind != AppRouteKind.tag) {
      return false;
    }
    return _controller.sortMode == SortMode.random &&
        _controller.searchQuery.trim().isEmpty &&
        _controller.items.length >= 8;
  }

  bool get _isInfiniteWall {
    final route = _controller.route;
    final wallRoute = route.kind == AppRouteKind.detail
        ? route.previous ?? const AppRoute.wall()
        : route;
    return _infiniteFor(wallRoute);
  }

  void _handleEscape() {
    if (_controller.paletteOpen) {
      _controller.closePalette();
      return;
    }
    if (_controller.settingsOpen) {
      _controller.closeSettings();
      return;
    }
    if (_controller.importLabOpen) {
      _controller.closeImportLab();
      return;
    }
    if (_controller.compareOpen) {
      _controller.closeCompare();
      return;
    }
    if (_controller.similarOpen) {
      _controller.closeSimilar();
      return;
    }
    if (_controller.dedupOpen) {
      _controller.closeDedup();
      return;
    }
    if (_controller.tagVocabOpen) {
      _controller.closeTagVocab();
      return;
    }
    if (_controller.taggingOpen) {
      _controller.closeTagging();
      return;
    }
    if (_controller.organizeMode) {
      _controller.exitOrganizeMode();
      return;
    }
    if (_controller.route.kind == AppRouteKind.detail &&
        _controller.immersive) {
      _controller.toggleImmersive();
      return;
    }
    if (_controller.route.kind == AppRouteKind.detail) {
      _closeDetail();
      return;
    }
    if (_controller.inspectorOpen) {
      _controller.closeInspector();
      return;
    }
    if (_wallHitTester.clearFocus()) return;
    _controller.clearSelection();
  }

  void _openDetail(WallItemDto item, int index, TileRect rect) {
    _pauseSlideshow();
    _controller.openDetail(item, index);
    _camera.pushInToRect(rect);
  }

  void _openDetailFromMenu(WallItemDto item) {
    _pauseSlideshow();
    _controller.openDetailItem(item);
  }

  Future<void> _addLocalFolder() async {
    final path = await FilePicker.getDirectoryPath(
      dialogTitle: '添加本地图库文件夹',
    );
    if (path == null) return;
    await _controller.addRoots(<String>[path]);
  }

  void _closeDetail() {
    _pauseSlideshow();
    if (_isFullscreen) unawaited(_setFullscreen(false));
    _controller.closeDetail();
  }

  void _minimizeWindow() => _window?.minimize();

  void _toggleMaximizeWindow() {
    final window = _window;
    if (window == null) return;
    if (window.isMaximized) {
      window.unmaximize();
    } else {
      window.maximize();
    }
    setState(() => _isMaximized = window.isMaximized);
  }

  void _closeWindow() => _window?.close();

  @override
  Widget build(BuildContext context) {
    return DesktopShellScope(
      controller: _controller,
      child: AnimatedBuilder(
        animation: _controller,
        builder: (context, _) {
          return Material(
            color: KanalibColors.canvas,
            child: LibraryDropZone(
              onPathsDropped: (paths) => unawaited(_controller.addRoots(paths)),
              enableNativeDrop: widget.enableWindowChrome,
              child: _buildContent(),
            ),
          );
        },
      ),
    );
  }

  Widget _buildContent() {
    final route = _controller.route;
    final wallRoute = route.kind == AppRouteKind.detail
        ? route.previous ?? const AppRoute.wall()
        : route;
    final detailItem = route.kind == AppRouteKind.detail
        ? _controller.selectedItem
        : null;
    final galleryRoute =
        wallRoute.kind == AppRouteKind.tags ||
        wallRoute.kind == AppRouteKind.favs ||
        wallRoute.kind == AppRouteKind.ratings ||
        wallRoute.kind == AppRouteKind.groups;
    final immersiveDetail =
        route.kind == AppRouteKind.detail && _controller.immersive;
    final sidebarWidth = immersiveDetail
        ? 0.0
        : (_controller.sidebarCollapsed ? 52.0 : 156.0);
    final breadcrumb = _buildBreadcrumb(
      wallRoute,
      sidebarWidth: sidebarWidth,
      hidden: route.kind == AppRouteKind.detail || immersiveDetail,
    );
    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        Positioned.fill(
          child: Padding(
            padding: EdgeInsets.only(left: galleryRoute ? sidebarWidth : 0),
            child: ClipRect(
              child: AnimatedSwitcher(
                duration: const Duration(milliseconds: 180),
                switchInCurve: Curves.easeOutCubic,
                switchOutCurve: Curves.easeInCubic,
                child: KeyedSubtree(
                  key: ValueKey<String>(_stageKey(wallRoute)),
                  child: _buildStage(wallRoute),
                ),
              ),
            ),
          ),
        ),
        ?breadcrumb,
        if (detailItem != null)
          Positioned.fill(
            child: DetailView(
              key: const ValueKey<String>('detail-view'),
              item: detailItem,
              items: _controller.items,
              index: _controller.detailIndex,
              imagePool: _imagePool,
              sidebarWidth: sidebarWidth,
              onSelectItem: (item) {
                _pauseSlideshow();
                _controller.openDetailItem(item);
              },
              onClose: () {
                _closeDetail();
              },
              onPrev: () {
                _pauseSlideshow();
                _controller.stepDetail(-1);
              },
              onNext: () {
                _pauseSlideshow();
                _controller.stepDetail(1);
              },
              onToggleInspector: _controller.toggleInspector,
              inspectorOpen: _controller.inspectorOpen,
              zoomController: _detailZoom,
              playing: _slideshowPlaying,
              onTogglePlayback: _toggleSlideshow,
              isFullscreen: _isFullscreen,
              onToggleFullscreen: () => unawaited(_toggleFullscreen()),
              onToggleMono: _controller.toggleMono,
              onToggleMatte: _controller.toggleMatte,
              onToggleImmersive: _controller.toggleImmersive,
              onOpenExternally: (path) =>
                  unawaited(_controller.openExternallyPath(path)),
              mono: _controller.mono,
              matte: _controller.matte,
              immersive: _controller.immersive,
            ),
          ),
        if (_controller.organizeMode)
          Positioned.fill(
            left: sidebarWidth,
            child: OrganizeWorkspace(
              controller: _controller,
              enableWindowChrome: widget.enableWindowChrome,
            ),
          ),
        if (!immersiveDetail)
          Positioned(
            left: 0,
            top: 0,
            bottom: 0,
            child: Sidebar(
              controller: _controller,
              handle: _sidebarHandle,
              onZoomIn: () => _camera.zoomBy(1.25),
              onZoomOut: () => _camera.zoomBy(0.8),
              onZoomReset: _camera.zoomReset,
              onGoHome: _camera.goHome,
              onJumpRandom: () =>
                  _camera.jumpRandom(DateTime.now().millisecondsSinceEpoch),
              randomJumpAvailable: _isInfiniteWall,
              playing: _slideshowPlaying,
              hasPrev: _controller.detailIndex > 0,
              hasNext: _controller.detailIndex < _controller.items.length - 1,
              onBack: () {
                _closeDetail();
              },
              onPrev: () {
                _pauseSlideshow();
                _controller.stepDetail(-1);
              },
              onNext: () {
                _pauseSlideshow();
                _controller.stepDetail(1);
              },
              onTogglePlay: _toggleSlideshow,
              onToggleMatte: _controller.toggleMatte,
              onToggleImmersive: _controller.toggleImmersive,
              onOpenSettings: _controller.openSettings,
            ),
          ),
        _buildInspector(),
        if (_controller.dedupOpen)
          Positioned.fill(
            child: DedupWorkspace(
              controller: _controller,
              enableWindowChrome: widget.enableWindowChrome,
            ),
          ),
        if (_controller.similarAnchor != null)
          Positioned.fill(
            child: SimilarView(
              controller: _controller,
              anchor: _controller.similarAnchor!,
              enableWindowChrome: widget.enableWindowChrome,
            ),
          ),
        if (_controller.compareItems.isNotEmpty)
          Positioned.fill(
            child: CompareView(
              items: _controller.compareItems,
              enableWindowChrome: widget.enableWindowChrome,
              onClose: _controller.closeCompare,
              onSetKeeper: (item) =>
                  unawaited(_controller.setCompareKeeper(item)),
              initialKeeperPath: _controller.compareKeeperPath,
            ),
          ),
        if (_controller.taggingOpen)
          Positioned.fill(
            child: TaggingWorkspace(
              controller: _controller,
              enableWindowChrome: widget.enableWindowChrome,
            ),
          ),
        if (_controller.tagVocabOpen)
          Positioned.fill(
            child: TagVocabWorkspace(
              controller: _controller,
              enableWindowChrome: widget.enableWindowChrome,
            ),
          ),
        if (_controller.importLabOpen)
          Positioned.fill(child: ImportLabModal(controller: _controller)),
        CommandPalette(
          controller: _controller,
          onZoomReset: _camera.zoomReset,
          onJumpRandom: () =>
              _camera.jumpRandom(DateTime.now().millisecondsSinceEpoch),
        ),
        SettingsModal(controller: _controller),
        if (_statusPillVisible)
          Positioned(
            right: _controller.inspectorOpen && !immersiveDetail
                ? kInspectorWidth + 18
                : 16,
            bottom: 16,
            child: StatusPill(
              controller: _controller,
              onOpenImportLab: _controller.openImportLab,
            ),
          ),
        if (widget.enableWindowChrome && !immersiveDetail) ...<Widget>[
          const Positioned(
            top: 0,
            left: 56,
            right: 180,
            height: 28,
            child: DesktopDragStrip(),
          ),
          Positioned(
            top: 10,
            right: _controller.inspectorOpen && !immersiveDetail
                ? kInspectorWidth + 18
                : 12,
            child: DesktopWindowChrome(
              isMaximized: _isMaximized,
              onMinimize: _minimizeWindow,
              onToggleMaximize: _toggleMaximizeWindow,
              onClose: _closeWindow,
            ),
          ),
        ],
        _buildToast(),
      ],
    );
  }

  Widget _buildStage(AppRoute route) {
    switch (route.kind) {
      case AppRouteKind.tags:
        return TagGallery(controller: _controller);
      case AppRouteKind.favs:
        return BucketGallery(
          controller: _controller,
          kind: BucketGalleryKind.favorites,
        );
      case AppRouteKind.ratings:
        return BucketGallery(
          controller: _controller,
          kind: BucketGalleryKind.ratings,
        );
      case AppRouteKind.groups:
        return BucketGallery(
          controller: _controller,
          kind: BucketGalleryKind.groups,
        );
      case AppRouteKind.wall:
      case AppRouteKind.tag:
      case AppRouteKind.fav:
      case AppRouteKind.rating:
      case AppRouteKind.group:
      case AppRouteKind.detail:
        return _buildWall(route);
    }
  }

  Widget? _buildBreadcrumb(
    AppRoute route, {
    required double sidebarWidth,
    required bool hidden,
  }) {
    if (hidden) return null;
    final label = _activeFilterLabel(route);
    if (label == null) return null;
    final parent = _parentLabelFor(route);
    final top = widget.enableWindowChrome ? 34.0 : 10.0;
    return Positioned(
      left: sidebarWidth + 16,
      top: top,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: FrostedSurface(
          key: const ValueKey<String>('wall-breadcrumb'),
          borderRadius: const BorderRadius.all(Radius.circular(999)),
          blur: 18,
          tint: const Color(0xCC0C0C0C),
          borderColor: const Color(0x26F7F4EE),
          padding: const EdgeInsets.fromLTRB(12, 6, 8, 6),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Flexible(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: KanalibColors.ink,
                    fontSize: 11,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
              const SizedBox(width: 8),
              InkWell(
                key: const ValueKey<String>('wall-breadcrumb-back'),
                onTap: () => unawaited(_returnToParentWall(route)),
                borderRadius: BorderRadius.circular(999),
                child: Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 8,
                    vertical: 3,
                  ),
                  decoration: BoxDecoration(
                    color: KanalibColors.ink.withValues(alpha: 0.08),
                    borderRadius: BorderRadius.circular(999),
                    border: Border.all(
                      color: KanalibColors.ink.withValues(alpha: 0.16),
                    ),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      const Icon(
                        Icons.arrow_back_rounded,
                        size: 11,
                        color: KanalibColors.ink,
                      ),
                      const SizedBox(width: 3),
                      Text(
                        parent,
                        style: const TextStyle(
                          color: KanalibColors.ink,
                          fontSize: 10,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  String? _activeFilterLabel(AppRoute route) {
    switch (route.kind) {
      case AppRouteKind.tag:
        return '标签 · ${route.arg ?? ''}';
      case AppRouteKind.fav:
        return '收藏 · 仅收藏';
      case AppRouteKind.rating:
        return '分级 · ${route.arg ?? ''}';
      case AppRouteKind.group:
        return '分组 · ${route.arg ?? ''}';
      case AppRouteKind.wall:
        final collection = _controller.activeCollection;
        if (collection != null) return '相册 · ${collection.name}';
        final root = _controller.sourceRoot;
        if (root != null) return '来源 · ${_shortRootLabel(root)}';
        if (_controller.filterKind != 'all') {
          return '筛选 · ${_filterKindLabel(_controller.filterKind)}';
        }
        if (_controller.searchQuery.trim().isNotEmpty) {
          return '搜索 · ${_controller.searchQuery.trim()}';
        }
        return null;
      case AppRouteKind.tags:
      case AppRouteKind.favs:
      case AppRouteKind.ratings:
      case AppRouteKind.groups:
      case AppRouteKind.detail:
        return null;
    }
  }

  String _parentLabelFor(AppRoute route) {
    switch (route.kind) {
      case AppRouteKind.tag:
        return '标签';
      case AppRouteKind.fav:
        return '收藏';
      case AppRouteKind.rating:
        return '分级';
      case AppRouteKind.group:
        return '分组';
      default:
        return '首页';
    }
  }

  Future<void> _returnToParentWall(AppRoute route) async {
    switch (route.kind) {
      case AppRouteKind.tag:
        await _controller.goTags();
        return;
      case AppRouteKind.fav:
        await _controller.goFavs();
        return;
      case AppRouteKind.rating:
        await _controller.goRatings();
        return;
      case AppRouteKind.group:
        await _controller.goGroups();
        return;
      default:
        if (_controller.activeCollectionId != null) {
          await _controller.clearCollectionFilter();
        } else if (_controller.sourceRoot != null) {
          await _controller.setSourceRoot(null);
        } else {
          await _controller.clearFiltersAndSort();
        }
    }
  }

  String _shortRootLabel(String root) {
    final normalized = root.replaceAll('\\', '/');
    final parts = normalized.split('/').where((part) => part.isNotEmpty);
    if (parts.isEmpty) return root;
    return parts.last;
  }

  String _filterKindLabel(String kind) {
    switch (kind) {
      case 'untagged':
        return '未打标';
      case 'failed':
        return '失败项';
      case 'damaged':
        return '损坏项';
      default:
        return kind;
    }
  }

  Widget _buildWall(AppRoute route) {
    final infinite = _infiniteFor(route);
    final rootsEmpty = (_controller.summary?.roots ?? const <String>[]).isEmpty;
    final filterActive =
        _controller.searchQuery.trim().isNotEmpty ||
        _controller.filterKind != 'all' ||
        _controller.sourceRoot != null ||
        _controller.activeCollectionId != null ||
        route.kind != AppRouteKind.wall;

    final wall = InfiniteWallWidget(
      items: _controller.items,
      controller: _camera,
      imagePool: _imagePool,
      infinite: infinite,
      suspended: _controller.route.kind == AppRouteKind.detail,
      hasMore: _controller.hasMore,
      selectedPath: _controller.selectedPath,
      onSelect: _controller.selectItem,
      onOpenDetail: _openDetail,
      onLoadMore: () => unawaited(_controller.loadMore()),
      onToggleFavorite: (item) => unawaited(_controller.toggleFavorite(item)),
      hitTester: _wallHitTester,
      tagCounts: _tagCounts(),
      mono: _controller.mono,
      sidebarWidth: _controller.sidebarCollapsed ? 52 : 156,
      rootsEmpty: rootsEmpty,
      filterActive: filterActive,
      errorMessage: _controller.items.isEmpty
          ? _controller.errorMessage
          : null,
      onAddFolder: () => unawaited(_addLocalFolder()),
      onOpenSettings: _controller.openSettings,
      onClearFilters: () => unawaited(_controller.clearFiltersAndSort()),
      onRetry: () => unawaited(_controller.retryLoad()),
    );

    if (!widget.enableWindowChrome) return wall;

    return ContextMenuWidget(
      hitTestBehavior: HitTestBehavior.translucent,
      menuProvider: (request) {
        final item =
            _wallHitTester.hitTestGlobal(request.location) ??
            _controller.selectedItem;
        if (item == null) return null;
        return buildItemMenu(
          item,
          controller: _controller,
          onOpenDetail: () => _openDetailFromMenu(item),
        );
      },
      child: wall,
    );
  }

  Map<String, int> _tagCounts() {
    final facets = _controller.summary?.tagFacets;
    if (facets == null || facets.isEmpty) return const <String, int>{};
    if (identical(facets, _tagCountsSource)) return _tagCountsCache;
    _tagCountsSource = facets;
    _tagCountsCache = <String, int>{
      for (final facet in facets) facet.name: facet.count,
    };
    return _tagCountsCache;
  }

  Widget _buildInspector() {
    if (!_controller.inspectorOpen) return const SizedBox.shrink();
    if (_controller.route.kind == AppRouteKind.detail &&
        _controller.immersive) {
      return const SizedBox.shrink();
    }
    return Positioned.fill(
      child: Stack(
        children: <Widget>[
          Positioned.fill(
            child: GestureDetector(
              key: const ValueKey<String>('inspector-scrim'),
              behavior: HitTestBehavior.opaque,
              onTap: _controller.closeInspector,
              child: const ColoredBox(color: Color(0x75040406)),
            ),
          ),
          Positioned(
            top: 0,
            right: 0,
            bottom: 0,
            child: TweenAnimationBuilder<double>(
              tween: Tween<double>(begin: 0, end: 1),
              duration: const Duration(milliseconds: 200),
              curve: Curves.easeOutCubic,
              builder: (context, value, child) {
                return FractionalTranslation(
                  translation: Offset(1 - value, 0),
                  child: Opacity(opacity: value, child: child),
                );
              },
              child: InspectorPanel(
                controller: _controller,
                onToggleFullscreen: () => unawaited(_toggleFullscreen()),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildToast() {
    final message = _controller.toastMessage;
    if (message == null || message.isEmpty) return const SizedBox.shrink();
    return Positioned(
      right: _controller.inspectorOpen ? kInspectorWidth + 18 : 18,
      bottom: _statusPillVisible ? 72 : 18,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 430),
        child: FrostedSurface(
          borderRadius: const BorderRadius.all(Radius.circular(12)),
          padding: const EdgeInsets.fromLTRB(14, 9, 9, 9),
          boxShadow: const <BoxShadow>[
            BoxShadow(
              color: Color(0x66000000),
              blurRadius: 22,
              offset: Offset(0, 8),
            ),
          ],
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              const Icon(
                Icons.info_outline_rounded,
                size: 15,
                color: KanalibColors.accent,
              ),
              const SizedBox(width: 8),
              Flexible(
                child: Text(
                  message,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: KanalibColors.ink,
                    fontSize: 11.5,
                  ),
                ),
              ),
              if (_controller.canUndo) ...<Widget>[
                const SizedBox(width: 8),
                TextButton(
                  onPressed: () => unawaited(_controller.undo()),
                  style: TextButton.styleFrom(
                    foregroundColor: KanalibColors.accent,
                    minimumSize: const Size(0, 26),
                    padding: const EdgeInsets.symmetric(horizontal: 8),
                    textStyle: const TextStyle(
                      fontSize: 10.5,
                      fontWeight: FontWeight.w700,
                    ),
                  ),
                  child: const Text('撤销'),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }

  bool get _statusPillVisible {
    if (_controller.taggingOpen ||
        _controller.tagVocabOpen ||
        _controller.importLabOpen) {
      return false;
    }
    final snapshot = _controller.statusSnapshot;
    if (snapshot == null) return false;
    return snapshot.scanning ||
        (snapshot.lastError?.trim().isNotEmpty ?? false) ||
        (snapshot.pendingRestoreHint?.trim().isNotEmpty ?? false);
  }
}

String _stageKey(AppRoute route) {
  switch (route.kind) {
    case AppRouteKind.tags:
      return 'tags';
    case AppRouteKind.favs:
      return 'favs';
    case AppRouteKind.ratings:
      return 'ratings';
    case AppRouteKind.groups:
      return 'groups';
    case AppRouteKind.wall:
      return 'wall';
    case AppRouteKind.tag:
      return 'tag:${route.arg}';
    case AppRouteKind.fav:
      return 'fav';
    case AppRouteKind.rating:
      return 'rating:${route.arg}';
    case AppRouteKind.group:
      return 'group:${route.arg}';
    case AppRouteKind.detail:
      return 'detail';
  }
}

@immutable
class _WallCameraSnapshot {
  const _WallCameraSnapshot({
    required this.origin,
    required this.x,
    required this.y,
    required this.zoom,
  });

  final Offset origin;
  final double x;
  final double y;
  final double zoom;
}

int? _starForKey(LogicalKeyboardKey key) {
  if (key == LogicalKeyboardKey.digit0 || key == LogicalKeyboardKey.numpad0) {
    return 0;
  }
  if (key == LogicalKeyboardKey.digit1 || key == LogicalKeyboardKey.numpad1) {
    return 1;
  }
  if (key == LogicalKeyboardKey.digit2 || key == LogicalKeyboardKey.numpad2) {
    return 2;
  }
  if (key == LogicalKeyboardKey.digit3 || key == LogicalKeyboardKey.numpad3) {
    return 3;
  }
  if (key == LogicalKeyboardKey.digit4 || key == LogicalKeyboardKey.numpad4) {
    return 4;
  }
  if (key == LogicalKeyboardKey.digit5 || key == LogicalKeyboardKey.numpad5) {
    return 5;
  }
  return null;
}
