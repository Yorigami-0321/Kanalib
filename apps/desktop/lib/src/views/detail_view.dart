import 'dart:io';
import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../desktop/native_actions.dart';
import '../rust/api/types.dart';
import '../theme/kanalib_theme.dart';
import '../wall/image_paths.dart';
import '../wall/image_pool.dart';
import 'web_parity_format.dart';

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

const int _filmstripRadius = 8;

/// Full-screen detail view aligned 1:1 with `web/src/components/Detail.tsx`.
class DetailView extends StatefulWidget {
  const DetailView({
    super.key,
    required this.item,
    required this.items,
    required this.index,
    required this.sidebarWidth,
    this.imagePool,
    required this.onSelectItem,
    required this.onClose,
    required this.onPrev,
    required this.onNext,
    required this.onToggleInspector,
    required this.inspectorOpen,
    required this.playing,
    required this.onTogglePlayback,
    required this.isFullscreen,
    required this.onToggleFullscreen,
    required this.onToggleMono,
    required this.onToggleMatte,
    required this.onToggleImmersive,
    this.onOpenExternally,
    required this.mono,
    required this.matte,
    required this.immersive,
    this.zoomController,
  });

  final WallItemDto item;
  final List<WallItemDto> items;
  final int index;
  final double sidebarWidth;
  final WallImagePool? imagePool;
  final ValueChanged<WallItemDto> onSelectItem;
  final VoidCallback onClose;
  final VoidCallback onPrev;
  final VoidCallback onNext;
  final VoidCallback onToggleInspector;
  final bool inspectorOpen;
  final bool playing;
  final VoidCallback onTogglePlayback;
  final bool isFullscreen;
  final VoidCallback onToggleFullscreen;
  final VoidCallback onToggleMono;
  final VoidCallback onToggleMatte;
  final VoidCallback onToggleImmersive;
  final ValueChanged<String>? onOpenExternally;
  final bool mono;
  final bool matte;
  final bool immersive;
  final DetailZoomController? zoomController;

  @override
  State<DetailView> createState() => _DetailViewState();
}

class _DetailViewState extends State<DetailView> {
  final FocusNode _focusNode = FocusNode(debugLabel: 'kanalib-detail');
  late DetailZoomController _zoomController =
      widget.zoomController ?? DetailZoomController();
  bool _ownsZoomController = false;
  bool _chromeVisible = true;
  Timer? _idleTimer;
  DateTime _lastWakeAt = DateTime.fromMillisecondsSinceEpoch(0);

  static const Duration _chromeIdle = Duration(seconds: 3);
  static const Duration _wakeThrottle = Duration(milliseconds: 120);

