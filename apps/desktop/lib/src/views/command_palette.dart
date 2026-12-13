import 'dart:async';
import 'dart:io';
import 'dart:ui' show ImageFilter;

import 'package:file_picker/file_picker.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../wall/image_paths.dart';

const _surface = Color(0xF21A1A1F);
const _surfaceHigh = Color(0xFF26262E);
const _border = Color(0x4D3A3A46);
const _accent = Color(0xFF8B6CFF);
const _muted = Color(0xFF9A9AA6);
const _text = Color(0xFFE9E9EF);

/// Centered frosted command palette / visual search dialog.
class CommandPalette extends StatefulWidget {
  const CommandPalette({
    super.key,
    required this.controller,
    this.onZoomReset,
    this.onJumpRandom,
  });

  final AppController controller;
  final VoidCallback? onZoomReset;
  final VoidCallback? onJumpRandom;

  @override
  State<CommandPalette> createState() => _CommandPaletteState();
}

class _CommandPaletteState extends State<CommandPalette> {
  final TextEditingController _textController = TextEditingController();
  final FocusNode _focusNode = FocusNode(debugLabel: 'command-palette');
  final ScrollController _scroll = ScrollController();
  final Map<int, GlobalKey> _rowKeys = <int, GlobalKey>{};
  late bool _wasOpen;
  int _cursor = 0;

  @override
  void initState() {
    super.initState();
    _wasOpen = widget.controller.paletteOpen;
    widget.controller.addListener(_onControllerChanged);
    if (_wasOpen) _attach();
  }

