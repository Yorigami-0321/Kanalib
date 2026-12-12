import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show ImageFilter;

import 'package:material_ui/material_ui.dart';

import '../desktop/native_actions.dart';
import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../wall/image_paths.dart';

const _panel = Color(0xEB141418);
const _surface = Color(0xFF1C1C22);
const _surfaceHigh = Color(0xFF26262E);
const _border = Color(0xFF2B2B34);
const _accent = Color(0xFF8B6CFF);
const _muted = Color(0xFF9797A3);
const _text = Color(0xFFE9E9EF);
const _favorite = Color(0xFFFF6B8A);
const _danger = Color(0xFFFF7A86);

/// Frosted right-side inspector for the active wall item.
class InspectorPanel extends StatefulWidget {
  const InspectorPanel({super.key, required this.controller});

  final AppController controller;

  @override
  State<InspectorPanel> createState() => _InspectorPanelState();
}

class _InspectorPanelState extends State<InspectorPanel> {
  final TextEditingController _tagController = TextEditingController();
  final FocusNode _tagFocus = FocusNode(debugLabel: 'inspector-add-tag');

  @override
  void dispose() {
    _tagController.dispose();
    _tagFocus.dispose();
    super.dispose();
  }

  Future<void> _submitTag(WallItemDto item) async {
    final value = _tagController.text.trim();
    if (value.isEmpty) return;
    await widget.controller.addTag(item, value);
    if (!mounted) return;
    _tagController.clear();
    _tagFocus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: widget.controller,
      builder: (context, _) {
        final item = widget.controller.selectedItem;
        return ClipRect(
          child: BackdropFilter(
            filter: ImageFilter.blur(sigmaX: 18, sigmaY: 18),
            child: Container(
              width: 320,
              decoration: const BoxDecoration(
                color: _panel,
                border: Border(left: BorderSide(color: _border)),
              ),
              child: Material(
                color: Colors.transparent,
                child: item == null
                    ? _EmptyInspector(onClose: widget.controller.closeInspector)
                    : _InspectorBody(
                        controller: widget.controller,
                        item: item,
                        tagController: _tagController,
                        tagFocus: _tagFocus,
                        onSubmitTag: () => _submitTag(item),
                      ),
              ),
            ),
          ),
        );
      },
    );
  }
}

