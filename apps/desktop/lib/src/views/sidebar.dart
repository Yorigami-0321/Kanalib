import 'dart:async';
import 'dart:ui' show FontFeature, ImageFilter;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';

const double _expandedWidth = 156;
const double _collapsedWidth = 52;

const Color _railSurface = Color(0xC20C0C0C);
const Color _hairline = Color(0x1AF7F4EE);
const Color _ink = Color(0xFFF7F4EE);
const Color _inkSoft = Color(0x8CF7F4EE);
const Color _ink62 = Color(0x9EF7F4EE);
const Color _ink72 = Color(0xB8F7F4EE);
const Color _ink78 = Color(0xC7F7F4EE);
const Color _activeFill = Color(0x17F7F4EE);
const Color _hoverFill = Color(0x0FF7F4EE);
const Color _opsFill = Color(0x0AF7F4EE);
const Color _accent = KanalibColors.accent;

enum _RailPanel { sort, about }

/// Shell-owned handle so global shortcuts can dismiss an open rail popover
/// before they touch detail or wall state.
class SidebarHandle {
  _SidebarState? _state;

  bool closePanel() => _state?._closePanel() ?? false;

  void _attach(_SidebarState state) => _state = state;

  void _detach(_SidebarState state) {
    if (identical(_state, state)) _state = null;
  }
}

/// Edge-docked navigation rail matching the Web sidebar 1:1.
class Sidebar extends StatefulWidget {
  const Sidebar({
    super.key,
    required this.controller,
    this.handle,
    this.onZoomIn,
    this.onZoomOut,
    this.onZoomReset,
    this.onGoHome,
    this.onJumpRandom,
    this.randomJumpAvailable = false,
    this.playing = false,
    this.hasPrev = false,
    this.hasNext = false,
    this.onBack,
    this.onPrev,
    this.onNext,
    this.onTogglePlay,
    this.onToggleMatte,
    this.onToggleImmersive,
    this.onOpenSettings,
  });

  final AppController controller;
  final SidebarHandle? handle;
  final VoidCallback? onZoomIn;
  final VoidCallback? onZoomOut;
  final VoidCallback? onZoomReset;
  final VoidCallback? onGoHome;
  final VoidCallback? onJumpRandom;
  final bool randomJumpAvailable;
  final bool playing;
  final bool hasPrev;
  final bool hasNext;
  final VoidCallback? onBack;
  final VoidCallback? onPrev;
  final VoidCallback? onNext;
  final VoidCallback? onTogglePlay;
  final VoidCallback? onToggleMatte;
  final VoidCallback? onToggleImmersive;
  final VoidCallback? onOpenSettings;

  @override
  State<Sidebar> createState() => _SidebarState();
}

class _SidebarState extends State<Sidebar> {
  final OverlayPortalController _portal = OverlayPortalController();
  final FocusNode _panelFocus = FocusNode(debugLabel: 'rail-panel');
  _RailPanel? _panel;
  AppRoute? _lastRoute;
  bool _lastPalette = false;
  bool _lastCollapsed = false;

  AppController get controller => widget.controller;

  @override
  void initState() {
    super.initState();
    _lastRoute = controller.route;
    _lastPalette = controller.paletteOpen;
    _lastCollapsed = controller.sidebarCollapsed;
    widget.handle?._attach(this);
    controller.addListener(_handleControllerChanged);
  }

  @override
  void dispose() {
    widget.handle?._detach(this);
    controller.removeListener(_handleControllerChanged);
    _panelFocus.dispose();
    super.dispose();
  }

  void _handleControllerChanged() {
    final route = controller.route;
    final collapsed = controller.sidebarCollapsed;
    if (route != _lastRoute ||
        controller.paletteOpen != _lastPalette ||
        collapsed != _lastCollapsed) {
      _lastRoute = route;
      _lastPalette = controller.paletteOpen;
      _lastCollapsed = collapsed;
      _closePanel();
    }
  }

