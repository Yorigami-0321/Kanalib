//! 扫描排除规则、持久忽略列表、保护路径与缓存维护。

use std::path::{Path, PathBuf};

use anyhow::Result;
use kanalib_core::dedup::{ProtectedPreview, is_glob_pattern};
use kanalib_core::model::{ExcludedAssetAction, ScanFilterConfig};
use kanalib_core::scan_filter::{IgnoreRules, ScanFilterPreview};
use kanalib_core::state::CacheStats;

use super::library::{action_result, runtime};
use super::types::{
    ActionResultDto, CacheCleanupDto, CacheStatsDto, IgnoreGlobDto, IgnoreRulesDto,
    ProtectedPathDto, ProtectedPreviewDto, ScanFilterApplyDto, ScanFilterDto, ScanFilterPreviewDto,
};

fn config_from_dto(filter: &ScanFilterDto) -> ScanFilterConfig {
    ScanFilterConfig {
        exclude_globs: filter.exclude_globs.clone(),
        include_hidden: filter.include_hidden,
        min_bytes: filter.min_bytes,
        max_bytes: filter.max_bytes,
    }
}

fn config_to_dto(config: &ScanFilterConfig) -> ScanFilterDto {
    ScanFilterDto {
        exclude_globs: config.exclude_globs.clone(),
        include_hidden: config.include_hidden,
        min_bytes: config.min_bytes,
        max_bytes: config.max_bytes,
    }
}

fn preview_to_dto(preview: &ScanFilterPreview) -> ScanFilterPreviewDto {
    ScanFilterPreviewDto {
        matched: u32::try_from(preview.matched).unwrap_or(u32::MAX),
        excluded: u32::try_from(preview.excluded).unwrap_or(u32::MAX),
        sample_excluded: preview
            .sample_excluded
            .iter()
            .map(|path| path.to_string_lossy().to_string())
            .collect(),
    }
}

fn protected_preview_to_dto(preview: ProtectedPreview) -> ProtectedPreviewDto {
    ProtectedPreviewDto {
        matched: u32::try_from(preview.matched).unwrap_or(u32::MAX),
        total: u32::try_from(preview.total).unwrap_or(u32::MAX),
    }
}

fn ignore_rules_to_dto(rules: &IgnoreRules) -> IgnoreRulesDto {
    IgnoreRulesDto {
        paths: rules.paths.clone(),
        sha1: rules.sha1.clone(),
        globs: rules
            .globs
            .iter()
            .map(|(root, patterns)| IgnoreGlobDto {
                root: root.clone(),
                patterns: patterns.clone(),
            })
            .collect(),
    }
}

fn cache_stats_to_dto(stats: &CacheStats) -> CacheStatsDto {
    CacheStatsDto {
        files: u32::try_from(stats.files).unwrap_or(u32::MAX),
        bytes: stats.bytes,
        orphan_files: u32::try_from(stats.orphan_files).unwrap_or(u32::MAX),
        orphan_bytes: stats.orphan_bytes,
    }
}

pub fn get_scan_filter(root: String) -> Result<ScanFilterDto> {
    let rt = runtime()?;
    Ok(config_to_dto(&rt.state.scan_filter(Path::new(&root))))
}

pub fn preview_scan_filter(root: String, filter: ScanFilterDto) -> Result<ScanFilterPreviewDto> {
    let rt = runtime()?;
    let preview = rt
        .state
        .preview_scan_filter(Path::new(&root), &config_from_dto(&filter))?;
    Ok(preview_to_dto(&preview))
}

pub fn apply_scan_filter(
    root: String,
    filter: ScanFilterDto,
    remove_excluded: bool,
) -> Result<ScanFilterApplyDto> {
    let rt = runtime()?;
    let action = if remove_excluded {
        ExcludedAssetAction::RemoveFromLibrary
    } else {
        ExcludedAssetAction::Keep
    };
    let applied = rt
        .state
        .apply_scan_filter(Path::new(&root), config_from_dto(&filter), action)?;
    rt.bump_revision();
    Ok(ScanFilterApplyDto {
        root: applied.impact.root.to_string_lossy().to_string(),
        indexed: u32::try_from(applied.impact.indexed).unwrap_or(u32::MAX),
        kept: u32::try_from(applied.impact.kept).unwrap_or(u32::MAX),
        excluded: u32::try_from(applied.impact.excluded.len()).unwrap_or(u32::MAX),
        removed: u32::try_from(applied.removed).unwrap_or(u32::MAX),
        sample_excluded: applied
            .impact
            .excluded
            .iter()
            .take(20)
            .map(|path| path.to_string_lossy().to_string())
            .collect(),
    })
}

