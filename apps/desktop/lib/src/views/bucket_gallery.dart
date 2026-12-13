import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';
import '../wall/image_paths.dart';
import 'tag_gallery.dart' show GalleryCoverCard;

const _background = KanalibColors.canvas;
const _surface = KanalibColors.surface;
const _border = KanalibColors.hairline;
const _accent = KanalibColors.accent;
const _muted = KanalibColors.muted;
const _text = KanalibColors.ink;

enum BucketGalleryKind { ratings, groups, favorites }

/// Reusable overview grid for ratings, groups and favorites.
class BucketGallery extends StatefulWidget {
  const BucketGallery({
    super.key,
    required this.controller,
    required this.kind,
    this.entries,
    this.title,
    this.subtitle,
    this.emptyText,
    this.onOpen,
  });

  final AppController controller;
  final BucketGalleryKind kind;
  final List<BucketFacetDto>? entries;
  final String? title;
  final String? subtitle;
  final String? emptyText;
  final void Function(BucketFacetDto bucket)? onOpen;

  @override
  State<BucketGallery> createState() => _BucketGalleryState();
}

class _BucketGalleryState extends State<BucketGallery> {
  final TextEditingController _search = TextEditingController();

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
        final summary = controller.summary;
        final all = widget.entries ?? _defaultEntries(widget.kind, summary);
        final term = _search.text.trim().toLowerCase();
        final filtered = term.isEmpty
            ? all
            : all
                  .where(
                    (entry) =>
                        entry.label.toLowerCase().contains(term) ||
                        entry.key.toLowerCase().contains(term),
                  )
                  .toList();
        final title = widget.title ?? _defaultTitle(widget.kind);
        final showTools = all.length > 12 || term.isNotEmpty;

