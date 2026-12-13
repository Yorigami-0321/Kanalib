import 'dart:async';
import 'dart:collection';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../theme/kanalib_theme.dart';
import '../views/web_parity_format.dart';
import 'camera_controller.dart';
import 'image_pool.dart';
import 'world_layout.dart';

typedef WallItemOverlayBuilder = Widget? Function(
  BuildContext context,
  WallItemDto item,
  int index,
  TileRect rect,
);

const ColorFilter _monoFilter = ColorFilter.matrix(<double>[
  0.2126,
  0.7152,
  0.0722,
  0,
  0,
  0.2126,
  0.7152,
  0.0722,
  0,
  0,
  0.2126,
  0.7152,
  0.0722,
  0,
  0,
  0,
  0,
  0,
  1,
  0,
]);

/// Shell-owned handle for hit-testing the currently mounted wall.
class WallHitTester {
  InfiniteWallWidgetState? _state;

  WallItemDto? hitTestGlobal(Offset globalPosition) =>
      _state?.hitTestGlobal(globalPosition);

  bool clearFocus() => _state?.clearFocus() ?? false;

  void _attach(InfiniteWallWidgetState state) => _state = state;

  void _detach(InfiniteWallWidgetState state) {
    if (identical(_state, state)) _state = null;
  }
}

/// A 120Hz-capable infinite photo wall drawn on a single [CustomPaint].
///
/// Panning and zooming only notify the painter via [CustomPaint.repaint], so
/// the widget tree is not rebuilt per frame.
class InfiniteWallWidget extends StatefulWidget {
  const InfiniteWallWidget({
    super.key,
    required this.items,
    required this.controller,
    required this.imagePool,
    required this.onSelect,
    required this.onOpenDetail,
    required this.onLoadMore,
    this.hasMore = false,
    this.infinite = true,
    this.selectedPath,
    this.onContextMenu,
    this.onToggleFavorite,
    this.hitTester,
    this.itemBuilderOverlay,
    this.worldSeed = 7,
    this.openOnSingleClick = false,
    this.tagCounts = const <String, int>{},
    this.mono = false,
    this.suspended = false,
    this.sidebarWidth = 0,
    this.rootsEmpty = false,
    this.filterActive = false,
    this.errorMessage,
    this.onAddFolder,
    this.onOpenSettings,
    this.onClearFilters,
    this.onRetry,
  });

  final List<WallItemDto> items;
  final WallCameraController controller;
  final WallImagePool imagePool;
  final bool infinite;
  final bool hasMore;
  final String? selectedPath;
  final ValueChanged<WallItemDto> onSelect;
  final void Function(WallItemDto item, int index, TileRect rect) onOpenDetail;
  final VoidCallback onLoadMore;
  final void Function(WallItemDto item, Offset globalPosition)? onContextMenu;
  final ValueChanged<WallItemDto>? onToggleFavorite;
  final WallHitTester? hitTester;
  final WallItemOverlayBuilder? itemBuilderOverlay;
  final int worldSeed;
  final Map<String, int> tagCounts;

  /// When true a single click opens detail; otherwise it only selects.
  final bool openOnSingleClick;
  final bool mono;

  /// While true (detail is covering the wall) the zoom tier is frozen and no
  /// new decodes are requested from [imagePool].
  final bool suspended;

  /// Width of the shell sidebar so focused cards/tooltips stay clear of it.
  final double sidebarWidth;
  final bool rootsEmpty;
  final bool filterActive;
  final String? errorMessage;
  final VoidCallback? onAddFolder;
  final VoidCallback? onOpenSettings;
  final VoidCallback? onClearFilters;
  final VoidCallback? onRetry;

  @override
  State<InfiniteWallWidget> createState() => InfiniteWallWidgetState();
}

