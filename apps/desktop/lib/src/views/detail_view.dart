import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';

import '../desktop/native_actions.dart';
import '../rust/api/types.dart';
import '../theme/kanalib_theme.dart';
import '../wall/image_paths.dart';

/// Full-screen gallery detail view with a keyboard-driven HUD.
class DetailView extends StatefulWidget {
  const DetailView({
    super.key,
    required this.item,
    required this.index,
    required this.total,
    required this.hasPrev,
    required this.hasNext,
    required this.onClose,
    required this.onPrev,
    required this.onNext,
    required this.onToggleFavorite,
    required this.onSetStar,
    required this.onToggleInspector,
    required this.onOpenExternally,
    required this.onRevealInExplorer,
    required this.onTrash,
    required this.inspectorOpen,
    required this.playing,
    required this.onTogglePlayback,
    required this.isFullscreen,
    required this.onToggleFullscreen,
  });

  final WallItemDto item;
  final int index;
  final int total;
  final bool hasPrev;
  final bool hasNext;
  final VoidCallback onClose;
  final VoidCallback onPrev;
  final VoidCallback onNext;
  final VoidCallback onToggleFavorite;
  final ValueChanged<int> onSetStar;
  final VoidCallback onToggleInspector;
  final VoidCallback onOpenExternally;
  final VoidCallback onRevealInExplorer;
  final VoidCallback onTrash;
  final bool inspectorOpen;
  final bool playing;
  final VoidCallback onTogglePlayback;
  final bool isFullscreen;
  final VoidCallback onToggleFullscreen;

  @override
  State<DetailView> createState() => _DetailViewState();
}

