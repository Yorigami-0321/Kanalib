import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show Int64List, PlatformInt64;

import '../rust/api/actions.dart' as rust_actions;
import '../rust/api/backup.dart' as rust_backup;
import '../rust/api/library.dart' as rust_library;
import '../rust/api/saved_searches.dart' as rust_saved_searches;
import '../rust/api/settings.dart' as rust_settings;
import '../rust/api/sources.dart' as rust_sources;
import '../rust/api/types.dart';

/// Thin seam over the generated flutter_rust_bridge API.
///
/// Keeping every call behind this interface lets [AppController] run in plain
/// `flutter test` with an in-memory backend and no native library loaded.
abstract class LibraryBackend {
  Future<LibrarySummaryDto> initLibrary({String? folder, String? rulesFile});

  Future<LibrarySummaryDto> getLibrarySummary();

  Future<WallPageDto> queryWall({required WallQueryDto query});

  Future<WallItemDto?> getItemDetail({required String path});

  Future<ScanStatusDto> getScanStatus();

  Future<LibrarySummaryDto> reloadRules({String? rulesFile});

  Future<void> shutdownLibrary();

  Future<ActionResultDto> addLibraryRoots({required List<String> paths});

  Future<ActionResultDto> removeLibraryRoot({required String root});

  Future<void> triggerScan();

  Future<ActionResultDto> setFavorite({
    required List<String> paths,
    required bool favorite,
  });

  Future<ActionResultDto> setStar({
    required List<String> paths,
    required int star,
  });

  Future<ActionResultDto> addTag({
    required List<String> paths,
    required String tag,
  });

  Future<ActionResultDto> removeTag({
    required List<String> paths,
    required String tag,
  });

  Future<ActionResultDto> undoLast();

  Future<ActionResultDto> removeFromLibrary({required List<String> paths});

  Future<ActionResultDto> moveToTrash({required List<String> paths});

  Future<void> openExternally({required String path});

  Future<void> revealInExplorer({required String path});

  Future<String?> getSetting({required String key});

  Future<void> setSetting({required String key, required String value});

  Future<StatusBarSnapshotDto> getStatusBarSnapshot();

  Future<void> stopScan();

  Future<ActionResultDto> retryFailed();

  Future<List<SourceInfoDto>> listSources();

  Future<void> rescanRoot({required String root});

  Future<void> setSourceAlias({required String root, required String alias});

  Future<SourceInfoDto> addImmichSource({
    required String name,
    required String baseUrl,
  });

  Future<SourceInfoDto> addWebdavSource({
    required String name,
    required String baseUrl,
  });

  Future<void> removeRemoteSource({required PlatformInt64 id});

  Future<void> setSourceApiKey({
    required PlatformInt64 id,
    required String apiKey,
  });

  Future<void> clearSourceApiKey({required PlatformInt64 id});

  Future<SourceStatusDto> testRemoteSource({required PlatformInt64 id});

  Future<SourceSyncReportDto> syncRemoteSource({required PlatformInt64 id});

  Future<ScanFilterDto> getScanFilter({required String root});

  Future<ScanFilterPreviewDto> previewScanFilter({
    required String root,
    required ScanFilterDto filter,
  });

  Future<ScanFilterApplyDto> applyScanFilter({
    required String root,
    required ScanFilterDto filter,
    required bool removeExcluded,
  });

  Future<IgnoreRulesDto> getIgnoreRules();

  Future<bool> addIgnoredGlob({required String root, required String pattern});

  Future<int> restoreIgnoredPaths({required List<String> paths});

  Future<int> restoreIgnoredHashes({required List<String> hashes});

  Future<bool> restoreIgnoredGlob({
    required String root,
    required String pattern,
  });

  Future<CacheStatsDto> getCacheStats();

  Future<CacheCleanupDto> cleanupOrphanThumbs();

  Future<List<ProtectedPathDto>> listProtectedPaths();

  Future<ProtectedPreviewDto> previewProtectedEntry({required String entry});

  Future<ProtectedPreviewDto> addProtectedEntry({required String entry});

  Future<void> removeProtectedPath({required String path});

  Future<ActionResultDto> removeFromLibraryWithHash({
    required List<String> paths,
  });

  Future<BackupPlanDto> getBackupPlan();

  Future<void> setBackupPlan({required BackupPlanDto plan});

  Future<BackupStatusDto> getBackupStatus();

  Future<BackupReportDto> backupNow();

  Future<RestoreReportDto> restoreBackup({required String candidate});

  Future<bool> cancelPendingRestore();

  Future<DataPathsDto> getDataPaths();

  Future<String> getDiagnosticsReport();

  Future<void> openRecycleBin();

  Future<List<SavedSearchDto>> listSavedSearches();

  Future<SavedSearchDto> saveSavedSearch({
    required String name,
    required String filterKind,
    String? filterValue,
    required String query,
    SavedSearchViewDto? view,
  });

  Future<SavedSearchDto> updateSavedSearch({
    required PlatformInt64 id,
    required String filterKind,
    String? filterValue,
    required String query,
    SavedSearchViewDto? view,
  });

