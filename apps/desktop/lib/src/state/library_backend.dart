import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show Int64List, PlatformInt64;

import '../rust/api/actions.dart' as rust_actions;
import '../rust/api/backup.dart' as rust_backup;
import '../rust/api/collections.dart' as rust_collections;
import '../rust/api/dedup.dart' as rust_dedup;
import '../rust/api/library.dart' as rust_library;
import '../rust/api/saved_searches.dart' as rust_saved_searches;
import '../rust/api/settings.dart' as rust_settings;
import '../rust/api/sources.dart' as rust_sources;
import '../rust/api/tagging.dart' as rust_tagging;
import '../rust/api/tags.dart' as rust_tags;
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

  Future<List<CollectionDto>> listCollections();

  Future<CollectionDto> createCollection({required String name});

  Future<void> renameCollection({
    required PlatformInt64 id,
    required String name,
  });

  Future<void> deleteCollection({required PlatformInt64 id});

  Future<Int64List> getAssetCollections({required String path});

  Future<BigInt> addAssetsToCollection({
    required PlatformInt64 id,
    required List<String> paths,
  });

  Future<BigInt> removeAssetsFromCollection({
    required PlatformInt64 id,
    required List<String> paths,
  });

  Future<BigInt> exportCollectionPaths({
    required PlatformInt64 id,
    required String destPath,
  });

  Future<BigInt> batchSetFavorite({
    required List<String> paths,
    required bool favorite,
  });

  Future<BigInt> batchSetStar({required List<String> paths, required int star});

  Future<BigInt> batchAddTag({
    required List<String> paths,
    required String tag,
  });

  Future<BigInt> batchRemoveTag({
    required List<String> paths,
    required String tag,
  });

  Future<BigInt> exportAssets({
    required List<String> paths,
    required String format,
    required String destPath,
  });

  Future<String> repairAsset({required String path});

  Future<String> exportRepairedCopy({
    required String path,
    required String outputPath,
  });

  Future<bool> ffmpegAvailable();

  Future<DedupSummaryDto> getDedupSummary({required String kind});

  Future<List<DedupGroupDto>> listDedupGroups({
    required String kind,
    required String query,
    required String statusFilter,
    required String sort,
  });

  Future<void> setDedupKeeper({
    required String kind,
    required String groupKey,
    required String keeperPath,
  });

  Future<BigInt> preselectDedup({required String kind});

  Future<void> markDedupGroup({
    required String kind,
    required String groupKey,
    required String status,
  });

  Future<BigInt> trashDedupGroup({
    required String kind,
    required String groupKey,
  });

  Future<BigInt> trashPreselectedDedup({required String kind});

  Future<void> startSimilarScan();

  Future<SimilarThresholdPreviewDto> previewSimilarThreshold({
    required int threshold,
  });

  Future<void> setSimilarThreshold({required int threshold});

  Future<List<SimilarMatchDto>> findSimilar({
    required String anchorPath,
    required int threshold,
    required int limit,
  });

  Future<List<WallItemDto>> getItemsDetail({required List<String> paths});

  Future<TagQueueStatusDto> getTagQueueStatus();

  Future<void> pauseTagQueue();

  Future<void> resumeTagQueue();

  Future<void> cancelTagQueue();

  Future<BigInt> retagPaths({required List<String> paths});

  Future<BigInt> prioritizeTagJobs({required List<String> paths});

  Future<List<TagJobErrorDto>> getTagJobErrors({required int limit});

  Future<bool> getAllowCpuTagging();

  Future<void> setAllowCpuTagging({required bool allow});

  Future<TagThresholdsDto> getTagThresholds();

  Future<void> setCategoryThreshold({
    required String category,
    required double threshold,
  });

  Future<void> setTagThreshold({required String tag, double? threshold});

  Future<BigInt> recomputeTagThresholds({required List<String> paths});

  Future<List<TagReviewAssetDto>> getPendingTagReviews({required int limit});

  Future<void> reviewTagCandidate({
    required String path,
    required String tag,
    required String state,
  });

  Future<void> reviewAssetCandidates({
    required String path,
    required String state,
  });

  Future<IngestConfigDto> getIngestConfig();

  Future<void> setIngestConnection({required String endpoint, String? token});

  Future<void> clearIngestToken();

  Future<IngestSnapshotDto> fetchIngestSnapshot();

  Future<List<IngestReviewItemDto>> fetchIngestReviews();

  Future<void> setIngestQueue({required bool enabled});

  Future<BigInt> requeueIngestReviews({required List<String> ids});

  Future<LocalTaggerHealthDto> probeLocalTagger();

  Future<bool> startTaggerSupervisor();

  Future<void> stopTaggerSupervisor();

  Future<ImportLabStatusDto> getImportLabStatus();

  Future<List<WallItemDto>> getRecentImports({required int limit});

  Future<List<TagVocabularyItemDto>> listTagVocabulary();

  Future<void> setTagBlocked({required String name, required bool blocked});

  Future<BigInt> renameTag({required String oldName, required String newName});

  Future<BigInt> mergeTags({required String source, required String target});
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
  Future<bool> addIgnoredGlob({
    required String root,
    required String pattern,
  }) => rust_settings.addIgnoredGlob(root: root, pattern: pattern);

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

  @override
  Future<List<CollectionDto>> listCollections() =>
      rust_collections.listCollections();

  @override
  Future<CollectionDto> createCollection({required String name}) =>
      rust_collections.createCollection(name: name);

  @override
  Future<void> renameCollection({
    required PlatformInt64 id,
    required String name,
  }) => rust_collections.renameCollection(id: id, name: name);

  @override
  Future<void> deleteCollection({required PlatformInt64 id}) =>
      rust_collections.deleteCollection(id: id);

  @override
  Future<Int64List> getAssetCollections({required String path}) =>
      rust_collections.getAssetCollections(path: path);

  @override
  Future<BigInt> addAssetsToCollection({
    required PlatformInt64 id,
    required List<String> paths,
  }) => rust_collections.addAssetsToCollection(id: id, paths: paths);

  @override
  Future<BigInt> removeAssetsFromCollection({
    required PlatformInt64 id,
    required List<String> paths,
  }) => rust_collections.removeAssetsFromCollection(id: id, paths: paths);

  @override
  Future<BigInt> exportCollectionPaths({
    required PlatformInt64 id,
    required String destPath,
  }) => rust_collections.exportCollectionPaths(id: id, destPath: destPath);

  @override
  Future<BigInt> batchSetFavorite({
    required List<String> paths,
    required bool favorite,
  }) => rust_actions.batchSetFavorite(paths: paths, favorite: favorite);

  @override
  Future<BigInt> batchSetStar({
    required List<String> paths,
    required int star,
  }) => rust_actions.batchSetStar(paths: paths, star: star);

  @override
  Future<BigInt> batchAddTag({
    required List<String> paths,
    required String tag,
  }) => rust_actions.batchAddTag(paths: paths, tag: tag);

  @override
  Future<BigInt> batchRemoveTag({
    required List<String> paths,
    required String tag,
  }) => rust_actions.batchRemoveTag(paths: paths, tag: tag);

  @override
  Future<BigInt> exportAssets({
    required List<String> paths,
    required String format,
    required String destPath,
  }) => rust_actions.exportAssets(
    paths: paths,
    format: format,
    destPath: destPath,
  );

  @override
  Future<String> repairAsset({required String path}) =>
      rust_actions.repairAsset(path: path);

  @override
  Future<String> exportRepairedCopy({
    required String path,
    required String outputPath,
  }) => rust_actions.exportRepairedCopy(path: path, outputPath: outputPath);

  @override
  Future<bool> ffmpegAvailable() => rust_actions.ffmpegAvailable();

  @override
  Future<DedupSummaryDto> getDedupSummary({required String kind}) =>
      rust_dedup.getDedupSummary(kind: kind);

  @override
  Future<List<DedupGroupDto>> listDedupGroups({
    required String kind,
    required String query,
    required String statusFilter,
    required String sort,
  }) => rust_dedup.listDedupGroups(
    kind: kind,
    query: query,
    statusFilter: statusFilter,
    sort: sort,
  );

  @override
  Future<void> setDedupKeeper({
    required String kind,
    required String groupKey,
    required String keeperPath,
  }) => rust_dedup.setDedupKeeper(
    kind: kind,
    groupKey: groupKey,
    keeperPath: keeperPath,
  );

  @override
  Future<BigInt> preselectDedup({required String kind}) =>
      rust_dedup.preselectDedup(kind: kind);

  @override
  Future<void> markDedupGroup({
    required String kind,
    required String groupKey,
    required String status,
  }) =>
      rust_dedup.markDedupGroup(kind: kind, groupKey: groupKey, status: status);

  @override
  Future<BigInt> trashDedupGroup({
    required String kind,
    required String groupKey,
  }) => rust_dedup.trashDedupGroup(kind: kind, groupKey: groupKey);

  @override
  Future<BigInt> trashPreselectedDedup({required String kind}) =>
      rust_dedup.trashPreselectedDedup(kind: kind);

  @override
  Future<void> startSimilarScan() => rust_dedup.startSimilarScan();

  @override
  Future<SimilarThresholdPreviewDto> previewSimilarThreshold({
    required int threshold,
  }) => rust_dedup.previewSimilarThreshold(threshold: threshold);

  @override
  Future<void> setSimilarThreshold({required int threshold}) =>
      rust_dedup.setSimilarThreshold(threshold: threshold);

  @override
  Future<List<SimilarMatchDto>> findSimilar({
    required String anchorPath,
    required int threshold,
    required int limit,
  }) => rust_dedup.findSimilar(
    anchorPath: anchorPath,
    threshold: threshold,
    limit: limit,
  );

  @override
  Future<List<WallItemDto>> getItemsDetail({required List<String> paths}) =>
      rust_dedup.getItemsDetail(paths: paths);

  @override
  Future<TagQueueStatusDto> getTagQueueStatus() =>
      rust_tagging.getTagQueueStatus();

  @override
  Future<void> pauseTagQueue() => rust_tagging.pauseTagQueue();

  @override
  Future<void> resumeTagQueue() => rust_tagging.resumeTagQueue();

  @override
  Future<void> cancelTagQueue() => rust_tagging.cancelTagQueue();

  @override
  Future<BigInt> retagPaths({required List<String> paths}) =>
      rust_tagging.retagPaths(paths: paths);

  @override
  Future<BigInt> prioritizeTagJobs({required List<String> paths}) =>
      rust_tagging.prioritizeTagJobs(paths: paths);

  @override
  Future<List<TagJobErrorDto>> getTagJobErrors({required int limit}) =>
      rust_tagging.getTagJobErrors(limit: limit);

  @override
  Future<bool> getAllowCpuTagging() => rust_tagging.getAllowCpuTagging();

  @override
  Future<void> setAllowCpuTagging({required bool allow}) =>
      rust_tagging.setAllowCpuTagging(allow: allow);

  @override
  Future<TagThresholdsDto> getTagThresholds() =>
      rust_tagging.getTagThresholds();

  @override
  Future<void> setCategoryThreshold({
    required String category,
    required double threshold,
  }) => rust_tagging.setCategoryThreshold(
    category: category,
    threshold: threshold,
  );

  @override
  Future<void> setTagThreshold({required String tag, double? threshold}) =>
      rust_tagging.setTagThreshold(tag: tag, threshold: threshold);

  @override
  Future<BigInt> recomputeTagThresholds({required List<String> paths}) =>
      rust_tagging.recomputeTagThresholds(paths: paths);

  @override
  Future<List<TagReviewAssetDto>> getPendingTagReviews({required int limit}) =>
      rust_tagging.getPendingTagReviews(limit: limit);

  @override
  Future<void> reviewTagCandidate({
    required String path,
    required String tag,
    required String state,
  }) => rust_tagging.reviewTagCandidate(path: path, tag: tag, state: state);

  @override
  Future<void> reviewAssetCandidates({
    required String path,
    required String state,
  }) => rust_tagging.reviewAssetCandidates(path: path, state: state);

  @override
  Future<IngestConfigDto> getIngestConfig() => rust_tagging.getIngestConfig();

  @override
  Future<void> setIngestConnection({required String endpoint, String? token}) =>
      rust_tagging.setIngestConnection(endpoint: endpoint, token: token);

  @override
  Future<void> clearIngestToken() => rust_tagging.clearIngestToken();

  @override
  Future<IngestSnapshotDto> fetchIngestSnapshot() =>
      rust_tagging.fetchIngestSnapshot();

  @override
  Future<List<IngestReviewItemDto>> fetchIngestReviews() =>
      rust_tagging.fetchIngestReviews();

  @override
  Future<void> setIngestQueue({required bool enabled}) =>
      rust_tagging.setIngestQueue(enabled: enabled);

  @override
  Future<BigInt> requeueIngestReviews({required List<String> ids}) =>
      rust_tagging.requeueIngestReviews(ids: ids);

  @override
  Future<LocalTaggerHealthDto> probeLocalTagger() =>
      rust_library.probeLocalTagger();

  @override
  Future<bool> startTaggerSupervisor() => rust_library.startTaggerSupervisor();

  @override
  Future<void> stopTaggerSupervisor() => rust_library.stopTaggerSupervisor();

  @override
  Future<ImportLabStatusDto> getImportLabStatus() =>
      rust_library.getImportLabStatus();

  @override
  Future<List<WallItemDto>> getRecentImports({required int limit}) =>
      rust_library.getRecentImports(limit: limit);

  @override
  Future<List<TagVocabularyItemDto>> listTagVocabulary() =>
      rust_tags.listTagVocabulary();

  @override
  Future<void> setTagBlocked({required String name, required bool blocked}) =>
      rust_tags.setTagBlocked(name: name, blocked: blocked);

  @override
  Future<BigInt> renameTag({
    required String oldName,
    required String newName,
  }) => rust_tags.renameTag(oldName: oldName, newName: newName);

  @override
  Future<BigInt> mergeTags({required String source, required String target}) =>
      rust_tags.mergeTags(source: source, target: target);
}