class _EmptyInspector extends StatelessWidget {
  const _EmptyInspector({required this.onClose});

  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(18, 16, 10, 8),
          child: Row(
            children: [
              const Expanded(
                child: Text(
                  '详情',
                  style: TextStyle(
                    color: _text,
                    fontSize: 14,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
              IconButton(
                onPressed: onClose,
                icon: const Icon(Icons.close, size: 16),
                color: _muted,
                tooltip: '关闭信息',
                visualDensity: VisualDensity.compact,
              ),
            ],
          ),
        ),
        const Expanded(
          child: Center(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(Icons.info_outline, size: 30, color: _muted),
                SizedBox(height: 10),
                Text(
                  '选择一张图片查看信息。',
                  style: TextStyle(color: _muted, fontSize: 12),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class _InspectorBody extends StatelessWidget {
  const _InspectorBody({
    required this.controller,
    required this.item,
    required this.tagController,
    required this.tagFocus,
    required this.onSubmitTag,
  });

  final AppController controller;
  final WallItemDto item;
  final TextEditingController tagController;
  final FocusNode tagFocus;
  final VoidCallback onSubmitTag;

  @override
  Widget build(BuildContext context) {
    final thumb = firstExistingImagePath(<String?>[
      item.thumb512,
      item.thumb256,
      item.path,
    ]);
    final exif = _parseExif(item.metadataJson);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _PreviewHeader(
          item: item,
          imagePath: thumb.isEmpty ? null : thumb,
          onClose: controller.closeInspector,
        ),
        Expanded(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 14, 16, 22),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _QuickActions(controller: controller, item: item),
                const SizedBox(height: 16),
                _StarBar(controller: controller, item: item),
                const SizedBox(height: 18),
                const _SectionTitle('基本信息'),
                const SizedBox(height: 8),
                _MetaRow(label: '分辨率', value: '${item.width} × ${item.height}'),
                _MetaRow(label: '文件大小', value: _formatBytes(item.bytes)),
                _MetaRow(label: '修改时间', value: _formatDate(item.mtime)),
                _MetaRow(label: '拍摄时间', value: _formatDate(item.capturedAt)),
                _MetaRow(
                  label: '分级',
                  value: _ratingLabel(item.rating),
                  onTap: item.rating.isEmpty
                      ? null
                      : () => controller.goRating(item.rating),
                ),
                _MetaRow(
                  label: '分组',
                  value: _displayGroup(item.group),
                  onTap: item.group.isEmpty
                      ? null
                      : () => controller.goGroup(item.group),
                ),
                _MetaRow(label: '路径', value: item.path, selectable: true),
                if (exif.isNotEmpty) ...[
                  const SizedBox(height: 18),
                  const _SectionTitle('EXIF 摘要'),
                  const SizedBox(height: 8),
                  Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 10,
                      vertical: 8,
                    ),
                    decoration: BoxDecoration(
                      color: _surface,
                      borderRadius: BorderRadius.circular(9),
                      border: Border.all(color: _border),
                    ),
                    child: Column(
                      children: [
                        for (final entry in exif.entries)
                          _ExifRow(label: entry.key, value: entry.value),
                      ],
                    ),
                  ),
                ],
                const SizedBox(height: 18),
                _GroupedTagsSection(controller: controller, item: item),
                const SizedBox(height: 8),
                TextField(
                  controller: tagController,
                  focusNode: tagFocus,
                  onSubmitted: (_) => onSubmitTag(),
                  textInputAction: TextInputAction.done,
                  style: const TextStyle(color: _text, fontSize: 11.5),
                  cursorColor: _accent,
                  decoration: InputDecoration(
                    isDense: true,
                    hintText: '+ 添加标签',
                    hintStyle: const TextStyle(color: _muted, fontSize: 11.5),
                    prefixIcon: const Icon(Icons.add, size: 14, color: _muted),
                    prefixIconConstraints: const BoxConstraints(minWidth: 30),
                    filled: true,
                    fillColor: _surface,
                    contentPadding: const EdgeInsets.symmetric(vertical: 9),
                    border: OutlineInputBorder(
                      borderRadius: BorderRadius.circular(8),
                      borderSide: const BorderSide(color: _border),
                    ),
                    enabledBorder: OutlineInputBorder(
                      borderRadius: BorderRadius.circular(8),
                      borderSide: const BorderSide(color: _border),
                    ),
                    focusedBorder: OutlineInputBorder(
                      borderRadius: BorderRadius.circular(8),
                      borderSide: BorderSide(
                        color: _accent.withValues(alpha: 0.7),
                      ),
                    ),
                  ),
                ),
                const SizedBox(height: 20),
                _RelatedSection(controller: controller, item: item),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class _PreviewHeader extends StatelessWidget {
  const _PreviewHeader({
    required this.item,
    required this.imagePath,
    required this.onClose,
  });

  final WallItemDto item;
  final String? imagePath;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final fileName = _fileName(item.path);
    return SizedBox(
      height: 176,
      child: Stack(
        fit: StackFit.expand,
        children: [
          ColoredBox(color: _surfaceHigh),
          if (imagePath != null && imagePath!.isNotEmpty)
            DraggableImageWrapper(
              item: item,
              child: Image(
                image: ResizeImage(FileImage(File(imagePath!)), width: 640),
                fit: BoxFit.cover,
                gaplessPlayback: true,
                errorBuilder: (context, error, stackTrace) =>
                    const _PreviewFallback(),
              ),
            )
          else
            const _PreviewFallback(),
          const DecoratedBox(
            decoration: BoxDecoration(
              gradient: LinearGradient(
                begin: Alignment.topCenter,
                end: Alignment.bottomCenter,
                colors: [Color(0x33000000), Color(0xF20A0A0D)],
                stops: [0.3, 1],
              ),
            ),
          ),
          Positioned(
            top: 8,
            right: 8,
            child: InkWell(
              onTap: onClose,
              borderRadius: BorderRadius.circular(999),
              child: Container(
                width: 28,
                height: 28,
                decoration: const BoxDecoration(
                  color: Color(0xB3141418),
                  shape: BoxShape.circle,
                ),
                child: const Icon(Icons.close, size: 15, color: _text),
              ),
            ),
          ),
          if (item.favorite)
            const Positioned(
              top: 12,
              left: 12,
              child: Icon(Icons.favorite_rounded, size: 17, color: _favorite),
            ),
          Positioned(
            left: 14,
            right: 14,
            bottom: 12,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                const Text(
                  '详情',
                  style: TextStyle(
                    color: Color(0xFF9E9EAC),
                    fontSize: 9.5,
                    fontWeight: FontWeight.w600,
                    letterSpacing: 1.0,
                  ),
                ),
                const SizedBox(height: 3),
                Text(
                  _displayTitle(item),
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: Colors.white,
                    fontSize: 15,
                    fontWeight: FontWeight.w600,
                    height: 1.25,
                  ),
                ),
                const SizedBox(height: 3),
                Text(
                  fileName,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: Color(0xFFAAAAb8),
                    fontSize: 9.5,
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _PreviewFallback extends StatelessWidget {
  const _PreviewFallback();

  @override
  Widget build(BuildContext context) {
    return const DecoratedBox(
      decoration: BoxDecoration(
        gradient: LinearGradient(
          colors: [Color(0xFF26262E), Color(0xFF16161A)],
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
        ),
      ),
      child: Center(
        child: Icon(Icons.broken_image_outlined, size: 28, color: _muted),
      ),
    );
  }
}

class _QuickActions extends StatelessWidget {
  const _QuickActions({required this.controller, required this.item});

  final AppController controller;
  final WallItemDto item;

  Future<void> _copyImage() async {
    final copied = await copyImageToClipboard(item);
    controller.showToast(copied ? '已复制图片' : '复制图片失败');
  }

  Future<void> _copyPath() async {
    await copyPathToClipboard(item.path);
    controller.showToast('已复制路径');
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        Row(
          children: [
            Expanded(
              child: _QuickAction(
                icon: item.favorite
                    ? Icons.favorite_rounded
                    : Icons.favorite_border_rounded,
                label: item.favorite ? '取消收藏' : '收藏',
                color: item.favorite ? _favorite : _muted,
                onTap: () => controller.toggleFavorite(item),
              ),
            ),
            const SizedBox(width: 5),
            Expanded(
              child: _QuickAction(
                icon: Icons.open_in_new,
                label: '打开原图',
                onTap: () => controller.openExternally(item),
              ),
            ),
            const SizedBox(width: 5),
            Expanded(
              child: _QuickAction(
                icon: Icons.folder_open_outlined,
                label: '定位',
                onTap: () => controller.revealInExplorer(item),
              ),
            ),
            const SizedBox(width: 5),
            Expanded(
              child: _QuickAction(
                icon: Icons.delete_outline,
                label: '回收站',
                color: _danger,
                onTap: () => controller.trashItems([item]),
              ),
            ),
          ],
        ),
        const SizedBox(height: 5),
        Row(
          children: [
            Expanded(
              child: _QuickAction(
                icon: Icons.copy_all_outlined,
                label: '复制图片',
                onTap: () => unawaited(_copyImage()),
              ),
            ),
            const SizedBox(width: 5),
            Expanded(
              child: _QuickAction(
                icon: Icons.link_rounded,
                label: '复制路径',
                onTap: () => unawaited(_copyPath()),
              ),
            ),
          ],
        ),
      ],
    );
  }
}

class _QuickAction extends StatelessWidget {
  const _QuickAction({
    required this.icon,
    required this.label,
    required this.onTap,
    this.color = _muted,
  });

  final IconData icon;
  final String label;
  final VoidCallback onTap;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(8),
      child: Container(
        padding: const EdgeInsets.symmetric(vertical: 8),
        decoration: BoxDecoration(
          color: _surface,
          borderRadius: BorderRadius.circular(8),
          border: Border.all(color: _border),
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 16, color: color),
            const SizedBox(height: 4),
            Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: color, fontSize: 9),
            ),
          ],
        ),
      ),
    );
  }
}

class _StarBar extends StatelessWidget {
  const _StarBar({required this.controller, required this.item});

  final AppController controller;
  final WallItemDto item;

  @override
  Widget build(BuildContext context) {
    return Row(
      children: [
        const Text('星级', style: TextStyle(color: _muted, fontSize: 10.5)),
        const SizedBox(width: 8),
        for (var index = 1; index <= 5; index++)
          InkWell(
            onTap: () => controller.setStar(item, index),
            borderRadius: BorderRadius.circular(999),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 2.5, vertical: 2),
              child: Icon(
                index <= item.star
                    ? Icons.star_rounded
                    : Icons.star_border_rounded,
                size: 22,
                color: index <= item.star ? const Color(0xFFF7C948) : _muted,
              ),
            ),
          ),
        const Spacer(),
        if (item.star > 0)
          InkWell(
            onTap: () => controller.setStar(item, 0),
            borderRadius: BorderRadius.circular(6),
            child: const Padding(
              padding: EdgeInsets.symmetric(horizontal: 5, vertical: 3),
              child: Text('清除', style: TextStyle(color: _muted, fontSize: 9.5)),
            ),
          ),
      ],
    );
  }
}

class _MetaRow extends StatelessWidget {
  const _MetaRow({
    required this.label,
    required this.value,
    this.onTap,
    this.selectable = false,
  });

