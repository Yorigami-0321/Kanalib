import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart' show PointerScrollEvent;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../theme/kanalib_theme.dart';
import '../wall/image_paths.dart';
import 'dedup_format.dart';
import 'web_parity_format.dart';

const Color _canvas = Color(0xFF070707);
const Color _surface = Color(0xFF0C0C0C);
const Color _elevated = Color(0xFF161616);
const Color _ink = Color(0xFFF7F4EE);
const Color _muted = Color(0xFF8F8F92);
const Color _hairline = Color(0x17F7F4EE);

/// Synchronized 2–4 pane comparison workspace.
///
/// ISS-009: full-resolution decodes stay bounded by the pane size, DPR, and a
/// zoom cap, and every provider created for a pane is evicted on dispose.
class CompareView extends StatefulWidget {
  const CompareView({
    super.key,
    required this.items,
    required this.onClose,
    this.onSetKeeper,
    this.initialKeeperPath,
    this.enableWindowChrome = false,
  }) : assert(items.length >= 2, 'CompareView needs at least two items');

  final List<WallItemDto> items;
  final VoidCallback onClose;
  final ValueChanged<WallItemDto>? onSetKeeper;
  final String? initialKeeperPath;
  final bool enableWindowChrome;

  @visibleForTesting
  static int debugEvictedFullResProviders = 0;

  @override
  State<CompareView> createState() => _CompareViewState();
}

class _CompareViewState extends State<CompareView> {
  final FocusNode _focusNode = FocusNode(debugLabel: 'compare-view');
  final Set<String> _keepers = <String>{};

  double _zoom = 1.0;
  Offset _pan = Offset.zero;

  List<WallItemDto> get _items => widget.items.take(4).toList(growable: false);

  @override
  void initState() {
    super.initState();
    _syncKeepers(force: true);
  }

  @override
  void didUpdateWidget(covariant CompareView oldWidget) {
    super.didUpdateWidget(oldWidget);
    final oldPaths = oldWidget.items.map((item) => item.path).toList();
    final nextPaths = widget.items.map((item) => item.path).toList();
    final keeperChanged = oldWidget.initialKeeperPath != widget.initialKeeperPath;
    if (!listEquals(oldPaths, nextPaths) || keeperChanged) {
      _zoom = 1.0;
      _pan = Offset.zero;
      _syncKeepers(force: true);
    }
  }

  @override
  void dispose() {
    _focusNode.dispose();
    super.dispose();
  }

  void _syncKeepers({bool force = false}) {
    final existing = _items.map((item) => item.path).toSet();
    _keepers.removeWhere((path) => !existing.contains(path));
    final preferred = widget.initialKeeperPath;
    if (force) {
      _keepers.clear();
      if (preferred != null && existing.contains(preferred)) {
        _keepers.add(preferred);
      } else {
        _keepers.add(_items.first.path);
      }
      return;
    }
    if (preferred != null && existing.contains(preferred)) {
      _keepers
        ..clear()
        ..add(preferred);
      return;
    }
    if (_keepers.isEmpty) {
      _keepers
        ..clear()
        ..add(_items.first.path);
    }
  }

  void _setZoom(double next) {
    final value = next.clamp(1.0, 16.0).toDouble();
    setState(() {
      _zoom = value;
      _clampPan();
    });
  }

  void _zoomBy(double factor) {
    if (!factor.isFinite || factor <= 0) return;
    _setZoom(_zoom * factor);
  }

  void _resetZoom() {
    setState(() {
      _zoom = 1.0;
      _pan = Offset.zero;
    });
  }

  void _panBy(Offset delta, Size pane) {
    if (_zoom <= 1.0 || pane.width <= 0 || pane.height <= 0) return;
    setState(() {
      _pan = Offset(
        _pan.dx + delta.dx / pane.width,
        _pan.dy + delta.dy / pane.height,
      );
      _clampPan();
    });
  }

  void _clampPan() {
    final limit = (_zoom - 1.0) / 2.0;
    _pan = Offset(
      _pan.dx.clamp(-limit, limit).toDouble(),
      _pan.dy.clamp(-limit, limit).toDouble(),
    );
  }

  void _onScroll(PointerScrollEvent event) {
    if (event.scrollDelta.dy == 0) return;
    final factor = event.scrollDelta.dy < 0 ? 1.12 : 1 / 1.12;
    _zoomBy(factor);
  }

