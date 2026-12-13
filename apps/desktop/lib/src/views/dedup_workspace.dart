import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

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

/// Full-stage duplicate review workspace opened with Ctrl+Shift+D.
class DedupWorkspace extends StatefulWidget {
  const DedupWorkspace({
    super.key,
    required this.controller,
    this.enableWindowChrome = false,
  });

  final AppController controller;
  final bool enableWindowChrome;

  @override
  State<DedupWorkspace> createState() => _DedupWorkspaceState();
}

class _DedupWorkspaceState extends State<DedupWorkspace> {
  final TextEditingController _searchController = TextEditingController();

  String _kind = 'exact';
  String _statusFilter = 'all';
  String _query = '';
  DedupSummaryDto? _summary;
  List<DedupGroupDto> _groups = const <DedupGroupDto>[];
  String? _selectedKey;
  SimilarThresholdPreviewDto? _thresholdPreview;
  int _threshold = 12;
  bool _thresholdReady = false;
  bool _loading = false;
  bool _busy = false;
  String? _error;
  int _generation = 0;
  int _thresholdToken = 0;
  Timer? _searchTimer;
  Timer? _thresholdTimer;
  Timer? _scanTimer;

  AppController get _controller => widget.controller;

  @override
  void initState() {
    super.initState();
    unawaited(_loadAll());
  }

  @override
  void dispose() {
    _searchTimer?.cancel();
    _thresholdTimer?.cancel();
    _scanTimer?.cancel();
    _searchController.dispose();
    super.dispose();
  }

  DedupGroupDto? get _selectedGroup {
    for (final group in _groups) {
      if (group.groupKey == _selectedKey) return group;
    }
    return _groups.isEmpty ? null : _groups.first;
  }