class _DetailViewState extends State<DetailView> {
  final FocusNode _focusNode = FocusNode(debugLabel: 'kanalib-detail');
  final _DetailZoomController _zoomController = _DetailZoomController();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focusNode.requestFocus();
    });
  }

  @override
  void dispose() {
    _focusNode.dispose();
    super.dispose();
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    // The desktop shell owns all shortcuts, including detail navigation.
    // Handling them here as well would double-toggle favorite/star actions.
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final item = widget.item;
    final title = item.title.isEmpty ? _fileName(item.path) : item.title;
    final indexLabel = widget.total > 0
        ? '${widget.index + 1} / ${widget.total}'
        : '${widget.index + 1}';
    return Focus(
      focusNode: _focusNode,
      autofocus: true,
      onKeyEvent: _onKey,
      child: Listener(
        behavior: HitTestBehavior.opaque,
        onPointerDown: (_) => _focusNode.requestFocus(),
        child: ColoredBox(
          color: KanalibColors.canvas,
          child: Stack(
            fit: StackFit.expand,
            children: <Widget>[
              _AmbientBackdrop(item: item),
              const _DetailScrim(),
              Positioned.fill(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(28, 112, 28, 62),
                  child: AnimatedSwitcher(
                    duration: const Duration(milliseconds: 240),
                    switchInCurve: Curves.easeOutCubic,
                    switchOutCurve: Curves.easeInCubic,
                    transitionBuilder: (child, animation) {
                      return FadeTransition(
                        opacity: animation,
                        child: ScaleTransition(
                          scale: Tween<double>(
                            begin: 0.985,
                            end: 1,
                          ).animate(animation),
                          child: child,
                        ),
                      );
                    },
                    child: _DetailImage(
                      key: ValueKey<String>(item.path),
                      zoomController: _zoomController,
                      item: item,
                    ),
                  ),
                ),
              ),
              Positioned(
                top: 50,
                left: 18,
                right: widget.inspectorOpen ? 338 : 18,
                child: _TopBar(
                  item: item,
                  title: title,
                  indexLabel: indexLabel,
                  onClose: widget.onClose,
                  onFavorite: widget.onToggleFavorite,
                  onStar: widget.onSetStar,
                  onResetZoom: _zoomController.reset,
                  onOpenExternally: widget.onOpenExternally,
                  onRevealInExplorer: widget.onRevealInExplorer,
                  onToggleInspector: widget.onToggleInspector,
                  onTrash: widget.onTrash,
                  playing: widget.playing,
                  onTogglePlayback: widget.onTogglePlayback,
                  isFullscreen: widget.isFullscreen,
                  onToggleFullscreen: widget.onToggleFullscreen,
                ),
              ),
              if (widget.hasPrev)
                Positioned(
                  left: 18,
                  top: 0,
                  bottom: 0,
                  child: Center(
                    child: _EdgeButton(
                      icon: Icons.chevron_left_rounded,
                      tooltip: '上一张  ←',
                      onPressed: widget.onPrev,
                    ),
                  ),
                ),
              if (widget.hasNext)
                Positioned(
                  right: widget.inspectorOpen ? 338 : 18,
                  top: 0,
                  bottom: 0,
                  child: Center(
                    child: _EdgeButton(
                      icon: Icons.chevron_right_rounded,
                      tooltip: '下一张  →',
                      onPressed: widget.onNext,
                    ),
                  ),
                ),
              Positioned(
                left: 0,
                right: 0,
                bottom: 16,
                child: IgnorePointer(
                  child: Center(
                    child: FrostedSurface(
                      borderRadius: const BorderRadius.all(
                        Radius.circular(999),
                      ),
                      blur: 14,
                      padding: const EdgeInsets.symmetric(
                        horizontal: 14,
                        vertical: 7,
                      ),
                      child: Text(
                        '← → 切换   ·   F 收藏   ·   1–5 星级   ·   双击 1:1/适应   ·   Esc 返回',
                        style: TextStyle(
                          color: KanalibColors.muted.withValues(alpha: 0.9),
                          fontSize: 11,
                          letterSpacing: 0.2,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _DetailZoomController {
  VoidCallback? _reset;

  void reset() => _reset?.call();
}

class _DetailImage extends StatefulWidget {
  const _DetailImage({
    super.key,
    required this.zoomController,
    required this.item,
  });

  final _DetailZoomController zoomController;
  final WallItemDto item;

  @override
  State<_DetailImage> createState() => _DetailImageState();
}

class _DetailImageState extends State<_DetailImage> {
  double _scale = 0;
  double _fitScale = 1;
  double _maxScale = 4;
  Offset _offset = Offset.zero;
  Size _viewport = Size.zero;
  bool _dragging = false;
  Offset _lastDoubleTap = Offset.zero;

  @override
  void initState() {
    super.initState();
    widget.zoomController._reset = resetZoom;
  }

  double get _zoomFactor => _fitScale > 0 ? (_scale / _fitScale) : 1.0;

  @override
  void didUpdateWidget(covariant _DetailImage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.item.path != widget.item.path) {
      _scale = 0;
      _offset = Offset.zero;
      _dragging = false;
    }
    if (oldWidget.zoomController != widget.zoomController) {
      oldWidget.zoomController._reset = null;
      widget.zoomController._reset = resetZoom;
    }
  }

  @override
  void dispose() {
    if (widget.zoomController._reset == resetZoom) {
      widget.zoomController._reset = null;
    }
    super.dispose();
  }

  void resetZoom() {
    if (!mounted) return;
    setState(() {
      _scale = _fitScale;
      _offset = Offset.zero;
    });
  }

  void _ensureMetrics(Size viewport) {
    _viewport = viewport;
    final iw = math.max(1, widget.item.width).toDouble();
    final ih = math.max(1, widget.item.height).toDouble();
    _fitScale = math.min(viewport.width / iw, viewport.height / ih);
    if (!_fitScale.isFinite || _fitScale <= 0) _fitScale = 1;
    _maxScale = math.max(4.0, math.min(32.0, _fitScale * 24));
    if (_scale <= 0) _scale = _fitScale;
    _scale = _scale.clamp(math.min(1.0, _fitScale), _maxScale).toDouble();
    _offset = _clampOffset(viewport, _scale, _offset);
  }

  Rect _imageRect(Size viewport, double scale) {
    final iw = math.max(1, widget.item.width).toDouble();
    final ih = math.max(1, widget.item.height).toDouble();
    final w = iw * scale;
    final h = ih * scale;
    return Rect.fromCenter(
      center: Offset(
        viewport.width / 2 + _offset.dx,
        viewport.height / 2 + _offset.dy,
      ),
      width: w,
      height: h,
    );
  }

  Offset _clampOffset(Size viewport, double scale, Offset offset) {
    final iw = math.max(1, widget.item.width).toDouble();
    final ih = math.max(1, widget.item.height).toDouble();
    final w = iw * scale;
    final h = ih * scale;
    final maxX = math.max(0.0, (w - viewport.width) / 2);
    final maxY = math.max(0.0, (h - viewport.height) / 2);
    return Offset(
      offset.dx.clamp(-maxX, maxX).toDouble(),
      offset.dy.clamp(-maxY, maxY).toDouble(),
    );
  }

  void _zoomAt(Offset focal, double factor) {
    if (_viewport.isEmpty || factor <= 0 || !factor.isFinite) return;
    final oldRect = _imageRect(_viewport, _scale);
    final imagePoint = Offset(
      (focal.dx - oldRect.left) / _scale,
      (focal.dy - oldRect.top) / _scale,
    );
    final nextScale = (_scale * factor)
        .clamp(math.min(1.0, _fitScale), _maxScale)
        .toDouble();
    if ((nextScale - _scale).abs() < 1e-6) return;
    final iw = math.max(1, widget.item.width).toDouble();
    final ih = math.max(1, widget.item.height).toDouble();
    final nextW = iw * nextScale;
    final nextH = ih * nextScale;
    final topLeft =
        focal - Offset(imagePoint.dx * nextScale, imagePoint.dy * nextScale);
    final center = topLeft + Offset(nextW / 2, nextH / 2);
    setState(() {
      _scale = nextScale;
      _offset = _clampOffset(
        _viewport,
        nextScale,
        center - Offset(_viewport.width / 2, _viewport.height / 2),
      );
    });
  }

  void _toggleOneToOne() {
    if (_viewport.isEmpty) return;
    if ((_scale - _fitScale).abs() > _fitScale * 0.03) {
      resetZoom();
      return;
    }
    final oneToOne = 1.0.clamp(math.min(1.0, _fitScale), _maxScale).toDouble();
    _zoomAt(_lastDoubleTap, oneToOne / _scale);
  }

  void _onPointerSignal(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || _viewport.isEmpty) return;
    final dy = event.scrollDelta.dy;
    if (dy.abs() < 0.01) return;
    final factor = math.exp(-dy * 0.0022);
    _zoomAt(event.localPosition, factor);
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final viewport = constraints.biggest;
        _ensureMetrics(viewport);
        final rect = _imageRect(viewport, _scale);
        final zoomed = _scale > _fitScale * 1.02;
        return MouseRegion(
          cursor: zoomed
              ? (_dragging
                    ? SystemMouseCursors.grabbing
                    : SystemMouseCursors.grab)
              : SystemMouseCursors.basic,
          child: Listener(
            onPointerSignal: _onPointerSignal,
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onDoubleTapDown: (details) {
                _lastDoubleTap = details.localPosition;
              },
              onDoubleTap: _toggleOneToOne,
              onPanStart: zoomed
                  ? (_) => setState(() => _dragging = true)
                  : null,
              onPanUpdate: zoomed
                  ? (details) {
                      setState(() {
                        _offset = _clampOffset(
                          viewport,
                          _scale,
                          _offset + details.delta,
                        );
                      });
                    }
                  : null,
              onPanEnd: zoomed
                  ? (_) => setState(() => _dragging = false)
                  : null,
              onPanCancel: zoomed
                  ? () => setState(() => _dragging = false)
                  : null,
              child: Stack(
                fit: StackFit.expand,
                children: <Widget>[
                  Positioned.fromRect(
                    rect: rect,
                    child: zoomed
                        ? _detailImage()
                        : DraggableImageWrapper(
                            item: widget.item,
                            child: _detailImage(),
                          ),
                  ),
                  if (_scale > _fitScale * 1.02)
                    Positioned(
                      top: 0,
                      left: 0,
                      right: 0,
                      child: IgnorePointer(
                        child: Center(
                          child: FrostedSurface(
                            borderRadius: const BorderRadius.all(
                              Radius.circular(999),
                            ),
                            blur: 12,
                            padding: const EdgeInsets.symmetric(
                              horizontal: 10,
                              vertical: 4,
                            ),
                            child: Text(
                              '${(_zoomFactor * 100).round()}%',
                              style: const TextStyle(
                                color: KanalibColors.ink,
                                fontSize: 11,
                                fontWeight: FontWeight.w700,
                                fontFeatures: <ui.FontFeature>[
                                  ui.FontFeature.tabularFigures(),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }

  Widget _detailImage() {
    final path = firstExistingImagePath(<String?>[
      widget.item.path,
      widget.item.thumb512,
      widget.item.thumb256,
    ]);
    return Image.file(
      File(path),
      fit: BoxFit.contain,
      filterQuality: FilterQuality.high,
      gaplessPlayback: true,
      frameBuilder: (context, child, frame, sync) {
        if (sync || frame != null) return child;
        return const SizedBox.shrink();
      },
      errorBuilder: (context, error, stack) =>
          _DetailError(path: widget.item.path),
    );
  }
}

class _AmbientBackdrop extends StatelessWidget {
  const _AmbientBackdrop({required this.item});

  final WallItemDto item;

  @override
  Widget build(BuildContext context) {
    final source = firstExistingImagePath(<String?>[
      item.thumb512,
      item.thumb256,
      item.path,
    ]);
    if (source.isEmpty) return const SizedBox.shrink();
    return IgnorePointer(
      child: ImageFiltered(
        imageFilter: ui.ImageFilter.blur(sigmaX: 48, sigmaY: 48),
        child: Transform.scale(
          scale: 1.08,
          child: Opacity(
            opacity: 0.34,
            child: Image.file(
              File(source),
              fit: BoxFit.cover,
              filterQuality: FilterQuality.low,
              errorBuilder: (context, error, stack) =>
                  const ColoredBox(color: KanalibColors.canvas),
            ),
          ),
        ),
      ),
    );
  }
}

class _DetailScrim extends StatelessWidget {
  const _DetailScrim();

  @override
  Widget build(BuildContext context) {
    return const DecoratedBox(
      decoration: BoxDecoration(
        gradient: RadialGradient(
          radius: 1.1,
          colors: <Color>[
            Color(0x33050505),
            Color(0xAA050505),
            Color(0xF2050505),
          ],
          stops: <double>[0, 0.62, 1],
        ),
      ),
    );
  }
}

class _TopBar extends StatelessWidget {
  const _TopBar({
    required this.item,
    required this.title,
    required this.indexLabel,
    required this.onClose,
    required this.onFavorite,
    required this.onStar,
    required this.onResetZoom,
    required this.onOpenExternally,
    required this.onRevealInExplorer,
    required this.onToggleInspector,
    required this.onTrash,
    required this.playing,
    required this.onTogglePlayback,
    required this.isFullscreen,
    required this.onToggleFullscreen,
  });

  final WallItemDto item;
  final String title;
  final String indexLabel;
  final VoidCallback onClose;
  final VoidCallback onFavorite;
  final ValueChanged<int> onStar;
  final VoidCallback onResetZoom;
  final VoidCallback onOpenExternally;
  final VoidCallback onRevealInExplorer;
  final VoidCallback onToggleInspector;
  final VoidCallback onTrash;
  final bool playing;
  final VoidCallback onTogglePlayback;
  final bool isFullscreen;
  final VoidCallback onToggleFullscreen;

  @override
  Widget build(BuildContext context) {
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 1180),
        child: FrostedSurface(
          borderRadius: const BorderRadius.all(Radius.circular(18)),
          blur: 22,
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
          boxShadow: const <BoxShadow>[
            BoxShadow(
              color: Color(0x77000000),
              blurRadius: 38,
              offset: Offset(0, 12),
            ),
          ],
          child: Row(
            children: <Widget>[
              _BarIcon(
                icon: Icons.arrow_back_rounded,
                tooltip: '返回  Esc',
                onPressed: onClose,
              ),
              const SizedBox(width: 4),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Text(
                      title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        color: KanalibColors.ink,
                        fontSize: 14,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                    const SizedBox(height: 1),
                    Text(
                      '$indexLabel   ·   ${item.width}×${item.height}'
                      '${item.rating.isEmpty ? '' : '   ·   ${KanalibColors.ratingLabel(item.rating)}'}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        color: KanalibColors.muted,
                        fontSize: 10.5,
                        fontFeatures: <ui.FontFeature>[
                          ui.FontFeature.tabularFigures(),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 8),
              _BarIcon(
                key: const ValueKey<String>('detail-slideshow-toggle'),
                icon: playing ? Icons.pause_rounded : Icons.play_arrow_rounded,
                tooltip: playing ? '暂停放映' : '自动放映（每 4 秒）',
                color: playing ? KanalibColors.accent : KanalibColors.ink,
                onPressed: onTogglePlayback,
              ),
              _BarIcon(
                key: const ValueKey<String>('detail-fullscreen-toggle'),
                icon: isFullscreen
                    ? Icons.fullscreen_exit_rounded
                    : Icons.fullscreen_rounded,
                tooltip: isFullscreen ? '退出全屏' : '全屏',
                onPressed: onToggleFullscreen,
              ),
              _BarIcon(
                icon: Icons.zoom_out_map_rounded,
                tooltip: '缩放复位  0',
                onPressed: onResetZoom,
              ),
              _BarIcon(
                icon: item.favorite
                    ? Icons.favorite_rounded
                    : Icons.favorite_border_rounded,
                tooltip: '收藏  F',
                color: item.favorite
                    ? KanalibColors.favorite
                    : KanalibColors.ink,
                onPressed: onFavorite,
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: List<Widget>.generate(5, (index) {
                    final star = index + 1;
                    return IconButton(
                      tooltip: '$star 星',
                      visualDensity: VisualDensity.compact,
                      padding: EdgeInsets.zero,
                      constraints: const BoxConstraints(
                        minWidth: 25,
                        minHeight: 30,
                      ),
                      onPressed: () => onStar(star),
                      icon: Icon(
                        star <= item.star
                            ? Icons.star_rounded
                            : Icons.star_border_rounded,
                        size: 17,
                        color: star <= item.star
                            ? KanalibColors.star
                            : KanalibColors.muted,
                      ),
                    );
                  }),
                ),
              ),
              Container(
                width: 1,
                height: 22,
                margin: const EdgeInsets.symmetric(horizontal: 5),
                color: KanalibColors.hairline,
              ),
              _BarIcon(
                icon: Icons.open_in_new_rounded,
                tooltip: '用默认应用打开',
                onPressed: onOpenExternally,
              ),
              _BarIcon(
                icon: Icons.folder_open_rounded,
                tooltip: '在资源管理器中显示',
                onPressed: onRevealInExplorer,
              ),
              _BarIcon(
                icon: Icons.tune_rounded,
                tooltip: '信息检查器  I',
                onPressed: onToggleInspector,
              ),
              _BarIcon(
                icon: Icons.delete_outline_rounded,
                tooltip: '移入回收站',
                color: KanalibColors.favorite,
                onPressed: onTrash,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _BarIcon extends StatelessWidget {
  const _BarIcon({
    super.key,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    this.color = KanalibColors.ink,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback onPressed;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return IconButton(
      tooltip: tooltip,
      visualDensity: VisualDensity.compact,
      constraints: const BoxConstraints(minWidth: 34, minHeight: 34),
      padding: EdgeInsets.zero,
      style: IconButton.styleFrom(
        foregroundColor: color,
        hoverColor: KanalibColors.ink.withValues(alpha: 0.08),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      ),
      onPressed: onPressed,
      icon: Icon(icon, size: 18),
    );
  }
}

class _EdgeButton extends StatelessWidget {
  const _EdgeButton({
    required this.icon,
    required this.tooltip,
    required this.onPressed,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    return FrostedSurface(
      borderRadius: const BorderRadius.all(Radius.circular(999)),
      blur: 16,
      boxShadow: const <BoxShadow>[
        BoxShadow(
          color: Color(0x66000000),
          blurRadius: 24,
          offset: Offset(0, 8),
        ),
      ],
      child: IconButton(
        tooltip: tooltip,
        onPressed: onPressed,
        padding: const EdgeInsets.all(10),
        constraints: const BoxConstraints(minWidth: 44, minHeight: 44),
        icon: Icon(icon, size: 26, color: KanalibColors.ink),
      ),
    );
  }
}

class _DetailError extends StatelessWidget {
  const _DetailError({required this.path});

  final String path;

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          const Icon(
            Icons.broken_image_outlined,
            color: KanalibColors.muted,
            size: 36,
          ),
          const SizedBox(height: 10),
          const Text(
            '无法解码这张图片',
            style: TextStyle(color: KanalibColors.ink, fontSize: 13),
          ),
          const SizedBox(height: 4),
          Text(
            path,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            textAlign: TextAlign.center,
            style: const TextStyle(color: KanalibColors.muted, fontSize: 10),
          ),
        ],
      ),
    );
  }
}

String _fileName(String path) {
  final parts = path.split(RegExp(r'[\\/]'));
  return parts.isEmpty ? path : parts.last;
}
