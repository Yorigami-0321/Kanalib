import 'dart:math' as math;
import 'dart:ui' show Offset, Size;

import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';

import 'world_layout.dart';

/// Camera constants shared with the web wall so motion feels the same.
abstract final class WallCameraDefaults {
  static const gap = 4.0;
  static const targetRowHeight = 268.0;
  static const zoomMin = 0.35;
  static const zoomMax = 2.2;
  static const inertiaTauSeconds = 0.2;
  static const pushInDuration = Duration(milliseconds: 300);
  static const pullBackDuration = Duration(milliseconds: 260);
  static const jumpDuration = Duration(milliseconds: 480);
  static const homeDuration = Duration(milliseconds: 420);
  static const bounceMax = 28.0;
  static const bounceDuration = Duration(milliseconds: 220);
  static const rebaseLimit = 1e7;
  static const zoomPipHold = Duration(milliseconds: 800);
  static const zoomPipFade = Duration(milliseconds: 300);
}

enum WallCameraAnimation { none, pushIn, pullBack, jump, home, focus }

/// Camera over an infinitely tiled or finite justified-rows world.
///
/// Screen coordinates are `(world - origin) * zoom - camera`. The origin is a
/// whole-cell reference frame offset, so recentering never grows DOM/canvas
/// coordinates without bound.
class WallCameraController extends ChangeNotifier {
  WallCameraController({
    double x = 0,
    double y = 0,
    double zoom = 1,
    Size viewport = Size.zero,
    Size worldSize = Size.zero,
    Size cellSize = const Size(1200, 800),
    bool infinite = true,
  }) {
    _x = x;
    _y = y;
    _zoom = _clampZoomValue(zoom);
    _viewport = viewport;
    _worldSize = worldSize;
    _cellSize = cellSize;
    _infinite = infinite;
  }

  double _x = 0;
  double _y = 0;
  double _zoom = 1;
  double _vx = 0;
  double _vy = 0;
  Size _viewport = Size.zero;
  Size _worldSize = Size.zero;
  Size _cellSize = const Size(1200, 800);
  bool _infinite = true;
  double _leftInset = 0;
  Offset _origin = Offset.zero;
  Offset _bounce = Offset.zero;
  Offset _bouncePeak = Offset.zero;
  Duration _bounceElapsed = Duration.zero;
  bool _bounceActive = false;
  _CameraTween? _tween;
  _PushSnapshot? _pushedFrom;
  _PushSnapshot? _preFocusSnapshot;
  Ticker? _ticker;
  TickerProvider? _tickerOwner;
  Duration? _lastTick;
  Duration _pipElapsed = Duration.zero;
  bool _pipActive = false;
  bool _disposed = false;

  double get x => _x;
  double get y => _y;
  double get zoom => _zoom;
  double get vx => _vx;
  double get vy => _vy;
  Size get viewport => _viewport;
  Size get worldSize => _worldSize;
  Size get cellSize => _cellSize;
  bool get infinite => _infinite;
  Offset get origin => _origin;
  Offset get bounceOffset => _bounce;
  double get bounceX => _bounce.dx;
  double get bounceY => _bounce.dy;
  WallCameraAnimation get activeAnimation =>
      _tween?.animation ?? WallCameraAnimation.none;
  bool get hasPushSnapshot => _pushedFrom != null;
  bool get hasTicker => _ticker != null;
  bool get tickerActive => _ticker?.isActive ?? false;

  int get zoomPercent => (_zoom * 100).round();
  String get zoomLabel => '$zoomPercent%';

  /// Opacity of the temporary bottom-center zoom pill.
  double get zoomPipOpacity {
    if (!_pipActive) return 0;
    final ms = _pipElapsed.inMilliseconds;
    const holdMs = 800;
    const fadeMs = 300;
    if (ms <= holdMs) return 1;
    if (ms >= holdMs + fadeMs) return 0;
    return 1 - (ms - holdMs) / fadeMs;
  }

