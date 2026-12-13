import 'dart:async';
import 'dart:io';

import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';
import '../wall/image_paths.dart';
import 'web_parity_format.dart';

const Color _canvas = Color(0xFF070707);
const Color _surface = Color(0xFF0C0C0C);
const Color _elevated = Color(0xFF161616);
const Color _ink = Color(0xFFF7F4EE);
const Color _muted = Color(0xFF8F8F92);
const Color _hairline = Color(0x17F7F4EE);

/// AI tagging / ingest-box workspace opened with Ctrl+Shift+A.
class TaggingWorkspace extends StatefulWidget {
  const TaggingWorkspace({
    super.key,
    required this.controller,
    this.enableWindowChrome = false,
  });

  final AppController controller;
  final bool enableWindowChrome;

  @override
  State<TaggingWorkspace> createState() => _TaggingWorkspaceState();
}

class _TaggingWorkspaceState extends State<TaggingWorkspace> {
  final TextEditingController _endpointController = TextEditingController();
  final TextEditingController _tokenController = TextEditingController();
  final Set<String> _selectedIngest = <String>{};
  final Map<String, double> _categoryDraft = <String, double>{};
  final Map<String, double> _tagDraft = <String, double>{};

  int _tab = 0;
  LocalTaggerHealthDto? _health;
  TagQueueStatusDto? _queue;
  bool _allowCpu = true;
  TagThresholdsDto? _thresholds;
  List<TagJobErrorDto> _jobErrors = const <TagJobErrorDto>[];
  List<TagReviewAssetDto> _reviews = const <TagReviewAssetDto>[];
  IngestConfigDto? _ingestConfig;
  IngestSnapshotDto? _ingestSnapshot;
  List<IngestReviewItemDto> _ingestReviews = const <IngestReviewItemDto>[];
  String? _error;
  bool _busy = false;
  Timer? _queuePollTimer;

  AppController get _controller => widget.controller;

  @override
  void initState() {
    super.initState();
    unawaited(_loadAll());
  }

  @override
  void dispose() {
    _queuePollTimer?.cancel();
    _endpointController.dispose();
    _tokenController.dispose();
    super.dispose();
  }

  void _syncQueuePoll() {
    final queue = _queue;
    final active = queue != null && (queue.pending > 0 || queue.running > 0);
    if (!active) {
      _queuePollTimer?.cancel();
      _queuePollTimer = null;
      return;
    }
    _queuePollTimer ??= Timer.periodic(const Duration(seconds: 3), (_) {
      if (!mounted || _busy) return;
      unawaited(_refreshQueueQuietly());
    });
  }

  Future<void> _refreshQueueQuietly() async {
    try {
      final queue = await _controller.backend.getTagQueueStatus();
      if (!mounted) return;
      setState(() => _queue = queue);
      _syncQueuePoll();
      unawaited(_controller.pollScanStatus());
    } catch (_) {
      _queuePollTimer?.cancel();
      _queuePollTimer = null;
    }
  }

