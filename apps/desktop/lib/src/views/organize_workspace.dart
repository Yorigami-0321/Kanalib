import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';
import '../wall/image_paths.dart';

const Color _canvas = Color(0xFF070707);
const Color _surface = Color(0xFF0C0C0C);
const Color _elevated = Color(0xFF161616);
const Color _ink = Color(0xFFF7F4EE);
const Color _muted = Color(0xFF8F8F92);
const Color _hairline = Color(0x17F7F4EE);

/// Explicit batch-organize surface; the home wall stays untouched.
class OrganizeWorkspace extends StatefulWidget {
  const OrganizeWorkspace({
    super.key,
    required this.controller,
    this.enableWindowChrome = false,
  });

  final AppController controller;
  final bool enableWindowChrome;

  @override
  State<OrganizeWorkspace> createState() => _OrganizeWorkspaceState();
}

class _OrganizeWorkspaceState extends State<OrganizeWorkspace> {
  String? _anchorPath;
  late final ScrollController _gridController;

  AppController get _controller => widget.controller;

  @override
  void initState() {
    super.initState();
    _gridController = ScrollController()..addListener(_handleGridScroll);
  }

  @override
  void dispose() {
    _gridController
      ..removeListener(_handleGridScroll)
      ..dispose();
    super.dispose();
  }

  void _handleGridScroll() {
    if (!_gridController.hasClients) return;
    final position = _gridController.position;
    if (position.pixels >= position.maxScrollExtent - 400) {
      unawaited(_controller.loadMore());
    }
  }

  void _select(WallItemDto item, int index) {
    final items = _controller.items;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    if (shift && _anchorPath != null) {
      final anchor = items.indexWhere((entry) => entry.path == _anchorPath);
      if (anchor >= 0) {
        final start = math.min(anchor, index);
        final end = math.max(anchor, index);
        _controller.selectOrganizeRange(
          items.sublist(start, end + 1).map((entry) => entry.path).toList(),
        );
        return;
      }
    }
    _controller.toggleOrganizeSelect(item.path);
    setState(() => _anchorPath = item.path);
  }

  Future<void> _createCollection() async {
    final name = await _promptText(
      context: context,
      title: '新建相册',
      hint: '相册名称',
      confirm: '创建',
      fieldKey: const ValueKey<String>('organize-new-album-field'),
      confirmKey: const ValueKey<String>('organize-new-album-confirm'),
    );
    if (name == null || name.trim().isEmpty) return;
    await _controller.createCollection(name);
  }

  Future<void> _batchTag() async {
    final action = await _promptTagAction(context);
    if (action == null || action.tag.trim().isEmpty) return;
    if (action.add) {
      await _controller.batchAddTag(action.tag);
    } else {
      await _controller.batchRemoveTag(action.tag);
    }
  }

  Future<void> _addToCollection() async {
    final collection = await _pickCollection();
    if (collection == null) return;
    await _controller.addPathsToCollection(
      collection.id,
      _controller.organizeSelection.toList(growable: false),
    );
  }

  Future<void> _removeFromCollection() async {
    final id = _controller.activeCollectionId;
    if (id == null) return;
    await _controller.removePathsFromCollection(
      id,
      _controller.organizeSelection.toList(growable: false),
    );
  }