  set x(double value) => setCamera(x: value);
  set y(double value) => setCamera(y: value);
  set zoom(double value) => setCamera(zoom: value);
  set origin(Offset value) => setCamera(origin: value);

  set viewport(Size value) {
    if (value == _viewport) return;
    _preserveWorldCenterOnResize(value);
    _viewport = value;
    _applyClamp();
    _emit();
  }

  set worldSize(Size value) {
    if (value == _worldSize) return;
    _worldSize = value;
    _applyClamp();
    _emit();
  }

  set infinite(bool value) {
    if (value == _infinite) return;
    _infinite = value;
    _applyClamp();
    _emit();
  }

  set cellSize(Size value) {
    if (value == _cellSize) return;
    _cellSize = value;
    _emit();
  }

  /// Updates layout inputs during build without emitting a notification.
  void configure({
    Size? viewport,
    Size? worldSize,
    bool? infinite,
    Size? cellSize,
    Offset? origin,
    double? leftInset,
  }) {
    if (viewport != null && viewport != _viewport) {
      _preserveWorldCenterOnResize(viewport);
      _viewport = viewport;
    }
    if (worldSize != null) _worldSize = worldSize;
    if (infinite != null) _infinite = infinite;
    if (cellSize != null) _cellSize = cellSize;
    if (origin != null) _origin = origin;
    if (leftInset != null) _leftInset = math.max(0, leftInset);
    _applyClamp();
  }

  void setCamera({double? x, double? y, double? zoom, Offset? origin}) {
    _tween = null;
    _vx = 0;
    _vy = 0;
    if (x != null) _x = x;
    if (y != null) _y = y;
    if (zoom != null) _zoom = _clampZoomValue(zoom);
    if (origin != null) _origin = origin;
    _applyClamp();
    rebaseIfNeeded();
    _emit();
  }

  void attachTicker(TickerProvider provider) {
    if (identical(provider, _tickerOwner) && _ticker != null) return;
    detachTicker();
    _lastTick = null;
    _ticker = provider.createTicker(_handleTick);
    _tickerOwner = provider;
    _syncTicker();
  }

  void detachTicker([TickerProvider? owner]) {
    if (owner != null && !identical(owner, _tickerOwner)) return;
    _ticker?.dispose();
    _ticker = null;
    _tickerOwner = null;
    _lastTick = null;
  }

  /// Moves the camera in screen pixels (content follows the opposite sign).
  void panBy(Offset delta) {
    final cancellingPullBack =
        _tween?.animation == WallCameraAnimation.pullBack;
    _tween = null;
    if (cancellingPullBack) _pushedFrom = null;
    _preFocusSnapshot = null;
    _vx = 0;
    _vy = 0;
    _x += delta.dx;
    _y += delta.dy;
    _applyClamp();
    rebaseIfNeeded();
    _emit();
  }

  /// Starts exponential inertia. Velocity is camera px/s.
  void fling(Offset velocity) {
    final cancellingPullBack =
        _tween?.animation == WallCameraAnimation.pullBack;
    _tween = null;
    if (cancellingPullBack) _pushedFrom = null;
    _preFocusSnapshot = null;
    _bounceActive = false;
    _bounce = Offset.zero;
    _vx = velocity.dx.isFinite ? velocity.dx : 0;
    _vy = velocity.dy.isFinite ? velocity.dy : 0;
    if (velocity.distance < 15) {
      _vx = 0;
      _vy = 0;
    }
    _emit();
  }

  /// Zooms by [factor] while keeping the world point under [focalPoint] fixed.
  void zoomAt(Offset focalPoint, double factor) {
    if (!factor.isFinite || factor <= 0) return;
    final nextZoom = _clampZoomValue(_zoom * factor);
    if ((nextZoom - _zoom).abs() < 1e-9) {
      _flashZoom();
      _emit();
      return;
    }
    final worldX = (_x + focalPoint.dx) / _zoom + _origin.dx;
    final worldY = (_y + focalPoint.dy) / _zoom + _origin.dy;
    final cancellingPullBack =
        _tween?.animation == WallCameraAnimation.pullBack;
    _tween = null;
    if (cancellingPullBack) _pushedFrom = null;
    _preFocusSnapshot = null;
    _vx = 0;
    _vy = 0;
    _zoom = nextZoom;
    _x = (worldX - _origin.dx) * nextZoom - focalPoint.dx;
    _y = (worldY - _origin.dy) * nextZoom - focalPoint.dy;
    _applyClamp();
    rebaseIfNeeded();
    _flashZoom();
    _emit();
  }

