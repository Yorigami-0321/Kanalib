import 'dart:math' as math;
import 'dart:ui' show Offset, Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:kanalib_desktop/src/rust/api/types.dart';
import 'package:kanalib_desktop/src/wall/camera_controller.dart';
import 'package:kanalib_desktop/src/wall/world_layout.dart';

void main() {
  group('measureWorld', () {
    final items = <WallItemDto>[
      item('a', 1600, 1000),
      item('b', 1000, 1600),
      item('c', 1200, 1200),
    ];

    test('invalid width or target height returns empty geometry', () {
      for (final options in <WorldOptions>[
        const WorldOptions(width: 0),
        const WorldOptions(width: double.nan),
        const WorldOptions(width: 800, targetHeight: 0),
        const WorldOptions(width: 800, targetHeight: double.nan),
      ]) {
        final geometry = measureWorld(items, options);
        expect(geometry.rows, isEmpty);
        expect(geometry.height, 0);
      }
    });

    test('justifies full rows and appends a natural partial row', () {
      const options = WorldOptions(width: 600);
      final geometry = measureWorld(items, options);

      expect(geometry.rows, hasLength(2));
      final first = geometry.rows[0];
      expect(first.start, 0);
      expect(first.end, 2);
      expect(first.stretch, isTrue);
      expect(first.y, 0);
      expect(first.ratioSum, closeTo(2.225, 1e-12));
      expect(first.height, closeTo(596 / 2.225, 1e-9));

      final second = geometry.rows[1];
      expect(second.start, 2);
      expect(second.end, 3);
      expect(second.stretch, isFalse);
      expect(second.height, 268);
      expect(second.y, closeTo(first.height + 4, 1e-9));
      expect(geometry.height, closeTo(second.y + 268, 1e-9));
    });

    test('includePartialRow=false keeps a short first page visible', () {
      final geometry = measureWorld(
        items,
        const WorldOptions(width: 4000, includePartialRow: false),
      );
      expect(geometry.rows, hasLength(1));
      expect(geometry.rows.single.start, 0);
      expect(geometry.rows.single.end, items.length);
      expect(geometry.rows.single.stretch, isFalse);
      expect(geometry.height, 268);
    });

    test('stretchPartialRow fills the world width exactly', () {
      final single = <WallItemDto>[item('wide', 1600, 1000)];
      const options = WorldOptions(width: 600, stretchPartialRow: true);
      final geometry = measureWorld(single, options);
      final tiles = layoutWorldRange(single, options, geometry, 0, 1);

      expect(geometry.rows.single.height, closeTo(375, 1e-9));
      expect(tiles.single.rect.w, closeTo(600, 1e-9));
      expect(tiles.single.rect.right, closeTo(600, 1e-9));
    });

    test('gap larger than the world width still yields positive rows', () {
      final geometry = measureWorld(
        items,
        const WorldOptions(width: 100, gap: 200, targetHeight: 120),
      );
      expect(geometry.rows, isNotEmpty);
      expect(
        geometry.rows.every((row) => row.height > 0 && row.height.isFinite),
        isTrue,
      );
      expect(geometry.height, greaterThan(0));
    });
  });

  group('layoutWorldRange / visibleSlice', () {
    final items = <WallItemDto>[
      item('a', 1600, 1000),
      item('b', 1000, 1600),
      item('c', 1200, 1200),
    ];
    const options = WorldOptions(width: 600);
    final geometry = measureWorld(items, options);
    final tiles = layoutWorldRange(items, options, geometry, 0, 2);

    test('materialises exact justified row coordinates', () {
      expect(tiles, hasLength(3));
      final first = tiles[0].rect;
      final second = tiles[1].rect;
      final third = tiles[2].rect;
      expect(first.x, 0);
      expect(first.right, closeTo(geometry.rows[0].height * 1.6, 1e-9));
      expect(second.x, closeTo(first.right + 4, 1e-9));
      expect(second.right, closeTo(600, 1e-9));
      expect(third.x, 0);
      expect(third.y, closeTo(geometry.rows[1].y, 1e-9));
      expect(third.w, closeTo(268, 1e-9));
    });

    test('range clipping only materialises requested rows', () {
      final onlyLast = layoutWorldRange(items, options, geometry, 1, 2);
      expect(onlyLast, hasLength(1));
      expect(onlyLast.single.index, 2);
    });

    test('visibleSlice binary-searches rows with and without overscan', () {
      final narrow = visibleSlice(tiles, 0, 100, overscan: 0);
      expect(narrow.start, 0);
      expect(narrow.end, 2);

      final crossing = visibleSlice(tiles, 250, 300, overscan: 0);
      expect(crossing.start, 0);
      expect(crossing.end, 3);

      final rowNarrow = worldRowSlice(geometry.rows, 0, 100, overscan: 0);
      expect(rowNarrow.start, 0);
      expect(rowNarrow.end, 1);

      final empty = visibleSlice(const <LaidTile>[], 0, 100);
      expect(empty.isEmpty, isTrue);
    });
  });

  group('quantize', () {
    test('maps zoom bands to image tiers', () {
      expect(quantizeTier(-1), 't256');
      expect(quantizeTier(0.35), 't256');
      expect(quantizeTier(0.9), 't256');
      expect(quantizeTier(0.91), 't512');
      expect(quantizeTier(1.3), 't512');
      expect(quantizeTier(1.6), 't512');
      expect(quantizeTier(1.61), 'original');
      expect(quantizeTier(2.2), 'original');
      expect(quantizeScale(0.5), 0.35);
      expect(quantizeScale(0.8), 0.7);
      expect(quantizeScale(1.2), 1);
      expect(quantizeScale(2.0), 1.6);
    });

    test('overscan is shallower for the finite low-zoom overview', () {
      expect(overscanForZoom(0.5, true), 900);
      expect(overscanForZoom(0.5, false), 300);
      expect(overscanForZoom(1.0, false), 900);
    });
  });

  group('cellTilesInView', () {
    CellSpec spec(int count) => CellSpec(
      items: List<WallItemDto>.generate(
        count,
        (index) => item('i$index', 1600, 1000 + index * 37),
      ),
      seed: 7,
      cellWidth: 1200,
      cellHeight: 800,
      gap: 4,
    );

    test('rejects invalid cell/view dimensions', () {
      const view = TileRect(x: 0, y: 0, w: 800, h: 600);
      expect(
        cellTilesInView(
          CellSpec(items: spec(10).items, cellWidth: 0, cellHeight: 800),
          view,
        ),
        isEmpty,
      );
      expect(
        cellTilesInView(
          CellSpec(
            items: spec(10).items,
            cellWidth: double.infinity,
            cellHeight: 800,
          ),
          view,
        ),
        isEmpty,
      );
      expect(
        cellTilesInView(
          spec(10),
          const TileRect(x: double.nan, y: 0, w: 800, h: 600),
        ),
        isEmpty,
      );
      expect(
        cellTilesInView(
          spec(10),
          const TileRect(x: 1e300, y: 1e300, w: 800, h: 600),
        ),
        isEmpty,
      );
    });

    test('is deterministic and keeps using the same cache', () {
      const view = TileRect(x: 0, y: 0, w: 800, h: 600);
      final first = cellTilesInView(spec(20), view, padding: 0);
      final second = cellTilesInView(spec(20), view, padding: 0);
      expect(
        second.map((tile) => tile.index).toList(),
        first.map((tile) => tile.index).toList(),
      );

      final cache = <String, List<LaidTile>>{};
      final cold = cellTilesInView(spec(20), view, padding: 0, cache: cache);
      final warm = cellTilesInView(spec(20), view, padding: 0, cache: cache);
      expect(
        warm.map((tile) => tile.index).toList(),
        cold.map((tile) => tile.index).toList(),
      );
      expect(cache.length, lessThanOrEqualTo(64));
    });

    test('a new seed invalidates cached cells', () {
      const view = TileRect(x: 0, y: 0, w: 800, h: 600);
      final cache = <String, List<LaidTile>>{};
      final original = spec(20);
      final fresh = cellTilesInView(original, view, padding: 0);
      cellTilesInView(original, view, padding: 0, cache: cache);
      final reseeded = CellSpec(
        items: original.items,
        seed: 99,
        cellWidth: original.cellWidth,
        cellHeight: original.cellHeight,
        gap: original.gap,
      );
      final freshReseeded = cellTilesInView(reseeded, view, padding: 0);
      final cachedReseeded = cellTilesInView(
        reseeded,
        view,
        padding: 0,
        cache: cache,
      );
      expect(
        cachedReseeded.map((tile) => tile.index).toList(),
        freshReseeded.map((tile) => tile.index).toList(),
      );
      expect(
        freshReseeded.map((tile) => tile.index).toList(),
        isNot(fresh.map((tile) => tile.index).toList()),
      );
    });

    test('enormous views stay bounded and tiles stay inside their cell', () {
      final tiles = cellTilesInView(
        spec(4),
        const TileRect(x: 0, y: 0, w: 1e9, h: 1e9),
        padding: 0,
      );
      expect(tiles, isNotEmpty);
      expect(tiles.length, lessThan(64 * 64 * 16));

      final cell = layoutCell(spec(20), -1, 2);
      for (final tile in cell) {
        expect(tile.rect.x, greaterThanOrEqualTo(2 * 1200 - 4));
        expect(tile.rect.y, greaterThanOrEqualTo(-800 - 4));
        expect(tile.rect.right, lessThanOrEqualTo(3 * 1200 + 0.001));
        expect(tile.rect.bottom, lessThanOrEqualTo(-800 + 800 + 0.001));
        expect(tile.cellB, -1);
        expect(tile.cellC, 2);
      }
    });
  });

  group('WallCameraController', () {
    test('zoomAt preserves the world point under the cursor and clamps', () {
      final camera = WallCameraController(viewport: const Size(1000, 800));
      const focal = Offset(250, 200);
      final before = (camera.x + focal.dx) / camera.zoom + camera.origin.dx;
      camera.zoomAt(focal, 2);
      expect(camera.zoom, 2);
      final after = (camera.x + focal.dx) / camera.zoom + camera.origin.dx;
      expect(after, closeTo(before, 1e-9));

      camera.zoomAt(focal, 100);
      expect(camera.zoom, WallCameraDefaults.zoomMax);
      camera.zoomAt(focal, 0.00001);
      expect(camera.zoom, WallCameraDefaults.zoomMin);
    });

    test('panBy clamps inside a finite world and centres narrow worlds', () {
      final camera = WallCameraController(
        viewport: const Size(1000, 800),
        worldSize: const Size(1200, 900),
        infinite: false,
      );
      camera.panBy(const Offset(300, 300));
      expect(camera.x, 200);
      expect(camera.y, 100);
      camera.panBy(const Offset(-500, -500));
      expect(camera.x, 0);
      expect(camera.y, 0);

      final narrow = WallCameraController(
        viewport: const Size(1000, 800),
        worldSize: const Size(800, 600),
        infinite: false,
      );
      narrow.panBy(const Offset(-400, -400));
      expect(narrow.x, -100);
      expect(narrow.y, 0);
    });

    test('finite horizontal clamp allows panning right past the left edge', () {
      final camera = WallCameraController(
        viewport: const Size(1000, 800),
        worldSize: const Size(3000, 2000),
        infinite: false,
      );
      camera.panBy(const Offset(400, 0));
      expect(camera.x, 400);
      camera.panBy(const Offset(9000, 0));
      expect(camera.x, 2000);
      camera.panBy(const Offset(-9000, 0));
      expect(camera.x, 0);
    });

    test('finite clamp honours the left sidebar inset', () {
      final camera = WallCameraController(
        viewport: const Size(1000, 800),
        worldSize: const Size(3000, 2000),
        infinite: false,
      );
      camera.configure(leftInset: 156);
      camera.panBy(const Offset(-400, 0));
      expect(camera.x, -156);
    });

    test('viewport resize keeps the world center and pullBack restores it', () {
      final camera = WallCameraController(
        x: -100,
        y: -50,
        zoom: 1,
        viewport: const Size(1000, 800),
        cellSize: const Size(1200, 800),
      );
      final centerBefore = (camera.x + camera.viewport.width / 2) / camera.zoom;
      final verticalBefore =
          (camera.y + camera.viewport.height / 2) / camera.zoom;
      camera.viewport = const Size(1400, 1000);
      expect(
        (camera.x + camera.viewport.width / 2) / camera.zoom,
        closeTo(centerBefore, 1e-9),
      );
      expect(
        (camera.y + camera.viewport.height / 2) / camera.zoom,
        closeTo(verticalBefore, 1e-9),
      );

      const rect = TileRect(x: 600, y: 400, w: 300, h: 200);
      camera.pushInToRect(rect);
      camera.debugAdvance(const Duration(milliseconds: 300));
      camera.viewport = const Size(900, 700);
      camera.debugAdvance(const Duration(milliseconds: 1));
      camera.pullBack();
      camera.debugAdvance(const Duration(milliseconds: 260));
      expect(
        (camera.x + camera.viewport.width / 2) / camera.zoom,
        closeTo(centerBefore, 1e-6),
      );
      expect(
        (camera.y + camera.viewport.height / 2) / camera.zoom,
        closeTo(verticalBefore, 1e-6),
      );
    });

    test('pushIn after focus uses the pre-focus world center', () {
      final camera = WallCameraController(viewport: const Size(1000, 800));
      final startX = camera.x;
      final startY = camera.y;
      camera.focusOnRect(const TileRect(x: 1200, y: 900, w: 200, h: 150));
      camera.debugAdvance(const Duration(milliseconds: 260));
      camera.pushInToRect(const TileRect(x: 1200, y: 900, w: 200, h: 150));
      camera.debugAdvance(const Duration(milliseconds: 300));
      camera.pullBack();
      camera.debugAdvance(const Duration(milliseconds: 260));
      expect(camera.x, closeTo(startX, 1e-6));
      expect(camera.y, closeTo(startY, 1e-6));
      expect(camera.zoom, closeTo(1, 1e-9));
    });

    test('fling uses 200ms exponential inertia', () {
      final camera = WallCameraController(viewport: const Size(1000, 800));
      camera.fling(const Offset(1000, 0));
      camera.debugAdvance(const Duration(milliseconds: 100));
      final decayed = math.exp(-0.1 / WallCameraDefaults.inertiaTauSeconds);
      expect(camera.vx, closeTo(1000 * decayed, 1e-6));
      expect(camera.x, closeTo(1000 * decayed * 0.1, 1e-6));

      camera.debugAdvance(const Duration(seconds: 3));
      expect(camera.vx, 0);
      final settled = camera.x;
      camera.debugAdvance(const Duration(seconds: 1));
      expect(camera.x, settled);
    });

    test('finite inertia clamps and produces a bounded bounce', () {
      final camera = WallCameraController(
        viewport: const Size(1000, 800),
        worldSize: const Size(1000, 800),
        infinite: false,
      );
      camera.fling(const Offset(2000, 0));
      camera.debugAdvance(const Duration(milliseconds: 16));
      expect(camera.x, 0);
      expect(camera.bounceOffset.dx, lessThan(0));
      expect(camera.bounceOffset.dx.abs(), lessThanOrEqualTo(28));
      camera.debugAdvance(const Duration(milliseconds: 220));
      expect(camera.bounceOffset.dx, closeTo(0, 1e-9));
    });

    test('rebase keeps the absolute world point on screen', () {
      final camera = WallCameraController(
        x: 1.2e7,
        viewport: const Size(1000, 800),
        cellSize: const Size(1200, 800),
      );
      const worldX = 1.2e7;
      final screenBefore = (worldX - camera.origin.dx) * camera.zoom - camera.x;
      expect(camera.rebaseIfNeeded(), isTrue);
      expect(camera.x.abs(), lessThan(1e7));
      expect(camera.origin.dx, isNot(0));
      final screenAfter = (worldX - camera.origin.dx) * camera.zoom - camera.x;
      expect(screenAfter, closeTo(screenBefore, 1e-6));
      expect(camera.x / camera.zoom + camera.origin.dx, closeTo(worldX, 1e-6));
    });

    test('pushIn scales to the tile and pullBack restores the snapshot', () {
      final camera = WallCameraController(viewport: const Size(1000, 800));
      camera.setCamera(x: 100, y: 50, zoom: 1);
      const rect = TileRect(x: 300, y: 200, w: 400, h: 300);
      var pushed = false;
      camera.pushInToRect(rect, onComplete: () => pushed = true);
      expect(camera.activeAnimation, WallCameraAnimation.pushIn);
      expect(camera.hasPushSnapshot, isTrue);
      camera.debugAdvance(const Duration(milliseconds: 300));
      expect(pushed, isTrue);
      expect(camera.zoom, closeTo(WallCameraDefaults.zoomMax, 1e-9));
      expect(rect.centerX * camera.zoom - camera.x, closeTo(500, 1e-6));
      expect(rect.centerY * camera.zoom - camera.y, closeTo(400, 1e-6));

      var pulled = false;
      camera.pullBack(onComplete: () => pulled = true);
      expect(camera.activeAnimation, WallCameraAnimation.pullBack);
      camera.debugAdvance(const Duration(milliseconds: 260));
      expect(pulled, isTrue);
      expect(camera.x, closeTo(100, 1e-9));
      expect(camera.y, closeTo(50, 1e-9));
      expect(camera.zoom, closeTo(1, 1e-9));
      expect(camera.hasPushSnapshot, isFalse);
    });

    test('pushInToRect uses world coordinates after pan and zoom', () {
      final camera = WallCameraController(
        viewport: const Size(1000, 800),
        cellSize: const Size(1200, 800),
      );
      camera.setCamera(
        x: 900,
        y: 600,
        zoom: 0.8,
        origin: const Offset(2400, -1600),
      );
      const worldRect = TileRect(x: 2700, y: -1000, w: 400, h: 300);

      camera.pushInToRect(worldRect);
      camera.debugAdvance(const Duration(milliseconds: 300));

      final centerX =
          (worldRect.centerX - camera.origin.dx) * camera.zoom - camera.x;
      final centerY =
          (worldRect.centerY - camera.origin.dy) * camera.zoom - camera.y;
      expect(centerX, closeTo(500, 1e-6));
      expect(centerY, closeTo(400, 1e-6));
    });

    testWidgets(
      'detachTicker ignores a non-owner while the shell ticker runs',
      (tester) async {
        final camera = WallCameraController(viewport: const Size(1000, 800));
        final shellOwner = TestVSync();
        final otherOwner = TestVSync();
        camera.attachTicker(shellOwner);
        camera.fling(const Offset(1000, 0));
        await tester.pump();

        expect(camera.hasTicker, isTrue);
        expect(camera.tickerActive, isTrue);

        camera.detachTicker(otherOwner);
        expect(camera.hasTicker, isTrue);
        expect(camera.tickerActive, isTrue);

        camera.detachTicker(shellOwner);
        expect(camera.hasTicker, isFalse);
        camera.dispose();
      },
    );

    test('goHome returns to the finite top or infinite first cell', () {
      final finite = WallCameraController(
        viewport: const Size(1000, 800),
        worldSize: const Size(2000, 1600),
        infinite: false,
      );
      finite.setCamera(x: -300, y: 200);
      finite.goHome();
      finite.debugAdvance(const Duration(milliseconds: 420));
      expect(finite.x, 0);
      expect(finite.y, 0);

      final infinite = WallCameraController(
        x: 3000,
        y: -2000,
        viewport: const Size(1000, 800),
        cellSize: const Size(1200, 800),
      );
      infinite.goHome();
      infinite.debugAdvance(const Duration(milliseconds: 420));
      expect(infinite.origin, Offset.zero);
      expect(infinite.x, closeTo(100, 1e-6));
      expect(infinite.y, closeTo(0, 1e-6));
    });

    test('jumpRandom is deterministic and lands cells away', () {
      WallCameraController make() => WallCameraController(
        viewport: const Size(1000, 800),
        cellSize: const Size(1200, 800),
      );
      final first = make();
      final second = make();
      first.jumpRandom(42);
      second.jumpRandom(42);
      first.debugAdvance(const Duration(milliseconds: 480));
      second.debugAdvance(const Duration(milliseconds: 480));
      expect(first.x, closeTo(second.x, 1e-9));
      expect(first.y, closeTo(second.y, 1e-9));
      expect(first.x.abs(), greaterThan(1200 * 5));
      expect(first.y.abs(), greaterThan(800 * 5));
    });

    test('zoom pip holds then fades', () {
      final camera = WallCameraController(viewport: const Size(1000, 800));
      camera.zoomAt(const Offset(500, 400), 1.5);
      expect(camera.zoomPipOpacity, 1);
      expect(camera.zoomPercent, 150);
      camera.debugAdvance(const Duration(milliseconds: 800));
      expect(camera.zoomPipOpacity, 1);
      camera.debugAdvance(const Duration(milliseconds: 150));
      expect(camera.zoomPipOpacity, closeTo(0.5, 0.01));
      camera.debugAdvance(const Duration(milliseconds: 200));
      expect(camera.zoomPipOpacity, 0);
    });
  });
}

WallItemDto item(String id, int width, int height) => WallItemDto(
  id: id,
  path: 'C:/library/$id.jpg',
  title: id,
  width: width,
  height: height,
  group: 'G',
  rating: 'G',
  star: 0,
  favorite: false,
  bytes: BigInt.zero,
  mtime: BigInt.zero,
  tags: const <TagItemDto>[],
  metadataJson: '{}',
  libraryRoot: 'C:/library',
);