  final String label;
  final String value;
  final VoidCallback? onTap;
  final bool selectable;

  @override
  Widget build(BuildContext context) {
    final child = selectable
        ? SelectableText(
            value,
            maxLines: 2,
            style: const TextStyle(
              color: Color(0xFFC8C8D4),
              fontSize: 10.5,
              height: 1.4,
            ),
          )
        : Text(
            value,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              color: onTap == null ? const Color(0xFFC8C8D4) : _accent,
              fontSize: 10.5,
              height: 1.4,
            ),
          );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 66,
            child: Text(
              label,
              style: const TextStyle(color: _muted, fontSize: 10.5),
            ),
          ),
          Expanded(
            child: onTap == null ? child : InkWell(onTap: onTap, child: child),
          ),
        ],
      ),
    );
  }
}

class _ExifRow extends StatelessWidget {
  const _ExifRow({required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 3),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 78,
            child: Text(
              label,
              style: const TextStyle(color: _muted, fontSize: 10),
            ),
          ),
          Expanded(
            child: Text(
              value,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(color: Color(0xFFC8C8D4), fontSize: 10),
            ),
          ),
        ],
      ),
    );
  }
}

const _inspectorTagOrder = <String>[
  'character',
  'copyright',
  'artist',
  'general',
  'manual',
  'meta',
];

