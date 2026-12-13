import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' show ImageFilter;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../desktop/native_actions.dart';
import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';
import '../wall/image_paths.dart';
import 'web_parity_format.dart';

const Color _panel = Color(0xFF0C0C0C);
const Color _panelTop = Color(0xFF101013);
const Color _surface = Color(0xFF0C0C0C);
const Color _surfaceHigh = Color(0xFF161616);
const Color _hairline = Color(0x14F7F4EE);
const Color _ink = Color(0xFFF7F4EE);
const Color _muted = Color(0x8CF7F4EE);
const Color _accent = Color(0xFF8F8F92);

const int _collapsedTags = 18;
const int _collapsedPerGroup = 6;
const Set<String> _primaryCategories = <String>{
  'general',
  'character',
  'copyright',
  'artist',
  'manual',
};
const List<String> _tagOrder = <String>[
  'general',
  'character',
  'copyright',
  'artist',
  'manual',
  'style',
  'meta',
  'rating',
];
const Map<String, String> _categoryLabels = <String, String>{
  'general': '通用',
  'character': '角色',
  'copyright': '作品',
  'artist': '画师',
  'manual': '手动',
  'style': '风格',
  'meta': '元信息',
  'rating': '分级',
};

/// Frosted 300px right-side inspector aligned with `web/src/components/Inspector.tsx`.
class InspectorPanel extends StatefulWidget {
  const InspectorPanel({
    super.key,
    required this.controller,
    this.onToggleFullscreen,
  });

  final AppController controller;
  final VoidCallback? onToggleFullscreen;

  @override
  State<InspectorPanel> createState() => _InspectorPanelState();
}

class _InspectorPanelState extends State<InspectorPanel> {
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
              width: kInspectorWidth,
              decoration: const BoxDecoration(
                gradient: LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: <Color>[_panelTop, _panel, _panel],
                  stops: <double>[0, 0.32, 1],
                ),
                border: Border(left: BorderSide(color: _hairline)),
                boxShadow: <BoxShadow>[
                  BoxShadow(
                    color: Color(0x80000000),
                    blurRadius: 64,
                    offset: Offset(-24, 0),
                  ),
                ],
              ),
              child: Material(
                color: Colors.transparent,
                child: item == null
                    ? _EmptyInspector(onClose: widget.controller.closeInspector)
                    : _InspectorBody(
                        controller: widget.controller,
                        item: item,
                        onToggleFullscreen: widget.onToggleFullscreen,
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
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _Header(title: '', filename: '', onClose: onClose, empty: true),
        const Expanded(
          child: Center(
            child: Padding(
              padding: EdgeInsets.symmetric(horizontal: 24),
              child: Text(
                '选择一张图片查看信息。',
                textAlign: TextAlign.center,
                style: TextStyle(color: _muted, fontSize: 12),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class _InspectorBody extends StatefulWidget {
  const _InspectorBody({
    required this.controller,
    required this.item,
    required this.onToggleFullscreen,
  });

  final AppController controller;
  final WallItemDto item;
  final VoidCallback? onToggleFullscreen;

  @override
  State<_InspectorBody> createState() => _InspectorBodyState();
}

class _InspectorBodyState extends State<_InspectorBody> {
  bool _expanded = false;
  bool _moreOpen = false;
  bool _editing = false;

  @override
  void didUpdateWidget(covariant _InspectorBody oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.item.path != widget.item.path) {
      _expanded = false;
      _moreOpen = false;
      _editing = false;
    }
  }

  @override
  Widget build(BuildContext context) {
    final item = widget.item;
    final groups = _groupedTags(item)
        .where((group) => group.category != 'rating');
    final primaryGroups = groups
        .where((group) => _primaryCategories.contains(group.category))
        .toList(growable: false);
    final moreGroups = groups
        .where((group) => !_primaryCategories.contains(group.category))
        .toList(growable: false);
    final totalTags = groups.fold<int>(
      0,
      (sum, group) => sum + group.tags.length,
    );
    final primaryTotal = primaryGroups.fold<int>(
      0,
      (sum, group) => sum + group.tags.length,
    );
    final moreTotal = moreGroups.fold<int>(
      0,
      (sum, group) => sum + group.tags.length,
    );

    var remaining = _collapsedTags;
    final collapsed = <_CollapsedTagGroup>[];
    for (final group in primaryGroups) {
      final take = math.min(
        _collapsedPerGroup,
        math.min(remaining, group.tags.length),
      );
      remaining -= take;
      final tags = group.tags.take(take).toList(growable: false);
      if (tags.isEmpty) continue;
      collapsed.add(
        _CollapsedTagGroup(
          group: group,
          tags: tags,
          hidden: group.tags.length - take,
        ),
      );
    }
    final visibleGroups = _expanded
        ? <_CollapsedTagGroup>[
            for (final group in primaryGroups)
              _CollapsedTagGroup(group: group, tags: group.tags, hidden: 0),
          ]
        : collapsed;
    final showToggle =
        collapsed.any((group) => group.hidden > 0) ||
        primaryTotal > _collapsedTags;
    final related = _relatedOf(item, widget.controller.items);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _Header(
          title: heroTitleOf(item),
          filename: fileNameOf(item.path),
          onClose: widget.controller.closeInspector,
          editing: _editing,
          onToggleEdit: () => setState(() => _editing = !_editing),
        ),
        Expanded(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(18, 0, 18, 20),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                Padding(
                  padding: const EdgeInsets.only(top: 16),
                  child: _MetaGrid(
                    item: item,
                    totalTags: totalTags,
                    onRating: item.rating.isEmpty
                        ? null
                        : () => widget.controller.goRating(item.rating),
                    onGroup: item.group.isEmpty
                        ? null
                        : () => widget.controller.goGroup(item.group),
                  ),
                ),
                if (_editing)
                  _EditPanel(controller: widget.controller, item: item),
                _Section(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: <Widget>[
                      Row(
                        children: <Widget>[
                          const Expanded(child: _SectionTitle('标签')),
                          if (totalTags > 0) _CopyTagsButton(tags: item.tags),
                        ],
                      ),
                      const SizedBox(height: 10),
                      if (visibleGroups.isEmpty && moreGroups.isEmpty)
                        const Text(
                          '这张图还没有标签。',
                          style: TextStyle(color: _muted, fontSize: 13),
                        )
                      else ...<Widget>[
                        for (final group in visibleGroups) ...<Widget>[
                          _TagGroupView(
                            key: ValueKey<String>(
                              'inspector-tag-group-${group.group.category}',
                            ),
                            group: group.group,
                            tags: group.tags,
                            hidden: group.hidden,
                            onTag: widget.controller.goTag,
                            onShowMore: () => setState(() => _expanded = true),
                          ),
                          if (group != visibleGroups.last)
                            const SizedBox(height: 11),
                        ],
                        if (showToggle) ...<Widget>[
                          const SizedBox(height: 10),
                          _TagToggle(
                            expanded: _expanded,
                            total: primaryTotal,
                            onTap: () => setState(() => _expanded = !_expanded),
                          ),
                        ],
                      ],
                      if (moreGroups.isNotEmpty) ...<Widget>[
                        const SizedBox(height: 14),
                        _MoreTags(
                          groups: moreGroups,
                          total: moreTotal,
                          open: _moreOpen,
                          onToggle: () =>
                              setState(() => _moreOpen = !_moreOpen),
                          onTag: widget.controller.goTag,
                        ),
                      ],
                    ],
                  ),
                ),
                if (related != null)
                  _Section(
                    child: _RelatedSection(
                      related: related,
                      onOpen: (entry) {
                        if (widget.controller.route.kind ==
                            AppRouteKind.detail) {
                          widget.controller.openDetailItem(entry);
                        } else {
                          widget.controller.selectItem(entry);
                        }
                      },
                    ),
                  ),
              ],
            ),
          ),
        ),
        _Actions(
          controller: widget.controller,
          item: item,
          onToggleFullscreen: widget.onToggleFullscreen,
        ),
      ],
    );
  }
}

