import 'dart:io';

import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';
import '../wall/image_paths.dart';

const _background = KanalibColors.canvas;
const _surface = KanalibColors.surface;
const _surfaceHigh = KanalibColors.elevated;
const _border = KanalibColors.hairline;
const _accent = KanalibColors.accent;
const _muted = KanalibColors.muted;
const _text = KanalibColors.ink;

const _categoryOrder = <String>[
  'general',
  'character',
  'copyright',
  'artist',
  'meta',
  'manual',
  'style',
  'rating',
];

const _categoryLabels = <String, String>{
  'general': '通用',
  'character': '角色',
  'copyright': '作品',
  'artist': '画师',
  'manual': '手动',
  'style': '风格',
  'meta': '元信息',
  'rating': '分级',
  'other': '其他',
};

/// Responsive tag overview grouped by category.
class TagGallery extends StatefulWidget {
  const TagGallery({super.key, required this.controller});

  final AppController controller;

  @override
  State<TagGallery> createState() => _TagGalleryState();
}

class _TagGalleryState extends State<TagGallery> {
  final TextEditingController _search = TextEditingController();
  String _category = 'all';
  bool _sortByName = false;

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: widget.controller,
      builder: (context, _) {
        final controller = widget.controller;
        final all = controller.summary?.tagFacets ?? const <TagFacetDto>[];
        final term = _search.text.trim().toLowerCase();
        final categories = _collectCategories(all);
        final filtered = all.where((facet) {
          if (_category != 'all' && _categoryKey(facet.category) != _category) {
            return false;
          }
          if (term.isEmpty) return true;
          return facet.name.toLowerCase().contains(term) ||
              _displayTag(facet.name).toLowerCase().contains(term) ||
              _categoryLabel(facet.category).toLowerCase().contains(term);
        }).toList();
        if (_sortByName) {
          filtered.sort(
            (a, b) => _displayTag(a.name).compareTo(_displayTag(b.name)),
          );
        } else {
          filtered.sort((a, b) {
            final byCount = b.count.compareTo(a.count);
            return byCount != 0
                ? byCount
                : _displayTag(a.name).compareTo(_displayTag(b.name));
          });
        }
        final sections = _groupByCategory(filtered);

        return ColoredBox(
          color: _background,
          child: CustomScrollView(
            key: const PageStorageKey<String>('tag-gallery-scroll'),
            slivers: [
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(26, 40, 26, 0),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Row(
                        crossAxisAlignment: CrossAxisAlignment.end,
                        children: [
                          const Text(
                            '标签',
                            style: TextStyle(
                              color: _text,
                              fontSize: 26,
                              fontWeight: FontWeight.w700,
                              letterSpacing: 0.5,
                            ),
                          ),
                          const SizedBox(width: 12),
                          Padding(
                            padding: const EdgeInsets.only(bottom: 4),
                            child: Text(
                              controller.isInitializing
                                  ? '正在整理整个库…'
                                  : '${all.length} 个标签',
                              style: const TextStyle(
                                color: _muted,
                                fontSize: 12,
                              ),
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 16),
                      LayoutBuilder(
                        builder: (context, constraints) {
                          final search = _SearchField(
                            controller: _search,
                            onChanged: (_) => setState(() {}),
                            enabled: !controller.isInitializing,
                          );
                          final sort = _SortToggle(
                            byName: _sortByName,
                            onChanged: (value) =>
                                setState(() => _sortByName = value),
                          );
                          if (constraints.maxWidth < 520) {
                            return Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: [
                                search,
                                const SizedBox(height: 10),
                                Align(
                                  alignment: Alignment.centerRight,
                                  child: sort,
                                ),
                              ],
                            );
                          }
                          return Row(
                            children: [
                              Expanded(
                                child: Align(
                                  alignment: Alignment.centerLeft,
                                  child: search,
                                ),
                              ),
                              const SizedBox(width: 12),
                              sort,
                            ],
                          );
                        },
                      ),
                      if (categories.length > 1) ...[
                        const SizedBox(height: 12),
                        SingleChildScrollView(
                          scrollDirection: Axis.horizontal,
                          child: Row(
                            children: [
                              _CategoryPill(
                                label: '全部',
                                count: all.length,
                                active: _category == 'all',
                                onTap: () => setState(() => _category = 'all'),
                              ),
                              for (final entry in categories) ...[
                                const SizedBox(width: 6),
                                _CategoryPill(
                                  label: entry.label,
                                  count: entry.count,
                                  active: _category == entry.key,
                                  onTap: () => setState(() {
                                    _category = _category == entry.key
                                        ? 'all'
                                        : entry.key;
                                  }),
                                ),
                              ],
                            ],
                          ),
                        ),
                      ],
                      const SizedBox(height: 8),
                    ],
                  ),
                ),
              ),
              if (controller.isInitializing)
                const SliverToBoxAdapter(
                  child: Padding(
                    padding: EdgeInsets.fromLTRB(26, 52, 26, 26),
                    child: Center(
                      child: Column(
                        children: [
                          SizedBox(
                            width: 18,
                            height: 18,
                            child: CircularProgressIndicator(
                              strokeWidth: 2,
                              color: _muted,
                            ),
                          ),
                          SizedBox(height: 12),
                          Text(
                            '正在整理标签…',
                            style: TextStyle(color: _muted, fontSize: 13),
                          ),
                        ],
                      ),
                    ),
                  ),
                )
              else if (sections.isEmpty)
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(26, 52, 26, 26),
                    child: Center(
                      child: Column(
                        children: [
                          const Icon(
                            Icons.sell_outlined,
                            size: 34,
                            color: _muted,
                          ),
                          const SizedBox(height: 12),
                          Text(
                            all.isEmpty ? '这个库里还没有标签。' : '没有匹配的标签。',
                            style: const TextStyle(color: _muted, fontSize: 13),
                          ),
                          if (term.isNotEmpty || _category != 'all') ...[
                            const SizedBox(height: 10),
                            TextButton(
                              onPressed: () => setState(() {
                                _search.clear();
                                _category = 'all';
                              }),
                              child: const Text('清除筛选'),
                            ),
                          ],
                          if (all.isEmpty) ...[
                            const SizedBox(height: 10),
                            TextButton(
                              key: const ValueKey<String>(
                                'tag-gallery-back-to-wall',
                              ),
                              onPressed: controller.goWall,
                              child: const Text('回到图片墙'),
                            ),
                          ],
                        ],
                      ),
                    ),
                  ),
                )
              else
                for (final section in sections) ...[
                  SliverToBoxAdapter(
                    child: Padding(
                      padding: const EdgeInsets.fromLTRB(26, 18, 26, 10),
                      child: Row(
                        children: [
                          Text(
                            section.label,
                            style: const TextStyle(
                              color: _text,
                              fontSize: 13,
                              fontWeight: FontWeight.w600,
                            ),
                          ),
                          const SizedBox(width: 10),
                          const Expanded(
                            child: Divider(height: 1, color: _border),
                          ),
                          const SizedBox(width: 10),
                          Text(
                            '${_formatCount(section.entries.length)} 个',
                            style: const TextStyle(
                              color: _muted,
                              fontSize: 10.5,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                  SliverPadding(
                    padding: const EdgeInsets.symmetric(horizontal: 26),
                    sliver: SliverGrid(
                      gridDelegate:
                          const SliverGridDelegateWithMaxCrossAxisExtent(
                            maxCrossAxisExtent: 280,
                            childAspectRatio: 0.85,
                            mainAxisSpacing: 14,
                            crossAxisSpacing: 14,
                          ),
                      delegate: SliverChildBuilderDelegate((context, index) {
                        final facet = section.entries[index];
                        return GalleryCoverCard(
                          imagePath: firstExistingImagePath(<String?>[
                            facet.coverThumb,
                            facet.coverPath,
                          ]),
                          label: _displayTag(facet.name),
                          meta: '${facet.count} 张',
                          badge: _categoryLabel(facet.category),
                          onTap: () => controller.goTag(facet.name),
                        );
                      }, childCount: section.entries.length),
                    ),
                  ),
                ],
              const SliverToBoxAdapter(child: SizedBox(height: 28)),
            ],
          ),
        );
      },
    );
  }
}