class InfiniteWallWidgetState extends State<InfiniteWallWidget>
    with TickerProviderStateMixin {
  static const double _infiniteCellWidth = 1160;
  static const double _infiniteCellHeight = 780;
  static const Duration _clickDisambiguation = Duration(milliseconds: 180);
  static const Duration _doubleClickWindow = Duration(milliseconds: 400);
  static const double _dragTolerance = 6;
  static const double _doubleClickDragTolerance = 12;
  static const int _infiniteLoadCap = 240;

  final ValueNotifier<_HoverInfo?> _hover = ValueNotifier<_HoverInfo?>(null);
  final FocusNode _focusNode = FocusNode(debugLabel: 'kanalib-wall');
  late final AnimationController _focusController;
  late final Animation<double> _focusAnimation;

  Size _size = Size.zero;
  int? _activePointer;
  Offset _downLocal = Offset.zero;
  Offset _lastLocal = Offset.zero;
  Duration _lastMoveAt = Duration.zero;
  Offset _flingVelocity = Offset.zero;
  bool _dragging = false;
  _TileHit? _downHit;
  Duration _lastClickAt = Duration.zero;
  String? _lastClickKey;
  Timer? _singleClickTimer;
  LaidTile? _pendingClickTile;

  WorldGeometry _geometry = WorldGeometry.empty;
  List<WallItemDto>? _geometryItems;
  int _geometryLength = -1;
  double _geometryWidth = -1;
  double _finiteHeight = 0;

  final Map<String, List<LaidTile>> _cellCache = <String, List<LaidTile>>{};
  List<WallItemDto>? _cellItems;
  String _cellSpecKey = '';

  final LinkedHashMap<String, _MetaEntry> _metaCache =
      LinkedHashMap<String, _MetaEntry>();
  final LinkedHashMap<String, TextPainter> _painterCache =
      LinkedHashMap<String, TextPainter>();
  Map<String, int>? _metaTagCounts;
  static const int _maxMetaCache = 4096;
  static const int _maxPainterCache = 512;

  final Paint _backgroundPaint = Paint();
  final Paint _cardPaint = Paint();
  final Paint _hairlinePaint = Paint()
    ..style = PaintingStyle.stroke
    ..strokeWidth = 1;
  final Paint _selectionPaint = Paint()..style = PaintingStyle.stroke;
  final Paint _chipBackgroundPaint = Paint();
  final Paint _captionShadePaint = Paint();
  final Paint _coverPaint = Paint()..filterQuality = FilterQuality.medium;
  final Paint _focusScrimPaint = Paint();
  final Paint _focusShadowPaint = Paint()
    ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 26);
  final Paint _peekShadowPaint = Paint();
  final Paint _peekFillPaint = Paint();
  final Paint _hairlineStrongPaint = Paint()
    ..style = PaintingStyle.stroke
    ..strokeWidth = 1;
  final Paint _pillFillPaint = Paint();

  static final RegExp _underscores = RegExp(r'_+');
  static final RegExp _whitespace = RegExp(r'\s+');
  static const List<String> _tagPriority = <String>[
    'character',
    'copyright',
    'artist',
    'general',
    'manual',
  ];

  int _lastLoadLength = -1;
  DateTime? _lastLoadAt;
  bool _ownsTicker = false;
  bool _showGestureHint = true;
  Timer? _gestureHintTimer;

  bool _trackpadActive = false;
  double _trackpadScale = 1;
  String? _frozenTier;

  String? _focusedCellKey;
  WallItemDto? _focusedItem;
  LaidTile? _focusedTile;
  bool _summaryVisible = false;

  String? get focusedCellKey => _focusedCellKey;
  WallItemDto? get focusedItem => _focusedItem;
  bool get summaryVisible => _summaryVisible;
  double get focusProgress => _focusAnimation.value;
  TileRect? get focusedDisplayRect {
    if (_focusedCellKey == null || _size.isEmpty) return null;
    final tile = _findFocusedTile(_modelFor(_size));
    if (tile == null) return null;
    return focusCardTransform(
      _screenRect(tile, _size),
      _size,
      progress: _focusAnimation.value,
      leftInset: _leftInset,
    ).rect;
  }

  @override
  void initState() {
    super.initState();
    _focusController = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 260),
    );
    _focusAnimation = CurvedAnimation(
      parent: _focusController,
      curve: Curves.easeOutCubic,
      reverseCurve: Curves.easeInCubic,
    );
    widget.hitTester?._attach(this);
    _attachTickerIfNeeded();
    widget.controller.addListener(_onCameraChanged);
    _gestureHintTimer = Timer(const Duration(seconds: 7), () {
      if (!mounted) return;
      setState(() => _showGestureHint = false);
    });
  }

  @override
  void didUpdateWidget(covariant InfiniteWallWidget oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.hitTester != widget.hitTester) {
      oldWidget.hitTester?._detach(this);
      widget.hitTester?._attach(this);
    }
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_onCameraChanged);
      if (_ownsTicker) {
        oldWidget.controller.detachTicker(this);
        _ownsTicker = false;
      }
      _attachTickerIfNeeded();
      widget.controller.addListener(_onCameraChanged);
    }
    if (oldWidget.suspended != widget.suspended) {
      if (widget.suspended) {
        _frozenTier = quantizeTier(widget.controller.zoom);
      } else {
        _frozenTier = null;
      }
    }
    final itemsChanged =
        !identical(oldWidget.items, widget.items) ||
        oldWidget.items.length != widget.items.length;
    final tagCountsChanged =
        !identical(oldWidget.tagCounts, widget.tagCounts) &&
        !_sameTagCounts(oldWidget.tagCounts, widget.tagCounts);
    if (itemsChanged || tagCountsChanged) {
      _metaCache.clear();
      _metaTagCounts = widget.tagCounts;
    }
    if (itemsChanged) {
      final appendOnly =
          _useInfinite &&
          _isAppendOnly(oldWidget.items, widget.items);
      if (appendOnly) {
        _cellItems = widget.items;
      } else {
        _cellCache.clear();
        _cellSpecKey = '';
        _cellItems = null;
      }
      _geometryItems = null;
      _geometryLength = -1;
      widget.controller.configure(
        viewport: _size.isEmpty ? null : _size,
        infinite: _useInfinite,
      );
      SchedulerBinding.instance.scheduleFrame();
      final focused = _focusedItem;
      if (focused != null &&
          !widget.items.any((item) => item.path == focused.path)) {
        _focusedCellKey = null;
        _focusedItem = null;
        _focusedTile = null;
        _summaryVisible = false;
        _focusController.value = 0;
      }
    }
  }

  /// True when [next] only appends tiles after [previous] without reordering.
  bool _isAppendOnly(List<WallItemDto> previous, List<WallItemDto> next) {
    if (next.length <= previous.length) return false;
    for (var index = 0; index < previous.length; index += 1) {
      if (previous[index].path != next[index].path) return false;
    }
    return true;
  }

  @override
  void dispose() {
    widget.hitTester?._detach(this);
    widget.controller.removeListener(_onCameraChanged);
    if (_ownsTicker) {
      widget.controller.detachTicker(this);
      _ownsTicker = false;
    }
    _gestureHintTimer?.cancel();
    _singleClickTimer?.cancel();
    _focusController.dispose();
    _hover.dispose();
    _focusNode.dispose();
    for (final painter in _painterCache.values) {
      painter.dispose();
    }
    _painterCache.clear();
    _metaCache.clear();
    super.dispose();
  }

  void _attachTickerIfNeeded() {
    if (widget.controller.hasTicker) return;
    widget.controller.attachTicker(this);
    _ownsTicker = true;
  }

  void _onCameraChanged() {
    _maybeLoadMore();
  }

  void _maybeLoadMore() {
    if (!mounted || _size.isEmpty || !widget.hasMore) return;
    if (widget.suspended) return;
    if (_useInfinite && widget.items.length >= _infiniteLoadCap) return;
    final now = DateTime.now();
    final throttled =
        _lastLoadLength == widget.items.length &&
        _lastLoadAt != null &&
        now.difference(_lastLoadAt!) < const Duration(milliseconds: 800);
    if (throttled) return;
    if (_useInfinite) {
      _lastLoadLength = widget.items.length;
      _lastLoadAt = now;
      widget.onLoadMore();
      return;
    }
    if (_finiteHeight <= 0) return;
    final zoom = widget.controller.zoom;
    if (zoom <= 0) return;
    final bottom = (widget.controller.y + _size.height) / zoom;
    if (bottom <= _finiteHeight - 900) return;
    _lastLoadLength = widget.items.length;
    _lastLoadAt = now;
    widget.onLoadMore();
  }

  bool get _useInfinite => widget.infinite && widget.items.length >= 8;

  /// Safe left inset so focused cards, summaries and tooltips never sit under
  /// the 156px sidebar.
  double get _leftInset => math.max(0.0, widget.sidebarWidth) + 16;

  _WallModel _modelFor(Size size) {
    final controller = widget.controller;
    if (_useInfinite) {
      const cellWidth = _infiniteCellWidth;
      const cellHeight = _infiniteCellHeight;
      controller.configure(
        viewport: size,
        infinite: true,
        cellSize: Size(cellWidth, cellHeight),
      );
      _finiteHeight = 0;
      final zoom = controller.zoom;
      final view = TileRect(
        x: controller.x / zoom + controller.origin.dx,
        y: controller.y / zoom + controller.origin.dy,
        w: size.width / zoom,
        h: size.height / zoom,
      );
      final margin = zoom < 0.65 ? 0.12 : 0.35;
      final padding = math.min(cellWidth, cellHeight) * margin;
      final spec = CellSpec(
        items: widget.items,
        seed: widget.worldSeed,
        cellWidth: cellWidth,
        cellHeight: cellHeight,
        gap: WallCameraDefaults.gap,
      );
      final specKey =
          '${spec.seed}|${spec.cellWidth}|${spec.cellHeight}|';
      if (!identical(_cellItems, widget.items) || _cellSpecKey != specKey) {
        _cellCache.clear();
        _cellItems = widget.items;
        _cellSpecKey = specKey;
      }
      final tiles = cellTilesInView(
        spec,
        view,
        padding: padding,
        cache: _cellCache,
      );
      while (_cellCache.length > 256) {
        _cellCache.remove(_cellCache.keys.first);
      }
      return _WallModel(size: size, infinite: true, tiles: tiles);
    }

    controller.configure(
      viewport: size,
      infinite: false,
      origin: Offset.zero,
      leftInset: _leftInset,
    );
    final worldWidth = math.max(1180.0, size.width * 1.28);
    if (!identical(_geometryItems, widget.items) ||
        _geometryLength != widget.items.length ||
        _geometryWidth != worldWidth) {
      _geometryItems = widget.items;
      _geometryLength = widget.items.length;
      _geometryWidth = worldWidth;
      _geometry = measureWorld(
        widget.items,
        WorldOptions(
          width: worldWidth,
          gap: WallCameraDefaults.gap,
          targetHeight: WallCameraDefaults.targetRowHeight,
        ),
      );
    }
    _finiteHeight = _geometry.height;
    controller.configure(
      viewport: size,
      worldSize: Size(worldWidth, _geometry.height),
      infinite: false,
      origin: Offset.zero,
      leftInset: _leftInset,
    );
    final zoom = controller.zoom;
    final view = TileRect(
      x: 0,
      y: controller.y / zoom,
      w: worldWidth,
      h: size.height / zoom,
    );
    final tiles = layoutWorldInView(
      widget.items,
      WorldOptions(
        width: worldWidth,
        gap: WallCameraDefaults.gap,
        targetHeight: WallCameraDefaults.targetRowHeight,
      ),
      _geometry,
      view,
      overscan: overscanForZoom(zoom, false),
    );
    return _WallModel(
      size: size,
      infinite: false,
      tiles: tiles,
      worldHeight: _geometry.height,
    );
  }

  TileRect _screenRect(LaidTile tile, Size size) {
    final zoom = widget.controller.zoom;
    final rect = tile.rect;
    return TileRect(
      x:
          (rect.x - widget.controller.origin.dx) * zoom -
          widget.controller.x +
          widget.controller.bounceX,
      y:
          (rect.y - widget.controller.origin.dy) * zoom -
          widget.controller.y +
          widget.controller.bounceY,
      w: rect.w * zoom,
      h: rect.h * zoom,
    );
  }

  _TileHit? _hitTest(Offset local, Size size) {
    final controller = widget.controller;
    final zoom = controller.zoom;
    if (zoom <= 0) return null;
    final model = _modelFor(size);
    final focused = _findFocusedTile(model);
    final focusValue = _focusAnimation.value;
    if (focused != null && focusValue > 0.01) {
      final base = _screenRect(focused, size);
      final lifted = focusCardTransform(
        base,
        size,
        progress: focusValue,
        leftInset: _leftInset,
      ).rect;
      if (lifted.contains(local.dx, local.dy)) {
        return _TileHit(focused, lifted);
      }
    }
    final worldX =
        (local.dx - controller.bounceX + controller.x) / zoom +
        controller.origin.dx;
    final worldY =
        (local.dy - controller.bounceY + controller.y) / zoom +
        controller.origin.dy;
    for (var index = model.tiles.length - 1; index >= 0; index -= 1) {
      final tile = model.tiles[index];
      if (tile.rect.contains(worldX, worldY)) {
        return _TileHit(tile, _screenRect(tile, size));
      }
    }
    return null;
  }

  /// Hit-tests [globalPosition] and selects the tile under the pointer.
  ///
  /// Used by the native context-menu provider so right-click never relies on
  /// selection having happened in a previous pointer event.
  WallItemDto? hitTestGlobal(Offset globalPosition) {
    if (!mounted || _size.isEmpty) return null;
    final box = context.findRenderObject() as RenderBox?;
    if (box == null || !box.hasSize) return null;
    final hit = _hitTest(box.globalToLocal(globalPosition), _size);
    if (hit == null) return null;
    widget.onSelect(hit.tile.item);
    return hit.tile.item;
  }

  LaidTile? _findFocusedTile(_WallModel model) {
    final key = _focusedCellKey;
    if (key != null) {
      for (final tile in model.tiles) {
        if (tile.cellKey == key) return tile;
      }
    }
    final item = _focusedItem;
    if (item == null) return null;
    for (final tile in model.tiles) {
      if (tile.item.path == item.path) return tile;
    }
    return _focusedTile;
  }

  void _focusTile(LaidTile tile) {
    if (_size.isEmpty) return;
    final changed = _focusedCellKey != tile.cellKey;
    _focusedCellKey = tile.cellKey;
    _focusedItem = tile.item;
    _focusedTile = tile;
    if (changed) _summaryVisible = false;
    widget.controller.focusOnRect(tile.rect, leftInset: _leftInset);
    _focusController.forward(from: changed ? 0 : _focusController.value);
    setState(() {});
  }

  void _exitFocus() {
    if (_focusedCellKey == null) return;
    _summaryVisible = false;
    setState(() {});
    _focusController.reverse().whenComplete(() {
      if (!mounted || _focusController.value > 0.001) return;
      setState(() {
        _focusedCellKey = null;
        _focusedItem = null;
        _focusedTile = null;
      });
    });
  }

  /// Lets the desktop shell route Escape to an active focus before clearing
  /// the wall selection.
  bool clearFocus() {
    if (_focusedCellKey == null) return false;
    _exitFocus();
    return true;
  }

  void _toggleSummary() {
    if (_focusedCellKey == null) {
      final path = widget.selectedPath;
      if (path == null || _size.isEmpty) return;
      final model = _modelFor(_size);
      for (final tile in model.tiles) {
        if (tile.item.path == path) {
          _focusTile(tile);
          break;
        }
      }
      if (_focusedCellKey == null) return;
    }
    setState(() => _summaryVisible = !_summaryVisible);
  }

  void _openFocusedDetail() {
    final tile = _focusedTile;
    if (tile == null) return;
    _clearFocusState();
    widget.onOpenDetail(tile.item, tile.index, tile.rect);
  }

  void _clearFocusState() {
    _singleClickTimer?.cancel();
    _singleClickTimer = null;
    _pendingClickTile = null;
    if (_focusedCellKey == null &&
        _focusedItem == null &&
        _focusedTile == null &&
        !_summaryVisible &&
        _focusController.value == 0) {
      return;
    }
    _focusedCellKey = null;
    _focusedItem = null;
    _focusedTile = null;
    _summaryVisible = false;
    _focusController.value = 0;
  }

  void _onPointerDown(PointerDownEvent event) {
    _focusNode.requestFocus();
    final size = _size;
    if (size.isEmpty) return;
    final hit = _hitTest(event.localPosition, size);
    if (event.buttons & kSecondaryMouseButton != 0) {
      if (hit != null) {
        widget.onSelect(hit.tile.item);
        widget.onContextMenu?.call(hit.tile.item, event.position);
      }
      return;
    }
    if (event.buttons & kPrimaryMouseButton == 0) return;
    _activePointer = event.pointer;
    _downLocal = event.localPosition;
    _lastLocal = event.localPosition;
    _lastMoveAt = event.timeStamp;
    _flingVelocity = Offset.zero;
    _dragging = false;
    _downHit = hit;
  }

  void _onPointerMove(PointerMoveEvent event) {
    if (event.pointer != _activePointer) return;
    final local = event.localPosition;
    final total = local - _downLocal;
    final doubleClickWindow =
        _lastClickAt != Duration.zero &&
        event.timeStamp - _lastClickAt <= _doubleClickWindow;
    final tolerance = doubleClickWindow
        ? _doubleClickDragTolerance
        : _dragTolerance;
    if (!_dragging && total.distance > tolerance) {
      _singleClickTimer?.cancel();
      _singleClickTimer = null;
      _pendingClickTile = null;
      _dragging = true;
      _hover.value = null;
      _exitFocus();
    }
    if (!_dragging) return;
    final delta = local - _lastLocal;
    final elapsed = event.timeStamp - _lastMoveAt;
    final seconds = math.max(0.001, elapsed.inMicroseconds / 1000000.0);
    final instant = Offset(-delta.dx / seconds, -delta.dy / seconds);
    final blended = _flingVelocity * 0.35 + instant * 0.65;
    final speed = blended.distance;
    _flingVelocity = speed > 5500.0 ? blended * (5500.0 / speed) : blended;
    _lastMoveAt = event.timeStamp;
    _lastLocal = local;
    widget.controller.panBy(-delta);
  }

  void _onPointerUp(PointerUpEvent event) {
    if (event.pointer != _activePointer) return;
    final wasDragging = _dragging;
    final now = event.timeStamp;
    final recent = now - _lastMoveAt <= const Duration(milliseconds: 80);
    _activePointer = null;
    _dragging = false;
    if (wasDragging) {
      if (recent && _flingVelocity.distance >= 15) {
        widget.controller.fling(_flingVelocity);
      }
      return;
    }
    final hit = _downHit;
    _downHit = null;
    if (hit == null) {
      _singleClickTimer?.cancel();
      _singleClickTimer = null;
      _pendingClickTile = null;
      _exitFocus();
      return;
    }
    final sameTile =
        _lastClickKey == hit.tile.cellKey &&
        now - _lastClickAt <= _doubleClickWindow;
    widget.onSelect(hit.tile.item);
    final alreadyFocused = _focusedCellKey == hit.tile.cellKey;
    if (sameTile || alreadyFocused || widget.openOnSingleClick) {
      _singleClickTimer?.cancel();
      _singleClickTimer = null;
      _pendingClickTile = null;
      _lastClickAt = Duration.zero;
      _lastClickKey = null;
      _clearFocusState();
      widget.onOpenDetail(hit.tile.item, hit.tile.index, hit.tile.rect);
      return;
    }
    _lastClickAt = now;
    _lastClickKey = hit.tile.cellKey;
    _singleClickTimer?.cancel();
    _pendingClickTile = hit.tile;
    _singleClickTimer = Timer(_clickDisambiguation, () {
      _singleClickTimer = null;
      final pending = _pendingClickTile;
      _pendingClickTile = null;
      if (!mounted || pending == null) return;
      _focusTile(pending);
    });
  }

  void _onPointerCancel(PointerCancelEvent event) {
    if (event.pointer != _activePointer) return;
    _activePointer = null;
    _dragging = false;
    _downHit = null;
    _singleClickTimer?.cancel();
    _singleClickTimer = null;
    _pendingClickTile = null;
  }

  void _onPointerSignal(PointerSignalEvent event) {
    if (event is! PointerScrollEvent) return;
    _focusNode.requestFocus();
    final delta = event.scrollDelta;
    if (delta.dx.abs() < 0.01 && delta.dy.abs() < 0.01) return;
    _exitFocus();
    final control =
        HardwareKeyboard.instance.isControlPressed ||
        HardwareKeyboard.instance.isMetaPressed;
    if (control) {
      final factor = math.exp(-delta.dy * 0.0022);
      widget.controller.zoomAt(event.localPosition, factor);
      return;
    }
    final shift = HardwareKeyboard.instance.isShiftPressed;
    widget.controller.panBy(shift ? Offset(delta.dy + delta.dx, 0) : delta);
  }

  void _onPointerPanZoomStart(PointerPanZoomStartEvent event) {
    _focusNode.requestFocus();
    _trackpadActive = true;
    _trackpadScale = 1;
    _hover.value = null;
    _exitFocus();
  }

  void _onPointerPanZoomUpdate(PointerPanZoomUpdateEvent event) {
    if (!_trackpadActive) return;
    final pan = event.localPanDelta;
    if (pan.dx.abs() > 0.01 || pan.dy.abs() > 0.01) {
      widget.controller.panBy(pan);
    }
    final scale = event.scale;
    if (scale.isFinite && scale > 0) {
      final factor = scale / _trackpadScale;
      _trackpadScale = scale;
      if ((factor - 1).abs() > 0.001) {
        widget.controller.zoomAt(event.localPosition, factor);
      }
    }
  }

  void _onPointerPanZoomEnd(PointerPanZoomEndEvent event) {
    _trackpadActive = false;
    _trackpadScale = 1;
  }

  void _onHover(PointerHoverEvent event) {
    if (_dragging) return;
    final hit = _hitTest(event.localPosition, _size);
    if (hit == null) {
      if (_hover.value != null) _hover.value = null;
      return;
    }
    _hover.value = _HoverInfo(hit.tile, event.localPosition);
  }

  void _onExit(PointerExitEvent event) {
    _hover.value = null;
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    final controller = widget.controller;
    if (key == LogicalKeyboardKey.escape) {
      if (event is! KeyDownEvent) return KeyEventResult.handled;
      _hover.value = null;
      if (_focusedCellKey != null) {
        _exitFocus();
        return KeyEventResult.handled;
      }
      return KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.space) {
      if (event is! KeyDownEvent) return KeyEventResult.handled;
      _toggleSummary();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      if (event is! KeyDownEvent) return KeyEventResult.handled;
      _openKeyboardSelection();
      return KeyEventResult.handled;
    }
    final control =
        HardwareKeyboard.instance.isControlPressed ||
        HardwareKeyboard.instance.isMetaPressed;
    if (control &&
        (key == LogicalKeyboardKey.digit0 ||
            key == LogicalKeyboardKey.numpad0)) {
      if (event is! KeyDownEvent) return KeyEventResult.handled;
      controller.zoomReset();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.equal ||
        key == LogicalKeyboardKey.add ||
        key == LogicalKeyboardKey.numpadAdd) {
      if (event is! KeyDownEvent) return KeyEventResult.handled;
      _exitFocus();
      controller.zoomBy(1.15);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.minus ||
        key == LogicalKeyboardKey.numpadSubtract) {
      if (event is! KeyDownEvent) return KeyEventResult.handled;
      _exitFocus();
      controller.zoomBy(1 / 1.15);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.home) {
      if (event is! KeyDownEvent) return KeyEventResult.handled;
      _exitFocus();
      controller.goHome();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.keyR) {
      if (event is! KeyDownEvent) return KeyEventResult.handled;
      _exitFocus();
      controller.jumpRandom(
        widget.worldSeed ^ DateTime.now().millisecondsSinceEpoch,
      );
      return KeyEventResult.handled;
    }
    const pan = 120.0;
    if (key == LogicalKeyboardKey.arrowLeft) {
      _exitFocus();
      controller.panBy(const Offset(-pan, 0));
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowRight) {
      _exitFocus();
      controller.panBy(const Offset(pan, 0));
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowUp) {
      _exitFocus();
      controller.panBy(const Offset(0, -pan));
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowDown) {
      _exitFocus();
      controller.panBy(const Offset(0, pan));
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  void _openKeyboardSelection() {
    if (_size.isEmpty) return;
    final model = _modelFor(_size);
    if (_focusedCellKey != null) {
      final focused = _findFocusedTile(model);
      if (focused != null) {
        _clearFocusState();
        widget.onOpenDetail(focused.item, focused.index, focused.rect);
        return;
      }
    }
    final hovered = _hover.value?.tile;
    LaidTile? selected;
    if (hovered != null) {
      selected = hovered;
    } else if (widget.selectedPath != null) {
      for (final tile in model.tiles) {
        if (tile.item.path == widget.selectedPath) {
          selected = tile;
          break;
        }
      }
    }
    if (selected != null) {
      _clearFocusState();
      widget.onOpenDetail(selected.item, selected.index, selected.rect);
      return;
    }
    final path = widget.selectedPath;
    if (path == null) return;
    for (var index = 0; index < widget.items.length; index += 1) {
      final item = widget.items[index];
      if (item.path == path) {
        final zoom = widget.controller.zoom;
        final view = TileRect(
          x: widget.controller.x / zoom + widget.controller.origin.dx,
          y: widget.controller.y / zoom + widget.controller.origin.dy,
          w: _size.width / zoom,
          h: _size.height / zoom,
        );
        widget.onOpenDetail(item, index, view);
        return;
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final viewport = constraints.biggest;
        _size = viewport;
        final model = _modelFor(viewport);
        WidgetsBinding.instance.addPostFrameCallback((_) => _maybeLoadMore());
        final repaint = Listenable.merge(<Listenable>[
          widget.controller,
          widget.imagePool,
          _hover,
          _focusAnimation,
        ]);
        final overlay = widget.itemBuilderOverlay;
        return Stack(
          fit: StackFit.expand,
          children: <Widget>[
            Focus(
              focusNode: _focusNode,
              onKeyEvent: _onKey,
              child: MouseRegion(
                cursor: SystemMouseCursors.grab,
                opaque: true,
                onHover: _onHover,
                onExit: _onExit,
                child: Listener(
                  behavior: HitTestBehavior.opaque,
                  onPointerDown: _onPointerDown,
                  onPointerMove: _onPointerMove,
                  onPointerUp: _onPointerUp,
                  onPointerCancel: _onPointerCancel,
                  onPointerSignal: _onPointerSignal,
                  onPointerPanZoomStart: _onPointerPanZoomStart,
                  onPointerPanZoomUpdate: _onPointerPanZoomUpdate,
                  onPointerPanZoomEnd: _onPointerPanZoomEnd,
                  child: RepaintBoundary(
                    child: CustomPaint(
                      painter: _WallPainter(
                        state: this,
                        repaint: repaint,
                        viewport: viewport,
                        items: widget.items,
                        focusedCellKey: _focusedCellKey,
                        infinite: _useInfinite,
                        worldSeed: widget.worldSeed,
                        tagCounts: widget.tagCounts,
                        mono: widget.mono,
                      ),
                      size: Size.infinite,
                    ),
                  ),
                ),
              ),
            ),
            if (overlay != null)
              ValueListenableBuilder<_HoverInfo?>(
                valueListenable: _hover,
                builder: (context, hover, _) {
                  if (hover == null || _focusedCellKey != null) {
                    return const SizedBox.shrink();
                  }
                  final rect = _screenRect(hover.tile, _size);
                  return Positioned(
                    left: rect.x,
                    top: rect.y,
                    width: rect.w,
                    height: rect.h,
                    child: IgnorePointer(
                      child:
                          overlay(
                            context,
                            hover.tile.item,
                            hover.tile.index,
                            rect,
                          ) ??
                          const SizedBox.shrink(),
                    ),
                  );
                },
              ),
            _buildFocusOverlay(model),
            if (widget.items.isEmpty)
              _EmptyWall(
                rootsEmpty: widget.rootsEmpty,
                filterActive: widget.filterActive,
                errorMessage: widget.errorMessage,
                onAddFolder: widget.onAddFolder,
                onOpenSettings: widget.onOpenSettings,
                onClearFilters: widget.onClearFilters,
                onRetry: widget.onRetry,
              )
            else if (model.tiles.isEmpty)
              const IgnorePointer(child: _EmptyWall(hint: '正在计算可见卡片…')),
            if (widget.items.isNotEmpty)
              Positioned(
                right: 18,
                bottom: 18,
                child: IgnorePointer(
                  child: AnimatedOpacity(
                    duration: const Duration(milliseconds: 600),
                    opacity: _showGestureHint ? 1 : 0,
                    child: const _GestureHint(),
                  ),
                ),
              ),
          ],
        );
      },
    );
  }

  Widget _buildFocusOverlay(_WallModel model) {
    if (_focusedCellKey == null) return const SizedBox.shrink();
    return AnimatedBuilder(
      animation: Listenable.merge(<Listenable>[
        _focusAnimation,
        widget.controller,
      ]),
      builder: (context, _) {
        final tile = _findFocusedTile(model);
        if (tile == null || _size.isEmpty) return const SizedBox.shrink();
        final progress = _focusAnimation.value;
        if (progress <= 0.001) return const SizedBox.shrink();
        final rect = focusCardTransform(
          _screenRect(tile, _size),
          _size,
          progress: progress,
          leftInset: _leftInset,
        ).rect;
        if (_summaryVisible && progress > 0.72) {
          return _summaryOverlay(tile, rect);
        }
        if (progress < 0.78) return const SizedBox.shrink();
        final minLeft = math.max(8.0, _leftInset);
        final left = (rect.right - 38)
            .clamp(minLeft, math.max(minLeft, _size.width - 38))
            .toDouble();
        final top = (rect.y + 10)
            .clamp(8.0, math.max(8.0, _size.height - 38))
            .toDouble();
        return Positioned(
          left: left,
          top: top,
          child: _SummaryCircleButton(
            key: const ValueKey<String>('wall-focus-info'),
            icon: Icons.info_outline_rounded,
            tooltip: '概要',
            onTap: _toggleSummary,
          ),
        );
      },
    );
  }

  Widget _summaryOverlay(LaidTile tile, TileRect rect) {
    final item = tile.item;
    final title = _wallTitle(item);
    final inline = rect.w >= 240 && rect.h >= 190;
    if (inline) {
      return Positioned(
        left: rect.x,
        top: rect.y,
        width: rect.w,
        height: rect.h,
        child: GestureDetector(
          onTap: _openFocusedDetail,
          child: FrostedSurface(
            key: const ValueKey<String>('wall-summary-overlay'),
            borderRadius: const BorderRadius.all(Radius.circular(12)),
            blur: 18,
            tint: const Color(0xD90D0D11),
      borderColor: KanalibColors.hairlineStrong,
            boxShadow: const <BoxShadow>[
              BoxShadow(
                color: Color(0x99000000),
                blurRadius: 28,
                offset: Offset(0, 16),
              ),
            ],
            child: _SummaryContents(
              item: item,
              title: title,
              compact: false,
              onOpen: _openFocusedDetail,
              onClose: _toggleSummary,
            ),
          ),
        ),
      );
    }
    const width = 292.0;
    final minLeft = math.max(12.0, _leftInset);
    final left = (rect.centerX - width / 2)
        .clamp(minLeft, math.max(minLeft, _size.width - width - 12))
        .toDouble();
    final top = (rect.bottom + 10)
        .clamp(12.0, math.max(12.0, _size.height - 190))
        .toDouble();
    return Positioned(
      left: left,
      top: top,
      width: width,
      height: 176,
      child: FrostedSurface(
        key: const ValueKey<String>('wall-summary-quickpeek'),
        borderRadius: const BorderRadius.all(Radius.circular(12)),
        blur: 20,
        tint: const Color(0xF20D0D11),
        borderColor: KanalibColors.hairlineStrong,
        boxShadow: const <BoxShadow>[
          BoxShadow(
            color: Color(0x99000000),
            blurRadius: 24,
            offset: Offset(0, 12),
          ),
        ],
        child: Padding(
          padding: const EdgeInsets.fromLTRB(13, 10, 13, 12),
          child: _SummaryContents(
            item: item,
            title: title,
            compact: true,
            onOpen: _openFocusedDetail,
            onClose: _toggleSummary,
          ),
        ),
      ),
    );
  }

  void _paintWall(Canvas canvas, Size size) {
    _syncMemoCaches();
    final model = _modelFor(size);
    canvas.drawRect(
      Offset.zero & size,
      _backgroundPaint..color = KanalibColors.canvas,
    );
    if (widget.items.isEmpty) {
      return;
    }

    final controller = widget.controller;
    final zoom = controller.zoom;
    final viewport = Offset.zero & size;
    final focusedTile = _findFocusedTile(model);
    final focusValue = _focusAnimation.value;
    final tier = _frozenTier ?? quantizeTier(zoom);
    final request = !widget.suspended;
    final focused = focusedTile != null && focusValue > 0.001
        ? focusCardTransform(
            _screenRect(focusedTile, size),
            size,
            progress: focusValue,
            leftInset: _leftInset,
          )
        : null;
    for (final tile in model.tiles) {
      if (focused != null &&
          focusedTile != null &&
          tile.cellKey == focusedTile.cellKey) {
        continue;
      }
      final rect = _screenRect(tile, size);
      if (!rect.overlaps(
        TileRect(
          x: viewport.left,
          y: viewport.top,
          w: viewport.width,
          h: viewport.height,
        ),
      )) {
        continue;
      }
      final item = tile.item;
      const radius = Radius.circular(10);
      final rrect = RRect.fromRectAndRadius(
        Rect.fromLTWH(rect.x, rect.y, rect.w, rect.h),
        radius,
      );
      canvas.drawRRect(rrect, _cardPaint..color = KanalibColors.elevated);

      final image = widget.imagePool.getBestAvailable(
        item,
        tier,
        request: request,
      );
      if (image != null && image.width > 0 && image.height > 0) {
        canvas.save();
        canvas.clipRRect(rrect);
        _drawCover(canvas, image, rect);
        canvas.restore();
      }

      canvas.drawRRect(
        rrect.deflate(0.5),
        _hairlinePaint..color = KanalibColors.hairline.withValues(alpha: 0.55),
      );

      final isSelected =
          _focusedCellKey != null && _focusedCellKey == tile.cellKey;
      if (isSelected) {
        canvas.drawRRect(
          rrect.deflate(1),
          _selectionPaint
            ..strokeWidth = 2
            ..color = KanalibColors.accent,
        );
      }

      _paintCardInfo(canvas, rect, item);
    }

    if (focused != null && focusedTile != null) {
      _paintFocusScrim(canvas, size, focused);
      _paintFocusedCard(canvas, focusedTile, focused);
    }

    final hover = _hover.value;
    if (hover != null && focused == null) {
      _paintQuickPeek(canvas, size, hover);
    }
    _paintZoomPill(canvas, size);
  }

  void _paintFocusScrim(Canvas canvas, Size size, FocusCardTransform focused) {
    if (focused.dimOpacity <= 0.001) return;
    final rect = Rect.fromLTWH(
      focused.rect.x,
      focused.rect.y,
      focused.rect.w,
      focused.rect.h,
    );
    final hole = RRect.fromRectAndRadius(rect, const Radius.circular(12));
    final path = Path()
      ..fillType = PathFillType.evenOdd
      ..addRect(Offset.zero & size)
      ..addRRect(hole);
    canvas.drawPath(
      path,
      _focusScrimPaint
        ..color = Colors.black.withValues(alpha: focused.dimOpacity),
    );
  }

  void _paintFocusedCard(
    Canvas canvas,
    LaidTile tile,
    FocusCardTransform focused,
  ) {
    final rect = focused.rect;
    final rrect = RRect.fromRectAndRadius(
      Rect.fromLTWH(rect.x, rect.y, rect.w, rect.h),
      const Radius.circular(12),
    );
    canvas.drawRRect(
      rrect.shift(const Offset(0, 16)),
      _focusShadowPaint..color = Colors.black.withValues(alpha: 0.62),
    );
    canvas.drawRRect(rrect, _cardPaint..color = KanalibColors.elevated);
    canvas.save();
    canvas.clipRRect(rrect);
    final tier =
        _frozenTier ??
        quantizeTier(widget.controller.zoom * focused.scale);
    final image = widget.imagePool.getBestAvailable(
      tile.item,
      tier,
      request: !widget.suspended,
    );
    if (image != null && image.width > 0 && image.height > 0) {
      _drawCover(canvas, image, rect);
    }
    canvas.restore();

    canvas.drawRRect(
      rrect.deflate(0.8),
      _selectionPaint
        ..strokeWidth = 1.8
        ..color = KanalibColors.accent.withValues(alpha: 0.9),
    );
    canvas.drawRRect(
      rrect.inflate(3),
      _hairlineStrongPaint
        ..strokeWidth = 1
        ..color = KanalibColors.accent.withValues(alpha: 0.22),
    );
    if (!_summaryVisible) {
      _paintCardInfo(canvas, rect, tile.item);
    }
  }

  void _drawCover(Canvas canvas, ui.Image image, TileRect rect) {
    final iw = image.width.toDouble();
    final ih = image.height.toDouble();
    final scale = math.max(rect.w / iw, rect.h / ih);
    final sw = math.min(iw, rect.w / scale);
    final sh = math.min(ih, rect.h / scale);
    final src = Rect.fromLTWH((iw - sw) / 2, (ih - sh) / 2, sw, sh);
    final dst = Rect.fromLTWH(rect.x, rect.y, rect.w, rect.h);
    _coverPaint.colorFilter = widget.mono ? _monoFilter : null;
    canvas.drawImageRect(image, src, dst, _coverPaint);
  }

  void _paintCardInfo(Canvas canvas, TileRect rect, WallItemDto item) {
    final meta = _metaFor(item);
    if (rect.w >= 110) _paintPrimaryChip(canvas, rect, meta);
    if (rect.h >= 90) _paintCardCaption(canvas, rect, meta);
  }

  void _syncMemoCaches() {
    final counts = widget.tagCounts;
    if (identical(_metaTagCounts, counts)) return;
    final previous = _metaTagCounts;
    if (previous == null || !_sameTagCounts(previous, counts)) {
      _metaCache.clear();
    }
    _metaTagCounts = counts;
  }

  bool _sameTagCounts(Map<String, int> left, Map<String, int> right) {
    if (left.length != right.length) return false;
    for (final entry in left.entries) {
      if (right[entry.key] != entry.value) return false;
    }
    return true;
  }

  _CardMeta _metaFor(WallItemDto item) {
    final cached = _metaCache.remove(item.path);
    if (cached != null && cached.matches(item)) {
      _metaCache[item.path] = cached;
      return cached.meta;
    }
    final meta = _CardMeta(
      chipLabel: _buildChipLabel(item),
      title: _wallTitle(item),
      favorite: item.favorite,
      star: item.star,
    );
    _metaCache[item.path] = _MetaEntry(
      title: item.title,
      rating: item.rating,
      tagCount: item.tags.length,
      favorite: item.favorite,
      star: item.star,
      meta: meta,
    );
    while (_metaCache.length > _maxMetaCache) {
      _metaCache.remove(_metaCache.keys.first);
    }
    return meta;
  }

  String _buildChipLabel(WallItemDto item) {
    final tag = _primaryTag(item);
    if (tag == null) {
      return KanalibColors.ratingLabel(item.rating.trim());
    }
    final label = _chipTag(tag.name);
    final count = widget.tagCounts[tag.name];
    return count != null && count > 0 ? '$label · $count' : label;
  }

  void _paintPrimaryChip(Canvas canvas, TileRect rect, _CardMeta meta) {
    final inset = math.min(9.0, math.max(6.0, rect.w * 0.03));
    final label = meta.chipLabel;
    if (label.isEmpty) return;

    final maxTextWidth = math.max(8.0, rect.w - inset * 2 - 12);
    final fontSize = rect.w < 160 ? 8.0 : (rect.w < 260 ? 8.8 : 9.4);
    final painter = _textPainter(
      label,
      TextStyle(
        color: const Color(0xFFF4F4F7),
        fontSize: fontSize,
        fontWeight: FontWeight.w800,
        letterSpacing: 0.45,
        shadows: const <Shadow>[
          Shadow(blurRadius: 6, color: Color(0x99000000)),
        ],
      ),
      maxWidth: maxTextWidth,
      styleKey: 'chip-$fontSize',
    );
    final width = math.min(maxTextWidth + 12, painter.width + 12);
    final height = painter.height + 6;
    final rrect = RRect.fromRectAndRadius(
      Rect.fromLTWH(rect.x + inset, rect.y + inset, width, height),
      const Radius.circular(4),
    );
    canvas.drawRRect(
      rrect,
      _chipBackgroundPaint..color = const Color(0xAA101014),
    );
    painter.paint(canvas, Offset(rect.x + inset + 6, rect.y + inset + 3));
  }

  void _paintCardCaption(Canvas canvas, TileRect rect, _CardMeta meta) {
    final shadeHeight = math.min(44.0, math.max(30.0, rect.h * 0.46));
    final shade = Rect.fromLTWH(
      rect.x,
      rect.bottom - shadeHeight,
      rect.w,
      shadeHeight,
    );
    canvas.drawRect(
      shade,
      _captionShadePaint
        ..shader = ui.Gradient.linear(
          Offset(rect.x, shade.top),
          Offset(rect.x, shade.bottom),
          const <Color>[Color(0x0007070A), Color(0xCC07070A)],
        ),
    );

    final indicator = _indicatorPainter(meta);
    final indicatorWidth = indicator?.width ?? 0;
    final title = _textPainter(
      meta.title,
      const TextStyle(
        color: Color(0xFFF7F7FA),
        fontSize: 11.5,
        fontWeight: FontWeight.w600,
        shadows: <Shadow>[Shadow(blurRadius: 7, color: Color(0xCC000000))],
      ),
      maxWidth: math.max(
        12.0,
        rect.w - 20 - (indicatorWidth > 0 ? indicatorWidth + 10 : 0),
      ),
      styleKey: 'card-title',
    );
    final baseline = rect.bottom - 10 - title.height;
    title.paint(canvas, Offset(rect.x + 10, baseline));
    if (indicator != null && indicatorWidth > 0) {
      indicator.paint(
        canvas,
        Offset(
          rect.right - 10 - indicatorWidth,
          rect.bottom - 10 - indicator.height,
        ),
      );
    }
  }

  TextPainter? _indicatorPainter(_CardMeta meta) {
    if (!meta.hasIndicator) return null;
    final spans = <InlineSpan>[];
    if (meta.favorite) {
      spans.add(
        const TextSpan(
          text: '♥',
          style: TextStyle(color: KanalibColors.favorite),
        ),
      );
    }
    if (meta.star > 0) {
      if (spans.isNotEmpty) spans.add(const TextSpan(text: '  '));
      spans.add(
        TextSpan(
          text: '★${meta.star}',
          style: const TextStyle(color: KanalibColors.star),
        ),
      );
    }
    return _cachedTextPainter(
      cacheKey: 'indicator|${meta.favorite ? 1 : 0}|${meta.star}',
      span: TextSpan(
        style: const TextStyle(
          fontSize: 10.5,
          fontWeight: FontWeight.w700,
          shadows: <Shadow>[Shadow(blurRadius: 6, color: Color(0xCC000000))],
        ),
        children: spans,
      ),
    );
  }

  TagItemDto? _primaryTag(WallItemDto item) {
    TagItemDto? best;
    var bestRank = _tagPriority.length;
    var bestScore = double.negativeInfinity;
    for (final tag in item.tags) {
      final rank = _tagPriority.indexOf(tag.category);
      if (rank < 0) continue;
      if (rank < bestRank || (rank == bestRank && tag.score > bestScore)) {
        best = tag;
        bestRank = rank;
        bestScore = tag.score;
      }
    }
    if (best != null) return best;
    const excluded = <String>{'rating', 'meta', 'style'};
    for (final tag in item.tags) {
      if (excluded.contains(tag.category)) continue;
      if (tag.score > bestScore) {
        best = tag;
        bestScore = tag.score;
      }
    }
    return best;
  }

  String _chipTag(String name) {
    final value = name
        .replaceAll(_underscores, ' ')
        .replaceAll(_whitespace, ' ')
        .trim();
    return (value.isEmpty ? name : value).toUpperCase();
  }

  /// Web hero title when tags provide one, otherwise the desktop item title so
  /// cards never fall back to opaque hash filenames.
  String _wallTitle(WallItemDto item) {
    final hasHeroTag = item.tags.any((tag) {
      final category = tag.manual ? 'manual' : tag.category;
      return (category == 'character' ||
              category == 'copyright' ||
              category == 'artist') &&
          tag.name.trim().isNotEmpty;
    });
    if (hasHeroTag) return heroTitleOf(item);
    final title = item.title.trim();
    return title.isEmpty ? heroTitleOf(item) : title;
  }

  void _paintQuickPeek(Canvas canvas, Size size, _HoverInfo hover) {
    final item = hover.tile.item;
    final title = _wallTitle(item);
    final chips = <String>[
      '${item.width}×${item.height}',
      if (item.rating.isNotEmpty) KanalibColors.ratingLabel(item.rating),
      if (item.star > 0) '★ ${item.star}',
      ...item.tags.take(3).map((tag) => '#${tag.name}'),
    ];
    final titlePainter = _textPainter(
      title,
      const TextStyle(
        color: KanalibColors.ink,
        fontSize: 13,
        fontWeight: FontWeight.w600,
      ),
      maxWidth: 280,
      styleKey: 'peek-title',
    );
    final metaPainter = _textPainter(
      chips.join('   '),
      const TextStyle(color: KanalibColors.muted, fontSize: 10.5),
      maxWidth: 280,
      styleKey: 'peek-meta',
    );
    final width = math.min(
      size.width - 24,
      math.max(196.0, math.max(titlePainter.width, metaPainter.width) + 24),
    );
    final height = titlePainter.height + metaPainter.height + 24;
    final maxLeft = math.max(12.0, size.width - width - 12);
    final maxTop = math.max(12.0, size.height - height - 12);
    final minLeft = math.max(12.0, _leftInset);
    final left = (hover.cursor.dx + 18)
        .clamp(minLeft, math.max(minLeft, maxLeft))
        .toDouble();
    final below =
        hover.cursor.dy + 18 + height <= size.height - 12;
    final top = below
        ? (hover.cursor.dy + 18).clamp(12.0, maxTop).toDouble()
        : math.max(12.0, hover.cursor.dy - height - 18);
    final rrect = RRect.fromRectAndRadius(
      Rect.fromLTWH(left, top, width, height),
      const Radius.circular(10),
    );
    canvas.drawRRect(
      rrect.shift(const Offset(0, 4)),
      _peekShadowPaint..color = const Color(0x66000000),
    );
    canvas.drawRRect(rrect, _peekFillPaint..color = const Color(0xF016161A));
    canvas.drawRRect(
      rrect.deflate(0.5),
      _hairlineStrongPaint
        ..color = KanalibColors.hairlineStrong
        ..strokeWidth = 1,
    );
    titlePainter.paint(canvas, Offset(left + 12, top + 8));
    metaPainter.paint(
      canvas,
      Offset(left + 12, top + 8 + titlePainter.height + 4),
    );
  }

  void _paintZoomPill(Canvas canvas, Size size) {
    final opacity = widget.controller.zoomPipOpacity;
    if (opacity <= 0.01) return;
    final width = 78.0;
    final height = 28.0;
    final left = (size.width - width) / 2;
    final top = size.height - height - 18;
    final rrect = RRect.fromRectAndRadius(
      Rect.fromLTWH(left, top, width, height),
      const Radius.circular(999),
    );
    canvas.drawRRect(
      rrect,
      _pillFillPaint
        ..color = const Color(0xCC0C0C0E).withValues(alpha: 0.82 * opacity),
    );
    canvas.drawRRect(
      rrect.deflate(0.5),
      _hairlineStrongPaint
        ..strokeWidth = 1
        ..color = KanalibColors.hairlineStrong.withValues(alpha: opacity),
    );
    final label = widget.controller.zoomLabel;
    final painter = _textPainter(
      label,
      TextStyle(
        color: KanalibColors.ink.withValues(alpha: opacity),
        fontSize: 12,
        fontWeight: FontWeight.w700,
        fontFeatures: <ui.FontFeature>[ui.FontFeature.tabularFigures()],
      ),
      maxWidth: width,
      align: TextAlign.center,
      styleKey: 'zoom-pill',
    );
    painter.paint(
      canvas,
      Offset(
        left + (width - painter.width) / 2,
        top + (height - painter.height) / 2,
      ),
    );
  }

  TextPainter _textPainter(
    String text,
    TextStyle style, {
    double maxWidth = double.infinity,
    TextAlign align = TextAlign.left,
    String styleKey = '',
  }) => _cachedTextPainter(
    cacheKey: '${styleKey.isEmpty ? style.hashCode : styleKey}\u0000$text',
    span: TextSpan(text: text, style: style),
    maxWidth: maxWidth,
    align: align,
  );

  TextPainter _cachedTextPainter({
    required String cacheKey,
    required TextSpan span,
    double maxWidth = double.infinity,
    TextAlign align = TextAlign.left,
  }) {
    final widthBucket = _widthBucket(maxWidth);
    final key = '$cacheKey\u0000$widthBucket\u0000${align.index}';
    final cached = _painterCache.remove(key);
    if (cached != null) {
      _painterCache[key] = cached;
      return cached;
    }
    final painter = TextPainter(
      text: span,
      textDirection: TextDirection.ltr,
      textAlign: align,
      maxLines: 1,
      ellipsis: '…',
    )..layout(maxWidth: widthBucket <= 0 ? double.infinity : widthBucket);
    _painterCache[key] = painter;
    while (_painterCache.length > _maxPainterCache) {
      final oldest = _painterCache.keys.first;
      _painterCache.remove(oldest)?.dispose();
    }
    return painter;
  }

  double _widthBucket(double maxWidth) {
    if (!maxWidth.isFinite) return 0;
    return math.max(8.0, (maxWidth / 8).floor() * 8.0);
  }
}

class _CardMeta {
  const _CardMeta({
    required this.chipLabel,
    required this.title,
    required this.favorite,
    required this.star,
  });

  final String chipLabel;
  final String title;
  final bool favorite;
  final int star;

  bool get hasIndicator => favorite || star > 0;
}

class _MetaEntry {
  const _MetaEntry({
    required this.title,
    required this.rating,
    required this.tagCount,
    required this.favorite,
    required this.star,
    required this.meta,
  });

  final String title;
  final String rating;
  final int tagCount;
  final bool favorite;
  final int star;
  final _CardMeta meta;

  bool matches(WallItemDto item) =>
      title == item.title &&
      rating == item.rating &&
      tagCount == item.tags.length &&
      favorite == item.favorite &&
      star == item.star;
}

class _WallPainter extends CustomPainter {
  _WallPainter({
    required this.state,
    required Listenable repaint,
    required this.viewport,
    required this.items,
    required this.focusedCellKey,
    required this.infinite,
    required this.worldSeed,
    required this.tagCounts,
    required this.mono,
  }) : super(repaint: repaint);

  final InfiniteWallWidgetState state;
  final Size viewport;
  final List<WallItemDto> items;
  final String? focusedCellKey;
  final bool infinite;
  final int worldSeed;
  final Map<String, int> tagCounts;
  final bool mono;

  @override
  void paint(Canvas canvas, Size size) =>
      state._paintWall(canvas, viewport.isEmpty ? size : viewport);

  @override
  bool shouldRepaint(covariant _WallPainter oldDelegate) {
    if (oldDelegate.state != state) return true;
    return items.length != oldDelegate.items.length ||
        !identical(items, oldDelegate.items) ||
        focusedCellKey != oldDelegate.focusedCellKey ||
        infinite != oldDelegate.infinite ||
        worldSeed != oldDelegate.worldSeed ||
        !identical(tagCounts, oldDelegate.tagCounts) ||
        mono != oldDelegate.mono ||
        viewport != oldDelegate.viewport;
  }
}

class _WallModel {
  const _WallModel({
    required this.size,
    required this.infinite,
    required this.tiles,
    this.worldHeight = 0,
  });

  final Size size;
  final bool infinite;
  final List<LaidTile> tiles;
  final double worldHeight;
}

class _TileHit {
  const _TileHit(this.tile, this.rect);

  final LaidTile tile;
  final TileRect rect;
}

class _HoverInfo {
  const _HoverInfo(this.tile, this.cursor);

  final LaidTile tile;
  final Offset cursor;
}

class _SummaryContents extends StatelessWidget {
  const _SummaryContents({
    required this.item,
    required this.title,
    required this.compact,
    required this.onOpen,
    required this.onClose,
  });

  final WallItemDto item;
  final String title;
  final bool compact;
  final VoidCallback onOpen;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final fileName = item.path.split(RegExp(r'[\\/]')).last;
    final tags = _summaryTags(item);
    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        Positioned(
          top: 10,
          right: 10,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              _SummaryCircleButton(
                key: const ValueKey<String>('wall-summary-open'),
                icon: Icons.north_east_rounded,
                tooltip: '打开详情',
                onTap: onOpen,
              ),
              const SizedBox(width: 6),
              _SummaryCircleButton(
                key: const ValueKey<String>('wall-summary-close'),
                icon: Icons.close_rounded,
                tooltip: '关闭概要',
                onTap: onClose,
              ),
            ],
          ),
        ),
        Positioned(
          left: compact ? 0 : 13,
          right: compact ? 0 : 13,
          bottom: compact ? 0 : 13,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Text(
                title,
                maxLines: compact ? 2 : 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: Colors.white,
                  fontSize: 15,
                  fontWeight: FontWeight.w700,
                  height: 1.15,
                  shadows: <Shadow>[
                    Shadow(blurRadius: 10, color: Color(0xCC000000)),
                  ],
                ),
              ),
              if (fileName != title) ...[
                const SizedBox(height: 3),
                Text(
                  fileName,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: Color(0xFFB8B8C6),
                    fontSize: 9.5,
                  ),
                ),
              ],
              const SizedBox(height: 5),
              Text(
                '${item.width} × ${item.height}  ·  ${_aspectLabel(item.width, item.height)}'
                '  ·  ${_formatWallDate(item.mtime)}  ·  '
                '${KanalibColors.ratingLabel(item.rating)}',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: Color(0xFFD0D0DC),
                  fontSize: 10,
                  fontWeight: FontWeight.w500,
                  shadows: <Shadow>[
                    Shadow(blurRadius: 8, color: Color(0xCC000000)),
                  ],
                ),
              ),
              if (tags.isNotEmpty) ...[
                const SizedBox(height: 7),
                Wrap(
                  spacing: 5,
                  runSpacing: 5,
                  children: <Widget>[
                    for (final tag in tags)
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 7,
                          vertical: 3,
                        ),
                        decoration: BoxDecoration(
                          color: const Color(0x99202028),
                          borderRadius: BorderRadius.circular(999),
                          border: Border.all(color: const Color(0x33FFFFFF)),
                        ),
                        child: Text(
                          _displayTag(tag.name),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(
                            color: Color(0xFFE5E5EE),
                            fontSize: 9,
                          ),
                        ),
                      ),
                  ],
                ),
              ],
            ],
          ),
        ),
      ],
    );
  }
}

