//! 备份/恢复、诊断报告、数据路径与系统回收站入口。

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, bail};
use kanalib_core::backup as core_backup;
use kanalib_core::backup::{
    BackupFrequency, BackupPlan, BackupStatus, PendingRestore, RestoreReport,
};
use kanalib_core::diagnostics::{self, DiagnosticsContext};
use kanalib_core::model::{BackupReport, TableCount};

use super::library::runtime;
use super::types::{
    BackupPlanDto, BackupReportDto, BackupStatusDto, BackupTableCountDto, DataPathsDto,
    PendingRestoreDto, RestoreReportDto,
};

fn system_time_secs(time: Option<SystemTime>) -> Option<u64> {
    time.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
}

fn table_counts(tables: &[TableCount]) -> Vec<BackupTableCountDto> {
    tables
        .iter()
        .map(|table| BackupTableCountDto {
            table: table.table.clone(),
            rows: table.rows,
        })
        .collect()
}

fn plan_to_dto(plan: &BackupPlan) -> BackupPlanDto {
    BackupPlanDto {
        enabled: plan.enabled,
        frequency: match plan.frequency {
            BackupFrequency::Daily => "daily".to_string(),
            BackupFrequency::Weekly => "weekly".to_string(),
        },
        keep_files: u32::try_from(plan.keep_files).unwrap_or(u32::MAX),
        keep_days: plan.keep_days,
    }
}

fn plan_from_dto(plan: &BackupPlanDto) -> Result<BackupPlan> {
    let frequency = match plan.frequency.trim().to_ascii_lowercase().as_str() {
        "" | "daily" => BackupFrequency::Daily,
        "weekly" => BackupFrequency::Weekly,
        other => bail!("未知备份频率：{other}"),
    };
    Ok(BackupPlan {
        enabled: plan.enabled,
        frequency,
        keep_files: usize::try_from(plan.keep_files).unwrap_or(usize::MAX),
        keep_days: plan.keep_days,
    }
    .sanitized())
}

fn pending_to_dto(pending: &PendingRestore) -> PendingRestoreDto {
    PendingRestoreDto {
        candidate: pending.candidate.to_string_lossy().to_string(),
        safety_backup: pending
            .safety_backup
            .as_ref()
            .map(|path| path.to_string_lossy().to_string()),
        staged: pending.staged.to_string_lossy().to_string(),
        created_at: system_time_secs(pending.created_at),
        user_version: pending.user_version,
    }
}

fn status_to_dto(status: &BackupStatus) -> BackupStatusDto {
    BackupStatusDto {
        plan: plan_to_dto(&status.plan),
        running: status.running,
        last_at: system_time_secs(status.last_at),
        last_path: status
            .last_path
            .as_ref()
            .map(|path| path.to_string_lossy().to_string()),
        last_error: status.last_error.clone(),
        skipped_reason: status.skipped_reason.clone(),
        skipped_at: system_time_secs(status.skipped_at),
        next_due: system_time_secs(status.next_due),
        pending_restore: status.pending_restore.as_ref().map(pending_to_dto),
    }
}

fn report_to_dto(report: &BackupReport) -> BackupReportDto {
    BackupReportDto {
        source: report.source.to_string_lossy().to_string(),
        destination: report.destination.to_string_lossy().to_string(),
        bytes: report.bytes,
        elapsed_ms: report.elapsed_ms,
        tables: table_counts(&report.tables),
        integrity_ok: report.integrity_ok,
        warnings: report.warnings.clone(),
    }
}

fn restore_to_dto(report: &RestoreReport) -> RestoreReportDto {
    RestoreReportDto {
        candidate: report.candidate.to_string_lossy().to_string(),
        safety_backup: report
            .safety_backup
            .as_ref()
            .map(|path| path.to_string_lossy().to_string()),
        staged: report.staged.to_string_lossy().to_string(),
        tables: table_counts(&report.tables),
        user_version: report.user_version,
        warnings: report.warnings.clone(),
        requires_restart: report.requires_restart,
    }
}

pub fn get_backup_plan() -> Result<BackupPlanDto> {
    let rt = runtime()?;
    Ok(plan_to_dto(&rt.state.backup_plan()))
}

pub fn set_backup_plan(plan: BackupPlanDto) -> Result<()> {
    let rt = runtime()?;
    rt.state.set_backup_plan(&plan_from_dto(&plan)?)?;
    rt.bump_revision();
    Ok(())
}

pub fn get_backup_status() -> Result<BackupStatusDto> {
    let rt = runtime()?;
    Ok(status_to_dto(&rt.state.backup_status()))
}

pub fn backup_now() -> Result<BackupReportDto> {
    let rt = runtime()?;
    let report = rt.state.backup_now()?;
    rt.bump_revision();
    Ok(report_to_dto(&report))
}

pub fn restore_backup(candidate: String) -> Result<RestoreReportDto> {
    let rt = runtime()?;
    let report = rt.state.restore_backup(Path::new(&candidate))?;
    rt.bump_revision();
    Ok(restore_to_dto(&report))
}

pub fn cancel_pending_restore() -> Result<bool> {
    let rt = runtime()?;
    let cancelled = core_backup::discard_pending_restore(&rt.state.data_dir())?;
    if cancelled {
        rt.bump_revision();
    }
    Ok(cancelled)
}

pub fn get_data_paths() -> Result<DataPathsDto> {
    let rt = runtime()?;
    let data_dir = rt.state.data_dir();
    Ok(DataPathsDto {
        data_dir: data_dir.to_string_lossy().to_string(),
        db_path: rt.state.db_path().to_string_lossy().to_string(),
        thumb_cache_dir: rt.state.cache_dir().to_string_lossy().to_string(),
        log_path: diagnostics::default_log_path(&data_dir)
            .to_string_lossy()
            .to_string(),
        backup_dir: core_backup::backups_dir(&data_dir)
            .to_string_lossy()
            .to_string(),
    })
}

/// 诊断页文本快照；已由 core 脱敏，不包含凭据。
pub fn get_diagnostics_report() -> Result<String> {
    let rt = runtime()?;
    let (asset_count, queue_pending, queue_running, queue_error, last_error, sidecar_device) = {
        let shared = rt
            .state
            .shared
            .lock()
            .map_err(|_| anyhow::anyhow!("library state lock poisoned"))?;
        (
            shared.counts.total(),
            shared.queue_pending,
            shared.queue_running,
            shared.queue_error,
            shared.error.clone(),
            shared.sidecar_device.clone(),
        )
    };
    let context = DiagnosticsContext {
        asset_count: Some(asset_count),
        queue_pending: Some(queue_pending),
        queue_running: Some(queue_running),
        queue_error: Some(queue_error),
        sources: rt.state.source_statuses(),
        last_scan: None,
        last_error,
        sidecar_device,
        log_path: None,
    };
    let snapshot = diagnostics::collect(&rt.state.data_dir(), context)?;
    Ok(snapshot.to_text())
}

/// 打开 Windows 系统回收站；其他平台返回错误。
pub fn open_recycle_bin() -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("explorer")
            .arg("shell:RecycleBinFolder")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        bail!("当前平台暂不支持系统回收站")
    }
}