  Future<CollectionDto?> _pickCollection() {
    final collections = _controller.collections;
    return showDialog<CollectionDto>(
      context: context,
      builder: (context) {
        return AlertDialog(
          backgroundColor: _elevated,
          title: const Text('加入相册', style: TextStyle(color: _ink)),
          content: SizedBox(
            width: 340,
            child: collections.isEmpty
                ? const Text(
                    '还没有手动相册，先新建一个。',
                    style: TextStyle(color: _muted, fontSize: 13),
                  )
                : ListView(
                    shrinkWrap: true,
                    children: <Widget>[
                      for (final collection in collections)
                        ListTile(
                          key: ValueKey<String>(
                            'organize-pick-album-${collection.id}',
                          ),
                          dense: true,
                          leading: const Icon(
                            Icons.photo_album_outlined,
                            color: _muted,
                            size: 18,
                          ),
                          title: Text(
                            collection.name,
                            style: const TextStyle(color: _ink),
                          ),
                          subtitle: Text(
                            '${collection.count} 张',
                            style: const TextStyle(color: _muted),
                          ),
                          onTap: () => Navigator.of(context).pop(collection),
                        ),
                    ],
                  ),
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const Text('取消'),
            ),
            TextButton(
              key: const ValueKey<String>('organize-pick-new-album'),
              onPressed: () async {
                Navigator.of(context).pop();
                await _createCollection();
              },
              child: const Text('新建相册'),
            ),
          ],
        );
      },
    );
  }

  Future<void> _confirmTrash() async {
    final count = _controller.organizeSelection.length;
    if (count == 0) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) {
        return AlertDialog(
          backgroundColor: _elevated,
          title: const Text('移入回收站', style: TextStyle(color: _ink)),
          content: Text(
            '确定将选中的 $count 张图片移入系统回收站吗？\n'
            '之后仍可在回收站中恢复。',
            style: const TextStyle(color: _muted, fontSize: 13, height: 1.5),
          ),
          actions: <Widget>[
            TextButton(
              key: const ValueKey<String>('organize-trash-cancel'),
              onPressed: () => Navigator.of(context).pop(false),
              child: const Text('取消'),
            ),
            TextButton(
              key: const ValueKey<String>('organize-trash-confirm'),
              onPressed: () => Navigator.of(context).pop(true),
              style: TextButton.styleFrom(
                foregroundColor: KanalibColors.favorite,
              ),
              child: Text('移入回收站（$count）'),
            ),
          ],
        );
      },
    );
    if (confirmed ?? false) {
      await _controller.batchTrash();
    }
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: _controller,
      builder: (context, _) {
        final items = _controller.items;
        final selected = _controller.organizeSelection.length;
        return Container(
          key: const ValueKey<String>('organize-workspace'),
          color: _canvas,
          child: Stack(
            fit: StackFit.expand,
            children: <Widget>[
              Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  _OrganizeTopBar(
                    controller: _controller,
                    enableWindowChrome: widget.enableWindowChrome,
                    onCreateCollection: () => unawaited(_createCollection()),
                  ),
                  Expanded(
                    child: items.isEmpty
                        ? const _OrganizeEmpty()
                        : LayoutBuilder(
                            builder: (context, constraints) {
                              final columns = (constraints.maxWidth / 188)
                                  .floor()
                                  .clamp(2, 8);
                              return GridView.builder(
                                key: const ValueKey<String>('organize-grid'),
                                controller: _gridController,
                                padding: EdgeInsets.fromLTRB(
                                  18,
                                  10,
                                  18,
                                  selected > 0 ? 132 : 26,
                                ),
                                gridDelegate:
                                    SliverGridDelegateWithFixedCrossAxisCount(
                                      crossAxisCount: columns,
                                      mainAxisSpacing: 10,
                                      crossAxisSpacing: 10,
                                      childAspectRatio: 1,
                                    ),
                                itemCount: items.length,
                                itemBuilder: (context, index) {
                                  final item = items[index];
                                  return _OrganizeTile(
                                    item: item,
                                    selected: _controller.organizeSelection
                                        .contains(item.path),
                                    onTap: () => _select(item, index),
                                  );
                                },
                              );
                            },
                          ),
                  ),
                ],
              ),
              if (selected > 0)
                Positioned(
                  left: 16,
                  right: 16,
                  bottom: 16,
                  child: _BatchBar(
                    controller: _controller,
                    onBatchTag: () => unawaited(_batchTag()),
                    onAddToCollection: () => unawaited(_addToCollection()),
                    onRemoveFromCollection: () =>
                        unawaited(_removeFromCollection()),
                    onTrash: () => unawaited(_confirmTrash()),
                  ),
                ),
            ],
          ),
        );
      },
    );
  }
}