const _inspectorTagLabels = <String, String>{
  'character': '角色',
  'copyright': '作品',
  'artist': '画师',
  'general': '通用',
  'manual': '手动',
  'meta': '元信息',
};

class _InspectorTagBucket {
  const _InspectorTagBucket(this.key, this.tags);

  final String key;
  final List<TagItemDto> tags;

  String get label => _inspectorTagLabels[key] ?? key;
}

List<_InspectorTagBucket> _bucketInspectorTags(List<TagItemDto> tags) {
  final grouped = <String, List<TagItemDto>>{};
  for (final tag in tags) {
    final raw = tag.category.toLowerCase();
    if (raw == 'rating') continue;
    final key = tag.manual
        ? 'manual'
        : switch (raw) {
            'character' || 'copyright' || 'artist' || 'general' => raw,
            'manual' => 'manual',
            'meta' || 'style' || '' => raw.isEmpty ? 'general' : 'meta',
            _ => 'meta',
          };
    grouped.putIfAbsent(key, () => <TagItemDto>[]).add(tag);
  }
  final buckets = <_InspectorTagBucket>[];
  for (final key in _inspectorTagOrder) {
    final entries = grouped.remove(key);
    if (entries == null || entries.isEmpty) continue;
    entries.sort((left, right) {
      final byScore = right.score.compareTo(left.score);
      return byScore != 0 ? byScore : left.name.compareTo(right.name);
    });
    buckets.add(_InspectorTagBucket(key, entries));
  }
  if (grouped.isNotEmpty) {
    for (final entry in grouped.entries) {
      entry.value.sort((left, right) => left.name.compareTo(right.name));
      buckets.add(_InspectorTagBucket(entry.key, entry.value));
    }
  }
  return buckets;
}