pub fn get_ignore_rules() -> Result<IgnoreRulesDto> {
    let rt = runtime()?;
    Ok(ignore_rules_to_dto(&rt.state.ignore_rules()))
}

pub fn remove_from_library_with_hash(paths: Vec<String>) -> Result<ActionResultDto> {
    let rt = runtime()?;
    let paths = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let affected = rt.state.remove_from_library_with_hash(&paths)?;
    rt.bump_revision();
    action_result(&rt, affected)
}

pub fn add_ignored_glob(root: String, pattern: String) -> Result<bool> {
    let rt = runtime()?;
    let added = rt.state.add_ignored_glob(Path::new(&root), &pattern)?;
    if added {
        rt.bump_revision();
    }
    Ok(added)
}

pub fn restore_ignored_paths(paths: Vec<String>) -> Result<u32> {
    let rt = runtime()?;
    let paths = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let restored = rt.state.restore_ignored_paths(&paths)?;
    if restored > 0 {
        rt.bump_revision();
    }
    Ok(u32::try_from(restored).unwrap_or(u32::MAX))
}

pub fn restore_ignored_hashes(hashes: Vec<String>) -> Result<u32> {
    let rt = runtime()?;
    let restored = rt.state.restore_ignored_hashes(&hashes)?;
    if restored > 0 {
        rt.bump_revision();
    }
    Ok(u32::try_from(restored).unwrap_or(u32::MAX))
}

pub fn restore_ignored_glob(root: String, pattern: String) -> Result<bool> {
    let rt = runtime()?;
    let restored = rt.state.restore_ignored_glob(Path::new(&root), &pattern)?;
    if restored {
        rt.bump_revision();
    }
    Ok(restored)
}

pub fn get_cache_stats() -> Result<CacheStatsDto> {
    let rt = runtime()?;
    Ok(cache_stats_to_dto(&rt.state.cache_stats()?))
}

pub fn cleanup_orphan_thumbs() -> Result<CacheCleanupDto> {
    let rt = runtime()?;
    let (removed, bytes) = rt.state.cleanup_orphan_thumbs()?;
    Ok(CacheCleanupDto {
        removed: u32::try_from(removed).unwrap_or(u32::MAX),
        bytes,
    })
}

pub fn list_protected_paths() -> Result<Vec<ProtectedPathDto>> {
    let rt = runtime()?;
    let paths = {
        let shared = rt
            .state
            .shared
            .lock()
            .map_err(|_| anyhow::anyhow!("library state lock poisoned"))?;
        shared.dedup.protected_paths.clone()
    };
    Ok(paths
        .into_iter()
        .map(|path| {
            let text = path.to_string_lossy().to_string();
            let is_glob = is_glob_pattern(&text);
            ProtectedPathDto {
                exists: !is_glob && path.is_dir(),
                path: text,
                is_glob,
            }
        })
        .collect())
}

pub fn preview_protected_entry(entry: String) -> Result<ProtectedPreviewDto> {
    let rt = runtime()?;
    let preview = rt.state.preview_protected_entry(&entry)?;
    Ok(protected_preview_to_dto(preview))
}

pub fn add_protected_entry(entry: String) -> Result<ProtectedPreviewDto> {
    let rt = runtime()?;
    let preview = rt.state.add_protected_entry(&entry)?;
    rt.bump_revision();
    Ok(protected_preview_to_dto(preview))
}

pub fn remove_protected_path(path: String) -> Result<()> {
    let rt = runtime()?;
    rt.state.remove_protected_path(Path::new(&path))?;
    rt.bump_revision();
    Ok(())
}
