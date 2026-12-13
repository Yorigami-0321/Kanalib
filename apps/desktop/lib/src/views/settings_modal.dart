import 'dart:async';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../rust/api/types.dart';
import '../state/app_controller.dart';
import '../theme/kanalib_theme.dart';

const _surfaceHigh = Color(0xFF161616);
const _border = Color(0x1FF7F4EE);
const _muted = Color(0x8CF7F4EE);
const _text = Color(0xFFF7F4EE);
const _accent = Color(0xFF8F8F92);

const _tabLabels = <String>['图库与来源', '扫描过滤与忽略', '规则与安全', '缓存与备份', '诊断与快捷键'];
const _tabIcons = <IconData>[
  Icons.photo_library_outlined,
  Icons.filter_alt_outlined,
  Icons.policy_outlined,
  Icons.settings_backup_restore_rounded,
  Icons.monitor_heart_outlined,
];

/// Centered Settings Center surface.
class SettingsModal extends StatefulWidget {
  const SettingsModal({super.key, required this.controller});

  final AppController controller;

  @override
  State<SettingsModal> createState() => _SettingsModalState();
}

class _SettingsModalState extends State<SettingsModal> {
  int _tab = 0;
  int _requestedTab = 0;
  bool _loading = false;
  String? _error;

  List<SourceInfoDto> _sources = <SourceInfoDto>[];
  final Map<String, String> _aliasDrafts = <String, String>{};
  final Map<String, TextEditingController> _aliasControllers =
      <String, TextEditingController>{};
  int? _lastRootCount;
  BigInt? _lastRevision;

  String? _filterRoot;
  final TextEditingController _globsController = TextEditingController();
  final TextEditingController _minController = TextEditingController();
  final TextEditingController _maxController = TextEditingController();
  bool _includeHidden = false;
  bool _removeExcluded = false;
  String? _filterError;
  ScanFilterPreviewDto? _filterPreview;
  IgnoreRulesDto? _ignoreRules;
  List<ProtectedPathDto> _protectedPaths = <ProtectedPathDto>[];
  final TextEditingController _ignoreGlobController = TextEditingController();
  final TextEditingController _protectedController = TextEditingController();
  ProtectedPreviewDto? _protectedPreview;

  String? _rulesPath;

  CacheStatsDto? _cacheStats;
  BackupStatusDto? _backupStatus;
  final TextEditingController _keepFilesController = TextEditingController();
  final TextEditingController _keepDaysController = TextEditingController();
  bool _planEnabled = true;
  String _planFrequency = 'daily';
  String? _backupError;

  DataPathsDto? _dataPaths;

  bool _showRemoteForm = false;
  String _remoteKind = 'immich';
  final TextEditingController _remoteNameController = TextEditingController();
  final TextEditingController _remoteUrlController = TextEditingController();
  final Map<String, TextEditingController> _apiKeyControllers =
      <String, TextEditingController>{};
  String? _remoteBusyId;

  AppController get controller => widget.controller;