  @override
  void dispose() {
    widget.controller.removeListener(_onControllerChanged);
    _detach();
    _textController.dispose();
    _focusNode.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _attach() {
    HardwareKeyboard.instance.addHandler(_handleKey);
    _textController.text = widget.controller.searchQuery;
    _textController.selection = TextSelection.collapsed(
      offset: _textController.text.length,
    );
    _cursor = 0;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && widget.controller.paletteOpen) _focusNode.requestFocus();
    });
  }

  void _detach() {
    HardwareKeyboard.instance.removeHandler(_handleKey);
  }

  void _onControllerChanged() {
    final open = widget.controller.paletteOpen;
    if (open != _wasOpen) {
      _wasOpen = open;
      if (open) {
        _attach();
      } else {
        _detach();
        if (_scroll.hasClients) _scroll.jumpTo(0);
      }
    }
    if (mounted) setState(() {});
  }

  bool _handleKey(KeyEvent event) {
    if (!mounted || !widget.controller.paletteOpen) return false;
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return false;
    final key = event.logicalKey;
    final composing = _textController.value.composing.isValid;
    if (composing) return false;

    if (key == LogicalKeyboardKey.escape) return false;
    final entries = _buildEntries();
    if (key == LogicalKeyboardKey.arrowDown) {
      if (entries.isNotEmpty) {
        setState(() => _cursor = (_cursor + 1) % entries.length);
        _revealCursor();
      }
      return true;
    }
    if (key == LogicalKeyboardKey.arrowUp) {
      if (entries.isNotEmpty) {
        setState(
          () => _cursor = (_cursor - 1 + entries.length) % entries.length,
        );
        _revealCursor();
      }
      return true;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      if (entries.isNotEmpty) {
        _execute(entries[_cursor.clamp(0, entries.length - 1)]);
      } else {
        _submitSearch();
      }
      return true;
    }
    return false;
  }

  void _moveCursor(int next) {
    final entries = _buildEntries();
    if (entries.isEmpty) return;
    setState(() => _cursor = next.clamp(0, entries.length - 1));
  }

  void _revealCursor() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final rowContext = _rowKeys[_cursor]?.currentContext;
      if (rowContext == null) return;
      Scrollable.ensureVisible(
        rowContext,
        duration: const Duration(milliseconds: 120),
        curve: Curves.easeOutCubic,
        alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
      );
    });
  }

  void _execute(_PaletteEntry entry) {
    widget.controller.closePalette();
    final item = entry.item;
    if (item != null) {
      widget.controller.openDetailItem(item);
      return;
    }
    entry.onSelect();
  }

  void _submitSearch() {
    final value = _textController.text;
    unawaited(widget.controller.setSearchQuery(value));
    widget.controller.closePalette();
  }

  Future<void> _pickRoots() async {
    final path = await FilePicker.getDirectoryPath(dialogTitle: '选择图库文件夹');
    if (path == null) return;
    widget.controller.closePalette();
    await widget.controller.addRoots([path]);
  }

  Future<void> _createCollection() async {
    final text = TextEditingController();
    final name = await showDialog<String>(
      context: context,
      builder: (context) {
        return AlertDialog(
          backgroundColor: _surfaceHigh,
          title: const Text('新建相册', style: TextStyle(color: _text)),
          content: TextField(
            key: const ValueKey<String>('palette-new-album-field'),
            controller: text,
            autofocus: true,
            style: const TextStyle(color: _text),
            decoration: const InputDecoration(
              hintText: '相册名称',
              hintStyle: TextStyle(color: _muted),
            ),
            onSubmitted: (value) => Navigator.of(context).pop(value),
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const Text('取消'),
            ),
            TextButton(
              key: const ValueKey<String>('palette-new-album-confirm'),
              onPressed: () => Navigator.of(context).pop(text.text),
              child: const Text('创建'),
            ),
          ],
        );
      },
    );
    text.dispose();
    if (name == null || name.trim().isEmpty) return;
    await widget.controller.createCollection(name);
  }

  void _insertSyntax(String token) {
    final current = _textController.text;
    final needsSpace =
        current.isNotEmpty && !current.endsWith(' ') && !current.endsWith('\n');
    final next = needsSpace ? '$current $token' : '$current$token';
    _textController.text = next;
    _textController.selection = TextSelection.collapsed(offset: next.length);
    _focusNode.requestFocus();
    setState(() => _cursor = 0);
  }

  List<Widget> _buildChips(String term) {
    if (term.isNotEmpty) return const <Widget>[];
    final controller = widget.controller;
    final rows = <Widget>[];
    if (controller.searchHistory.isNotEmpty) {
      rows.add(
        _PaletteSectionHeader(
          label: '最近搜索',
          trailing: _InlineLink(
            label: '清空',
            onTap: () => unawaited(controller.clearSearchHistory()),
          ),
        ),
      );
      rows.add(
        Padding(
          padding: const EdgeInsets.fromLTRB(18, 2, 18, 8),
          child: Wrap(
            spacing: 6,
            runSpacing: 6,
            children: <Widget>[
              for (final query in controller.searchHistory)
                _PaletteChip(
                  label: query,
                  icon: Icons.history_rounded,
                  onTap: () {
                    _textController.text = query;
                    _textController.selection = TextSelection.collapsed(
                      offset: query.length,
                    );
                    _submitSearch();
                  },
                ),
            ],
          ),
        ),
      );
    }
    rows.add(const _PaletteSectionHeader(label: '搜索语法'));
    rows.add(
      Padding(
        padding: const EdgeInsets.fromLTRB(18, 2, 18, 8),
        child: Wrap(
          spacing: 6,
          runSpacing: 6,
          children: <Widget>[
            for (final syntax in const <String>[
              'tag:',
              '-tag:',
              'size:>10mb',
              'dup:true',
            ])
              _PaletteChip(
                label: syntax,
                icon: Icons.code_rounded,
                onTap: () => _insertSyntax(syntax),
              ),
          ],
        ),
      ),
    );
    return rows;
  }

  List<_PaletteEntry> _buildEntries() {
    final term = _textController.text.trim().toLowerCase();
    final controller = widget.controller;
    final entries = <_PaletteEntry>[];

    if (term.isNotEmpty) {
      entries.add(
        _PaletteEntry(
          label: '在全库搜索 “${_textController.text.trim()}”',
          meta: 'Enter 应用搜索',
          icon: Icons.search,
          badge: '↵',
          section: '导航',
          onSelect: _submitSearch,
        ),
      );
      final query = _textController.text.trim();
      entries.add(
        _PaletteEntry(
          label: '保存当前搜索为智能收藏夹',
          meta: query.isEmpty ? '保存当前筛选状态' : '收藏「$query」',
          icon: Icons.bookmark_add_outlined,
          badge: '+',
          section: '收藏夹',
          onSelect: () => unawaited(
            controller.saveCurrentAsSmartCollection(
              query.isEmpty ? '未命名收藏夹' : query,
            ),
          ),
        ),
      );
    }

    if (term.isEmpty) {
      for (final saved in controller.savedSearches) {
        entries.add(
          _PaletteEntry(
            label: saved.name,
            meta: saved.pinned ? '已置顶 · 智能收藏夹' : '智能收藏夹',
            icon: saved.pinned
                ? Icons.push_pin_rounded
                : Icons.bookmarks_outlined,
            badge: saved.pinned ? '★' : '▣',
            section: '智能收藏夹',
            onSelect: () => unawaited(controller.applySmartCollection(saved)),
          ),
        );
      }
    }

    final albums = controller.collections.where((collection) {
      if (term.isEmpty) return true;
      return collection.name.toLowerCase().contains(term);
    });
    for (final collection in albums) {
      entries.add(
        _PaletteEntry(
          label: collection.name,
          meta: '手动相册 · ${collection.count} 张',
          icon: Icons.photo_album_outlined,
          badge: '▤',
          section: '手动相册',
          onSelect: () => unawaited(controller.openCollection(collection)),
        ),
      );
    }
    entries.add(
      _PaletteEntry(
        label: '新建相册',
        meta: '创建手动相册并加入整理流程',
        icon: Icons.create_new_folder_outlined,
        badge: '+',
        section: '手动相册',
        onSelect: () => unawaited(_createCollection()),
      ),
    );

    final routes = <_PaletteEntry>[
      _PaletteEntry(
        label: '全部图片墙',
        meta: '浏览本地图库',
        icon: Icons.grid_view_rounded,
        badge: '⌘',
        section: '导航',
        onSelect: () => unawaited(controller.goWall()),
      ),
      _PaletteEntry(
        label: '标签总览',
        meta: '按标签浏览',
        icon: Icons.sell_outlined,
        badge: '⌘',
        section: '导航',
        onSelect: () => unawaited(controller.goTags()),
      ),
      _PaletteEntry(
        label: '收藏',
        meta: '只看收藏图片',
        icon: Icons.favorite_border_rounded,
        badge: '⌘',
        section: '导航',
        onSelect: () => unawaited(controller.goFavs()),
      ),
      _PaletteEntry(
        label: '分级',
        meta: 'G / S / Q / E',
        icon: Icons.shield_outlined,
        badge: '⌘',
        section: '导航',
        onSelect: () => unawaited(controller.goRatings()),
      ),
      _PaletteEntry(
        label: '分组',
        meta: '按作品与合集浏览',
        icon: Icons.folder_copy_outlined,
        badge: '⌘',
        section: '导航',
        onSelect: () => unawaited(controller.goGroups()),
      ),
    ];
    for (final route in routes) {
      if (term.isEmpty || _matches(route, term)) entries.add(route);
    }

    if (term.isNotEmpty) {
      final matchedItems = controller.items
          .where((item) {
            final title = item.title.toLowerCase();
            final path = item.path.toLowerCase();
            final tags = item.tags.any(
              (tag) =>
                  tag.name.toLowerCase().contains(term) ||
                  _displayTag(tag.name).toLowerCase().contains(term),
            );
            return title.contains(term) || path.contains(term) || tags;
          })
          .take(6);
      for (final item in matchedItems) {
        entries.add(
          _PaletteEntry(
            label: item.title.trim().isEmpty
                ? _fileName(item.path)
                : item.title,
            meta: '${item.width} × ${item.height}',
            icon: Icons.image_outlined,
            badge: '▧',
            section: '匹配图片',
            item: item,
            onSelect: () => controller.openDetailItem(item),
          ),
        );
      }
    }

    final facets = controller.summary?.tagFacets ?? const <TagFacetDto>[];
    var tagLimit = term.isEmpty ? 5 : 8;
    for (final facet in facets) {
      if (term.isNotEmpty &&
          !facet.name.toLowerCase().contains(term) &&
          !_displayTag(facet.name).toLowerCase().contains(term)) {
        continue;
      }
      if (tagLimit-- <= 0) break;
      entries.add(
        _PaletteEntry(
          label: _displayTag(facet.name),
          meta: '${_categoryLabel(facet.category)} · ${facet.count} 张',
          icon: Icons.tag,
          badge: '#',
          section: '标签',
          onSelect: () => unawaited(controller.goTag(facet.name)),
        ),
      );
    }

    for (final mode in SortMode.values) {
      final entry = _PaletteEntry(
        label: '排序：${mode.label}',
        meta: controller.sortMode == mode ? '当前排序' : '切换排序方式',
        icon: Icons.sort_rounded,
        badge: '⇅',
        section: '排序',
        onSelect: () => unawaited(controller.setSort(mode)),
      );
      if (term.isEmpty || _matches(entry, term)) entries.add(entry);
    }

    final actions = <_PaletteEntry>[
      _PaletteEntry(
        label: controller.organizeMode ? '退出批量整理模式 (Esc)' : '进入批量整理模式 (Ctrl+B)',
        meta: '在独立工作区中多选、打标与整理相册',
        icon: Icons.checklist_rounded,
        badge: 'B',
        section: '快捷操作',
        onSelect: controller.toggleOrganizeMode,
      ),
      _PaletteEntry(
        label: '去重中心 (Ctrl+Shift+D)',
        meta: '精确重复、相似图片、保留项与批量回收站',
        icon: Icons.filter_none_rounded,
        badge: 'D',
        section: '快捷操作',
        onSelect: controller.openDedup,
      ),
      _PaletteEntry(
        label: 'AI 打标与盒子后台 (Ctrl+Shift+A)',
        meta: '本地 WD14 队列、候选审核与 ingest 盒子连接',
        icon: Icons.auto_awesome_outlined,
        badge: 'A',
        section: '快捷操作',
        onSelect: controller.openTagging,
      ),
      _PaletteEntry(
        label: '标签词表管理 (Ctrl+Shift+T)',
        meta: '全量标签、屏蔽、重命名与合并',
        icon: Icons.sell_outlined,
        badge: 'T',
        section: '快捷操作',
        onSelect: controller.openTagVocab,
      ),
      _PaletteEntry(
        label: '冷导入灯箱',
        meta: '查看导入进度、吞吐与最近入库图片',
        icon: Icons.move_to_inbox_outlined,
        badge: '⇣',
        section: '快捷操作',
        onSelect: controller.openImportLab,
      ),
      _PaletteEntry(
        label: '打开设置与图库管理（Ctrl+,）',
        meta: '来源、扫描过滤、规则、备份与诊断',
        icon: Icons.settings_outlined,
        badge: '⚙',
        section: '快捷操作',
        onSelect: () => controller.openSettings(),
      ),
      _PaletteEntry(
        label: '筛选：未打标',
        meta: '只看尚未生成标签的图片',
        icon: Icons.label_off_outlined,
        badge: '⌕',
        section: '快捷操作',
        onSelect: () => unawaited(controller.setFilterKind('untagged')),
      ),
      _PaletteEntry(
        label: '筛选：失败',
        meta: '只看打标失败的图片',
        icon: Icons.error_outline_rounded,
        badge: '⌕',
        section: '快捷操作',
        onSelect: () => unawaited(controller.setFilterKind('failed')),
      ),
      _PaletteEntry(
        label: '筛选：损坏',
        meta: '只看检测到损坏的图片',
        icon: Icons.broken_image_outlined,
        badge: '⌕',
        section: '快捷操作',
        onSelect: () => unawaited(controller.setFilterKind('damaged')),
      ),
      _PaletteEntry(
        label: '打开系统回收站',
        meta: '在 Windows 资源管理器中恢复误删图片',
        icon: Icons.delete_outline_rounded,
        badge: '♻',
        section: '快捷操作',
        onSelect: () => unawaited(controller.openRecycleBin()),
      ),
      _PaletteEntry(
        label: '添加图库目录',
        meta: '选择一个本地文件夹',
        icon: Icons.create_new_folder_outlined,
        badge: '+',
        section: '操作',
        onSelect: () => unawaited(_pickRoots()),
      ),
      _PaletteEntry(
        label: '重新扫描',
        meta: '检查新增与修改的图片',
        icon: Icons.sync_rounded,
        badge: '↻',
        section: '操作',
        onSelect: () => unawaited(controller.triggerScan()),
      ),
      _PaletteEntry(
        label: '重载规则',
        meta: '重新读取标签与分级规则',
        icon: Icons.rule_folder_outlined,
        badge: '⌘',
        section: '操作',
        onSelect: () => unawaited(controller.reloadRules()),
      ),
      _PaletteEntry(
        label: '撤销上一步',
        meta: controller.undoLabel ?? '回退最近一次整理操作',
        icon: Icons.undo_rounded,
        badge: '⌫',
        section: '操作',
        onSelect: () => unawaited(controller.undo()),
      ),
      _PaletteEntry(
        label: '重置缩放',
        meta: '图片墙回到 100%',
        icon: Icons.fit_screen_outlined,
        badge: '0',
        section: '操作',
        onSelect: () => widget.onZoomReset?.call(),
      ),
      _PaletteEntry(
        label: '随机跳转',
        meta: '换一组随机种子',
        icon: Icons.casino_outlined,
        badge: 'R',
        section: '操作',
        onSelect:
            widget.onJumpRandom ?? () => unawaited(controller.rerollRandom()),
      ),
      _PaletteEntry(
        label: controller.mono ? '切换彩色预览' : '切换单色预览',
        meta: '单色预览（N）',
        icon: Icons.contrast_rounded,
        badge: 'N',
        section: '快捷操作',
        onSelect: controller.toggleMono,
      ),
      _PaletteEntry(
        label: '清除全部筛选',
        meta: '搜索、排序、筛选与来源全部重置',
        icon: Icons.filter_alt_off_outlined,
        badge: '×',
        section: '快捷操作',
        onSelect: () => unawaited(controller.clearFiltersAndSort()),
      ),
    ];
    for (final action in actions) {
      if (term.isEmpty || _matches(action, term)) entries.add(action);
    }
    return entries;
  }

  bool _matches(_PaletteEntry entry, String term) {
    return entry.label.toLowerCase().contains(term) ||
        (entry.meta?.toLowerCase().contains(term) ?? false);
  }

  List<Widget> _buildRows(List<_PaletteEntry> entries) {
    final rows = <Widget>[];
    var entryIndex = 0;
    String? section;
    for (final entry in entries) {
      if (entry.section != section) {
        section = entry.section;
        rows.add(_PaletteSectionHeader(label: entry.section));
      }
      final index = entryIndex++;
      final rowKey = _rowKeys.putIfAbsent(index, GlobalKey.new);
      rows.add(
        KeyedSubtree(
          key: rowKey,
          child: _EntryRow(
          key: entry.item == null
              ? null
              : ValueKey<String>('palette-image-${entry.item!.id}'),
          entry: entry,
          active: index == _cursor,
          onTap: () => _execute(entry),
          onHover: () => _moveCursor(index),
          ),
        ),
      );
    }
    return rows;
  }

  @override
  Widget build(BuildContext context) {
    final controller = widget.controller;
    if (!controller.paletteOpen) return const SizedBox.shrink();
    final entries = _buildEntries();
    if (_cursor >= entries.length) _cursor = 0;
    final term = _textController.text.trim();

    return Stack(
      children: [
        Positioned.fill(
          child: GestureDetector(
            onTap: controller.closePalette,
            child: Container(color: Colors.black.withValues(alpha: 0.52)),
          ),
        ),
        Center(
          child: Padding(
            padding: const EdgeInsets.all(24),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 640, maxHeight: 580),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(18),
                child: BackdropFilter(
                  filter: ImageFilter.blur(sigmaX: 26, sigmaY: 26),
                  child: Container(
                    decoration: BoxDecoration(
                      color: _surface,
                      borderRadius: BorderRadius.circular(18),
                      border: Border.all(color: _border),
                      boxShadow: const [
                        BoxShadow(
                          color: Color(0x99000000),
                          blurRadius: 42,
                          offset: Offset(0, 18),
                        ),
                      ],
                    ),
                    child: Material(
                      color: Colors.transparent,
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Padding(
                            padding: const EdgeInsets.fromLTRB(18, 14, 14, 8),
                            child: Row(
                              children: [
                                const Icon(
                                  Icons.search,
                                  size: 19,
                                  color: _muted,
                                ),
                                const SizedBox(width: 10),
                                Expanded(
                                  child: TextField(
                                    controller: _textController,
                                    focusNode: _focusNode,
                                    autofocus: true,
                                    style: const TextStyle(
                                      color: _text,
                                      fontSize: 15,
                                      height: 1.25,
                                    ),
                                    cursorColor: _accent,
                                    decoration: const InputDecoration(
                                      isDense: true,
                                      border: InputBorder.none,
                                      hintText: '搜索名称、标签、分组，或输入命令…',
                                      hintStyle: TextStyle(
                                        color: Color(0xFF6F6F7C),
                                        fontSize: 14,
                                      ),
                                    ),
                                    onChanged: (_) =>
                                        setState(() => _cursor = 0),
                                    onSubmitted: (_) => _submitSearch(),
                                  ),
                                ),
                                if (term.isNotEmpty)
                                  InkWell(
                                    onTap: () => setState(() {
                                      _textController.clear();
                                      _cursor = 0;
                                    }),
                                    borderRadius: BorderRadius.circular(6),
                                    child: const Padding(
                                      padding: EdgeInsets.symmetric(
                                        horizontal: 7,
                                        vertical: 4,
                                      ),
                                      child: Text(
                                        '清空',
                                        style: TextStyle(
                                          color: _muted,
                                          fontSize: 11,
                                        ),
                                      ),
                                    ),
                                  ),
                                const SizedBox(width: 6),
                                _KeyCap('ESC'),
                              ],
                            ),
                          ),
                          const Divider(height: 1, color: _border),
                          Flexible(
                            child: entries.isEmpty
                                ? const Padding(
                                    padding: EdgeInsets.symmetric(
                                      horizontal: 20,
                                      vertical: 26,
                                    ),
                                    child: Text(
                                      '没有匹配的命令或标签，按 Enter 搜索整个图库。',
                                      style: TextStyle(
                                        color: _muted,
                                        fontSize: 12,
                                      ),
                                    ),
                                  )
                                : ListView(
                                    controller: _scroll,
                                    shrinkWrap: true,
                                    padding: const EdgeInsets.symmetric(
                                      vertical: 6,
                                    ),
                                    children: <Widget>[
                                      ..._buildChips(term),
                                      ..._buildRows(entries),
                                    ],
                                  ),
                          ),
                          const Divider(height: 1, color: _border),
                          Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 16,
                              vertical: 9,
                            ),
                            child: Row(
                              children: [
                                Expanded(
                                  child: Text(
                                    term.isEmpty
                                        ? '共 ${controller.summary?.totalItems ?? controller.totalItems} 张 · ↑↓ 选择 · Enter 执行'
                                        : '在 ${controller.totalItems} 张结果中搜索 · Enter 应用',
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: const TextStyle(
                                      color: _muted,
                                      fontSize: 10.5,
                                    ),
                                  ),
                                ),
                                if (term.isNotEmpty)
                                  InkWell(
                                    onTap: _submitSearch,
                                    borderRadius: BorderRadius.circular(7),
                                    child: Container(
                                      padding: const EdgeInsets.symmetric(
                                        horizontal: 10,
                                        vertical: 5,
                                      ),
                                      decoration: BoxDecoration(
                                        color: _accent.withValues(alpha: 0.16),
                                        borderRadius: BorderRadius.circular(7),
                                      ),
                                      child: const Text(
                                        '在画布查看 ↵',
                                        style: TextStyle(
                                          color: _accent,
                                          fontSize: 10.5,
                                          fontWeight: FontWeight.w600,
                                        ),
                                      ),
                                    ),
                                  ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class _PaletteEntry {
  const _PaletteEntry({
    required this.label,
    required this.icon,
    required this.onSelect,
    this.section = '操作',
    this.meta,
    this.badge,
    this.item,
  });

  final String label;
  final String? meta;
  final IconData icon;
  final String? badge;
  final String section;
  final WallItemDto? item;
  final VoidCallback onSelect;
}

class _PaletteSectionHeader extends StatelessWidget {
  const _PaletteSectionHeader({required this.label, this.trailing});

  final String label;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(18, 9, 18, 4),
      child: Row(
        children: <Widget>[
          Text(
            label.toUpperCase(),
            style: const TextStyle(
              color: Color(0xFF747480),
              fontSize: 9,
              fontWeight: FontWeight.w700,
              letterSpacing: 1.25,
            ),
          ),
          const SizedBox(width: 8),
          const Expanded(child: Divider(height: 1, color: _border)),
          if (trailing != null) ...<Widget>[
            const SizedBox(width: 8),
            trailing!,
          ],
        ],
      ),
    );
  }
}

class _InlineLink extends StatelessWidget {
  const _InlineLink({required this.label, required this.onTap});

  final String label;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(5),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 2),
        child: Text(
          label,
          style: const TextStyle(color: _muted, fontSize: 9.5),
        ),
      ),
    );
  }
}

class _PaletteChip extends StatelessWidget {
  const _PaletteChip({
    required this.label,
    required this.icon,
    required this.onTap,
  });

  final String label;
  final IconData icon;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(999),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
        decoration: BoxDecoration(
          color: _surfaceHigh,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(color: _border),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Icon(icon, size: 11, color: _muted),
            const SizedBox(width: 5),
            Text(label, style: const TextStyle(color: _text, fontSize: 10)),
          ],
        ),
      ),
    );
  }
}

