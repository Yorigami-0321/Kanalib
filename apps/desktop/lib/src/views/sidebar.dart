import 'dart:ui' show FontFeature, ImageFilter;

import 'package:material_ui/material_ui.dart';

import '../state/app_controller.dart';

const _panelColor = Color(0xC80D0D11);
const _surfaceColor = Color(0xFF1C1C22);
const _surfaceHigh = Color(0xFF26262E);
const _borderColor = Color(0x1FFFFFFF);
const _accent = Color(0xFF8B6CFF);
const _muted = Color(0xFF9A9AA6);
const _text = Color(0xFFE9E9EF);

/// Edge-docked frosted navigation rail.
///
/// Collapses to a 56px icon rail and expands to a 264px drawer. The canvas
/// under it remains visible through the backdrop blur.
class Sidebar extends StatelessWidget {
  const Sidebar({
    super.key,
    required this.controller,
    this.onAddRoots,
    this.onZoomIn,
    this.onZoomOut,
    this.onZoomReset,
    this.onGoHome,
    this.onJumpRandom,
    this.onPickRules,
    this.onReloadRules,
  });

  final AppController controller;
  final VoidCallback? onAddRoots;
  final VoidCallback? onZoomIn;
  final VoidCallback? onZoomOut;
  final VoidCallback? onZoomReset;
  final VoidCallback? onGoHome;
  final VoidCallback? onJumpRandom;
  final VoidCallback? onPickRules;
  final VoidCallback? onReloadRules;

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: controller,
      builder: (context, _) {
        final expanded = controller.sidebarExpanded;
        return Align(
          alignment: Alignment.centerLeft,
          child: ClipRRect(
            borderRadius: expanded
                ? const BorderRadius.only(
                    topRight: Radius.circular(18),
                    bottomRight: Radius.circular(18),
                  )
                : BorderRadius.zero,
            child: BackdropFilter(
              filter: ImageFilter.blur(sigmaX: 20, sigmaY: 20),
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 220),
                curve: Curves.easeOutCubic,
                width: expanded ? 264 : 56,
                decoration: BoxDecoration(
                  color: _panelColor,
                  border: const Border(right: BorderSide(color: _borderColor)),
                  boxShadow: const <BoxShadow>[
                    BoxShadow(
                      color: Color(0x66000000),
                      blurRadius: 26,
                      offset: Offset(8, 0),
                    ),
                  ],
                ),
                child: Material(
                  color: Colors.transparent,
                  child: expanded
                      ? _ExpandedPanel(
                          controller: controller,
                          onAddRoots: onAddRoots,
                          onZoomIn: onZoomIn,
                          onZoomOut: onZoomOut,
                          onZoomReset: onZoomReset,
                          onGoHome: onGoHome,
                          onJumpRandom: onJumpRandom,
                          onPickRules: onPickRules,
                          onReloadRules: onReloadRules,
                        )
                      : _CollapsedRail(
                          controller: controller,
                          onZoomIn: onZoomIn,
                          onZoomOut: onZoomOut,
                          onZoomReset: onZoomReset,
                          onGoHome: onGoHome,
                          onJumpRandom: onJumpRandom,
                        ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

class _ExpandedPanel extends StatelessWidget {
  const _ExpandedPanel({
    required this.controller,
    this.onAddRoots,
    this.onZoomIn,
    this.onZoomOut,
    this.onZoomReset,
    this.onGoHome,
    this.onJumpRandom,
    this.onPickRules,
    this.onReloadRules,
  });

  final AppController controller;
  final VoidCallback? onAddRoots;
  final VoidCallback? onZoomIn;
  final VoidCallback? onZoomOut;
  final VoidCallback? onZoomReset;
  final VoidCallback? onGoHome;
  final VoidCallback? onJumpRandom;
  final VoidCallback? onPickRules;
  final VoidCallback? onReloadRules;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 8, 10),
          child: Row(
            children: [
              const Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      '图库',
                      style: TextStyle(
                        color: _text,
                        fontSize: 14,
                        fontWeight: FontWeight.w700,
                        letterSpacing: 0.6,
                      ),
                    ),
                    SizedBox(height: 2),
                    Text('本地书架', style: TextStyle(color: _muted, fontSize: 10)),
                  ],
                ),
              ),
              IconButton(
                onPressed: controller.toggleSidebar,
                icon: const Icon(Icons.chevron_left, size: 18),
                color: _muted,
                tooltip: '收起侧栏',
                visualDensity: VisualDensity.compact,
              ),
            ],
          ),
        ),
        const Divider(height: 1, color: _borderColor),
        Expanded(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(12, 12, 12, 16),
            child: _ExpandedBody(
              controller: controller,
              onAddRoots: onAddRoots,
              onZoomIn: onZoomIn,
              onZoomOut: onZoomOut,
              onZoomReset: onZoomReset,
              onGoHome: onGoHome,
              onJumpRandom: onJumpRandom,
              onPickRules: onPickRules,
              onReloadRules: onReloadRules,
            ),
          ),
        ),
        _Footer(controller: controller, expanded: true),
      ],
    );
  }
}