class _OrganizeTopBar extends StatelessWidget {
  const _OrganizeTopBar({
    required this.controller,
    required this.enableWindowChrome,
    required this.onCreateCollection,
  });

  final AppController controller;
  final bool enableWindowChrome;
  final VoidCallback onCreateCollection;

  @override
  Widget build(BuildContext context) {
    final right = enableWindowChrome ? 168.0 : 18.0;
    return Container(
      padding: EdgeInsets.fromLTRB(18, 14, right, 10),
      decoration: const BoxDecoration(
        color: _surface,
        border: Border(bottom: BorderSide(color: _hairline)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              const Icon(
                Icons.checklist_rounded,
                size: 18,
                color: KanalibColors.accent,
              ),
              const SizedBox(width: 8),
              Text(
                '批量整理模式',
                style: const TextStyle(
                  color: _ink,
                  fontSize: 15,
                  fontWeight: FontWeight.w700,
                  letterSpacing: -0.2,
                ),
              ),
              const SizedBox(width: 8),
              Text(
                '· 已选 ${controller.organizeSelection.length} / '
                '已加载 ${controller.items.length}（共 ${controller.totalItems} 张）',
                style: const TextStyle(color: _muted, fontSize: 12),
              ),
              const Spacer(),
              _TopAction(
                key: const ValueKey<String>('organize-select-all'),
                label: '全选 (Ctrl+A)',
                onTap: controller.selectAllOrganize,
              ),
              const SizedBox(width: 6),
              _TopAction(
                key: const ValueKey<String>('organize-clear-selection'),
                label: '清空',
                onTap: controller.clearOrganizeSelection,
              ),
              const SizedBox(width: 6),
              _TopAction(
                key: const ValueKey<String>('organize-exit'),
                label: '退出 (Esc)',
                emphasis: true,
                onTap: controller.exitOrganizeMode,
              ),
            ],
          ),
          const SizedBox(height: 10),
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Row(
              children: <Widget>[
                _AlbumChip(
                  key: const ValueKey<String>('organize-album-all'),
                  label: '全部',
                  selected: controller.activeCollectionId == null,
                  onTap: () => unawaited(controller.clearCollectionFilter()),
                ),
                for (final collection in controller.collections) ...<Widget>[
                  const SizedBox(width: 6),
                  _AlbumChip(
                    key: ValueKey<String>('organize-album-${collection.id}'),
                    label: '${collection.name} · ${collection.count}',
                    selected: controller.activeCollectionId == collection.id,
                    onTap: () =>
                        unawaited(controller.openCollection(collection)),
                  ),
                ],
                const SizedBox(width: 6),
                _AlbumChip(
                  key: const ValueKey<String>('organize-new-album'),
                  label: '+ 新建相册',
                  selected: false,
                  dashed: true,
                  onTap: onCreateCollection,
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _TopAction extends StatelessWidget {
  const _TopAction({
    super.key,
    required this.label,
    required this.onTap,
    this.emphasis = false,
  });

  final String label;
  final VoidCallback onTap;
  final bool emphasis;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(7),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
        decoration: BoxDecoration(
          color: emphasis
              ? _ink.withValues(alpha: 0.1)
              : _ink.withValues(alpha: 0.05),
          borderRadius: BorderRadius.circular(7),
          border: Border.all(color: _hairline),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: emphasis ? _ink : _muted,
            fontSize: 11,
            fontWeight: FontWeight.w600,
          ),
        ),
      ),
    );
  }
}

class _AlbumChip extends StatelessWidget {
  const _AlbumChip({
    super.key,
    required this.label,
    required this.selected,
    required this.onTap,
    this.dashed = false,
  });

  final String label;
  final bool selected;
  final VoidCallback onTap;
  final bool dashed;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(999),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 140),
        padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 6),
        decoration: BoxDecoration(
          color: selected
              ? _ink.withValues(alpha: 0.14)
              : (dashed ? Colors.transparent : _elevated),
          borderRadius: BorderRadius.circular(999),
          border: Border.all(
            color: selected
                ? _ink.withValues(alpha: 0.28)
                : _ink.withValues(alpha: dashed ? 0.16 : 0.08),
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: selected ? _ink : _muted,
            fontSize: 11,
            fontWeight: selected ? FontWeight.w600 : FontWeight.w400,
          ),
        ),
      ),
    );
  }
}

