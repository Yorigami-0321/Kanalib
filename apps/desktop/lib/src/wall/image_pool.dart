import 'dart:async';
import 'dart:collection';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';

import '../rust/api/types.dart';
import 'image_paths.dart';

/// Budgeted LRU cache of decoded [ui.Image]s keyed by file path + decode size.
class WallImagePool extends ChangeNotifier {
  WallImagePool({
    this.maxBytes = 384 * 1024 * 1024,
    this.maxConcurrentDecodes = 6,
    this.maxQueuedDecodes = 48,
  });

  final int maxBytes;
  final int maxConcurrentDecodes;
  final int maxQueuedDecodes;

  final LinkedHashMap<_ImageKey, _PoolEntry> _cache =
      LinkedHashMap<_ImageKey, _PoolEntry>();
  final Map<_ImageKey, Completer<ui.Image?>> _inflight =
      <_ImageKey, Completer<ui.Image?>>{};
  final List<_DecodeTask> _queue = <_DecodeTask>[];
  final Set<_ImageKey> _failed = <_ImageKey>{};
  final Map<String, String> _pathCache = <String, String>{};

  int _bytes = 0;
  int _active = 0;
  bool _disposed = false;

  int get cacheBytes => _bytes;
  int get cacheCount => _cache.length;
  int get queuedDecodeCount => _queue.length;

  @visibleForTesting
  List<String> get debugQueuedPaths =>
      _queue.map((task) => task.item.path).toList(growable: false);

  /// Best local file for the requested tier.
  String resolvePath(WallItemDto item, String tier) {
    final cacheKey = _pathKey(item, tier);
    final cached = _pathCache[cacheKey];
    if (cached != null) return cached;

    final resolved = _resolveUncached(item, tier);
    _pathCache[cacheKey] = resolved;
    return resolved;
  }

  String _resolveUncached(WallItemDto item, String tier) {
    switch (tier) {
      case 't256':
        return firstExistingImagePath(<String?>[
          item.thumb256,
          item.thumb512,
          item.path,
        ]);
      case 't512':
        return firstExistingImagePath(<String?>[
          item.thumb512,
          item.thumb256,
          item.path,
        ]);
      default:
        return firstExistingImagePath(<String?>[
          item.path,
          item.thumb512,
          item.thumb256,
        ]);
    }
  }

  String _pathKey(WallItemDto item, String tier) =>
      '${item.path}\u0000${item.thumb256 ?? ''}\u0000${item.thumb512 ?? ''}'
      '\u0000$tier';

  int targetMaxDim(String tier) {
    switch (tier) {
      case 't256':
        return 256;
      case 't512':
        return 512;
      default:
        return 0;
    }
  }

  bool isReady(WallItemDto item, String tier) =>
      _cache.containsKey(_keyFor(item, tier));

  /// Returns the exact tier when decoded, otherwise any decoded neighbour tier.
  ///
  /// Missing desired tiers are queued in the background, so zooming can switch
  /// tiers without ever flashing a blank tile.
  ui.Image? getBestAvailable(
    WallItemDto item,
    String tier, {
    bool request = true,
  }) {
    final exactKey = _keyFor(item, tier);
    final exact = _touch(exactKey);
    if (exact != null) return exact;

    for (final fallback in _fallbackTiers(tier)) {
      final fallbackKey = _keyFor(item, fallback);
      final image = _touch(fallbackKey);
      if (image != null) {
        if (request) _ensureLoaded(item, tier);
        return image;
      }
    }
    if (request) _ensureLoaded(item, tier);
    return null;
  }

  /// Loads a tier, deduplicating in-flight work for the same key.
  Future<ui.Image?> load(WallItemDto item, String tier) {
    final key = _keyFor(item, tier);
    final ready = _touch(key);
    if (ready != null) return Future<ui.Image?>.value(ready);
    if (_failed.contains(key)) return Future<ui.Image?>.value(null);

    final existing = _inflight[key];
    if (existing != null) return existing.future;

    final completer = Completer<ui.Image?>();
    _inflight[key] = completer;
    _enqueue(_DecodeTask(key, item, tier));
    _pump();
    return completer.future;
  }

  void request(WallItemDto item, String tier) => _ensureLoaded(item, tier);

  void clear() {
    for (final entry in _cache.values) {
      entry.image.dispose();
    }
    _cache.clear();
    _failed.clear();
    _pathCache.clear();
    _bytes = 0;
    if (!_disposed) notifyListeners();
  }

  void _ensureLoaded(WallItemDto item, String tier) {
    final key = _keyFor(item, tier);
    if (_cache.containsKey(key) ||
        _inflight.containsKey(key) ||
        _failed.contains(key)) {
      return;
    }
    unawaited(load(item, tier));
  }

  _ImageKey _keyFor(WallItemDto item, String tier) =>
      _ImageKey(resolvePath(item, tier), targetMaxDim(tier));

