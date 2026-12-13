import 'dart:math' as math;
import 'dart:ui' show Size;

import '../rust/api/types.dart';

/// A rectangle in world or screen coordinates.
class TileRect {
  const TileRect({
    required this.x,
    required this.y,
    required this.w,
    required this.h,
  });

  const TileRect.zero() : x = 0, y = 0, w = 0, h = 0;

  final double x;
  final double y;
  final double w;
  final double h;

  double get right => x + w;
  double get bottom => y + h;
  double get centerX => x + w / 2;
  double get centerY => y + h / 2;
  bool get isEmpty => w <= 0 || h <= 0;

  bool contains(double px, double py) =>
      px >= x && px <= right && py >= y && py <= bottom;

  bool overlaps(TileRect other) =>
      x < other.right &&
      right > other.x &&
      y < other.bottom &&
      bottom > other.y;

  TileRect translate(double dx, double dy) =>
      TileRect(x: x + dx, y: y + dy, w: w, h: h);

  TileRect inflate(double delta) =>
      TileRect(x: x - delta, y: y - delta, w: w + delta * 2, h: h + delta * 2);

  TileRect copyWith({double? x, double? y, double? w, double? h}) =>
      TileRect(x: x ?? this.x, y: y ?? this.y, w: w ?? this.w, h: h ?? this.h);

  @override
  int get hashCode => Object.hash(x, y, w, h);

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is TileRect &&
          other.x == x &&
          other.y == y &&
          other.w == w &&
          other.h == h;

  @override
  String toString() => 'TileRect($x, $y, $w, $h)';
}

/// Geometry for the focused-card lift.
///
/// The card scales around its current center, then the center is clamped so the
/// enlarged card stays inside [viewport]. [progress] animates between the resting
/// rect and the final focused rect.
class FocusCardTransform {
  const FocusCardTransform({
    required this.rect,
    required this.scale,
    required this.progress,
    required this.dimOpacity,
  });

  final TileRect rect;
  final double scale;
  final double progress;
  final double dimOpacity;
}

/// Computes the lifted-card rect without reflowing the surrounding wall.
FocusCardTransform focusCardTransform(
  TileRect base,
  Size viewport, {
  double progress = 1,
  double maxScale = 1.9,
  double inset = 28,
  double bottomInset = 28,
  double leftInset = 0,
  double dimOpacity = 0.34,
}) {
  final t = progress.clamp(0.0, 1.0).toDouble();
  if (base.isEmpty || viewport.isEmpty) {
    return FocusCardTransform(rect: base, scale: 1, progress: t, dimOpacity: 0);
  }
  final safeLeft = math.max(0.0, leftInset);
  final availableW = math.max(1.0, viewport.width - safeLeft - inset * 2);
  final availableH = math.max(1.0, viewport.height - inset - bottomInset);
  final fitScale = math.min(
    maxScale,
    math.min(availableW / base.w, availableH / base.h),
  );
  final targetScale = math.max(1.0, fitScale);
  final targetW = base.w * targetScale;
  final targetH = base.h * targetScale;
  final minCenterX = safeLeft + inset + targetW / 2;
  final maxCenterX = viewport.width - inset - targetW / 2;
  final minCenterY = inset + targetH / 2;
  final maxCenterY = viewport.height - bottomInset - targetH / 2;
  final targetCenterX = minCenterX <= maxCenterX
      ? base.centerX.clamp(minCenterX, maxCenterX).toDouble()
      : safeLeft + (viewport.width - safeLeft) / 2;
  final targetCenterY = minCenterY <= maxCenterY
      ? base.centerY.clamp(minCenterY, maxCenterY).toDouble()
      : viewport.height / 2;
  final centerX = base.centerX + (targetCenterX - base.centerX) * t;
  final centerY = base.centerY + (targetCenterY - base.centerY) * t;
  final scale = 1 + (targetScale - 1) * t;
  final w = base.w * scale;
  final h = base.h * scale;
  return FocusCardTransform(
    rect: TileRect(x: centerX - w / 2, y: centerY - h / 2, w: w, h: h),
    scale: scale,
    progress: t,
    dimOpacity: dimOpacity * t,
  );
}