class _CategoryData {
  const _CategoryData(this.key, this.label, this.count);

  final String key;
  final String label;
  final int count;
}

List<_CategoryData> _collectCategories(List<TagFacetDto> facets) {
  final counts = <String, int>{};
  for (final facet in facets) {
    final key = _categoryKey(facet.category);
    counts[key] = (counts[key] ?? 0) + 1;
  }
  final keys = counts.keys.toList()
    ..sort((a, b) {
      final ai = _categoryOrder.indexOf(a);
      final bi = _categoryOrder.indexOf(b);
      return (ai < 0 ? 99 : ai).compareTo(bi < 0 ? 99 : bi);
    });
  return [
    for (final key in keys)
      _CategoryData(
        key,
        key == 'other' ? '其他' : (_categoryLabels[key] ?? key),
        counts[key]!,
      ),
  ];
}

List<_TagSection> _groupByCategory(List<TagFacetDto> facets) {
  final map = <String, List<TagFacetDto>>{};
  for (final facet in facets) {
    map.putIfAbsent(_categoryKey(facet.category), () => []).add(facet);
  }
  final keys = map.keys.toList()
    ..sort((a, b) {
      final ai = _categoryOrder.indexOf(a);
      final bi = _categoryOrder.indexOf(b);
      final rank = (ai < 0 ? 99 : ai).compareTo(bi < 0 ? 99 : bi);
      if (rank != 0) return rank;
      return map[b]!.length.compareTo(map[a]!.length);
    });
  return [
    for (final key in keys)
      _TagSection(
        key,
        key == 'other' ? '其他' : (_categoryLabels[key] ?? key),
        map[key]!,
      ),
  ];
}