  Future<SavedSearchDto> renameSavedSearch({
    required PlatformInt64 id,
    required String name,
  });

  Future<SavedSearchDto> setSavedSearchPinned({
    required PlatformInt64 id,
    required bool pinned,
  });

  Future<void> reorderSavedSearches({required Int64List orderedIds});

  Future<void> deleteSavedSearch({required PlatformInt64 id});
}

/// Production backend: direct delegation to the generated Rust bindings.
class FrbLibraryBackend implements LibraryBackend {
  const FrbLibraryBackend();

  @override
  Future<LibrarySummaryDto> initLibrary({String? folder, String? rulesFile}) =>
      rust_library.initLibrary(folder: folder, rulesFile: rulesFile);

  @override
  Future<LibrarySummaryDto> getLibrarySummary() =>
      rust_library.getLibrarySummary();

  @override
  Future<WallPageDto> queryWall({required WallQueryDto query}) =>
      rust_library.queryWall(query: query);

  @override
  Future<WallItemDto?> getItemDetail({required String path}) =>
      rust_library.getItemDetail(path: path);

  @override
  Future<ScanStatusDto> getScanStatus() => rust_library.getScanStatus();

  @override
  Future<LibrarySummaryDto> reloadRules({String? rulesFile}) =>
      rust_library.reloadRules(rulesFile: rulesFile);

  @override
  Future<void> shutdownLibrary() => rust_library.shutdownLibrary();

  @override
  Future<ActionResultDto> addLibraryRoots({required List<String> paths}) =>
      rust_actions.addLibraryRoots(paths: paths);

  @override
  Future<ActionResultDto> removeLibraryRoot({required String root}) =>
      rust_actions.removeLibraryRoot(root: root);

  @override
  Future<void> triggerScan() => rust_actions.triggerScan();

  @override
  Future<ActionResultDto> setFavorite({
    required List<String> paths,
    required bool favorite,
  }) => rust_actions.setFavorite(paths: paths, favorite: favorite);

  @override
  Future<ActionResultDto> setStar({
    required List<String> paths,
    required int star,
  }) => rust_actions.setStar(paths: paths, star: star);

  @override
  Future<ActionResultDto> addTag({
    required List<String> paths,
    required String tag,
  }) => rust_actions.addTag(paths: paths, tag: tag);

  @override
  Future<ActionResultDto> removeTag({
    required List<String> paths,
    required String tag,
  }) => rust_actions.removeTag(paths: paths, tag: tag);

  @override
  Future<ActionResultDto> undoLast() => rust_actions.undoLast();

  @override
  Future<ActionResultDto> removeFromLibrary({required List<String> paths}) =>
      rust_actions.removeFromLibrary(paths: paths);

  @override
  Future<ActionResultDto> moveToTrash({required List<String> paths}) =>
      rust_actions.moveToTrash(paths: paths);

  @override
  Future<void> openExternally({required String path}) =>
      rust_actions.openExternally(path: path);

  @override
  Future<void> revealInExplorer({required String path}) =>
      rust_actions.revealInExplorer(path: path);

  @override
  Future<String?> getSetting({required String key}) =>
      rust_actions.getSetting(key: key);

  @override
  Future<void> setSetting({required String key, required String value}) =>
      rust_actions.setSetting(key: key, value: value);

  @override
  Future<StatusBarSnapshotDto> getStatusBarSnapshot() =>
      rust_library.getStatusBarSnapshot();

  @override
  Future<void> stopScan() => rust_actions.stopScan();

  @override
  Future<ActionResultDto> retryFailed() => rust_actions.retryFailed();

  @override
  Future<List<SourceInfoDto>> listSources() => rust_sources.listSources();

  @override
  Future<void> rescanRoot({required String root}) =>
      rust_sources.rescanRoot(root: root);

  @override
  Future<void> setSourceAlias({required String root, required String alias}) =>
      rust_sources.setSourceAlias(root: root, alias: alias);

  @override
  Future<SourceInfoDto> addImmichSource({
    required String name,
    required String baseUrl,
  }) => rust_sources.addImmichSource(name: name, baseUrl: baseUrl);

  @override
  Future<SourceInfoDto> addWebdavSource({
    required String name,
    required String baseUrl,
  }) => rust_sources.addWebdavSource(name: name, baseUrl: baseUrl);

  @override
  Future<void> removeRemoteSource({required PlatformInt64 id}) =>
      rust_sources.removeRemoteSource(id: id);

  @override
  Future<void> setSourceApiKey({
    required PlatformInt64 id,
    required String apiKey,
  }) => rust_sources.setSourceApiKey(id: id, apiKey: apiKey);

  @override
  Future<void> clearSourceApiKey({required PlatformInt64 id}) =>
      rust_sources.clearSourceApiKey(id: id);

  @override
  Future<SourceStatusDto> testRemoteSource({required PlatformInt64 id}) =>
      rust_sources.testRemoteSource(id: id);