  @override
  void initState() {
    super.initState();
    _tab = controller.settingsInitialTab.clamp(0, _tabLabels.length - 1);
    _requestedTab = controller.settingsInitialTab;
    controller.addListener(_onControllerChanged);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_loadTab(_tab));
    });
  }

  @override
  void dispose() {
    controller.removeListener(_onControllerChanged);
    _globsController.dispose();
    _minController.dispose();
    _maxController.dispose();
    _ignoreGlobController.dispose();
    _protectedController.dispose();
    _keepFilesController.dispose();
    _keepDaysController.dispose();
    _remoteNameController.dispose();
    _remoteUrlController.dispose();
    for (final entry in _aliasControllers.values) {
      entry.dispose();
    }
    for (final entry in _apiKeyControllers.values) {
      entry.dispose();
    }
    super.dispose();
  }

  void _onControllerChanged() {
    final requested = controller.settingsInitialTab;
    if (controller.settingsOpen && requested != _requestedTab) {
      _requestedTab = requested;
      if (!mounted) return;
      setState(() => _tab = requested.clamp(0, _tabLabels.length - 1));
      unawaited(_loadTab(_tab));
      return;
    }
    if (!controller.settingsOpen || !mounted) return;
    final summary = controller.summary;
    final rootCount = summary?.roots.length;
    final revision = summary?.revision;
    final changed = rootCount != _lastRootCount || revision != _lastRevision;
    _lastRootCount = rootCount;
    _lastRevision = revision;
    if (changed && _tab == 0) {
      unawaited(_loadSources());
    }
  }

  Future<void> _loadTab(int tab) async {
    if (!mounted) return;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      switch (tab) {
        case 0:
          await _loadSources();
          break;
        case 1:
          await _loadFilterWorkspace();
          break;
        case 2:
          await _loadRules();
          break;
        case 3:
          await _loadBackup();
          break;
        case 4:
          await _loadDataPaths();
          break;
      }
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _selectTab(int tab) async {
    if (_tab == tab) return;
    setState(() => _tab = tab);
    await _loadTab(tab);
  }

  Future<void> _loadSources() async {
    final sources = await controller.backend.listSources();
    if (!mounted) return;
    setState(() {
      _sources = sources;
      for (final source in sources.where((entry) => entry.kind == 'local')) {
        _aliasDrafts.putIfAbsent(
          source.locator,
          () => source.alias ?? '',
        );
        final controller = _aliasControllers.putIfAbsent(
          source.locator,
          () => TextEditingController(),
        );
        if (!controller.selection.isValid) {
          controller.text = _aliasDrafts[source.locator] ?? '';
        }
      }
    });
  }

  Future<void> _loadFilterWorkspace() async {
    final sources = await controller.backend.listSources();
    final ignore = await controller.backend.getIgnoreRules();
    final protected = await controller.backend.listProtectedPaths();
    if (!mounted) return;
    final roots = sources
        .where((source) => source.kind == 'local')
        .map((source) => source.locator)
        .toList();
    final previousRoot = _filterRoot;
    final root = previousRoot != null && roots.contains(previousRoot)
        ? previousRoot
        : (roots.isEmpty ? null : roots.first);
    ScanFilterDto? filter;
    if (root != null) {
      filter = await controller.backend.getScanFilter(root: root);
    }
    if (!mounted) return;
    setState(() {
      _sources = sources;
      _ignoreRules = ignore;
      _protectedPaths = protected;
      _filterRoot = root;
      _filterPreview = null;
      _protectedPreview = null;
      _applyFilterToEditors(filter);
    });
  }

  void _applyFilterToEditors(ScanFilterDto? filter) {
    _includeHidden = filter?.includeHidden ?? false;
    _globsController.text = (filter?.excludeGlobs ?? const <String>[]).join('\n');
    _minController.text = filter?.minBytes?.toString() ?? '';
    _maxController.text = filter?.maxBytes?.toString() ?? '';
  }

  Future<void> _selectFilterRoot(String root) async {
    try {
      final filter = await controller.backend.getScanFilter(root: root);
      if (!mounted) return;
      setState(() {
        _filterRoot = root;
        _filterPreview = null;
        _applyFilterToEditors(filter);
      });
    } catch (error) {
      controller.showToast('读取扫描过滤失败：$error');
    }
  }

  ScanFilterDto _buildFilter() {
    final globs = _globsController.text
        .split(RegExp(r'[\r\n]+'))
        .map((line) => line.trim())
        .where((line) => line.isNotEmpty)
        .toList();
    return ScanFilterDto(
      excludeGlobs: globs,
      includeHidden: _includeHidden,
      minBytes: BigInt.tryParse(_minController.text.trim()),
      maxBytes: BigInt.tryParse(_maxController.text.trim()),
    );
  }

  bool _validateFilter() {
    final minText = _minController.text.trim();
    final maxText = _maxController.text.trim();
    BigInt? minBytes;
    BigInt? maxBytes;
    if (minText.isNotEmpty) {
      minBytes = BigInt.tryParse(minText);
      if (minBytes == null || minBytes < BigInt.zero) {
        setState(() => _filterError = '最小字节必须是非负整数');
        return false;
      }
    }
    if (maxText.isNotEmpty) {
      maxBytes = BigInt.tryParse(maxText);
      if (maxBytes == null || maxBytes < BigInt.zero) {
        setState(() => _filterError = '最大字节必须是非负整数');
        return false;
      }
    }
    if (minBytes != null && maxBytes != null && minBytes > maxBytes) {
      setState(() => _filterError = '最小字节不能大于最大字节');
      return false;
    }
    if (_filterError != null) setState(() => _filterError = null);
    return true;
  }

  Future<void> _previewFilter() async {
    final root = _filterRoot;
    if (root == null) return;
    if (!_validateFilter()) return;
    try {
      final preview = await controller.backend.previewScanFilter(
        root: root,
        filter: _buildFilter(),
      );
      if (!mounted) return;
      setState(() => _filterPreview = preview);
    } catch (error) {
      controller.showToast('预览失败：$error');
    }
  }

  Future<void> _applyFilter() async {
    final root = _filterRoot;
    if (root == null) return;
    if (!_validateFilter()) return;
    try {
      final applied = await controller.backend.applyScanFilter(
        root: root,
        filter: _buildFilter(),
        removeExcluded: _removeExcluded,
      );
      controller.showToast(
        '已应用过滤：保留 ${applied.kept}，排除 ${applied.excluded}',
      );
    } catch (error) {
      controller.showToast('应用过滤失败：$error');
    }
  }

  Future<void> _reloadIgnoreRules() async {
    try {
      final ignore = await controller.backend.getIgnoreRules();
      if (!mounted) return;
      setState(() => _ignoreRules = ignore);
    } catch (error) {
      controller.showToast('读取忽略规则失败：$error');
    }
  }

  Future<void> _addIgnoredGlob() async {
    final root = _filterRoot;
    final pattern = _ignoreGlobController.text.trim();
    if (root == null || pattern.isEmpty) return;
    try {
      await controller.backend.addIgnoredGlob(root: root, pattern: pattern);
      _ignoreGlobController.clear();
      await _reloadIgnoreRules();
      controller.showToast('已添加忽略 glob');
    } catch (error) {
      controller.showToast('添加忽略规则失败：$error');
    }
  }

  Future<void> _restoreIgnoredPath(String path) async {
    try {
      await controller.backend.restoreIgnoredPaths(paths: <String>[path]);
      await _reloadIgnoreRules();
    } catch (error) {
      controller.showToast('恢复失败：$error');
    }
  }

  Future<void> _restoreIgnoredHash(String hash) async {
    try {
      await controller.backend.restoreIgnoredHashes(hashes: <String>[hash]);
      await _reloadIgnoreRules();
    } catch (error) {
      controller.showToast('恢复失败：$error');
    }
  }

  Future<void> _restoreIgnoredGlob(String root, String pattern) async {
    try {
      await controller.backend.restoreIgnoredGlob(root: root, pattern: pattern);
      await _reloadIgnoreRules();
    } catch (error) {
      controller.showToast('恢复失败：$error');
    }
  }

  Future<void> _restoreAllIgnored() async {
    final rules = _ignoreRules;
    if (rules == null) return;
    try {
      var restored = 0;
      if (rules.paths.isNotEmpty) {
        restored += await controller.backend.restoreIgnoredPaths(
          paths: rules.paths,
        );
      }
      if (rules.sha1.isNotEmpty) {
        restored += await controller.backend.restoreIgnoredHashes(
          hashes: rules.sha1,
        );
      }
      for (final glob in rules.globs) {
        for (final pattern in glob.patterns) {
          if (await controller.backend.restoreIgnoredGlob(
            root: glob.root,
            pattern: pattern,
          )) {
            restored += 1;
          }
        }
      }
      await _reloadIgnoreRules();
      controller.showToast('已恢复 $restored 条忽略规则');
    } catch (error) {
      controller.showToast('一键恢复失败：$error');
    }
  }

  Future<void> _previewProtected() async {
    final entry = _protectedController.text.trim();
    if (entry.isEmpty) return;
    try {
      final preview = await controller.backend.previewProtectedEntry(
        entry: entry,
      );
      if (!mounted) return;
      setState(() => _protectedPreview = preview);
    } catch (error) {
      controller.showToast('预览保护路径失败：$error');
    }
  }

  Future<void> _addProtected() async {
    final entry = _protectedController.text.trim();
    if (entry.isEmpty) return;
    try {
      final preview = await controller.backend.addProtectedEntry(entry: entry);
      final protected = await controller.backend.listProtectedPaths();
      if (!mounted) return;
      setState(() {
        _protectedPreview = preview;
        _protectedPaths = protected;
        _protectedController.clear();
      });
      controller.showToast('已添加保护路径');
    } catch (error) {
      controller.showToast('添加保护路径失败：$error');
    }
  }

  Future<void> _removeProtected(String path) async {
    try {
      await controller.backend.removeProtectedPath(path: path);
      final protected = await controller.backend.listProtectedPaths();
      if (!mounted) return;
      setState(() => _protectedPaths = protected);
    } catch (error) {
      controller.showToast('移除保护路径失败：$error');
    }
  }

  Future<void> _loadRules() async {
    final path = await controller.backend.getSetting(
      key: 'desktop.rulesFilePath',
    );
    if (!mounted) return;
    setState(() => _rulesPath = path);
  }

  Future<void> _pickRulesFile() async {
    final result = await FilePicker.pickFiles(
      dialogTitle: '选择 rules.toml',
      type: FileType.custom,
      allowedExtensions: <String>['toml'],
    );
    final path = result == null || result.files.isEmpty
        ? null
        : result.files.first.path;
    if (path == null) return;
    await controller.backend.setSetting(
      key: 'desktop.rulesFilePath',
      value: path,
    );
    if (!mounted) return;
    setState(() => _rulesPath = path);
    controller.showToast('已选择规则文件');
  }

  Future<void> _reloadRules() async {
    await controller.reloadRules(rulesFile: _rulesPath);
  }

  Future<void> _loadBackup() async {
    final stats = await controller.backend.getCacheStats();
    final status = await controller.backend.getBackupStatus();
    if (!mounted) return;
    setState(() {
      _cacheStats = stats;
      _backupStatus = status;
      _planEnabled = status.plan.enabled;
      _planFrequency = status.plan.frequency;
      _keepFilesController.text = '${status.plan.keepFiles}';
      _keepDaysController.text = status.plan.keepDays?.toString() ?? '';
    });
  }

  Future<void> _cleanupThumbs() async {
    try {
      final cleanup = await controller.backend.cleanupOrphanThumbs();
      controller.showToast(
        '已清理 ${cleanup.removed} 个孤儿缩略图（${_formatBytes(cleanup.bytes)}）',
      );
      await _loadBackup();
    } catch (error) {
      controller.showToast('清理缩略图失败：$error');
    }
  }

  Future<void> _backupNow() async {
    try {
      final report = await controller.backend.backupNow();
      controller.showToast('备份完成：${report.destination}');
      await _loadBackup();
    } catch (error) {
      controller.showToast('备份失败：$error');
    }
  }

  Future<void> _restoreBackup() async {
    final result = await FilePicker.pickFiles(
      dialogTitle: '选择备份数据库',
      type: FileType.custom,
      allowedExtensions: <String>['db', 'sqlite', 'sqlite3'],
    );
    final path = result == null || result.files.isEmpty
        ? null
        : result.files.first.path;
    if (path == null) return;
    if (!mounted) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        backgroundColor: _surfaceHigh,
        title: const Text('确认从备份恢复', style: TextStyle(color: _text)),
        content: Text(
          '将用所选备份覆盖当前数据库，恢复后可能需要重启应用。\n$path',
          style: const TextStyle(color: _muted, fontSize: 13, height: 1.5),
        ),
        actions: <Widget>[
          TextButton(
            key: const ValueKey<String>('settings-restore-cancel'),
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('取消'),
          ),
          TextButton(
            key: const ValueKey<String>('settings-restore-confirm'),
            onPressed: () => Navigator.of(context).pop(true),
            style: TextButton.styleFrom(
              foregroundColor: const Color(0xFFF46B7A),
            ),
            child: const Text('恢复'),
          ),
        ],
      ),
    );
    if (!(confirmed ?? false) || !mounted) return;
    try {
      final report = await controller.backend.restoreBackup(candidate: path);
      controller.showToast(
        report.requiresRestart ? '恢复已暂存，重启后生效' : '备份恢复完成',
      );
      await _loadBackup();
    } catch (error) {
      controller.showToast('恢复失败：$error');
    }
  }

  Future<void> _cancelPendingRestore() async {
    await controller.cancelPendingRestore();
    await _loadBackup();
  }

  Future<void> _saveBackupPlan() async {
    final keepFilesText = _keepFilesController.text.trim();
    final keepDaysText = _keepDaysController.text.trim();
    final keepFiles = int.tryParse(keepFilesText);
    if (keepFiles == null || keepFiles <= 0) {
      setState(() => _backupError = '保留文件数必须是大于 0 的整数');
      return;
    }
    int? keepDays;
    if (keepDaysText.isNotEmpty) {
      keepDays = int.tryParse(keepDaysText);
      if (keepDays == null || keepDays <= 0) {
        setState(() => _backupError = '保留天数必须留空或为大于 0 的整数');
        return;
      }
    }
    if (_backupError != null) setState(() => _backupError = null);
    try {
      await controller.backend.setBackupPlan(
        plan: BackupPlanDto(
          enabled: _planEnabled,
          frequency: _planFrequency,
          keepFiles: keepFiles,
          keepDays: keepDays,
        ),
      );
      controller.showToast('已保存备份计划');
      await _loadBackup();
    } catch (error) {
      controller.showToast('保存备份计划失败：$error');
    }
  }

  Future<void> _loadDataPaths() async {
    final paths = await controller.backend.getDataPaths();
    if (!mounted) return;
    setState(() => _dataPaths = paths);
  }

  Future<void> _copyText(String value, String label) async {
    try {
      await Clipboard.setData(ClipboardData(text: value));
      controller.showToast('已复制$label');
    } catch (error) {
      controller.showToast('复制失败：$error');
    }
  }

  Future<void> _revealPath(String path) async {
    try {
      await controller.backend.revealInExplorer(path: path);
    } catch (error) {
      controller.showToast('打开路径失败：$error');
    }
  }

  Future<void> _copyDiagnostics() async {
    try {
      final report = await controller.backend.getDiagnosticsReport();
      await Clipboard.setData(ClipboardData(text: report));
      controller.showToast('已生成并复制诊断报告');
    } catch (error) {
      controller.showToast('生成诊断报告失败：$error');
    }
  }

  Future<void> _addLocalRoot() async {
    final path = await FilePicker.getDirectoryPath(
      dialogTitle: '添加本地图库文件夹',
    );
    if (path == null) return;
    await controller.addRoots(<String>[path]);
    await _loadSources();
  }

  Future<void> _setAlias(SourceInfoDto source, String alias) async {
    final trimmed = alias.trim();
    _aliasDrafts[source.locator] = trimmed;
    try {
      await controller.backend.setSourceAlias(
        root: source.locator,
        alias: trimmed,
      );
      await _loadSources();
      controller.showToast('已更新来源别名');
    } catch (error) {
      controller.showToast('更新别名失败：$error');
    }
  }

  Future<void> _rescanRoot(SourceInfoDto source) async {
    try {
      await controller.backend.rescanRoot(root: source.locator);
      controller.showToast('已请求重新扫描该来源');
    } catch (error) {
      controller.showToast('重新扫描失败：$error');
    }
  }

  Future<void> _removeLocalRoot(SourceInfoDto source) async {
    final confirmed = await _confirmRemoval(
      title: '移除本地图库',
      message:
          '将把「${source.alias?.trim().isNotEmpty == true ? source.alias : source.name}」'
          '从图库来源中移除，磁盘文件不会被删除。',
      confirmKey: 'settings-remove-root-confirm',
      cancelKey: 'settings-remove-root-cancel',
    );
    if (!confirmed) return;
    await controller.removeRoot(source.locator);
    _aliasDrafts.remove(source.locator);
    await _loadSources();
  }

  Future<bool> _confirmRemoval({
    required String title,
    required String message,
    required String confirmKey,
    required String cancelKey,
  }) async {
    if (!mounted) return false;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        backgroundColor: _surfaceHigh,
        title: Text(title, style: const TextStyle(color: _text)),
        content: Text(
          message,
          style: const TextStyle(color: _muted, fontSize: 13, height: 1.5),
        ),
        actions: <Widget>[
          TextButton(
            key: ValueKey<String>(cancelKey),
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('取消'),
          ),
          TextButton(
            key: ValueKey<String>(confirmKey),
            onPressed: () => Navigator.of(context).pop(true),
            style: TextButton.styleFrom(
              foregroundColor: const Color(0xFFF46B7A),
            ),
            child: const Text('移除'),
          ),
        ],
      ),
    );
    return confirmed ?? false;
  }

  Future<void> _addRemoteSource() async {
    final name = _remoteNameController.text.trim();
    final url = _remoteUrlController.text.trim();
    if (name.isEmpty || url.isEmpty) {
      controller.showToast('请填写来源名称与地址');
      return;
    }
    try {
      if (_remoteKind == 'immich') {
        await controller.backend.addImmichSource(name: name, baseUrl: url);
      } else {
        await controller.backend.addWebdavSource(name: name, baseUrl: url);
      }
      _remoteNameController.clear();
      _remoteUrlController.clear();
      if (mounted) setState(() => _showRemoteForm = false);
      await _loadSources();
      controller.showToast('已添加远端来源');
    } catch (error) {
      controller.showToast('添加远端来源失败：$error');
    }
  }

  Future<void> _removeRemoteSource(SourceInfoDto source) async {
    final id = source.id;
    if (id == null) return;
    final confirmed = await _confirmRemoval(
      title: '移除远端来源',
      message:
          '将移除「${source.alias?.trim().isNotEmpty == true ? source.alias : source.name}」'
          '，已导入的本地索引不会自动删除。',
      confirmKey: 'settings-remove-remote-confirm',
      cancelKey: 'settings-remove-remote-cancel',
    );
    if (!confirmed) return;
    try {
      await controller.backend.removeRemoteSource(id: id);
      _aliasDrafts.remove(source.locator);
      await _loadSources();
    } catch (error) {
      controller.showToast('移除远端来源失败：$error');
    }
  }

  TextEditingController _apiKeyController(SourceInfoDto source) {
    final key = '${source.id}';
    return _apiKeyControllers.putIfAbsent(
      key,
      () => TextEditingController(),
    );
  }

  Future<void> _setApiKey(SourceInfoDto source) async {
    final id = source.id;
    if (id == null) return;
    final apiKey = _apiKeyController(source).text.trim();
    if (apiKey.isEmpty) return;
    try {
      await controller.backend.setSourceApiKey(id: id, apiKey: apiKey);
      _apiKeyController(source).clear();
      await _loadSources();
      controller.showToast('已保存密钥');
    } catch (error) {
      controller.showToast('保存密钥失败：$error');
    }
  }

  Future<void> _clearApiKey(SourceInfoDto source) async {
    final id = source.id;
    if (id == null) return;
    try {
      await controller.backend.clearSourceApiKey(id: id);
      await _loadSources();
      controller.showToast('已清除密钥');
    } catch (error) {
      controller.showToast('清除密钥失败：$error');
    }
  }

  Future<void> _testRemote(SourceInfoDto source) async {
    final id = source.id;
    if (id == null) return;
    setState(() => _remoteBusyId = '${source.id}');
    try {
      final status = await controller.backend.testRemoteSource(id: id);
      controller.showToast(
        status.online
            ? '连接成功：${status.assetCount} 个资产'
            : (status.lastError ?? '连接失败'),
      );
    } catch (error) {
      controller.showToast('测试连接失败：$error');
    } finally {
      if (mounted) setState(() => _remoteBusyId = null);
    }
  }

  Future<void> _syncRemote(SourceInfoDto source) async {
    final id = source.id;
    if (id == null) return;
    setState(() => _remoteBusyId = '${source.id}');
    try {
      final report = await controller.backend.syncRemoteSource(id: id);
      controller.showToast(
        '同步完成：导入 ${report.imported}，更新 ${report.updated}，失败 ${report.failed}',
      );
      await _loadSources();
    } catch (error) {
      controller.showToast('同步失败：$error');
    } finally {
      if (mounted) setState(() => _remoteBusyId = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (!controller.settingsOpen) return const SizedBox.shrink();
    return Stack(
      key: const ValueKey<String>('settings-center'),
      children: <Widget>[
        Positioned.fill(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: controller.closeSettings,
            child: const ColoredBox(color: Color(0xA6040406)),
          ),
        ),
        Center(
          child: Padding(
            padding: const EdgeInsets.all(24),
            child: ConstrainedBox(
              constraints: const BoxConstraints(
                maxWidth: 880,
                maxHeight: 680,
              ),
              child: SizedBox(
                width: double.infinity,
                height: double.infinity,
                child: FrostedSurface(
                  borderRadius: const BorderRadius.all(Radius.circular(18)),
                  tint: const Color(0xF20C0C0C),
                  borderColor: const Color(0x26F7F4EE),
                  padding: EdgeInsets.zero,
                  boxShadow: const <BoxShadow>[
                    BoxShadow(
                      color: Color(0xA6000000),
                      blurRadius: 48,
                      offset: Offset(0, 20),
                    ),
                  ],
                  child: Row(
                    children: <Widget>[
                      _buildTabRail(),
                      const VerticalDivider(width: 1, color: _border),
                      Expanded(child: _buildBody()),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _buildTabRail() {
    return SizedBox(
      width: 196,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Padding(
            padding: const EdgeInsets.fromLTRB(18, 18, 12, 12),
            child: Row(
              children: <Widget>[
                const Expanded(
                  child: Text(
                    '设置与图库管理',
                    style: TextStyle(
                      color: _text,
                      fontSize: 14,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                ),
                _IconAction(
                  key: const ValueKey<String>('settings-close'),
                  icon: Icons.close_rounded,
                  tooltip: '关闭（Esc）',
                  onTap: controller.closeSettings,
                ),
              ],
            ),
          ),
          const Divider(height: 1, color: _border),
          const SizedBox(height: 8),
          for (var index = 0; index < _tabLabels.length; index += 1)
            _TabButton(
              key: ValueKey<String>('settings-tab-$index'),
              icon: _tabIcons[index],
              label: _tabLabels[index],
              selected: _tab == index,
              onTap: () => unawaited(_selectTab(index)),
            ),
          const Spacer(),
          Padding(
            padding: const EdgeInsets.all(14),
            child: Text(
              'Ctrl+, 随时打开\nEsc 关闭设置',
              style: TextStyle(
                color: _muted.withValues(alpha: 0.8),
                fontSize: 10,
                height: 1.5,
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildBody() {
    return Column(
      children: <Widget>[
        Padding(
          padding: const EdgeInsets.fromLTRB(22, 18, 22, 12),
          child: Row(
            children: <Widget>[
              Text(
                _tabLabels[_tab],
                style: const TextStyle(
                  color: _text,
                  fontSize: 16,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const Spacer(),
              if (_loading)
                const SizedBox(
                  width: 14,
                  height: 14,
                  child: CircularProgressIndicator(
                    strokeWidth: 1.5,
                    color: _accent,
                  ),
                ),
            ],
          ),
        ),
        const Divider(height: 1, color: _border),
        if (_error != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(22, 12, 22, 0),
            child: _Notice(text: _error!, tone: _NoticeTone.error),
          ),
        Expanded(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(22, 16, 22, 24),
            child: _buildTabContent(),
          ),
        ),
      ],
    );
  }

  Widget _buildTabContent() {
    switch (_tab) {
      case 0:
        return _buildSourcesTab();
      case 1:
        return _buildFilterTab();
      case 2:
        return _buildRulesTab();
      case 3:
        return _buildBackupTab();
      case 4:
        return _buildDiagnosticsTab();
      default:
        return const SizedBox.shrink();
    }
  }

  Widget _buildSourcesTab() {
    final local = _sources.where((source) => source.kind == 'local').toList();
    final remote = _sources.where((source) => source.kind != 'local').toList();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _Section(
          title: '本地图库',
          description: '别名只影响显示，不会移动磁盘上的文件夹。',
          children: <Widget>[
            if (local.isEmpty)
              const _Hint('还没有本地图库来源。')
            else
              for (final source in local) _buildLocalSource(source),
            Align(
              alignment: Alignment.centerLeft,
              child: _ActionButton(
                key: const ValueKey<String>('settings-add-local-root'),
                label: '+ 添加本地文件夹',
                onTap: _addLocalRoot,
              ),
            ),
          ],
        ),
        const SizedBox(height: 18),
        _Section(
          title: '远端来源',
          description: 'Immich / WebDAV 在本阶段按只读来源接入。',
          children: <Widget>[
            if (remote.isEmpty)
              const _Hint('还没有远端来源。')
            else
              for (final source in remote) _buildRemoteSource(source),
            const SizedBox(height: 8),
            Row(
              children: <Widget>[
                _ActionButton(
                  key: const ValueKey<String>('settings-add-immich'),
                  label: '+ 添加 Immich',
                  primary: _showRemoteForm && _remoteKind == 'immich',
                  onTap: () => setState(() {
                    final same =
                        _showRemoteForm && _remoteKind == 'immich';
                    _remoteKind = 'immich';
                    _showRemoteForm = !same;
                  }),
                ),
                const SizedBox(width: 8),
                _ActionButton(
                  key: const ValueKey<String>('settings-add-webdav'),
                  label: '+ 添加 WebDAV',
                  primary: _showRemoteForm && _remoteKind == 'webdav',
                  onTap: () => setState(() {
                    final same =
                        _showRemoteForm && _remoteKind == 'webdav';
                    _remoteKind = 'webdav';
                    _showRemoteForm = !same;
                  }),
                ),
                const Spacer(),
                if (_showRemoteForm)
                  Text(
                    '正在添加 ${_remoteKind == 'immich' ? 'Immich' : 'WebDAV'}',
                    style: const TextStyle(color: _muted, fontSize: 10),
                  ),
              ],
            ),
            if (_showRemoteForm) ...<Widget>[
              const SizedBox(height: 10),
              _Field(
                label: '名称',
                child: _TextInput(
                  controller: _remoteNameController,
                  hint: '我的 Immich',
                ),
              ),
              _Field(
                label: 'Base URL',
                child: _TextInput(
                  controller: _remoteUrlController,
                  hint: 'https://immich.example.com',
                ),
              ),
              Align(
                alignment: Alignment.centerLeft,
                child: _ActionButton(
                  label: '创建来源',
                  primary: true,
                  onTap: _addRemoteSource,
                ),
              ),
            ],
          ],
        ),
      ],
    );
  }

  Widget _buildLocalSource(SourceInfoDto source) {
    return Container(
      margin: const EdgeInsets.only(bottom: 10),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: _surfaceHigh,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: _border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              const Icon(Icons.folder_outlined, size: 16, color: _muted),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  source.name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(color: _text, fontSize: 12.5),
                ),
              ),
              const _Badge(label: '本地'),
            ],
          ),
          const SizedBox(height: 6),
          Text(
            source.locator,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(color: _muted, fontSize: 10.5),
          ),
          const SizedBox(height: 8),
          Row(
            children: <Widget>[
              Expanded(
                child: TextFormField(
                  key: ValueKey<String>('settings-alias-${source.locator}'),
                  controller: _aliasControllers.putIfAbsent(
                    source.locator,
                    () => TextEditingController(
                      text: _aliasDrafts[source.locator] ?? source.alias ?? '',
                    ),
                  ),
                  style: const TextStyle(color: _text, fontSize: 11.5),
                  decoration: _inputDecoration('别名（留空恢复默认）'),
                  onChanged: (value) =>
                      setState(() => _aliasDrafts[source.locator] = value),
                  onFieldSubmitted: (value) =>
                      unawaited(_setAlias(source, value)),
                ),
              ),
              const SizedBox(width: 8),
              _ActionButton(
                key: ValueKey<String>(
                  'settings-save-alias-${source.locator}',
                ),
                label: '保存',
                onTap: () => unawaited(
                  _setAlias(
                    source,
                    _aliasDrafts[source.locator] ?? source.alias ?? '',
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            runSpacing: 6,
            children: <Widget>[
              _ActionButton(
                label: '重新扫描',
                onTap: () => unawaited(_rescanRoot(source)),
              ),
              _ActionButton(
                key: ValueKey<String>(
                  'settings-remove-root-${source.locator}',
                ),
                label: '移除',
                tone: _ActionTone.danger,
                onTap: () => unawaited(_removeLocalRoot(source)),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildRemoteSource(SourceInfoDto source) {
    final busy = _remoteBusyId == '${source.id}';
    return Container(
      margin: const EdgeInsets.only(bottom: 10),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: _surfaceHigh,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: _border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              Icon(
                source.kind == 'immich'
                    ? Icons.cloud_outlined
                    : Icons.dns_outlined,
                size: 16,
                color: _muted,
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  source.alias?.trim().isNotEmpty == true
                      ? source.alias!
                      : source.name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(color: _text, fontSize: 12.5),
                ),
              ),
              _Badge(label: source.kind == 'immich' ? 'Immich' : 'WebDAV'),
              const SizedBox(width: 6),
              _Badge(
                label: source.hasApiKey ? '已保存密钥' : '无密钥',
                tone: source.hasApiKey ? _BadgeTone.ok : _BadgeTone.muted,
              ),
            ],
          ),
          const SizedBox(height: 6),
          Text(
            source.locator,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(color: _muted, fontSize: 10.5),
          ),
          const SizedBox(height: 8),
          Row(
            children: <Widget>[
              Expanded(
                child: _TextInput(
                  controller: _apiKeyController(source),
                  hint: 'API key / 密码（不会回显已保存值）',
                  obscure: true,
                ),
              ),
              const SizedBox(width: 8),
              _ActionButton(
                label: '设置密钥',
                onTap: () => unawaited(_setApiKey(source)),
              ),
              const SizedBox(width: 6),
              _ActionButton(
                label: '清除',
                tone: _ActionTone.muted,
                onTap: () => unawaited(_clearApiKey(source)),
              ),
            ],
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            runSpacing: 6,
            children: <Widget>[
              _ActionButton(
                label: busy ? '连接中…' : '测试连接',
                onTap: busy ? null : () => unawaited(_testRemote(source)),
              ),
              _ActionButton(
                label: busy ? '同步中…' : '立即同步',
                onTap: busy ? null : () => unawaited(_syncRemote(source)),
              ),
              _ActionButton(
                key: ValueKey<String>(
                  'settings-remove-remote-${source.locator}',
                ),
                label: '移除',
                tone: _ActionTone.danger,
                onTap: () => unawaited(_removeRemoteSource(source)),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildFilterTab() {
    final roots = _sources
        .where((source) => source.kind == 'local')
        .map((source) => source.locator)
        .toList();
    final rules =
        _ignoreRules ??
        const IgnoreRulesDto(
          paths: <String>[],
          sha1: <String>[],
          globs: <IgnoreGlobDto>[],
        );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _Section(
          title: '扫描过滤',
          description: '按来源设置排除 glob、隐藏文件与体积范围。',
          children: <Widget>[
            if (roots.isEmpty)
              const _Hint('先添加一个本地图库来源。')
            else ...<Widget>[
              _Field(
                label: '来源',
                child: Wrap(
                  spacing: 8,
                  runSpacing: 6,
                  children: <Widget>[
                    for (final root in roots)
                      _ChoiceChip(
                        label: _shortPath(root),
                        selected: _filterRoot == root,
                        onTap: () => unawaited(_selectFilterRoot(root)),
                      ),
                  ],
                ),
              ),
              _Field(
                label: '排除 glob（每行一个）',
                child: _TextInput(
                  controller: _globsController,
                  hint: '**/thumbnails/**\n**/*.tmp',
                  maxLines: 4,
                ),
              ),
              _Field(
                label: '体积范围（字节）',
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: _TextInput(
                        controller: _minController,
                        hint: '最小字节',
                      ),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: _TextInput(
                        controller: _maxController,
                        hint: '最大字节',
                      ),
                    ),
                  ],
                ),
              ),
              Row(
                children: <Widget>[
                  Switch(
                    value: _includeHidden,
                    onChanged: (value) =>
                        setState(() => _includeHidden = value),
                  ),
                  const SizedBox(width: 6),
                  const Text(
                    '包含隐藏文件',
                    style: TextStyle(color: _text, fontSize: 11.5),
                  ),
                ],
              ),
              Row(
                children: <Widget>[
                  Checkbox(
                    key: const ValueKey<String>(
                      'settings-remove-excluded',
                    ),
                    value: _removeExcluded,
                    onChanged: (value) =>
                        setState(() => _removeExcluded = value ?? false),
                  ),
                  const SizedBox(width: 6),
                  const Expanded(
                    child: Text(
                      '同时从图库移除已入库的排除文件',
                      style: TextStyle(color: _text, fontSize: 11.5),
                    ),
                  ),
                ],
              ),
              if (_filterError != null)
                _Notice(text: _filterError!, tone: _NoticeTone.error),
              if (_filterPreview != null)
                _Notice(
                  text:
                      '匹配 ${_filterPreview!.matched} 张，排除 ${_filterPreview!.excluded} 张'
                      '${_filterPreview!.sampleExcluded.isEmpty ? '' : '，例如：${_filterPreview!.sampleExcluded.first}'}',
                  tone: _NoticeTone.info,
                ),
              Wrap(
                spacing: 8,
                runSpacing: 6,
                children: <Widget>[
                  _ActionButton(
                    key: const ValueKey<String>('settings-preview-filter'),
                    label: '预览影响',
                    onTap: _previewFilter,
                  ),
                  _ActionButton(
                    key: const ValueKey<String>('settings-apply-filter'),
                    label: '应用',
                    primary: true,
                    onTap: _applyFilter,
                  ),
                ],
              ),
            ],
          ],
        ),
        const SizedBox(height: 18),
        _Section(
          title: '忽略规则',
          description: '这些资产不会再次进入图库。',
          children: <Widget>[
            _IgnoreGroup(
              title: '忽略路径',
              emptyLabel: '没有忽略路径',
              values: rules.paths,
              onRestore: (value) => unawaited(_restoreIgnoredPath(value)),
            ),
            _IgnoreGroup(
              title: '内容哈希',
              emptyLabel: '没有忽略哈希',
              values: rules.sha1,
              onRestore: (value) => unawaited(_restoreIgnoredHash(value)),
            ),
            for (final glob in rules.globs)
              if (glob.patterns.isNotEmpty)
                _IgnoreGroup(
                  title: '${_shortPath(glob.root)} · glob',
                  emptyLabel: '没有 glob',
                  values: glob.patterns,
                  onRestore: (value) =>
                      unawaited(_restoreIgnoredGlob(glob.root, value)),
                ),
            const SizedBox(height: 8),
            Row(
              children: <Widget>[
                Expanded(
                  child: _TextInput(
                    controller: _ignoreGlobController,
                    hint: '新增忽略 glob',
                  ),
                ),
                const SizedBox(width: 8),
                _ActionButton(
                  label: '添加 glob',
                  onTap: _addIgnoredGlob,
                ),
                const SizedBox(width: 6),
                _ActionButton(
                  label: '一键恢复全部',
                  tone: _ActionTone.muted,
                  onTap: _restoreAllIgnored,
                ),
              ],
            ),
          ],
        ),
        const SizedBox(height: 18),
        _Section(
          title: '保护路径',
          description: '去重清理时永不触碰的路径或 glob。',
          children: <Widget>[
            if (_protectedPaths.isEmpty)
              const _Hint('还没有保护路径。')
            else
              for (final entry in _protectedPaths)
                _ValueRow(
                  value: entry.path,
                  hint: entry.isGlob
                      ? 'glob'
                      : (entry.exists ? '目录存在' : '目录不存在'),
                  trailing: _ActionButton(
                    label: '移除',
                    tone: _ActionTone.muted,
                    onTap: () => unawaited(_removeProtected(entry.path)),
                  ),
                ),
            const SizedBox(height: 8),
            Row(
              children: <Widget>[
                Expanded(
                  child: _TextInput(
                    controller: _protectedController,
                    hint: '路径或 glob',
                  ),
                ),
                const SizedBox(width: 8),
                _ActionButton(label: '预览命中', onTap: _previewProtected),
                const SizedBox(width: 6),
                _ActionButton(
                  label: '添加保护',
                  primary: true,
                  onTap: _addProtected,
                ),
              ],
            ),
            if (_protectedPreview != null)
              _Notice(
                text:
                    '命中 ${_protectedPreview!.matched} / ${_protectedPreview!.total} 张资产',
                tone: _NoticeTone.info,
              ),
          ],
        ),
      ],
    );
  }

  Widget _buildRulesTab() {
    final path = _rulesPath?.trim();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _Section(
          title: '规则文件',
          description: 'rules.toml 决定标签、分级与来源映射。',
          children: <Widget>[
            Container(
              padding: const EdgeInsets.all(12),
              decoration: BoxDecoration(
                color: _surfaceHigh,
                borderRadius: BorderRadius.circular(9),
                border: Border.all(color: _border),
              ),
              child: SelectableText(
                path == null || path.isEmpty ? '未选择（使用内置规则）' : path,
                style: TextStyle(
                  color: path == null || path.isEmpty ? _muted : _text,
                  fontSize: 11.5,
                  height: 1.4,
                ),
              ),
            ),
            const SizedBox(height: 10),
            Wrap(
              spacing: 8,
              runSpacing: 6,
              children: <Widget>[
                _ActionButton(
                  key: const ValueKey<String>('settings-pick-rules'),
                  label: '选择规则文件',
                  onTap: _pickRulesFile,
                ),
                _ActionButton(
                  key: const ValueKey<String>('settings-reload-rules'),
                  label: '热重载规则',
                  primary: true,
                  onTap: _reloadRules,
                ),
              ],
            ),
          ],
        ),
        const SizedBox(height: 18),
        _Section(
          title: '系统回收站',
          description: '移入回收站的图片仍可从 Windows 恢复。',
          children: <Widget>[
            Align(
              alignment: Alignment.centerLeft,
              child: _ActionButton(
                key: const ValueKey<String>('settings-open-recycle-bin'),
                label: '打开系统回收站',
                onTap: controller.openRecycleBin,
              ),
            ),
          ],
        ),
      ],
    );
  }

  Widget _buildBackupTab() {
    final stats = _cacheStats;
    final status = _backupStatus;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _Section(
          title: '缩略图缓存',
          description: '只清理数据库里已不存在的缩略图。',
          children: <Widget>[
            if (stats == null)
              const _Hint('正在读取缓存统计…')
            else ...<Widget>[
              _ValueRow(
                value: '${stats.files} 个文件',
                hint: _formatBytes(stats.bytes),
              ),
              _ValueRow(
                value: '${stats.orphanFiles} 个孤儿文件',
                hint: _formatBytes(stats.orphanBytes),
              ),
              const SizedBox(height: 8),
              Align(
                alignment: Alignment.centerLeft,
                child: _ActionButton(
                  key: const ValueKey<String>('settings-cleanup-thumbs'),
                  label: '清理孤儿缩略图',
                  onTap: _cleanupThumbs,
                ),
              ),
            ],
          ],
        ),
        const SizedBox(height: 18),
        _Section(
          title: '备份状态',
          description: '备份数据库与关键表，恢复会在重启后生效。',
          children: <Widget>[
            if (status == null)
              const _Hint('正在读取备份状态…')
            else ...<Widget>[
              _ValueRow(
                value: status.lastPath == null ? '尚未备份' : status.lastPath!,
                hint: status.lastAt == null
                    ? ''
                    : _formatTimestamp(status.lastAt!),
              ),
              if (status.lastError != null)
                _Notice(
                  text: status.lastError!,
                  tone: _NoticeTone.error,
                ),
              if (status.pendingRestore != null)
                _PendingRestoreBanner(
                  hint: status.pendingRestore!.candidate,
                  onCancel: _cancelPendingRestore,
                ),
              const SizedBox(height: 10),
              Wrap(
                spacing: 8,
                runSpacing: 6,
                children: <Widget>[
                  _ActionButton(
                    key: const ValueKey<String>('settings-backup-now'),
                    label: status.running ? '备份中…' : '立即备份',
                    primary: true,
                    onTap: status.running ? null : _backupNow,
                  ),
                  _ActionButton(
                    key: const ValueKey<String>('settings-restore-backup'),
                    label: '从备份恢复',
                    tone: _ActionTone.danger,
                    onTap: _restoreBackup,
                  ),
                ],
              ),
            ],
            const SizedBox(height: 16),
            const Divider(height: 1, color: _border),
            const SizedBox(height: 12),
            Row(
              children: <Widget>[
                Switch(
                  value: _planEnabled,
                  onChanged: (value) => setState(() => _planEnabled = value),
                ),
                const SizedBox(width: 6),
                const Text(
                  '启用计划备份',
                  style: TextStyle(color: _text, fontSize: 11.5),
                ),
                const Spacer(),
                _ChoiceChip(
                  label: '每天',
                  selected: _planFrequency == 'daily',
                  onTap: () => setState(() => _planFrequency = 'daily'),
                ),
                const SizedBox(width: 6),
                _ChoiceChip(
                  label: '每周',
                  selected: _planFrequency == 'weekly',
                  onTap: () => setState(() => _planFrequency = 'weekly'),
                ),
              ],
            ),
            const SizedBox(height: 10),
            Row(
              children: <Widget>[
                Expanded(
                  child: _Field(
                    label: '保留文件数',
                    child: _TextInput(
                      controller: _keepFilesController,
                      hint: '5',
                    ),
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: _Field(
                    label: '保留天数（可空）',
                    child: _TextInput(
                      controller: _keepDaysController,
                      hint: '30',
                    ),
                  ),
                ),
              ],
            ),
            Align(
              alignment: Alignment.centerLeft,
              child: _ActionButton(
                key: const ValueKey<String>('settings-save-backup-plan'),
                label: '保存备份计划',
                onTap: _saveBackupPlan,
              ),
            ),
            if (_backupError != null)
              _Notice(text: _backupError!, tone: _NoticeTone.error),
          ],
        ),
      ],
    );
  }

  Widget _buildDiagnosticsTab() {
    final paths = _dataPaths;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _Section(
          title: '数据路径',
          description: '数据库、缓存、日志与备份目录。',
          children: <Widget>[
            if (paths == null)
              const _Hint('正在读取数据路径…')
            else ...<Widget>[
              _PathRow(
                label: '数据目录',
                path: paths.dataDir,
                onCopy: () => _copyText(paths.dataDir, '数据目录路径'),
                onReveal: () => _revealPath(paths.dataDir),
              ),
              _PathRow(
                label: '数据库',
                path: paths.dbPath,
                onCopy: () => _copyText(paths.dbPath, '数据库路径'),
                onReveal: () => _revealPath(paths.dbPath),
              ),
              _PathRow(
                label: '缩略图缓存',
                path: paths.thumbCacheDir,
                onCopy: () => _copyText(paths.thumbCacheDir, '缓存路径'),
                onReveal: () => _revealPath(paths.thumbCacheDir),
              ),
              _PathRow(
                label: '日志',
                path: paths.logPath,
                onCopy: () => _copyText(paths.logPath, '日志路径'),
                onReveal: () => _revealPath(paths.logPath),
              ),
              _PathRow(
                label: '备份目录',
                path: paths.backupDir,
                onCopy: () => _copyText(paths.backupDir, '备份路径'),
                onReveal: () => _revealPath(paths.backupDir),
              ),
            ],
          ],
        ),
        const SizedBox(height: 18),
        _Section(
          title: '诊断报告',
          description: '报告已由 native 层脱敏，不包含密钥。',
          children: <Widget>[
            Align(
              alignment: Alignment.centerLeft,
              child: _ActionButton(
                key: const ValueKey<String>('settings-copy-diagnostics'),
                label: '生成并复制诊断报告',
                primary: true,
                onTap: _copyDiagnostics,
              ),
            ),
          ],
        ),
        const SizedBox(height: 18),
        _Section(
          title: '键盘快捷键',
          description: '与 Web 端保持一致的查看快捷键。',
          children: const <Widget>[
            _ShortcutLine(keys: 'Ctrl+,', action: '打开 / 关闭设置与图库管理'),
            _ShortcutLine(keys: 'Ctrl+K', action: '打开命令面板'),
            _ShortcutLine(keys: '/', action: '打开命令面板'),
            _ShortcutLine(keys: '[  ]', action: '收起 / 展开侧栏'),
            _ShortcutLine(keys: 'N', action: '单色预览'),
            _ShortcutLine(keys: 'M', action: '留白视图'),
            _ShortcutLine(keys: 'H', action: '沉浸模式（详情）'),
            _ShortcutLine(keys: 'P', action: '放映（详情）'),
            _ShortcutLine(keys: 'F', action: '全屏 / 收藏'),
            _ShortcutLine(keys: 'I', action: '信息面板'),
            _ShortcutLine(keys: '← →', action: '详情中切换图片'),
            _ShortcutLine(keys: 'Esc', action: '关闭面板 / 返回'),
            _ShortcutLine(keys: 'Home', action: '图片墙回到起点'),
            _ShortcutLine(keys: '+ − 0', action: '缩放 / 重置'),
          ],
        ),
      ],
    );
  }
}

class _TabButton extends StatelessWidget {
  const _TabButton({
    super.key,
    required this.icon,
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final IconData icon;
  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 2),
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(8),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
          decoration: BoxDecoration(
            color: selected ? const Color(0x17F7F4EE) : Colors.transparent,
            borderRadius: BorderRadius.circular(8),
          ),
          child: Row(
            children: <Widget>[
              Icon(icon, size: 16, color: selected ? _text : _muted),
              const SizedBox(width: 9),
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    color: selected ? _text : _muted,
                    fontSize: 11.5,
                    fontWeight: selected ? FontWeight.w600 : FontWeight.w400,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Section extends StatelessWidget {
  const _Section({
    required this.title,
    required this.children,
    this.description,
  });

  final String title;
  final String? description;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Text(
          title,
          style: const TextStyle(
            color: _text,
            fontSize: 13,
            fontWeight: FontWeight.w600,
          ),
        ),
        if (description != null) ...<Widget>[
          const SizedBox(height: 4),
          Text(
            description!,
            style: const TextStyle(color: _muted, fontSize: 10.5, height: 1.45),
          ),
        ],
        const SizedBox(height: 10),
        ...children,
      ],
    );
  }
}

class _Field extends StatelessWidget {
  const _Field({required this.label, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Text(
            label,
            style: const TextStyle(
              color: _muted,
              fontSize: 10,
              fontWeight: FontWeight.w600,
              letterSpacing: 0.5,
            ),
          ),
          const SizedBox(height: 5),
          child,
        ],
      ),
    );
  }
}

class _TextInput extends StatelessWidget {
  const _TextInput({
    required this.controller,
    this.hint,
    this.maxLines = 1,
    this.obscure = false,
  });

  final TextEditingController controller;
  final String? hint;
  final int maxLines;
  final bool obscure;

  @override
  Widget build(BuildContext context) {
    return TextFormField(
      controller: controller,
      maxLines: obscure ? 1 : maxLines,
      obscureText: obscure,
      style: const TextStyle(color: _text, fontSize: 11.5),
      cursorColor: _accent,
      decoration: _inputDecoration(hint),
    );
  }
}

InputDecoration _inputDecoration(String? hint) {
  return InputDecoration(
    isDense: true,
    hintText: hint,
    hintStyle: const TextStyle(color: Color(0x667F7F84), fontSize: 11),
    filled: true,
    fillColor: const Color(0xFF101010),
    contentPadding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
    enabledBorder: OutlineInputBorder(
      borderRadius: BorderRadius.circular(7),
      borderSide: const BorderSide(color: _border),
    ),
    focusedBorder: OutlineInputBorder(
      borderRadius: BorderRadius.circular(7),
      borderSide: const BorderSide(color: Color(0x668F8F92)),
    ),
    border: OutlineInputBorder(
      borderRadius: BorderRadius.circular(7),
      borderSide: const BorderSide(color: _border),
    ),
  );
}

enum _ActionTone { normal, primary, danger, muted }

class _ActionButton extends StatelessWidget {
  const _ActionButton({
    super.key,
    required this.label,
    required this.onTap,
    this.primary = false,
    this.tone = _ActionTone.normal,
  });

  final String label;
  final VoidCallback? onTap;
  final bool primary;
  final _ActionTone tone;

  @override
  Widget build(BuildContext context) {
    final disabled = onTap == null;
    final color = switch (tone) {
      _ActionTone.primary => const Color(0x2E8F8F92),
      _ActionTone.danger => const Color(0x26F46B7A),
      _ActionTone.muted => const Color(0x0AF7F4EE),
      _ActionTone.normal => primary
          ? const Color(0x2E8F8F92)
          : const Color(0x14F7F4EE),
    };
    final textColor = switch (tone) {
      _ActionTone.danger => const Color(0xFFF46B7A),
      _ActionTone.muted => _muted,
      _ => _text,
    };
    return Opacity(
      opacity: disabled ? 0.45 : 1,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(7),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
          decoration: BoxDecoration(
            color: color,
            borderRadius: BorderRadius.circular(7),
            border: Border.all(color: _border),
          ),
          child: Text(
            label,
            style: TextStyle(
              color: textColor,
              fontSize: 10.5,
              fontWeight: FontWeight.w600,
            ),
          ),
        ),
      ),
    );
  }
}

class _ChoiceChip extends StatelessWidget {
  const _ChoiceChip({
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
        padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 6),
        decoration: BoxDecoration(
          color: selected ? const Color(0x2E8F8F92) : const Color(0x0AF7F4EE),
          borderRadius: BorderRadius.circular(999),
          border: Border.all(
            color: selected ? const Color(0x668F8F92) : _border,
          ),
        ),
        child: Text(
          label,
          style: TextStyle(
            color: selected ? _text : _muted,
            fontSize: 10.5,
            fontWeight: selected ? FontWeight.w600 : FontWeight.w400,
          ),
        ),
      ),
    );
  }
}

class _Badge extends StatelessWidget {
  const _Badge({required this.label, this.tone = _BadgeTone.normal});

  final String label;
  final _BadgeTone tone;

  @override
  Widget build(BuildContext context) {
    final color = switch (tone) {
      _BadgeTone.ok => const Color(0x3362D6A3),
      _BadgeTone.muted => const Color(0x14F7F4EE),
      _BadgeTone.normal => const Color(0x1F8F8F92),
    };
    final textColor = switch (tone) {
      _BadgeTone.ok => const Color(0xFF62D6A3),
      _BadgeTone.muted => _muted,
      _BadgeTone.normal => _text,
    };
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
      decoration: BoxDecoration(
        color: color,
        borderRadius: BorderRadius.circular(999),
      ),
      child: Text(
        label,
        style: TextStyle(
          color: textColor,
          fontSize: 9,
          fontWeight: FontWeight.w600,
        ),
      ),
    );
  }
}

enum _BadgeTone { normal, ok, muted }

class _Hint extends StatelessWidget {
  const _Hint(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: Text(
        text,
        style: const TextStyle(color: _muted, fontSize: 10.5),
      ),
    );
  }
}

enum _NoticeTone { info, error }

class _Notice extends StatelessWidget {
  const _Notice({required this.text, required this.tone});

  final String text;
  final _NoticeTone tone;

  @override
  Widget build(BuildContext context) {
    final color = tone == _NoticeTone.error
        ? const Color(0x26F46B7A)
        : const Color(0x1F8F8F92);
    final iconColor = tone == _NoticeTone.error
        ? const Color(0xFFF46B7A)
        : _accent;
    return Container(
      margin: const EdgeInsets.only(top: 8),
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
      decoration: BoxDecoration(
        color: color,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: _border),
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Icon(
            tone == _NoticeTone.error
                ? Icons.error_outline_rounded
                : Icons.info_outline_rounded,
            size: 14,
            color: iconColor,
          ),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              text,
              style: const TextStyle(color: _text, fontSize: 10.5, height: 1.45),
            ),
          ),
        ],
      ),
    );
  }
}

class _IgnoreGroup extends StatelessWidget {
  const _IgnoreGroup({
    required this.title,
    required this.emptyLabel,
    required this.values,
    required this.onRestore,
  });

  final String title;
  final String emptyLabel;
  final List<String> values;
  final ValueChanged<String> onRestore;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Text(
            title,
            style: const TextStyle(
              color: _muted,
              fontSize: 10,
              fontWeight: FontWeight.w600,
              letterSpacing: 0.4,
            ),
          ),
          const SizedBox(height: 5),
          if (values.isEmpty)
            Text(
              emptyLabel,
              style: const TextStyle(color: Color(0x667F7F84), fontSize: 10),
            )
          else
            for (final value in values)
              _ValueRow(
                value: value,
                trailing: _ActionButton(
                  label: '恢复',
                  tone: _ActionTone.muted,
                  onTap: () => onRestore(value),
                ),
              ),
        ],
      ),
    );
  }
}