class _TagSection {
  const _TagSection(this.key, this.label, this.entries);

  final String key;
  final String label;
  final List<TagFacetDto> entries;
}

class _SearchField extends StatelessWidget {
  const _SearchField({
    required this.controller,
    required this.onChanged,
    required this.enabled,
  });

  final TextEditingController controller;
  final ValueChanged<String> onChanged;
  final bool enabled;

  @override
  Widget build(BuildContext context) {
    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 460),
      child: TextField(
        controller: controller,
        enabled: enabled,
        onChanged: onChanged,
        style: const TextStyle(color: _text, fontSize: 12.5),
        cursorColor: _accent,
        decoration: InputDecoration(
          isDense: true,
          hintText: '筛选标签、角色、作品…',
          hintStyle: const TextStyle(color: _muted, fontSize: 12.5),
          prefixIcon: const Icon(Icons.search, size: 16, color: _muted),
          prefixIconConstraints: const BoxConstraints(minWidth: 38),
          suffixIcon: controller.text.isEmpty
              ? null
              : IconButton(
                  onPressed: () {
                    controller.clear();
                    onChanged('');
                  },
                  icon: const Icon(Icons.close, size: 15),
                  color: _muted,
                  splashRadius: 14,
                  tooltip: '清除',
                ),
          filled: true,
          fillColor: _surface,
          contentPadding: const EdgeInsets.symmetric(vertical: 11),
          border: OutlineInputBorder(
            borderRadius: BorderRadius.circular(10),
            borderSide: const BorderSide(color: _border),
          ),
          enabledBorder: OutlineInputBorder(
            borderRadius: BorderRadius.circular(10),
            borderSide: const BorderSide(color: _border),
          ),
          focusedBorder: OutlineInputBorder(
            borderRadius: BorderRadius.circular(10),
            borderSide: BorderSide(color: _accent.withValues(alpha: 0.7)),
          ),
        ),
      ),
    );
  }
}

class _SortToggle extends StatelessWidget {
  const _SortToggle({required this.byName, required this.onChanged});

  final bool byName;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(2),
      decoration: BoxDecoration(
        color: _surface,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: _border),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          _Segment(
            label: '按张数',
            active: !byName,
            onTap: () => onChanged(false),
          ),
          _Segment(label: '按名称', active: byName, onTap: () => onChanged(true)),
        ],
      ),
    );
  }
}

class _Segment extends StatelessWidget {
  const _Segment({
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
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
        decoration: BoxDecoration(
          color: active ? _accent.withValues(alpha: 0.17) : Colors.transparent,
          borderRadius: BorderRadius.circular(6),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: active ? _accent : _muted,
            fontSize: 10.5,
            fontWeight: active ? FontWeight.w600 : FontWeight.w400,
          ),
        ),
      ),
    );
  }
}

class _CategoryPill extends StatelessWidget {
  const _CategoryPill({
    required this.label,
    required this.count,
    required this.active,
    required this.onTap,
  });