class _OrganizeTile extends StatefulWidget {
  const _OrganizeTile({
    required this.item,
    required this.selected,
    required this.onTap,
  });

  final WallItemDto item;
  final bool selected;
  final VoidCallback onTap;

  @override
  State<_OrganizeTile> createState() => _OrganizeTileState();
}

class _OrganizeTileState extends State<_OrganizeTile> {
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
      child: GestureDetector(
        key: ValueKey<String>('organize-item-${widget.item.id}'),
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 140),
          curve: Curves.easeOutCubic,
          decoration: BoxDecoration(
            color: _elevated,
            borderRadius: BorderRadius.circular(10),
            border: Border.all(
              color: widget.selected
                  ? KanalibColors.accent
                  : (_hovered ? _ink.withValues(alpha: 0.2) : _hairline),
              width: widget.selected ? 2 : 1,
            ),
          ),
          clipBehavior: Clip.antiAlias,
          child: Stack(
            fit: StackFit.expand,
            children: <Widget>[
              if (path.isEmpty)
                const ColoredBox(
                  color: Color(0xFF101012),
                  child: Center(
                    child: Icon(Icons.image_outlined, color: _muted, size: 24),
                  ),
                )
              else
                Image.file(
                  File(path),
                  fit: BoxFit.cover,
                  filterQuality: FilterQuality.medium,
                  gaplessPlayback: true,
                  cacheWidth: 420,
                  errorBuilder: (context, error, stack) => const ColoredBox(
                    color: Color(0xFF101012),
                    child: Center(
                      child: Icon(
                        Icons.broken_image_outlined,
                        color: _muted,
                        size: 22,
                      ),
                    ),
                  ),
                ),
              const Positioned(
                left: 0,
                right: 0,
                bottom: 0,
                height: 54,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      begin: Alignment.topCenter,
                      end: Alignment.bottomCenter,
                      colors: <Color>[Color(0x00000000), Color(0xCC070707)],
                    ),
                  ),
                ),
              ),
              Positioned(
                left: 9,
                right: 34,
                bottom: 8,
                child: Text(
                  widget.item.title.trim().isEmpty
                      ? widget.item.path.split(RegExp(r'[\\/]')).last
                      : widget.item.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: _ink,
                    fontSize: 11.5,
                    fontWeight: FontWeight.w600,
                    shadows: <Shadow>[
                      Shadow(color: Color(0xCC000000), blurRadius: 8),
                    ],
                  ),
                ),
              ),
              Positioned(
                top: 8,
                right: 8,
                child: AnimatedContainer(
                  key: ValueKey<String>('organize-select-${widget.item.id}'),
                  duration: const Duration(milliseconds: 140),
                  width: 22,
                  height: 22,
                  decoration: BoxDecoration(
                    color: widget.selected
                        ? KanalibColors.accent
                        : const Color(0x8C070707),
                    shape: BoxShape.circle,
                    border: Border.all(
                      color: widget.selected
                          ? KanalibColors.accent
                          : _ink.withValues(alpha: 0.36),
                    ),
                    boxShadow: widget.selected
                        ? const <BoxShadow>[
                            BoxShadow(
                              color: Color(0x66000000),
                              blurRadius: 12,
                              offset: Offset(0, 3),
                            ),
                          ]
                        : null,
                  ),
                  child: widget.selected
                      ? const Icon(
                          Icons.check_rounded,
                          size: 14,
                          color: _canvas,
                        )
                      : null,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _BatchBar extends StatelessWidget {
  const _BatchBar({
    required this.controller,
    required this.onBatchTag,
    required this.onAddToCollection,
    required this.onRemoveFromCollection,
    required this.onTrash,
  });

  final AppController controller;
  final VoidCallback onBatchTag;
  final VoidCallback onAddToCollection;
  final VoidCallback onRemoveFromCollection;
  final VoidCallback onTrash;

  @override
  Widget build(BuildContext context) {
    final busy = controller.isBusy;
    return FrostedSurface(
      key: const ValueKey<String>('organize-batch-bar'),
      borderRadius: const BorderRadius.all(Radius.circular(18)),
      blur: 20,
      tint: const Color(0xEB0C0C0C),
      borderColor: _ink.withValues(alpha: 0.14),
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
      boxShadow: const <BoxShadow>[
        BoxShadow(
          color: Color(0x99000000),
          blurRadius: 40,
          offset: Offset(0, 16),
        ),
      ],
      child: Wrap(
        spacing: 2,
        runSpacing: 2,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: <Widget>[
          _BatchButton(
            key: const ValueKey<String>('organize-batch-favorite'),
            icon: Icons.favorite_border_rounded,
            label: '收藏',
            onTap: busy
                ? null
                : () => unawaited(controller.batchFavorite(favorite: true)),
          ),
          _BatchButton(
            key: const ValueKey<String>('organize-batch-unfavorite'),
            icon: Icons.favorite_rounded,
            label: '取消收藏',
            onTap: busy
                ? null
                : () => unawaited(controller.batchFavorite(favorite: false)),
          ),
          const _BatchDivider(),
          const Padding(
            padding: EdgeInsets.only(right: 4),
            child: Text('星级', style: TextStyle(color: _muted, fontSize: 11)),
          ),
          _BatchButton(
            key: const ValueKey<String>('organize-batch-star-0'),
            icon: Icons.star_border_rounded,
            label: '0 星（清除）',
            onTap: busy
                ? null
                : () => unawaited(controller.batchStar(0)),
          ),
          for (var star = 1; star <= 5; star += 1)
            IconButton(
              key: ValueKey<String>('organize-batch-star-$star'),
              tooltip: '$star 星',
              onPressed: busy
                  ? null
                  : () => unawaited(controller.batchStar(star)),
              visualDensity: VisualDensity.compact,
              constraints: const BoxConstraints.tightFor(width: 28, height: 28),
              padding: EdgeInsets.zero,
              icon: const Icon(
                Icons.star_rounded,
                size: 17,
                color: KanalibColors.star,
              ),
            ),
          const _BatchDivider(),
          _BatchButton(
            key: const ValueKey<String>('organize-batch-tag'),
            icon: Icons.sell_outlined,
            label: '批量打标',
            onTap: busy ? null : onBatchTag,
          ),
          _BatchButton(
            key: const ValueKey<String>('organize-batch-album'),
            icon: Icons.photo_album_outlined,
            label: '加入相册',
            onTap: busy ? null : onAddToCollection,
          ),
          if (controller.activeCollectionId != null)
            _BatchButton(
              key: const ValueKey<String>('organize-batch-remove-album'),
              icon: Icons.playlist_remove_rounded,
              label: '移出当前相册',
              onTap: busy ? null : onRemoveFromCollection,
            ),
          _BatchButton(
            key: const ValueKey<String>('organize-export-csv'),
            icon: Icons.table_view_outlined,
            label: '导出 CSV',
            onTap: busy
                ? null
                : () => unawaited(controller.exportSelectedAssets('csv')),
          ),
          _BatchButton(
            key: const ValueKey<String>('organize-export-json'),
            icon: Icons.data_object_rounded,
            label: '导出 JSON',
            onTap: busy
                ? null
                : () => unawaited(controller.exportSelectedAssets('json')),
          ),
          const _BatchDivider(),
          _BatchButton(
            key: const ValueKey<String>('organize-batch-trash'),
            icon: Icons.delete_outline_rounded,
            label: '移入回收站',
            danger: true,
            onTap: busy ? null : onTrash,
          ),
          _BatchButton(
            key: const ValueKey<String>('organize-batch-compare'),
            icon: Icons.compare_arrows_rounded,
            label: '并排对比',
            onTap:
                busy ||
                    controller.organizeSelection.length < 2 ||
                    controller.organizeSelection.length > 4
                ? null
                : () =>
                      controller.openCompare(controller.organizeSelectedItems),
          ),
        ],
      ),
    );
  }
}

class _BatchDivider extends StatelessWidget {
  const _BatchDivider();

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 1,
      height: 20,
      margin: const EdgeInsets.symmetric(horizontal: 7),
      color: _ink.withValues(alpha: 0.12),
    );
  }
}

