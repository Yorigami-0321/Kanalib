import 'dart:async';
import 'dart:io';

import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';
import '../wall/image_paths.dart';
import 'dedup_format.dart';
import 'web_parity_format.dart';

const Color _canvas = Color(0xFF070707);
const Color _surface = Color(0xFF0C0C0C);
const Color _elevated = Color(0xFF161616);
const Color _ink = Color(0xFFF7F4EE);
const Color _muted = Color(0xFF8F8F92);
const Color _hairline = Color(0x17F7F4EE);

/// Anchor-based similar-image browser opened from context menus and Inspector.
class SimilarView extends StatefulWidget {
  const SimilarView({
    super.key,
    required this.controller,
    required this.anchor,
    this.enableWindowChrome = false,
  });

  final AppController controller;
  final WallItemDto anchor;
  final bool enableWindowChrome;

  @override
  State<SimilarView> createState() => _SimilarViewState();
}

class _SimilarViewState extends State<SimilarView> {
  List<SimilarMatchDto> _matches = const <SimilarMatchDto>[];
  int _threshold = 12;
  bool _loading = false;
  String? _error;
  int _generation = 0;
  Timer? _thresholdTimer;

  AppController get _controller => widget.controller;

  @override
  void initState() {
    super.initState();
    unawaited(_load(resolveThreshold: true));
  }

  @override
  void dispose() {
    _thresholdTimer?.cancel();
    super.dispose();
  }