  void _openPanel(_RailPanel panel) {
    if (_panel == panel) {
      _closePanel();
      return;
    }
    setState(() => _panel = panel);
    _portal.show();
    if (!controller.sidebarCollapsed) _lastCollapsed = false;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _panel != null) _panelFocus.requestFocus();
    });
  }

  bool _closePanel() {
    if (_panel == null) return false;
    setState(() => _panel = null);
    _portal.hide();
    return true;
  }

  KeyEventResult _handlePanelKey(FocusNode node, KeyEvent event) {
    if (event is KeyDownEvent &&
        event.logicalKey == LogicalKeyboardKey.escape) {
      _closePanel();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  AppRouteKind get _viewKind {
    final route = controller.route;
    if (route.kind == AppRouteKind.detail) {
      return route.previous?.kind ?? AppRouteKind.wall;
    }
    return route.kind;
  }

  bool get _isDetail => controller.route.kind == AppRouteKind.detail;

  bool get _isWallPage {
    final kind = _viewKind;
    return kind == AppRouteKind.wall ||
        kind == AppRouteKind.tag ||
        kind == AppRouteKind.fav ||
        kind == AppRouteKind.rating ||
        kind == AppRouteKind.group;
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: controller,
      builder: (context, _) {
        final expanded = !controller.sidebarCollapsed;
        return OverlayPortal(
          controller: _portal,
          overlayChildBuilder: (context) => _buildPanelOverlay(expanded),
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 200),
            curve: Curves.easeOutCubic,
            width: expanded ? _expandedWidth : _collapsedWidth,
            decoration: const BoxDecoration(
              color: _railSurface,
              border: Border(right: BorderSide(color: _hairline)),
            ),
            child: ClipRect(
              child: BackdropFilter(
                filter: ImageFilter.blur(sigmaX: 10, sigmaY: 10),
                child: Material(
                  color: Colors.transparent,
                  child: Padding(
                    padding: expanded
                        ? const EdgeInsets.fromLTRB(10, 14, 10, 12)
                        : const EdgeInsets.fromLTRB(0, 14, 0, 12),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: <Widget>[
                        _buildHeader(expanded),
                        const SizedBox(height: 10),
                        Expanded(
                          child: SingleChildScrollView(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: <Widget>[
                                _buildNavigation(expanded),
                                if (_isDetail || _isWallPage) ...<Widget>[
                                  const SizedBox(height: 10),
                                  _buildOps(expanded),
                                ],
                              ],
                            ),
                          ),
                        ),
                        const SizedBox(height: 10),
                        _buildFooter(expanded),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }

  Widget _buildHeader(bool expanded) {
    if (!expanded) {
      return SizedBox(
        height: 44,
        child: Center(
          child: _HeaderToggle(
            icon: Icons.chevron_right_rounded,
            tooltip: '展开导航（]）',
            onTap: () => controller.setSidebarCollapsed(false),
          ),
        ),
      );
    }
    return SizedBox(
      height: 44,
      child: Row(
        children: <Widget>[
          Container(
            width: 6,
            height: 6,
            decoration: const BoxDecoration(
              color: _accent,
              shape: BoxShape.circle,
            ),
          ),
          const SizedBox(width: 6),
          const Expanded(
            child: Text(
              'Kanalib',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                color: _inkSoft,
                fontSize: 11,
                fontWeight: FontWeight.w700,
                letterSpacing: 1.54,
              ),
            ),
          ),
          _HeaderToggle(
            icon: Icons.chevron_left_rounded,
            tooltip: '折叠导航（[）',
            onTap: () => controller.setSidebarCollapsed(true),
          ),
        ],
      ),
    );
  }

  Widget _buildNavigation(bool expanded) {
    final kind = _viewKind;
    final queryActive = controller.searchQuery.trim().isNotEmpty;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _GroupLabel('浏览', expanded: expanded),
        _RailTab(
          icon: Icons.home_outlined,
          label: '首页',
          expanded: expanded,
          tooltip: '首页',
          active: kind == AppRouteKind.wall,
          onTap: controller.goWall,
        ),
        _RailTab(
          icon: Icons.sell_outlined,
          label: '标签',
          expanded: expanded,
          tooltip: '标签',
          active: kind == AppRouteKind.tags || kind == AppRouteKind.tag,
          onTap: controller.goTags,
        ),
        _RailTab(
          icon: Icons.favorite_border_rounded,
          label: '收藏',
          expanded: expanded,
          tooltip: '收藏',
          active: kind == AppRouteKind.favs || kind == AppRouteKind.fav,
          onTap: controller.goFavs,
        ),
        _RailTab(
          icon: Icons.shield_outlined,
          label: '分级',
          expanded: expanded,
          tooltip: '分级',
          active: kind == AppRouteKind.ratings || kind == AppRouteKind.rating,
          onTap: controller.goRatings,
        ),
        _RailTab(
          icon: Icons.folder_outlined,
          label: '分组',
          expanded: expanded,
          tooltip: '分组',
          active: kind == AppRouteKind.groups || kind == AppRouteKind.group,
          onTap: controller.goGroups,
        ),
        _GroupLabel('工具', expanded: expanded),
        _RailTab(
          icon: Icons.search_rounded,
          label: '搜索',
          expanded: expanded,
          tooltip: '搜索（/ 或 Ctrl+K）',
          active: controller.paletteOpen || queryActive,
          onTap: controller.openPalette,
        ),
        _RailTab(
          icon: Icons.sort_rounded,
          label: '排序',
          expanded: expanded,
          tooltip: '排序（当前：${controller.sortMode.label}）',
          active: _panel == _RailPanel.sort ||
              controller.sortMode != SortMode.random,
          onTap: () => _openPanel(_RailPanel.sort),
        ),
      ],
    );
  }

  Widget _buildOps(bool expanded) {
    if (_isDetail) return _buildDetailOps(expanded);
    return _buildWallOps(expanded);
  }

  Widget _buildWallOps(bool expanded) {
    final home = _opsButton(
      icon: Icons.center_focus_strong_outlined,
      tooltip: '回到起点（Home）',
      onTap: widget.onGoHome,
    );
    final random = widget.randomJumpAvailable
        ? _opsButton(
            icon: Icons.casino_outlined,
            tooltip: '随机跳一处（R）',
            onTap: widget.onJumpRandom,
          )
        : null;
    if (!expanded) {
      return _CollapsedOps(
        children: <Widget>[
          _opsButton(
            icon: Icons.remove_rounded,
            tooltip: '缩小（-）',
            onTap: widget.onZoomOut,
            flat: true,
          ),
          _opsButton(
            icon: Icons.fit_screen_outlined,
            tooltip: '缩放复位（100% / 0）',
            onTap: widget.onZoomReset,
            flat: true,
          ),
          _opsButton(
            icon: Icons.add_rounded,
            tooltip: '放大（+）',
            onTap: widget.onZoomIn,
            flat: true,
          ),
          _opsButton(
            icon: Icons.center_focus_strong_outlined,
            tooltip: '回到起点（Home）',
            onTap: widget.onGoHome,
            flat: true,
          ),
          if (random != null)
            _opsButton(
              icon: Icons.casino_outlined,
              tooltip: '随机跳一处（R）',
              onTap: widget.onJumpRandom,
              flat: true,
            ),
        ],
      );
    }
    return Container(
      padding: const EdgeInsets.only(top: 8),
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: _hairline)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              Expanded(
                child: _opsButton(
                  icon: Icons.remove_rounded,
                  tooltip: '缩小（-）',
                  onTap: widget.onZoomOut,
                ),
              ),
              const SizedBox(width: 4),
              Expanded(
                child: _opsButton(
                  icon: Icons.fit_screen_outlined,
                  tooltip: '缩放复位（100% / 0）',
                  onTap: widget.onZoomReset,
                ),
              ),
              const SizedBox(width: 4),
              Expanded(
                child: _opsButton(
                  icon: Icons.add_rounded,
                  tooltip: '放大（+）',
                  onTap: widget.onZoomIn,
                ),
              ),
            ],
          ),
          const SizedBox(height: 6),
          Row(
            children: <Widget>[
              Expanded(child: home),
              if (random != null) ...<Widget>[
                const SizedBox(width: 4),
                Expanded(child: random),
              ],
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildDetailOps(bool expanded) {
    final infoActive = controller.inspectorOpen;
    final matte = controller.matte;
    final immersive = controller.immersive;
    final back = _opsButton(
      icon: Icons.arrow_back_rounded,
      tooltip: '返回（Esc）',
      onTap: widget.onBack,
      flat: !expanded,
    );
    final prev = _opsButton(
      icon: Icons.chevron_left_rounded,
      tooltip: '上一张（←）',
      onTap: widget.hasPrev ? widget.onPrev : null,
      flat: !expanded,
    );
    final next = _opsButton(
      icon: Icons.chevron_right_rounded,
      tooltip: '下一张（→）',
      onTap: widget.hasNext ? widget.onNext : null,
      flat: !expanded,
    );
    final info = _opsButton(
      icon: Icons.info_outline_rounded,
      tooltip: infoActive ? '收起信息（I）' : '显示信息（I）',
      onTap: controller.toggleInspector,
      active: infoActive,
      flat: !expanded,
    );
    final play = _opsButton(
      icon: widget.playing
          ? Icons.pause_rounded
          : Icons.play_arrow_rounded,
      tooltip: widget.playing ? '暂停放映（P）' : '自动放映（P）',
      onTap: widget.onTogglePlay,
      active: widget.playing,
      flat: !expanded,
    );
    final matteButton = _opsButton(
      icon: Icons.crop_square_rounded,
      tooltip: matte ? '退出留白视图（M）' : '留白视图（M）',
      onTap: widget.onToggleMatte,
      active: matte,
      flat: !expanded,
    );
    final immersiveButton = _opsButton(
      icon: Icons.fit_screen_outlined,
      tooltip: immersive ? '退出沉浸模式（H / Esc）' : '沉浸模式（H）',
      onTap: widget.onToggleImmersive,
      active: immersive,
      flat: !expanded,
    );

    if (!expanded) {
      return _CollapsedOps(
        children: <Widget>[
          back,
          prev,
          next,
          info,
          play,
          matteButton,
          immersiveButton,
        ],
      );
    }

    final total = controller.items.length;
    final index = total == 0 ? 0 : controller.detailIndex + 1;
    return Container(
      padding: const EdgeInsets.only(top: 8),
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: _hairline)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              Expanded(child: back),
              const SizedBox(width: 4),
              Expanded(child: prev),
              const SizedBox(width: 4),
              Expanded(child: next),
            ],
          ),
          const SizedBox(height: 6),
          Row(
            children: <Widget>[
              Expanded(child: info),
              const SizedBox(width: 3),
              Expanded(child: play),
              const SizedBox(width: 3),
              Expanded(child: matteButton),
              const SizedBox(width: 3),
              Expanded(child: immersiveButton),
            ],
          ),
          const SizedBox(height: 6),
          Text(
            '${_twoDigits(index)} / ${_formatCount(total)}',
            textAlign: TextAlign.center,
            style: const TextStyle(
              color: _ink62,
              fontSize: 11,
              letterSpacing: 0.44,
              fontFeatures: <FontFeature>[FontFeature.tabularFigures()],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildFooter(bool expanded) {
    final loaded = controller.items.length;
    final total = controller.summary?.totalItems ?? controller.totalItems;
    final mono = controller.mono;
    final monoButton = _opsButton(
      icon: Icons.contrast_rounded,
      tooltip: mono ? '恢复彩色（N）' : '单色预览（N）',
      onTap: controller.toggleMono,
      active: mono,
      flat: true,
    );
    final aboutButton = _opsButton(
      icon: Icons.info_outline_rounded,
      tooltip: '关于',
      onTap: () => _openPanel(_RailPanel.about),
      active: _panel == _RailPanel.about,
      flat: true,
    );

    if (!expanded) {
      return Container(
        padding: const EdgeInsets.only(top: 10),
        decoration: const BoxDecoration(
          border: Border(top: BorderSide(color: _hairline)),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[monoButton, aboutButton],
        ),
      );
    }

    return Container(
      padding: const EdgeInsets.only(top: 10),
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: _hairline)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Text(
            '${_formatCount(loaded)} / ${_formatCount(total)}',
            style: const TextStyle(
              color: _ink62,
              fontSize: 11,
              letterSpacing: 0.44,
              fontFeatures: <FontFeature>[FontFeature.tabularFigures()],
            ),
          ),
          const SizedBox(height: 8),
          Row(
            children: <Widget>[
              Expanded(child: monoButton),
              const SizedBox(width: 6),
              Expanded(child: aboutButton),
            ],
          ),
        ],
      ),
    );
  }

  Widget _opsButton({
    required IconData icon,
    required String tooltip,
    VoidCallback? onTap,
    bool active = false,
    bool flat = false,
  }) {
    return _RailIconTab(
      icon: icon,
      tooltip: tooltip,
      onTap: onTap,
      active: active,
      flat: flat,
    );
  }

  Widget _buildPanelOverlay(bool expanded) {
    final panel = _panel;
    if (panel == null) return const SizedBox.shrink();
    final left = (expanded ? _expandedWidth : _collapsedWidth) + 12;
    return Stack(
      children: <Widget>[
        Positioned.fill(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: _closePanel,
            child: const SizedBox.expand(),
          ),
        ),
        Positioned(
          top: 14,
          left: left,
          width: 300,
          child: Focus(
            focusNode: _panelFocus,
            onKeyEvent: _handlePanelKey,
            child: _PanelCard(
              panel: panel,
              controller: controller,
              onClose: _closePanel,
              onOpenSettings: widget.onOpenSettings,
              onSort: (mode) {
                unawaited(controller.setSort(mode));
                _closePanel();
              },
              onReshuffle: () {
                unawaited(controller.reshuffle());
                _closePanel();
              },
            ),
          ),
        ),
      ],
    );
  }
}

class _GroupLabel extends StatelessWidget {
  const _GroupLabel(this.label, {required this.expanded});

  final String label;
  final bool expanded;

  @override
  Widget build(BuildContext context) {
    if (!expanded) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.fromLTRB(0, 10, 0, 2),
      child: Text(
        label,
        style: const TextStyle(
          color: _ink62,
          fontSize: 11,
          fontWeight: FontWeight.w500,
          letterSpacing: 1.54,
          height: 1.4,
        ),
      ),
    );
  }
}