class _GroupedTagsSection extends StatefulWidget {
  const _GroupedTagsSection({required this.controller, required this.item});

  final AppController controller;
  final WallItemDto item;

  @override
  State<_GroupedTagsSection> createState() => _GroupedTagsSectionState();
}

class _GroupedTagsSectionState extends State<_GroupedTagsSection> {
  bool _expanded = false;

  @override
  void didUpdateWidget(covariant _GroupedTagsSection oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.item.path != widget.item.path) _expanded = false;
  }

  @override
  Widget build(BuildContext context) {
    final buckets = _bucketInspectorTags(widget.item.tags);
    final total = buckets.fold<int>(
      0,
      (sum, bucket) => sum + bucket.tags.length,
    );
    final hidden = buckets.any((bucket) => bucket.tags.length > 6);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Row(
          children: <Widget>[
            const Expanded(child: _SectionTitle('标签')),
            Text(
              '$total 个',
              style: const TextStyle(color: _muted, fontSize: 10),
            ),
          ],
        ),
        const SizedBox(height: 8),
        if (buckets.isEmpty)
          const Text('这张图还没有标签。', style: TextStyle(color: _muted, fontSize: 11))
        else ...<Widget>[
          for (final bucket in buckets)
            _TagGroup(
              key: ValueKey<String>('inspector-tag-group-${bucket.key}'),
              label: bucket.label,
              tags: _expanded
                  ? bucket.tags
                  : bucket.tags.take(6).toList(growable: false),
              hidden: _expanded
                  ? 0
                  : (bucket.tags.length - 6).clamp(0, 9999).toInt(),
              groupKey: bucket.key,
              onShowMore: () => setState(() => _expanded = true),
              onOpen: widget.controller.goTag,
              onDelete: (tag) =>
                  widget.controller.removeTag(widget.item, tag.name),
            ),
          if (_expanded || hidden)
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                key: const ValueKey<String>('inspector-tag-toggle'),
                onPressed: () => setState(() => _expanded = !_expanded),
                style: TextButton.styleFrom(
                  foregroundColor: _accent,
                  padding: const EdgeInsets.symmetric(horizontal: 4),
                  minimumSize: const Size(0, 28),
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  textStyle: const TextStyle(
                    fontSize: 10.5,
                    fontWeight: FontWeight.w600,
                  ),
                ),
                child: Text(_expanded ? '收起标签' : '展开全部 $total 个标签'),
              ),
            ),
        ],
      ],
    );
  }
}

class _RelatedCandidate {
  const _RelatedCandidate(this.item, this.score, this.sharedTags);

  final WallItemDto item;
  final double score;
  final int sharedTags;
}

Set<String> _contentTagNames(WallItemDto item) {
  const excluded = <String>{'rating', 'meta', 'style'};
  return <String>{
    for (final tag in item.tags)
      if (!excluded.contains(tag.category.toLowerCase())) tag.name,
  };
}

int? _parsePhash(String? value) {
  final text = value?.trim() ?? '';
  if (!RegExp(r'^[0-9a-fA-F]{16}$').hasMatch(text)) return null;
  return int.tryParse(text, radix: 16);
}