/// One laid-out wall item.
class LaidTile {
  const LaidTile({
    required this.item,
    required this.index,
    required this.rect,
    required this.cellKey,
    this.cellB,
    this.cellC,
  });

  final WallItemDto item;
  final int index;
  final TileRect rect;

  /// Stable identity across pan/zoom and rebase.
  final String cellKey;
  final int? cellB;
  final int? cellC;

  LaidTile copyWith({TileRect? rect}) => LaidTile(
    item: item,
    index: index,
    rect: rect ?? this.rect,
    cellKey: cellKey,
    cellB: cellB,
    cellC: cellC,
  );
}

/// Options for the finite justified-rows layout.
class WorldOptions {
  const WorldOptions({
    required this.width,
    this.gap = 4,
    this.targetHeight = 268,
    this.includePartialRow = true,
    this.stretchPartialRow = false,
  });

  final double width;
  final double gap;
  final double targetHeight;

  /// Whether a trailing incomplete row participates in the layout.
  final bool includePartialRow;

  /// Whether the trailing partial row is stretched to the full width.
  final bool stretchPartialRow;
}

class WorldRow {
  const WorldRow({
    required this.start,
    required this.end,
    required this.y,
    required this.height,
    required this.ratioSum,
    required this.stretch,
  });

  final int start;
  final int end;
  final double y;
  final double height;
  final double ratioSum;
  final bool stretch;
}

class WorldGeometry {
  const WorldGeometry({required this.rows, required this.height});

  static const empty = WorldGeometry(rows: <WorldRow>[], height: 0);

  final List<WorldRow> rows;
  final double height;
}

class WorldRange {
  const WorldRange(this.start, this.end);

  final int start;
  final int end;

  int get length => end - start;
  bool get isEmpty => end <= start;

  @override
  int get hashCode => Object.hash(start, end);

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is WorldRange && other.start == start && other.end == end;
}

double _ratioOf(WallItemDto item) =>
    item.width > 0 && item.height > 0 ? item.width / item.height : 1;

double _gapOf(double value) => value.isFinite && value > 0 ? value : 0;

double _justifiedHeight(
  double ratioSum,
  int count,
  double width,
  double gap,
  double targetHeight,
) {
  final safeCount = math.max(1, count);
  final safeGap = _gapOf(gap);
  final available = math.max(1.0, width - safeGap * (safeCount - 1));
  final ratio = ratioSum.isFinite && ratioSum > 0
      ? ratioSum
      : safeCount.toDouble();
  final raw = available / ratio;
  if (!raw.isFinite || raw <= 0) return 1;
  return math.max(1.0, math.min(raw, math.max(1.0, targetHeight * 1.6)));
}

/// Measures row boundaries without materialising every tile.
WorldGeometry measureWorld(List<WallItemDto> items, WorldOptions options) {
  final width = options.width;
  final targetHeight = options.targetHeight;
  if (!width.isFinite ||
      width <= 0 ||
      !targetHeight.isFinite ||
      targetHeight <= 0) {
    return WorldGeometry.empty;
  }

  final gap = _gapOf(options.gap);
  final rows = <WorldRow>[];
  var start = 0;
  var ratioSum = 0.0;
  var count = 0;
  var y = 0.0;

  for (var index = 0; index < items.length; index += 1) {
    ratioSum += _ratioOf(items[index]);
    count += 1;
    if (ratioSum * targetHeight + gap * (count - 1) >= width) {
      final height = _justifiedHeight(
        ratioSum,
        count,
        width,
        gap,
        targetHeight,
      );
      rows.add(
        WorldRow(
          start: start,
          end: index + 1,
          y: y,
          height: height,
          ratioSum: ratioSum,
          stretch: true,
        ),
      );
      y += height + gap;
      start = index + 1;
      ratioSum = 0;
      count = 0;
    }
  }

  if (count > 0 && options.includePartialRow) {
    final stretch = options.stretchPartialRow;
    final height = stretch
        ? _justifiedHeight(ratioSum, count, width, gap, targetHeight)
        : math.max(1.0, targetHeight);
    rows.add(
      WorldRow(
        start: start,
        end: items.length,
        y: y,
        height: height,
        ratioSum: ratioSum,
        stretch: stretch,
      ),
    );
    y += height + gap;
  } else if (count > 0 && rows.isEmpty) {
    // A short first page must still have a non-zero height so onLoadMore fires.
    final safeHeight = math.max(1.0, targetHeight);
    rows.add(
      WorldRow(
        start: start,
        end: items.length,
        y: y,
        height: safeHeight,
        ratioSum: ratioSum,
        stretch: false,
      ),
    );
    y += safeHeight + gap;
  }

  return WorldGeometry(rows: rows, height: math.max(0.0, y - gap));
}