class _RailTab extends StatefulWidget {
  const _RailTab({
    required this.icon,
    required this.label,
    required this.expanded,
    this.active = false,
    this.tooltip,
    this.onTap,
  });

  final IconData icon;
  final String label;
  final bool expanded;
  final bool active;
  final String? tooltip;
  final VoidCallback? onTap;

  @override
  State<_RailTab> createState() => _RailTabState();
}

class _RailTabState extends State<_RailTab> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final fill = widget.active
        ? _activeFill
        : (_hovered ? _hoverFill : Colors.transparent);
    final color = widget.active || _hovered ? _ink : _inkSoft;
    final tab = MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 160),
          height: 32,
          decoration: BoxDecoration(
            color: fill,
            borderRadius: BorderRadius.circular(8),
          ),
          child: Stack(
            fit: StackFit.expand,
            children: <Widget>[
              if (widget.active)
                const Positioned(
                  left: 0,
                  top: 8,
                  bottom: 8,
                  width: 2,
                  child: ColoredBox(color: _accent),
                ),
              if (widget.expanded)
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 8),
                  child: Row(
                    children: <Widget>[
                      Icon(widget.icon, size: 16, color: color),
                      const SizedBox(width: 8),
                      Expanded(
                        child: Text(
                          widget.label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            color: color,
                            fontSize: 13,
                            fontWeight: FontWeight.w500,
                            height: 1.4,
                          ),
                        ),
                      ),
                    ],
                  ),
                )
              else
                Center(child: Icon(widget.icon, size: 16, color: color)),
            ],
          ),
        ),
      ),
    );
    final tooltip = widget.tooltip;
    final padded = Padding(
      padding: const EdgeInsets.only(bottom: 4),
      child: tab,
    );
    return tooltip == null
        ? padded
        : Tooltip(message: tooltip, child: padded);
  }
}

