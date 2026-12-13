import 'dart:async';
import 'dart:io';

import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';
import '../wall/image_paths.dart';
import 'web_parity_format.dart';

const Color _surface = Color(0xFF0C0C0C);
const Color _elevated = Color(0xFF161616);
const Color _ink = Color(0xFFF7F4EE);
const Color _muted = Color(0xFF8F8F92);
const Color _hairline = Color(0x17F7F4EE);

/// Centered cold-import progress lightbox.
class ImportLabModal extends StatefulWidget {
  const ImportLabModal({super.key, required this.controller});

  final AppController controller;

  @override
  State<ImportLabModal> createState() => _ImportLabModalState();
}

class _ImportLabModalState extends State<ImportLabModal> {
  ImportLabStatusDto? _status;
  List<WallItemDto> _recent = const <WallItemDto>[];
  String? _error;
  bool _refreshing = false;
  bool _mutating = false;
  Timer? _timer;

  AppController get _controller => widget.controller;

  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _refresh() async {
    if (_refreshing) return;
    _refreshing = true;
    try {
      final status = await _controller.backend.getImportLabStatus();
      final recent = await _controller.backend.getRecentImports(limit: 60);
      if (!mounted) return;
      setState(() {
        _status = status;
        _recent = recent;
        _error = null;
      });
    } catch (error) {
      if (!mounted) return;
      setState(() => _error = '$error');
    } finally {
      _refreshing = false;
      if (mounted) _schedule();
    }
  }

  void _schedule({bool force = false}) {
    _timer?.cancel();
    final scanning =
        force || (_status?.scanning ?? _controller.isScanning);
    if (!scanning) return;
    _timer = Timer(const Duration(seconds: 1), () {
      if (mounted) unawaited(_refresh());
    });
  }