class _SummaryCircleButton extends StatelessWidget {
  const _SummaryCircleButton({
    super.key,
    required this.icon,
    required this.tooltip,
    required this.onTap,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: Material(
        color: const Color(0xB3141418),
        shape: const CircleBorder(),
        child: InkWell(
          onTap: onTap,
          customBorder: const CircleBorder(),
          child: SizedBox(
            width: 28,
            height: 28,
            child: Icon(icon, size: 15, color: const Color(0xFFF0F0F5)),
          ),
        ),
      ),
    );
  }
}

List<TagItemDto> _summaryTags(WallItemDto item) {
  const priority = <String>[
    'character',
    'copyright',
    'artist',
    'general',
    'manual',
  ];
  final candidates = item.tags.where((tag) {
    final category = tag.category.toLowerCase();
    return category != 'rating' && category != 'meta' && category != 'style';
  }).toList();
  candidates.sort((left, right) {
    final leftRank = priority.indexOf(left.category.toLowerCase());
    final rightRank = priority.indexOf(right.category.toLowerCase());
    final rank = (leftRank < 0 ? 99 : leftRank).compareTo(
      rightRank < 0 ? 99 : rightRank,
    );
    return rank != 0 ? rank : right.score.compareTo(left.score);
  });
  return candidates.take(5).toList(growable: false);
}