  void zoomBy(double factor) {
    zoomAt(Offset(_viewport.width / 2, _viewport.height / 2), factor);
  }

  void zoomReset() => zoomBy(1 / _zoom);

  void goHome() {
    _vx = 0;
    _vy = 0;
    _tween = null;
    if (_infinite) {
      _origin = Offset.zero;
      final targetX = _cellSize.width / 2 * _zoom - _viewport.width / 2;
      final targetY = _cellSize.height / 2 * _zoom - _viewport.height / 2;
      _animateTo(
        targetX: targetX,
        targetY: targetY,
        targetZoom: _zoom,
        duration: WallCameraDefaults.homeDuration,
        animation: WallCameraAnimation.home,
      );
    } else {
      _animateTo(
        targetX: 0,
        targetY: 0,
        targetZoom: _zoom,
        duration: WallCameraDefaults.homeDuration,
        animation: WallCameraAnimation.home,
      );
    }
    _emit();
  }

  /// Jumps 6–15 cells away; the same seed always produces the same hop.
  void jumpRandom(int seed) {
    final random = math.Random(seed);
    final cells = 6 + random.nextInt(10);
    final signX = random.nextBool() ? 1 : -1;
    final signY = random.nextBool() ? 1 : -1;
    final centerX = _origin.dx + (_x + _viewport.width / 2) / _zoom;
    final centerY = _origin.dy + (_y + _viewport.height / 2) / _zoom;
    final worldX = centerX + signX * cells * _cellSize.width;
    final worldY = centerY + signY * cells * _cellSize.height;
    _vx = 0;
    _vy = 0;
    _tween = null;
    _animateTo(
      targetX: (worldX - _origin.dx) * _zoom - _viewport.width / 2,
      targetY: (worldY - _origin.dy) * _zoom - _viewport.height / 2,
      targetZoom: _zoom,
      duration: WallCameraDefaults.jumpDuration,
      animation: WallCameraAnimation.jump,
    );
    _emit();
  }

  /// Pushes the camera toward [rect] so detail opens from the same space.
  void pushInToRect(TileRect rect, {VoidCallback? onComplete}) {
    if (rect.isEmpty || _viewport.isEmpty) return;
    final fit = math.min(_viewport.width / rect.w, _viewport.height / rect.h);
    final targetZoom = _clampZoomValue(math.max(_zoom, fit));
    final preFocus = _preFocusSnapshot;
    if (preFocus != null) {
      _pushedFrom ??= preFocus;
      _preFocusSnapshot = null;
    }
    _pushedFrom ??= _snapshot();
    _vx = 0;
    _vy = 0;
    _tween = null;
    _animateTo(
      targetX: (rect.centerX - _origin.dx) * targetZoom - _viewport.width / 2,
      targetY: (rect.centerY - _origin.dy) * targetZoom - _viewport.height / 2,
      targetZoom: targetZoom,
      duration: WallCameraDefaults.pushInDuration,
      animation: WallCameraAnimation.pushIn,
      onComplete: onComplete,
    );
    _emit();
  }

