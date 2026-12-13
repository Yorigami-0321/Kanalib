import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';
import 'web_parity_format.dart';

const Color _canvas = Color(0xFF070707);
const Color _surface = Color(0xFF0C0C0C);
const Color _elevated = Color(0xFF161616);
const Color _ink = Color(0xFFF7F4EE);
const Color _muted = Color(0xFF8F8F92);
const Color _hairline = Color(0x17F7F4EE);

/// Full-stage vocabulary manager opened with Ctrl+Shift+T.
class TagVocabWorkspace extends StatefulWidget {
  const TagVocabWorkspace({
    super.key,
    required this.controller,
    this.enableWindowChrome = false,
  });

  final AppController controller;
  final bool enableWindowChrome;

  @override
  State<TagVocabWorkspace> createState() => _TagVocabWorkspaceState();
}

class _TagVocabWorkspaceState extends State<TagVocabWorkspace> {
  final TextEditingController _searchController = TextEditingController();

  List<TagVocabularyItemDto> _items = const <TagVocabularyItemDto>[];
  String _filter = 'all';
  String _sort = 'default';
  String _query = '';
  String? _error;
  bool _loading = false;
  bool _busy = false;

  AppController get _controller => widget.controller;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _searchController.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final items = await _controller.backend.listTagVocabulary();
      if (!mounted) return;
      setState(() {
        _items = items;
        _loading = false;
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _loading = false;
        _error = '$error';
      });
    }
  }

  List<TagVocabularyItemDto> get _visibleItems {
    final term = _query.trim().toLowerCase();
    final filtered = _items.where((item) {
      if (_filter == 'unused' && item.count != 0) return false;
      if (_filter == 'low' && item.count > 2) return false;
      if (_filter == 'auto' && item.manualCount != 0) return false;
      if (_filter == 'blocked' && !item.blocked) return false;
      if (term.isNotEmpty &&
          !item.name.toLowerCase().contains(term) &&
          !displayTag(item.name).toLowerCase().contains(term)) {
        return false;
      }
      return true;
    }).toList();
    switch (_sort) {
      case 'name':
        filtered.sort(
          (left, right) =>
              left.name.toLowerCase().compareTo(right.name.toLowerCase()),
        );
        break;
      case 'count':
        filtered.sort((left, right) => right.count.compareTo(left.count));
        break;
      case 'manual':
        filtered.sort(
          (left, right) => right.manualCount.compareTo(left.manualCount),
        );
        break;
    }
    return filtered;
  }

  Future<void> _toggleBlocked(TagVocabularyItemDto item) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await _controller.backend.setTagBlocked(
        name: item.name,
        blocked: !item.blocked,
      );
      unawaited(_controller.pollScanStatus());
      await _load();
      _controller.showToast(item.blocked ? '已取消屏蔽' : '已屏蔽标签');
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('更新屏蔽状态失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _rename(TagVocabularyItemDto item) async {
    if (_busy) return;
    var draft = item.name;
    final result = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        backgroundColor: _elevated,
        title: const Text('重命名标签', style: TextStyle(color: _ink)),
        content: TextFormField(
          key: const ValueKey<String>('vocab-rename-field'),
          initialValue: item.name,
          onChanged: (value) => draft = value,
          autofocus: true,
          style: const TextStyle(color: _ink),
          decoration: const InputDecoration(
            labelText: '新名称',
            labelStyle: TextStyle(color: _muted),
          ),
          onFieldSubmitted: (value) => Navigator.of(context).pop(value),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('取消'),
          ),
          TextButton(
            key: const ValueKey<String>('vocab-rename-confirm'),
            onPressed: () => Navigator.of(context).pop(draft),
            child: const Text('重命名'),
          ),
        ],
      ),
    );
    final next = result?.trim() ?? '';
    if (next.isEmpty || next == item.name) return;
    setState(() => _busy = true);
    try {
      final affected = await _controller.backend.renameTag(
        oldName: item.name,
        newName: next,
      );
      unawaited(_controller.pollScanStatus());
      await _load();
      _controller.showToast('已重命名 ${affected.toInt()} 张');
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('重命名失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _merge(TagVocabularyItemDto item) async {
    if (_busy) return;
    var draft = '';
    final result = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        backgroundColor: _elevated,
        title: Text(
          '合并「${displayTag(item.name)}」到…',
          style: const TextStyle(color: _ink),
        ),
        content: TextFormField(
          key: const ValueKey<String>('vocab-merge-field'),
          onChanged: (value) => draft = value,
          autofocus: true,
          style: const TextStyle(color: _ink),
          decoration: const InputDecoration(
            labelText: '目标标签',
            labelStyle: TextStyle(color: _muted),
          ),
          onFieldSubmitted: (value) => Navigator.of(context).pop(value),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('取消'),
          ),
          TextButton(
            key: const ValueKey<String>('vocab-merge-confirm'),
            onPressed: () => Navigator.of(context).pop(draft),
            child: const Text('合并'),
          ),
        ],
      ),
    );
    final target = result?.trim() ?? '';
    if (target.isEmpty || target == item.name) return;
    if (!mounted) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        backgroundColor: _elevated,
        title: const Text('确认合并标签', style: TextStyle(color: _ink)),
        content: Text(
          '将把「${displayTag(item.name)}」合并到「${displayTag(target)}」，'
          '此操作不可撤销。',
          style: const TextStyle(color: _muted, fontSize: 13, height: 1.5),
        ),
        actions: <Widget>[
          TextButton(
            key: const ValueKey<String>('vocab-merge-cancel'),
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('取消'),
          ),
          TextButton(
            key: const ValueKey<String>('vocab-merge-apply'),
            onPressed: () => Navigator.of(context).pop(true),
            style: TextButton.styleFrom(
              foregroundColor: KanalibColors.favorite,
            ),
            child: const Text('合并'),
          ),
        ],
      ),
    );
    if (!(confirmed ?? false) || !mounted) return;
    setState(() => _busy = true);
    try {
      final affected = await _controller.backend.mergeTags(
        source: item.name,
        target: target,
      );
      unawaited(_controller.pollScanStatus());
      await _load();
      _controller.showToast('已合并 ${affected.toInt()} 张');
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('合并失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _openTagWall(TagVocabularyItemDto item) {
    _controller.closeTagVocab();
    unawaited(_controller.goTag(item.name));
  }

  @override
  Widget build(BuildContext context) {
    final visible = _visibleItems;
    return Container(
      key: const ValueKey<String>('tag-vocab-workspace'),
      color: _canvas,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          _buildTopBar(visible.length),
          if (_error != null)
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 7),
              color: KanalibColors.favorite.withValues(alpha: 0.12),
              child: Text(
                _error!,
                style: const TextStyle(
                  color: KanalibColors.favorite,
                  fontSize: 11.5,
                ),
              ),
            ),
          Expanded(
            child: _loading && _items.isEmpty
                ? const Center(
                    child: SizedBox(
                      width: 20,
                      height: 20,
                      child: CircularProgressIndicator(
                        strokeWidth: 1.8,
                        color: KanalibColors.accent,
                      ),
                    ),
                  )
                : visible.isEmpty
                ? const Center(
                    child: Text(
                      '没有匹配的标签',
                      style: TextStyle(color: _muted, fontSize: 12),
                    ),
                  )
                : ListView.separated(
                    padding: const EdgeInsets.fromLTRB(20, 8, 20, 28),
                    itemCount: visible.length,
                    separatorBuilder: (context, index) =>
                        const Divider(height: 1, color: _hairline),
                    itemBuilder: (context, index) {
                      final item = visible[index];
                      return _VocabRow(
                        key: ValueKey<String>('vocab-row-${item.name}'),
                        item: item,
                        onOpen: () => _openTagWall(item),
                        onBlocked: _busy
                            ? null
                            : () => unawaited(_toggleBlocked(item)),
                        onRename: _busy
                            ? null
                            : () => unawaited(_rename(item)),
                        onMerge: _busy ? null : () => unawaited(_merge(item)),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }

  Widget _buildTopBar(int visibleCount) {
    final right = widget.enableWindowChrome ? 168.0 : 18.0;
    return Container(
      padding: EdgeInsets.fromLTRB(18, 13, right, 10),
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
                Icons.sell_outlined,
                size: 18,
                color: KanalibColors.accent,
              ),
              const SizedBox(width: 8),
              const Text(
                '标签词表管理',
                style: TextStyle(
                  color: _ink,
                  fontSize: 15,
                  fontWeight: FontWeight.w700,
                  letterSpacing: -0.2,
                ),
              ),
              const SizedBox(width: 10),
              Text(
                '${_items.length} 个标签 · 当前显示 $visibleCount',
                style: const TextStyle(color: _muted, fontSize: 11.5),
              ),
              const Spacer(),
              _VocabButton(
                key: const ValueKey<String>('vocab-close'),
                label: '关闭 (Esc)',
                emphasis: true,
                onTap: _controller.closeTagVocab,
              ),
            ],
          ),
          const SizedBox(height: 10),
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Row(
              children: <Widget>[
                for (final entry in const <String, String>{
                  'all': '全部',
                  'unused': '未使用',
                  'low': '低频 ≤2',
                  'auto': '仅自动',
                  'blocked': '已屏蔽',
                }.entries) ...<Widget>[
                  _FilterPill(
                    key: ValueKey<String>('vocab-filter-${entry.key}'),
                    label: entry.value,
                    selected: _filter == entry.key,
                    onTap: () => setState(() => _filter = entry.key),
                  ),
                  const SizedBox(width: 5),
                ],
                const SizedBox(width: 10),
                Container(
                  height: 30,
                  padding: const EdgeInsets.symmetric(horizontal: 9),
                  decoration: BoxDecoration(
                    color: _ink.withValues(alpha: 0.04),
                    borderRadius: BorderRadius.circular(8),
                    border: Border.all(color: _hairline),
                  ),
                  child: DropdownButtonHideUnderline(
                    child: DropdownButton<String>(
                      key: const ValueKey<String>('vocab-sort'),
                      value: _sort,
                      dropdownColor: _elevated,
                      style: const TextStyle(color: _ink, fontSize: 11),
                      icon: const Icon(
                        Icons.unfold_more_rounded,
                        size: 14,
                        color: _muted,
                      ),
                      items: const <DropdownMenuItem<String>>[
                        DropdownMenuItem(value: 'default', child: Text('默认')),
                        DropdownMenuItem(value: 'name', child: Text('名称')),
                        DropdownMenuItem(value: 'count', child: Text('总数')),
                        DropdownMenuItem(value: 'manual', child: Text('手动')),
                      ],
                      onChanged: (value) {
                        if (value != null) setState(() => _sort = value);
                      },
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                SizedBox(
                  width: 210,
                  height: 30,
                  child: TextField(
                    key: const ValueKey<String>('vocab-search'),
                    controller: _searchController,
                    onChanged: (value) => setState(() => _query = value),
                    style: const TextStyle(color: _ink, fontSize: 11.5),
                    cursorColor: _ink,
                    decoration: InputDecoration(
                      isDense: true,
                      hintText: '搜索标签…',
                      hintStyle: const TextStyle(color: _muted, fontSize: 11),
                      prefixIcon: const Icon(
                        Icons.search_rounded,
                        size: 15,
                        color: _muted,
                      ),
                      prefixIconConstraints: const BoxConstraints(minWidth: 30),
                      filled: true,
                      fillColor: _ink.withValues(alpha: 0.05),
                      contentPadding: const EdgeInsets.symmetric(
                        horizontal: 8,
                        vertical: 7,
                      ),
                      border: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(8),
                        borderSide: const BorderSide(color: _hairline),
                      ),
                      enabledBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(8),
                        borderSide: const BorderSide(color: _hairline),
                      ),
                      focusedBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(8),
                        borderSide: BorderSide(
                          color: _ink.withValues(alpha: 0.3),
                        ),
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: 6),
                _VocabButton(label: '刷新', onTap: () => unawaited(_load())),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _VocabRow extends StatelessWidget {
  const _VocabRow({
    super.key,
    required this.item,
    required this.onOpen,
    required this.onBlocked,
    required this.onRename,
    required this.onMerge,
  });

  final TagVocabularyItemDto item;
  final VoidCallback onOpen;
  final VoidCallback? onBlocked;
  final VoidCallback? onRename;
  final VoidCallback? onMerge;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 7),
      child: Row(
        children: <Widget>[
          InkWell(
            key: ValueKey<String>('vocab-name-${item.name}'),
            onTap: onOpen,
            borderRadius: BorderRadius.circular(6),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 3),
              child: Text(
                displayTag(item.name),
                style: TextStyle(
                  color: item.blocked ? _muted : _ink,
                  fontSize: 12.5,
                  fontWeight: FontWeight.w600,
                  decoration: item.blocked
                      ? TextDecoration.lineThrough
                      : TextDecoration.none,
                ),
              ),
            ),
          ),
          const SizedBox(width: 8),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
            decoration: BoxDecoration(
              color: _ink.withValues(alpha: 0.05),
              borderRadius: BorderRadius.circular(999),
            ),
            child: Text(
              item.category.isEmpty ? '未分类' : item.category,
              style: const TextStyle(color: _muted, fontSize: 9.5),
            ),
          ),
          if (item.blocked) ...<Widget>[
            const SizedBox(width: 6),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
              decoration: BoxDecoration(
                color: KanalibColors.favorite.withValues(alpha: 0.12),
                borderRadius: BorderRadius.circular(999),
              ),
              child: const Text(
                '已屏蔽',
                style: TextStyle(
                  color: KanalibColors.favorite,
                  fontSize: 9.5,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ],
          const Spacer(),
          Text(
            '${item.count} 张 · 手动 ${item.manualCount}',
            style: const TextStyle(color: _muted, fontSize: 10.5),
          ),
          const SizedBox(width: 14),
          _VocabButton(
            key: ValueKey<String>(
              item.blocked
                  ? 'vocab-unblock-${item.name}'
                  : 'vocab-block-${item.name}',
            ),
            label: item.blocked ? '取消屏蔽' : '屏蔽',
            danger: !item.blocked,
            onTap: onBlocked,
          ),
          const SizedBox(width: 5),
          _VocabButton(
            key: ValueKey<String>('vocab-rename-${item.name}'),
            label: '重命名',
            onTap: onRename,
          ),
          const SizedBox(width: 5),
          _VocabButton(
            key: ValueKey<String>('vocab-merge-${item.name}'),
            label: '合并到…',
            onTap: onMerge,
          ),
        ],
      ),
    );
  }
}

class _FilterPill extends StatelessWidget {
  const _FilterPill({
    super.key,
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(999),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        decoration: BoxDecoration(
          color: selected ? _ink.withValues(alpha: 0.1) : Colors.transparent,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(
            color: selected ? _ink.withValues(alpha: 0.24) : _hairline,
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: selected ? _ink : _muted,
            fontSize: 10.5,
            fontWeight: FontWeight.w600,
          ),
        ),
      ),
    );
  }
}

class _VocabButton extends StatelessWidget {
  const _VocabButton({
    super.key,
    required this.label,
    required this.onTap,
    this.emphasis = false,
    this.danger = false,
  });

  final String label;
  final VoidCallback? onTap;
  final bool emphasis;
  final bool danger;

  @override
  Widget build(BuildContext context) {
    final color = danger
        ? KanalibColors.favorite
        : (emphasis ? KanalibColors.accent : _ink);
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(7),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
        decoration: BoxDecoration(
          color: (emphasis || danger)
              ? color.withValues(alpha: 0.1)
              : _ink.withValues(alpha: 0.04),
          borderRadius: BorderRadius.circular(7),
          border: Border.all(
            color: (emphasis || danger)
                ? color.withValues(alpha: 0.26)
                : _hairline,
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: onTap == null ? _muted : color,
            fontSize: 10,
            fontWeight: FontWeight.w600,
          ),
        ),
      ),
    );
  }
}