class _HeaderToggle extends StatefulWidget {
  const _HeaderToggle({
    required this.icon,
    required this.tooltip,
    required this.onTap,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback onTap;

  @override
  State<_HeaderToggle> createState() => _HeaderToggleState();
}

class _HeaderToggleState extends State<_HeaderToggle> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: widget.tooltip,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: widget.onTap,
          child: SizedBox(
            width: 26,
            height: 26,
            child: Icon(
              widget.icon,
              size: 16,
              color: _hovered ? _ink : _inkSoft,
            ),
          ),
        ),
      ),
    );
  }
}

class _RailIconTab extends StatefulWidget {
  const _RailIconTab({
    required this.icon,
    required this.tooltip,
    required this.onTap,
    this.active = false,
    this.flat = false,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback? onTap;
  final bool active;
  final bool flat;

  @override
  State<_RailIconTab> createState() => _RailIconTabState();
}

class _RailIconTabState extends State<_RailIconTab> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final enabled = widget.onTap != null;
    final fill = widget.active
        ? _activeFill
        : (widget.flat ? Colors.transparent : _opsFill);
    final hovered = _hovered && enabled;
    final color = !enabled
        ? _inkSoft.withValues(alpha: 0.4)
        : (widget.active || hovered ? _ink : _inkSoft);
    return Tooltip(
      message: widget.tooltip,
      child: MouseRegion(
        cursor: enabled
            ? SystemMouseCursors.click
            : SystemMouseCursors.basic,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: widget.onTap,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 160),
            height: 32,
            decoration: BoxDecoration(
              color: hovered ? _hoverFill : fill,
              borderRadius: BorderRadius.circular(8),
            ),
            child: Icon(widget.icon, size: 16, color: color),
          ),
        ),
      ),
    );
  }
}