/// Materialises rows in `[from, to)`.
List<LaidTile> layoutWorldRange(
  List<WallItemDto> items,
  WorldOptions options,
  WorldGeometry geometry,
  int from,
  int to,
) {
  final width = options.width;
  final gap = _gapOf(options.gap);
  final tiles = <LaidTile>[];
  final first = math.max(0, from);
  final last = math.min(geometry.rows.length, to);
  for (var rowIndex = first; rowIndex < last; rowIndex += 1) {
    final row = geometry.rows[rowIndex];
    final count = row.end - row.start;
    final totalWidth = row.height * row.ratioSum + gap * (count - 1);
    var x = row.stretch ? math.max(0.0, (width - totalWidth) / 2) : 0.0;
    for (var index = row.start; index < row.end; index += 1) {
      final item = items[index];
      final tileWidth = row.height * _ratioOf(item);
      tiles.add(
        LaidTile(
          item: item,
          index: index,
          rect: TileRect(x: x, y: row.y, w: tileWidth, h: row.height),
          cellKey: 'flat:${index.toString().padLeft(5, '0')}:${item.id}',
        ),
      );
      x += tileWidth + gap;
    }
  }
  return tiles;
}

/// Binary-searches the visible row interval, including overscan.
WorldRange worldRowSlice(
  List<WorldRow> rows,
  double top,
  double bottom, {
  double overscan = 600,
}) {
  if (rows.isEmpty) return const WorldRange(0, 0);
  final minY = top - overscan;
  final maxY = bottom + overscan;
  var low = 0;
  var high = rows.length;
  while (low < high) {
    final mid = (low + high) >> 1;
    if (rows[mid].y + rows[mid].height < minY) {
      low = mid + 1;
    } else {
      high = mid;
    }
  }
  final start = low;
  var end = start;
  while (end < rows.length && rows[end].y <= maxY) {
    end += 1;
  }
  return WorldRange(start, end);
}

/// Binary-searches the visible tile interval, including overscan.
WorldRange visibleSlice(
  List<LaidTile> tiles,
  double top,
  double bottom, {
  double overscan = 600,
}) {
  if (tiles.isEmpty) return const WorldRange(0, 0);
  final minY = top - overscan;
  final maxY = bottom + overscan;
  var low = 0;
  var high = tiles.length;
  while (low < high) {
    final mid = (low + high) >> 1;
    if (tiles[mid].rect.y + tiles[mid].rect.h < minY) {
      low = mid + 1;
    } else {
      high = mid;
    }
  }
  final start = low;
  var end = start;
  while (end < tiles.length && tiles[end].rect.y <= maxY) {
    end += 1;
  }
  return WorldRange(start, end);
}

/// Quantises zoom for image-source selection (avoids per-frame srcset churn).
double quantizeScale(double zoom) {
  if (!zoom.isFinite || zoom <= 0) return 0.35;
  return zoom <= 0.58
      ? 0.35
      : zoom <= 0.9
      ? 0.7
      : zoom <= 1.3
      ? 1.0
      : 1.6;
}

/// Selects the image tier that should be requested at the current zoom.
String quantizeTier(double zoom) {
  if (!zoom.isFinite || zoom <= 0.9) return 't256';
  if (zoom <= 1.6) return 't512';
  return 'original';
}