class _CollapsedRail extends StatelessWidget {
  const _CollapsedRail({
    required this.controller,
    this.onZoomIn,
    this.onZoomOut,
    this.onZoomReset,
    this.onGoHome,
    this.onJumpRandom,
  });

  final AppController controller;
  final VoidCallback? onZoomIn;
  final VoidCallback? onZoomOut;
  final VoidCallback? onZoomReset;
  final VoidCallback? onGoHome;
  final VoidCallback? onJumpRandom;

  @override
  Widget build(BuildContext context) {
    final active = _activeKind(controller.route.kind);
    final total = controller.summary?.totalItems ?? controller.totalItems;
    final nextSort = SortMode
        .values[(controller.sortMode.index + 1) % SortMode.values.length];

    return Column(
      children: [
        _BrandRail(onTap: controller.toggleSidebar),
        const Divider(height: 1, color: _borderColor),
        Expanded(
          child: SingleChildScrollView(
            padding: const EdgeInsets.symmetric(vertical: 7),
            child: Column(
              children: [
                _RailNavButton(
                  icon: Icons.home_outlined,
                  label: '首页',
                  tooltip: '全部图片墙',
                  active: active == AppRouteKind.wall,
                  onTap: controller.goWall,
                ),
                _RailNavButton(
                  icon: Icons.sell_outlined,
                  label: '标签',
                  tooltip: '标签总览',
                  active:
                      active == AppRouteKind.tags || active == AppRouteKind.tag,
                  onTap: controller.goTags,
                ),
                _RailNavButton(
                  icon: Icons.favorite_border_rounded,
                  label: '收藏',
                  tooltip: '收藏（${controller.summary?.favoriteCount ?? 0}）',
                  active:
                      active == AppRouteKind.favs || active == AppRouteKind.fav,
                  onTap: controller.goFavs,
                ),
                _RailNavButton(
                  icon: Icons.shield_outlined,
                  label: '分级',
                  tooltip: '分级总览',
                  active:
                      active == AppRouteKind.ratings ||
                      active == AppRouteKind.rating,
                  onTap: controller.goRatings,
                ),
                _RailNavButton(
                  icon: Icons.folder_copy_outlined,
                  label: '分组',
                  tooltip: '分组总览',
                  active:
                      active == AppRouteKind.groups ||
                      active == AppRouteKind.group,
                  onTap: controller.goGroups,
                ),
                _RailNavButton(
                  icon: Icons.search_rounded,
                  label: '搜索',
                  tooltip: '搜索图库（Ctrl+K）',
                  onTap: controller.openPalette,
                ),
                _RailNavButton(
                  icon: Icons.sort_rounded,
                  label: '排序',
                  tooltip: '排序：${controller.sortMode.label}，点击切换',
                  onTap: () => controller.setSort(nextSort),
                  onSecondaryTap: controller.toggleAscending,
                ),
              ],
            ),
          ),
        ),
        const Divider(height: 1, color: _borderColor),
        Padding(
          padding: const EdgeInsets.fromLTRB(0, 8, 0, 10),
          child: Column(
            children: [
              _WallMiniGrid(
                onZoomOut: onZoomOut,
                onZoomIn: onZoomIn,
                onZoomReset: onZoomReset,
                onGoHome: onGoHome,
                onJumpRandom: onJumpRandom,
              ),
              const SizedBox(height: 7),
              _RailToolButton(
                icon: Icons.folder_open_outlined,
                tooltip: '图库目录与规则',
                onTap: controller.toggleSidebar,
              ),
              const SizedBox(height: 9),
              RotatedBox(
                quarterTurns: 3,
                child: Text(
                  '${controller.items.length} / $total',
                  style: const TextStyle(
                    color: _muted,
                    fontSize: 8.5,
                    fontWeight: FontWeight.w600,
                    letterSpacing: 0.5,
                    fontFeatures: <FontFeature>[FontFeature.tabularFigures()],
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _BrandRail extends StatelessWidget {
  const _BrandRail({required this.onTap});

  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: '展开图库目录',
      child: InkWell(
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(0, 14, 0, 11),
          child: Column(
            children: [
              Container(
                width: 6,
                height: 6,
                decoration: const BoxDecoration(
                  color: _accent,
                  shape: BoxShape.circle,
                  boxShadow: <BoxShadow>[
                    BoxShadow(
                      color: Color(0xAA8B6CFF),
                      blurRadius: 10,
                      spreadRadius: 2,
                    ),
                  ],
                ),
              ),
              const SizedBox(height: 10),
              for (final letter in 'KANALIB'.split(''))
                Text(
                  letter,
                  style: const TextStyle(
                    color: Color(0xFFD8D8E0),
                    fontSize: 8.5,
                    fontWeight: FontWeight.w600,
                    letterSpacing: 0.4,
                    height: 1.35,
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _RailNavButton extends StatelessWidget {
  const _RailNavButton({
    required this.icon,
    required this.label,
    required this.tooltip,
    this.active = false,
    this.onTap,
    this.onSecondaryTap,
  });

  final IconData icon;
  final String label;
  final String tooltip;
  final bool active;
  final VoidCallback? onTap;
  final VoidCallback? onSecondaryTap;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      preferBelow: false,
      child: InkWell(
        onTap: onTap,
        onSecondaryTap: onSecondaryTap,
        borderRadius: BorderRadius.circular(8),
        child: SizedBox(
          width: 56,
          height: 50,
          child: Stack(
            children: [
              if (active)
                Positioned(
                  left: 0,
                  top: 9,
                  bottom: 9,
                  child: Container(
                    width: 2,
                    decoration: const BoxDecoration(
                      color: _accent,
                      borderRadius: BorderRadius.horizontal(
                        right: Radius.circular(2),
                      ),
                      boxShadow: <BoxShadow>[
                        BoxShadow(
                          color: Color(0xAA8B6CFF),
                          blurRadius: 9,
                          spreadRadius: 1,
                        ),
                      ],
                    ),
                  ),
                ),
              Center(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(icon, size: 17, color: active ? _text : _muted),
                    const SizedBox(height: 3),
                    Text(
                      label,
                      style: TextStyle(
                        color: active ? _text : _muted,
                        fontSize: 8.5,
                        fontWeight: active ? FontWeight.w600 : FontWeight.w500,
                        letterSpacing: 0.4,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _WallMiniGrid extends StatelessWidget {
  const _WallMiniGrid({
    this.onZoomIn,
    this.onZoomOut,
    this.onZoomReset,
    this.onGoHome,
    this.onJumpRandom,
  });

  final VoidCallback? onZoomIn;
  final VoidCallback? onZoomOut;
  final VoidCallback? onZoomReset;
  final VoidCallback? onGoHome;
  final VoidCallback? onJumpRandom;

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            _RailToolButton(
              icon: Icons.remove,
              tooltip: '缩小',
              onTap: onZoomOut,
            ),
            const SizedBox(width: 4),
            _RailToolButton(icon: Icons.add, tooltip: '放大', onTap: onZoomIn),
          ],
        ),
        const SizedBox(height: 4),
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            _RailToolButton(
              icon: Icons.fit_screen_outlined,
              tooltip: '缩放复位',
              onTap: onZoomReset,
            ),
            const SizedBox(width: 4),
            _RailToolButton(
              icon: Icons.center_focus_strong_outlined,
              tooltip: '回到起点（右键随机跳转）',
              onTap: onGoHome,
              onLongPress: onJumpRandom,
            ),
          ],
        ),
      ],
    );
  }
}

class _RailToolButton extends StatelessWidget {
  const _RailToolButton({
    required this.icon,
    required this.tooltip,
    this.onTap,
    this.onLongPress,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback? onTap;
  final VoidCallback? onLongPress;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: InkWell(
        onTap: onTap,
        onLongPress: onLongPress,
        borderRadius: BorderRadius.circular(6),
        child: SizedBox(
          width: 20,
          height: 20,
          child: Icon(
            icon,
            size: 13,
            color: onTap == null ? _muted.withValues(alpha: 0.35) : _muted,
          ),
        ),
      ),
    );
  }
}

class _ExpandedBody extends StatelessWidget {
  const _ExpandedBody({
    required this.controller,
    this.onAddRoots,
    this.onZoomIn,
    this.onZoomOut,
    this.onZoomReset,
    this.onGoHome,
    this.onJumpRandom,
    this.onPickRules,
    this.onReloadRules,
  });

  final AppController controller;
  final VoidCallback? onAddRoots;
  final VoidCallback? onZoomIn;
  final VoidCallback? onZoomOut;
  final VoidCallback? onZoomReset;
  final VoidCallback? onGoHome;
  final VoidCallback? onJumpRandom;
  final VoidCallback? onPickRules;
  final VoidCallback? onReloadRules;

  @override
  Widget build(BuildContext context) {
    final summary = controller.summary;
    final active = _activeKind(controller.route.kind);
    final ratingCount =
        summary?.ratingCounts.fold<int>(0, (sum, item) => sum + item.count) ??
        0;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _NavTile(
          icon: Icons.grid_view_rounded,
          label: '全部图片墙',
          count: summary?.totalItems,
          active: active == AppRouteKind.wall,
          onTap: controller.goWall,
        ),
        _NavTile(
          icon: Icons.sell_outlined,
          label: '标签总览',
          count: summary?.tagFacets.length,
          active: active == AppRouteKind.tags || active == AppRouteKind.tag,
          onTap: controller.goTags,
        ),
        _NavTile(
          icon: Icons.favorite_border_rounded,
          label: '收藏',
          count: summary?.favoriteCount,
          active: active == AppRouteKind.favs || active == AppRouteKind.fav,
          onTap: controller.goFavs,
        ),
        _NavTile(
          icon: Icons.shield_outlined,
          label: '分级',
          count: ratingCount,
          active:
              active == AppRouteKind.ratings || active == AppRouteKind.rating,
          onTap: controller.goRatings,
        ),
        _NavTile(
          icon: Icons.folder_copy_outlined,
          label: '分组',
          count: summary?.groupFacets.length,
          active: active == AppRouteKind.groups || active == AppRouteKind.group,
          onTap: controller.goGroups,
        ),
        const SizedBox(height: 18),
        const _SectionLabel('排序'),
        const SizedBox(height: 8),
        Wrap(
          spacing: 5,
          runSpacing: 5,
          children: [
            for (final mode in SortMode.values)
              _SortChip(
                label: mode.label,
                active: controller.sortMode == mode,
                onTap: () => controller.setSort(mode),
              ),
          ],
        ),
        const SizedBox(height: 6),
        InkWell(
          onTap: controller.toggleAscending,
          borderRadius: BorderRadius.circular(7),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 5),
            child: Row(
              children: [
                Icon(
                  controller.ascending
                      ? Icons.arrow_upward_rounded
                      : Icons.arrow_downward_rounded,
                  size: 13,
                  color: _muted,
                ),
                const SizedBox(width: 5),
                Text(
                  controller.ascending ? '升序' : '降序',
                  style: const TextStyle(color: _muted, fontSize: 10),
                ),
              ],
            ),
          ),
        ),
        const SizedBox(height: 16),
        const _SectionLabel('视图'),
        const SizedBox(height: 7),
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [
            _RailControl(icon: Icons.remove, tooltip: '缩小', onTap: onZoomOut),
            _RailControl(icon: Icons.add, tooltip: '放大', onTap: onZoomIn),
            _RailControl(
              icon: Icons.fit_screen_outlined,
              tooltip: '缩放复位',
              onTap: onZoomReset,
            ),
            _RailControl(
              icon: Icons.center_focus_strong_outlined,
              tooltip: '回到起点',
              onTap: onGoHome,
            ),
            _RailControl(
              icon: Icons.casino_outlined,
              tooltip: '随机跳转',
              onTap: onJumpRandom,
            ),
          ],
        ),
        const SizedBox(height: 18),
        Row(
          children: [
            const Expanded(child: _SectionLabel('图库目录')),
            IconButton(
              onPressed: onAddRoots,
              icon: const Icon(Icons.add, size: 15),
              color: _muted,
              tooltip: '添加文件夹',
              visualDensity: VisualDensity.compact,
            ),
          ],
        ),
        if (summary == null || summary.roots.isEmpty)
          const Padding(
            padding: EdgeInsets.symmetric(horizontal: 4, vertical: 3),
            child: Text(
              '尚未添加图库目录。',
              style: TextStyle(color: _muted, fontSize: 10.5, height: 1.4),
            ),
          )
        else
          for (final root in summary.roots)
            _RootRow(root: root, controller: controller),
        const SizedBox(height: 8),
        InkWell(
          onTap: onAddRoots,
          borderRadius: BorderRadius.circular(8),
          child: Container(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 7),
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(8),
              border: Border.all(color: _borderColor),
            ),
            child: const Row(
              children: [
                Icon(Icons.create_new_folder_outlined, size: 14, color: _muted),
                SizedBox(width: 7),
                Text('+ 添加文件夹', style: TextStyle(color: _text, fontSize: 11)),
              ],
            ),
          ),
        ),
        const SizedBox(height: 18),
        const _SectionLabel('扫描与规则'),
        const SizedBox(height: 7),
        Container(
          padding: const EdgeInsets.all(9),
          decoration: BoxDecoration(
            color: _surfaceColor,
            borderRadius: BorderRadius.circular(9),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                controller.statusText,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: _text,
                  fontSize: 10.5,
                  height: 1.35,
                ),
              ),
              const SizedBox(height: 7),
              ClipRRect(
                borderRadius: BorderRadius.circular(3),
                child: LinearProgressIndicator(
                  value: controller.isScanning
                      ? (controller.scanProgress ?? 0)
                      : 0,
                  minHeight: 4,
                  backgroundColor: _surfaceHigh,
                  color: _accent,
                ),
              ),
              const SizedBox(height: 7),
              Row(
                children: [
                  Expanded(
                    child: _MiniButton(
                      label: '重新扫描',
                      onTap: controller.isBusy ? null : controller.triggerScan,
                    ),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: _MiniButton(
                      label: '重载规则',
                      onTap: controller.isBusy
                          ? null
                          : onReloadRules ?? controller.reloadRules,
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 6),
              _MiniButton(
                label: '选择 rules.toml',
                onTap: controller.isBusy ? null : onPickRules,
              ),
            ],
          ),
        ),
        if (controller.canUndo) ...[
          const SizedBox(height: 8),
          InkWell(
            onTap: controller.isBusy ? null : controller.undo,
            borderRadius: BorderRadius.circular(8),
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 7),
              decoration: BoxDecoration(
                color: _accent.withValues(alpha: 0.12),
                borderRadius: BorderRadius.circular(8),
                border: Border.all(color: _accent.withValues(alpha: 0.35)),
              ),
              child: Row(
                children: [
                  const Icon(Icons.undo_rounded, size: 14, color: _accent),
                  const SizedBox(width: 7),
                  Expanded(
                    child: Text(
                      controller.undoLabel ?? '撤销上一步',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(color: _accent, fontSize: 10.5),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ],
    );
  }
}

class _Footer extends StatelessWidget {
  const _Footer({required this.controller, required this.expanded});

  final AppController controller;
  final bool expanded;

  @override
  Widget build(BuildContext context) {
    if (!expanded) {
      return Padding(
        padding: const EdgeInsets.only(bottom: 12),
        child: Tooltip(
          message: '已加载 ${controller.items.length} / ${controller.totalItems}',
          child: Column(
            children: [
              const Icon(Icons.photo_outlined, size: 13, color: _muted),
              const SizedBox(height: 2),
              Text(
                '${controller.items.length}',
                style: const TextStyle(color: _muted, fontSize: 9),
              ),
            ],
          ),
        ),
      );
    }
    final total = controller.summary?.totalItems ?? controller.totalItems;
    return Container(
      padding: const EdgeInsets.fromLTRB(14, 9, 14, 11),
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: _borderColor)),
      ),
      child: Row(
        children: [
          Expanded(
            child: Text(
              '${controller.items.length} / $total 已载入',
              style: const TextStyle(color: _muted, fontSize: 9.5),
            ),
          ),
          Text(
            'rev ${controller.summary?.revision ?? 0}',
            style: const TextStyle(color: Color(0xFF5F6472), fontSize: 9),
          ),
        ],
      ),
    );
  }
}

class _NavTile extends StatelessWidget {
  const _NavTile({
    required this.icon,
    required this.label,
    required this.active,
    required this.onTap,
    this.count,
  });

  final IconData icon;
  final String label;
  final bool active;
  final VoidCallback onTap;
  final int? count;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 3),
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(8),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 8),
          decoration: BoxDecoration(
            color: active
                ? _accent.withValues(alpha: 0.14)
                : Colors.transparent,
            borderRadius: BorderRadius.circular(8),
          ),
          child: Row(
            children: [
              Icon(icon, size: 16, color: active ? _accent : _muted),
              const SizedBox(width: 9),
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    color: active ? _text : const Color(0xFFC4C4CE),
                    fontSize: 12,
                    fontWeight: active ? FontWeight.w600 : FontWeight.w400,
                  ),
                ),
              ),
              if (count != null)
                Container(
                  constraints: const BoxConstraints(minWidth: 18),
                  padding: const EdgeInsets.symmetric(
                    horizontal: 5,
                    vertical: 1.5,
                  ),
                  decoration: BoxDecoration(
                    color: active
                        ? _accent.withValues(alpha: 0.2)
                        : _surfaceHigh,
                    borderRadius: BorderRadius.circular(999),
                  ),
                  child: Text(
                    _compact(count!),
                    textAlign: TextAlign.center,
                    style: TextStyle(
                      color: active ? _accent : _muted,
                      fontSize: 9,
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

class _RailControl extends StatelessWidget {
  const _RailControl({required this.icon, required this.tooltip, this.onTap});

  final IconData icon;
  final String tooltip;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(7),
        child: Container(
          width: 36,
          height: 32,
          decoration: BoxDecoration(
            color: _surfaceColor,
            borderRadius: BorderRadius.circular(7),
          ),
          child: Icon(
            icon,
            size: 16,
            color: onTap == null ? _muted.withValues(alpha: 0.35) : _muted,
          ),
        ),
      ),
    );
  }
}

class _RootRow extends StatelessWidget {
  const _RootRow({required this.root, required this.controller});

  final String root;
  final AppController controller;

  @override
  Widget build(BuildContext context) {
    final parts = root
        .split(RegExp(r'[\\/]'))
        .where((part) => part.isNotEmpty)
        .toList();
    final name = parts.isEmpty ? root : parts.last;
    return Padding(
      padding: const EdgeInsets.only(bottom: 2),
      child: Row(
        children: [
          const Icon(Icons.folder_outlined, size: 13, color: _muted),
          const SizedBox(width: 6),
          Expanded(
            child: Tooltip(
              message: root,
              child: Text(
                name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: Color(0xFFC4C4CE),
                  fontSize: 10.5,
                ),
              ),
            ),
          ),
          InkWell(
            onTap: controller.isBusy ? null : () => controller.removeRoot(root),
            borderRadius: BorderRadius.circular(4),
            child: const Padding(
              padding: EdgeInsets.all(3),
              child: Icon(Icons.close, size: 12, color: _muted),
            ),
          ),
        ],
      ),
    );
  }
}

class _SortChip extends StatelessWidget {
  const _SortChip({
    required this.label,
    required this.active,
    required this.onTap,
  });

  final String label;
  final bool active;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(6),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 4),
        decoration: BoxDecoration(
          color: active ? _accent.withValues(alpha: 0.16) : _surfaceColor,
          borderRadius: BorderRadius.circular(6),
          border: Border.all(
            color: active ? _accent.withValues(alpha: 0.45) : _borderColor,
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: active ? _accent : _muted,
            fontSize: 9.5,
            fontWeight: active ? FontWeight.w600 : FontWeight.w400,
          ),
        ),
      ),
    );
  }
}

class _MiniButton extends StatelessWidget {
  const _MiniButton({required this.label, this.onTap});

  final String label;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(6),
      child: Container(
        padding: const EdgeInsets.symmetric(vertical: 6),
        decoration: BoxDecoration(
          color: _surfaceHigh,
          borderRadius: BorderRadius.circular(6),
        ),
        child: Text(
          label,
          textAlign: TextAlign.center,
          style: TextStyle(
            color: onTap == null ? _muted.withValues(alpha: 0.4) : _text,
            fontSize: 9.5,
          ),
        ),
      ),
    );
  }
}

class _SectionLabel extends StatelessWidget {
  const _SectionLabel(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    return Text(
      text,
      style: const TextStyle(
        color: Color(0xFFB9BECC),
        fontSize: 9.5,
        fontWeight: FontWeight.w700,
        letterSpacing: 1.0,
      ),
    );
  }
}

AppRouteKind _activeKind(AppRouteKind kind) {
  if (kind == AppRouteKind.detail) return AppRouteKind.wall;
  return kind;
}

String _compact(int value) {
  if (value < 1000) return '$value';
  if (value < 10000) return '${(value / 1000).toStringAsFixed(1)}k';
  return '${(value / 1000).round()}k';
}
