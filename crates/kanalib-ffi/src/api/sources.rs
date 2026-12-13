//! 本地与远端来源（Immich / WebDAV）管理。
//!
//! 安全约束：任何返回给 Dart 的 DTO 都不包含 API key 或密码，只暴露
//! `has_api_key`。网络调用前已经释放 `RUNTIME` 锁，仅在调用点短暂取用。

use std::path::{Path, PathBuf};

use anyhow::Result;
use kanalib_core::sources::{SourceInfo, SourceStatus, SourceSyncReport};
use kanalib_core::state::AppState;

use super::library::runtime;
use super::types::{SourceInfoDto, SourceStatusDto, SourceSyncReportDto};

fn has_api_key(state: &AppState, info: &SourceInfo) -> bool {
    info.id
        .filter(|_| info.kind.is_remote())
        .is_some_and(|id| state.has_source_api_key(id).unwrap_or(false))
}

fn source_to_dto(state: &AppState, info: &SourceInfo, alias: Option<String>) -> SourceInfoDto {
    SourceInfoDto {
        id: info.id,
        kind: info.kind.as_str().to_string(),
        name: info.name.clone(),
        alias,
        locator: info.locator.clone(),
        read_only: info.read_only || info.kind.is_read_only(),
        has_api_key: has_api_key(state, info),
        last_sync_at: info.last_sync_at,
        sync_cursor: info.sync_cursor.clone(),
    }
}

fn status_to_dto(status: SourceStatus) -> SourceStatusDto {
    SourceStatusDto {
        kind: status.kind.as_str().to_string(),
        locator: status.locator,
        online: status.online,
        asset_count: u32::try_from(status.asset_count).unwrap_or(u32::MAX),
        last_sync_at: status.last_sync_at,
        last_error: status.last_error.map(|error| error.to_string()),
    }
}

fn report_to_dto(report: SourceSyncReport) -> SourceSyncReportDto {
    SourceSyncReportDto {
        source_id: report.source_id,
        discovered: u32::try_from(report.discovered).unwrap_or(u32::MAX),
        imported: u32::try_from(report.imported).unwrap_or(u32::MAX),
        updated: u32::try_from(report.updated).unwrap_or(u32::MAX),
        skipped: u32::try_from(report.skipped).unwrap_or(u32::MAX),
        failed: u32::try_from(report.failed).unwrap_or(u32::MAX),
        thumbnails_downloaded: u32::try_from(report.thumbnails_downloaded).unwrap_or(u32::MAX),
        thumbnails_reused: u32::try_from(report.thumbnails_reused).unwrap_or(u32::MAX),
        cursor: report.cursor,
        last_sync_at: report.last_sync_at,
        cancelled: report.cancelled,
        warnings: report.warnings,
    }
}

pub fn list_sources() -> Result<Vec<SourceInfoDto>> {
    let rt = runtime()?;
    let (sources, aliases) = {
        let shared = rt
            .state
            .shared
            .lock()
            .map_err(|_| anyhow::anyhow!("library state lock poisoned"))?;
        (shared.sources.clone(), shared.source_aliases.clone())
    };
    Ok(sources
        .iter()
        .map(|info| {
            let alias = aliases.get(&PathBuf::from(&info.locator)).cloned();
            source_to_dto(&rt.state, info, alias)
        })
        .collect())
}

pub fn rescan_root(root: String) -> Result<()> {
    let rt = runtime()?;
    rt.state.rescan_root(PathBuf::from(root))?;
    rt.bump_revision();
    Ok(())
}

pub fn set_source_alias(root: String, alias: String) -> Result<()> {
    let rt = runtime()?;
    rt.state.set_source_alias(Path::new(&root), &alias)?;
    rt.bump_revision();
    Ok(())
}

pub fn add_immich_source(name: String, base_url: String) -> Result<SourceInfoDto> {
    let rt = runtime()?;
    let info = rt.state.add_immich_source(&name, &base_url)?;
    rt.bump_revision();
    Ok(source_to_dto(&rt.state, &info, None))
}

pub fn add_webdav_source(name: String, base_url: String) -> Result<SourceInfoDto> {
    let rt = runtime()?;
    let info = rt.state.add_webdav_source(&name, &base_url)?;
    rt.bump_revision();
    Ok(source_to_dto(&rt.state, &info, None))
}

pub fn remove_remote_source(id: i64) -> Result<()> {
    let rt = runtime()?;
    rt.state.remove_remote_source(id)?;
    rt.bump_revision();
    Ok(())
}

pub fn set_source_api_key(id: i64, api_key: String) -> Result<()> {
    let rt = runtime()?;
    rt.state.set_source_api_key(id, &api_key)?;
    rt.bump_revision();
    Ok(())
}

pub fn clear_source_api_key(id: i64) -> Result<()> {
    let rt = runtime()?;
    rt.state.clear_source_api_key(id)?;
    rt.bump_revision();
    Ok(())
}

/// 阻塞式连接测试；调用方应在后台 isolate 执行。
pub fn test_remote_source(id: i64) -> Result<SourceStatusDto> {
    let rt = runtime()?;
    let status = rt.state.test_source_connection(id)?;
    Ok(status_to_dto(status))
}

/// 阻塞式同步；不持有 `RUNTIME` 锁跨越网络 I/O。
pub fn sync_remote_source(id: i64) -> Result<SourceSyncReportDto> {
    let rt = runtime()?;
    let report = rt.state.sync_source_blocking(id)?;
    rt.bump_revision();
    Ok(report_to_dto(report))
}