String _displayTag(String name) {
  final value = name
      .replaceAll(RegExp(r'_+'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  return value.isEmpty ? name : value;
}

String _formatWallDate(BigInt? seconds) {
  if (seconds == null) return '—';
  final value = seconds.toInt();
  if (value <= 0) return '—';
  final date = DateTime.fromMillisecondsSinceEpoch(value * 1000).toLocal();
  String pad(int part) => part.toString().padLeft(2, '0');
  return '${date.year}-${pad(date.month)}-${pad(date.day)} '
      '${pad(date.hour)}:${pad(date.minute)}';
}

String _aspectLabel(int width, int height) {
  if (width <= 0 || height <= 0) return '—';
  final divisor = _greatestCommonDivisor(width, height);
  return '${width ~/ divisor}:${height ~/ divisor}';
}

int _greatestCommonDivisor(int a, int b) {
  var left = a.abs();
  var right = b.abs();
  while (right != 0) {
    final remainder = left % right;
    left = right;
    right = remainder;
  }
  return left == 0 ? 1 : left;
}

class _EmptyWall extends StatelessWidget {
  const _EmptyWall({
    this.hint,
    this.rootsEmpty = false,
    this.filterActive = false,
    this.errorMessage,
    this.onAddFolder,
    this.onOpenSettings,
    this.onClearFilters,
    this.onRetry,
  });

  final String? hint;
  final bool rootsEmpty;
  final bool filterActive;
  final String? errorMessage;
  final VoidCallback? onAddFolder;
  final VoidCallback? onOpenSettings;
  final VoidCallback? onClearFilters;
  final VoidCallback? onRetry;

  bool get _interactive =>
      errorMessage != null ||
      (onAddFolder != null && rootsEmpty) ||
      (onClearFilters != null && filterActive) ||
      (onRetry != null && errorMessage != null);

  @override
  Widget build(BuildContext context) {
    final error = errorMessage?.trim();
    final hasError = error != null && error.isNotEmpty;
    final body = Align(
      alignment: const Alignment(0, 0.08),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Container(
              width: 62,
              height: 62,
              decoration: BoxDecoration(
                color: KanalibColors.surface,
                borderRadius: BorderRadius.circular(20),
                border: Border.all(color: KanalibColors.hairline),
              ),
              child: Icon(
                hasError
                    ? Icons.error_outline_rounded
                    : Icons.photo_library_outlined,
                color: hasError ? KanalibColors.favorite : KanalibColors.muted,
                size: 28,
              ),
            ),
            const SizedBox(height: 14),
            Text(
              hasError ? '加载图库失败' : '图库还是空的',
              style: const TextStyle(
                color: KanalibColors.ink,
                fontSize: 16,
                fontWeight: FontWeight.w600,
              ),
            ),
            const SizedBox(height: 6),
            Text(
              hasError
                  ? error
                  : hint ??
                        (rootsEmpty
                            ? '还没有添加本地文件夹，先选一个目录开始整理。'
                            : filterActive
                            ? '当前筛选没有匹配的图片，清除筛选后再看看。'
                            : '添加文件夹或触发扫描，缩略图生成后会在这里铺开。'),
              textAlign: TextAlign.center,
              maxLines: hasError ? 3 : 2,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(
                color: KanalibColors.muted,
                fontSize: 12,
              ),
            ),
            if (_interactive) ...<Widget>[
              const SizedBox(height: 16),
              Wrap(
                alignment: WrapAlignment.center,
                spacing: 8,
                runSpacing: 8,
                children: <Widget>[
                  if (hasError && onRetry != null)
                    _EmptyAction(
                      key: const ValueKey<String>('wall-empty-retry'),
                      label: '重试',
                      primary: true,
                      onTap: onRetry!,
                    ),
                  if (rootsEmpty && onAddFolder != null)
                    _EmptyAction(
                      key: const ValueKey<String>('wall-empty-add-folder'),
                      label: '+ 添加本地文件夹',
                      primary: true,
                      onTap: onAddFolder!,
                    ),
                  if (rootsEmpty && onOpenSettings != null)
                    _EmptyAction(
                      key: const ValueKey<String>('wall-empty-open-settings'),
                      label: '打开设置',
                      onTap: onOpenSettings!,
                    ),
                  if (filterActive && onClearFilters != null)
                    _EmptyAction(
                      key: const ValueKey<String>('wall-empty-clear-filters'),
                      label: '清除筛选',
                      primary: true,
                      onTap: onClearFilters!,
                    ),
                ],
              ),
            ],
          ],
        ),
      ),
    );
    return body;
  }
}