/// Extra rows loaded above/below the viewport.
double overscanForZoom(double zoom, bool infinite) {
  if (infinite) return 900;
  return zoom < 0.65 ? 300 : 900;
}

/// Materialises the finite-world rows intersecting the viewport.
List<LaidTile> layoutWorldInView(
  List<WallItemDto> items,
  WorldOptions options,
  WorldGeometry geometry,
  TileRect view, {
  double overscan = 600,
}) {
  final rows = worldRowSlice(
    geometry.rows,
    view.y,
    view.bottom,
    overscan: overscan,
  );
  return layoutWorldRange(items, options, geometry, rows.start, rows.end);
}

/* ===== Infinite 2D cells ===== */

class CellSpec {
  const CellSpec({
    required this.items,
    this.seed = 7,
    required this.cellWidth,
    required this.cellHeight,
    this.gap = 4,
  });

  final List<WallItemDto> items;
  final int seed;
  final double cellWidth;
  final double cellHeight;
  final double gap;
}

typedef RandomDouble = double Function();

int _imul(int a, int b) => (a * b) & 0xFFFFFFFF;

/// 32-bit FNV/multiply mix used to derive a stable seed per cell.
int mix32(int seed, List<int> parts) {
  var hash = seed & 0xFFFFFFFF;
  for (final part in parts) {
    hash ^= part & 0xFFFFFFFF;
    hash = _imul(hash, 0x01000193);
    hash ^= hash >>> 15;
    hash = _imul(hash, 0x27220A95);
  }
  return hash & 0xFFFFFFFF;
}

/// Deterministic PRNG: the same seed always yields the same sequence.
RandomDouble mulberry32(int seed) {
  var state = seed & 0xFFFFFFFF;
  return () {
    state = (state + 0x6D2B79F5) & 0xFFFFFFFF;
    var t = state;
    t = _imul(t ^ (t >>> 15), t | 1);
    t ^= (t + _imul(t ^ (t >>> 7), t | 61)) & 0xFFFFFFFF;
    return ((t ^ (t >>> 14)) & 0xFFFFFFFF) / 4294967296.0;
  };
}

String _tileCellKey(int b, int c, int index, WallItemDto item) =>
    '${b.toString()}:${c.toString()}:'
    '${index.toString().padLeft(5, '0')}:${item.id}';