  Future<void> _loadAll() async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final health = await _controller.backend.probeLocalTagger();
      final queue = await _controller.backend.getTagQueueStatus();
      final allowCpu = await _controller.backend.getAllowCpuTagging();
      final thresholds = await _controller.backend.getTagThresholds();
      final jobErrors = await _controller.backend.getTagJobErrors(limit: 30);
      final reviews = await _controller.backend.getPendingTagReviews(limit: 60);
      final config = await _controller.backend.getIngestConfig();
      if (!mounted) return;
      _applyThresholds(thresholds);
      setState(() {
        _health = health;
        _queue = queue;
        _allowCpu = allowCpu;
        _thresholds = thresholds;
        _jobErrors = jobErrors;
        _reviews = reviews;
        _ingestConfig = config;
        _endpointController.text = config.endpoint;
        _busy = false;
      });
      _syncQueuePoll();
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$error';
      });
    }
  }

  void _applyThresholds(TagThresholdsDto thresholds) {
    _categoryDraft
      ..clear()
      ..addEntries(
        thresholds.categories.map(
          (entry) => MapEntry(entry.name, entry.threshold),
        ),
      );
    _tagDraft
      ..clear()
      ..addEntries(
        thresholds.overrides.map(
          (entry) => MapEntry(entry.name, entry.threshold),
        ),
      );
  }

  Future<void> _refreshStatus() async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await _refreshStatusImpl();
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _refreshStatusImpl() async {
    final health = await _controller.backend.probeLocalTagger();
    final queue = await _controller.backend.getTagQueueStatus();
    final jobErrors = await _controller.backend.getTagJobErrors(limit: 30);
    if (!mounted) return;
    setState(() {
      _health = health;
      _queue = queue;
      _jobErrors = jobErrors;
      _error = null;
    });
    _syncQueuePoll();
  }

  Future<void> _toggleSupervisor({required bool start}) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      if (start) {
        final started = await _controller.backend.startTaggerSupervisor();
        _controller.showToast(started ? '已启动本地打标器' : '本地打标器已在运行');
      } else {
        await _controller.backend.stopTaggerSupervisor();
        _controller.showToast('已停止本地打标器');
      }
      await _refreshStatusImpl();
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('打标器操作失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _queueAction(
    Future<void> Function() action,
    String success,
  ) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await action();
      await _refreshStatusImpl();
      _controller.showToast(success);
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('队列操作失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _setAllowCpu(bool allow) async {
    final previous = _allowCpu;
    setState(() => _allowCpu = allow);
    try {
      await _controller.backend.setAllowCpuTagging(allow: allow);
      _controller.showToast(allow ? '已允许 CPU 回退' : '已禁用 CPU 回退');
      unawaited(_controller.pollScanStatus());
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _allowCpu = previous;
        _error = '$error';
      });
    }
  }

  Future<void> _applyThresholdsAndRecompute() async {
    if (_busy) return;
    final paths = _controller.items.map((item) => item.path).toList();
    setState(() => _busy = true);
    try {
      for (final entry in _categoryDraft.entries) {
        await _controller.backend.setCategoryThreshold(
          category: entry.key,
          threshold: entry.value,
        );
      }
      for (final entry in _tagDraft.entries) {
        await _controller.backend.setTagThreshold(
          tag: entry.key,
          threshold: entry.value,
        );
      }
      final affected = await _controller.backend.recomputeTagThresholds(
        paths: paths.isEmpty ? const <String>[] : paths,
      );
      final thresholds = await _controller.backend.getTagThresholds();
      final queue = await _controller.backend.getTagQueueStatus();
      if (!mounted) return;
      _applyThresholds(thresholds);
      setState(() {
        _thresholds = thresholds;
        _queue = queue;
        _busy = false;
      });
      _syncQueuePoll();
      unawaited(_controller.pollScanStatus());
      _controller.showToast('已应用阈值并重算 ${affected.toInt()} 张');
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$error';
      });
      _controller.showToast('阈值重算失败：$error');
    }
  }

  Future<void> _loadReviews() async {
    try {
      final reviews = await _controller.backend.getPendingTagReviews(limit: 60);
      if (!mounted) return;
      setState(() => _reviews = reviews);
    } catch (error) {
      if (!mounted) return;
      setState(() => _error = '$error');
    }
  }

  Future<void> _refreshIngestReviews() async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      final reviews = await _controller.backend.fetchIngestReviews();
      if (!mounted) return;
      setState(() {
        _ingestReviews = reviews;
        _selectedIngest.removeWhere(
          (id) => !reviews.any((review) => review.id == id),
        );
        _error = null;
      });
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
      _controller.showToast('刷新盒子队列失败：$error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _reviewCandidate(
    TagReviewAssetDto asset,
    TagCandidateDto candidate,
    String state,
  ) async {
    try {
      await _controller.backend.reviewTagCandidate(
        path: asset.path,
        tag: candidate.tag,
        state: state,
      );
      await _loadReviews();
      unawaited(_controller.pollScanStatus());
      _controller.showToast(state == 'accepted' ? '已接受候选标签' : '已忽略候选标签');
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
    }
  }

  Future<void> _reviewAsset(TagReviewAssetDto asset, String state) async {
    try {
      await _controller.backend.reviewAssetCandidates(
        path: asset.path,
        state: state,
      );
      await _loadReviews();
      unawaited(_controller.pollScanStatus());
      _controller.showToast(state == 'accepted' ? '已接受全部候选' : '已忽略全部候选');
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
    }
  }

  Future<void> _saveIngestConnection() async {
    final endpoint = _endpointController.text.trim();
    if (endpoint.isEmpty) {
      _controller.showToast('请填写 ingest 端点');
      return;
    }
    setState(() => _busy = true);
    try {
      final token = _tokenController.text.trim();
      await _controller.backend.setIngestConnection(
        endpoint: endpoint,
        token: token.isEmpty ? null : token,
      );
      _tokenController.clear();
      final config = await _controller.backend.getIngestConfig();
      if (!mounted) return;
      setState(() {
        _ingestConfig = config;
        _busy = false;
      });
      _controller.showToast('已保存 ingest 连接');
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$error';
      });
      _controller.showToast('保存连接失败：$error');
    }
  }

  Future<void> _clearIngestToken() async {
    setState(() => _busy = true);
    try {
      await _controller.backend.clearIngestToken();
      final config = await _controller.backend.getIngestConfig();
      if (!mounted) return;
      setState(() {
        _ingestConfig = config;
        _tokenController.clear();
        _busy = false;
      });
      _controller.showToast('已清除 ingest 密钥');
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$error';
      });
    }
  }

  Future<void> _fetchIngest() async {
    setState(() => _busy = true);
    try {
      final snapshot = await _controller.backend.fetchIngestSnapshot();
      final reviews = await _controller.backend.fetchIngestReviews();
      if (!mounted) return;
      setState(() {
        _ingestSnapshot = snapshot;
        _ingestReviews = reviews;
        _selectedIngest.removeWhere(
          (id) => !reviews.any((review) => review.id == id),
        );
        _busy = false;
      });
      _controller.showToast('已拉取盒子状态');
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$error';
      });
      _controller.showToast('拉取盒子状态失败：$error');
    }
  }

  Future<void> _setIngestQueue(bool enabled) async {
    final previous = _ingestSnapshot;
    if (previous == null) return;
    setState(() {
      _ingestSnapshot = IngestSnapshotDto(
        enabled: enabled,
        configured: previous.configured,
        endpoint: previous.endpoint,
        pending: previous.pending,
        pendingItems: previous.pendingItems,
        taggerRequestsTotal: previous.taggerRequestsTotal,
        modelErrorsTotal: previous.modelErrorsTotal,
        modelErrorStreak: previous.modelErrorStreak,
        taggerUnavailableReviews: previous.taggerUnavailableReviews,
        reviewTotal: previous.reviewTotal,
        sources: previous.sources,
      );
    });
    try {
      await _controller.backend.setIngestQueue(enabled: enabled);
      _controller.showToast(enabled ? '盒子队列已启用' : '盒子队列已暂停');
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _ingestSnapshot = previous;
        _error = '$error';
      });
    }
  }

  Future<void> _requeueSelected() async {
    if (_selectedIngest.isEmpty) {
      _controller.showToast('请先选择待重入队条目');
      return;
    }
    setState(() => _busy = true);
    try {
      final ids = _selectedIngest.toList(growable: false);
      final affected = await _controller.backend.requeueIngestReviews(ids: ids);
      _selectedIngest.clear();
      final reviews = await _controller.backend.fetchIngestReviews();
      final snapshot = await _controller.backend.fetchIngestSnapshot();
      if (!mounted) return;
      setState(() {
        _ingestReviews = reviews;
        _ingestSnapshot = snapshot;
        _busy = false;
      });
      _controller.showToast('已重入队 ${affected.toInt()} 条');
      unawaited(_controller.pollScanStatus());
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = '$error';
      });
      _controller.showToast('批量重入队失败：$error');
    }
  }

  void _switchTab(int tab) {
    if (_tab == tab) return;
    setState(() => _tab = tab);
    if (tab == 1) unawaited(_loadReviews());
  }

  @override
  Widget build(BuildContext context) {
    return Container(
      key: const ValueKey<String>('tagging-workspace'),
      color: _canvas,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          _buildTopBar(),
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
            child: SingleChildScrollView(
              padding: const EdgeInsets.fromLTRB(20, 18, 20, 28),
              child: switch (_tab) {
                1 => _buildReviewTab(),
                2 => _buildBoxTab(),
                _ => _buildLocalTab(),
              },
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildTopBar() {
    final right = widget.enableWindowChrome ? 168.0 : 18.0;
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
                Icons.auto_awesome_outlined,
                size: 18,
                color: KanalibColors.accent,
              ),
              const SizedBox(width: 8),
              const Text(
                'AI 打标与盒子后台',
                style: TextStyle(
                  color: _ink,
                  fontSize: 15,
                  fontWeight: FontWeight.w700,
                  letterSpacing: -0.2,
                ),
              ),
              const SizedBox(width: 10),
              Text(
                'Ctrl+Shift+A',
                style: TextStyle(
                  color: _muted.withValues(alpha: 0.8),
                  fontSize: 10.5,
                ),
              ),
              if (_busy) ...<Widget>[
                const SizedBox(width: 12),
                const SizedBox(
                  width: 12,
                  height: 12,
                  child: CircularProgressIndicator(
                    strokeWidth: 1.6,
                    color: KanalibColors.accent,
                  ),
                ),
              ],
              const Spacer(),
              _TagButton(
                key: const ValueKey<String>('tagging-close'),
                label: '关闭 (Esc)',
                emphasis: true,
                onTap: _controller.closeTagging,
              ),
            ],
          ),
          const SizedBox(height: 10),
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Row(
              children: <Widget>[
                _TabPill(
                  key: const ValueKey<String>('tagging-tab-local'),
                  label: '本地打标（WD14）',
                  selected: _tab == 0,
                  onTap: () => _switchTab(0),
                ),
                const SizedBox(width: 6),
                _TabPill(
                  key: const ValueKey<String>('tagging-tab-review'),
                  label: '候选审核',
                  selected: _tab == 1,
                  onTap: () => _switchTab(1),
                ),
                const SizedBox(width: 6),
                _TabPill(
                  key: const ValueKey<String>('tagging-tab-box'),
                  label: '盒子后台（kanalib-ingest）',
                  selected: _tab == 2,
                  onTap: () => _switchTab(2),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildLocalTab() {
    final health = _health;
    final queue = _queue;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _Panel(
          title: 'Sidecar 健康',
          trailing: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              _TagButton(
                key: const ValueKey<String>('tagging-refresh-health'),
                label: '刷新状态',
                onTap: _busy ? null : () => unawaited(_refreshStatus()),
              ),
              const SizedBox(width: 6),
              _TagButton(
                key: const ValueKey<String>('tagging-start'),
                label: '启动本地打标器',
                emphasis: true,
                onTap: _busy
                    ? null
                    : () => unawaited(_toggleSupervisor(start: true)),
              ),
              const SizedBox(width: 6),
              _TagButton(
                key: const ValueKey<String>('tagging-stop'),
                label: '停止',
                danger: true,
                onTap: _busy
                    ? null
                    : () => unawaited(_toggleSupervisor(start: false)),
              ),
            ],
          ),
          child: health == null
              ? const _EmptyLine(label: '正在探测本地打标服务…')
              : Wrap(
                  spacing: 24,
                  runSpacing: 12,
                  children: <Widget>[
                    _Metric(
                      label: '状态',
                      value: health.status,
                      tone: health.running
                          ? KanalibColors.ratingG
                          : KanalibColors.favorite,
                    ),
                    _Metric(label: '设备', value: health.device),
                    _Metric(label: '类别数', value: '${health.classCount}'),
                    _Metric(label: '详情', value: health.detail),
                  ],
                ),
        ),
        const SizedBox(height: 12),
        _Panel(
          title: '队列总览',
          trailing: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              _TagButton(
                key: const ValueKey<String>('tagging-pause'),
                label: '暂停',
                onTap: _busy
                    ? null
                    : () => unawaited(
                        _queueAction(
                          _controller.backend.pauseTagQueue,
                          '已暂停打标队列',
                        ),
                      ),
              ),
              const SizedBox(width: 6),
              _TagButton(
                key: const ValueKey<String>('tagging-resume'),
                label: '恢复',
                onTap: _busy
                    ? null
                    : () => unawaited(
                        _queueAction(
                          _controller.backend.resumeTagQueue,
                          '已恢复打标队列',
                        ),
                      ),
              ),
              const SizedBox(width: 6),
              _TagButton(
                key: const ValueKey<String>('tagging-cancel'),
                label: '取消队列',
                danger: true,
                onTap: _busy
                    ? null
                    : () => unawaited(
                        _queueAction(
                          _controller.backend.cancelTagQueue,
                          '已取消打标队列',
                        ),
                      ),
              ),
              const SizedBox(width: 14),
              const Text(
                '允许 CPU 回退',
                style: TextStyle(color: _muted, fontSize: 11.5),
              ),
              Switch(
                key: const ValueKey<String>('tagging-allow-cpu'),
                value: _allowCpu,
                onChanged: _busy
                    ? null
                    : (value) => unawaited(_setAllowCpu(value)),
                activeThumbColor: KanalibColors.accent,
              ),
            ],
          ),
          child: queue == null
              ? const _EmptyLine(label: '队列状态不可用')
              : Wrap(
                  spacing: 24,
                  runSpacing: 12,
                  children: <Widget>[
                    _Metric(label: '待处理', value: '${queue.pending}'),
                    _Metric(label: '运行中', value: '${queue.running}'),
                    _Metric(
                      label: '失败',
                      value: '${queue.failed}',
                      tone: queue.failed > 0
                          ? KanalibColors.favorite
                          : KanalibColors.ink,
                    ),
                    _Metric(
                      label: '吞吐',
                      value: '${queue.throughputPerSec.toStringAsFixed(2)}/s',
                    ),
                    _Metric(label: 'ETA', value: _formatEta(queue.etaSecs)),
                    _Metric(
                      label: '设备',
                      value: queue.device ?? (queue.paused ? '已暂停' : '—'),
                    ),
                  ],
                ),
        ),
        const SizedBox(height: 12),
        _Panel(
          title: '类别与标签阈值',
          trailing: _TagButton(
            key: const ValueKey<String>('tagging-threshold-apply'),
            label: '应用并重算',
            emphasis: true,
            onTap: _busy
                ? null
                : () => unawaited(_applyThresholdsAndRecompute()),
          ),
          child: _thresholds == null
              ? const _EmptyLine(label: '阈值配置不可用')
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    const _SectionLabel(label: '类别阈值'),
                    if (_categoryDraft.isEmpty)
                      const _EmptyLine(label: '暂无类别阈值覆盖')
                    else
                      for (final entry in _categoryDraft.entries)
                        _ThresholdRow(
                          key: ValueKey<String>(
                            'tagging-threshold-category-${entry.key}',
                          ),
                          label: entry.key,
                          value: entry.value,
                          onChanged: (value) =>
                              setState(() => _categoryDraft[entry.key] = value),
                        ),
                    const SizedBox(height: 8),
                    const _SectionLabel(label: '单标签阈值'),
                    if (_tagDraft.isEmpty)
                      const _EmptyLine(label: '暂无单标签阈值覆盖')
                    else
                      for (final entry in _tagDraft.entries)
                        _ThresholdRow(
                          key: ValueKey<String>(
                            'tagging-threshold-tag-${entry.key}',
                          ),
                          label: displayTag(entry.key),
                          value: entry.value,
                          onChanged: (value) =>
                              setState(() => _tagDraft[entry.key] = value),
                        ),
                  ],
                ),
        ),
        const SizedBox(height: 12),
        _Panel(
          title: '最近打标失败',
          child: _jobErrors.isEmpty
              ? const _EmptyLine(label: '暂无失败任务')
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    for (final job in _jobErrors)
                      Container(
                        key: ValueKey<String>('tagging-job-error-${job.jobId}'),
                        padding: const EdgeInsets.symmetric(vertical: 7),
                        decoration: const BoxDecoration(
                          border: Border(bottom: BorderSide(color: _hairline)),
                        ),
                        child: Row(
                          children: <Widget>[
                            const Icon(
                              Icons.error_outline_rounded,
                              size: 14,
                              color: KanalibColors.favorite,
                            ),
                            const SizedBox(width: 8),
                            Expanded(
                              child: Text(
                                fileNameOf(job.path),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(
                                  color: _ink,
                                  fontSize: 11.5,
                                ),
                              ),
                            ),
                            Text(
                              '尝试 ${job.attempts} 次',
                              style: const TextStyle(
                                color: _muted,
                                fontSize: 10.5,
                              ),
                            ),
                            const SizedBox(width: 12),
                            ConstrainedBox(
                              constraints: const BoxConstraints(maxWidth: 360),
                              child: Text(
                                job.lastError ?? '未知错误',
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(
                                  color: _muted,
                                  fontSize: 10.5,
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                  ],
                ),
        ),
      ],
    );
  }

  Widget _buildReviewTab() {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Row(
          children: <Widget>[
            const Text(
              '低置信度候选',
              style: TextStyle(
                color: _ink,
                fontSize: 14,
                fontWeight: FontWeight.w700,
              ),
            ),
            const SizedBox(width: 8),
            Text(
              '${_reviews.length} 张待审核',
              style: const TextStyle(color: _muted, fontSize: 11.5),
            ),
            const Spacer(),
            _TagButton(label: '刷新', onTap: () => unawaited(_loadReviews())),
          ],
        ),
        const SizedBox(height: 12),
        if (_reviews.isEmpty)
          const _Panel(
            title: '候选审核',
            child: _EmptyLine(label: '暂无待审核候选'),
          )
        else
          for (final asset in _reviews)
            _ReviewAssetCard(
              key: ValueKey<String>('tag-review-${asset.path}'),
              asset: asset,
              onCandidate: (candidate, state) =>
                  unawaited(_reviewCandidate(asset, candidate, state)),
              onAsset: (state) => unawaited(_reviewAsset(asset, state)),
            ),
      ],
    );
  }

  Widget _buildBoxTab() {
    final config = _ingestConfig;
    final snapshot = _ingestSnapshot;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _Panel(
          title: '盒子连接',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              Row(
                children: <Widget>[
                  Expanded(
                    flex: 3,
                    child: _TagField(
                      key: const ValueKey<String>('ingest-endpoint'),
                      controller: _endpointController,
                      hint: 'https://box.example.com',
                      label: '端点',
                    ),
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    flex: 2,
                    child: _TagField(
                      key: const ValueKey<String>('ingest-token'),
                      controller: _tokenController,
                      hint: '可留空以保留已配置密钥',
                      label: '新密钥（可选）',
                      obscure: true,
                    ),
                  ),
                  const SizedBox(width: 10),
                  Container(
                    key: const ValueKey<String>('ingest-token-badge'),
                    padding: const EdgeInsets.symmetric(
                      horizontal: 9,
                      vertical: 5,
                    ),
                    decoration: BoxDecoration(
                      color: (config?.hasToken ?? false)
                          ? KanalibColors.ratingG.withValues(alpha: 0.12)
                          : _ink.withValues(alpha: 0.05),
                      borderRadius: BorderRadius.circular(999),
                      border: Border.all(color: _hairline),
                    ),
                    child: Text(
                      (config?.hasToken ?? false) ? '已配置密钥' : '未配置密钥',
                      style: TextStyle(
                        color: (config?.hasToken ?? false)
                            ? KanalibColors.ratingG
                            : _muted,
                        fontSize: 10.5,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 12),
              Row(
                children: <Widget>[
                  _TagButton(
                    key: const ValueKey<String>('ingest-save'),
                    label: '保存连接',
                    emphasis: true,
                    onTap: _busy
                        ? null
                        : () => unawaited(_saveIngestConnection()),
                  ),
                  const SizedBox(width: 6),
                  _TagButton(
                    key: const ValueKey<String>('ingest-clear-token'),
                    label: '清除密钥',
                    danger: true,
                    onTap: _busy ? null : () => unawaited(_clearIngestToken()),
                  ),
                  const SizedBox(width: 6),
                  _TagButton(
                    key: const ValueKey<String>('ingest-fetch'),
                    label: '拉取状态',
                    onTap: _busy ? null : () => unawaited(_fetchIngest()),
                  ),
                ],
              ),
            ],
          ),
        ),
        const SizedBox(height: 12),
        _Panel(
          title: '盒子快照',
          child: snapshot == null
              ? const _EmptyLine(label: '尚未拉取盒子状态')
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    Row(
                      children: <Widget>[
                        const Text(
                          '盒子队列',
                          style: TextStyle(color: _ink, fontSize: 11.5),
                        ),
                        Switch(
                          key: const ValueKey<String>('ingest-queue-toggle'),
                          value: snapshot.enabled,
                          onChanged: _busy
                              ? null
                              : (value) => unawaited(_setIngestQueue(value)),
                          activeThumbColor: KanalibColors.accent,
                        ),
                        const SizedBox(width: 14),
                        _Metric(
                          label: '待审核',
                          value: '${snapshot.pending.toInt()}',
                        ),
                        const SizedBox(width: 20),
                        _Metric(
                          label: '审核总数',
                          value: '${snapshot.reviewTotal.toInt()}',
                        ),
                        const SizedBox(width: 20),
                        _Metric(
                          label: '已配置',
                          value: snapshot.configured ? '是' : '否',
                        ),
                      ],
                    ),
                    const SizedBox(height: 10),
                    const _SectionLabel(label: '来源状态'),
                    if (snapshot.sources.isEmpty)
                      const _EmptyLine(label: '暂无来源')
                    else
                      for (final source in snapshot.sources)
                        Container(
                          key: ValueKey<String>('ingest-source-${source.id}'),
                          padding: const EdgeInsets.symmetric(vertical: 6),
                          decoration: const BoxDecoration(
                            border: Border(
                              bottom: BorderSide(color: _hairline),
                            ),
                          ),
                          child: Row(
                            children: <Widget>[
                              Icon(
                                source.active
                                    ? Icons.cloud_done_outlined
                                    : Icons.cloud_off_outlined,
                                size: 14,
                                color: source.active
                                    ? KanalibColors.ratingG
                                    : _muted,
                              ),
                              const SizedBox(width: 8),
                              Expanded(
                                child: Text(
                                  '${source.id} · ${source.kind}',
                                  style: const TextStyle(
                                    color: _ink,
                                    fontSize: 11.5,
                                  ),
                                ),
                              ),
                              Text(
                                '${source.items.toInt()} 项 · '
                                '${source.bookmarkUsers} 用户',
                                style: const TextStyle(
                                  color: _muted,
                                  fontSize: 10.5,
                                ),
                              ),
                              if (source.lastError != null) ...<Widget>[
                                const SizedBox(width: 12),
                                ConstrainedBox(
                                  constraints: const BoxConstraints(
                                    maxWidth: 300,
                                  ),
                                  child: Text(
                                    source.lastError!,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: const TextStyle(
                                      color: KanalibColors.favorite,
                                      fontSize: 10.5,
                                    ),
                                  ),
                                ),
                              ],
                            ],
                          ),
                        ),
                  ],
                ),
        ),
        const SizedBox(height: 12),
        _Panel(
          title: '盒子待审队列',
          trailing: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              _TagButton(
                key: const ValueKey<String>('ingest-refresh-reviews'),
                label: '刷新队列',
                onTap: _busy ? null : () => unawaited(_refreshIngestReviews()),
              ),
              const SizedBox(width: 6),
              _TagButton(
                key: const ValueKey<String>('ingest-requeue'),
                label: '批量重入队',
                danger: true,
                onTap: _busy ? null : () => unawaited(_requeueSelected()),
              ),
            ],
          ),
          child: _ingestReviews.isEmpty
              ? const _EmptyLine(label: '暂无待审条目')
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    for (final review in _ingestReviews)
                      Container(
                        key: ValueKey<String>('ingest-review-${review.id}'),
                        padding: const EdgeInsets.symmetric(vertical: 5),
                        decoration: const BoxDecoration(
                          border: Border(bottom: BorderSide(color: _hairline)),
                        ),
                        child: Row(
                          children: <Widget>[
                            Checkbox(
                              key: ValueKey<String>(
                                'ingest-review-check-${review.id}',
                              ),
                              value: _selectedIngest.contains(review.id),
                              onChanged: ((value) {
                                setState(() {
                                  if (value ?? false) {
                                    _selectedIngest.add(review.id);
                                  } else {
                                    _selectedIngest.remove(review.id);
                                  }
                                });
                              }),
                              activeColor: KanalibColors.accent,
                            ),
                            Expanded(
                              child: Text(
                                review.title.isEmpty ? review.id : review.title,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(
                                  color: _ink,
                                  fontSize: 11.5,
                                ),
                              ),
                            ),
                            Text(
                              '${review.source} · ${review.width}×${review.height}',
                              style: const TextStyle(
                                color: _muted,
                                fontSize: 10.5,
                              ),
                            ),
                            if (review.reason != null) ...<Widget>[
                              const SizedBox(width: 10),
                              Text(
                                review.reason!,
                                style: const TextStyle(
                                  color: KanalibColors.star,
                                  fontSize: 10.5,
                                ),
                              ),
                            ],
                          ],
                        ),
                      ),
                  ],
                ),
        ),
      ],
    );
  }
}