class _EmptyAction extends StatelessWidget {
  const _EmptyAction({
    super.key,
    required this.label,
    required this.onTap,
    this.primary = false,
  });

  final String label;
  final VoidCallback onTap;
  final bool primary;

  @override
  Widget build(BuildContext context) {
    final color = primary ? KanalibColors.ink : KanalibColors.muted;
    return Material(
      color: primary
          ? KanalibColors.ink.withValues(alpha: 0.12)
          : KanalibColors.surface,
      borderRadius: BorderRadius.circular(999),
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(999),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(999),
            border: Border.all(
              color: primary
                  ? KanalibColors.ink.withValues(alpha: 0.28)
                  : KanalibColors.hairline,
            ),
          ),
          child: Text(
            label,
            style: TextStyle(
              color: color,
              fontSize: 12,
              fontWeight: primary ? FontWeight.w600 : FontWeight.w500,
            ),
          ),
        ),
      ),
    );
  }
}

class _GestureHint extends StatelessWidget {
  const _GestureHint();

  @override
  Widget build(BuildContext context) {
    return FrostedSurface(
      borderRadius: const BorderRadius.all(Radius.circular(999)),
      blur: 16,
      tint: const Color(0x99101014),
      borderColor: const Color(0x22FFFFFF),
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
      child: const Text(
        '拖拽平移 · 滚轮滚动 · Ctrl+滚轮缩放 · 右键菜单',
        style: TextStyle(
          color: Color(0xFFB7B7C2),
          fontSize: 9.5,
          letterSpacing: 0.15,
        ),
      ),
    );
  }
}