  /// Pans just enough to bring [rect] fully inside the safe viewport area.
  ///
  /// Used by the wall focus interaction when a card sits near an edge. Zoom is
  /// left untouched so the card lift itself stays a separate visual transform.
  void focusOnRect(TileRect rect, {double inset = 28, double leftInset = 0}) {
    if (rect.isEmpty || _viewport.isEmpty) return;
    _preFocusSnapshot ??= _snapshot();
    final safeLeft = math.max(0.0, leftInset) + inset;
    final screenLeft = (rect.x - _origin.dx) * _zoom - _x;
    final screenTop = (rect.y - _origin.dy) * _zoom - _y;
    final screenRight = screenLeft + rect.w * _zoom;
    final screenBottom = screenTop + rect.h * _zoom;
    final fullyVisible =
        screenLeft >= safeLeft &&
        screenTop >= inset &&
        screenRight <= _viewport.width - inset &&
        screenBottom <= _viewport.height - inset;
    if (fullyVisible) return;
    final worldLeft = (rect.x - _origin.dx) * _zoom;
    final worldTop = (rect.y - _origin.dy) * _zoom;
    final worldRight = (rect.right - _origin.dx) * _zoom;
    final worldBottom = (rect.bottom - _origin.dy) * _zoom;
    final usableWidth = _viewport.width - safeLeft - inset;
    final targetX = worldRight - worldLeft > usableWidth
        ? (rect.centerX - _origin.dx) * _zoom -
              (safeLeft + usableWidth / 2)
        : screenLeft < safeLeft
        ? worldLeft - safeLeft
        : worldRight - (_viewport.width - inset);
    final targetY = worldBottom - worldTop > _viewport.height - inset * 2
        ? (rect.centerY - _origin.dy) * _zoom - _viewport.height / 2
        : screenTop < inset
        ? worldTop - inset
        : worldBottom - (_viewport.height - inset);
    _vx = 0;
    _vy = 0;
    _tween = null;
    _animateTo(
      targetX: targetX,
      targetY: targetY,
      targetZoom: _zoom,
      duration: WallCameraDefaults.pullBackDuration,
      animation: WallCameraAnimation.focus,
    );
    _emit();
  }

  void pullBack({VoidCallback? onComplete}) {
    final from = _pushedFrom;
    _preFocusSnapshot = null;
    if (from == null) {
      onComplete?.call();
      return;
    }
    _vx = 0;
    _vy = 0;
    _tween = null;

    _animateTo(
      targetX:
          (from.centerX - _origin.dx) * from.zoom - _viewport.width / 2,
      targetY:
          (from.centerY - _origin.dy) * from.zoom - _viewport.height / 2,
      targetZoom: from.zoom,
      duration: WallCameraDefaults.pullBackDuration,
      animation: WallCameraAnimation.pullBack,
      onComplete: () {
        _pushedFrom = null;
        onComplete?.call();
      },
    );
    _emit();
  }

  void cancelPush() {
    _pushedFrom = null;
    _preFocusSnapshot = null;
    _tween = null;
    _vx = 0;
    _vy = 0;
    _emit();
  }

  /// Re-centers the reference frame when canvas coordinates grow too large.
  bool rebaseIfNeeded() {
    if (!_infinite || _zoom <= 0 || !_zoom.isFinite) return false;
    if (_cellSize.width <= 0 || _cellSize.height <= 0) return false;
    if (_x.abs() < WallCameraDefaults.rebaseLimit &&
        _y.abs() < WallCameraDefaults.rebaseLimit) {
      return false;
    }
    final kx = (_x / (_cellSize.width * _zoom)).round();
    final ky = (_y / (_cellSize.height * _zoom)).round();
    if (kx == 0 && ky == 0) return false;
    _shiftFrame(kx * _cellSize.width, ky * _cellSize.height);
    return true;
  }

  /// Test hook: advances motion without an attached [Ticker].
  @visibleForTesting
  void debugAdvance(Duration delta) => _advance(delta);

  void _handleTick(Duration elapsed) {
    final previous = _lastTick;
    _lastTick = elapsed;
    if (previous == null) return;
    final micros = (elapsed - previous).inMicroseconds;
    _advance(Duration(microseconds: math.min(64000, math.max(0, micros))));
  }