        return ColoredBox(
          color: _background,
          child: CustomScrollView(
            key: const PageStorageKey<String>('bucket-gallery-scroll'),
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
                          Text(
                            title,
                            style: const TextStyle(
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
                                  : widget.subtitle ?? '${all.length} 项',
                              style: const TextStyle(
                                color: _muted,
                                fontSize: 12,
                              ),
                            ),
                          ),
                        ],
                      ),
                      if (showTools) ...[
                        const SizedBox(height: 16),
                        ConstrainedBox(
                          constraints: const BoxConstraints(maxWidth: 460),
                          child: TextField(
                            controller: _search,
                            onChanged: (_) => setState(() {}),
                            style: const TextStyle(
                              color: _text,
                              fontSize: 12.5,
                            ),
                            cursorColor: _accent,
                            decoration: InputDecoration(
                              isDense: true,
                              hintText: '筛选$title…',
                              hintStyle: const TextStyle(
                                color: _muted,
                                fontSize: 12.5,
                              ),
                              prefixIcon: const Icon(
                                Icons.search,
                                size: 16,
                                color: _muted,
                              ),
                              prefixIconConstraints: const BoxConstraints(
                                minWidth: 38,
                              ),
                              suffixIcon: term.isEmpty
                                  ? null
                                  : IconButton(
                                      onPressed: () {
                                        _search.clear();
                                        setState(() {});
                                      },
                                      icon: const Icon(Icons.close, size: 15),
                                      color: _muted,
                                      splashRadius: 14,
                                      tooltip: '清除',
                                    ),
                              filled: true,
                              fillColor: _surface,
                              contentPadding: const EdgeInsets.symmetric(
                                vertical: 11,
                              ),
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
                                borderSide: BorderSide(
                                  color: _accent.withValues(alpha: 0.7),
                                ),
                              ),
                            ),
                          ),
                        ),
                        if (term.isNotEmpty) ...[
                          const SizedBox(height: 8),
                          Text(
                            '匹配 ${filtered.length} 项',
                            style: const TextStyle(
                              color: _muted,
                              fontSize: 10.5,
                            ),
                          ),
                        ],
                      ],
                      const SizedBox(height: 14),
                    ],
                  ),
                ),
              ),
              if (controller.isInitializing)
                const SliverToBoxAdapter(
                  child: Padding(
                    padding: EdgeInsets.fromLTRB(26, 48, 26, 26),
                    child: Center(
                      child: Text(
                        '正在整理整个库…',
                        style: TextStyle(color: _muted, fontSize: 13),
                      ),
                    ),
                  ),
                )
              else if (filtered.isEmpty)
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(26, 48, 26, 26),
                    child: Center(
                      child: Column(
                        children: [
                          Icon(
                            widget.kind == BucketGalleryKind.favorites
                                ? Icons.favorite_border_rounded
                                : Icons.folder_copy_outlined,
                            size: 34,
                            color: _muted,
                          ),
                          const SizedBox(height: 12),
                          Text(
                            term.isNotEmpty
                                ? '没有匹配的$title。'
                                : widget.emptyText ??
                                      _defaultEmpty(widget.kind),
                            style: const TextStyle(color: _muted, fontSize: 13),
                          ),
                          const SizedBox(height: 10),
                          if (term.isNotEmpty)
                            TextButton(
                              onPressed: () {
                                _search.clear();
                                setState(() {});
                              },
                              child: const Text('清除筛选'),
                            )
                          else
                            TextButton(
                              onPressed: controller.goWall,
                              child: const Text('回到图片墙'),
                            ),
                        ],
                      ),
                    ),
                  ),
                )
              else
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
                      final entry = filtered[index];
                      return GalleryCoverCard(
                        imagePath: _coverPath(entry),
                        label: entry.label,
                        meta: '${entry.count} 张',
                        onTap: () => _open(entry),
                      );
                    }, childCount: filtered.length),
                  ),
                ),
              const SliverToBoxAdapter(child: SizedBox(height: 28)),
            ],
          ),
        );
      },
    );
  }

  void _open(BucketFacetDto entry) {
    final callback = widget.onOpen;
    if (callback != null) {
      callback(entry);
      return;
    }
    switch (widget.kind) {
      case BucketGalleryKind.ratings:
        widget.controller.goRating(entry.key);
        break;
      case BucketGalleryKind.groups:
        widget.controller.goGroup(entry.key);
        break;
      case BucketGalleryKind.favorites:
        widget.controller.goFav();
        break;
    }
  }

  String _coverPath(BucketFacetDto entry) {
    final candidates = <String?>[entry.coverThumb];
    for (final item in widget.controller.items) {
      final matches = switch (widget.kind) {
        BucketGalleryKind.ratings => item.rating == entry.key,
        BucketGalleryKind.groups => item.group == entry.key,
        BucketGalleryKind.favorites => item.favorite,
      };
      if (!matches) continue;
      candidates.addAll(<String?>[item.thumb512, item.thumb256, item.path]);
      break;
    }
    return firstExistingImagePath(candidates);
  }
}

List<BucketFacetDto> _defaultEntries(
  BucketGalleryKind kind,
  LibrarySummaryDto? summary,
) {
  if (summary == null) return const <BucketFacetDto>[];
  switch (kind) {
    case BucketGalleryKind.ratings:
      return summary.ratingCounts.where((entry) => entry.count > 0).toList();
    case BucketGalleryKind.groups:
      return summary.groupFacets.where((entry) => entry.count > 0).toList();
    case BucketGalleryKind.favorites:
      if (summary.favoriteCount <= 0) return const <BucketFacetDto>[];
      return [
        BucketFacetDto(key: 'fav', label: '全部收藏', count: summary.favoriteCount),
      ];
  }
}

String _defaultTitle(BucketGalleryKind kind) => switch (kind) {
  BucketGalleryKind.ratings => '分级',
  BucketGalleryKind.groups => '分组',
  BucketGalleryKind.favorites => '收藏',
};

String _defaultEmpty(BucketGalleryKind kind) => switch (kind) {
  BucketGalleryKind.ratings => '还没有分级内容。',
  BucketGalleryKind.groups => '还没有可浏览的分组。',
  BucketGalleryKind.favorites => '还没有收藏的图片。',
};