class _Header extends StatelessWidget {
  const _Header({
    required this.title,
    required this.filename,
    required this.onClose,
    this.empty = false,
    this.editing = false,
    this.onToggleEdit,
  });

  final String title;
  final String filename;
  final VoidCallback onClose;
  final bool empty;
  final bool editing;
  final VoidCallback? onToggleEdit;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(18, 18, 18, 12),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                const Text(
                  '详情',
                  style: TextStyle(
                    color: _muted,
                    fontSize: 11,
                    fontWeight: FontWeight.w700,
                    letterSpacing: 1.8,
                  ),
                ),
                if (!empty) ...<Widget>[
                  const SizedBox(height: 6),
                  Text(
                    title,
                    style: const TextStyle(
                      color: _ink,
                      fontSize: 20,
                      fontWeight: FontWeight.w600,
                      letterSpacing: -0.5,
                      height: 1.18,
                    ),
                  ),
                  const SizedBox(height: 6),
                  Text(
                    filename,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      color: _muted,
                      fontSize: 11.5,
                      letterSpacing: 0.2,
                      height: 1.4,
                    ),
                  ),
                ],
              ],
            ),
          ),
          const SizedBox(width: 10),
          if (!empty && onToggleEdit != null) ...<Widget>[
            IconButton(
              key: const ValueKey<String>('inspector-edit-toggle'),
              tooltip: editing ? '完成编辑' : '编辑信息',
              onPressed: onToggleEdit,
              padding: EdgeInsets.zero,
              visualDensity: VisualDensity.compact,
              constraints: const BoxConstraints.tightFor(width: 28, height: 28),
              style: IconButton.styleFrom(
                foregroundColor: editing
                    ? KanalibColors.accent
                    : _ink.withValues(alpha: 0.58),
                backgroundColor: editing
                    ? KanalibColors.accent.withValues(alpha: 0.14)
                    : _ink.withValues(alpha: 0.06),
                hoverColor: _ink.withValues(alpha: 0.12),
                shape: const CircleBorder(),
              ),
              icon: Icon(
                editing ? Icons.check_rounded : Icons.edit_outlined,
                size: 15,
              ),
            ),
            const SizedBox(width: 6),
          ],
          InkWell(
            key: const ValueKey<String>('inspector-close'),
            onTap: onClose,
            borderRadius: BorderRadius.circular(999),
            child: Container(
              width: 28,
              height: 28,
              decoration: BoxDecoration(
                color: _ink.withValues(alpha: 0.08),
                shape: BoxShape.circle,
              ),
              child: Icon(
                Icons.close_rounded,
                size: 15,
                color: _ink.withValues(alpha: 0.68),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _MetaGrid extends StatelessWidget {
  const _MetaGrid({
    required this.item,
    required this.totalTags,
    required this.onRating,
    required this.onGroup,
  });

  final WallItemDto item;
  final int totalTags;
  final VoidCallback? onRating;
  final VoidCallback? onGroup;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _MetaRow(
          label: '尺寸',
          child: _metaValue(formatSize(item.width, item.height)),
        ),
        _MetaRow(label: '日期', child: _metaValue(formatDateTime(item.mtime))),
        _MetaRow(
          label: '分级',
          child: onRating == null
              ? _metaValue(ratingLabel(item.rating))
              : _metaLink(ratingLabel(item.rating), onRating!),
        ),
        _MetaRow(label: '星级', child: _metaValue(formatStars(item.star))),
        _MetaRow(
          label: '分组',
          child: onGroup == null
              ? _metaValue(displayGroup(item.group))
              : _metaLink(displayGroup(item.group), onGroup!),
        ),
        _MetaRow(label: '标签', child: _metaValue('${formatCount(totalTags)} 个')),
      ],
    );
  }

  Widget _metaValue(String text) {
    return Text(
      text,
      style: TextStyle(
        color: _ink.withValues(alpha: 0.82),
        fontSize: 13,
        height: 1.35,
      ),
    );
  }

  Widget _metaLink(String text, VoidCallback onTap) {
    return InkWell(
      onTap: onTap,
      child: Text(
        text,
        style: TextStyle(
          color: _ink.withValues(alpha: 0.88),
          fontSize: 13,
          height: 1.35,
          decoration: TextDecoration.underline,
          decorationStyle: TextDecorationStyle.dashed,
          decorationColor: _ink.withValues(alpha: 0.28),
        ),
      ),
    );
  }
}