class _ValueRow extends StatelessWidget {
  const _ValueRow({required this.value, this.hint, this.trailing});

  final String value;
  final String? hint;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 5),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.center,
        children: <Widget>[
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Text(
                  value,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(color: _text, fontSize: 10.5),
                ),
                if (hint != null && hint!.isNotEmpty)
                  Text(
                    hint!,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      color: _muted,
                      fontSize: 9.5,
                    ),
                  ),
              ],
            ),
          ),
          if (trailing != null) ...<Widget>[
            const SizedBox(width: 8),
            trailing!,
          ],
        ],
      ),
    );
  }
}

class _PathRow extends StatelessWidget {
  const _PathRow({
    required this.label,
    required this.path,
    required this.onCopy,
    required this.onReveal,
  });

  final String label;
  final String path;
  final VoidCallback onCopy;
  final VoidCallback onReveal;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: Row(
        children: <Widget>[
          SizedBox(
            width: 76,
            child: Text(
              label,
              style: const TextStyle(color: _muted, fontSize: 10.5),
            ),
          ),
          Expanded(
            child: Text(
              path,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(color: _text, fontSize: 10.5),
            ),
          ),
          const SizedBox(width: 8),
          _IconAction(icon: Icons.copy_rounded, tooltip: '复制', onTap: onCopy),
          const SizedBox(width: 4),
          _IconAction(
            icon: Icons.open_in_new_rounded,
            tooltip: '打开',
            onTap: onReveal,
          ),
        ],
      ),
    );
  }
}