  void _toggleKeeper(WallItemDto item) {
    final callback = widget.onSetKeeper;
    if (callback != null) {
      setState(() {
        _keepers
          ..clear()
          ..add(item.path);
      });
      callback(item);
      return;
    }
    setState(() {
      if (!_keepers.remove(item.path)) _keepers.add(item.path);
    });
  }

  KeyEventResult _handleKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.equal ||
        key == LogicalKeyboardKey.add ||
        key == LogicalKeyboardKey.numpadAdd) {
      _zoomBy(1.25);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.minus ||
        key == LogicalKeyboardKey.numpadSubtract) {
      _zoomBy(0.8);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.digit0 || key == LogicalKeyboardKey.numpad0) {
      _resetZoom();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final items = _items;
    return Focus(
      focusNode: _focusNode,
      autofocus: true,
      onKeyEvent: _handleKey,
      child: Container(
        key: const ValueKey<String>('compare-view'),
        color: _canvas,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            _CompareTopBar(
              count: items.length,
              zoom: _zoom,
              enableWindowChrome: widget.enableWindowChrome,
              onZoomIn: () => _zoomBy(1.25),
              onZoomOut: () => _zoomBy(0.8),
              onReset: _resetZoom,
              onClose: widget.onClose,
            ),
            Expanded(
              child: Padding(
                padding: const EdgeInsets.fromLTRB(12, 10, 12, 8),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    for (
                      var index = 0;
                      index < items.length;
                      index++
                    ) ...<Widget>[
                      if (index > 0) const SizedBox(width: 8),
                      Expanded(
                        child: _ComparePane(
                          key: ValueKey<String>(
                            'compare-item-${items[index].id}',
                          ),
                          item: items[index],
                          zoom: _zoom,
                          pan: _pan,
                          keeper: _keepers.contains(items[index].path),
                          onToggleKeeper: () => _toggleKeeper(items[index]),
                          onScroll: _onScroll,
                          onPan: _panBy,
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ),
            _CompareDiffTable(items: items),
          ],
        ),
      ),
    );
  }
}

class _CompareTopBar extends StatelessWidget {
  const _CompareTopBar({
    required this.count,
    required this.zoom,
    required this.enableWindowChrome,
    required this.onZoomIn,
    required this.onZoomOut,
    required this.onReset,
    required this.onClose,
  });

  final int count;
  final double zoom;
  final bool enableWindowChrome;
  final VoidCallback onZoomIn;
  final VoidCallback onZoomOut;
  final VoidCallback onReset;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final right = enableWindowChrome ? 168.0 : 18.0;
    return Container(
      padding: EdgeInsets.fromLTRB(18, 10, right, 9),
      decoration: const BoxDecoration(
        color: _surface,
        border: Border(bottom: BorderSide(color: _hairline)),
      ),
      child: Row(
        children: <Widget>[
          const Icon(
            Icons.compare_rounded,
            size: 18,
            color: KanalibColors.accent,
          ),
          const SizedBox(width: 8),
          const Text(
            '并排对比',
            style: TextStyle(
              color: _ink,
              fontSize: 14,
              fontWeight: FontWeight.w700,
              letterSpacing: -0.2,
            ),
          ),
          const SizedBox(width: 8),
          Text(
            '$count 张 · 同步缩放与平移',
            style: const TextStyle(color: _muted, fontSize: 10.5),
          ),
          const Spacer(),
          const Text(
            '滚轮缩放 · 拖拽平移 · +/-/0',
            style: TextStyle(color: _muted, fontSize: 10),
          ),
          const SizedBox(width: 12),
          _ZoomButton(
            key: const ValueKey<String>('compare-zoom-out'),
            label: '−',
            onTap: onZoomOut,
          ),
          const SizedBox(width: 5),
          Container(
            key: const ValueKey<String>('compare-zoom-label'),
            width: 62,
            padding: const EdgeInsets.symmetric(vertical: 6),
            decoration: BoxDecoration(
              color: _ink.withValues(alpha: 0.05),
              borderRadius: BorderRadius.circular(7),
              border: Border.all(color: _hairline),
            ),
            child: Text(
              '${zoom.toStringAsFixed(1)}×',
              textAlign: TextAlign.center,
              style: const TextStyle(
                color: _ink,
                fontSize: 10.5,
                fontWeight: FontWeight.w700,
              ),
            ),
          ),
          const SizedBox(width: 5),
          _ZoomButton(
            key: const ValueKey<String>('compare-zoom-in'),
            label: '+',
            onTap: onZoomIn,
          ),
          const SizedBox(width: 5),
          _ZoomButton(
            key: const ValueKey<String>('compare-zoom-reset'),
            label: '0',
            onTap: onReset,
          ),
          const SizedBox(width: 10),
          InkWell(
            key: const ValueKey<String>('compare-close'),
            onTap: onClose,
            borderRadius: BorderRadius.circular(7),
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
              decoration: BoxDecoration(
                color: _ink.withValues(alpha: 0.09),
                borderRadius: BorderRadius.circular(7),
                border: Border.all(color: _hairline),
              ),
              child: const Text(
                '关闭 (Esc)',
                style: TextStyle(
                  color: _ink,
                  fontSize: 10.5,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _ZoomButton extends StatelessWidget {
  const _ZoomButton({super.key, required this.label, required this.onTap});

  final String label;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(7),
      child: Container(
        width: 28,
        height: 28,
        alignment: Alignment.center,
        decoration: BoxDecoration(
          color: _ink.withValues(alpha: 0.07),
          borderRadius: BorderRadius.circular(7),
          border: Border.all(color: _hairline),
        ),
        child: Text(
          label,
          style: const TextStyle(
            color: _ink,
            fontSize: 13,
            fontWeight: FontWeight.w700,
          ),
        ),
      ),
    );
  }
}

class _ComparePane extends StatefulWidget {
  const _ComparePane({
    super.key,
    required this.item,
    required this.zoom,
    required this.pan,
    required this.keeper,
    required this.onToggleKeeper,
    required this.onScroll,
    required this.onPan,
  });

  final WallItemDto item;
  final double zoom;
  final Offset pan;
  final bool keeper;
  final VoidCallback onToggleKeeper;
  final ValueChanged<PointerScrollEvent> onScroll;
  final void Function(Offset delta, Size pane) onPan;

  @override
  State<_ComparePane> createState() => _ComparePaneState();
}

class _ComparePaneState extends State<_ComparePane> {
  final Set<ImageProvider> _createdProviders = <ImageProvider>{};
  final List<ImageProvider> _pendingEvictions = <ImageProvider>[];
  ImageProvider? _activeProvider;
  bool _evictionScheduled = false;

  @override
  void dispose() {
    for (final provider in _createdProviders) {
      CompareView.debugEvictedFullResProviders++;
      unawaited(provider.evict());
    }
    _createdProviders.clear();
    _pendingEvictions.clear();
    super.dispose();
  }

  void _trackProvider(ImageProvider provider) {
    if (!_createdProviders.add(provider)) {
      _activeProvider = provider;
      return;
    }
    final previous = _activeProvider;
    if (previous != null && previous != provider) {
      _pendingEvictions.add(previous);
      _scheduleEviction();
    }
    _activeProvider = provider;
  }

  void _scheduleEviction() {
    if (_evictionScheduled) return;
    _evictionScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _evictionScheduled = false;
      if (!mounted) return;
      final pending = <ImageProvider>[..._pendingEvictions];
      _pendingEvictions.clear();
      for (final provider in pending) {
        CompareView.debugEvictedFullResProviders++;
        unawaited(provider.evict());
      }
    });
  }

  ImageProvider _boundedFullProvider(Size pane, double dpr) {
    final paneMaxDim = math.max(pane.width, pane.height);
    final cap = (paneMaxDim * dpr * widget.zoom.clamp(1.0, 2.0))
        .clamp(512.0, 2048.0)
        .round();
    final sourceWidth = widget.item.width > 0 ? widget.item.width : cap;
    final sourceHeight = widget.item.height > 0 ? widget.item.height : cap;
    final sourceMax = math.max(sourceWidth, sourceHeight);
    final scale = sourceMax <= 0 ? 1.0 : cap / sourceMax;
    final targetWidth = math.max(1, (sourceWidth * scale).round());
    final targetHeight = math.max(1, (sourceHeight * scale).round());
    final provider = ResizeImage(
      FileImage(File(widget.item.path)),
      width: targetWidth,
      height: targetHeight,
      policy: ResizeImagePolicy.fit,
      allowUpscaling: false,
    );
    _trackProvider(provider);
    return provider;
  }

  @override
  Widget build(BuildContext context) {
    final item = widget.item;
    final title = item.title.trim().isEmpty
        ? fileNameOf(item.path)
        : item.title;
    final placeholderPath = firstExistingImagePath(<String?>[
      item.thumb512,
      item.thumb256,
      item.path,
    ]);
    final dpr = MediaQuery.devicePixelRatioOf(context);
    return Container(
      decoration: BoxDecoration(
        color: _elevated,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(
          color: widget.keeper
              ? KanalibColors.accent.withValues(alpha: 0.75)
              : _hairline,
          width: widget.keeper ? 1.5 : 1,
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Padding(
            padding: const EdgeInsets.fromLTRB(9, 7, 7, 7),
            child: Row(
              children: <Widget>[
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Text(
                        title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          color: _ink,
                          fontSize: 10.5,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                      const SizedBox(height: 1),
                      Text(
                        '${item.width} × ${item.height} · '
                        '${formatBytes(item.bytes)}',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(color: _muted, fontSize: 9),
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 6),
                InkWell(
                  key: ValueKey<String>('compare-keeper-${item.id}'),
                  onTap: widget.onToggleKeeper,
                  borderRadius: BorderRadius.circular(6),
                  child: Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 7,
                      vertical: 4,
                    ),
                    decoration: BoxDecoration(
                      color: widget.keeper
                          ? KanalibColors.accent.withValues(alpha: 0.18)
                          : _ink.withValues(alpha: 0.05),
                      borderRadius: BorderRadius.circular(6),
                      border: Border.all(
                        color: widget.keeper
                            ? KanalibColors.accent.withValues(alpha: 0.55)
                            : _hairline,
                      ),
                    ),
                    child: Text(
                      widget.keeper ? '已标记保留' : '标记保留',
                      style: TextStyle(
                        color: widget.keeper ? _ink : _muted,
                        fontSize: 9,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
          Container(height: 1, color: _hairline),
          Expanded(
            child: LayoutBuilder(
              builder: (context, constraints) {
                final pane = Size(constraints.maxWidth, constraints.maxHeight);
                final provider = _boundedFullProvider(pane, dpr);
                final transform = Matrix4.identity()
                  ..translateByDouble(
                    widget.pan.dx * pane.width,
                    widget.pan.dy * pane.height,
                    0,
                    1,
                  )
                  ..scaleByDouble(widget.zoom, widget.zoom, 1, 1);
                return Listener(
                  onPointerSignal: (event) {
                    if (event is PointerScrollEvent) widget.onScroll(event);
                  },
                  child: GestureDetector(
                    key: ValueKey<String>('compare-pane-${item.id}'),
                    behavior: HitTestBehavior.opaque,
                    onPanUpdate: (details) => widget.onPan(details.delta, pane),
                    child: ClipRect(
                      child: ColoredBox(
                        color: _canvas,
                        child: Transform(
                          key: ValueKey<String>('compare-transform-${item.id}'),
                          alignment: Alignment.center,
                          transform: transform,
                          child: Stack(
                            fit: StackFit.expand,
                            children: <Widget>[
                              if (placeholderPath.isEmpty)
                                const ColoredBox(
                                  color: Color(0xFF101012),
                                  child: Center(
                                    child: Icon(
                                      Icons.image_outlined,
                                      color: _muted,
                                      size: 28,
                                    ),
                                  ),
                                )
                              else
                                Image.file(
                                  File(placeholderPath),
                                  key: ValueKey<String>(
                                    'compare-thumb-${item.id}',
                                  ),
                                  fit: BoxFit.contain,
                                  cacheWidth: 512,
                                  gaplessPlayback: true,
                                  filterQuality: FilterQuality.low,
                                  errorBuilder: (context, error, stack) =>
                                      const ColoredBox(
                                        color: Color(0xFF101012),
                                        child: Center(
                                          child: Icon(
                                            Icons.broken_image_outlined,
                                            color: _muted,
                                            size: 24,
                                          ),
                                        ),
                                      ),
                                ),
                              Image(
                                key: ValueKey<String>(
                                  'compare-full-${item.id}',
                                ),
                                image: provider,
                                fit: BoxFit.contain,
                                gaplessPlayback: true,
                                filterQuality: FilterQuality.medium,
                                frameBuilder: (context, child, frame, sync) {
                                  if (sync || frame != null) return child;
                                  return const SizedBox.shrink();
                                },
                                errorBuilder: (context, error, stack) =>
                                    const SizedBox.shrink(),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}

class _DiffField {
  const _DiffField(this.label, this.read);

  final String label;
  final String Function(WallItemDto item) read;
}

class _CompareDiffTable extends StatelessWidget {
  const _CompareDiffTable({required this.items});

  final List<WallItemDto> items;

  static const List<_DiffField> _fields = <_DiffField>[
    _DiffField('分辨率', _resolution),
    _DiffField('大小', _size),
    _DiffField('日期', _date),
    _DiffField('星级', _stars),
    _DiffField('分级', _rating),
    _DiffField('标签数', _tagCount),
    _DiffField('路径', _path),
  ];

  static String _resolution(WallItemDto item) =>
      '${item.width} × ${item.height}';

  static String _size(WallItemDto item) => formatBytes(item.bytes);

  static String _date(WallItemDto item) => formatDateTime(item.mtime);

  static String _stars(WallItemDto item) => formatStars(item.star);

  static String _rating(WallItemDto item) =>
      item.rating.trim().isEmpty ? '未分级' : item.rating;

  static String _tagCount(WallItemDto item) => '${item.tags.length}';

  static String _path(WallItemDto item) => item.path;

  @override
  Widget build(BuildContext context) {
    return Container(
      key: const ValueKey<String>('compare-diff-table'),
      height: 196,
      decoration: const BoxDecoration(
        color: _surface,
        border: Border(top: BorderSide(color: _hairline)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Padding(
            padding: const EdgeInsets.fromLTRB(14, 8, 14, 5),
            child: Row(
              children: <Widget>[
                const SizedBox(
                  width: 64,
                  child: Text(
                    '字段',
                    style: TextStyle(
                      color: _muted,
                      fontSize: 9.5,
                      fontWeight: FontWeight.w700,
                    ),
                  ),
                ),
                for (final item in items)
                  Expanded(
                    child: Padding(
                      padding: const EdgeInsets.only(right: 6),
                      child: Text(
                        item.title.trim().isEmpty
                            ? fileNameOf(item.path)
                            : item.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          color: _ink,
                          fontSize: 9.5,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
          Container(height: 1, color: _hairline),
          Expanded(
            child: ListView.builder(
              padding: EdgeInsets.zero,
              itemCount: _fields.length,
              itemBuilder: (context, index) {
                final field = _fields[index];
                final values = items.map(field.read).toList(growable: false);
                final differing = values.toSet().length > 1;
                return Container(
                  key: ValueKey<String>('compare-diff-row-${field.label}'),
                  height: 24,
                  padding: const EdgeInsets.symmetric(horizontal: 14),
                  decoration: BoxDecoration(
                    color: differing
                        ? KanalibColors.star.withValues(alpha: 0.07)
                        : Colors.transparent,
                    border: Border(
                      bottom: BorderSide(color: _ink.withValues(alpha: 0.035)),
                    ),
                  ),
                  child: Row(
                    children: <Widget>[
                      SizedBox(
                        width: 64,
                        child: Row(
                          children: <Widget>[
                            Text(
                              field.label,
                              style: TextStyle(
                                color: differing
                                    ? const Color(0xFFD9C27A)
                                    : _muted,
                                fontSize: 9.5,
                                fontWeight: differing
                                    ? FontWeight.w700
                                    : FontWeight.w500,
                              ),
                            ),
                            if (differing) ...<Widget>[
                              const SizedBox(width: 4),
                              Container(
                                key: ValueKey<String>(
                                  'compare-diff-${field.label}',
                                ),
                                width: 4,
                                height: 4,
                                decoration: const BoxDecoration(
                                  color: KanalibColors.star,
                                  shape: BoxShape.circle,
                                ),
                              ),
                            ],
                          ],
                        ),
                      ),
                      for (final value in values)
                        Expanded(
                          child: Padding(
                            padding: const EdgeInsets.only(right: 6),
                            child: Text(
                              value,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                color: differing
                                    ? _ink.withValues(alpha: 0.9)
                                    : _ink.withValues(alpha: 0.6),
                                fontSize: 9.5,
                                fontWeight: differing
                                    ? FontWeight.w600
                                    : FontWeight.w400,
                              ),
                            ),
                          ),
                        ),
                    ],
                  ),
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}