class _MetaRow extends StatelessWidget {
  const _MetaRow({required this.label, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 3.5),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          SizedBox(
            width: 52,
            child: Text(
              label,
              style: const TextStyle(
                color: _muted,
                fontSize: 11,
                letterSpacing: 0.4,
              ),
            ),
          ),
          Expanded(child: child),
        ],
      ),
    );
  }
}

class _Section extends StatelessWidget {
  const _Section({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    return Container(
      margin: const EdgeInsets.only(top: 18),
      padding: const EdgeInsets.only(top: 14),
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: _hairline)),
      ),
      child: child,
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
        color: _muted,
        fontSize: 11,
        fontWeight: FontWeight.w700,
        letterSpacing: 1.6,
      ),
    );
  }
}

class _CopyTagsButton extends StatefulWidget {
  const _CopyTagsButton({required this.tags});

  final List<TagItemDto> tags;

  @override
  State<_CopyTagsButton> createState() => _CopyTagsButtonState();
}

class _CopyTagsButtonState extends State<_CopyTagsButton> {
  bool _copied = false;
  Timer? _timer;

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _copy() async {
    final text = widget.tags
        .where((tag) => tag.category.toLowerCase() != 'rating')
        .map((tag) => tag.name)
        .join(', ');
    if (text.isEmpty) return;
    try {
      await Clipboard.setData(ClipboardData(text: text));
    } catch (_) {
      return;
    }
    if (!mounted) return;
    setState(() => _copied = true);
    _timer?.cancel();
    _timer = Timer(const Duration(milliseconds: 1600), () {
      if (mounted) setState(() => _copied = false);
    });
  }

  @override
  Widget build(BuildContext context) {
    return TextButton(
      key: const ValueKey<String>('inspector-copy-tags'),
      onPressed: () => unawaited(_copy()),
      style: TextButton.styleFrom(
        foregroundColor: _copied ? _ink : _muted,
        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
        minimumSize: Size.zero,
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        overlayColor: _ink.withValues(alpha: 0.10),
        textStyle: const TextStyle(fontSize: 11, letterSpacing: 0.4),
      ),
      child: Text(_copied ? '✓ 已复制' : '复制标签'),
    );
  }
}

class _TagGroup {
  const _TagGroup({
    required this.category,
    required this.label,
    required this.tags,
  });

  final String category;
  final String label;
  final List<TagItemDto> tags;
}

class _CollapsedTagGroup {
  const _CollapsedTagGroup({
    required this.group,
    required this.tags,
    required this.hidden,
  });

  final _TagGroup group;
  final List<TagItemDto> tags;
  final int hidden;
}

int _categoryRank(String category) {
  final index = _tagOrder.indexOf(category);
  return index < 0 ? _tagOrder.length : index;
}

String _categoryLabel(String category) => _categoryLabels[category] ?? category;

List<_TagGroup> _groupedTags(WallItemDto item) {
  final map = <String, List<TagItemDto>>{};
  for (final tag in item.tags) {
    final raw = tag.category.toLowerCase();
    final category = tag.manual ? 'manual' : (raw.isEmpty ? 'general' : raw);
    map.putIfAbsent(category, () => <TagItemDto>[]).add(tag);
  }
  final categories = map.keys.toList()
    ..sort(
      (left, right) => _categoryRank(left).compareTo(_categoryRank(right)),
    );
  return <_TagGroup>[
    for (final category in categories)
      _TagGroup(
        category: category,
        label: _categoryLabel(category),
        tags: map[category]!
          ..sort((left, right) {
            final byScore = right.score.compareTo(left.score);
            return byScore != 0 ? byScore : left.name.compareTo(right.name);
          }),
      ),
  ];
}

class _TagGroupView extends StatelessWidget {
  const _TagGroupView({
    super.key,
    required this.group,
    required this.tags,
    required this.hidden,
    required this.onTag,
    required this.onShowMore,
  });

  final _TagGroup group;
  final List<TagItemDto> tags;
  final int hidden;
  final ValueChanged<String> onTag;
  final VoidCallback onShowMore;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        Text(
          group.label,
          style: const TextStyle(
            color: _muted,
            fontSize: 11,
            fontWeight: FontWeight.w700,
            letterSpacing: 1.4,
          ),
        ),
        const SizedBox(height: 6),
        Wrap(
          spacing: 6,
          runSpacing: 6,
          children: <Widget>[
            for (final tag in tags)
              _TagChip(
                tag: tag,
                category: group.category,
                onTap: () => onTag(tag.name),
              ),
            if (hidden > 0)
              _TagChip(
                key: ValueKey<String>('inspector-tag-more-${group.category}'),
                label: '+$hidden',
                muted: true,
                onTap: onShowMore,
              ),
          ],
        ),
      ],
    );
  }
}