class _CollapsedOps extends StatelessWidget {
  const _CollapsedOps({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.only(top: 8),
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: _hairline)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: children,
      ),
    );
  }
}

class _PanelCard extends StatelessWidget {
  const _PanelCard({
    required this.panel,
    required this.controller,
    required this.onClose,
    required this.onOpenSettings,
    required this.onSort,
    required this.onReshuffle,
  });

  final _RailPanel panel;
  final AppController controller;
  final VoidCallback onClose;
  final VoidCallback? onOpenSettings;
  final ValueChanged<SortMode> onSort;
  final VoidCallback onReshuffle;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: const BoxDecoration(
        color: Color(0xF21A1A1A),
        borderRadius: BorderRadius.all(Radius.circular(12)),
        boxShadow: <BoxShadow>[
          BoxShadow(
            color: Color(0x8C000000),
            blurRadius: 64,
            offset: Offset(0, 24),
          ),
        ],
      ),
      child: ClipRRect(
        borderRadius: const BorderRadius.all(Radius.circular(12)),
        child: BackdropFilter(
          filter: ImageFilter.blur(sigmaX: 18, sigmaY: 18),
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: panel == _RailPanel.sort
                ? _SortPanel(
                    controller: controller,
                    onSort: onSort,
                    onReshuffle: onReshuffle,
                  )
                : ConstrainedBox(
                    constraints: BoxConstraints(
                      maxHeight: MediaQuery.sizeOf(context).height - 120,
                    ),
                    child: SingleChildScrollView(
                      child: _AboutPanel(
                        controller: controller,
                        onClose: onClose,
                        onOpenSettings: onOpenSettings,
                      ),
                    ),
                  ),
          ),
        ),
      ),
    );
  }
}