void _pickStrip(
  List<WallItemDto> items,
  RandomDouble rng,
  TileRect box,
  double gap,
  int b,
  int c,
  Set<int> used,
  List<LaidTile> out,
) {
  final total = items.length;
  final start = (rng() * total).floor();
  final picked = <_Pick>[];
  var ratioSum = 0.0;
  final minWidth = math.min(box.w * 0.45, 96.0);

  for (final enforceWidth in const [true, false]) {
    if (picked.isNotEmpty) break;
    var bestCount = 0;
    var bestScore = double.infinity;
    for (var step = 0; step < total && picked.length < 8; step += 1) {
      final index = (start + step) % total;
      if (used.contains(index)) continue;
      final entry = items[index];
      final ratio = _ratioOf(entry);
      if (enforceWidth && ratio * box.h < minWidth) continue;
      picked.add(_Pick(index, ratio));
      ratioSum += ratio;
      final natural = ratioSum * box.h;
      final gaps = gap * (picked.length - 1);
      final score = (math.log((box.w - gaps) / math.max(1.0, natural))).abs();
      if (score < bestScore) {
        bestScore = score;
        bestCount = picked.length;
      }
      if (natural + gaps >= box.w) break;
    }
    if (bestCount > 0 && bestCount < picked.length) {
      for (final drop in picked.sublist(bestCount)) {
        ratioSum -= drop.ratio;
      }
      picked.removeRange(bestCount, picked.length);
    }

    // Swap the final tile for one that gets the row scale closer to 1.
    if (picked.isNotEmpty) {
      final baseSum = ratioSum - picked.last.ratio;
      final gaps = gap * (picked.length - 1);
      var bestScale = (box.w - gaps) / math.max(1.0, ratioSum * box.h);
      _Pick? bestSwap;
      for (var step = 0; step < total && step < 64; step += 1) {
        final index = (start + step) % total;
        if (used.contains(index)) continue;
        if (picked.any((entry) => entry.index == index)) continue;
        final entry = items[index];
        final ratio = _ratioOf(entry);
        if (picked.length == 1 && enforceWidth && ratio * box.h < minWidth) {
          continue;
        }
        final scale = (box.w - gaps) / math.max(1.0, (baseSum + ratio) * box.h);
        if (math.log(scale).abs() < math.log(bestScale).abs()) {
          bestScale = scale;
          bestSwap = _Pick(index, ratio);
        }
      }
      if (bestSwap != null) {
        ratioSum = baseSum + bestSwap.ratio;
        picked[picked.length - 1] = bestSwap;
      }
    }
  }

  if (picked.isEmpty && total > 0) {
    final fallbackIndex = start % total;
    final entry = items[fallbackIndex];
    final ratio = _ratioOf(entry);
    picked.add(_Pick(fallbackIndex, ratio));
    ratioSum = ratio;
  }
  if (picked.isEmpty) return;

  final gaps = gap * (picked.length - 1);
  final scale = (box.w - gaps) / math.max(1.0, ratioSum * box.h);
  var x = box.x;
  final rightEdge = box.right;
  for (var i = 0; i < picked.length; i += 1) {
    final entry = picked[i];
    final width = i == picked.length - 1
        ? math.max(1.0, rightEdge - x)
        : entry.ratio * box.h * scale;
    used.add(entry.index);
    final item = items[entry.index];
    out.add(
      LaidTile(
        item: item,
        index: entry.index,
        rect: TileRect(x: x, y: box.y, w: width, h: box.h),
        cellKey: _tileCellKey(b, c, entry.index, item),
        cellB: b,
        cellC: c,
      ),
    );
    x += width + gap;
  }
}

void _pickColumn(
  List<WallItemDto> items,
  RandomDouble rng,
  TileRect box,
  double gap,
  int b,
  int c,
  Set<int> used,
  List<LaidTile> out,
) {
  final total = items.length;
  final aspect = box.h / math.max(1.0, box.w * 0.78);
  final wanted = math.max(1, math.min(4, aspect.round()));
  final start = (rng() * total).floor();
  final usable = box.h - gap * (wanted - 1);
  final slotRatio = (box.w * wanted) / math.max(1.0, usable);
  final candidates = <_Candidate>[];
  final scanLimit = math.min(total, 64);
  for (var step = 0; step < scanLimit; step += 1) {
    final index = (start + step) % total;
    if (used.contains(index)) continue;
    final ratio = _ratioOf(items[index]);
    candidates.add(_Candidate(index, ratio, math.log(ratio / slotRatio).abs()));
  }
  if (candidates.length < wanted) {
    for (var step = 0; step < total && candidates.length < wanted; step += 1) {
      final index = (start + step) % total;
      if (used.contains(index)) continue;
      if (candidates.any((entry) => entry.index == index)) continue;
      final ratio = _ratioOf(items[index]);
      candidates.add(
        _Candidate(index, ratio, math.log(ratio / slotRatio).abs()),
      );
    }
  }
  if (candidates.length < wanted && used.length >= total) {
    for (var step = 0; step < total && candidates.length < wanted; step += 1) {
      final index = (start + step) % total;
      if (candidates.any((entry) => entry.index == index)) continue;
      final ratio = _ratioOf(items[index]);
      candidates.add(
        _Candidate(index, ratio, math.log(ratio / slotRatio).abs()),
      );
    }
  }
  if (candidates.isEmpty) return;
  candidates.sort((left, right) {
    final delta = left.delta.compareTo(right.delta);
    return delta != 0 ? delta : left.index.compareTo(right.index);
  });
  final picked = candidates.take(wanted).toList(growable: false);
  final natural = picked.fold<double>(
    0,
    (sum, entry) => sum + box.w / entry.ratio,
  );
  final scale = usable / math.max(1.0, natural);
  var y = box.y;
  final bottomEdge = box.bottom;
  for (var i = 0; i < picked.length; i += 1) {
    final entry = picked[i];
    final height = i == picked.length - 1
        ? math.max(1.0, bottomEdge - y)
        : (box.w / entry.ratio) * scale;
    used.add(entry.index);
    final item = items[entry.index];
    out.add(
      LaidTile(
        item: item,
        index: entry.index,
        rect: TileRect(x: box.x, y: y, w: box.w, h: height),
        cellKey: _tileCellKey(b, c, entry.index, item),
        cellB: b,
        cellC: c,
      ),
    );
    y += height + gap;
  }
}