class _ReviewAssetCard extends StatelessWidget {
  const _ReviewAssetCard({
    super.key,
    required this.asset,
    required this.onCandidate,
    required this.onAsset,
  });

  final TagReviewAssetDto asset;
  final void Function(TagCandidateDto candidate, String state) onCandidate;
  final ValueChanged<String> onAsset;

  @override
  Widget build(BuildContext context) {
    final path = firstExistingImagePath(<String?>[asset.path]);
    return Container(
      margin: const EdgeInsets.only(bottom: 12),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: _elevated,
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: _hairline),
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          ClipRRect(
            borderRadius: BorderRadius.circular(8),
            child: SizedBox(
              width: 86,
              height: 86,
              child: path.isEmpty
                  ? const ColoredBox(
                      color: Color(0xFF101012),
                      child: Icon(Icons.image_outlined, color: _muted),
                    )
                  : Image.file(
                      File(path),
                      fit: BoxFit.cover,
                      cacheWidth: 180,
                      errorBuilder: (context, error, stack) => const ColoredBox(
                        color: Color(0xFF101012),
                        child: Icon(Icons.broken_image_outlined, color: _muted),
                      ),
                    ),
            ),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    Expanded(
                      child: Text(
                        asset.title.trim().isEmpty
                            ? fileNameOf(asset.path)
                            : asset.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          color: _ink,
                          fontSize: 12,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                    ),
                    _TagButton(
                      key: ValueKey<String>('tag-asset-accept-${asset.path}'),
                      label: '全部接受',
                      onTap: () => onAsset('accepted'),
                    ),
                    const SizedBox(width: 5),
                    _TagButton(
                      key: ValueKey<String>('tag-asset-ignore-${asset.path}'),
                      label: '全部忽略',
                      danger: true,
                      onTap: () => onAsset('ignored'),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Wrap(
                  spacing: 7,
                  runSpacing: 7,
                  children: <Widget>[
                    for (final candidate in asset.candidates)
                      Container(
                        key: ValueKey<String>(
                          'tag-candidate-${asset.path}-${candidate.tag}',
                        ),
                        padding: const EdgeInsets.fromLTRB(9, 4, 5, 4),
                        decoration: BoxDecoration(
                          color: _ink.withValues(alpha: 0.05),
                          borderRadius: BorderRadius.circular(999),
                          border: Border.all(color: _hairline),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            Text(
                              '${displayTag(candidate.tag)} · '
                              '${(candidate.score * 100).round()}%',
                              style: const TextStyle(
                                color: _ink,
                                fontSize: 10.5,
                              ),
                            ),
                            const SizedBox(width: 4),
                            _MiniAction(
                              key: ValueKey<String>(
                                'tag-accept-${asset.path}-${candidate.tag}',
                              ),
                              label: '接受',
                              onTap: () => onCandidate(candidate, 'accepted'),
                            ),
                            _MiniAction(
                              key: ValueKey<String>(
                                'tag-ignore-${asset.path}-${candidate.tag}',
                              ),
                              label: '忽略',
                              danger: true,
                              onTap: () => onCandidate(candidate, 'ignored'),
                            ),
                          ],
                        ),
                      ),
                  ],
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _ThresholdRow extends StatelessWidget {
  const _ThresholdRow({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
  });

  final String label;
  final double value;
  final ValueChanged<double> onChanged;

  @override
  Widget build(BuildContext context) {
    final clamped = value.clamp(0.0, 1.0);
    return Row(
      children: <Widget>[
        SizedBox(
          width: 180,
          child: Text(
            label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(color: _ink, fontSize: 11.5),
          ),
        ),
        Expanded(
          child: Slider(
            value: clamped,
            min: 0,
            max: 1,
            divisions: 100,
            label: clamped.toStringAsFixed(2),
            activeColor: KanalibColors.accent,
            inactiveColor: _ink.withValues(alpha: 0.08),
            onChanged: onChanged,
          ),
        ),
        SizedBox(
          width: 44,
          child: Text(
            clamped.toStringAsFixed(2),
            textAlign: TextAlign.right,
            style: const TextStyle(color: _muted, fontSize: 11),
          ),
        ),
      ],
    );
  }
}

class _Panel extends StatelessWidget {
  const _Panel({required this.title, required this.child, this.trailing});

  final String title;
  final Widget child;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: _surface,
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: _hairline),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              Text(
                title,
                style: const TextStyle(
                  color: _ink,
                  fontSize: 12.5,
                  fontWeight: FontWeight.w700,
                ),
              ),
              const Spacer(),
              ?trailing,
            ],
          ),
          const SizedBox(height: 10),
          child,
        ],
      ),
    );
  }
}