class _TagChip extends StatelessWidget {
  const _TagChip({
    super.key,
    this.tag,
    this.category = '',
    this.label,
    required this.onTap,
    this.muted = false,
  });

  final TagItemDto? tag;
  final String category;
  final String? label;
  final VoidCallback onTap;
  final bool muted;

  @override
  Widget build(BuildContext context) {
    final score = tag?.score ?? 0;
    final text = label ?? displayTag(tag?.name ?? '');
    final confidence = score > 0
        ? '$text · ${_categoryLabel(category)} 置信度 ${(score * 100).round()}%'
        : text;
    return Tooltip(
      message: confidence,
      waitDuration: const Duration(milliseconds: 420),
      child: InkWell(
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.fromLTRB(9, 4, 9, 6),
          decoration: BoxDecoration(
            color: _ink.withValues(alpha: 0.08),
            border: Border.all(color: _ink.withValues(alpha: 0.08)),
          ),
          child: Stack(
            children: <Widget>[
              Text(
                text,
                style: TextStyle(
                  color: _ink.withValues(alpha: muted ? 0.48 : 0.80),
                  fontSize: 13,
                  height: 1.25,
                ),
              ),
              if (score > 0 && !muted)
                Positioned(
                  left: 0,
                  right: 0,
                  bottom: 0,
                  child: Align(
                    alignment: Alignment.centerLeft,
                    child: FractionallySizedBox(
                      widthFactor: score.clamp(0.1, 1.0),
                      child: Container(
                        height: 2,
                        color: _accent.withValues(alpha: 0.6),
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

class _TagToggle extends StatelessWidget {
  const _TagToggle({
    required this.expanded,
    required this.total,
    required this.onTap,
  });

  final bool expanded;
  final int total;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Align(
      alignment: Alignment.centerLeft,
      child: InkWell(
        key: const ValueKey<String>('inspector-tag-toggle'),
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
          decoration: BoxDecoration(
            color: _ink.withValues(alpha: 0.06),
            border: Border.all(color: _hairline),
          ),
          child: Text(
            expanded ? '收起标签' : '展开 $total 个标签',
            style: const TextStyle(color: _muted, fontSize: 11),
          ),
        ),
      ),
    );
  }
}

class _MoreTags extends StatelessWidget {
  const _MoreTags({
    required this.groups,
    required this.total,
    required this.open,
    required this.onToggle,
    required this.onTag,
  });

  final List<_TagGroup> groups;
  final int total;
  final bool open;
  final VoidCallback onToggle;
  final ValueChanged<String> onTag;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.only(top: 12),
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: _hairline)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          InkWell(
            key: const ValueKey<String>('inspector-more-tags-toggle'),
            onTap: onToggle,
            child: Row(
              children: <Widget>[
                const _SectionTitle('更多标签'),
                const SizedBox(width: 6),
                Text(
                  '$total 个',
                  style: const TextStyle(color: _muted, fontSize: 11),
                ),
                const Spacer(),
                Icon(
                  open ? Icons.expand_less_rounded : Icons.expand_more_rounded,
                  size: 15,
                  color: _muted,
                ),
              ],
            ),
          ),
          if (open) ...<Widget>[
            const SizedBox(height: 12),
            for (final group in groups) ...<Widget>[
              _TagGroupView(
                group: group,
                tags: group.tags,
                hidden: 0,
                onTag: onTag,
                onShowMore: () {},
              ),
              if (group != groups.last) const SizedBox(height: 11),
            ],
          ],
        ],
      ),
    );
  }
}

enum _RelatedKind { phash, tag, group }

class _RelatedResult {
  const _RelatedResult(this.kind, this.items);

  final _RelatedKind kind;
  final List<WallItemDto> items;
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

Map<String, double> _tagMap(WallItemDto item) {
  final map = <String, double>{};
  for (final tag in item.tags) {
    if (tag.category.toLowerCase() == 'rating') continue;
    final previous = map[tag.name];
    if (previous == null || tag.score > previous) {
      map[tag.name] = tag.score;
    }
  }
  return map;
}

_RelatedResult? _relatedOf(WallItemDto item, List<WallItemDto> items) {
  final current = _parsePhash(item.phash);
  if (current != null) {
    final scored = <_ScoredItem>[];
    for (final entry in items) {
      if (entry.id == item.id) continue;
      final hash = _parsePhash(entry.phash);
      if (hash == null) continue;
      final distance = _hammingDistance(current, hash);
      if (distance <= 12) scored.add(_ScoredItem(entry, distance.toDouble()));
    }
    if (scored.isNotEmpty) {
      scored.sort((left, right) => left.score.compareTo(right.score));
      return _RelatedResult(
        _RelatedKind.phash,
        scored.take(6).map((entry) => entry.item).toList(growable: false),
      );
    }
  }

  final own = _tagMap(item);
  if (own.isNotEmpty) {
    final scored = <_RelatedCandidate>[];
    for (final entry in items) {
      if (entry.id == item.id) continue;
      final seen = <String>{};
      var shared = 0;
      var weight = 0.0;
      for (final tag in entry.tags) {
        if (tag.category.toLowerCase() == 'rating' || seen.contains(tag.name)) {
          continue;
        }
        final ownScore = own[tag.name];
        if (ownScore == null) continue;
        seen.add(tag.name);
        shared += 1;
        weight += ownScore + tag.score;
      }
      if (shared > 0) {
        scored.add(_RelatedCandidate(entry, shared, weight));
      }
    }
    if (scored.isNotEmpty) {
      scored.sort((left, right) {
        final byShared = right.shared.compareTo(left.shared);
        if (byShared != 0) return byShared;
        final byWeight = right.weight.compareTo(left.weight);
        return byWeight != 0 ? byWeight : left.item.id.compareTo(right.item.id);
      });
      return _RelatedResult(
        _RelatedKind.tag,
        scored.take(6).map((entry) => entry.item).toList(growable: false),
      );
    }
  }

  if (item.group.isNotEmpty) {
    final sameGroup = <WallItemDto>[];
    for (final entry in items) {
      if (entry.id == item.id || entry.group != item.group) continue;
      sameGroup.add(entry);
      if (sameGroup.length >= 6) break;
    }
    if (sameGroup.isNotEmpty) {
      return _RelatedResult(_RelatedKind.group, sameGroup);
    }
  }
  return null;
}

class _ScoredItem {
  const _ScoredItem(this.item, this.score);

  final WallItemDto item;
  final double score;
}

class _RelatedCandidate {
  const _RelatedCandidate(this.item, this.shared, this.weight);

  final WallItemDto item;
  final int shared;
  final double weight;
}

class _RelatedSection extends StatelessWidget {
  const _RelatedSection({required this.related, required this.onOpen});

  final _RelatedResult related;
  final ValueChanged<WallItemDto> onOpen;

  @override
  Widget build(BuildContext context) {
    final label = switch (related.kind) {
      _RelatedKind.phash => '相似',
      _RelatedKind.tag => '相关作品',
      _RelatedKind.group => '同分组',
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _SectionTitle(label),
        if (related.kind != _RelatedKind.phash) ...<Widget>[
          const SizedBox(height: 6),
          Text(
            '没有足够相近的图片，以下为$label。',
            style: const TextStyle(color: _muted, fontSize: 13, height: 1.5),
          ),
        ],
        const SizedBox(height: 10),
        GridView.builder(
          key: const ValueKey<String>('inspector-related-grid'),
          shrinkWrap: true,
          physics: const NeverScrollableScrollPhysics(),
          gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
            crossAxisCount: 3,
            mainAxisSpacing: 6,
            crossAxisSpacing: 6,
            childAspectRatio: 1,
          ),
          itemCount: related.items.length,
          itemBuilder: (context, index) {
            final entry = related.items[index];
            return _RelatedTile(
              key: ValueKey<String>('related-item-${entry.id}'),
              item: entry,
              onTap: () => onOpen(entry),
            );
          },
        ),
      ],
    );
  }
}

class _RelatedTile extends StatelessWidget {
  const _RelatedTile({super.key, required this.item, required this.onTap});

  final WallItemDto item;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final path = firstExistingImagePath(<String?>[
      item.thumb256,
      item.thumb512,
      item.path,
    ]);
    return Material(
      color: _surfaceHigh,
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        child: Stack(
          fit: StackFit.expand,
          children: <Widget>[
            const ColoredBox(color: Color(0xFF101012)),
            if (path.isNotEmpty)
              Image.file(
                File(path),
                fit: BoxFit.cover,
                gaplessPlayback: true,
                filterQuality: FilterQuality.medium,
                errorBuilder: (context, error, stack) =>
                    const SizedBox.shrink(),
              ),
          ],
        ),
      ),
    );
  }
}

