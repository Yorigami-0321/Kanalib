import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:material_ui/material_ui.dart';
import 'package:window_manager/window_manager.dart';

import '../state/app_controller.dart';
import '../state/library_backend.dart';
import '../theme/kanalib_theme.dart';

const double desktopTitleBarHeight = 36;
const Size desktopMinimumSize = Size(960, 640);
const String desktopWindowBoundsSetting = 'desktop.window.bounds';

/// Custom dark Windows title bar for the frameless desktop shell.
class DesktopTitleBar extends StatelessWidget {
  const DesktopTitleBar({
    super.key,
    required this.controller,
    required this.isMaximized,
    required this.onSearch,
    required this.onToggleInspector,
    required this.onUndo,
    required this.onMinimize,
    required this.onToggleMaximize,
    required this.onClose,
  });

  final AppController controller;
  final bool isMaximized;
  final VoidCallback onSearch;
  final VoidCallback onToggleInspector;
  final VoidCallback onUndo;
  final VoidCallback onMinimize;
  final VoidCallback onToggleMaximize;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final route = _routeBreadcrumb(controller.route);
    final scanning = controller.isScanning;
    final badgeColor = scanning ? KanalibColors.star : KanalibColors.ratingG;

    return SizedBox(
      height: desktopTitleBarHeight,
      child: DecoratedBox(
        decoration: const BoxDecoration(
          color: KanalibColors.surface,
          border: Border(
            bottom: BorderSide(color: KanalibColors.hairline, width: 0.8),
          ),
        ),
        child: Row(
          children: <Widget>[
            Padding(
              padding: const EdgeInsets.only(left: 10, right: 8),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Container(
                    width: 20,
                    height: 20,
                    decoration: BoxDecoration(
                      gradient: const LinearGradient(
                        colors: <Color>[Color(0xFF8B6CFF), Color(0xFF4E8CFF)],
                        begin: Alignment.topLeft,
                        end: Alignment.bottomRight,
                      ),
                      borderRadius: BorderRadius.circular(6),
                    ),
                    child: const Icon(
                      Icons.photo_library_outlined,
                      size: 12,
                      color: Colors.white,
                    ),
                  ),
                  const SizedBox(width: 8),
                  const Text(
                    'KANALIB',
                    style: TextStyle(
                      color: KanalibColors.ink,
                      fontSize: 10.5,
                      fontWeight: FontWeight.w800,
                      letterSpacing: 1.4,
                    ),
                  ),
                  const SizedBox(width: 9),
                  const Text(
                    '/',
                    style: TextStyle(color: KanalibColors.muted, fontSize: 10),
                  ),
                  const SizedBox(width: 9),
                  ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 220),
                    child: Text(
                      route,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        color: Color(0xFFB9B9C4),
                        fontSize: 11,
                      ),
                    ),
                  ),
                  const SizedBox(width: 10),
                  Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 8,
                      vertical: 3,
                    ),
                    decoration: BoxDecoration(
                      color: badgeColor.withValues(alpha: 0.11),
                      borderRadius: BorderRadius.circular(999),
                      border: Border.all(
                        color: badgeColor.withValues(alpha: 0.28),
                      ),
                    ),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Container(
                          width: 5,
                          height: 5,
                          decoration: BoxDecoration(
                            color: badgeColor,
                            shape: BoxShape.circle,
                          ),
                        ),
                        const SizedBox(width: 5),
                        Text(
                          '${controller.totalItems} 张 · ${scanning ? '扫描中' : '空闲'}',
                          style: TextStyle(
                            color: badgeColor,
                            fontSize: 9.5,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            Expanded(
              child: DragToMoveArea(
                child: Center(
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 430),
                    child: _SearchPill(onTap: onSearch),
                  ),
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.only(left: 8, right: 6),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  _TitleIconButton(
                    icon: Icons.view_sidebar_outlined,
                    tooltip: '信息面板 (I)',
                    active: controller.inspectorOpen,
                    onPressed: onToggleInspector,
                  ),
                  if (controller.canUndo)
                    _TitleIconButton(
                      icon: Icons.undo_rounded,
                      tooltip: controller.undoLabel ?? '撤销 (Ctrl+Z)',
                      onPressed: onUndo,
                    ),
                  const SizedBox(width: 4),
                  _WindowButton(
                    icon: Icons.remove_rounded,
                    tooltip: '最小化',
                    onPressed: onMinimize,
                  ),
                  _WindowButton(
                    icon: isMaximized
                        ? Icons.filter_none_rounded
                        : Icons.crop_square_rounded,
                    tooltip: isMaximized ? '还原' : '最大化',
                    onPressed: onToggleMaximize,
                  ),
                  _WindowButton(
                    icon: Icons.close_rounded,
                    tooltip: '关闭',
                    close: true,
                    onPressed: onClose,
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _SearchPill extends StatefulWidget {
  const _SearchPill({required this.onTap});

  final VoidCallback onTap;

  @override
  State<_SearchPill> createState() => _SearchPillState();
}

class _SearchPillState extends State<_SearchPill> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 140),
          height: 26,
          padding: const EdgeInsets.symmetric(horizontal: 10),
          decoration: BoxDecoration(
            color: _hovered ? KanalibColors.elevated : const Color(0xFF141418),
            borderRadius: BorderRadius.circular(8),
            border: Border.all(
              color: _hovered
                  ? KanalibColors.hairlineStrong
                  : KanalibColors.hairline,
            ),
          ),
          child: Row(
            children: <Widget>[
              const Icon(
                Icons.search_rounded,
                size: 14,
                color: KanalibColors.muted,
              ),
              const SizedBox(width: 7),
              const Expanded(
                child: Text(
                  '搜索图片、标签或按 Ctrl+K...',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: KanalibColors.muted, fontSize: 11),
                ),
              ),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                decoration: BoxDecoration(
                  color: const Color(0xFF23232B),
                  borderRadius: BorderRadius.circular(4),
                ),
                child: const Text(
                  'Ctrl K',
                  style: TextStyle(
                    color: KanalibColors.muted,
                    fontSize: 8.5,
                    fontWeight: FontWeight.w600,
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

class _TitleIconButton extends StatelessWidget {
  const _TitleIconButton({
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    this.active = false,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback onPressed;
  final bool active;

  @override
  Widget build(BuildContext context) {
    return IconButton(
      onPressed: onPressed,
      tooltip: tooltip,
      icon: Icon(icon, size: 16),
      color: active ? KanalibColors.accent : KanalibColors.muted,
      hoverColor: KanalibColors.ink.withValues(alpha: 0.07),
      padding: EdgeInsets.zero,
      constraints: const BoxConstraints.tightFor(width: 30, height: 28),
      visualDensity: VisualDensity.compact,
    );
  }
}

class _WindowButton extends StatefulWidget {
  const _WindowButton({
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    this.close = false,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback onPressed;
  final bool close;

  @override
  State<_WindowButton> createState() => _WindowButtonState();
}

class _WindowButtonState extends State<_WindowButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final background = widget.close
        ? (_hovered ? const Color(0xFFC42B3A) : Colors.transparent)
        : (_hovered ? const Color(0xFF26262E) : Colors.transparent);
    final foreground = widget.close && _hovered
        ? Colors.white
        : KanalibColors.muted;

    return Tooltip(
      message: widget.tooltip,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: widget.onPressed,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 100),
            width: 42,
            height: desktopTitleBarHeight,
            color: background,
            alignment: Alignment.center,
            child: Icon(widget.icon, size: 14, color: foreground),
          ),
        ),
      ),
    );
  }
}

String _routeBreadcrumb(AppRoute route) {
  switch (route.kind) {
    case AppRouteKind.wall:
      return '全部图片墙';
    case AppRouteKind.tags:
      return '标签总览';
    case AppRouteKind.tag:
      return '#${route.arg ?? '标签'}';
    case AppRouteKind.favs:
      return '收藏总览';
    case AppRouteKind.fav:
      return '收藏';
    case AppRouteKind.ratings:
      return '分级总览';
    case AppRouteKind.rating:
      return '分级 · ${route.arg ?? ''}';
    case AppRouteKind.groups:
      return '分组总览';
    case AppRouteKind.group:
      return '分组 · ${route.arg ?? ''}';
    case AppRouteKind.detail:
      return '详情';
  }
}

/// Thin transparent strip that lets the frameless window be dragged.
class DesktopDragStrip extends StatelessWidget {
  const DesktopDragStrip({super.key});

  @override
  Widget build(BuildContext context) {
    return DragToMoveArea(child: SizedBox.expand());
  }
}

/// Compact floating window chrome anchored at the top-right of the canvas.
class DesktopWindowChrome extends StatelessWidget {
  const DesktopWindowChrome({
    super.key,
    required this.controller,
    required this.isMaximized,
    required this.onToggleInspector,
    required this.onUndo,
    required this.onMinimize,
    required this.onToggleMaximize,
    required this.onClose,
  });

  final AppController controller;
  final bool isMaximized;
  final VoidCallback onToggleInspector;
  final VoidCallback onUndo;
  final VoidCallback onMinimize;
  final VoidCallback onToggleMaximize;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final scanning = controller.isScanning;
    return FrostedSurface(
      borderRadius: const BorderRadius.all(Radius.circular(999)),
      blur: 20,
      tint: const Color(0xC80D0D11),
      borderColor: const Color(0x1FFFFFFF),
      padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 3),
      boxShadow: const <BoxShadow>[
        BoxShadow(
          color: Color(0x55000000),
          blurRadius: 18,
          offset: Offset(0, 6),
        ),
      ],
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          if (scanning) ...<Widget>[
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 4),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Container(
                    width: 5,
                    height: 5,
                    decoration: const BoxDecoration(
                      color: KanalibColors.star,
                      shape: BoxShape.circle,
                    ),
                  ),
                  const SizedBox(width: 5),
                  Text(
                    _scanLabel(controller),
                    style: const TextStyle(
                      color: KanalibColors.star,
                      fontSize: 9.5,
                      fontWeight: FontWeight.w600,
                      fontFeatures: <ui.FontFeature>[
                        ui.FontFeature.tabularFigures(),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            const _ChromeDivider(),
          ],
          _ChromeIconButton(
            icon: Icons.tune_rounded,
            tooltip: '信息面板 (I)',
            active: controller.inspectorOpen,
            onPressed: onToggleInspector,
          ),
          if (controller.canUndo)
            _ChromeIconButton(
              icon: Icons.undo_rounded,
              tooltip: controller.undoLabel ?? '撤销 (Ctrl+Z)',
              onPressed: onUndo,
            ),
          const _ChromeDivider(),
          _ChromeIconButton(
            icon: Icons.remove_rounded,
            tooltip: '最小化',
            onPressed: onMinimize,
          ),
          _ChromeIconButton(
            icon: isMaximized
                ? Icons.filter_none_rounded
                : Icons.crop_square_rounded,
            tooltip: isMaximized ? '还原' : '最大化',
            onPressed: onToggleMaximize,
          ),
          _ChromeIconButton(
            icon: Icons.close_rounded,
            tooltip: '关闭',
            close: true,
            onPressed: onClose,
          ),
        ],
      ),
    );
  }
}

String _scanLabel(AppController controller) {
  final status = controller.scanStatus;
  if (status == null) return '扫描中';
  final total = status.total.toInt();
  if (total <= 0) return '扫描中';
  return '${status.processed.toInt()} / $total';
}

class _ChromeDivider extends StatelessWidget {
  const _ChromeDivider();

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 1,
      height: 16,
      margin: const EdgeInsets.symmetric(horizontal: 3),
      color: const Color(0x1FFFFFFF),
    );
  }
}

class _ChromeIconButton extends StatefulWidget {
  const _ChromeIconButton({
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    this.active = false,
    this.close = false,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback onPressed;
  final bool active;
  final bool close;

  @override
  State<_ChromeIconButton> createState() => _ChromeIconButtonState();
}

class _ChromeIconButtonState extends State<_ChromeIconButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final background = widget.close
        ? (_hovered ? const Color(0xFFC42B3A) : Colors.transparent)
        : (_hovered ? const Color(0x1FFFFFFF) : Colors.transparent);
    final foreground = widget.close && _hovered
        ? Colors.white
        : widget.active
        ? KanalibColors.accent
        : KanalibColors.muted;

    return Tooltip(
      message: widget.tooltip,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: widget.onPressed,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 100),
            width: 27,
            height: 27,
            decoration: BoxDecoration(
              color: background,
              borderRadius: BorderRadius.circular(999),
            ),
            child: Icon(widget.icon, size: 14, color: foreground),
          ),
        ),
      ),
    );
  }
}