  final String label;
  final int count;
  final bool active;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(999),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        decoration: BoxDecoration(
          color: active ? _accent.withValues(alpha: 0.16) : _surface,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(
            color: active ? _accent.withValues(alpha: 0.45) : _border,
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              label,
              style: TextStyle(
                color: active ? _accent : _muted,
                fontSize: 10.5,
                fontWeight: active ? FontWeight.w600 : FontWeight.w400,
              ),
            ),
            const SizedBox(width: 5),
            Text(
              '$count',
              style: TextStyle(
                color: active
                    ? _accent
                    : KanalibColors.muted.withValues(alpha: 0.55),
                fontSize: 9.5,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Shared cover card used by the tag and bucket overview grids.
class GalleryCoverCard extends StatefulWidget {
  const GalleryCoverCard({
    super.key,
    required this.label,
    required this.meta,
    required this.onTap,
    this.imagePath,
    this.badge,
  });

  final String label;
  final String meta;
  final VoidCallback onTap;
  final String? imagePath;
  final String? badge;

  @override
  State<GalleryCoverCard> createState() => _GalleryCoverCardState();
}

class _GalleryCoverCardState extends State<GalleryCoverCard> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: AnimatedScale(
        scale: _hovered ? 1.03 : 1,
        duration: const Duration(milliseconds: 180),
        curve: Curves.easeOutCubic,
        child: Material(
          color: _surface,
          borderRadius: BorderRadius.circular(12),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            onTap: widget.onTap,
            child: AnimatedContainer(
              duration: const Duration(milliseconds: 180),
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(12),
                border: Border.all(
                  color: _hovered ? _accent.withValues(alpha: 0.55) : _border,
                ),
                boxShadow: _hovered
                    ? const <BoxShadow>[
                        BoxShadow(
                          color: Color(0x99000000),
                          blurRadius: 22,
                          offset: Offset(0, 10),
                        ),
                      ]
                    : null,
              ),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(11),
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    ColoredBox(color: _surfaceHigh),
                    if (widget.imagePath != null &&
                        widget.imagePath!.isNotEmpty)
                      Image(
                        image: ResizeImage(
                          FileImage(File(widget.imagePath!)),
                          width: 640,
                        ),
                        fit: BoxFit.cover,
                        gaplessPlayback: true,
                        filterQuality: FilterQuality.medium,
                        errorBuilder: (context, error, stackTrace) =>
                            const _CoverFallback(),
                      )
                    else
                      const _CoverFallback(),
                    const DecoratedBox(
                      decoration: BoxDecoration(
                        gradient: LinearGradient(
                          begin: Alignment.topCenter,
                          end: Alignment.bottomCenter,
                          colors: [
                            Color(0x00000000),
                            Color(0x40000000),
                            Color(0xE6000000),
                          ],
                          stops: [0.36, 0.62, 1],
                        ),
                      ),
                    ),
                    if (widget.badge != null)
                      Positioned(
                        top: 9,
                        left: 9,
                        child: Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 7,
                            vertical: 3,
                          ),
                          decoration: BoxDecoration(
                            color: KanalibColors.surface.withValues(alpha: 0.8),
                            borderRadius: BorderRadius.circular(999),
                            border: Border.all(
                              color: KanalibColors.hairlineStrong,
                            ),
                          ),
                          child: Text(
                            widget.badge!,
                            style: const TextStyle(
                              color: KanalibColors.ink,
                              fontSize: 9,
                              fontWeight: FontWeight.w500,
                            ),
                          ),
                        ),
                      ),
                    Positioned(
                      left: 13,
                      right: 13,
                      bottom: 13,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Text(
                            widget.label,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(
                              color: KanalibColors.ink,
                              fontSize: 17,
                              fontWeight: FontWeight.w700,
                              height: 1.12,
                              shadows: <Shadow>[
                                Shadow(
                                  blurRadius: 10,
                                  color: Color(0xCC000000),
                                ),
                              ],
                            ),
                          ),
                          const SizedBox(height: 4),
                          Text(
                            widget.meta,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(
                              color: KanalibColors.muted,
                              fontSize: 10.5,
                              fontWeight: FontWeight.w500,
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
    );
  }
}

String _formatCount(int value) {
  final digits = value.toString();
  final buffer = StringBuffer();
  for (var index = 0; index < digits.length; index++) {
    if (index > 0 && (digits.length - index) % 3 == 0) buffer.write(',');
    buffer.write(digits[index]);
  }
  return buffer.toString();
}

class _CoverFallback extends StatelessWidget {
  const _CoverFallback();

  @override
  Widget build(BuildContext context) {
    return const DecoratedBox(
      decoration: BoxDecoration(
        gradient: LinearGradient(
          colors: [KanalibColors.elevated, KanalibColors.surface],
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
        ),
      ),
      child: Center(
        child: Icon(
          Icons.sell_outlined,
          size: 24,
          color: KanalibColors.muted,
        ),
      ),
    );
  }
}

String _displayTag(String name) {
  final value = name
      .replaceAll(RegExp(r'_+'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  return value.isEmpty ? name : value;
}

String _categoryKey(String category) => category.isEmpty ? 'other' : category;

String _categoryLabel(String category) =>
    _categoryLabels[_categoryKey(category)] ?? category;