class _IconAction extends StatelessWidget {
  const _IconAction({
    super.key,
    required this.icon,
    required this.tooltip,
    required this.onTap,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(6),
        child: Container(
          padding: const EdgeInsets.all(5),
          decoration: BoxDecoration(
            color: const Color(0x0AF7F4EE),
            borderRadius: BorderRadius.circular(6),
          ),
          child: Icon(icon, size: 13, color: _muted),
        ),
      ),
    );
  }
}

class _PendingRestoreBanner extends StatelessWidget {
  const _PendingRestoreBanner({
    required this.hint,
    required this.onCancel,
  });

  final String hint;
  final VoidCallback onCancel;

  @override
  Widget build(BuildContext context) {
    return Container(
      margin: const EdgeInsets.only(top: 8),
      padding: const EdgeInsets.all(10),
      decoration: BoxDecoration(
        color: const Color(0x26F5C451),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: const Color(0x4DF5C451)),
      ),
      child: Row(
        children: <Widget>[
          const Icon(
            Icons.restore_rounded,
            size: 14,
            color: Color(0xFFF5C451),
          ),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              '待恢复：$hint',
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(color: _text, fontSize: 10.5),
            ),
          ),
          const SizedBox(width: 8),
          _ActionButton(
            label: '取消恢复',
            tone: _ActionTone.muted,
            onTap: onCancel,
          ),
        ],
      ),
    );
  }
}