class _BatchButton extends StatelessWidget {
  const _BatchButton({
    super.key,
    required this.icon,
    required this.label,
    required this.onTap,
    this.danger = false,
  });

  final IconData icon;
  final String label;
  final VoidCallback? onTap;
  final bool danger;

  @override
  Widget build(BuildContext context) {
    final color = danger ? KanalibColors.favorite : _ink;
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(9),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 6),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Icon(
              icon,
              size: 15,
              color: onTap == null ? _muted : color.withValues(alpha: 0.78),
            ),
            const SizedBox(width: 5),
            Text(
              label,
              style: TextStyle(
                color: onTap == null ? _muted : color.withValues(alpha: 0.9),
                fontSize: 11.5,
                fontWeight: FontWeight.w500,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _OrganizeEmpty extends StatelessWidget {
  const _OrganizeEmpty();

  @override
  Widget build(BuildContext context) {
    return const Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Icon(Icons.inbox_outlined, size: 34, color: _muted),
          SizedBox(height: 10),
          Text('当前筛选下没有图片。', style: TextStyle(color: _muted, fontSize: 13)),
        ],
      ),
    );
  }
}

Future<String?> _promptText({
  required BuildContext context,
  required String title,
  required String hint,
  required String confirm,
  Key? fieldKey,
  Key? confirmKey,
}) async {
  final text = TextEditingController();
  final result = await showDialog<String>(
    context: context,
    builder: (context) => AlertDialog(
      backgroundColor: _elevated,
      title: Text(title, style: const TextStyle(color: _ink)),
      content: TextField(
        key: fieldKey,
        controller: text,
        autofocus: true,
        style: const TextStyle(color: _ink),
        decoration: InputDecoration(
          hintText: hint,
          hintStyle: const TextStyle(color: _muted),
        ),
        onSubmitted: (value) => Navigator.of(context).pop(value),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('取消'),
        ),
        TextButton(
          key: confirmKey,
          onPressed: () => Navigator.of(context).pop(text.text),
          child: Text(confirm),
        ),
      ],
    ),
  );
  text.dispose();
  return result;
}

Future<({String tag, bool add})?> _promptTagAction(BuildContext context) async {
  final text = TextEditingController();
  final result = await showDialog<({String tag, bool add})>(
    context: context,
    builder: (context) => AlertDialog(
      backgroundColor: _elevated,
      title: const Text('批量打标', style: TextStyle(color: _ink)),
      content: TextField(
        key: const ValueKey<String>('organize-tag-field'),
        controller: text,
        autofocus: true,
        style: const TextStyle(color: _ink),
        decoration: const InputDecoration(
          hintText: '标签名称',
          hintStyle: TextStyle(color: _muted),
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('取消'),
        ),
        TextButton(
          key: const ValueKey<String>('organize-tag-remove-confirm'),
          onPressed: () =>
              Navigator.of(context).pop((tag: text.text.trim(), add: false)),
          child: const Text('移除标签'),
        ),
        TextButton(
          key: const ValueKey<String>('organize-tag-add-confirm'),
          onPressed: () =>
              Navigator.of(context).pop((tag: text.text.trim(), add: true)),
          child: const Text('添加标签'),
        ),
      ],
    ),
  );
  text.dispose();
  return result;
}