class _SortPanel extends StatelessWidget {
  const _SortPanel({
    required this.controller,
    required this.onSort,
    required this.onReshuffle,
  });

  final AppController controller;
  final ValueChanged<SortMode> onSort;
  final VoidCallback onReshuffle;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        const Text(
          '排序',
          style: TextStyle(
            color: _inkSoft,
            fontSize: 11,
            fontWeight: FontWeight.w500,
            letterSpacing: 0.88,
          ),
        ),
        const SizedBox(height: 12),
        Text(
          '当前：${controller.sortMode.label}',
          style: const TextStyle(color: _inkSoft, fontSize: 11),
        ),
        const SizedBox(height: 10),
        for (final mode in SortMode.values)
          _SortRow(
            label: mode.label,
            selected: controller.sortMode == mode,
            onTap: () => onSort(mode),
          ),
        if (controller.sortMode == SortMode.random) ...<Widget>[
          const SizedBox(height: 12),
          _GhostButton(label: '重新洗牌', onTap: onReshuffle),
        ],
      ],
    );
  }
}

class _SortRow extends StatefulWidget {
  const _SortRow({
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  State<_SortRow> createState() => _SortRowState();
}

class _SortRowState extends State<_SortRow> {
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
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 7),
          decoration: BoxDecoration(
            color: widget.selected
                ? _activeFill
                : (_hovered ? _hoverFill : Colors.transparent),
            borderRadius: BorderRadius.circular(8),
          ),
          child: Row(
            children: <Widget>[
              Container(
                width: 14,
                height: 14,
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  color: widget.selected ? _accent : Colors.transparent,
                  border: Border.all(
                    color: widget.selected
                        ? _accent
                        : _ink.withValues(alpha: 0.28),
                    width: 1.5,
                  ),
                ),
                child: widget.selected
                    ? const Center(
                        child: SizedBox(
                          width: 5,
                          height: 5,
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              color: Color(0xFF1A1A1A),
                              shape: BoxShape.circle,
                            ),
                          ),
                        ),
                      )
                    : null,
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Text(
                  widget.label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    color: widget.selected ? _ink : _ink72,
                    fontSize: 13,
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

class _AboutPanel extends StatelessWidget {
  const _AboutPanel({
    required this.controller,
    required this.onClose,
    this.onOpenSettings,
  });

  final AppController controller;
  final VoidCallback onClose;
  final VoidCallback? onOpenSettings;

  @override
  Widget build(BuildContext context) {
    final loaded = controller.items.length;
    final total = controller.summary?.totalItems ?? controller.totalItems;
    final focus = controller.selectedItem;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        const Text(
          '关于',
          style: TextStyle(
            color: _inkSoft,
            fontSize: 11,
            fontWeight: FontWeight.w500,
            letterSpacing: 0.88,
          ),
        ),
        const SizedBox(height: 12),
        const Text(
          '本地图片画廊：支持无界浏览、筛选、整理与管理。',
          style: TextStyle(color: _inkSoft, fontSize: 11, height: 1.5),
        ),
        const SizedBox(height: 12),
        Text(
          '已加载 ${_formatCount(loaded)} / ${_formatCount(total)} 张。',
          style: const TextStyle(color: _inkSoft, fontSize: 11, height: 1.5),
        ),
        if (focus != null) ...<Widget>[
          const SizedBox(height: 12),
          Text(
            '最近看的一张：${_itemTitle(focus)}（${focus.width} × ${focus.height}）',
            style: const TextStyle(
              color: _inkSoft,
              fontSize: 11,
              height: 1.5,
            ),
          ),
        ],
        const SizedBox(height: 12),
        const _ShortcutRow(keyLabel: '单击 / 双击', value: '聚焦卡片 / 打开详情'),
        const _ShortcutRow(keyLabel: '拖拽 · 滚轮', value: '平移画布'),
        const _ShortcutRow(keyLabel: 'Ctrl + 滚轮', value: '以光标为中心缩放'),
        const _ShortcutRow(keyLabel: '← → · Esc', value: '详情中换图 / 返回'),
        const _ShortcutRow(keyLabel: 'I · F · P', value: '收起信息 · 全屏 · 放映'),
        const _ShortcutRow(keyLabel: 'N · M', value: '单色预览 · 留白视图'),
        const _ShortcutRow(keyLabel: 'Home · + −', value: '回到起点 · 缩放'),
        const SizedBox(height: 12),
        Row(
          children: <Widget>[
            Expanded(
              child: _GhostButton(
                label: '清除全部筛选',
                onTap: () {
                  unawaited(controller.clearFiltersAndSort());
                  onClose();
                },
              ),
            ),
            if (onOpenSettings != null) ...<Widget>[
              const SizedBox(width: 6),
              Expanded(
                child: _GhostButton(
                  key: const ValueKey<String>('about-open-settings'),
                  label: '设置与图库管理',
                  onTap: () {
                    onClose();
                    onOpenSettings!();
                  },
                ),
              ),
            ],
          ],
        ),
      ],
    );
  }
}

class _ShortcutRow extends StatelessWidget {
  const _ShortcutRow({required this.keyLabel, required this.value});