int _hammingDistance(int left, int right) {
  var value = left ^ right;
  var distance = 0;
  while (value != 0) {
    distance += value & 1;
    value >>= 1;
  }
  return distance;
}

List<WallItemDto> _relatedItems(List<WallItemDto> items, WallItemDto current) {
  final currentTags = _contentTagNames(current);
  final currentHash = _parsePhash(current.phash);
  final ranked = <_RelatedCandidate>[];
  for (final candidate in items) {
    if (candidate.path == current.path) continue;
    final candidateTags = _contentTagNames(candidate);
    final shared = candidateTags.intersection(currentTags).length;
    final candidateHash = _parsePhash(candidate.phash);
    final phashBoost = currentHash != null && candidateHash != null
        ? (64 - _hammingDistance(currentHash, candidateHash)) / 64 * 2
        : 0.0;
    ranked.add(_RelatedCandidate(candidate, shared * 10 + phashBoost, shared));
  }
  ranked.sort((left, right) {
    final byScore = right.score.compareTo(left.score);
    if (byScore != 0) return byScore;
    final byShared = right.sharedTags.compareTo(left.sharedTags);
    if (byShared != 0) return byShared;
    return left.item.path.compareTo(right.item.path);
  });
  return ranked.take(6).map((entry) => entry.item).toList(growable: false);
}

class _RelatedSection extends StatelessWidget {
  const _RelatedSection({required this.controller, required this.item});

  final AppController controller;
  final WallItemDto item;

  @override
  Widget build(BuildContext context) {
    final related = _relatedItems(controller.items, item);
    if (related.isEmpty) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Row(
          children: <Widget>[
            const Expanded(child: _SectionTitle('相关作品')),
            Text(
              '${related.length} 张',
              style: const TextStyle(color: _muted, fontSize: 10),
            ),
          ],
        ),
        const SizedBox(height: 8),
        GridView.builder(
          key: const ValueKey<String>('inspector-related-grid'),
          shrinkWrap: true,
          physics: const NeverScrollableScrollPhysics(),
          gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
            crossAxisCount: 3,
            mainAxisSpacing: 5,
            crossAxisSpacing: 5,
            childAspectRatio: 1,
          ),
          itemCount: related.length,
          itemBuilder: (context, index) {
            final candidate = related[index];
            return _RelatedTile(
              key: ValueKey<String>('related-item-${candidate.id}'),
              controller: controller,
              item: candidate,
            );
          },
        ),
      ],
    );
  }
}

class _RelatedTile extends StatelessWidget {
  const _RelatedTile({super.key, required this.controller, required this.item});

  final AppController controller;
  final WallItemDto item;