class _EntryRow extends StatelessWidget {
  const _EntryRow({
    super.key,
    required this.entry,
    required this.active,
    required this.onTap,
    required this.onHover,
  });

  final _PaletteEntry entry;
  final bool active;
  final VoidCallback onTap;
  final VoidCallback onHover;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      onEnter: (_) => onHover(),
      child: InkWell(
        onTap: onTap,
        child: Container(
          margin: const EdgeInsets.symmetric(horizontal: 8, vertical: 1),
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
          decoration: BoxDecoration(
            color: active
                ? _accent.withValues(alpha: 0.12)
                : Colors.transparent,
            borderRadius: BorderRadius.circular(8),
          ),
          child: Row(
            children: [
              if (entry.item != null)
                _PaletteThumb(item: entry.item!)
              else
                Container(
                  width: 28,
                  height: 28,
                  decoration: BoxDecoration(
                    color: active
                        ? _accent.withValues(alpha: 0.2)
                        : _surfaceHigh,
                    borderRadius: BorderRadius.circular(7),
                  ),
                  alignment: Alignment.center,
                  child: entry.badge != null
                      ? Text(
                          entry.badge!,
                          style: TextStyle(
                            color: active ? _accent : _muted,
                            fontSize: 12,
                            fontWeight: FontWeight.w600,
                          ),
                        )
                      : Icon(
                          entry.icon,
                          size: 15,
                          color: active ? _accent : _muted,
                        ),
                ),
              const SizedBox(width: 10),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      entry.label,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        color: _text,
                        fontSize: 12.5,
                        fontWeight: active ? FontWeight.w600 : FontWeight.w400,
                      ),
                    ),
                    if (entry.meta != null) ...[
                      const SizedBox(height: 2),
                      Text(
                        entry.meta!,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(color: _muted, fontSize: 10),
                      ),
                    ],
                  ],
                ),
              ),
              if (active)
                const Icon(Icons.keyboard_return, size: 13, color: _muted),
            ],
          ),
        ),
      ),
    );
  }
}