  Future<void> _stopScan() async {
    if (_mutating) return;
    setState(() => _mutating = true);
    try {
      await _controller.stopScan();
      await _refresh();
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _resumeScan() async {
    if (_mutating) return;
    setState(() => _mutating = true);
    try {
      await _controller.triggerScan();
      await _refresh();
      if (mounted) _schedule(force: true);
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _toggleFavorite(WallItemDto item) async {
    if (_mutating) return;
    setState(() => _mutating = true);
    try {
      await _controller.toggleFavorite(item);
      await _refresh();
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _cycleStar(WallItemDto item) async {
    if (_mutating) return;
    setState(() => _mutating = true);
    try {
      final next = item.star >= 5 ? 0 : item.star + 1;
      await _controller.setStar(item, next);
      await _refresh();
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  void _openDetail(WallItemDto item) {
    _controller.closeImportLab();
    _controller.openDetailItem(item);
  }

  @override
  Widget build(BuildContext context) {
    final status = _status;
    return Stack(
      key: const ValueKey<String>('import-lab-scrim'),
      children: <Widget>[
        Positioned.fill(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: _controller.closeImportLab,
            child: const ColoredBox(color: Color(0xC2070707)),
          ),
        ),
        Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 960, maxHeight: 700),
            child: Padding(
              padding: const EdgeInsets.all(24),
              child: Container(
                key: const ValueKey<String>('import-lab-modal'),
                decoration: BoxDecoration(
                  color: _surface,
                  borderRadius: BorderRadius.circular(16),
                  border: Border.all(color: _hairline),
                  boxShadow: const <BoxShadow>[
                    BoxShadow(
                      color: Color(0x99000000),
                      blurRadius: 36,
                      offset: Offset(0, 16),
                    ),
                  ],
                ),
                clipBehavior: Clip.antiAlias,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    _buildHeader(),
                    if (_error != null)
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 18,
                          vertical: 7,
                        ),
                        color: KanalibColors.favorite.withValues(alpha: 0.12),
                        child: Text(
                          _error!,
                          style: const TextStyle(
                            color: KanalibColors.favorite,
                            fontSize: 11.5,
                          ),
                        ),
                      ),
                    if (status != null) _buildProgress(status),
                    if (status != null && status.hasSummary)
                      _buildSummary(status),
                    Expanded(child: _buildRecentGrid()),
                  ],
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _buildHeader() {
    final status = _status;
    return Container(
      padding: const EdgeInsets.fromLTRB(18, 13, 12, 11),
      decoration: const BoxDecoration(
        color: _elevated,
        border: Border(bottom: BorderSide(color: _hairline)),
      ),
      child: Row(
        children: <Widget>[
          const Icon(
            Icons.move_to_inbox_outlined,
            size: 18,
            color: KanalibColors.accent,
          ),
          const SizedBox(width: 8),
          const Text(
            '冷导入灯箱',
            style: TextStyle(
              color: _ink,
              fontSize: 15,
              fontWeight: FontWeight.w700,
              letterSpacing: -0.2,
            ),
          ),
          const SizedBox(width: 10),
          Text(
            status == null
                ? '正在读取导入状态…'
                : (status.scanning ? '扫描进行中' : '最近一次导入'),
            style: const TextStyle(color: _muted, fontSize: 11),
          ),
          const Spacer(),
          _LabButton(
            key: const ValueKey<String>('import-lab-close'),
            label: '关闭 (Esc)',
            emphasis: true,
            onTap: _controller.closeImportLab,
          ),
        ],
      ),
    );
  }

  Widget _buildProgress(ImportLabStatusDto status) {
    final total = status.total.toInt();
    final processed = status.processed.toInt();
    final value = total > 0 ? (processed / total).clamp(0.0, 1.0) : null;
    final canResume = !status.scanning;
    final showBar = status.scanning || total > 0;
    return Container(
      padding: const EdgeInsets.fromLTRB(18, 14, 18, 14),
      decoration: const BoxDecoration(
        border: Border(bottom: BorderSide(color: _hairline)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  status.statusText.isEmpty ? status.phase : status.statusText,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: _ink,
                    fontSize: 12,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
              if (status.scanning)
                _LabButton(
                  key: const ValueKey<String>('import-lab-stop'),
                  label: '停止扫描',
                  danger: true,
                  onTap: _mutating ? null : () => unawaited(_stopScan()),
                ),
              if (canResume)
                _LabButton(
                  key: const ValueKey<String>('import-lab-resume'),
                  label: status.cancelled ? '继续扫描' : '重新扫描',
                  emphasis: true,
                  onTap: _mutating ? null : () => unawaited(_resumeScan()),
                ),
            ],
          ),
          if (showBar) ...<Widget>[
            const SizedBox(height: 9),
            ClipRRect(
              borderRadius: BorderRadius.circular(999),
              child: LinearProgressIndicator(
                key: const ValueKey<String>('import-lab-progress'),
                value: value,
                minHeight: 7,
                backgroundColor: _ink.withValues(alpha: 0.06),
                valueColor: const AlwaysStoppedAnimation<Color>(
                  KanalibColors.accent,
                ),
              ),
            ),
          ],
          const SizedBox(height: 10),
          Wrap(
            spacing: 22,
            runSpacing: 8,
            children: <Widget>[
              _LabMetric(
                label: '进度',
                value: total > 0 ? '$processed / $total' : status.phase,
              ),
              _LabMetric(
                label: '吞吐',
                value: '${status.throughput.toStringAsFixed(1)} img/s',
              ),
              _LabMetric(label: 'ETA', value: _formatEta(status.etaSecs)),
              _LabMetric(
                label: '来源',
                value: status.sourceName.isEmpty
                    ? '—'
                    : '${status.sourceName} '
                          '(${status.sourceIndex}/${status.sourceTotal})',
              ),
              _LabMetric(label: '已发现', value: '${status.discovered.toInt()}'),
              if (status.cancelled)
                const _LabMetric(
                  label: '状态',
                  value: '已取消',
                  tone: KanalibColors.favorite,
                ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildSummary(ImportLabStatusDto status) {
    return Container(
      key: const ValueKey<String>('import-lab-summary'),
      margin: const EdgeInsets.fromLTRB(18, 12, 18, 0),
      padding: const EdgeInsets.symmetric(horizontal: 13, vertical: 10),
      decoration: BoxDecoration(
        color: KanalibColors.ratingG.withValues(alpha: 0.08),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(
          color: KanalibColors.ratingG.withValues(alpha: 0.22),
        ),
      ),
      child: Wrap(
        spacing: 18,
        runSpacing: 8,
        children: <Widget>[
          const Text(
            '本次导入',
            style: TextStyle(
              color: KanalibColors.ratingG,
              fontSize: 11.5,
              fontWeight: FontWeight.w700,
            ),
          ),
          _SummaryChip(label: '新增', value: status.imported),
          _SummaryChip(label: '更新', value: status.updated),
          _SummaryChip(label: '跳过', value: status.skipped),
          _SummaryChip(label: '移除', value: status.removed),
          _SummaryChip(
            label: '失败',
            value: status.failed,
            tone: status.failed > 0 ? KanalibColors.favorite : null,
          ),
          _SummaryChip(
            label: '耗时',
            value: status.elapsedSecs.round(),
            suffix: 's',
          ),
        ],
      ),
    );
  }

  Widget _buildRecentGrid() {
    if (_recent.isEmpty) {
      return const Center(
        child: Text('暂无最近导入图片', style: TextStyle(color: _muted, fontSize: 12)),
      );
    }
    return LayoutBuilder(
      builder: (context, constraints) {
        return GridView.builder(
          padding: const EdgeInsets.fromLTRB(18, 14, 18, 18),
          gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
            maxCrossAxisExtent: 150,
            mainAxisExtent: 164,
            crossAxisSpacing: 10,
            mainAxisSpacing: 10,
          ),
          itemCount: _recent.length,
          itemBuilder: (context, index) {
            final item = _recent[index];
            return _ImportTile(
              key: ValueKey<String>('import-tile-${item.id}'),
              item: item,
              onOpen: () => _openDetail(item),
              onFavorite: _mutating
                  ? null
                  : () => unawaited(_toggleFavorite(item)),
              onStar: _mutating ? null : () => unawaited(_cycleStar(item)),
            );
          },
        );
      },
    );
  }
}

class _ImportTile extends StatelessWidget {
  const _ImportTile({
    super.key,
    required this.item,
    required this.onOpen,
    required this.onFavorite,
    required this.onStar,
  });

  final WallItemDto item;
  final VoidCallback onOpen;
  final VoidCallback? onFavorite;
  final VoidCallback? onStar;

  @override
  Widget build(BuildContext context) {
    final path = firstExistingImagePath(<String?>[
      item.thumb512,
      item.thumb256,
      item.path,
    ]);
    final title = item.title.trim().isEmpty
        ? fileNameOf(item.path)
        : item.title;
    return Container(
      decoration: BoxDecoration(
        color: _elevated,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: _hairline),
      ),
      clipBehavior: Clip.antiAlias,
      child: Stack(
        fit: StackFit.expand,
        children: <Widget>[
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: onOpen,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                Expanded(
                  child: path.isEmpty
                      ? const ColoredBox(
                          color: Color(0xFF101012),
                          child: Icon(Icons.image_outlined, color: _muted),
                        )
                      : Image.file(
                          File(path),
                          fit: BoxFit.cover,
                          cacheWidth: 300,
                          gaplessPlayback: true,
                          errorBuilder: (context, error, stack) =>
                              const ColoredBox(
                                color: Color(0xFF101012),
                                child: Icon(
                                  Icons.broken_image_outlined,
                                  color: _muted,
                                ),
                              ),
                        ),
                ),
                Padding(
                  padding: const EdgeInsets.fromLTRB(8, 6, 8, 7),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Text(
                        title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          color: _ink,
                          fontSize: 10.5,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                      const SizedBox(height: 1),
                      Text(
                        '${item.width}×${item.height}',
                        style: const TextStyle(color: _muted, fontSize: 9),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
          Positioned(
            top: 5,
            right: 5,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                _TileAction(
                  key: ValueKey<String>('import-fav-${item.id}'),
                  icon: item.favorite
                      ? Icons.favorite_rounded
                      : Icons.favorite_border_rounded,
                  color: KanalibColors.favorite,
                  onTap: onFavorite,
                ),
                const SizedBox(width: 4),
                _TileAction(
                  key: ValueKey<String>('import-star-${item.id}'),
                  icon: Icons.star_rounded,
                  color: item.star > 0 ? KanalibColors.star : _muted,
                  onTap: onStar,
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _TileAction extends StatelessWidget {
  const _TileAction({
    super.key,
    required this.icon,
    required this.color,
    required this.onTap,
  });

  final IconData icon;
  final Color color;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(999),
      child: Container(
        width: 24,
        height: 24,
        decoration: const BoxDecoration(
          color: Color(0xB30C0C0C),
          shape: BoxShape.circle,
        ),
        child: Icon(icon, size: 14, color: color),
      ),
    );
  }
}

class _SummaryChip extends StatelessWidget {
  const _SummaryChip({
    required this.label,
    required this.value,
    this.suffix = '',
    this.tone,
  });

  final String label;
  final int value;
  final String suffix;
  final Color? tone;

  @override
  Widget build(BuildContext context) {
    return Text(
      '$label $value$suffix',
      style: TextStyle(
        color: tone ?? _ink,
        fontSize: 11,
        fontWeight: FontWeight.w600,
      ),
    );
  }
}

class _LabMetric extends StatelessWidget {
  const _LabMetric({required this.label, required this.value, this.tone});

  final String label;
  final String value;
  final Color? tone;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Text(label, style: const TextStyle(color: _muted, fontSize: 9.5)),
        const SizedBox(height: 2),
        Text(
          value,
          style: TextStyle(
            color: tone ?? _ink,
            fontSize: 11.5,
            fontWeight: FontWeight.w600,
          ),
        ),
      ],
    );
  }
}

class _LabButton extends StatelessWidget {
  const _LabButton({
    super.key,
    required this.label,
    required this.onTap,
    this.emphasis = false,
    this.danger = false,
  });

  final String label;
  final VoidCallback? onTap;
  final bool emphasis;
  final bool danger;

  @override
  Widget build(BuildContext context) {
    final color = danger
        ? KanalibColors.favorite
        : (emphasis ? KanalibColors.accent : _ink);
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(7),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        decoration: BoxDecoration(
          color: (emphasis || danger)
              ? color.withValues(alpha: 0.1)
              : _ink.withValues(alpha: 0.04),
          borderRadius: BorderRadius.circular(7),
          border: Border.all(
            color: (emphasis || danger)
                ? color.withValues(alpha: 0.26)
                : _hairline,
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: onTap == null ? _muted : color,
            fontSize: 10.5,
            fontWeight: FontWeight.w600,
          ),
        ),
      ),
    );
  }
}

String _formatEta(BigInt? eta) {
  if (eta == null) return '—';
  final seconds = eta.toInt();
  if (seconds < 0) return '—';
  if (seconds < 60) return '${seconds}s';
  final minutes = seconds ~/ 60;
  final rest = seconds % 60;
  return '${minutes}m ${rest}s';
}