  ui.Image? _touch(_ImageKey key) {
    final entry = _cache.remove(key);
    if (entry == null) return null;
    _cache[key] = entry;
    return entry.image;
  }

  void _pump() {
    if (_disposed) return;
    while (_active < maxConcurrentDecodes && _queue.isNotEmpty) {
      final task = _queue.removeLast();
      _active += 1;
      unawaited(_run(task));
    }
  }

  void _enqueue(_DecodeTask task) {
    _queue.add(task);
    while (_queue.length > maxQueuedDecodes) {
      final evicted = _queue.removeAt(0);
      final completer = _inflight.remove(evicted.key);
      if (completer != null && !completer.isCompleted) {
        completer.complete(null);
      }
    }
  }

  Future<void> _run(_DecodeTask task) async {
    final key = task.key;
    ui.Image? image;
    try {
      if (key.filePath.isEmpty) {
        throw StateError('No local image path');
      }
      image = await _decode(key, task.item);
    } catch (_) {
      _pathCache.remove(_pathKey(task.item, task.tier));
      final original = task.item.path;
      if (original.isNotEmpty &&
          original != key.filePath &&
          File(original).existsSync()) {
        try {
          image = await _decode(
            _ImageKey(original, key.targetMaxDim),
            task.item,
          );
        } catch (_) {
          image = null;
        }
      }
      if (image == null) _failed.add(key);
    }

    if (_disposed) {
      image?.dispose();
      image = null;
    } else if (image != null) {
      _failed.remove(key);
      _insert(key, image);
      notifyListeners();
    }

    final completer = _inflight.remove(key);
    if (completer != null && !completer.isCompleted) {
      completer.complete(image);
    }
    _active = (_active - 1).clamp(0, maxConcurrentDecodes).toInt();
    _pump();
  }

  Future<ui.Image> _decode(_ImageKey key, WallItemDto item) async {
    final buffer = await ui.ImmutableBuffer.fromFilePath(key.filePath);
    ui.ImageDescriptor? descriptor;
    ui.Codec? codec;
    try {
      descriptor = await ui.ImageDescriptor.encoded(buffer);
      final decodeOriginal = key.targetMaxDim > 0 && key.filePath == item.path;
      final landscape = item.width >= item.height;
      var targetWidth = decodeOriginal && landscape ? key.targetMaxDim : null;
      var targetHeight = decodeOriginal && !landscape ? key.targetMaxDim : null;
      if (targetWidth != null && targetWidth > descriptor.width) {
        targetWidth = descriptor.width;
      }
      if (targetHeight != null && targetHeight > descriptor.height) {
        targetHeight = descriptor.height;
      }
      codec = await descriptor.instantiateCodec(
        targetWidth: targetWidth,
        targetHeight: targetHeight,
      );
      final frame = await codec.getNextFrame();
      return frame.image;
    } finally {
      codec?.dispose();
      descriptor?.dispose();
      buffer.dispose();
    }
  }

  void _insert(_ImageKey key, ui.Image image) {
    final previous = _cache.remove(key);
    if (previous != null) {
      _bytes -= previous.bytes;
      previous.image.dispose();
    }
    final bytes = image.width * image.height * 4;
    _cache[key] = _PoolEntry(image, bytes);
    _bytes += bytes;
    _evict(keep: key);
  }

  void _evict({required _ImageKey keep}) {
    if (_bytes <= maxBytes) return;
    final keys = _cache.keys.toList(growable: false);
    for (final key in keys) {
      if (_bytes <= maxBytes) break;
      if (key == keep && _cache.length > 1) continue;
      final entry = _cache.remove(key);
      if (entry == null) continue;
      _bytes -= entry.bytes;
      entry.image.dispose();
    }
  }

  List<String> _fallbackTiers(String tier) {
    switch (tier) {
      case 't256':
        return const <String>['t512', 'original'];
      case 't512':
        return const <String>['t256', 'original'];
      default:
        return const <String>['t512', 't256'];
    }
  }

  @override
  void dispose() {
    _disposed = true;
    for (final task in _queue) {
      final completer = _inflight.remove(task.key);
      if (completer != null && !completer.isCompleted) {
        completer.complete(null);
      }
    }
    _queue.clear();
    _pathCache.clear();
    for (final entry in _cache.values) {
      entry.image.dispose();
    }
    _cache.clear();
    _bytes = 0;
    super.dispose();
  }
}

class _ImageKey {
  const _ImageKey(this.filePath, this.targetMaxDim);

  final String filePath;
  final int targetMaxDim;

  @override
  int get hashCode => Object.hash(filePath, targetMaxDim);

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is _ImageKey &&
          other.filePath == filePath &&
          other.targetMaxDim == targetMaxDim;
}

class _PoolEntry {
  const _PoolEntry(this.image, this.bytes);

  final ui.Image image;
  final int bytes;
}

class _DecodeTask {
  const _DecodeTask(this.key, this.item, this.tier);

  final _ImageKey key;
  final WallItemDto item;
  final String tier;
}