class _Metric extends StatelessWidget {
  const _Metric({required this.label, required this.value, this.tone});

  final String label;
  final String value;
  final Color? tone;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Text(label, style: const TextStyle(color: _muted, fontSize: 10)),
        const SizedBox(height: 2),
        ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 300),
          child: Text(
            value,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              color: tone ?? _ink,
              fontSize: 12,
              fontWeight: FontWeight.w600,
            ),
          ),
        ),
      ],
    );
  }
}

class _SectionLabel extends StatelessWidget {
  const _SectionLabel({required this.label});

  final String label;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 4),
      child: Text(
        label,
        style: const TextStyle(
          color: _muted,
          fontSize: 10,
          fontWeight: FontWeight.w700,
          letterSpacing: 0.6,
        ),
      ),
    );
  }
}

class _EmptyLine extends StatelessWidget {
  const _EmptyLine({required this.label});

  final String label;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 10),
      child: Text(label, style: const TextStyle(color: _muted, fontSize: 11.5)),
    );
  }
}

class _TagField extends StatelessWidget {
  const _TagField({
    super.key,
    required this.controller,
    required this.label,
    required this.hint,
    this.obscure = false,
  });

  final TextEditingController controller;
  final String label;
  final String hint;
  final bool obscure;

  @override
  Widget build(BuildContext context) {
    return TextField(
      controller: controller,
      obscureText: obscure,
      enableSuggestions: !obscure,
      autocorrect: false,
      style: const TextStyle(color: _ink, fontSize: 11.5),
      cursorColor: _ink,
      decoration: InputDecoration(
        labelText: label,
        labelStyle: const TextStyle(color: _muted, fontSize: 10.5),
        hintText: hint,
        hintStyle: const TextStyle(color: _muted, fontSize: 10.5),
        isDense: true,
        filled: true,
        fillColor: _ink.withValues(alpha: 0.05),
        contentPadding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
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
          borderSide: BorderSide(color: _ink.withValues(alpha: 0.3)),
        ),
      ),
    );
  }
}

class _TabPill extends StatelessWidget {
  const _TabPill({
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
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
        decoration: BoxDecoration(
          color: selected ? _ink.withValues(alpha: 0.1) : Colors.transparent,
          borderRadius: BorderRadius.circular(999),
          border: Border.all(
            color: selected ? _ink.withValues(alpha: 0.24) : _hairline,
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: selected ? _ink : _muted,
            fontSize: 11,
            fontWeight: FontWeight.w600,
          ),
        ),
      ),
    );
  }
}

class _TagButton extends StatelessWidget {
  const _TagButton({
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

class _MiniAction extends StatelessWidget {
  const _MiniAction({
    super.key,
    required this.label,
    required this.onTap,
    this.danger = false,
  });

  final String label;
  final VoidCallback onTap;
  final bool danger;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(999),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
        child: Text(
          label,
          style: TextStyle(
            color: danger ? KanalibColors.favorite : KanalibColors.accent,
            fontSize: 9.5,
            fontWeight: FontWeight.w700,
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