  void _advance(Duration delta) {
    if (_disposed) return;
    final dtMs = math.max(0.0, delta.inMicroseconds / 1000.0);
    final dt = dtMs / 1000.0;
    var changed = false;

    final tween = _tween;
    if (tween != null) {
      tween.elapsed += Duration(milliseconds: dtMs.round());
      final durationMs = math.max(1, tween.duration.inMilliseconds);
      final progress = math.min(1.0, tween.elapsed.inMilliseconds / durationMs);
      final remaining = 1 - progress;
      final eased = 1 - remaining * remaining * remaining;
      _x = tween.fromX + (tween.toX - tween.fromX) * eased;
      _y = tween.fromY + (tween.toY - tween.fromY) * eased;
      _zoom = tween.fromZoom + (tween.toZoom - tween.fromZoom) * eased;
      changed = true;
      if (progress >= 1) {
        _x = tween.toX;
        _y = tween.toY;
        _zoom = tween.toZoom;
        _tween = null;
        tween.onComplete?.call();
      }
    } else if (_vx.abs() > 0.01 || _vy.abs() > 0.01) {
      final decay = math.exp(-dt / WallCameraDefaults.inertiaTauSeconds);
      _vx *= decay;
      _vy *= decay;
      final wantedX = _x + _vx * dt;
      final wantedY = _y + _vy * dt;
      final clamped = _clampPosition(wantedX, wantedY, _zoom);
      _x = clamped.dx;
      _y = clamped.dy;
      if ((wantedX - clamped.dx).abs() > 0.001 ||
          (wantedY - clamped.dy).abs() > 0.001) {
        _kickBounce(wantedX - clamped.dx, wantedY - clamped.dy);
        _vx = 0;
        _vy = 0;
      } else if (_vx.hypot(_vy) < 15) {
        _vx = 0;
        _vy = 0;
      }
      changed = true;
    }

    if (_bounceActive) {
      _bounceElapsed += Duration(milliseconds: dtMs.round());
      final progress = math.min(
        1.0,
        _bounceElapsed.inMilliseconds /
            WallCameraDefaults.bounceDuration.inMilliseconds,
      );
      final k = math.pow(1 - progress, 1.6).toDouble();
      _bounce = Offset(_bouncePeak.dx * k, _bouncePeak.dy * k);
      changed = true;
      if (progress >= 1) {
        _bounce = Offset.zero;
        _bouncePeak = Offset.zero;
        _bounceElapsed = Duration.zero;
        _bounceActive = false;
      }
    }

    if (_pipActive) {
      _pipElapsed += Duration(milliseconds: dtMs.round());
      final fadeEnd =
          WallCameraDefaults.zoomPipHold + WallCameraDefaults.zoomPipFade;
      if (_pipElapsed >= fadeEnd) {
        _pipElapsed = fadeEnd;
        _pipActive = false;
      }
      changed = true;
    }

    if (changed) {
      rebaseIfNeeded();
      _emit();
    } else {
      _syncTicker();
    }
  }

  void _animateTo({
    required double targetX,
    required double targetY,
    required double targetZoom,
    required Duration duration,
    required WallCameraAnimation animation,
    VoidCallback? onComplete,
  }) {
    final clampedZoom = _clampZoomValue(targetZoom);
    final clamped = _clampPosition(targetX, targetY, clampedZoom);
    _tween = _CameraTween(
      fromX: _x,
      fromY: _y,
      fromZoom: _zoom,
      toX: clamped.dx,
      toY: clamped.dy,
      toZoom: clampedZoom,
      duration: duration,
      animation: animation,
      onComplete: onComplete,
    );
  }

  void _applyClamp() {
    final clamped = _clampPosition(_x, _y, _zoom);
    _x = clamped.dx;
    _y = clamped.dy;
  }

  Offset _clampPosition(double x, double y, double zoom) {
    if (_infinite ||
        _worldSize.width <= 0 ||
        _worldSize.height <= 0 ||
        _viewport.width <= 0 ||
        _viewport.height <= 0) {
      return Offset(x.isFinite ? x : 0, y.isFinite ? y : 0);
    }
    final worldW = _worldSize.width * zoom;
    final worldH = _worldSize.height * zoom;
    double minX;
    double maxX;
    if (worldW >= _viewport.width) {
      minX = -_leftInset;
      maxX = worldW - _viewport.width;
    } else {
      minX = (worldW - _viewport.width) / 2;
      maxX = minX;
    }
    final maxY = math.max(0.0, worldH - _viewport.height);
    return Offset(
      x.clamp(minX, maxX).toDouble(),
      y.clamp(0.0, maxY).toDouble(),
    );
  }