  final String keyLabel;
  final String value;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          SizedBox(
            width: 88,
            child: Text(
              keyLabel,
              style: const TextStyle(color: _ink72, fontSize: 11),
            ),
          ),
          Expanded(
            child: Text(
              value,
              style: const TextStyle(color: _inkSoft, fontSize: 11),
            ),
          ),
        ],
      ),
    );
  }
}

class _GhostButton extends StatefulWidget {
  const _GhostButton({
    super.key,
    required this.label,
    required this.onTap,
  });

  final String label;
  final VoidCallback onTap;

  @override
  State<_GhostButton> createState() => _GhostButtonState();
}

class _GhostButtonState extends State<_GhostButton> {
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
          duration: const Duration(milliseconds: 160),
          height: 34,
          padding: const EdgeInsets.symmetric(horizontal: 12),
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: _hovered ? _hoverFill : _opsFill,
            borderRadius: BorderRadius.circular(8),
          ),
          child: Text(
            widget.label,
            style: TextStyle(
              color: _hovered ? _ink : _ink78,
              fontSize: 13,
            ),
          ),
        ),
      ),
    );
  }
}

String _itemTitle(WallItemDto item) {
  final title = item.title.trim();
  if (title.isNotEmpty) return title;
  final path = item.path;
  final parts = path.split(RegExp(r'[\\/]')).where((part) => part.isNotEmpty);
  return parts.isEmpty ? path : parts.last;
}

String _twoDigits(int value) => value.toString().padLeft(2, '0');

String _formatCount(int value) {
  return value.toString().replaceAllMapped(
    RegExp(r'(\d)(?=(\d{3})+$)'),
    (match) => '${match[1]},',
  );
}