  Future<void> _loadAll() async {
    final generation = ++_generation;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final summary = await _controller.backend.getDedupSummary(kind: _kind);
      final groups = await _controller.backend.listDedupGroups(
        kind: _kind,
        query: _query,
        statusFilter: _statusFilter,
        sort: 'default',
      );
      if (!mounted || generation != _generation) return;
      setState(() {
        _summary = summary;
        _groups = groups;
        if (!_thresholdReady) {
          _threshold = summary.similarThreshold.clamp(0, 32);
          _thresholdReady = true;
        }
        if (_selectedKey == null ||
            !groups.any((group) => group.groupKey == _selectedKey)) {
          _selectedKey = groups.isEmpty ? null : groups.first.groupKey;
        }
        _loading = false;
      });
      if (_kind == 'similar') {
        unawaited(_refreshThresholdPreview(_threshold));
        _scheduleScanRefresh();
      }
    } catch (error) {
      if (!mounted || generation != _generation) return;
      setState(() {
        _loading = false;
        _error = '$error';
      });
    }
  }

  void _scheduleScanRefresh() {
    _scanTimer?.cancel();
    if (!(_summary?.similarScanning ?? false)) return;
    _scanTimer = Timer(const Duration(milliseconds: 1200), () {
      if (!mounted || _kind != 'similar') return;
      unawaited(_loadAll());
    });
  }

  void _setKind(String kind) {
    if (_kind == kind) return;
    _kind = kind;
    _selectedKey = null;
    _thresholdPreview = null;
    _thresholdReady = false;
    _scanTimer?.cancel();
    unawaited(_loadAll());
  }

  void _setStatusFilter(String status) {
    if (_statusFilter == status) return;
    _statusFilter = status;
    unawaited(_loadAll());
  }

  void _onSearchChanged(String value) {
    _query = value;
    _searchTimer?.cancel();
    _searchTimer = Timer(const Duration(milliseconds: 240), () {
      if (mounted) unawaited(_loadAll());
    });
  }

  void _onThresholdChanged(double value) {
    setState(() {
      _threshold = value.round().clamp(0, 32);
      _thresholdPreview = null;
    });
    _thresholdTimer?.cancel();
    _thresholdTimer = Timer(const Duration(milliseconds: 300), () {
      if (mounted) unawaited(_refreshThresholdPreview(_threshold));
    });
  }

  Future<void> _refreshThresholdPreview(int threshold) async {
    final token = ++_thresholdToken;
    try {
      final preview = await _controller.backend.previewSimilarThreshold(
        threshold: threshold,
      );
      if (!mounted || token != _thresholdToken || threshold != _threshold) {
        return;
      }
      setState(() => _thresholdPreview = preview);
    } catch (error) {
      if (!mounted) return;
      setState(() => _error = '$error');
    }
  }

  Future<void> _saveThreshold() async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await _controller.backend.setSimilarThreshold(threshold: _threshold);
      _controller.showToast('已保存相似阈值 $_threshold');
      unawaited(_controller.pollScanStatus());
      await _loadAll();
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('保存阈值失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _startSimilarScan() async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await _controller.backend.startSimilarScan();
      _controller.showToast('已开始相似扫描');
      unawaited(_controller.pollScanStatus());
      await _loadAll();
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('启动相似扫描失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _autoPreselect() async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      final selected = await _controller.backend.preselectDedup(kind: _kind);
      _controller.showToast('已预选 ${selected.toInt()} 个重复组');
      unawaited(_controller.pollScanStatus());
      await _loadAll();
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('自动预选失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _batchTrash() async {
    if (_busy) return;
    List<DedupGroupDto> pending;
    try {
      pending = await _controller.backend.listDedupGroups(
        kind: _kind,
        query: '',
        statusFilter: 'pending',
        sort: 'default',
      );
    } catch (error) {
      _controller.showToast('读取待审核组失败：$error');
      return;
    }
    if (pending.isEmpty) {
      _controller.showToast('没有待处理的重复组');
      return;
    }
    final fileCount = pending.fold<int>(
      0,
      (sum, group) =>
          sum + group.items.where((entry) => !entry.isKeeper).length,
    );
    final bytes = pending.fold<BigInt>(
      BigInt.zero,
      (sum, group) => sum + group.reclaimableBytes,
    );
    if (!mounted) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        backgroundColor: _elevated,
        title: const Text('批量移入回收站', style: TextStyle(color: _ink)),
        content: Text(
          '将处理 ${pending.length} 个重复组，移入回收站 $fileCount 个非保留文件，'
          '预计可释放 ${formatBytes(bytes)}。\n'
          '受保护项目和保留项不会被删除，之后仍可从回收站恢复。',
          style: const TextStyle(color: _muted, fontSize: 13, height: 1.55),
        ),
        actions: <Widget>[
          TextButton(
            key: const ValueKey<String>('dedup-batch-trash-cancel'),
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('取消'),
          ),
          TextButton(
            key: const ValueKey<String>('dedup-batch-trash-confirm'),
            onPressed: () => Navigator.of(context).pop(true),
            style: TextButton.styleFrom(
              foregroundColor: KanalibColors.favorite,
            ),
            child: Text('移入回收站（$fileCount）'),
          ),
        ],
      ),
    );
    if (!(confirmed ?? false) || !mounted) return;
    setState(() => _busy = true);
    try {
      final moved = await _controller.backend.trashPreselectedDedup(
        kind: _kind,
      );
      _controller.showToast('已移入回收站 ${moved.toInt()} 个文件');
      unawaited(_controller.pollScanStatus());
      await _loadAll();
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('批量移入回收站失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _setKeeper(DedupGroupDto group, DedupItemDto entry) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await _controller.backend.setDedupKeeper(
        kind: _kind,
        groupKey: group.groupKey,
        keeperPath: entry.item.path,
      );
      _selectedKey = group.groupKey;
      unawaited(_controller.pollScanStatus());
      await _loadAll();
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('设置保留项失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _markGroup(DedupGroupDto group, String status) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await _controller.backend.markDedupGroup(
        kind: _kind,
        groupKey: group.groupKey,
        status: status,
      );
      _controller.showToast(status == 'ignored' ? '已忽略该组' : '已标记完成');
      unawaited(_controller.pollScanStatus());
      await _loadAll();
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('更新组状态失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _trashGroup(DedupGroupDto group) async {
    if (_busy) return;
    final removals = group.items.where((entry) => !entry.isKeeper).length;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        backgroundColor: _elevated,
        title: const Text('删除非保留项', style: TextStyle(color: _ink)),
        content: Text(
          '将把该组的 $removals 个非保留文件移入回收站，'
          '预计释放 ${formatBytes(group.reclaimableBytes)}。\n'
          '受保护项目会自动跳过。',
          style: const TextStyle(color: _muted, fontSize: 13, height: 1.55),
        ),
        actions: <Widget>[
          TextButton(
            key: const ValueKey<String>('dedup-group-trash-cancel'),
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('取消'),
          ),
          TextButton(
            key: const ValueKey<String>('dedup-group-trash-confirm'),
            onPressed: () => Navigator.of(context).pop(true),
            style: TextButton.styleFrom(
              foregroundColor: KanalibColors.favorite,
            ),
            child: const Text('移入回收站'),
          ),
        ],
      ),
    );
    if (!(confirmed ?? false) || !mounted) return;
    setState(() => _busy = true);
    try {
      final moved = await _controller.backend.trashDedupGroup(
        kind: _kind,
        groupKey: group.groupKey,
      );
      _controller.showToast('已移入回收站 ${moved.toInt()} 个文件');
      _selectedKey = null;
      unawaited(_controller.pollScanStatus());
      await _loadAll();
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('删除非保留项失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _openCompare(DedupGroupDto group) {
    final entries = <DedupItemDto>[...group.items];
    entries.sort((left, right) {
      if (left.isKeeper != right.isKeeper) return left.isKeeper ? -1 : 1;
      final leftArea = left.item.width * left.item.height;
      final rightArea = right.item.width * right.item.height;
      return rightArea.compareTo(leftArea);
    });
    final items = entries
        .take(4)
        .map((entry) => entry.item)
        .toList(growable: false);
    if (items.length < 2) {
      _controller.showToast('该组至少需要 2 张图片才能对比');
      return;
    }
    _controller.openCompare(
      items,
      dedupKind: _kind,
      dedupGroupKey: group.groupKey,
      keeperPath: group.keeperPath,
    );
  }

  @override
  Widget build(BuildContext context) {
    final group = _selectedGroup;
    return Container(
      key: const ValueKey<String>('dedup-workspace'),
      color: _canvas,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          _DedupTopBar(
            kind: _kind,
            statusFilter: _statusFilter,
            summary: _summary,
            searchController: _searchController,
            enableWindowChrome: widget.enableWindowChrome,
            busy: _busy,
            onKindChanged: _setKind,
            onStatusChanged: _setStatusFilter,
            onSearchChanged: _onSearchChanged,
            onPreselect: () => unawaited(_autoPreselect()),
            onBatchTrash: () => unawaited(_batchTrash()),
            onOpenRecycle: () => unawaited(_controller.openRecycleBin()),
            onClose: _controller.closeDedup,
          ),
          if (_kind == 'similar')
            _SimilarThresholdBar(
              threshold: _threshold,
              preview: _thresholdPreview,
              summary: _summary,
              busy: _busy,
              onChanged: _onThresholdChanged,
              onSave: () => unawaited(_saveThreshold()),
              onScan: () => unawaited(_startSimilarScan()),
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
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                SizedBox(
                  width: 336,
                  child: _GroupList(
                    groups: _groups,
                    selectedKey: group?.groupKey,
                    loading: _loading,
                    onSelect: (key) => setState(() => _selectedKey = key),
                  ),
                ),
                Container(width: 1, color: _hairline),
                Expanded(
                  child: group == null
                      ? _DedupEmpty(
                          loading: _loading,
                          kind: _kind,
                          statusFilter: _statusFilter,
                        )
                      : _GroupDetail(
                          group: group,
                          busy: _busy,
                          onSetKeeper: (entry) =>
                              unawaited(_setKeeper(group, entry)),
                          onIgnore: () =>
                              unawaited(_markGroup(group, 'ignored')),
                          onDone: () => unawaited(_markGroup(group, 'done')),
                          onTrash: () => unawaited(_trashGroup(group)),
                          onCompare: () => _openCompare(group),
                        ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _DedupTopBar extends StatelessWidget {
  const _DedupTopBar({
    required this.kind,
    required this.statusFilter,
    required this.summary,
    required this.searchController,
    required this.enableWindowChrome,
    required this.busy,
    required this.onKindChanged,
    required this.onStatusChanged,
    required this.onSearchChanged,
    required this.onPreselect,
    required this.onBatchTrash,
    required this.onOpenRecycle,
    required this.onClose,
  });

  final String kind;
  final String statusFilter;
  final DedupSummaryDto? summary;
  final TextEditingController searchController;
  final bool enableWindowChrome;
  final bool busy;
  final ValueChanged<String> onKindChanged;
  final ValueChanged<String> onStatusChanged;
  final ValueChanged<String> onSearchChanged;
  final VoidCallback onPreselect;
  final VoidCallback onBatchTrash;
  final VoidCallback onOpenRecycle;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final right = enableWindowChrome ? 168.0 : 18.0;
    return Container(
      padding: EdgeInsets.fromLTRB(18, 13, right, 10),
      decoration: const BoxDecoration(
        color: _surface,
        border: Border(bottom: BorderSide(color: _hairline)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              const Icon(
                Icons.filter_none_rounded,
                size: 18,
                color: KanalibColors.accent,
              ),
              const SizedBox(width: 8),
              const Text(
                '去重中心',
                style: TextStyle(
                  color: _ink,
                  fontSize: 15,
                  fontWeight: FontWeight.w700,
                  letterSpacing: -0.2,
                ),
              ),
              const SizedBox(width: 10),
              if (summary != null)
                Text(
                  '${summary!.groupCount.toInt()} 组 · '
                  '${summary!.itemCount.toInt()} 张 · '
                  '可释放 ${formatBytes(summary!.reclaimableBytes)}',
                  style: const TextStyle(color: _muted, fontSize: 11.5),
                ),
              if (summary?.similarScanning ?? false) ...<Widget>[
                const SizedBox(width: 10),
                const SizedBox(
                  width: 12,
                  height: 12,
                  child: CircularProgressIndicator(
                    strokeWidth: 1.6,
                    color: KanalibColors.accent,
                  ),
                ),
                const SizedBox(width: 6),
                Text(
                  summary?.similarProgressText.isNotEmpty ?? false
                      ? summary!.similarProgressText
                      : '相似扫描中…',
                  style: const TextStyle(color: _muted, fontSize: 11),
                ),
              ],
              const Spacer(),
              _DedupButton(
                key: const ValueKey<String>('dedup-close'),
                label: '关闭 (Esc)',
                emphasis: true,
                onTap: onClose,
              ),
            ],
          ),
          const SizedBox(height: 10),
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Row(
              children: <Widget>[
                _Segmented(
                  key: const ValueKey<String>('dedup-kind-switch'),
                  value: kind,
                  options: const <String, String>{
                    'exact': '精确重复',
                    'similar': '相似图片',
                  },
                  onChanged: onKindChanged,
                ),
                const SizedBox(width: 12),
                for (final entry in const <String, String>{
                  'all': '全部',
                  'pending': '待审核',
                  'ignored': '已忽略',
                  'done': '已完成',
                }.entries) ...<Widget>[
                  _StatusPill(
                    key: ValueKey<String>('dedup-status-${entry.key}'),
                    label: entry.value,
                    selected: statusFilter == entry.key,
                    onTap: () => onStatusChanged(entry.key),
                  ),
                  const SizedBox(width: 5),
                ],
                const SizedBox(width: 6),
                SizedBox(
                  width: 196,
                  height: 30,
                  child: TextField(
                    key: const ValueKey<String>('dedup-search'),
                    controller: searchController,
                    onChanged: onSearchChanged,
                    style: const TextStyle(color: _ink, fontSize: 11.5),
                    cursorColor: _ink,
                    decoration: InputDecoration(
                      isDense: true,
                      hintText: '搜索文件、路径或组…',
                      hintStyle: const TextStyle(color: _muted, fontSize: 11),
                      prefixIcon: const Icon(
                        Icons.search_rounded,
                        size: 15,
                        color: _muted,
                      ),
                      prefixIconConstraints: const BoxConstraints(minWidth: 30),
                      filled: true,
                      fillColor: _ink.withValues(alpha: 0.05),
                      contentPadding: const EdgeInsets.symmetric(
                        horizontal: 8,
                        vertical: 7,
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
                        borderSide: BorderSide(
                          color: _ink.withValues(alpha: 0.3),
                        ),
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                _DedupButton(
                  key: const ValueKey<String>('dedup-preselect'),
                  label: '自动预选',
                  onTap: busy ? null : onPreselect,
                ),
                const SizedBox(width: 6),
                _DedupButton(
                  key: const ValueKey<String>('dedup-batch-trash'),
                  label: '批量移入回收站',
                  danger: true,
                  onTap: busy ? null : onBatchTrash,
                ),
                const SizedBox(width: 6),
                _DedupButton(
                  key: const ValueKey<String>('dedup-open-recycle'),
                  label: '打开回收站',
                  onTap: onOpenRecycle,
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _SimilarThresholdBar extends StatelessWidget {
  const _SimilarThresholdBar({
    required this.threshold,
    required this.preview,
    required this.summary,
    required this.busy,
    required this.onChanged,
    required this.onSave,
    required this.onScan,
  });

  final int threshold;
  final SimilarThresholdPreviewDto? preview;
  final DedupSummaryDto? summary;
  final bool busy;
  final ValueChanged<double> onChanged;
  final VoidCallback onSave;
  final VoidCallback onScan;

  @override
  Widget build(BuildContext context) {
    final previewText = preview == null
        ? '预览计算中…'
        : '${preview!.groupCount.toInt()} 组 / '
              '${preview!.itemCount.toInt()} 张 / '
              '可释放 ${formatBytes(preview!.reclaimableBytes)}';
    return Container(
      padding: const EdgeInsets.fromLTRB(18, 7, 18, 7),
      decoration: const BoxDecoration(
        color: _elevated,
        border: Border(bottom: BorderSide(color: _hairline)),
      ),
      child: Row(
        children: <Widget>[
          const Text(
            '相似阈值',
            style: TextStyle(
              color: _ink,
              fontSize: 11.5,
              fontWeight: FontWeight.w600,
            ),
          ),
          SizedBox(
            width: 240,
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
                key: const ValueKey<String>('dedup-threshold-slider'),
                min: 0,
                max: 32,
                divisions: 32,
                value: threshold.toDouble().clamp(0, 32),
                onChanged: onChanged,
              ),
            ),
          ),
          SizedBox(
            width: 30,
            child: Text(
              '$threshold',
              textAlign: TextAlign.center,
              style: const TextStyle(
                color: _ink,
                fontSize: 12,
                fontFeatures: <FontFeature>[FontFeature.tabularFigures()],
              ),
            ),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: Text(
              previewText,
              key: const ValueKey<String>('dedup-threshold-preview'),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(color: _muted, fontSize: 11),
            ),
          ),
          if (summary?.similarScanning ?? false)
            Padding(
              padding: const EdgeInsets.only(right: 10),
              child: Text(
                summary?.similarProgressText.isNotEmpty ?? false
                    ? summary!.similarProgressText
                    : '扫描中…',
                style: const TextStyle(color: _muted, fontSize: 10.5),
              ),
            ),
          _DedupButton(
            key: const ValueKey<String>('dedup-save-threshold'),
            label: '保存阈值',
            onTap: busy ? null : onSave,
          ),
          const SizedBox(width: 6),
          _DedupButton(
            key: const ValueKey<String>('dedup-start-scan'),
            label: '开始相似扫描',
            emphasis: true,
            onTap: busy || (summary?.similarScanning ?? false) ? null : onScan,
          ),
        ],
      ),
    );
  }
}

class _GroupList extends StatelessWidget {
  const _GroupList({
    required this.groups,
    required this.selectedKey,
    required this.loading,
    required this.onSelect,
  });

  final List<DedupGroupDto> groups;
  final String? selectedKey;
  final bool loading;
  final ValueChanged<String> onSelect;

  @override
  Widget build(BuildContext context) {
    if (groups.isEmpty) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(22),
          child: Text(
            loading ? '正在读取重复组…' : '当前筛选下没有重复组。',
            textAlign: TextAlign.center,
            style: const TextStyle(color: _muted, fontSize: 12),
          ),
        ),
      );
    }
    return ListView.builder(
      key: const ValueKey<String>('dedup-group-list'),
      padding: const EdgeInsets.fromLTRB(12, 10, 12, 18),
      itemCount: groups.length,
      itemBuilder: (context, index) {
        final group = groups[index];
        return _GroupCard(
          group: group,
          selected: group.groupKey == selectedKey,
          onTap: () => onSelect(group.groupKey),
        );
      },
    );
  }
}

class _GroupCard extends StatelessWidget {
  const _GroupCard({
    required this.group,
    required this.selected,
    required this.onTap,
  });

  final DedupGroupDto group;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    DedupItemDto? keeper;
    for (final entry in group.items) {
      if (entry.isKeeper) {
        keeper = entry;
        break;
      }
    }
    final sample = keeper ?? (group.items.isEmpty ? null : group.items.first);
    final path = sample == null
        ? ''
        : firstExistingImagePath(<String?>[
            sample.item.thumb512,
            sample.item.thumb256,
            sample.item.path,
          ]);
    final title = sample == null
        ? group.groupKey
        : (sample.item.title.trim().isEmpty
              ? fileNameOf(sample.item.path)
              : sample.item.title);
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: InkWell(
        key: ValueKey<String>('dedup-group-${group.groupKey}'),
        onTap: onTap,
        borderRadius: BorderRadius.circular(10),
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 140),
          curve: Curves.easeOutCubic,
          padding: const EdgeInsets.all(9),
          decoration: BoxDecoration(
            color: selected ? _ink.withValues(alpha: 0.08) : _elevated,
            borderRadius: BorderRadius.circular(10),
            border: Border.all(
              color: selected
                  ? KanalibColors.accent.withValues(alpha: 0.7)
                  : _hairline,
            ),
          ),
          child: Row(
            children: <Widget>[
              ClipRRect(
                borderRadius: BorderRadius.circular(7),
                child: SizedBox(
                  width: 48,
                  height: 48,
                  child: path.isEmpty
                      ? const ColoredBox(
                          color: Color(0xFF101012),
                          child: Icon(
                            Icons.filter_none_rounded,
                            size: 18,
                            color: _muted,
                          ),
                        )
                      : Image.file(
                          File(path),
                          fit: BoxFit.cover,
                          cacheWidth: 160,
                          gaplessPlayback: true,
                          errorBuilder: (context, error, stack) =>
                              const ColoredBox(color: Color(0xFF101012)),
                        ),
                ),
              ),
              const SizedBox(width: 9),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        color: _ink,
                        fontSize: 11.5,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                    const SizedBox(height: 5),
                    Row(
                      children: <Widget>[
                        _MiniBadge(
                          label: '${group.items.length} 张',
                          color: _muted,
                        ),
                        const SizedBox(width: 4),
                        _MiniBadge(
                          label: formatBytes(group.reclaimableBytes),
                          color: KanalibColors.star,
                        ),
                      ],
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 6),
              _StatusBadge(status: group.status),
            ],
          ),
        ),
      ),
    );
  }
}

class _GroupDetail extends StatelessWidget {
  const _GroupDetail({
    required this.group,
    required this.busy,
    required this.onSetKeeper,
    required this.onIgnore,
    required this.onDone,
    required this.onTrash,
    required this.onCompare,
  });

  final DedupGroupDto group;
  final bool busy;
  final ValueChanged<DedupItemDto> onSetKeeper;
  final VoidCallback onIgnore;
  final VoidCallback onDone;
  final VoidCallback onTrash;
  final VoidCallback onCompare;

  @override
  Widget build(BuildContext context) {
    final maxArea = group.items.fold<int>(
      0,
      (best, entry) => math.max(best, entry.item.width * entry.item.height),
    );
    final trashableCount = group.items
        .where((entry) => !entry.isKeeper && !entry.isProtected)
        .length;
    final maxBytes = group.items.fold<BigInt>(
      BigInt.zero,
      (best, entry) => entry.item.bytes > best ? entry.item.bytes : best,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 13, 16, 8),
          child: Row(
            children: <Widget>[
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Row(
                      children: <Widget>[
                        Text(
                          dedupKindLabel(group.kind),
                          style: const TextStyle(
                            color: _ink,
                            fontSize: 13,
                            fontWeight: FontWeight.w700,
                          ),
                        ),
                        const SizedBox(width: 7),
                        _StatusBadge(status: group.status),
                        const SizedBox(width: 7),
                        Text(
                          '${group.items.length} 张 · '
                          '可释放 ${formatBytes(group.reclaimableBytes)}',
                          style: const TextStyle(color: _muted, fontSize: 11),
                        ),
                      ],
                    ),
                    const SizedBox(height: 3),
                    Text(
                      group.groupKey,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(color: _muted, fontSize: 10),
                    ),
                  ],
                ),
              ),
              _DedupButton(
                key: const ValueKey<String>('dedup-group-compare'),
                label: '并排对比此组',
                onTap: group.items.length >= 2 ? onCompare : null,
              ),
              const SizedBox(width: 6),
              _DedupButton(
                key: const ValueKey<String>('dedup-group-ignore'),
                label: '忽略',
                onTap: busy ? null : onIgnore,
              ),
              const SizedBox(width: 6),
              _DedupButton(
                key: const ValueKey<String>('dedup-group-done'),
                label: '完成',
                onTap: busy ? null : onDone,
              ),
              const SizedBox(width: 6),
              _DedupButton(
                key: const ValueKey<String>('dedup-group-trash'),
                label: '删除非保留项',
                danger: true,
                onTap: busy || trashableCount == 0 ? null : onTrash,
              ),
            ],
          ),
        ),
        Container(height: 1, color: _hairline),
        Expanded(
          child: ListView(
            key: const ValueKey<String>('dedup-item-list'),
            scrollDirection: Axis.horizontal,
            padding: const EdgeInsets.fromLTRB(16, 14, 16, 18),
            children: <Widget>[
              for (final entry in group.items)
                _DedupItemCard(
                  entry: entry,
                  busy: busy,
                  highestResolution:
                      entry.item.width * entry.item.height == maxArea &&
                      maxArea > 0,
                  largestBytes:
                      entry.item.bytes == maxBytes && maxBytes > BigInt.zero,
                  onSetKeeper: () => onSetKeeper(entry),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

class _DedupItemCard extends StatelessWidget {
  const _DedupItemCard({
    required this.entry,
    required this.busy,
    required this.highestResolution,
    required this.largestBytes,
    required this.onSetKeeper,
  });

  final DedupItemDto entry;
  final bool busy;
  final bool highestResolution;
  final bool largestBytes;
  final VoidCallback onSetKeeper;

  @override
  Widget build(BuildContext context) {
    final item = entry.item;
    final path = firstExistingImagePath(<String?>[
      item.thumb512,
      item.thumb256,
      item.path,
    ]);
    final title = item.title.trim().isEmpty
        ? fileNameOf(item.path)
        : item.title;
    return Container(
      key: ValueKey<String>('dedup-item-${item.id}'),
      width: 250,
      margin: const EdgeInsets.only(right: 10),
      decoration: BoxDecoration(
        color: _elevated,
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: entry.isKeeper
              ? KanalibColors.accent.withValues(alpha: 0.8)
              : _hairline,
          width: entry.isKeeper ? 1.5 : 1,
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Expanded(
            child: Stack(
              fit: StackFit.expand,
              children: <Widget>[
                if (path.isEmpty)
                  const ColoredBox(
                    color: Color(0xFF101012),
                    child: Center(
                      child: Icon(
                        Icons.image_outlined,
                        color: _muted,
                        size: 28,
                      ),
                    ),
                  )
                else
                  Image.file(
                    File(path),
                    fit: BoxFit.contain,
                    cacheWidth: 640,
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
                Positioned(
                  top: 8,
                  left: 8,
                  child: Wrap(
                    spacing: 5,
                    runSpacing: 5,
                    children: <Widget>[
                      if (entry.isKeeper)
                        const _Flag(
                          icon: Icons.check_circle_rounded,
                          label: '保留项',
                          color: KanalibColors.accent,
                        ),
                      if (entry.isProtected)
                        _Flag(
                          key: ValueKey<String>('dedup-protected-${item.id}'),
                          icon: Icons.shield_rounded,
                          label: '受保护',
                          color: KanalibColors.ratingG,
                        ),
                      if (highestResolution)
                        const _Flag(
                          icon: Icons.high_quality_rounded,
                          label: '最高分辨率',
                          color: KanalibColors.ratingS,
                        ),
                      if (largestBytes)
                        const _Flag(
                          icon: Icons.sd_storage_rounded,
                          label: '最大文件',
                          color: KanalibColors.star,
                        ),
                    ],
                  ),
                ),
                if (groupDistanceVisible(entry))
                  Positioned(
                    right: 8,
                    bottom: 8,
                    child: _MiniBadge(
                      label: '距离 ${entry.distance}',
                      color: _ink,
                    ),
                  ),
              ],
            ),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 8, 10, 10),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: _ink,
                    fontSize: 11.5,
                    fontWeight: FontWeight.w600,
                  ),
                ),
                const SizedBox(height: 4),
                Text(
                  '${item.width} × ${item.height} · '
                  '${formatBytes(item.bytes)}',
                  style: const TextStyle(color: _muted, fontSize: 10.5),
                ),
                const SizedBox(height: 8),
                InkWell(
                  key: ValueKey<String>('dedup-keeper-${item.id}'),
                  onTap: busy || entry.isKeeper ? null : onSetKeeper,
                  borderRadius: BorderRadius.circular(7),
                  child: Container(
                    padding: const EdgeInsets.symmetric(vertical: 6),
                    decoration: BoxDecoration(
                      color: entry.isKeeper
                          ? KanalibColors.accent.withValues(alpha: 0.18)
                          : _ink.withValues(alpha: 0.05),
                      borderRadius: BorderRadius.circular(7),
                      border: Border.all(color: _hairline),
                    ),
                    child: Text(
                      entry.isKeeper ? '已设为保留' : '设为保留',
                      textAlign: TextAlign.center,
                      style: TextStyle(
                        color: entry.isKeeper ? _ink : _muted,
                        fontSize: 11,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

bool groupDistanceVisible(DedupItemDto entry) =>
    !entry.isKeeper && entry.distance > 0;

class _DedupEmpty extends StatelessWidget {
  const _DedupEmpty({
    required this.loading,
    required this.kind,
    required this.statusFilter,
  });

  final bool loading;
  final String kind;
  final String statusFilter;

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Icon(
            loading ? Icons.hourglass_empty_rounded : Icons.filter_none_rounded,
            size: 34,
            color: _muted,
          ),
          const SizedBox(height: 10),
          Text(
            loading
                ? '正在读取去重结果…'
                : statusFilter == 'all'
                ? '${dedupKindLabel(kind)}没有可审核的重复组。'
                : '当前状态筛选下没有重复组。',
            style: const TextStyle(color: _muted, fontSize: 12.5),
          ),
        ],
      ),
    );
  }
}

class _Segmented extends StatelessWidget {
  const _Segmented({
    super.key,
    required this.value,
    required this.options,
    required this.onChanged,
  });

  final String value;
  final Map<String, String> options;
  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(2),
      decoration: BoxDecoration(
        color: _ink.withValues(alpha: 0.05),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: _hairline),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          for (final entry in options.entries)
            InkWell(
              key: ValueKey<String>('dedup-kind-${entry.key}'),
              onTap: () => onChanged(entry.key),
              borderRadius: BorderRadius.circular(6),
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 130),
                padding: const EdgeInsets.symmetric(
                  horizontal: 11,
                  vertical: 5,
                ),
                decoration: BoxDecoration(
                  color: value == entry.key
                      ? _ink.withValues(alpha: 0.14)
                      : Colors.transparent,
                  borderRadius: BorderRadius.circular(6),
                ),
                child: Text(
                  entry.value,
                  style: TextStyle(
                    color: value == entry.key ? _ink : _muted,
                    fontSize: 11,
                    fontWeight: value == entry.key
                        ? FontWeight.w700
                        : FontWeight.w500,
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _StatusPill extends StatelessWidget {
  const _StatusPill({
    super.key,
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(999),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 130),
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
        decoration: BoxDecoration(
          color: selected ? _ink.withValues(alpha: 0.13) : Colors.transparent,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(
            color: selected ? _ink.withValues(alpha: 0.28) : _hairline,
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: selected ? _ink : _muted,
            fontSize: 10.5,
            fontWeight: selected ? FontWeight.w600 : FontWeight.w400,
          ),
        ),
      ),
    );
  }
}

class _StatusBadge extends StatelessWidget {
  const _StatusBadge({required this.status});

  final String status;

  @override
  Widget build(BuildContext context) {
    final normalized = status.trim().toLowerCase();
    final color = switch (normalized) {
      'pending' => KanalibColors.star,
      'ignored' => _muted,
      'done' => KanalibColors.ratingG,
      _ => KanalibColors.ratingS,
    };
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
      decoration: BoxDecoration(
        color: color.withValues(alpha: 0.13),
        borderRadius: BorderRadius.circular(999),
        border: Border.all(color: color.withValues(alpha: 0.34)),
      ),
      child: Text(
        dedupStatusLabel(status),
        style: TextStyle(
          color: color,
          fontSize: 9.5,
          fontWeight: FontWeight.w700,
        ),
      ),
    );
  }
}

class _MiniBadge extends StatelessWidget {
  const _MiniBadge({required this.label, required this.color});

  final String label;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2.5),
      decoration: BoxDecoration(
        color: const Color(0xB3070707),
        borderRadius: BorderRadius.circular(5),
        border: Border.all(color: color.withValues(alpha: 0.32)),
      ),
      child: Text(
        label,
        style: TextStyle(
          color: color,
          fontSize: 9.5,
          fontWeight: FontWeight.w600,
        ),
      ),
    );
  }
}

class _Flag extends StatelessWidget {
  const _Flag({
    super.key,
    required this.icon,
    required this.label,
    required this.color,
  });

  final IconData icon;
  final String label;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 3),
      decoration: BoxDecoration(
        color: const Color(0xD9070707),
        borderRadius: BorderRadius.circular(5),
        border: Border.all(color: color.withValues(alpha: 0.44)),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Icon(icon, size: 10, color: color),
          const SizedBox(width: 3),
          Text(
            label,
            style: TextStyle(
              color: color,
              fontSize: 9,
              fontWeight: FontWeight.w700,
            ),
          ),
        ],
      ),
    );
  }
}

class _DedupButton extends StatelessWidget {
  const _DedupButton({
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
    final color = danger ? KanalibColors.favorite : _ink;
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(7),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 6),
        decoration: BoxDecoration(
          color: emphasis
              ? _ink.withValues(alpha: 0.1)
              : _ink.withValues(alpha: 0.045),
          borderRadius: BorderRadius.circular(7),
          border: Border.all(
            color: onTap == null ? _hairline : _ink.withValues(alpha: 0.14),
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: onTap == null
                ? _muted.withValues(alpha: 0.7)
                : color.withValues(alpha: 0.9),
            fontSize: 10.5,
            fontWeight: emphasis ? FontWeight.w700 : FontWeight.w600,
          ),
        ),
      ),
    );
  }
}