  Future<void> _load({bool resolveThreshold = false}) async {
    final generation = ++_generation;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      if (resolveThreshold) {
        final summary = await _controller.backend.getDedupSummary(
          kind: 'similar',
        );
        if (!mounted || generation != _generation) return;
        _threshold = summary.similarThreshold.clamp(0, 32);
      }
      final matches = await _controller.backend.findSimilar(
        anchorPath: widget.anchor.path,
        threshold: _threshold,
        limit: 120,
      );
      if (!mounted || generation != _generation) return;
      setState(() {
        _matches = matches;
        _loading = false;
      });
    } catch (error) {
      if (!mounted || generation != _generation) return;
      setState(() {
        _loading = false;
        _error = '$error';
      });
    }
  }

  void _onThresholdChanged(double value) {
    final next = value.round().clamp(0, 32);
    if (next == _threshold) return;
    setState(() => _threshold = next);
    _thresholdTimer?.cancel();
    _thresholdTimer = Timer(const Duration(milliseconds: 300), () {
      if (mounted) unawaited(_load());
    });
  }

  void _openDetail(WallItemDto item) {
    _controller.closeSimilar();
    _controller.openDetailItem(item);
  }

  void _openCompare(SimilarMatchDto match) {
    _controller.openCompare(
      <WallItemDto>[widget.anchor, match.item],
      keepSimilar: true,
    );
  }

  @override
  Widget build(BuildContext context) {
    return Container(
      key: const ValueKey<String>('similar-view'),
      color: _canvas,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          _SimilarTopBar(
            anchor: widget.anchor,
            threshold: _threshold,
            matchCount: _matches.length,
            enableWindowChrome: widget.enableWindowChrome,
            onThresholdChanged: _onThresholdChanged,
            onClose: _controller.closeSimilar,
          ),
          if (_loading && _matches.isNotEmpty)
            const LinearProgressIndicator(
              key: ValueKey<String>('similar-requery-progress'),
              minHeight: 1.5,
              backgroundColor: Colors.transparent,
              color: KanalibColors.accent,
            ),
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
            child: _loading && _matches.isEmpty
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
                : _matches.isEmpty
                ? const _SimilarEmpty()
                : LayoutBuilder(
                    builder: (context, constraints) {
                      final columns = (constraints.maxWidth / 218)
                          .floor()
                          .clamp(2, 7);
                      return GridView.builder(
                        key: const ValueKey<String>('similar-grid'),
                        padding: const EdgeInsets.fromLTRB(18, 16, 18, 24),
                        gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                          crossAxisCount: columns,
                          mainAxisSpacing: 11,
                          crossAxisSpacing: 11,
                          childAspectRatio: 0.82,
                        ),
                        itemCount: _matches.length,
                        itemBuilder: (context, index) {
                          final match = _matches[index];
                          return _SimilarCard(
                            match: match,
                            onOpen: () => _openDetail(match.item),
                            onCompare: () => _openCompare(match),
                          );
                        },
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}

class _SimilarTopBar extends StatelessWidget {
  const _SimilarTopBar({
    required this.anchor,
    required this.threshold,
    required this.matchCount,
    required this.enableWindowChrome,
    required this.onThresholdChanged,
    required this.onClose,
  });

  final WallItemDto anchor;
  final int threshold;
  final int matchCount;
  final bool enableWindowChrome;
  final ValueChanged<double> onThresholdChanged;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final right = enableWindowChrome ? 168.0 : 18.0;
    final thumb = firstExistingImagePath(<String?>[
      anchor.thumb512,
      anchor.thumb256,
      anchor.path,
    ]);
    final title = anchor.title.trim().isEmpty
        ? fileNameOf(anchor.path)
        : anchor.title;
    return Container(
      padding: EdgeInsets.fromLTRB(18, 12, right, 11),
      decoration: const BoxDecoration(
        color: _surface,
        border: Border(bottom: BorderSide(color: _hairline)),
      ),
      child: Wrap(
        spacing: 12,
        runSpacing: 8,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: <Widget>[
          ClipRRect(
            borderRadius: BorderRadius.circular(7),
            child: SizedBox(
              width: 38,
              height: 38,
              child: thumb.isEmpty
                  ? const ColoredBox(
                      color: _elevated,
                      child: Icon(
                        Icons.image_search_rounded,
                        size: 18,
                        color: _muted,
                      ),
                    )
                  : Image.file(
                      File(thumb),
                      fit: BoxFit.cover,
                      cacheWidth: 160,
                      gaplessPlayback: true,
                      errorBuilder: (context, error, stack) => const ColoredBox(
                        color: _elevated,
                        child: Icon(
                          Icons.broken_image_outlined,
                          size: 18,
                          color: _muted,
                        ),
                      ),
                    ),
            ),
          ),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 260),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                const Text(
                  '查找相似图',
                  style: TextStyle(
                    color: _ink,
                    fontSize: 13.5,
                    fontWeight: FontWeight.w700,
                  ),
                ),
                Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(color: _muted, fontSize: 10.5),
                ),
              ],
            ),
          ),
          const Text(
            'pHash 距离',
            style: TextStyle(
              color: _muted,
              fontSize: 10.5,
              fontWeight: FontWeight.w600,
            ),
          ),
          SizedBox(
            width: 200,
            child: SliderTheme(
              data: SliderTheme.of(context).copyWith(
                trackHeight: 3,
                activeTrackColor: KanalibColors.accent,
                inactiveTrackColor: _ink.withValues(alpha: 0.14),
                thumbColor: _ink,
                overlayShape: const RoundSliderOverlayShape(overlayRadius: 12),
                thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 6),
              ),
              child: Slider(
                key: const ValueKey<String>('similar-threshold-slider'),
                min: 0,
                max: 32,
                divisions: 32,
                value: threshold.toDouble().clamp(0, 32),
                onChanged: onThresholdChanged,
              ),
            ),
          ),
          SizedBox(
            width: 28,
            child: Text(
              '$threshold',
              textAlign: TextAlign.center,
              style: const TextStyle(
                color: _ink,
                fontSize: 12,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
          Text(
            '$matchCount 个匹配',
            key: const ValueKey<String>('similar-match-count'),
            style: const TextStyle(color: _muted, fontSize: 11),
          ),
          InkWell(
            key: const ValueKey<String>('similar-close'),
            onTap: onClose,
            borderRadius: BorderRadius.circular(7),
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
              decoration: BoxDecoration(
                color: _ink.withValues(alpha: 0.09),
                borderRadius: BorderRadius.circular(7),
                border: Border.all(color: _hairline),
              ),
              child: const Text(
                '关闭 (Esc)',
                style: TextStyle(
                  color: _ink,
                  fontSize: 10.5,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _SimilarCard extends StatefulWidget {
  const _SimilarCard({
    required this.match,
    required this.onOpen,
    required this.onCompare,
  });

  final SimilarMatchDto match;
  final VoidCallback onOpen;
  final VoidCallback onCompare;

  @override
  State<_SimilarCard> createState() => _SimilarCardState();
}

class _SimilarCardState extends State<_SimilarCard> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final item = widget.match.item;
    final path = firstExistingImagePath(<String?>[
      item.thumb512,
      item.thumb256,
      item.path,
    ]);
    final title = item.title.trim().isEmpty
        ? fileNameOf(item.path)
        : item.title;
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        key: ValueKey<String>('similar-match-${item.id}'),
        behavior: HitTestBehavior.opaque,
        onTap: widget.onOpen,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 140),
          curve: Curves.easeOutCubic,
          decoration: BoxDecoration(
            color: _elevated,
            borderRadius: BorderRadius.circular(10),
            border: Border.all(
              color: _hovered
                  ? KanalibColors.accent.withValues(alpha: 0.7)
                  : _hairline,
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
                    child: Icon(Icons.image_outlined, color: _muted, size: 26),
                  ),
                )
              else
                Image.file(
                  File(path),
                  fit: BoxFit.cover,
                  cacheWidth: 480,
                  gaplessPlayback: true,
                  errorBuilder: (context, error, stack) => const ColoredBox(
                    color: Color(0xFF101012),
                    child: Center(
                      child: Icon(
                        Icons.broken_image_outlined,
                        color: _muted,
                        size: 24,
                      ),
                    ),
                  ),
                ),
              const Positioned(
                left: 0,
                right: 0,
                bottom: 0,
                height: 72,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      begin: Alignment.topCenter,
                      end: Alignment.bottomCenter,
                      colors: <Color>[Color(0x00000000), Color(0xE6070707)],
                    ),
                  ),
                ),
              ),
              Positioned(
                top: 8,
                left: 8,
                child: Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 7,
                    vertical: 3,
                  ),
                  decoration: BoxDecoration(
                    color: const Color(0xD9070707),
                    borderRadius: BorderRadius.circular(5),
                    border: Border.all(
                      color: KanalibColors.star.withValues(alpha: 0.46),
                    ),
                  ),
                  child: Text(
                    '距离 ${widget.match.distance}',
                    key: ValueKey<String>(
                      'similar-distance-${widget.match.item.id}',
                    ),
                    style: const TextStyle(
                      color: KanalibColors.star,
                      fontSize: 9.5,
                      fontWeight: FontWeight.w700,
                    ),
                  ),
                ),
              ),
              Positioned(
                top: 7,
                right: 7,
                child: AnimatedOpacity(
                  duration: const Duration(milliseconds: 130),
                  opacity: _hovered ? 1 : 0.72,
                  child: InkWell(
                    key: ValueKey<String>(
                      'similar-compare-${widget.match.item.id}',
                    ),
                    onTap: widget.onCompare,
                    borderRadius: BorderRadius.circular(6),
                    child: Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 7,
                        vertical: 4,
                      ),
                      decoration: BoxDecoration(
                        color: const Color(0xE6070707),
                        borderRadius: BorderRadius.circular(6),
                        border: Border.all(color: _ink.withValues(alpha: 0.26)),
                      ),
                      child: const Row(
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          Icon(Icons.compare_rounded, size: 11, color: _ink),
                          SizedBox(width: 3),
                          Text(
                            '对比',
                            style: TextStyle(
                              color: _ink,
                              fontSize: 9.5,
                              fontWeight: FontWeight.w700,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
              Positioned(
                left: 9,
                right: 9,
                bottom: 8,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        color: _ink,
                        fontSize: 11,
                        fontWeight: FontWeight.w600,
                        shadows: <Shadow>[
                          Shadow(color: Color(0xCC000000), blurRadius: 8),
                        ],
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      '${item.width} × ${item.height} · '
                      '${formatBytes(item.bytes)}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        color: _muted,
                        fontSize: 9.5,
                        shadows: <Shadow>[
                          Shadow(color: Color(0xCC000000), blurRadius: 8),
                        ],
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

class _SimilarEmpty extends StatelessWidget {
  const _SimilarEmpty();

  @override
  Widget build(BuildContext context) {
    return const Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Icon(Icons.image_search_rounded, size: 36, color: _muted),
          SizedBox(height: 10),
          Text('当前阈值下没有相似图片。', style: TextStyle(color: _muted, fontSize: 12.5)),
          SizedBox(height: 4),
          Text(
            '提高 pHash 距离阈值可扩大匹配范围。',
            style: TextStyle(color: _muted, fontSize: 10.5),
          ),
        ],
      ),
    );
  }
}