/// Lays out one infinite-space cell. Grid indices may be negative.
List<LaidTile> layoutCell(CellSpec spec, int b, int c) {
  final total = spec.items.length;
  if (total == 0) return <LaidTile>[];
  final rng = mulberry32(mix32(spec.seed, <int>[b, c]));
  final gap = _gapOf(spec.gap);
  final innerWidth = math.max(1.0, spec.cellWidth - gap);
  final innerHeight = math.max(1.0, spec.cellHeight - gap);
  final originX = c * spec.cellWidth;
  final originY = b * spec.cellHeight;
  final used = <int>{};
  final tiles = <LaidTile>[];

  void refill() {
    if (used.length < total) return;
    final last = tiles.isNotEmpty ? tiles.last.index : -1;
    used.clear();
    if (total >= 3 && last >= 0) used.add(last);
    if (used.length >= total) used.clear();
  }

  final wantFeature = innerWidth >= 620 && rng() < 0.3;
  if (wantFeature) {
    final heroWidth = (innerWidth * (0.38 + rng() * 0.12)).roundToDouble();
    final heroHeight = (innerHeight * (0.42 + rng() * 0.13)).roundToDouble();
    final target = heroWidth / heroHeight;
    var heroIndex = -1;
    var bestDelta = double.infinity;

    for (var probe = 0; probe < 12; probe += 1) {
      final index = (rng() * total).floor();
      final ratio = _ratioOf(spec.items[index]);
      final delta = math.log(ratio / target).abs();
      if (delta < bestDelta) {
        bestDelta = delta;
        heroIndex = index;
      }
    }
    if (heroIndex >= 0 && bestDelta <= math.log(1.3)) {
      used.add(heroIndex);
      final hero = spec.items[heroIndex];
      tiles.add(
        LaidTile(
          item: hero,
          index: heroIndex,
          rect: TileRect(x: originX, y: originY, w: heroWidth, h: heroHeight),
          cellKey: _tileCellKey(b, c, heroIndex, hero),
          cellB: b,
          cellC: c,
        ),
      );
      final rightX = originX + heroWidth + gap;
      refill();
      _pickColumn(
        spec.items,
        rng,
        TileRect(
          x: rightX,
          y: originY,
          w: innerWidth - heroWidth - gap,
          h: heroHeight,
        ),
        gap,
        b,
        c,
        used,
        tiles,
      );
      final bottomY = originY + heroHeight + gap;
      final bottomH = innerHeight - heroHeight - gap;
      if (bottomH > gap * 3) {
        final first = ((bottomH - gap) * 0.55).roundToDouble();
        refill();
        _pickStrip(
          spec.items,
          rng,
          TileRect(x: originX, y: bottomY, w: innerWidth, h: first),
          gap,
          b,
          c,
          used,
          tiles,
        );
        refill();
        _pickStrip(
          spec.items,
          rng,
          TileRect(
            x: originX,
            y: bottomY + first + gap,
            w: innerWidth,
            h: bottomH - first - gap,
          ),
          gap,
          b,
          c,
          used,
          tiles,
        );
      } else {
        refill();
        _pickStrip(
          spec.items,
          rng,
          TileRect(x: originX, y: bottomY, w: innerWidth, h: bottomH),
          gap,
          b,
          c,
          used,
          tiles,
        );
      }
      return tiles;
    }
  }

  final rows = 2 + (rng() * 3).floor();
  final weights = List<double>.generate(rows, (_) => 0.72 + rng() * 0.7);
  final weightSum = weights.fold<double>(0, (sum, value) => sum + value);
  final usable = innerHeight - gap * (rows - 1);
  var worldY = originY;
  for (var row = 0; row < rows; row += 1) {
    final rowHeight = usable * weights[row] / weightSum;
    refill();
    _pickStrip(
      spec.items,
      rng,
      TileRect(x: originX, y: worldY, w: innerWidth, h: rowHeight),
      gap,
      b,
      c,
      used,
      tiles,
    );
    worldY += rowHeight + gap;
  }
  return tiles;
}