  @override
  Widget build(BuildContext context) {
    final path = firstExistingImagePath(<String?>[
      item.thumb256,
      item.thumb512,
      item.path,
    ]);
    return Material(
      color: _surfaceHigh,
      borderRadius: BorderRadius.circular(8),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: () {
          if (controller.route.kind == AppRouteKind.detail) {
            controller.openDetailItem(item);
          } else {
            controller.selectItem(item);
          }
        },
        child: Stack(
          fit: StackFit.expand,
          children: <Widget>[
            ColoredBox(color: _surfaceHigh),
            if (path.isNotEmpty)
              Image.file(
                File(path),
                fit: BoxFit.cover,
                gaplessPlayback: true,
                filterQuality: FilterQuality.medium,
                errorBuilder: (context, error, stackTrace) =>
                    const _RelatedFallback(),
              )
            else
              const _RelatedFallback(),
            const DecoratedBox(
              decoration: BoxDecoration(
                gradient: LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: <Color>[Color(0x00000000), Color(0x66000000)],
                  stops: <double>[0.55, 1],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _RelatedFallback extends StatelessWidget {
  const _RelatedFallback();

  @override
  Widget build(BuildContext context) {
    return const ColoredBox(
      color: _surfaceHigh,
      child: Center(child: Icon(Icons.image_outlined, size: 19, color: _muted)),
    );
  }
}

class _TagGroup extends StatelessWidget {
  const _TagGroup({
    super.key,
    required this.label,
    required this.tags,
    required this.groupKey,
    required this.hidden,
    required this.onShowMore,
    required this.onOpen,
    required this.onDelete,
  });

  final String label;
  final List<TagItemDto> tags;
  final String groupKey;
  final int hidden;
  final VoidCallback onShowMore;
  final void Function(String tag) onOpen;
  final void Function(TagItemDto tag) onDelete;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Text(
                label,
                style: const TextStyle(
                  color: Color(0xFFB9BECC),
                  fontSize: 9.5,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const SizedBox(width: 6),
              Text(
                '${tags.length + hidden}',
                style: const TextStyle(color: _muted, fontSize: 9),
              ),
            ],
          ),
          const SizedBox(height: 5),
          Wrap(
            spacing: 5,
            runSpacing: 5,
            children: [
              for (final tag in tags)
                _TagChip(
                  tag: tag,
                  onOpen: () => onOpen(tag.name),
                  onDelete: () => onDelete(tag),
                ),
              if (hidden > 0)
                InkWell(
                  key: ValueKey<String>('inspector-tag-more-$groupKey'),
                  onTap: onShowMore,
                  borderRadius: BorderRadius.circular(999),
                  child: Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 7,
                      vertical: 4,
                    ),
                    decoration: BoxDecoration(
                      color: _accent.withValues(alpha: 0.14),
                      borderRadius: BorderRadius.circular(999),
                      border: Border.all(
                        color: _accent.withValues(alpha: 0.35),
                      ),
                    ),
                    child: Text(
                      '+$hidden',
                      style: const TextStyle(
                        color: _accent,
                        fontSize: 9,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

class _TagChip extends StatelessWidget {
  const _TagChip({
    required this.tag,
    required this.onOpen,
    required this.onDelete,
  });

  final TagItemDto tag;
  final VoidCallback onOpen;
  final VoidCallback onDelete;

  @override
  Widget build(BuildContext context) {
    final confidence = tag.score > 0 ? '${(tag.score * 100).round()}%' : null;
    return Container(
      padding: const EdgeInsets.fromLTRB(7, 3, 3, 3),
      decoration: BoxDecoration(
        color: _surfaceHigh,
        borderRadius: BorderRadius.circular(999),
        border: Border.all(color: _border),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          InkWell(
            onTap: onOpen,
            borderRadius: BorderRadius.circular(999),
            child: Text(
              _displayTag(tag.name),
              style: const TextStyle(color: Color(0xFFD4D4DE), fontSize: 9.5),
            ),
          ),
          if (confidence != null) ...[
            const SizedBox(width: 3),
            Text(
              confidence,
              style: const TextStyle(color: _muted, fontSize: 8),
            ),
          ],
          const SizedBox(width: 3),
          InkWell(
            onTap: onDelete,
            borderRadius: BorderRadius.circular(999),
            child: const Padding(
              padding: EdgeInsets.all(2),
              child: Icon(Icons.close, size: 10, color: _muted),
            ),
          ),
        ],
      ),
    );
  }
}

class _SectionTitle extends StatelessWidget {
  const _SectionTitle(this.text);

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

Map<String, String> _parseExif(String raw) {
  if (raw.trim().isEmpty) return const {};
  Object? decoded;
  try {
    decoded = jsonDecode(raw);
  } catch (_) {
    return const {};
  }
  if (decoded is! Map && decoded is! List) return const {};
  final flat = <String, String>{};

  void walk(Object? node, int depth) {
    if (depth > 5) return;
    if (node is Map) {
      for (final entry in node.entries) {
        final key = entry.key.toString();
        final value = entry.value;
        if (value is Map || value is List) {
          walk(value, depth + 1);
        } else {
          final text = _exifValue(value);
          if (text != null && text.isNotEmpty) {
            flat.putIfAbsent(key, () => text);
          }
        }
      }
    } else if (node is List) {
      for (final value in node) {
        walk(value, depth + 1);
      }
    }
  }

  walk(decoded, 0);
  const preferred = <String>[
    'Make',
    'Model',
    'LensModel',
    'FNumber',
    'ExposureTime',
    'ISOSpeedRatings',
    'ISO',
    'FocalLength',
    'DateTimeOriginal',
    'CreateDate',
    'Software',
    'Orientation',
    'Flash',
  ];
  final result = <String, String>{};
  for (final wanted in preferred) {
    for (final entry in flat.entries) {
      if (entry.key.toLowerCase() == wanted.toLowerCase() ||
          entry.key.toLowerCase().endsWith(':${wanted.toLowerCase()}')) {
        result[_exifLabel(wanted)] = entry.value;
        break;
      }
    }
  }
  if (result.length < 10) {
    for (final entry in flat.entries) {
      if (result.length >= 10) break;
      result.putIfAbsent(_exifLabel(entry.key), () => entry.value);
    }
  }
  return result;
}

String? _exifValue(Object? value) {
  if (value == null) return null;
  if (value is String) return value.trim().isEmpty ? null : value.trim();
  if (value is num || value is bool) return '$value';
  return null;
}

String _exifLabel(String key) {
  final short = key.contains(':') ? key.split(':').last : key;
  const labels = <String, String>{
    'Make': '相机品牌',
    'Model': '相机型号',
    'LensModel': '镜头',
    'FNumber': '光圈',
    'ExposureTime': '快门',
    'ISOSpeedRatings': 'ISO',
    'ISO': 'ISO',
    'FocalLength': '焦距',
    'DateTimeOriginal': '拍摄时间',
    'CreateDate': '创建时间',
    'Software': '软件',
    'Orientation': '方向',
    'Flash': '闪光灯',
  };
  return labels[short] ?? short;
}

String _displayTitle(WallItemDto item) {
  final title = item.title.trim();
  if (title.isNotEmpty) return title;
  return _fileName(item.path);
}

String _fileName(String path) {
  final parts = path
      .split(RegExp(r'[\\/]'))
      .where((part) => part.isNotEmpty)
      .toList();
  return parts.isEmpty ? path : parts.last;
}

String _displayTag(String name) {
  final value = name
      .replaceAll(RegExp(r'_+'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  return value.isEmpty ? name : value;
}

String _displayGroup(String group) {
  if (group.isEmpty) return '未分组';
  final spaced = group
      .replaceAll(RegExp(r'_+'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  final match = RegExp(r'^([^:：]+)[:：]\s*(.+)$').firstMatch(spaced);
  if (match == null) return spaced.isEmpty ? group : spaced;
  return '${match.group(1)!.trim()} · ${match.group(2)!.trim()}';
}

String _ratingLabel(String rating) {
  const labels = <String, String>{
    'G': 'G 一般',
    'S': 'S 敏感',
    'Q': 'Q 可疑',
    'E': 'E 成人',
  };
  return labels[rating] ?? (rating.isEmpty ? '未分级' : rating);
}

String _formatBytes(BigInt bytes) {
  final value = bytes.toInt();
  if (value <= 0) return '—';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  var size = value.toDouble();
  var unit = 0;
  while (size >= 1024 && unit < units.length - 1) {
    size /= 1024;
    unit++;
  }
  final digits = unit == 0 ? 0 : (size >= 100 ? 0 : (size >= 10 ? 1 : 2));
  return '${size.toStringAsFixed(digits)} ${units[unit]}';
}

String _formatDate(BigInt? seconds) {
  if (seconds == null) return '—';
  final value = seconds.toInt();
  if (value <= 0) return '—';
  final date = DateTime.fromMillisecondsSinceEpoch(value * 1000).toLocal();
  String pad(int part) => part.toString().padLeft(2, '0');
  return '${date.year}-${pad(date.month)}-${pad(date.day)} ${pad(date.hour)}:${pad(date.minute)}';
}