/// Window geometry, close lifecycle and single-window desktop setup.
class DesktopWindowLifecycle {
  DesktopWindowLifecycle._({
    required this.backend,
    required this.window,
    required this.onShutdown,
  });

  final LibraryBackend backend;
  final Window? window;
  final Future<void> Function()? onShutdown;

  ListenerId? _listenerId;
  Timer? _saveTimer;
  bool _closing = false;
  Rect? _lastNormalBounds;

  static Future<DesktopWindowLifecycle> attach({
    required LibraryBackend backend,
    Future<void> Function()? onShutdown,
  }) async {
    final window = WindowManager.instance.getCurrent();
    final lifecycle = DesktopWindowLifecycle._(
      backend: backend,
      window: window,
      onShutdown: onShutdown,
    );
    if (window == null) return lifecycle;

    window.title = 'Kanalib';
    window.titleBarStyle = TitleBarStyle.hidden;
    window.minimumSize = desktopMinimumSize.toNative();
    window.backgroundColor = KanalibColors.canvas.toNative();
    window.hasShadow = true;

    await lifecycle._restoreGeometry();
    lifecycle._listenerId = WindowManager.instance.addListener(
      lifecycle._handleWindowEvent,
    );
    return lifecycle;
  }

  void show() {
    final current = window;
    if (current == null) return;
    current.show();
    if (Platform.environment['KANALIB_NO_FOCUS'] != '1') {
      current.focus();
    }
  }