  @override
  void initState() {
    super.initState();
    _ownsZoomController = widget.zoomController == null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focusNode.requestFocus();
    });
    _scheduleIdle();
  }

  @override
  void dispose() {
    _idleTimer?.cancel();
    _focusNode.dispose();
    if (_ownsZoomController) _zoomController.dispose();
    super.dispose();
  }

  @override
  void didUpdateWidget(covariant DetailView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.zoomController != widget.zoomController) {
      if (_ownsZoomController) _zoomController.dispose();
      _zoomController = widget.zoomController ?? DetailZoomController();
      _ownsZoomController = widget.zoomController == null;
    }
    if (oldWidget.inspectorOpen != widget.inspectorOpen ||
        oldWidget.immersive != widget.immersive) {
      if (!_chromeIdleEnabled) {
        _idleTimer?.cancel();
        _idleTimer = null;
        if (!_chromeVisible && mounted) {
          setState(() => _chromeVisible = true);
        }
      } else {
        _scheduleIdle();
      }
    }
  }

  bool get _chromeIdleEnabled =>
      !widget.inspectorOpen && !widget.immersive;

  void _scheduleIdle() {
    _idleTimer?.cancel();
    if (!_chromeIdleEnabled) return;
    _idleTimer = Timer(_chromeIdle, () {
      if (!mounted || !_chromeIdleEnabled) return;
      setState(() => _chromeVisible = false);
    });
  }

  void _wakeChrome() {
    _scheduleIdle();
    if (_chromeVisible) return;
    final now = DateTime.now();
    if (now.difference(_lastWakeAt) < _wakeThrottle) return;
    _lastWakeAt = now;
    if (mounted) setState(() => _chromeVisible = true);
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    // The desktop shell owns all shortcuts, including detail navigation.
    // Key presses still wake the chrome so idle hiding never eats input.
    if (event is KeyDownEvent || event is KeyRepeatEvent) {
      _wakeChrome();
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final item = widget.item;
    final displayIndex = widget.items.indexWhere(
      (entry) => entry.id == item.id,
    );
    final index = displayIndex >= 0 ? displayIndex : widget.index;
    final total = widget.items.length;
    final hasPrev = index > 0;
    final hasNext = index >= 0 && index + 1 < total;
    final rightInset = widget.inspectorOpen ? kInspectorWidth + 18 : 18.0;
    final filmstripStart = math.max(0, index - _filmstripRadius);
    final filmstripEnd = math.min(total, index + _filmstripRadius + 1);
    final filmstrip = index < 0 || total <= 1
        ? const <WallItemDto>[]
        : widget.items.sublist(filmstripStart, filmstripEnd);
    final chromeOpacity = _chromeVisible ? 1.0 : 0.0;
    final chromeInteractive = _chromeVisible;

    return Focus(
      focusNode: _focusNode,
      autofocus: true,
      onKeyEvent: _onKey,
      child: Listener(
        behavior: HitTestBehavior.opaque,
        onPointerDown: (_) {
          _focusNode.requestFocus();
          _wakeChrome();
        },
        onPointerMove: (_) => _wakeChrome(),
        onPointerSignal: (_) => _wakeChrome(),
        onPointerHover: (_) => _wakeChrome(),
        child: ColoredBox(
          color: KanalibColors.canvas,
          child: Stack(
            fit: StackFit.expand,
            children: <Widget>[
              _AmbientBackdrop(item: item, mono: widget.mono),
              const _DetailScrim(),
              Positioned.fill(
                child: Padding(
                  padding: widget.matte
                      ? const EdgeInsets.fromLTRB(72, 72, 72, 96)
                      : EdgeInsets.zero,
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
                      imagePool: widget.imagePool,
                      mono: widget.mono,
                      rightInset: widget.inspectorOpen ? kInspectorWidth : 0,
                      onPrev: hasPrev ? widget.onPrev : null,
                      onNext: hasNext ? widget.onNext : null,
                      onOpenExternally: widget.onOpenExternally,
                    ),
                  ),
                ),
              ),
              if (!widget.immersive) ...<Widget>[
                Positioned(
                  top: 48,
                  right: rightInset,
                  child: _ChromeFade(
                    visible: chromeOpacity,
                    interactive: chromeInteractive,
                    child: _GlassToolbar(
                      key: const ValueKey<String>('detail-topbar'),
                      onTogglePlayback: widget.onTogglePlayback,
                      playing: widget.playing,
                      matte: widget.matte,
                      onToggleMatte: widget.onToggleMatte,
                      mono: widget.mono,
                      onToggleMono: widget.onToggleMono,
                      immersive: widget.immersive,
                      onToggleImmersive: widget.onToggleImmersive,
                      infoOpen: widget.inspectorOpen,
                      onToggleInfo: widget.onToggleInspector,
                      isFullscreen: widget.isFullscreen,
                      onToggleFullscreen: widget.onToggleFullscreen,
                      onClose: widget.onClose,
                    ),
                  ),
                ),
                if (hasPrev)
                  Positioned(
                    left: widget.sidebarWidth + 18,
                    top: 0,
                    bottom: 0,
                    child: Center(
                      child: _ChromeFade(
                        visible: chromeOpacity,
                        interactive: chromeInteractive,
                        child: _EdgeButton(
                          key: const ValueKey<String>('detail-prev'),
                          icon: Icons.chevron_left_rounded,
                          tooltip: '上一张（←）',
                          onPressed: widget.onPrev,
                        ),
                      ),
                    ),
                  ),
                if (hasNext)
                  Positioned(
                    right: rightInset,
                    top: 0,
                    bottom: 0,
                    child: Center(
                      child: _ChromeFade(
                        visible: chromeOpacity,
                        interactive: chromeInteractive,
                        child: _EdgeButton(
                          key: const ValueKey<String>('detail-next'),
                          icon: Icons.chevron_right_rounded,
                          tooltip: '下一张（→）',
                          onPressed: widget.onNext,
                        ),
                      ),
                    ),
                  ),
                Positioned(
                  left: widget.sidebarWidth + 24,
                  right: widget.inspectorOpen ? kInspectorWidth + 18 : 24,
                  bottom: 16,
                  child: _ChromeFade(
                    visible: chromeOpacity,
                    interactive: chromeInteractive,
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.end,
                      children: <Widget>[
                        Flexible(
                          flex: 5,
                          child: Align(
                            alignment: Alignment.bottomLeft,
                            child: ConstrainedBox(
                              constraints: const BoxConstraints(maxWidth: 640),
                              child: Padding(
                                padding: const EdgeInsets.only(bottom: 4),
                                child: _Caption(
                                  item: item,
                                  index: index,
                                  total: total,
                                ),
                              ),
                            ),
                          ),
                        ),
                        if (filmstrip.length > 1) ...<Widget>[
                          const SizedBox(width: 16),
                          Expanded(
                            flex: 6,
                            child: Align(
                              alignment: Alignment.bottomCenter,
                              child: _Filmstrip(
                                items: filmstrip,
                                activeId: item.id,
                                onSelect: (entry) {
                                  if (entry.id != item.id) {
                                    widget.onSelectItem(entry);
                                  }
                                },
                              ),
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
              ],
              if (widget.immersive)
                Positioned(
                  left: 0,
                  right: 0,
                  bottom: 22,
                  child: Center(
                    child: GestureDetector(
                      key: const ValueKey<String>('detail-immersive-exit'),
                      onTap: widget.onToggleImmersive,
                      child: Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 16,
                          vertical: 8,
                        ),
                        decoration: BoxDecoration(
                          color: const Color(0x8C08080A),
                          borderRadius: BorderRadius.circular(999),
                          border: Border.all(
                            color: KanalibColors.ink.withValues(alpha: 0.14),
                          ),
                        ),
                        child: Text(
                          '沉浸模式 · 退出',
                          style: TextStyle(
                            color: KanalibColors.ink.withValues(alpha: 0.62),
                            fontSize: 13,
                            letterSpacing: 0.5,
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

class _Caption extends StatelessWidget {
  const _Caption({
    required this.item,
    required this.index,
    required this.total,
  });

  final WallItemDto item;
  final int index;
  final int total;

  @override
  Widget build(BuildContext context) {
    final number = (index + 1).toString().padLeft(2, '0');
    final date = formatDateTime(item.mtime).split(' ').first;
    final meta = index >= 0
        ? '$number / $total  ·  ${item.width} × ${item.height}  ·  '
              '${ratingLabel(item.rating)}  ·  $date'
        : '${item.width} × ${item.height}  ·  '
              '${ratingLabel(item.rating)}  ·  $date';
    return Column(
      key: const ValueKey<String>('detail-caption'),
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Text(
          heroTitleOf(item),
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
          style: const TextStyle(
            color: Color(0xFFF7F4EE),
            fontSize: 30,
            fontWeight: FontWeight.w600,
            letterSpacing: -0.6,
            height: 1.18,
            shadows: <Shadow>[
              Shadow(
                color: Color(0xCC000000),
                blurRadius: 24,
                offset: Offset(0, 2),
              ),
              Shadow(
                color: Color(0xE6000000),
                blurRadius: 4,
                offset: Offset(0, 1),
              ),
            ],
          ),
        ),
        const SizedBox(height: 8),
        Text(
          meta,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            color: const Color(0xFFF7F4EE).withValues(alpha: 0.68),
            fontSize: 11.5,
            letterSpacing: 0.6,
            fontFeatures: const <ui.FontFeature>[
              ui.FontFeature.tabularFigures(),
            ],
            shadows: const <Shadow>[
              Shadow(
                color: Color(0xCC000000),
                blurRadius: 12,
                offset: Offset(0, 1),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _Filmstrip extends StatefulWidget {
  const _Filmstrip({
    required this.items,
    required this.activeId,
    required this.onSelect,
  });

  final List<WallItemDto> items;
  final String activeId;
  final ValueChanged<WallItemDto> onSelect;

  @override
  State<_Filmstrip> createState() => _FilmstripState();
}

class _FilmstripState extends State<_Filmstrip> {
  final ScrollController _scroll = ScrollController();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _centerActive());
  }

  @override
  void didUpdateWidget(covariant _Filmstrip oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.activeId != widget.activeId) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _centerActive());
    }
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _centerActive() {
    if (!mounted || !_scroll.hasClients) return;
    final index = widget.items.indexWhere(
      (entry) => entry.id == widget.activeId,
    );
    if (index < 0) return;
    const extent = 44.0 + 6;
    final target = index * extent + 22 - _scroll.position.viewportDimension / 2;
    final clamped = target.clamp(0.0, _scroll.position.maxScrollExtent);
    _scroll.animateTo(
      clamped,
      duration: const Duration(milliseconds: 220),
      curve: Curves.easeOutCubic,
    );
  }

  @override
  Widget build(BuildContext context) {
    return Listener(
      onPointerSignal: (event) {
        if (event is! PointerScrollEvent) return;
        if (!_scroll.hasClients) return;
        final delta = event.scrollDelta.dx.abs() > 0.01
            ? event.scrollDelta.dx
            : event.scrollDelta.dy;
        if (delta.abs() < 0.01) return;
        final target = (_scroll.position.pixels + delta).clamp(
          0.0,
          _scroll.position.maxScrollExtent,
        );
        _scroll.jumpTo(target);
      },
      child: FrostedSurface(
        key: const ValueKey<String>('detail-filmstrip'),
        borderRadius: const BorderRadius.all(Radius.circular(12)),
        blur: 14,
        tint: const Color(0x800C0C0E),
        borderColor: KanalibColors.ink.withValues(alpha: 0.10),
        padding: const EdgeInsets.fromLTRB(6, 9, 6, 6),
        boxShadow: const <BoxShadow>[
          BoxShadow(
            color: Color(0x66000000),
            blurRadius: 36,
            offset: Offset(0, 12),
          ),
        ],
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 720),
          child: SingleChildScrollView(
            controller: _scroll,
            scrollDirection: Axis.horizontal,
            clipBehavior: Clip.none,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                for (final entry in widget.items)
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 3),
                    child: _FilmstripItem(
                      key: ValueKey<String>(
                        'detail-filmstrip-item-${entry.id}',
                      ),
                      item: entry,
                      active: entry.id == widget.activeId,
                      onTap: () => widget.onSelect(entry),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _FilmstripItem extends StatefulWidget {
  const _FilmstripItem({
    super.key,
    required this.item,
    required this.active,
    required this.onTap,
  });

  final WallItemDto item;
  final bool active;
  final VoidCallback onTap;

  @override
  State<_FilmstripItem> createState() => _FilmstripItemState();
}

class _FilmstripItemState extends State<_FilmstripItem> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final path = firstExistingImagePath(<String?>[
      widget.item.thumb256,
      widget.item.thumb512,
      widget.item.path,
    ]);
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 180),
        curve: Curves.easeOutCubic,
        transform: Matrix4.translationValues(
          0,
          widget.active ? -3 : (_hovered ? -3 : 0),
          0,
        ),
        width: 44,
        height: 44,
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(8),
          border: Border.all(
            color: widget.active
                ? KanalibColors.accent
                : (_hovered
                      ? KanalibColors.ink.withValues(alpha: 0.22)
                      : Colors.transparent),
            width: widget.active ? 2 : 1,
          ),
          color: const Color(0xFF101012),
        ),
        child: ClipRRect(
          borderRadius: BorderRadius.circular(7),
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: widget.onTap,
            child: Opacity(
              opacity: widget.active || _hovered ? 1 : 0.62,
              child: path.isEmpty
                  ? const SizedBox.shrink()
                  : Image.file(
                      File(path),
                      fit: BoxFit.cover,
                      gaplessPlayback: true,
                      errorBuilder: (context, error, stack) =>
                          const SizedBox.shrink(),
                    ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Fades a chrome cluster and drops its pointer handling once hidden.
class _ChromeFade extends StatelessWidget {
  const _ChromeFade({
    required this.visible,
    required this.interactive,
    required this.child,
  });

  final double visible;
  final bool interactive;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return IgnorePointer(
      ignoring: !interactive,
      child: AnimatedOpacity(
        opacity: visible,
        duration: const Duration(milliseconds: 220),
        curve: Curves.easeOutCubic,
        child: child,
      ),
    );
  }
}

class _GlassToolbar extends StatelessWidget {
  const _GlassToolbar({
    super.key,
    required this.onTogglePlayback,
    required this.playing,
    required this.matte,
    required this.onToggleMatte,
    required this.mono,
    required this.onToggleMono,
    required this.immersive,
    required this.onToggleImmersive,
    required this.infoOpen,
    required this.onToggleInfo,
    required this.isFullscreen,
    required this.onToggleFullscreen,
    required this.onClose,
  });

  final VoidCallback onTogglePlayback;
  final bool playing;
  final bool matte;
  final VoidCallback onToggleMatte;
  final bool mono;
  final VoidCallback onToggleMono;
  final bool immersive;
  final VoidCallback onToggleImmersive;
  final bool infoOpen;
  final VoidCallback onToggleInfo;
  final bool isFullscreen;
  final VoidCallback onToggleFullscreen;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    return FrostedSurface(
      borderRadius: const BorderRadius.all(Radius.circular(999)),
      blur: 16,
      tint: const Color(0xAD0C0C0F),
      borderColor: KanalibColors.ink.withValues(alpha: 0.14),
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 5),
      boxShadow: const <BoxShadow>[
        BoxShadow(
          color: Color(0x7A000000),
          blurRadius: 38,
          offset: Offset(0, 12),
        ),
      ],
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          _ToolButton(
            key: const ValueKey<String>('detail-slideshow-toggle'),
            tooltip: playing ? '暂停放映（P）' : '自动放映（P）',
            active: playing,
            onPressed: onTogglePlayback,
            icon: Icon(
              playing ? Icons.pause_rounded : Icons.play_arrow_rounded,
              size: 16,
            ),
          ),
          _ToolButton(
            key: const ValueKey<String>('detail-matte-toggle'),
            tooltip: matte ? '退出留白画框（M）' : '留白画框（M）',
            active: matte,
            onPressed: onToggleMatte,
            icon: _MatteGlyph(
              color: matte
                  ? KanalibColors.accent
                  : KanalibColors.ink.withValues(alpha: 0.8),
            ),
          ),
          _ToolButton(
            key: const ValueKey<String>('detail-mono-toggle'),
            tooltip: mono ? '恢复彩色（N）' : '单色预览（N）',
            active: mono,
            onPressed: onToggleMono,
            icon: const Icon(Icons.contrast_rounded, size: 16),
          ),
          _ToolButton(
            key: const ValueKey<String>('detail-immersive-toggle'),
            tooltip: '沉浸模式（H）',
            active: immersive,
            onPressed: onToggleImmersive,
            icon: const Icon(Icons.visibility_outlined, size: 16),
          ),
          Container(
            width: 1,
            height: 18,
            margin: const EdgeInsets.symmetric(horizontal: 3),
            color: KanalibColors.ink.withValues(alpha: 0.14),
          ),
          _ToolButton(
            key: const ValueKey<String>('detail-info-toggle'),
            tooltip: infoOpen ? '收起信息（I）' : '显示信息（I）',
            active: infoOpen,
            onPressed: onToggleInfo,
            icon: const Icon(Icons.info_outline_rounded, size: 18),
          ),
          _ToolButton(
            key: const ValueKey<String>('detail-fullscreen-toggle'),
            tooltip: '全屏（F）',
            onPressed: onToggleFullscreen,
            icon: Icon(
              isFullscreen
                  ? Icons.fullscreen_exit_rounded
                  : Icons.fullscreen_rounded,
              size: 18,
            ),
          ),
          _ToolButton(
            key: const ValueKey<String>('detail-close'),
            tooltip: '返回列表（Esc）',
            onPressed: onClose,
            icon: const Icon(Icons.close_rounded, size: 18),
          ),
        ],
      ),
    );
  }
}

class _ToolButton extends StatelessWidget {
  const _ToolButton({
    super.key,
    required this.tooltip,
    required this.onPressed,
    required this.icon,
    this.active = false,
  });

  final String tooltip;
  final VoidCallback onPressed;
  final Widget icon;
  final bool active;

  @override
  Widget build(BuildContext context) {
    final foreground = active
        ? KanalibColors.accent
        : KanalibColors.ink.withValues(alpha: 0.8);
    return IconButton(
      tooltip: tooltip,
      onPressed: onPressed,
      padding: EdgeInsets.zero,
      visualDensity: VisualDensity.compact,
      constraints: const BoxConstraints.tightFor(width: 34, height: 34),
      style: IconButton.styleFrom(
        foregroundColor: foreground,
        backgroundColor: active
            ? KanalibColors.accent.withValues(alpha: 0.16)
            : Colors.transparent,
        hoverColor: KanalibColors.ink.withValues(alpha: 0.14),
        shape: const CircleBorder(),
      ),
      icon: IconTheme(
        data: IconThemeData(color: foreground, size: 18),
        child: icon,
      ),
    );
  }
}

class _MatteGlyph extends StatelessWidget {
  const _MatteGlyph({required this.color});

  final Color color;

  @override
  Widget build(BuildContext context) {
    return CustomPaint(
      size: const Size(16, 16),
      painter: _MatteGlyphPainter(color),
    );
  }
}

class _MatteGlyphPainter extends CustomPainter {
  const _MatteGlyphPainter(this.color);

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.5
      ..color = color;
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        const Rect.fromLTWH(1, 1, 14, 14),
        const Radius.circular(1.5),
      ),
      paint,
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        const Rect.fromLTWH(4.5, 4.5, 7, 7),
        const Radius.circular(0.8),
      ),
      paint,
    );
  }

  @override
  bool shouldRepaint(covariant _MatteGlyphPainter oldDelegate) =>
      oldDelegate.color != color;
}

class _EdgeButton extends StatelessWidget {
  const _EdgeButton({
    super.key,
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
      blur: 12,
      tint: const Color(0x8F0C0C10),
      borderColor: KanalibColors.ink.withValues(alpha: 0.16),
      boxShadow: const <BoxShadow>[
        BoxShadow(
          color: Color(0x6B000000),
          blurRadius: 30,
          offset: Offset(0, 10),
        ),
      ],
      child: IconButton(
        tooltip: tooltip,
        onPressed: onPressed,
        padding: const EdgeInsets.all(10),
        constraints: const BoxConstraints.tightFor(width: 46, height: 46),
        style: IconButton.styleFrom(
          foregroundColor: KanalibColors.ink.withValues(alpha: 0.88),
          hoverColor: KanalibColors.ink.withValues(alpha: 0.10),
          shape: const CircleBorder(),
        ),
        icon: Icon(icon, size: 22),
      ),
    );
  }
}

/// Shell-owned handle for the currently mounted detail image zoom.
class DetailZoomController {
  VoidCallback? _reset;
  VoidCallback? _zoomIn;
  VoidCallback? _zoomOut;

  void reset() => _reset?.call();
  void zoomIn() => _zoomIn?.call();
  void zoomOut() => _zoomOut?.call();

  void _detach() {
    _reset = null;
    _zoomIn = null;
    _zoomOut = null;
  }

  void dispose() => _detach();
}

class _DetailImage extends StatefulWidget {
  const _DetailImage({
    super.key,
    required this.zoomController,
    required this.item,
    this.imagePool,
    required this.mono,
    this.rightInset = 0,
    this.onPrev,
    this.onNext,
    this.onOpenExternally,
  });

  final DetailZoomController zoomController;
  final WallItemDto item;
  final WallImagePool? imagePool;
  final bool mono;
  final double rightInset;
  final VoidCallback? onPrev;
  final VoidCallback? onNext;
  final ValueChanged<String>? onOpenExternally;

  @override
  State<_DetailImage> createState() => _DetailImageState();
}

class _DetailImageState extends State<_DetailImage> {
  double _scale = 0;
  double _fitScale = 1;
  double _maxScale = 4;
  Offset _offset = Offset.zero;
  Size _viewport = Size.zero;
  bool _isFit = true;
  bool _dragging = false;
  bool _loadOriginal = false;
  Offset _lastDoubleTap = Offset.zero;
  ImageProvider? _trackedProvider;
  ui.Image? _preview;
  String? _previewPath;
  int _reloadNonce = 0;
  double _wheelNavAccum = 0;
  DateTime _lastWheelNavAt = DateTime.fromMillisecondsSinceEpoch(0);
  Timer? _wheelNavReset;

  static const int _hugePixelThreshold = 100000000;
  static const int _maxCacheDimension = 2560;
  static const double _wheelNavThreshold = 80;
  static const Duration _wheelNavCooldown = Duration(milliseconds: 450);
  static const Set<String> _videoExtensions = <String>{
    '.mp4',
    '.webm',
    '.mov',
    '.mkv',
    '.avi',
    '.m4v',
  };

  @override
  void initState() {
    super.initState();
    _bindZoomController(widget.zoomController);
    _syncPreview();
  }

  void _bindZoomController(DetailZoomController controller) {
    controller._reset = resetZoom;
    controller._zoomIn = () => _zoomBy(1.35);
    controller._zoomOut = () => _zoomBy(1 / 1.35);
  }

  void _zoomBy(double factor) {
    if (_viewport.isEmpty) return;
    _zoomAt(
      Offset(_viewport.width / 2, _viewport.height / 2),
      factor,
      manual: true,
    );
  }

  void _syncPreview() {
    if (_previewPath == widget.item.path) return;
    _preview?.dispose();
    _preview = null;
    _previewPath = widget.item.path;
    final pool = widget.imagePool;
    if (pool == null) return;
    final image =
        pool.getBestAvailable(widget.item, 't512') ??
        pool.getBestAvailable(widget.item, 't256');
    if (image != null && image.width > 0 && image.height > 0) {
      _preview = image.clone();
    }
  }

  /// Picks up the wall decode that finished after this route opened.
  void _adoptPreview(ui.Image image) {
    if (_preview != null || _previewPath != widget.item.path) return;
    _preview = image.clone();
  }

  double get _zoomFactor => _fitScale > 0 ? (_scale / _fitScale) : 1.0;

  bool get _isVideo {
    final lower = widget.item.path.toLowerCase();
    return _videoExtensions.any(lower.endsWith);
  }

  bool get _isHuge =>
      widget.item.width * widget.item.height > _hugePixelThreshold;

  @override
  void didUpdateWidget(covariant _DetailImage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.item.path != widget.item.path) {
      _evictTrackedProvider();
      _scale = 0;
      _offset = Offset.zero;
      _isFit = true;
      _dragging = false;
      _loadOriginal = false;
      _reloadNonce = 0;
      _syncPreview();
    } else if (oldWidget.imagePool != widget.imagePool) {
      _syncPreview();
    }
    if (oldWidget.zoomController != widget.zoomController) {
      oldWidget.zoomController._detach();
      _bindZoomController(widget.zoomController);
    }
  }

  @override
  void dispose() {
    _wheelNavReset?.cancel();
    _evictTrackedProvider();
    _preview?.dispose();
    _preview = null;
    widget.zoomController._detach();
    super.dispose();
  }

  void _evictTrackedProvider() {
    final provider = _trackedProvider;
    _trackedProvider = null;
    if (provider != null) unawaited(provider.evict());
  }

  void _loadOriginalImage() {
    if (_loadOriginal) return;
    _evictTrackedProvider();
    setState(() => _loadOriginal = true);
  }

  void resetZoom() {
    if (!mounted) return;
    setState(() {
      _isFit = true;
      _scale = _fitScale;
      _offset = Offset.zero;
    });
  }

  /// Width available to the image, excluding the inspector drawer.
  double _usableWidth(Size viewport) =>
      math.max(1.0, viewport.width - math.max(0.0, widget.rightInset));

  void _ensureMetrics(Size viewport) {
    _viewport = viewport;
    final iw = math.max(1, widget.item.width).toDouble();
    final ih = math.max(1, widget.item.height).toDouble();
    final usableWidth = _usableWidth(viewport);
    _fitScale = math.min(usableWidth / iw, viewport.height / ih);
    if (!_fitScale.isFinite || _fitScale <= 0) _fitScale = 1;
    _maxScale = math.max(4.0, math.min(32.0, _fitScale * 24));
    if (_isFit || _scale <= 0) {
      _scale = _fitScale;
      _offset = Offset.zero;
      return;
    }
    _scale = _scale.clamp(math.min(1.0, _fitScale), _maxScale).toDouble();
    _offset = _clampOffset(viewport, _scale, _offset);
  }

  Rect _imageRect(Size viewport, double scale) {
    final iw = math.max(1, widget.item.width).toDouble();
    final ih = math.max(1, widget.item.height).toDouble();
    final w = iw * scale;
    final h = ih * scale;
    final usableWidth = _usableWidth(viewport);
    return Rect.fromCenter(
      center: Offset(
        usableWidth / 2 + _offset.dx,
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
    final usableWidth = _usableWidth(viewport);
    final maxX = math.max(0.0, (w - usableWidth) / 2);
    final maxY = math.max(0.0, (h - viewport.height) / 2);
    return Offset(
      offset.dx.clamp(-maxX, maxX).toDouble(),
      offset.dy.clamp(-maxY, maxY).toDouble(),
    );
  }

  void _zoomAt(Offset focal, double factor, {bool manual = false}) {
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
      if (manual) _isFit = false;
      _scale = nextScale;
      _offset = _clampOffset(
        _viewport,
        nextScale,
        center - Offset(_usableWidth(_viewport) / 2, _viewport.height / 2),
      );
    });
  }

  void _toggleOneToOne() {
    if (_viewport.isEmpty) return;
    if ((_scale - _fitScale).abs() > _fitScale * 0.03) {
      resetZoom();
      return;
    }
    // Small images that already fit at ~1× should magnify past their pixel
    // size, otherwise double-click would shrink them back to 1.0.
    final target = _fitScale >= 0.9 ? _fitScale * 2.0 : 1.0;
    final clamped = target
        .clamp(math.min(1.0, _fitScale), _maxScale)
        .toDouble();
    _zoomAt(_lastDoubleTap, clamped / _scale, manual: true);
  }

  void _onPointerSignal(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || _viewport.isEmpty) return;
    final dx = event.scrollDelta.dx;
    final dy = event.scrollDelta.dy;
    if (dx.abs() < 0.01 && dy.abs() < 0.01) return;
    final control =
        HardwareKeyboard.instance.isControlPressed ||
        HardwareKeyboard.instance.isMetaPressed;
    if (control) {
      final factor = math.exp(-dy * 0.0022);
      _zoomAt(event.localPosition, factor, manual: true);
      return;
    }
    if (_scale > _fitScale * 1.02) {
      setState(() {
        _offset = _clampOffset(
          _viewport,
          _scale,
          _offset - Offset(dx, dy),
        );
      });
      return;
    }
    final horizontal =
        HardwareKeyboard.instance.isShiftPressed && dx.abs() < 0.5 ? dy : dx;
    final vertical =
        HardwareKeyboard.instance.isShiftPressed && dx.abs() < 0.5 ? 0.0 : dy;
    if (horizontal.abs() < vertical.abs() * 0.8) return;
    _wheelNavAccum += horizontal;
    _wheelNavReset?.cancel();
    _wheelNavReset = Timer(const Duration(milliseconds: 260), () {
      _wheelNavAccum = 0;
    });
    if (_wheelNavAccum.abs() < _wheelNavThreshold) return;
    final now = DateTime.now();
    if (now.difference(_lastWheelNavAt) < _wheelNavCooldown) return;
    _lastWheelNavAt = now;
    final direction = _wheelNavAccum > 0 ? 1 : -1;
    _wheelNavAccum = 0;
    if (direction > 0) {
      widget.onNext?.call();
    } else {
      widget.onPrev?.call();
    }
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final viewport = constraints.biggest;
        _ensureMetrics(viewport);
        if (_isVideo) {
          return _buildVideoFallback(context, viewport);
        }
        final rect = _imageRect(viewport, _scale);
        final zoomed = _scale > _fitScale * 1.02;
        return Stack(
          fit: StackFit.expand,
          children: <Widget>[
            Positioned.fill(
              child: MouseRegion(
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
                              ? _detailImage(context, viewport)
                              : DraggableImageWrapper(
                                  item: widget.item,
                                  child: _detailImage(context, viewport),
                                ),
                        ),
                        if (_scale > _fitScale * 1.02)
                          Positioned(
                            top: 48,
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
              ),
            ),
            if (_isHuge && !_loadOriginal)
              Positioned(
                left: 0,
                right: 0,
                bottom: 150,
                child: Center(
                  child: GestureDetector(
                    key: const ValueKey<String>('detail-huge-load'),
                    behavior: HitTestBehavior.opaque,
                    onTap: _loadOriginalImage,
                    child: FrostedSurface(
                      borderRadius: const BorderRadius.all(
                        Radius.circular(999),
                      ),
                      blur: 14,
                      tint: const Color(0xCC0C0C0C),
                      borderColor: KanalibColors.ink.withValues(alpha: 0.16),
                      padding: const EdgeInsets.symmetric(
                        horizontal: 13,
                        vertical: 7,
                      ),
                      child: Text(
                        '超大图（${(widget.item.width * widget.item.height / 1000000).round()} MP）'
                        ' · 点击加载原图',
                        style: TextStyle(
                          color: KanalibColors.ink.withValues(alpha: 0.82),
                          fontSize: 11.5,
                          letterSpacing: 0.2,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
          ],
        );
      },
    );
  }

  Widget _buildVideoFallback(BuildContext context, Size viewport) {
    final provider = _providerFor(context, viewport);
    _trackedProvider = provider;
    final preview = Image(
      image: provider,
      fit: BoxFit.contain,
      filterQuality: FilterQuality.medium,
      gaplessPlayback: true,
      errorBuilder: (context, error, stack) => Center(
        child: Icon(
          Icons.movie_outlined,
          color: KanalibColors.ink.withValues(alpha: 0.28),
          size: 54,
        ),
      ),
    );
    return ColoredBox(
      color: const Color(0xFF050505),
      child: Stack(
        fit: StackFit.expand,
        children: <Widget>[
          Center(
            child: widget.mono
                ? ColorFiltered(colorFilter: _monoFilter, child: preview)
                : preview,
          ),
          Center(
            child: InkWell(
              key: const ValueKey<String>('detail-video-open'),
              onTap: () => widget.onOpenExternally?.call(widget.item.path),
              borderRadius: BorderRadius.circular(999),
              child: FrostedSurface(
                borderRadius: const BorderRadius.all(Radius.circular(999)),
                blur: 18,
                tint: const Color(0xD90C0C0C),
                borderColor: KanalibColors.ink.withValues(alpha: 0.18),
                padding: const EdgeInsets.symmetric(
                  horizontal: 18,
                  vertical: 11,
                ),
                boxShadow: const <BoxShadow>[
                  BoxShadow(
                    color: Color(0x7A000000),
                    blurRadius: 32,
                    offset: Offset(0, 10),
                  ),
                ],
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    const Icon(
                      Icons.play_arrow_rounded,
                      size: 19,
                      color: KanalibColors.ink,
                    ),
                    const SizedBox(width: 6),
                    Text(
                      '用系统播放器打开',
                      style: TextStyle(
                        color: KanalibColors.ink.withValues(alpha: 0.9),
                        fontSize: 12.5,
                        fontWeight: FontWeight.w600,
                        letterSpacing: 0.3,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  ImageProvider _providerFor(BuildContext context, Size viewport) {
    final preview = _isVideo || (_isHuge && !_loadOriginal);
    final path = preview
        ? firstExistingImagePath(<String?>[
            widget.item.thumb512,
            widget.item.thumb256,
            widget.item.path,
          ])
        : firstExistingImagePath(<String?>[
            widget.item.path,
            widget.item.thumb512,
            widget.item.thumb256,
          ]);
    final base = _reloadNonce == 0
        ? FileImage(File(path))
        : _NonceFileImage(File(path), _reloadNonce);
    if (preview || _loadOriginal || _zoomFactor > 1.25) return base;
    final width = widget.item.width;
    final height = widget.item.height;
    if (width <= 0 || height <= 0) return base;
    final dpr = MediaQuery.devicePixelRatioOf(context);
    final viewportMax = math.max(viewport.width, viewport.height) * dpr;
    final cap = math.min(
      _maxCacheDimension.toDouble(),
      math.max(1.0, viewportMax),
    );
    final sourceMax = math.max(width, height).toDouble();
    if (cap >= sourceMax) return base;
    final scale = cap / sourceMax;
    return ResizeImage(
      base,
      width: math.max(1, (width * scale).round()),
      height: math.max(1, (height * scale).round()),
      policy: ResizeImagePolicy.fit,
      allowUpscaling: false,
    );
  }

  void _retry() {
    _evictTrackedProvider();
    setState(() {
      _reloadNonce += 1;
      _isFit = true;
    });
  }

  Widget _detailImage(BuildContext context, Size viewport) {
    final provider = _providerFor(context, viewport);
    _trackedProvider = provider;
    final pool = widget.imagePool;
    if (pool != null) {
      final late =
          pool.getBestAvailable(widget.item, 't512') ??
          pool.getBestAvailable(widget.item, 't256');
      if (late != null && late.width > 0 && late.height > 0) {
        _adoptPreview(late);
      }
    }
    final preview = _preview;
    final image = Stack(
      fit: StackFit.expand,
      children: <Widget>[
        if (preview != null)
          RawImage(
            image: preview,
            fit: BoxFit.contain,
            filterQuality: FilterQuality.medium,
          ),
        Image(
          image: provider,
          fit: BoxFit.contain,
          filterQuality: FilterQuality.high,
          gaplessPlayback: true,
          frameBuilder: (context, child, frame, sync) {
            if (sync || frame != null) return child;
            return const SizedBox.shrink();
          },
          errorBuilder: (context, error, stack) =>
              _DetailError(path: widget.item.path, onRetry: _retry),
        ),
      ],
    );
    if (!widget.mono) return image;
    return ColorFiltered(colorFilter: _monoFilter, child: image);
  }
}

class _AmbientBackdrop extends StatelessWidget {
  const _AmbientBackdrop({required this.item, required this.mono});

  final WallItemDto item;
  final bool mono;

  @override
  Widget build(BuildContext context) {
    final source = firstExistingImagePath(<String?>[
      item.thumb512,
      item.thumb256,
      item.path,
    ]);
    if (source.isEmpty) return const SizedBox.shrink();
    final image = Image.file(
      File(source),
      fit: BoxFit.cover,
      filterQuality: FilterQuality.low,
      errorBuilder: (context, error, stack) =>
          const ColoredBox(color: KanalibColors.canvas),
    );
    return IgnorePointer(
      child: ClipRect(
        child: ImageFiltered(
          imageFilter: ui.ImageFilter.blur(
            sigmaX: 48,
            sigmaY: 48,
            tileMode: ui.TileMode.clamp,
          ),
          child: Transform.scale(
            scale: 1.15,
            child: Opacity(
              opacity: 0.34,
              child: mono
                  ? ColorFiltered(colorFilter: _monoFilter, child: image)
                  : image,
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

/// [FileImage] with a reload nonce so retrying forces a fresh decode.
class _NonceFileImage extends FileImage {
  const _NonceFileImage(super.file, this.nonce) : super();

  final int nonce;

  @override
  bool operator ==(Object other) =>
      other is _NonceFileImage &&
      other.file.path == file.path &&
      other.nonce == nonce;

  @override
  int get hashCode => Object.hash(file.path, nonce);
}

class _DetailError extends StatelessWidget {
  const _DetailError({required this.path, this.onRetry});

  final String path;
  final VoidCallback? onRetry;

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
          if (onRetry != null) ...<Widget>[
            const SizedBox(height: 14),
            Material(
              color: KanalibColors.ink.withValues(alpha: 0.12),
              borderRadius: BorderRadius.circular(999),
              child: InkWell(
                key: const ValueKey<String>('detail-error-retry'),
                onTap: onRetry,
                borderRadius: BorderRadius.circular(999),
                child: Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 18,
                    vertical: 8,
                  ),
                  decoration: BoxDecoration(
                    borderRadius: BorderRadius.circular(999),
                    border: Border.all(
                      color: KanalibColors.ink.withValues(alpha: 0.26),
                    ),
                  ),
                  child: const Text(
                    '重试',
                    style: TextStyle(
                      color: KanalibColors.ink,
                      fontSize: 12,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                ),
              ),
            ),
          ],
        ],
      ),
    );
  }
}