class _KeyCap extends StatelessWidget {
  const _KeyCap(this.label);

  final String label;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 3),
      decoration: BoxDecoration(
        color: _surfaceHigh,
        borderRadius: BorderRadius.circular(5),
        border: Border.all(color: _border),
      ),
      child: Text(
        label,
        style: const TextStyle(color: _muted, fontSize: 9, letterSpacing: 0.5),
      ),
    );
  }
}

class _PaletteThumb extends StatelessWidget {
  const _PaletteThumb({required this.item});

  final WallItemDto item;

  @override
  Widget build(BuildContext context) {
    final path = firstExistingImagePath(<String?>[
      item.thumb256,
      item.thumb512,
      item.path,
    ]);
    return ClipRRect(
      borderRadius: BorderRadius.circular(7),
      child: SizedBox(
        width: 32,
        height: 32,
        child: path.isEmpty
            ? const ColoredBox(
                color: _surfaceHigh,
                child: Icon(Icons.image_outlined, size: 15, color: _muted),
              )
            : Image.file(
                File(path),
                fit: BoxFit.cover,
                gaplessPlayback: true,
                filterQuality: FilterQuality.medium,
                errorBuilder: (context, error, stackTrace) => const ColoredBox(
                  color: _surfaceHigh,
                  child: Icon(Icons.image_outlined, size: 15, color: _muted),
                ),
              ),
      ),
    );
  }
}

String _displayTag(String name) =>
    name.replaceAll(RegExp(r'_+'), ' ').replaceAll(RegExp(r'\s+'), ' ').trim();

String _fileName(String path) {
  final parts = path.split(RegExp(r'[\\/]')).where((part) => part.isNotEmpty);
  return parts.isEmpty ? path : parts.last;
}

String _categoryLabel(String category) {
  const labels = <String, String>{
    'general': '通用',
    'character': '角色',
    'copyright': '作品',
    'artist': '画师',
    'manual': '手动',
    'style': '风格',
    'meta': '元信息',
    'rating': '分级',
  };
  return labels[category] ?? (category.isEmpty ? '标签' : category);
}
