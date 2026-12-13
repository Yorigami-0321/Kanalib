import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';

/// Ambient bottom-right status surface.
///
/// It renders nothing at all while the library is idle; the pill only exists
/// for an active scan, a library error, or a pending backup restore.
class StatusPill extends StatelessWidget {
  const StatusPill({super.key, required this.controller, this.onOpenImportLab});

  final AppController controller;
  final VoidCallback? onOpenImportLab;

  @override
  Widget build(BuildContext context) {
    final snapshot = controller.statusSnapshot;
    if (snapshot == null) return const SizedBox.shrink();

    if (snapshot.scanning) {
      final total = snapshot.scanTotal.toInt();
      final processed = snapshot.processed.toInt();
      final progress = total > 0 ? '$processed/$total' : snapshot.phase;
      return MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          key: const ValueKey<String>('status-pill'),
          behavior: HitTestBehavior.opaque,
          onTap: onOpenImportLab ?? controller.openImportLab,
          child: _Pill(
            tint: const Color(0xD9121212),
            borderColor: const Color(0x338F8F92),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                const SizedBox(
                  width: 12,
                  height: 12,
                  child: CircularProgressIndicator(
                    strokeWidth: 1.6,
                    color: KanalibColors.accent,
                  ),
                ),
                const SizedBox(width: 9),
                Text(
                  '扫描中 · $progress',
                  style: const TextStyle(
                    color: KanalibColors.ink,
                    fontSize: 11,
                    fontWeight: FontWeight.w600,
                  ),
                ),
                const SizedBox(width: 6),
                _PillButton(
                  key: const ValueKey<String>('status-pill-stop'),
                  label: '×',
                  tooltip: '停止扫描',
                  onTap: () => unawaited(controller.stopScan()),
                ),
              ],
            ),
          ),
        ),
      );
    }

    final error = snapshot.lastError?.trim();
    if (error != null && error.isNotEmpty) {
      return _Pill(
        key: const ValueKey<String>('status-pill'),
        tint: const Color(0xD92A1B12),
        borderColor: const Color(0x66F5C451),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            const Icon(
              Icons.error_outline_rounded,
              size: 14,
              color: Color(0xFFF5C451),
            ),
            const SizedBox(width: 8),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 250),
              child: Text(
                error,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(color: Color(0xFFF7E6C4), fontSize: 11),
              ),
            ),
            const SizedBox(width: 8),
            _PillButton(
              key: const ValueKey<String>('status-pill-retry'),
              label: '重试',
              tooltip: '重新排队失败任务',
              onTap: () => unawaited(controller.retryFailed()),
            ),
          ],
        ),
      );
    }

    final restoreHint = snapshot.pendingRestoreHint?.trim();
    if (restoreHint != null && restoreHint.isNotEmpty) {
      return _Pill(
        key: const ValueKey<String>('status-pill'),
        tint: const Color(0xD9121212),
        borderColor: const Color(0x338F8F92),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            const Icon(
              Icons.restore_rounded,
              size: 14,
              color: KanalibColors.accent,
            ),
            const SizedBox(width: 8),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 250),
              child: Text(
                restoreHint,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(color: KanalibColors.ink, fontSize: 11),
              ),
            ),
            const SizedBox(width: 8),
            _PillButton(
              key: const ValueKey<String>('status-pill-cancel-restore'),
              label: '取消',
              tooltip: '取消待恢复的备份',
              onTap: () => unawaited(controller.cancelPendingRestore()),
            ),
          ],
        ),
      );
    }

    return const SizedBox.shrink();
  }
}

class _Pill extends StatelessWidget {
  const _Pill({
    super.key,
    required this.child,
    required this.tint,
    required this.borderColor,
  });

  final Widget child;
  final Color tint;
  final Color borderColor;

  @override
  Widget build(BuildContext context) {
    return FrostedSurface(
      tint: tint,
      borderColor: borderColor,
      borderRadius: const BorderRadius.all(Radius.circular(999)),
      blur: 14,
      padding: const EdgeInsets.fromLTRB(12, 7, 8, 7),
      boxShadow: const <BoxShadow>[
        BoxShadow(
          color: Color(0x66000000),
          blurRadius: 18,
          offset: Offset(0, 6),
        ),
      ],
      child: child,
    );
  }
}

class _PillButton extends StatelessWidget {
  const _PillButton({
    super.key,
    required this.label,
    required this.tooltip,
    required this.onTap,
  });

  final String label;
  final String tooltip;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(999),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
          decoration: BoxDecoration(
            color: KanalibColors.ink.withValues(alpha: 0.07),
            borderRadius: BorderRadius.circular(999),
          ),
          child: Text(
            label,
            style: const TextStyle(
              color: KanalibColors.ink,
              fontSize: 10.5,
              fontWeight: FontWeight.w600,
            ),
          ),
        ),
      ),
    );
  }
}