const int maxCellsPerAxis = 64;

List<int>? _cellRange(double origin, double span, double cellSize, double pad) {
  final start = ((origin - pad) / cellSize);
  final end = ((origin + span + pad) / cellSize);
  if (!start.isFinite ||
      !end.isFinite ||
      start.abs() > 9e15 ||
      end.abs() > 9e15) {
    return null;
  }
  final first = start.floor();
  var last = end.floor();
  last = math.min(last, first + maxCellsPerAxis - 1);
  if (last < first) return null;
  return <int>[first, last];
}

/// Returns every tile belonging to cells intersecting [view].
///
/// Cells repeat across the plane, so the same `(seed, b, c)` always produces the
/// same images and the world tiles cleanly in all directions.
List<LaidTile> cellTilesInView(
  CellSpec spec,
  TileRect view, {
  double padding = 420,
  Map<String, List<LaidTile>>? cache,
}) {
  final cw = spec.cellWidth;
  final ch = spec.cellHeight;
  if (!(cw > 0) ||
      !(ch > 0) ||
      !cw.isFinite ||
      !ch.isFinite ||
      !view.x.isFinite ||
      !view.y.isFinite ||
      !view.w.isFinite ||
      !view.h.isFinite) {
    return <LaidTile>[];
  }
  final pad = padding.isFinite ? padding : 0.0;
  final left = view.x - pad;
  final right = view.x + view.w + pad;
  final top = view.y - pad;
  final bottom = view.y + view.h + pad;

  final columns = _cellRange(left, right - left, cw, 0);
  final rows = _cellRange(top, bottom - top, ch, 0);
  if (columns == null || rows == null) return <LaidTile>[];
  final c0 = columns[0];
  final c1 = columns[1];
  final b0 = rows[0];
  final b1 = rows[1];

  final specKey = '${spec.seed}|${spec.cellWidth}|${spec.cellHeight}|';
  final tiles = <LaidTile>[];
  if (cache != null) {
    final stale = <String>[];
    for (final key in cache.keys) {
      if (!key.startsWith(specKey)) {
        stale.add(key);
        continue;
      }
      final parts = key.substring(specKey.length).split(',');
      if (parts.length != 2) {
        stale.add(key);
        continue;
      }
      final keyB = int.tryParse(parts[0]);
      final keyC = int.tryParse(parts[1]);
      if (keyB == null ||
          keyC == null ||
          keyB < b0 ||
          keyB > b1 ||
          keyC < c0 ||
          keyC > c1) {
        stale.add(key);
      }
    }
    for (final key in stale) {
      cache.remove(key);
    }
  }

  for (var b = b0; b <= b1; b += 1) {
    for (var c = c0; c <= c1; c += 1) {
      final cellKey = '$specKey$b,$c';
      var cell = cache?[cellKey];
      if (cell == null) {
        cell = layoutCell(spec, b, c);
        cache?[cellKey] = cell;
      }
      for (final tile in cell) {
        if (tile.rect.right < left || tile.rect.x > right) continue;
        if (tile.rect.bottom < top || tile.rect.y > bottom) continue;
        tiles.add(tile);
      }
    }
  }
  return tiles;
}

class _Pick {
  const _Pick(this.index, this.ratio);

  final int index;
  final double ratio;
}

class _Candidate {
  const _Candidate(this.index, this.ratio, this.delta);

  final int index;
  final double ratio;
  final double delta;
}