  @override
  Future<SourceSyncReportDto> syncRemoteSource({required PlatformInt64 id}) =>
      rust_sources.syncRemoteSource(id: id);

  @override
  Future<ScanFilterDto> getScanFilter({required String root}) =>
      rust_settings.getScanFilter(root: root);

  @override
  Future<ScanFilterPreviewDto> previewScanFilter({
    required String root,
    required ScanFilterDto filter,
  }) => rust_settings.previewScanFilter(root: root, filter: filter);

  @override
  Future<ScanFilterApplyDto> applyScanFilter({
    required String root,
    required ScanFilterDto filter,
    required bool removeExcluded,
  }) => rust_settings.applyScanFilter(
    root: root,
    filter: filter,
    removeExcluded: removeExcluded,
  );

  @override
  Future<IgnoreRulesDto> getIgnoreRules() => rust_settings.getIgnoreRules();

  @override
  Future<bool> addIgnoredGlob({required String root, required String pattern}) =>
      rust_settings.addIgnoredGlob(root: root, pattern: pattern);

  @override
  Future<int> restoreIgnoredPaths({required List<String> paths}) =>
      rust_settings.restoreIgnoredPaths(paths: paths);

  @override
  Future<int> restoreIgnoredHashes({required List<String> hashes}) =>
      rust_settings.restoreIgnoredHashes(hashes: hashes);

  @override
  Future<bool> restoreIgnoredGlob({
    required String root,
    required String pattern,
  }) => rust_settings.restoreIgnoredGlob(root: root, pattern: pattern);

  @override
  Future<CacheStatsDto> getCacheStats() => rust_settings.getCacheStats();

  @override
  Future<CacheCleanupDto> cleanupOrphanThumbs() =>
      rust_settings.cleanupOrphanThumbs();

  @override
  Future<List<ProtectedPathDto>> listProtectedPaths() =>
      rust_settings.listProtectedPaths();

  @override
  Future<ProtectedPreviewDto> previewProtectedEntry({required String entry}) =>
      rust_settings.previewProtectedEntry(entry: entry);

  @override
  Future<ProtectedPreviewDto> addProtectedEntry({required String entry}) =>
      rust_settings.addProtectedEntry(entry: entry);

  @override
  Future<void> removeProtectedPath({required String path}) =>
      rust_settings.removeProtectedPath(path: path);

  @override
  Future<ActionResultDto> removeFromLibraryWithHash({
    required List<String> paths,
  }) => rust_settings.removeFromLibraryWithHash(paths: paths);

  @override
  Future<BackupPlanDto> getBackupPlan() => rust_backup.getBackupPlan();

  @override
  Future<void> setBackupPlan({required BackupPlanDto plan}) =>
      rust_backup.setBackupPlan(plan: plan);

  @override
  Future<BackupStatusDto> getBackupStatus() => rust_backup.getBackupStatus();

  @override
  Future<BackupReportDto> backupNow() => rust_backup.backupNow();

  @override
  Future<RestoreReportDto> restoreBackup({required String candidate}) =>
      rust_backup.restoreBackup(candidate: candidate);

  @override
  Future<bool> cancelPendingRestore() => rust_backup.cancelPendingRestore();

  @override
  Future<DataPathsDto> getDataPaths() => rust_backup.getDataPaths();

  @override
  Future<String> getDiagnosticsReport() => rust_backup.getDiagnosticsReport();

  @override
  Future<void> openRecycleBin() => rust_backup.openRecycleBin();

  @override
  Future<List<SavedSearchDto>> listSavedSearches() =>
      rust_saved_searches.listSavedSearches();

  @override
  Future<SavedSearchDto> saveSavedSearch({
    required String name,
    required String filterKind,
    String? filterValue,
    required String query,
    SavedSearchViewDto? view,
  }) => rust_saved_searches.saveSavedSearch(
    name: name,
    filterKind: filterKind,
    filterValue: filterValue,
    query: query,
    view: view,
  );

  @override
  Future<SavedSearchDto> updateSavedSearch({
    required PlatformInt64 id,
    required String filterKind,
    String? filterValue,
    required String query,
    SavedSearchViewDto? view,
  }) => rust_saved_searches.updateSavedSearch(
    id: id,
    filterKind: filterKind,
    filterValue: filterValue,
    query: query,
    view: view,
  );

  @override
  Future<SavedSearchDto> renameSavedSearch({
    required PlatformInt64 id,
    required String name,
  }) => rust_saved_searches.renameSavedSearch(id: id, name: name);

  @override
  Future<SavedSearchDto> setSavedSearchPinned({
    required PlatformInt64 id,
    required bool pinned,
  }) => rust_saved_searches.setSavedSearchPinned(id: id, pinned: pinned);

  @override
  Future<void> reorderSavedSearches({required Int64List orderedIds}) =>
      rust_saved_searches.reorderSavedSearches(orderedIds: orderedIds);

  @override
  Future<void> deleteSavedSearch({required PlatformInt64 id}) =>
      rust_saved_searches.deleteSavedSearch(id: id);
}