  Future<void> _restoreGeometry() async {
    final current = window;
    if (current == null) return;

    Rect? saved;
    var restoredMaximized = false;
    try {
      final raw = await backend.getSetting(key: desktopWindowBoundsSetting);
      if (raw != null && raw.isNotEmpty) {
        final decoded = jsonDecode(raw);
        if (decoded is Map<String, dynamic>) {
          restoredMaximized = decoded['maximized'] == true;
          final x = _asDouble(decoded['x']);
          final y = _asDouble(decoded['y']);
          final width = _asDouble(decoded['width']);
          final height = _asDouble(decoded['height']);
          if (x != null && y != null && width != null && height != null) {
            saved = Rect.fromLTWH(
              x,
              y,
              width < desktopMinimumSize.width
                  ? desktopMinimumSize.width
                  : width,
              height < desktopMinimumSize.height
                  ? desktopMinimumSize.height
                  : height,
            );
          }
        }
      }
    } catch (_) {
      // Bad or missing persisted geometry falls back to a centered window.
    }
    if (saved != null) _lastNormalBounds = saved;

    final envX = _envDouble('KANALIB_WINDOW_OFFSET_X');
    final envY = _envDouble('KANALIB_WINDOW_OFFSET_Y');

    if (saved == null) {
      current.setSize(const Size(1360, 860).toNative(), false);
      if (envX == null && envY == null) {
        current.center();
      } else {
        final bounds = current.bounds.toRect();
        current.bounds = Rect.fromLTWH(
          envX ?? bounds.left,
          envY ?? bounds.top,
          bounds.width,
          bounds.height,
        ).toNative();
      }
      if (restoredMaximized) current.maximize();
      return;
    }

    current.bounds = Rect.fromLTWH(
      envX ?? saved.left,
      envY ?? saved.top,
      saved.width,
      saved.height,
    ).toNative();
    if (restoredMaximized) current.maximize();
  }