  void _kickBounce(double overX, double overY) {
    final peakX = (-overX).clamp(
      -WallCameraDefaults.bounceMax,
      WallCameraDefaults.bounceMax,
    );
    final peakY = (-overY).clamp(
      -WallCameraDefaults.bounceMax,
      WallCameraDefaults.bounceMax,
    );
    if (peakX.abs() < 1 && peakY.abs() < 1) return;
    _bouncePeak = Offset(peakX.toDouble(), peakY.toDouble());
    _bounceElapsed = Duration.zero;
    _bounce = _bouncePeak;
    _bounceActive = true;
  }

  void _shiftFrame(double dxWorld, double dyWorld) {
    _x -= dxWorld * _zoom;
    _y -= dyWorld * _zoom;
    _origin = Offset(_origin.dx + dxWorld, _origin.dy + dyWorld);
    final tween = _tween;
    if (tween != null) {
      tween.fromX -= dxWorld * tween.fromZoom;
      tween.fromY -= dyWorld * tween.fromZoom;
      tween.toX -= dxWorld * tween.toZoom;
      tween.toY -= dyWorld * tween.toZoom;
    }
  }

  void _preserveWorldCenterOnResize(Size next) {
    final old = _viewport;
    if (old.isEmpty || next.isEmpty) return;
    if (old.width == next.width && old.height == next.height) return;
    _x -= (next.width - old.width) / 2;
    _y -= (next.height - old.height) / 2;
  }

  _PushSnapshot _snapshot() {
    final centerX = _origin.dx + (_x + _viewport.width / 2) / _zoom;
    final centerY = _origin.dy + (_y + _viewport.height / 2) / _zoom;
    return _PushSnapshot(centerX: centerX, centerY: centerY, zoom: _zoom);
  }

  void _flashZoom() {
    _pipActive = true;
    _pipElapsed = Duration.zero;
  }

  void _emit() {
    if (_disposed) return;
    notifyListeners();
    _syncTicker();
  }

  void _syncTicker() {
    final ticker = _ticker;
    if (ticker == null) return;
    final needsTicks =
        _tween != null ||
        _vx.abs() > 0.01 ||
        _vy.abs() > 0.01 ||
        _bounceActive ||
        _pipActive;
    if (needsTicks) {
      if (!ticker.isActive) {
        _lastTick = null;
        ticker.start();
      }
    } else if (ticker.isActive) {
      ticker.stop();
      _lastTick = null;
    }
  }

  static double _clampZoomValue(double zoom) {
    if (!zoom.isFinite || zoom <= 0) return 1;
    return zoom
        .clamp(WallCameraDefaults.zoomMin, WallCameraDefaults.zoomMax)
        .toDouble();
  }

  @override
  void dispose() {
    _disposed = true;
    detachTicker();
    super.dispose();
  }
}

class _CameraTween {
  _CameraTween({
    required this.fromX,
    required this.fromY,
    required this.fromZoom,
    required this.toX,
    required this.toY,
    required this.toZoom,
    required this.duration,
    required this.animation,
    this.onComplete,
  });

  double fromX;
  double fromY;
  final double fromZoom;
  double toX;
  double toY;
  final double toZoom;
  final Duration duration;
  final WallCameraAnimation animation;
  final VoidCallback? onComplete;
  Duration elapsed = Duration.zero;
}

class _PushSnapshot {
  _PushSnapshot({
    required this.centerX,
    required this.centerY,
    required this.zoom,
  });

  final double centerX;
  final double centerY;
  final double zoom;
}

extension on double {
  double hypot(double other) => math.sqrt(this * this + other * other);
}