class _EditPanel extends StatefulWidget {
  const _EditPanel({required this.controller, required this.item});

  final AppController controller;
  final WallItemDto item;

  @override
  State<_EditPanel> createState() => _EditPanelState();
}

class _EditPanelState extends State<_EditPanel> {
  final TextEditingController _tagInput = TextEditingController();
  final Set<int> _memberships = <int>{};
  bool _loadingMemberships = true;
  bool _promptCopied = false;
  Timer? _promptTimer;

  @override
  void initState() {
    super.initState();
    unawaited(_loadMemberships());
  }

  @override
  void didUpdateWidget(covariant _EditPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.item.path != widget.item.path) {
      _tagInput.clear();
      _memberships.clear();
      unawaited(_loadMemberships());
    }
  }

  @override
  void dispose() {
    _promptTimer?.cancel();
    _tagInput.dispose();
    super.dispose();
  }

  Future<void> _loadMemberships() async {
    if (mounted) {
      setState(() => _loadingMemberships = true);
    }
    try {
      final ids = await widget.controller.assetCollectionIds(widget.item.path);
      if (!mounted) return;
      setState(() {
        _memberships
          ..clear()
          ..addAll(ids);
        _loadingMemberships = false;
      });
    } catch (_) {
      if (!mounted) return;
      setState(() => _loadingMemberships = false);
    }
  }

  Future<void> _toggleMembership(CollectionDto collection) async {
    final id = collection.id.toInt();
    final paths = <String>[widget.item.path];
    final wasMember = _memberships.contains(id);
    setState(() {
      if (wasMember) {
        _memberships.remove(id);
      } else {
        _memberships.add(id);
      }
    });
    if (wasMember) {
      await widget.controller.removePathsFromCollection(collection.id, paths);
    } else {
      await widget.controller.addPathsToCollection(collection.id, paths);
    }
  }

  Future<void> _addTag() async {
    final value = _tagInput.text.trim();
    if (value.isEmpty) return;
    _tagInput.clear();
    await widget.controller.addTag(widget.item, value);
  }

  Future<void> _copyPrompt(String prompt) async {
    await Clipboard.setData(ClipboardData(text: prompt));
    if (!mounted) return;
    setState(() => _promptCopied = true);
    _promptTimer?.cancel();
    _promptTimer = Timer(const Duration(milliseconds: 1600), () {
      if (mounted) setState(() => _promptCopied = false);
    });
  }

  @override
  Widget build(BuildContext context) {
    final item = widget.item;
    final manualTags = item.tags
        .where((tag) => tag.manual)
        .toList(growable: false);
    final exif = _exifFields(item.metadataJson);
    final prompt = _aiPrompt(item.metadataJson);
    final damaged = _looksDamaged(item.metadataJson);
    final collections = widget.controller.collections;

    return _Section(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              const _SectionTitle('编辑'),
              const Spacer(),
              Text(
                widget.controller.isBusy ? '保存中…' : '修改即时保存',
                style: const TextStyle(color: _muted, fontSize: 10.5),
              ),
            ],
          ),
          const SizedBox(height: 12),
          Row(
            children: <Widget>[
              InkWell(
                key: const ValueKey<String>('inspector-edit-favorite'),
                onTap: () =>
                    unawaited(widget.controller.toggleFavorite(widget.item)),
                borderRadius: BorderRadius.circular(8),
                child: Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 9,
                    vertical: 6,
                  ),
                  decoration: BoxDecoration(
                    color: item.favorite
                        ? KanalibColors.favorite.withValues(alpha: 0.16)
                        : _ink.withValues(alpha: 0.06),
                    borderRadius: BorderRadius.circular(8),
                    border: Border.all(color: _hairline),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Icon(
                        item.favorite
                            ? Icons.favorite_rounded
                            : Icons.favorite_border_rounded,
                        size: 15,
                        color: item.favorite ? KanalibColors.favorite : _muted,
                      ),
                      const SizedBox(width: 6),
                      Text(
                        item.favorite ? '已收藏' : '收藏',
                        style: TextStyle(
                          color: item.favorite
                              ? KanalibColors.favorite
                              : _ink.withValues(alpha: 0.8),
                          fontSize: 11.5,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Align(
                  alignment: Alignment.centerRight,
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: Alignment.centerRight,
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        for (var star = 1; star <= 5; star += 1)
                          IconButton(
                            key: ValueKey<String>('inspector-star-$star'),
                            tooltip: item.star == star
                                ? '清除星级（0 星）'
                                : '$star 星',
                            onPressed: () {
                              final next = item.star == star ? 0 : star;
                              unawaited(
                                widget.controller.setStar(widget.item, next),
                              );
                            },
                            padding: EdgeInsets.zero,
                            visualDensity: VisualDensity.compact,
                            constraints: const BoxConstraints.tightFor(
                              width: 26,
                              height: 26,
                            ),
                            icon: Icon(
                              star <= item.star
                                  ? Icons.star_rounded
                                  : Icons.star_border_rounded,
                              size: 17,
                              color: star <= item.star
                                  ? KanalibColors.star
                                  : _ink.withValues(alpha: 0.34),
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 10),
          Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton.icon(
              key: const ValueKey<String>('inspector-find-similar'),
              onPressed: () => widget.controller.openSimilar(widget.item),
              style: OutlinedButton.styleFrom(
                foregroundColor: _ink,
                side: BorderSide(color: _ink.withValues(alpha: 0.18)),
                minimumSize: const Size(0, 30),
                padding: const EdgeInsets.symmetric(horizontal: 10),
                textStyle: const TextStyle(fontSize: 11),
              ),
              icon: const Icon(Icons.image_search_rounded, size: 14),
              label: const Text('查找相似图'),
            ),
          ),
          const SizedBox(height: 14),
          TextField(
            key: const ValueKey<String>('inspector-tag-field'),
            controller: _tagInput,
            style: const TextStyle(color: _ink, fontSize: 12.5),
            cursorColor: _ink,
            onSubmitted: (_) => unawaited(_addTag()),
            decoration: InputDecoration(
              isDense: true,
              hintText: '+ 添加标签',
              hintStyle: const TextStyle(color: _muted, fontSize: 12.5),
              filled: true,
              fillColor: _ink.withValues(alpha: 0.05),
              contentPadding: const EdgeInsets.symmetric(
                horizontal: 10,
                vertical: 9,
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
                borderSide: BorderSide(color: _ink.withValues(alpha: 0.3)),
              ),
              suffixIcon: IconButton(
                key: const ValueKey<String>('inspector-tag-add'),
                tooltip: '添加标签',
                onPressed: () => unawaited(_addTag()),
                padding: EdgeInsets.zero,
                visualDensity: VisualDensity.compact,
                constraints: const BoxConstraints.tightFor(
                  width: 32,
                  height: 32,
                ),
                icon: const Icon(Icons.add_rounded, size: 17),
                color: _muted,
              ),
            ),
          ),
          if (manualTags.isNotEmpty) ...<Widget>[
            const SizedBox(height: 9),
            Wrap(
              spacing: 6,
              runSpacing: 6,
              children: <Widget>[
                for (final tag in manualTags)
                  Container(
                    padding: const EdgeInsets.fromLTRB(8, 3, 3, 3),
                    decoration: BoxDecoration(
                      color: _ink.withValues(alpha: 0.08),
                      borderRadius: BorderRadius.circular(6),
                      border: Border.all(color: _hairline),
                    ),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Text(
                          displayTag(tag.name),
                          style: const TextStyle(color: _ink, fontSize: 11.5),
                        ),
                        const SizedBox(width: 3),
                        InkWell(
                          key: ValueKey<String>(
                            'inspector-tag-remove-${tag.name}',
                          ),
                          onTap: () => unawaited(
                            widget.controller.removeTag(widget.item, tag.name),
                          ),
                          borderRadius: BorderRadius.circular(999),
                          child: const Padding(
                            padding: EdgeInsets.all(3),
                            child: Icon(
                              Icons.close_rounded,
                              size: 12,
                              color: _muted,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
              ],
            ),
          ],
          const SizedBox(height: 16),
          _EditLabel('相册'),
          const SizedBox(height: 8),
          if (collections.isEmpty)
            const Text(
              '还没有手动相册。',
              style: TextStyle(color: _muted, fontSize: 11.5),
            )
          else
            Wrap(
              spacing: 6,
              runSpacing: 6,
              children: <Widget>[
                for (final collection in collections)
                  InkWell(
                    key: ValueKey<String>('inspector-album-${collection.id}'),
                    onTap: () => unawaited(_toggleMembership(collection)),
                    borderRadius: BorderRadius.circular(999),
                    child: Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 9,
                        vertical: 4,
                      ),
                      decoration: BoxDecoration(
                        color: _memberships.contains(collection.id.toInt())
                            ? KanalibColors.accent.withValues(alpha: 0.18)
                            : _ink.withValues(alpha: 0.05),
                        borderRadius: BorderRadius.circular(999),
                        border: Border.all(
                          color: _memberships.contains(collection.id.toInt())
                              ? KanalibColors.accent.withValues(alpha: 0.5)
                              : _hairline,
                        ),
                      ),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          Icon(
                            _memberships.contains(collection.id.toInt())
                                ? Icons.check_rounded
                                : Icons.add_rounded,
                            size: 12,
                            color: _memberships.contains(collection.id.toInt())
                                ? _ink
                                : _muted,
                          ),
                          const SizedBox(width: 4),
                          Text(
                            collection.name,
                            style: TextStyle(
                              color:
                                  _memberships.contains(collection.id.toInt())
                                  ? _ink
                                  : _muted,
                              fontSize: 11,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
              ],
            ),
          if (_loadingMemberships)
            const Padding(
              padding: EdgeInsets.only(top: 6),
              child: Text(
                '正在读取相册归属…',
                style: TextStyle(color: _muted, fontSize: 10.5),
              ),
            ),
          if (exif.isNotEmpty) ...<Widget>[
            const SizedBox(height: 16),
            _EditLabel('EXIF / 视频信息'),
            const SizedBox(height: 7),
            for (final entry in exif.entries)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 2.5),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    SizedBox(
                      width: 74,
                      child: Text(
                        entry.key,
                        style: const TextStyle(color: _muted, fontSize: 10.5),
                      ),
                    ),
                    Expanded(
                      child: Text(
                        entry.value,
                        style: TextStyle(
                          color: _ink.withValues(alpha: 0.82),
                          fontSize: 11.5,
                          height: 1.35,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
          ],
          if (prompt != null) ...<Widget>[
            const SizedBox(height: 12),
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton.icon(
                key: const ValueKey<String>('inspector-copy-prompt'),
                onPressed: () => unawaited(_copyPrompt(prompt)),
                style: TextButton.styleFrom(
                  foregroundColor: _promptCopied ? _ink : _muted,
                  padding: const EdgeInsets.symmetric(
                    horizontal: 8,
                    vertical: 4,
                  ),
                  minimumSize: Size.zero,
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                ),
                icon: Icon(
                  _promptCopied
                      ? Icons.check_rounded
                      : Icons.content_copy_rounded,
                  size: 13,
                ),
                label: Text(
                  _promptCopied ? '已复制 AI 提示词' : '复制 AI 提示词',
                  style: const TextStyle(fontSize: 11),
                ),
              ),
            ),
          ],
          if (damaged) ...<Widget>[
            const SizedBox(height: 16),
            _EditLabel('损坏修复'),
            const SizedBox(height: 8),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: <Widget>[
                OutlinedButton.icon(
                  key: const ValueKey<String>('inspector-repair'),
                  onPressed: widget.controller.isBusy
                      ? null
                      : () => unawaited(
                          widget.controller.repairAsset(widget.item.path),
                        ),
                  style: OutlinedButton.styleFrom(
                    foregroundColor: _ink,
                    side: BorderSide(color: _ink.withValues(alpha: 0.18)),
                    minimumSize: const Size(0, 30),
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                    textStyle: const TextStyle(fontSize: 11),
                  ),
                  icon: const Icon(Icons.healing_rounded, size: 14),
                  label: const Text('修复原文件'),
                ),
                OutlinedButton.icon(
                  key: const ValueKey<String>('inspector-export-repaired'),
                  onPressed: widget.controller.isBusy
                      ? null
                      : () => unawaited(
                          widget.controller.exportRepairedCopyWithDialog(
                            widget.item.path,
                          ),
                        ),
                  style: OutlinedButton.styleFrom(
                    foregroundColor: _ink,
                    side: BorderSide(color: _ink.withValues(alpha: 0.18)),
                    minimumSize: const Size(0, 30),
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                    textStyle: const TextStyle(fontSize: 11),
                  ),
                  icon: const Icon(Icons.save_alt_rounded, size: 14),
                  label: const Text('导出修复副本'),
                ),
              ],
            ),
          ],
        ],
      ),
    );
  }
}

class _EditLabel extends StatelessWidget {
  const _EditLabel(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    return Text(
      text,
      style: const TextStyle(
        color: _muted,
        fontSize: 10.5,
        fontWeight: FontWeight.w700,
        letterSpacing: 1.3,
      ),
    );
  }
}

const Map<String, String> _exifLabels = <String, String>{
  'make': '相机品牌',
  'model': '机型',
  'lensmodel': '镜头',
  'datetimeoriginal': '拍摄时间',
  'datetime': '时间',
  'exposuretime': '曝光',
  'fnumber': '光圈',
  'iso': '感光度',
  'isospeedratings': '感光度',
  'focallength': '焦距',
  'duration': '时长',
  'codec': '编码',
  'videocodec': '视频编码',
  'framerate': '帧率',
  'bitrate': '码率',
  'audiochannels': '声道',
  'width': '宽',
  'height': '高',
};

Map<String, dynamic>? _metadataMap(String json) {
  final text = json.trim();
  if (text.isEmpty) return null;
  try {
    final decoded = jsonDecode(text);
    return decoded is Map<String, dynamic> ? decoded : null;
  } catch (_) {
    return null;
  }
}

Map<String, String> _exifFields(String json) {
  final root = _metadataMap(json);
  if (root == null) return const <String, String>{};
  final result = <String, String>{};

  void visit(Map<String, dynamic> map) {
    for (final entry in map.entries) {
      final value = entry.value;
      if (value is Map<String, dynamic>) {
        final key = entry.key.toLowerCase();
        if (key == 'exif' ||
            key == 'video' ||
            key == 'metadata' ||
            key == 'quicktime' ||
            key == 'format') {
          visit(value);
        }
        continue;
      }
      if (value is Map) {
        visit(Map<String, dynamic>.from(value));
        continue;
      }
      if (value == null || value is List) continue;
      final normalized = entry.key.toLowerCase().replaceAll(
        RegExp(r'[_\s-]'),
        '',
      );
      final label = _exifLabels[normalized];
      if (label == null) continue;
      final text = value.toString().trim();
      if (text.isEmpty) continue;
      result.putIfAbsent(label, () => text);
    }
  }

  visit(root);
  return result;
}

String? _aiPrompt(String json) {
  final root = _metadataMap(json);
  if (root == null) return null;
  const keys = <String>{
    'prompt',
    'aiprompt',
    'positiveprompt',
    'parameters',
    'comment',
    'description',
  };

  String? search(Map<String, dynamic> map) {
    for (final entry in map.entries) {
      final value = entry.value;
      if (value is Map<String, dynamic>) {
        final nested = search(value);
        if (nested != null) return nested;
        continue;
      }
      final key = entry.key.toLowerCase().replaceAll(RegExp(r'[_\s-]'), '');
      if (!keys.contains(key) || value is! String) continue;
      final text = value.trim();
      if (text.isNotEmpty) return text;
    }
    return null;
  }

  return search(root);
}

bool _looksDamaged(String json) {
  final root = _metadataMap(json);
  if (root == null) return false;
  final damaged = root['damaged'];
  if (damaged == true) return true;
  for (final entry in root.entries) {
    final key = entry.key.toLowerCase().replaceAll(RegExp(r'[_\s-]'), '');
    if (!const <String>{
      'status',
      'state',
      'error',
      'repairerror',
      'issue',
    }.contains(key)) {
      continue;
    }
    final value = entry.value?.toString().toLowerCase() ?? '';
    if (value.contains('damag') ||
        value.contains('corrupt') ||
        value.contains('broken') ||
        value.contains('error')) {
      return true;
    }
  }
  return false;
}

class _Actions extends StatelessWidget {
  const _Actions({
    required this.controller,
    required this.item,
    required this.onToggleFullscreen,
  });

  final AppController controller;
  final WallItemDto item;
  final VoidCallback? onToggleFullscreen;

  Future<void> _copyPath() async {
    await copyPathToClipboard(item.path);
    controller.showToast('已复制路径');
  }

  @override
  Widget build(BuildContext context) {
    final inDetail = controller.route.kind == AppRouteKind.detail;
    return Container(
      padding: const EdgeInsets.fromLTRB(18, 12, 18, 14),
      decoration: const BoxDecoration(
        color: _surface,
        border: Border(top: BorderSide(color: _hairline)),
        boxShadow: <BoxShadow>[
          BoxShadow(
            color: Color(0x47000000),
            blurRadius: 28,
            offset: Offset(0, -14),
          ),
        ],
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          if (inDetail) ...<Widget>[
            SizedBox(
              height: 38,
              child: TextButton(
                key: const ValueKey<String>('inspector-back'),
                onPressed: controller.closeDetail,
                style: TextButton.styleFrom(
                  foregroundColor: _ink,
                  backgroundColor: _ink.withValues(alpha: 0.10),
                  overlayColor: _ink.withValues(alpha: 0.08),
                  shape: RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(8),
                    side: BorderSide(color: _ink.withValues(alpha: 0.18)),
                  ),
                  textStyle: const TextStyle(
                    fontSize: 13,
                    fontWeight: FontWeight.w600,
                    letterSpacing: 0.6,
                  ),
                ),
                child: const Text('返回列表'),
              ),
            ),
            const SizedBox(height: 8),
          ],
          Wrap(
            spacing: 14,
            runSpacing: 8,
            children: <Widget>[
              _LinkButton(
                key: const ValueKey<String>('inspector-copy-path'),
                label: '复制路径',
                onTap: () => unawaited(_copyPath()),
              ),
              _LinkButton(
                key: const ValueKey<String>('inspector-fullscreen'),
                label: '全屏（F）',
                onTap: onToggleFullscreen ?? () {},
              ),
              if (item.path.isNotEmpty)
                _LinkButton(
                  key: const ValueKey<String>('inspector-original'),
                  label: '原图',
                  onTap: () => unawaited(controller.openExternally(item)),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

class _LinkButton extends StatelessWidget {
  const _LinkButton({super.key, required this.label, required this.onTap});

  final String label;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return TextButton(
      onPressed: onTap,
      style: TextButton.styleFrom(
        foregroundColor: _ink.withValues(alpha: 0.62),
        padding: EdgeInsets.zero,
        minimumSize: Size.zero,
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        overlayColor: _ink.withValues(alpha: 0.08),
        textStyle: const TextStyle(fontSize: 13),
      ),
      child: Text(label),
    );
  }
}