  void _handleWindowEvent(WindowEvent event) {
    final current = window;
    if (current == null) return;

    if (event is WindowResizedEvent || event is WindowMovedEvent) {
      if (event.windowId != current.id) return;
      if (!current.isMaximized &&
          !current.isMinimized &&
          !current.isFullScreen) {
        _lastNormalBounds = current.bounds.toRect();
      }
      _scheduleSave();
      return;
    }

    if (event is WindowMaximizedEvent || event is WindowRestoredEvent) {
      if (event.windowId != current.id) return;
      if (event is WindowRestoredEvent && !current.isMinimized) {
        _lastNormalBounds = current.bounds.toRect();
      }
      _scheduleSave();
      return;
    }

    if (event is WindowCloseRequestedEvent) {
      if (event.windowId != current.id) return;
      unawaited(_handleCloseRequest(event));
      return;
    }

    if (event is WindowClosedEvent) {
      if (event.windowId != current.id || _closing) return;
      _closing = true;
      unawaited(_shutdown());
    }
  }

  void _scheduleSave() {
    _saveTimer?.cancel();
    _saveTimer = Timer(
      const Duration(milliseconds: 480),
      () => unawaited(_saveBounds()),
    );
  }

  Future<void> _saveBounds() async {
    final current = window;
    if (current == null || current.isMinimized || current.isFullScreen) return;

    try {
      final maximized = current.isMaximized;
      final bounds = maximized
          ? (_lastNormalBounds ?? current.bounds.toRect())
          : current.bounds.toRect();
      if (!maximized) _lastNormalBounds = bounds;
      await backend.setSetting(
        key: desktopWindowBoundsSetting,
        value: jsonEncode(<String, Object>{
          'x': bounds.left,
          'y': bounds.top,
          'width': bounds.width,
          'height': bounds.height,
          'maximized': maximized,
        }),
      );
    } catch (_) {
      // Geometry persistence is best-effort.
    }
  }

  Future<void> _handleCloseRequest(WindowCloseRequestedEvent event) async {
    if (_closing) return;
    _closing = true;
    _saveTimer?.cancel();
    final decision = event.request.defer();

    await _saveBounds();
    await _shutdown();
    decision?.accept();
  }

  Future<void> _shutdown() async {
    try {
      await onShutdown?.call();
    } catch (error) {
      debugPrint('Kanalib shutdown failed: $error');
    }
  }

  void dispose() {
    _saveTimer?.cancel();
    final listenerId = _listenerId;
    if (listenerId != null) {
      WindowManager.instance.removeListener(listenerId);
      _listenerId = null;
    }
  }
}

double? _asDouble(Object? value) {
  if (value is num) return value.toDouble();
  if (value is String) return double.tryParse(value);
  return null;
}

double? _envDouble(String name) {
  final value = Platform.environment[name];
  if (value == null || value.trim().isEmpty) return null;
  return double.tryParse(value.trim());
}