class _ShortcutLine extends StatelessWidget {
  const _ShortcutLine({required this.keys, required this.action});

  final String keys;
  final String action;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: Row(
        children: <Widget>[
          Container(
            width: 96,
            padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 4),
            decoration: BoxDecoration(
              color: _surfaceHigh,
              borderRadius: BorderRadius.circular(5),
              border: Border.all(color: _border),
            ),
            child: Text(
              keys,
              style: const TextStyle(
                color: _text,
                fontSize: 9.5,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Text(
              action,
              style: const TextStyle(color: _muted, fontSize: 10.5),
            ),
          ),
        ],
      ),
    );
  }
}

String _shortPath(String path) {
  final parts = path.split(RegExp(r'[\\/]')).where((part) => part.isNotEmpty);
  return parts.isEmpty ? path : parts.last;
}

String _formatBytes(BigInt bytes) {
  final value = bytes.toDouble();
  if (value >= 1024 * 1024 * 1024) {
    return '${(value / (1024 * 1024 * 1024)).toStringAsFixed(2)} GB';
  }
  if (value >= 1024 * 1024) {
    return '${(value / (1024 * 1024)).toStringAsFixed(1)} MB';
  }
  if (value >= 1024) {
    return '${(value / 1024).toStringAsFixed(1)} KB';
  }
  return '$bytes B';
}

String _formatTimestamp(BigInt seconds) {
  try {
    final time = DateTime.fromMillisecondsSinceEpoch(
      seconds.toInt() * 1000,
    ).toLocal();
    String two(int value) => value.toString().padLeft(2, '0');
    return '${time.year}-${two(time.month)}-${two(time.day)} '
        '${two(time.hour)}:${two(time.minute)}';
  } catch (_) {
    return '$seconds';
  }
}
