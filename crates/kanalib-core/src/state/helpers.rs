use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use image::{ImageFormat, Rgb, RgbImage};
use serde::Deserialize;

use crate::color;
use crate::db::{Db, StoredMeta};
use crate::dedup::{ProtectedMatcher, is_glob_pattern, validate_protected_entry};
use crate::ffmpeg::{self, ThumbJob};
use crate::media;
use crate::model::{
    Asset, PendingCleanup, ScanCounts, ScanPhase, ScanProgress, ScanSummary, Shared, StatusMessage,
};
use crate::scan_filter::{self, CompiledIgnoreRules};
use crate::sidecar::Sidecar;
use crate::sources::{SourceInfo, SourceKind};

/// 结构化状态写入：格式化中文回退文本，同时把命名参数交给 UI 目录。
use super::*;

#[derive(Default, Debug)]
pub(super) struct ScanStats {
    files: usize,
    imported: usize,
    unchanged: usize,
    ignored: usize,
    updated: usize,
    removed: usize,
    metadata_errors: usize,
    hashes_reused: usize,
    hashes_computed: usize,
    hash_errors: usize,
    thumb_errors: usize,
    untagged: usize,
    tagged: usize,
    tag_errors: usize,
    skipped_tagging: bool,
    walk_complete: bool,
    root_accessible: bool,
    pub(super) cancelled: bool,
    walk_secs: f64,
    import_secs: f64,
    hash_secs: f64,
    thumb_prefetch_jobs: usize,
    thumb_prefetch_generated: usize,
    thumb_prefetch_failed: usize,
    thumb_prefetch_secs: f64,
    thumb_color_converted: usize,
    thumb_color_failed: usize,
    thumb_color_secs: f64,
    thumb_secs: f64,
    tag_load_secs: f64,
    tag_secs: f64,
    pub(super) total_secs: f64,
}

impl ScanStats {
    fn failed(&self) -> usize {
        self.metadata_errors + self.hash_errors + self.thumb_errors + self.tag_errors
    }

    pub(super) fn scan_counts(&self) -> ScanCounts {
        ScanCounts {
            discovered: self.files,
            // `imported` 同时统计未变化文件，扣除后才是真正新增/迁入数。
            imported: self.imported.saturating_sub(self.unchanged),
            updated: self.updated,
            skipped: self.unchanged + self.ignored,
            removed: self.removed,
            failed: self.failed(),
        }
    }
}

pub(super) fn log_scan_metrics(stats: &ScanStats) {
    let json = serde_json::json!({
        "files": stats.files,
        "imported": stats.imported,
        "unchanged": stats.unchanged,
        "ignored": stats.ignored,
        "updated": stats.updated,
        "removed": stats.removed,
        "metadata_errors": stats.metadata_errors,
        "hashes_reused": stats.hashes_reused,
        "hashes_computed": stats.hashes_computed,
        "hash_errors": stats.hash_errors,
        "thumb_errors": stats.thumb_errors,
        "untagged": stats.untagged,
        "tagged": stats.tagged,
        "tag_errors": stats.tag_errors,
        "skipped_tagging": stats.skipped_tagging,
        "walk_complete": stats.walk_complete,
        "root_accessible": stats.root_accessible,
        "cancelled": stats.cancelled,
        "walk_secs": stats.walk_secs,
        "import_secs": stats.import_secs,
        "hash_secs": stats.hash_secs,
        "thumb_prefetch_jobs": stats.thumb_prefetch_jobs,
        "thumb_prefetch_generated": stats.thumb_prefetch_generated,
        "thumb_prefetch_failed": stats.thumb_prefetch_failed,
        "thumb_prefetch_secs": stats.thumb_prefetch_secs,
        "thumb_color_converted": stats.thumb_color_converted,
        "thumb_color_failed": stats.thumb_color_failed,
        "thumb_color_secs": stats.thumb_color_secs,
        "thumb_secs": stats.thumb_secs,
        "tag_load_secs": stats.tag_load_secs,
        "tag_secs": stats.tag_secs,
        "total_secs": stats.total_secs,
    });
    log::info!("scan metrics: {json}");
    if let Some(path) = std::env::var_os("KANALIB_METRICS_PATH") {
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            Ok(mut file) => {
                let _ = writeln!(file, "{json}");
            }
            Err(error) => log::warn!("metrics path {}: {error}", Path::new(&path).display()),
        }
    }
}

/// 结构化扫描进度的最小刷新间隔；避免每文件写共享状态拖慢扫描。
pub(super) const SCAN_PROGRESS_INTERVAL: Duration = Duration::from_millis(200);

/// 离线来源的监听重试间隔；来源恢复可访问后自动重新挂上 `notify`。
pub(super) const WATCH_RETRY_INTERVAL: Duration = Duration::from_secs(10);

/// 自动备份调度的检查间隔；计划停用时只读一次设置，开销可忽略。
pub(super) const BACKUP_SCHEDULER_INTERVAL: Duration = Duration::from_secs(30);

pub(super) fn source_label(root: &Path) -> String {
    root.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| root.display().to_string())
}

pub(super) fn eta_label(seconds: u64) -> String {
    if seconds >= 120 {
        format!("{:.1}min", seconds as f64 / 60.0)
    } else {
        format!("{seconds}s")
    }
}

pub(super) fn format_scan_status(progress: &ScanProgress) -> String {
    let label = progress
        .source
        .as_deref()
        .map(source_label)
        .unwrap_or_else(|| "未知来源".to_string());
    let mut status = if progress.source_total > 1 {
        format!(
            "扫描来源 {}/{} · {label}",
            progress.source_index, progress.source_total
        )
    } else {
        format!("扫描来源 · {label}")
    };
    match progress.phase {
        ScanPhase::Idle => status.push_str(" · 空闲"),
        ScanPhase::Discovering => status.push_str(" · 遍历中"),
        ScanPhase::Hashing => {
            status.push_str(&format!(" · 哈希 {}/{}", progress.done, progress.total));
            if let Some(current) = &progress.current
                && let Some(name) = current.file_name()
            {
                status.push_str(&format!(" · {}", name.to_string_lossy()));
            }
        }
        ScanPhase::Thumbnails => {
            status.push_str(&format!(" · 缩略图 {}/{}", progress.done, progress.total));
        }
        ScanPhase::Tagging => {
            status.push_str(&format!(" · 打标 {}/{}", progress.done, progress.total));
        }
        ScanPhase::Reconciling => status.push_str(" · 对账中"),
        ScanPhase::Done => status.push_str(" · 完成"),
        ScanPhase::Failed => status.push_str(" · 失败"),
    }
    if progress.throughput > 0.0 {
        status.push_str(&format!(" · {:.1}/s", progress.throughput));
    }
    if let Some(eta) = progress.eta_secs {
        status.push_str(&format!(" · 剩余 {}", eta_label(eta)));
    }
    status
}

/// 结构化扫描进度状态；`text` 保持既有中文格式，`key`/`args` 供 UI 目录使用。
pub(super) fn scan_status_message(progress: &ScanProgress) -> StatusMessage {
    let source = progress
        .source
        .as_deref()
        .map(source_label)
        .unwrap_or_else(|| "未知来源".to_string());
    let phase = match progress.phase {
        ScanPhase::Idle => "空闲",
        ScanPhase::Discovering => "遍历中",
        ScanPhase::Hashing => "哈希",
        ScanPhase::Thumbnails => "缩略图",
        ScanPhase::Tagging => "打标",
        ScanPhase::Reconciling => "对账中",
        ScanPhase::Done => "完成",
        ScanPhase::Failed => "失败",
    };
    StatusMessage::keyed(
        "notice.scan.progress",
        format_scan_status(progress),
        vec![
            ("source", source),
            ("index", progress.source_index.to_string()),
            ("sources", progress.source_total.to_string()),
            ("phase", phase.to_string()),
            ("done", progress.done.to_string()),
            ("total", progress.total.to_string()),
            ("throughput", format!("{:.1}", progress.throughput)),
            ("eta", progress.eta_secs.map(eta_label).unwrap_or_default()),
        ],
    )
}

pub(super) fn scan_summary_suffix(summary: &ScanSummary) -> String {
    format!(
        " · 新增 {} · 更新 {} · 跳过 {} · 失败 {} · {:.1}s",
        summary.imported, summary.updated, summary.skipped, summary.failed, summary.elapsed_secs
    )
}

pub(super) fn scan_summary_args(summary: &ScanSummary) -> Vec<(&'static str, String)> {
    vec![
        ("imported", summary.imported.to_string()),
        ("updated", summary.updated.to_string()),
        ("skipped", summary.skipped.to_string()),
        ("failed", summary.failed.to_string()),
        ("elapsed", format!("{:.1}", summary.elapsed_secs)),
    ]
}

/// 扫描进度写入器：阶段切换立即发布，逐文件推进按 [`SCAN_PROGRESS_INTERVAL`] 节流。
pub(super) struct ScanProgressReporter {
    state: Arc<AppState>,
    phase: ScanPhase,
    done: usize,
    total: usize,
    current: Option<PathBuf>,
    source: PathBuf,
    source_index: usize,
    source_total: usize,
    phase_started: Instant,
    last_publish: Instant,
}

impl ScanProgressReporter {
    pub(super) fn new(
        state: &Arc<AppState>,
        source: &Path,
        source_index: usize,
        source_total: usize,
    ) -> Self {
        let now = Instant::now();
        let mut reporter = Self {
            state: state.clone(),
            phase: ScanPhase::Idle,
            done: 0,
            total: 0,
            current: None,
            source: source.to_path_buf(),
            source_index,
            source_total,
            phase_started: now,
            last_publish: now,
        };
        reporter.set_phase(ScanPhase::Discovering, 0);
        reporter
    }

    fn progress(&self) -> ScanProgress {
        let elapsed = self.phase_started.elapsed().as_secs_f32().max(0.001);
        let active = matches!(
            self.phase,
            ScanPhase::Discovering
                | ScanPhase::Hashing
                | ScanPhase::Thumbnails
                | ScanPhase::Tagging
                | ScanPhase::Reconciling
        );
        let throughput = if active {
            self.done as f32 / elapsed
        } else {
            0.0
        };
        let remaining = self.total.saturating_sub(self.done);
        let eta_secs = (active && self.total > 0 && remaining > 0 && throughput > 0.0)
            .then(|| (remaining as f32 / throughput).ceil() as u64);
        ScanProgress {
            phase: self.phase,
            done: self.done,
            total: self.total,
            current: self.current.clone(),
            source: Some(self.source.clone()),
            source_index: self.source_index,
            source_total: self.source_total,
            throughput,
            eta_secs,
        }
    }

    pub(super) fn set_phase(&mut self, phase: ScanPhase, total: usize) {
        self.phase = phase;
        self.done = 0;
        self.total = total;
        self.current = None;
        self.phase_started = Instant::now();
        self.publish(true);
    }

    pub(super) fn tick(&mut self, done: usize, current: Option<&Path>) {
        self.done = done;
        self.current = current.map(Path::to_path_buf);
        self.publish(false);
    }

    fn snapshot(&mut self, done: usize) -> ScanProgress {
        self.done = done;
        self.current = None;
        self.progress()
    }

    fn publish(&mut self, force: bool) {
        if !force && self.last_publish.elapsed() < SCAN_PROGRESS_INTERVAL {
            return;
        }
        self.last_publish = Instant::now();
        let progress = self.progress();
        let status = scan_status_message(&progress);
        let mut shared = self.state.shared.lock().unwrap();
        shared.scan_progress = progress;
        shared.set_status_message(status);
        shared.revision = shared.revision.wrapping_add(1);
    }

    /// 取消后保留已完成数量，清除 ETA，状态改为“已停止”。
    pub(super) fn cancelled(&mut self) {
        self.current = None;
        self.phase = ScanPhase::Done;
        self.total = self.done;
        self.phase_started = Instant::now();
        let mut shared = self.state.shared.lock().unwrap();
        shared.scan_progress = self.progress();
        shared.scan_progress.eta_secs = None;
        set_status!(shared, "notice.scan.stopped", "已停止");
        shared.revision = shared.revision.wrapping_add(1);
    }

    fn failed(&mut self) {
        self.current = None;
        self.phase = ScanPhase::Failed;
        self.phase_started = Instant::now();
        let mut shared = self.state.shared.lock().unwrap();
        shared.scan_progress = self.progress();
        shared.scan_progress.eta_secs = None;
        set_status!(shared, "notice.scan.failed", "索引失败");
        shared.revision = shared.revision.wrapping_add(1);
    }

    fn finished(&mut self, done: usize) {
        self.done = done;
        self.total = done;
        self.current = None;
        self.phase = ScanPhase::Done;
        self.phase_started = Instant::now();
        self.publish(true);
    }
}

pub(super) fn scan_roots(
    state: &Arc<AppState>,
    roots: &[PathBuf],
    cancel: &Arc<AtomicBool>,
    skip_tag: bool,
) -> (ScanSummary, Option<anyhow::Error>) {
    let started = Instant::now();
    let mut summary = ScanSummary::default();
    let mut error = None;
    for (position, root) in roots.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        match scan_one_root(state, root, cancel, skip_tag, position + 1, roots.len()) {
            Ok(stats) => summary.record(
                root,
                stats.scan_counts(),
                stats.total_secs,
                stats.cancelled || cancel.load(Ordering::SeqCst),
                None,
            ),
            Err(failure) => {
                let message = format!("{failure:#}");
                summary.record(
                    root,
                    ScanCounts::default(),
                    0.0,
                    false,
                    Some(message.clone()),
                );
                summary.failed += 1;
                error = Some(failure);
                break;
            }
        }
    }
    summary.elapsed_secs = started.elapsed().as_secs_f64();
    summary.cancelled |= cancel.load(Ordering::SeqCst);
    (summary, error)
}

/// 扫描单个来源，并在结束后写回该来源的运行时状态。
pub(super) fn scan_one_root(
    state: &Arc<AppState>,
    root: &Path,
    cancel: &Arc<AtomicBool>,
    skip_tag: bool,
    position: usize,
    total: usize,
) -> Result<ScanStats> {
    {
        let mut shared = state.shared.lock().unwrap();
        shared.scanning = true;
        if total > 1 {
            set_status!(
                shared,
                "notice.scan.source_started_multi",
                "扫描来源 {position}/{total} · {source}",
                position = position,
                total = total,
                source = source_label(root)
            );
        } else {
            set_status!(
                shared,
                "notice.scan.source_started",
                "扫描来源 · {source}",
                source = source_label(root)
            );
        }
        let online = root.is_dir();
        let status = shared.source_status_mut(root);
        status.root = root.to_path_buf();
        status.online = online;
        if online {
            status.error = None;
            status.watch_retry = false;
        } else {
            status.error = Some(StatusMessage::keyed(
                "notice.source.unreachable",
                format!("来源不可访问：{}", root.display()),
                vec![("path", root.display().to_string())],
            ));
        }
        shared.revision = shared.revision.wrapping_add(1);
    }
    let mut reporter = ScanProgressReporter::new(state, root, position, total);
    let result = index(state, root, cancel, skip_tag, &mut reporter);
    match &result {
        Ok(stats) => {
            if stats.cancelled || cancel.load(Ordering::SeqCst) {
                reporter.cancelled();
            } else {
                reporter.finished(stats.files);
            }
            record_source_scan(state, root, stats, cancel);
        }
        Err(error) => {
            reporter.failed();
            record_source_error(state, root, StatusMessage::plain(format!("{error:#}")));
        }
    }
    result
}

pub(super) fn record_source_scan(
    state: &Arc<AppState>,
    root: &Path,
    stats: &ScanStats,
    cancel: &AtomicBool,
) {
    let mut shared = state.shared.lock().unwrap();
    let asset_count = {
        let assets = shared.assets.read().unwrap();
        assets
            .iter()
            .filter(|asset| asset.library_root == root)
            .count()
    };
    let status = shared.source_status_mut(root);
    status.root = root.to_path_buf();
    status.asset_count = asset_count;
    status.online = stats.root_accessible && root.is_dir();
    if !stats.root_accessible {
        status.online = false;
        if status.error.is_none() {
            status.error = Some(StatusMessage::keyed(
                "notice.source.unreachable_kept",
                format!("来源不可访问，已保留图库记录：{}", root.display()),
                vec![("path", root.display().to_string())],
            ));
            status.watch_retry = false;
        }
    } else if !stats.walk_complete {
        status.error = Some(StatusMessage::keyed(
            "notice.source.incomplete_walk",
            format!(
                "来源未能完整遍历（可能离线或权限不足），已保留图库记录：{}",
                root.display()
            ),
            vec![("path", root.display().to_string())],
        ));
        status.watch_retry = true;
    } else {
        status.error = None;
        status.watch_retry = false;
    }
    if stats.root_accessible {
        status.counts = stats.scan_counts();
        if stats.walk_complete && !stats.cancelled && !cancel.load(Ordering::SeqCst) {
            status.last_scan = Some(unix_now());
        }
    }
    shared.revision = shared.revision.wrapping_add(1);
}

pub(super) fn record_source_error(state: &Arc<AppState>, root: &Path, message: StatusMessage) {
    let mut shared = state.shared.lock().unwrap();
    let online = root.is_dir();
    let status = shared.source_status_mut(root);
    status.root = root.to_path_buf();
    status.online = online;
    status.error = Some(message.clone());
    status.watch_retry = false;
    shared.error = Some(message.text().to_string());
    shared.revision = shared.revision.wrapping_add(1);
}

pub(super) fn index(
    state: &Arc<AppState>,
    folder: &Path,
    cancel: &Arc<AtomicBool>,
    skip_tag: bool,
    reporter: &mut ScanProgressReporter,
) -> Result<ScanStats> {
    let start = Instant::now();
    let mut stats = ScanStats::default();
    let result = index_inner(state, folder, cancel, skip_tag, &mut stats, reporter);
    stats.total_secs = start.elapsed().as_secs_f64();
    log_scan_metrics(&stats);
    result.map(|()| stats)
}

pub(super) fn rename_candidate(
    db: &Db,
    folder: &str,
    sha1: &str,
    new_path: &Path,
    files: &[PathBuf],
) -> Result<Option<PathBuf>> {
    for candidate in db.asset_paths_by_sha1(folder, sha1)? {
        // 排除规则会让仍在磁盘上的旧文件缺席本次 files；必须再确认它确实消失，
        // 否则会把它误当成重命名来源，搬走标签。
        if candidate != new_path
            && files.binary_search(&candidate).is_err()
            && definitely_missing(&candidate)
        {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// 监听增量用：同 SHA1 且磁盘上已消失的旧资产视为重命名来源。
pub(super) fn rename_candidate_missing(
    db: &Db,
    folder: &str,
    sha1: &str,
    new_path: &Path,
) -> Result<Option<PathBuf>> {
    for candidate in db.asset_paths_by_sha1(folder, sha1)? {
        if candidate != new_path && definitely_missing(&candidate) {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// 跨来源移动：在其他可访问来源中寻找同 SHA1、已确认缺失且唯一的旧记录。
///
/// 目录级重命名在同一来源内由 `rename_candidate` 逐文件按 SHA1 恢复；跨来源时
/// 只有“旧来源可访问 + 旧路径 NotFound + 全库唯一”才采纳，避免把离线来源或
/// 多份同内容副本误判成移动而搬走标签。查询走 `idx_assets_sha1`，不扫描全库内存。
pub(super) fn cross_source_candidate(
    db: &Db,
    other_roots: &[PathBuf],
    sha1: &str,
    new_path: &Path,
) -> Option<PathBuf> {
    if sha1.is_empty() || other_roots.is_empty() {
        return None;
    }
    let mut candidate: Option<PathBuf> = None;
    for root in other_roots {
        // 旧来源离线/权限不足时无法判断文件是否真的消失，拒绝跨来源采纳。
        if !root.is_dir() || std::fs::read_dir(root).is_err() {
            continue;
        }
        let folder = root.to_string_lossy();
        let paths = match db.asset_paths_by_sha1(&folder, sha1) {
            Ok(paths) => paths,
            Err(error) => {
                log::warn!("cross-source lookup {}: {error:#}", root.display());
                continue;
            }
        };
        for path in paths {
            if path == new_path || !definitely_missing(&path) {
                continue;
            }
            if candidate.is_some() {
                // 存在多个候选时无法判定哪个是被移动的记录。
                return None;
            }
            candidate = Some(path);
        }
    }
    candidate
}

pub(super) fn definitely_missing(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        Ok(_) => false,
    }
}

pub(super) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub(super) fn stored_orientation(meta: &StoredMeta) -> u8 {
    serde_json::from_str::<media::ExifData>(&meta.metadata_json)
        .map(|exif| exif.orientation)
        .unwrap_or(1)
        .clamp(1, 8)
}

pub(super) fn thumb_cache_current(
    meta: &StoredMeta,
    path: &Path,
    cache_dir: &Path,
    mtime: u64,
    mtime_ns: u32,
    bytes: u64,
) -> bool {
    if mtime_ns != 0 && meta.mtime_ns.is_some_and(|stored| stored != mtime_ns) {
        return false;
    }
    let expected = thumb_target(path, cache_dir, mtime, bytes, stored_orientation(meta));
    let stored = Path::new(&meta.thumb);
    stored == expected && stored.exists()
}

/// 内容/精度变化后旧缩略图与 256 派生档都必须删除，否则 `ensure_thumb` 会直接复用。
pub(super) fn invalidate_thumb_cache(thumb: &Path) {
    if thumb.as_os_str().is_empty() {
        return;
    }
    let _ = std::fs::remove_file(thumb);
    let _ = std::fs::remove_file(tile_thumb_path(thumb));
}

/// F-064：ffmpeg 只缩放、不解释 ICC。生成 512 后再按源文件的 ICC/EXIF 做一次
/// sRGB 转换；无 ICC / sRGB 的文件完全跳过。转换彼此独立，按小线程池并行，
/// 避免 10k 全广色域图库把单线程后处理变成瓶颈。
pub(super) fn color_manage_prefetched(
    jobs: &[ThumbJob],
    cached_exif: &HashMap<PathBuf, (media::ExifData, Option<u64>, color::ExifColorSpace)>,
    cancel: &AtomicBool,
) -> (usize, usize) {
    let pending = jobs
        .iter()
        .filter(|job| job.target.exists() && !crate::model::is_video(&job.source))
        .collect::<Vec<_>>();
    if pending.is_empty() {
        return (0, 0);
    }
    let workers = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(2)
        .clamp(1, 4)
        .min(pending.len());
    let next = AtomicUsize::new(0);
    let converted = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let next = &next;
            let converted = &converted;
            let failed = &failed;
            let pending = &pending;
            scope.spawn(move || {
                loop {
                    if cancel.load(Ordering::SeqCst) {
                        break;
                    }
                    let index = next.fetch_add(1, Ordering::SeqCst);
                    let Some(job) = pending.get(index) else {
                        break;
                    };
                    let hint = cached_exif
                        .get(&job.source)
                        .map(|(_, _, hint)| *hint)
                        .unwrap_or_default();
                    let profile = color::source_profile_with_hint(&job.source, hint);
                    if !profile.needs_conversion() {
                        continue;
                    }
                    match color::convert_file_to_srgb(&job.target, &profile) {
                        Ok(true) => {
                            converted.fetch_add(1, Ordering::SeqCst);
                        }
                        Ok(false) => {}
                        Err(error) => {
                            failed.fetch_add(1, Ordering::SeqCst);
                            log::warn!(
                                "color-manage thumbnail {}: {error:#}; keeping untagged cache",
                                job.target.display()
                            );
                        }
                    }
                }
            });
        }
    });
    log::info!(
        "thumb color: candidates={} converted={} failed={} workers={workers}",
        pending.len(),
        converted.load(Ordering::SeqCst),
        failed.load(Ordering::SeqCst)
    );
    (converted.into_inner(), failed.into_inner())
}

pub(super) fn prefetch_thumbnails(
    state: &Arc<AppState>,
    db: &Db,
    files: &[PathBuf],
    cancel: &AtomicBool,
    stats: &mut ScanStats,
) -> HashMap<PathBuf, (media::ExifData, Option<u64>, color::ExifColorSpace)> {
    let mut cached_exif = HashMap::new();
    if !ffmpeg::available() {
        return cached_exif;
    }
    let started = Instant::now();
    let mut jobs = Vec::new();
    for (index, path) in files.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        if index % 1000 == 0 {
            let elapsed = started.elapsed().as_secs_f32().max(0.001);
            let mut shared = state.shared.lock().unwrap();
            let mut progress = shared.scan_progress.clone();
            progress.phase = ScanPhase::Thumbnails;
            progress.done = index;
            progress.total = files.len();
            progress.current = Some(path.clone());
            progress.throughput = index as f32 / elapsed;
            progress.eta_secs = (index > 0 && files.len() > index)
                .then(|| ((files.len() - index) as f32 / progress.throughput).ceil() as u64);
            shared.set_status_message(scan_status_message(&progress));
            shared.scan_progress = progress;
            shared.revision = shared.revision.wrapping_add(1);
        }
        let Ok(metadata) = std::fs::metadata(path) else {
            continue;
        };
        let bytes = metadata.len();
        let (mtime, mtime_ns) = file_mtime(&metadata);
        let stored = db.stored_meta(path).ok().flatten();
        if stored.as_ref().is_some_and(|meta| {
            meta.is_unchanged_at(mtime, mtime_ns, bytes)
                && meta.exif_state == "done"
                && thumb_cache_current(meta, path, &state.cache_dir, mtime, mtime_ns, bytes)
        }) {
            continue;
        }
        // F-040：视频没有 EXIF；首帧仍走同一 ffmpeg 批处理池（`-map i:v -frames:v 1`）。
        let (exif, captured_at, color_hint) = if crate::model::is_video(path) {
            (
                media::ExifData::default(),
                None,
                color::ExifColorSpace::Unspecified,
            )
        } else {
            media::read_exif_with_color(path)
        };
        let target = thumb_target(path, &state.cache_dir, mtime, bytes, exif.orientation);
        let cache_current = stored.as_ref().is_some_and(|meta| {
            thumb_cache_current(meta, path, &state.cache_dir, mtime, mtime_ns, bytes)
        });
        if !cache_current {
            invalidate_thumb_cache(&target);
        }
        if !target.exists() {
            jobs.push(ThumbJob {
                source: path.clone(),
                target,
                alpha: ffmpeg::alpha_source(path),
            });
        }
        cached_exif.insert(path.clone(), (exif, captured_at, color_hint));
    }
    stats.thumb_prefetch_jobs = jobs.len();
    if jobs.is_empty() {
        stats.thumb_prefetch_secs = started.elapsed().as_secs_f64();
        return cached_exif;
    }
    let total = jobs.len();
    let progress = |done: usize, total: usize| {
        let elapsed = started.elapsed().as_secs_f32().max(0.001);
        let mut shared = state.shared.lock().unwrap();
        let mut progress = shared.scan_progress.clone();
        progress.phase = ScanPhase::Thumbnails;
        progress.done = done;
        progress.total = total;
        progress.current = None;
        progress.throughput = done as f32 / elapsed;
        progress.eta_secs = (done > 0 && total > done)
            .then(|| ((total - done) as f32 / progress.throughput).ceil() as u64);
        shared.set_status_message(scan_status_message(&progress));
        shared.scan_progress = progress;
        shared.revision = shared.revision.wrapping_add(1);
    };
    let outcome = ffmpeg::generate_thumbnails(&jobs, cancel, &progress);
    stats.thumb_prefetch_generated = outcome.generated;
    stats.thumb_prefetch_failed = outcome.failed;
    stats.thumb_prefetch_secs = started.elapsed().as_secs_f64();
    // F-064：ffmpeg 只缩放、不解释 ICC。生成 512 后再按源文件的 ICC/EXIF
    // 做一次 sRGB 转换；无 ICC / sRGB 的文件完全跳过，保持原有字节路径。
    let color_started = Instant::now();
    let (color_converted, color_failed) = color_manage_prefetched(&jobs, &cached_exif, cancel);
    stats.thumb_color_converted = color_converted;
    stats.thumb_color_failed = color_failed;
    stats.thumb_color_secs = color_started.elapsed().as_secs_f64();
    log::info!(
        "thumb prefetch: jobs={} generated={} failed={} batches={} secs={:.2} color_converted={} color_failed={} color_secs={:.2}",
        total,
        outcome.generated,
        outcome.failed,
        outcome.batches,
        stats.thumb_prefetch_secs,
        stats.thumb_color_converted,
        stats.thumb_color_failed,
        stats.thumb_color_secs
    );
    cached_exif
}

pub(super) fn append_scan_warning(shared: &mut Shared, message: String) {
    shared.error = Some(match shared.error.take() {
        Some(previous) if !previous.is_empty() => format!("{previous}\n{message}"),
        _ => message,
    });
}

pub(super) fn index_inner(
    state: &Arc<AppState>,
    folder: &Path,
    cancel: &Arc<AtomicBool>,
    skip_tag: bool,
    stats: &mut ScanStats,
    reporter: &mut ScanProgressReporter,
) -> Result<()> {
    let db = Db::open(&state.db_path)?;
    let folder_string = folder.to_string_lossy().to_string();
    // 来源离线或权限不足时直接返回：不改图库、不触发缺失清理。
    let accessible = folder.is_dir() && std::fs::read_dir(folder).is_ok();
    stats.root_accessible = accessible;
    if !accessible {
        stats.walk_complete = false;
        let mut shared = state.shared.lock().unwrap();
        let status = shared.source_status_mut(folder);
        status.root = folder.to_path_buf();
        status.online = false;
        status.error = Some(StatusMessage::keyed(
            "notice.source.unreachable",
            format!("来源不可访问：{}", folder.display()),
            vec![("path", folder.display().to_string())],
        ));
        shared.revision = shared.revision.wrapping_add(1);
        log::warn!("source inaccessible: {}", folder.display());
        return Ok(());
    }

    let walk_start = Instant::now();
    let config = state.scan_filter(folder);
    let (ignore_rules, other_roots) = {
        let shared = state.shared.lock().unwrap();
        (
            shared.ignore_rules.clone(),
            shared
                .roots
                .iter()
                .filter(|root| root.as_path() != folder)
                .cloned()
                .collect::<Vec<_>>(),
        )
    };
    let ignores = CompiledIgnoreRules::new(folder, &ignore_rules);
    let walk = scan_filter::collect_images_with_ignores(folder, &config, &ignore_rules)?;
    let files = walk.files;
    let mut walk_complete = walk.walk_complete;
    stats.files = files.len();
    stats.walk_secs = walk_start.elapsed().as_secs_f64();
    stats.walk_complete = walk_complete;
    reporter.set_phase(ScanPhase::Thumbnails, files.len());
    let mut prefetched_exif = prefetch_thumbnails(state, &db, &files, cancel, stats);
    if cancel.load(Ordering::SeqCst) {
        stats.cancelled = true;
        reporter.cancelled();
        let mut shared = state.shared.lock().unwrap();
        shared.scanning = false;
        shared.revision = shared.revision.wrapping_add(1);
        return Ok(());
    }
    reporter.set_phase(ScanPhase::Hashing, files.len());

    let rename_policy = if walk_complete {
        RenamePolicy::Scan(&files)
    } else {
        // 遍历不完整时不做重命名对账，避免把仍存在的旧记录误判为已迁移。
        RenamePolicy::Disabled
    };
    let import_start = Instant::now();
    for (index, path) in files.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            stats.cancelled = true;
            stats.import_secs = import_start.elapsed().as_secs_f64();
            reporter.cancelled();
            let mut shared = state.shared.lock().unwrap();
            shared.scanning = false;
            shared.revision = shared.revision.wrapping_add(1);
            return Ok(());
        }
        let outcome = match index_file(
            state,
            &db,
            &folder_string,
            path,
            rename_policy,
            &ignores,
            &other_roots,
            prefetched_exif.remove(path),
        ) {
            Ok(outcome) => outcome,
            Err(error) => {
                stats.metadata_errors += 1;
                log::warn!("index {}: {error:#}", path.display());
                reporter.tick(index + 1, Some(path));
                continue;
            }
        };
        stats.hashes_reused += outcome.hash_reused as usize;
        stats.hashes_computed += outcome.hash_computed as usize;
        stats.hash_errors += outcome.hash_failed as usize;
        stats.thumb_errors += outcome.thumb_failed as usize;
        stats.hash_secs += outcome.hash_secs;
        stats.thumb_secs += outcome.thumb_secs;
        match outcome.kind {
            IndexedFile::Unchanged => {
                stats.unchanged += 1;
                stats.imported += 1;
            }
            IndexedFile::Ignored => stats.ignored += 1,
            IndexedFile::Imported | IndexedFile::Renamed => stats.imported += 1,
            IndexedFile::Updated => {
                stats.imported += 1;
                stats.updated += 1;
            }
        }
        reporter.tick(index + 1, Some(path));
        if stats.imported.is_multiple_of(1000) {
            log::info!(
                "index progress: imported={} unchanged={} elapsed={:.2}s hash={:.2}s thumb={:.2}s",
                stats.imported,
                stats.unchanged,
                import_start.elapsed().as_secs_f64(),
                stats.hash_secs,
                stats.thumb_secs
            );
        }
    }
    stats.import_secs = import_start.elapsed().as_secs_f64();
    reporter.set_phase(ScanPhase::Reconciling, 0);

    let folder_label = folder
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| folder.display().to_string());
    // 扫描结束时再次确认来源可访问；网络盘/移动盘在遍历后掉线时不得清理。
    let root_accessible = folder.is_dir() && std::fs::read_dir(folder).is_ok();
    if !root_accessible {
        walk_complete = false;
    }
    stats.walk_complete = walk_complete;
    if !cancel.load(Ordering::SeqCst) {
        if !walk_complete {
            let mut shared = state.shared.lock().unwrap();
            let status = shared.source_status_mut(folder);
            status.online = root_accessible;
            status.error = Some(StatusMessage::keyed(
                "notice.source.incomplete_walk",
                format!(
                    "来源未能完整遍历（可能离线或权限不足），已保留图库记录：{}",
                    folder.display()
                ),
                vec![("path", folder.display().to_string())],
            ));
            status.watch_retry = true;
            append_scan_warning(
                &mut shared,
                format!(
                    "来源「{folder_label}」未能完整遍历（可能离线或权限不足），已保留原图库记录，未自动移除任何图片。"
                ),
            );
            shared.revision = shared.revision.wrapping_add(1);
            log::warn!("incomplete walk for {}", folder.display());
        } else {
            let db_paths = db.asset_paths(&folder_string)?;
            // 只清理“确实不在磁盘上”的记录；被排除规则过滤但仍存在的文件保留记录。
            let missing = db_paths
                .iter()
                .filter(|path| files.binary_search(path).is_err() && definitely_missing(path))
                .cloned()
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                let total = db_paths.len();
                let missing_count = missing.len();
                let full_purge = total > 0 && missing_count == total;
                let large_purge = missing_count >= 10 && missing_count * 2 >= total;
                if full_purge || large_purge {
                    let missing_set = missing.into_iter().collect::<HashSet<_>>();
                    let mut shared = state.shared.lock().unwrap();
                    let pending = shared
                        .pending_cleanup
                        .get_or_insert_with(|| PendingCleanup {
                            roots: Vec::new(),
                            paths: HashSet::new(),
                        });
                    if !pending.roots.iter().any(|root| root == folder) {
                        pending.roots.push(folder.to_path_buf());
                    }
                    pending.paths.extend(missing_set);
                    append_scan_warning(
                        &mut shared,
                        format!(
                            "来源「{folder_label}」有 {missing_count} 张图片不在磁盘上。为避免来源离线或目录不完整导致误删，已保留记录，请确认是否从图库移除。"
                        ),
                    );
                    shared.revision = shared.revision.wrapping_add(1);
                    log::warn!(
                        "cleanup deferred for {}: {} missing of {} assets",
                        folder.display(),
                        missing_count,
                        total
                    );
                } else {
                    let missing_set = missing.iter().cloned().collect::<HashSet<_>>();
                    let removed = db.delete_assets(&missing)?;
                    stats.removed += removed;
                    let mut shared = state.shared.lock().unwrap();
                    shared.remove_assets(&missing_set);
                    set_status!(
                        shared,
                        "notice.scan.cleanup_removed",
                        "已移除 {n} 张磁盘上已不存在的图片",
                        n = removed
                    );
                    shared.revision = shared.revision.wrapping_add(1);
                    log::info!(
                        "cleanup: removed {} missing assets under {}",
                        removed,
                        folder.display()
                    );
                }
            }
        }
    }

    {
        let mut shared = state.shared.lock().unwrap();
        shared.sort_assets();
    }
    backfill_tile_thumbs(state, cancel);
    if let Err(error) = db.recover_tag_jobs() {
        log::warn!("recover tag jobs: {error:#}");
    }
    db.enqueue_tag_jobs(&folder_string)?;
    let queue = db.tag_job_counts(&folder_string)?;
    stats.untagged = queue.pending;
    {
        let mut shared = state.shared.lock().unwrap();
        shared.set_queue_counts(queue.pending, queue.running, queue.error);
        if queue.pending > 0 {
            set_status!(
                shared,
                "notice.scan.tag_queue_restored",
                "待打标 {pending} 张 · 队列已恢复",
                pending = queue.pending
            );
        } else if queue.error > 0 {
            set_status!(
                shared,
                "notice.scan.complete_errors_simple",
                "完成 · {total} 张图片 · {failed} 个失败待处理",
                total = files.len(),
                failed = queue.error
            );
        } else {
            set_status!(
                shared,
                "notice.scan.complete_all_tagged",
                "完成 · {total} 张图片，全部已打标",
                total = files.len()
            );
        }
    }
    if queue.pending == 0 {
        let mut shared = state.shared.lock().unwrap();
        shared.scanning = false;
        return Ok(());
    }
    if skip_tag {
        stats.skipped_tagging = true;
        let mut shared = state.shared.lock().unwrap();
        shared.set_queue_counts(queue.pending, 0, queue.error);
        set_status!(
            shared,
            "notice.scan.complete_skip_tag",
            "完成 · {total} 张图片（跳过打标，队列 {pending} 张待处理）",
            total = files.len(),
            pending = queue.pending
        );
        shared.scanning = false;
        return Ok(());
    }
    let (paused, cancelling) = {
        let shared = state.shared.lock().unwrap();
        (shared.tag_status.paused, shared.tag_status.cancelling)
    };
    if paused || cancelling {
        stats.skipped_tagging = true;
        let mut shared = state.shared.lock().unwrap();
        shared.set_queue_counts(queue.pending, 0, queue.error);
        if paused {
            set_status!(
                shared,
                "notice.scan.complete_tag_paused",
                "完成 · {total} 张图片（打标已暂停，队列 {pending} 张待处理）",
                total = files.len(),
                pending = queue.pending
            );
        } else {
            set_status!(
                shared,
                "notice.scan.complete_tag_cancelled",
                "完成 · {total} 张图片（打标已取消，队列 {pending} 张未处理）",
                total = files.len(),
                pending = queue.pending
            );
        }
        shared.scanning = false;
        return Ok(());
    }

    {
        let mut shared = state.shared.lock().unwrap();
        set_status!(
            shared,
            "notice.tag_queue.loading_model",
            "加载 PixAI 模型...（队列 {pending} 张）",
            pending = queue.pending
        );
    }
    let load_start = Instant::now();
    let (mut sidecar, ready) = Sidecar::spawn()?;
    stats.tag_load_secs = load_start.elapsed().as_secs_f64();
    if let Err(error) = db.seed_category_thresholds(&ready.thresholds) {
        log::warn!("seed category thresholds: {error:#}");
    }
    let device_label = if ready.half {
        format!("{} · FP16", ready.device)
    } else {
        ready.device.clone()
    };
    {
        let mut shared = state.shared.lock().unwrap();
        shared.set_tag_device(&ready.device);
        shared.sidecar_device = Some(device_label.clone());
        set_status!(
            shared,
            "notice.tag_queue.started",
            "打标中 0/{total} · {classes} 类标签",
            total = queue.pending,
            classes = ready.classes
        );
    }
    if !ready.device.to_ascii_lowercase().contains("cuda") && !db.allow_cpu_tagging() {
        stats.skipped_tagging = true;
        let mut shared = state.shared.lock().unwrap();
        shared.pause_tag_queue();
        shared.set_queue_counts(queue.pending, 0, queue.error);
        set_status!(
            shared,
            "notice.tag_queue.gpu_unavailable_scan",
            "GPU 不可用（{device}）· 已暂停打标，队列 {pending} 张待处理；允许 CPU 慢速打标后可继续",
            device = device_label,
            pending = queue.pending
        );
        shared.scanning = false;
        shared.revision = shared.revision.wrapping_add(1);
        return Ok(());
    }
    process_tag_queue(
        state,
        &db,
        &folder_string,
        &mut sidecar,
        cancel,
        stats,
        queue.pending,
        Some(reporter),
    )?;
    Ok(())
}

/// 单文件索引结果；全量扫描与监听增量共用。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum IndexedFile {
    #[default]
    Unchanged,
    Imported,
    Updated,
    Renamed,
    /// 命中忽略规则（路径/哈希/glob），未写入图库。
    Ignored,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum RenamePolicy<'a> {
    /// 遍历不完整或调用方不允许重命名对账。
    Disabled,
    /// 全量扫描：候选旧路径不在本次遍历结果中。
    Scan(&'a [PathBuf]),
    /// 监听增量：候选旧路径在磁盘上已消失。
    MissingOnDisk,
}

#[derive(Debug, Default)]
pub(crate) struct FileIndexOutcome {
    pub(crate) kind: IndexedFile,
    pub(crate) renamed_from: Option<PathBuf>,
    pub(crate) hash_failed: bool,
    pub(crate) thumb_failed: bool,
    hash_reused: bool,
    hash_computed: bool,
    hash_secs: f64,
    thumb_secs: f64,
}

/// 从 `index_inner` 抽取的单文件索引：hash/EXIF/缩略图/upsert，可选重命名恢复。
pub(super) fn index_file(
    state: &Arc<AppState>,
    db: &Db,
    folder_string: &str,
    path: &Path,
    rename: RenamePolicy<'_>,
    ignore: &CompiledIgnoreRules,
    other_roots: &[PathBuf],
    prefetched_exif: Option<(media::ExifData, Option<u64>, color::ExifColorSpace)>,
) -> Result<FileIndexOutcome> {
    let metadata =
        std::fs::metadata(path).with_context(|| format!("读取文件信息 {}", path.display()))?;
    let bytes = metadata.len();
    let (mtime, mtime_ns) = file_mtime(&metadata);
    let stored = db.stored_meta(path)?;
    let existed_before = stored.is_some();
    let stored_media = stored
        .as_ref()
        .filter(|meta| {
            meta.mtime == mtime
                && meta.bytes == bytes
                && meta.mtime_ns.is_none_or(|stored| stored == mtime_ns)
        })
        .and_then(|meta| {
            let thumb = (!meta.thumb.is_empty())
                .then(|| PathBuf::from(&meta.thumb))
                .filter(|thumb| thumb.exists())?;
            Some((meta.width, meta.height, thumb))
        });
    let reset_tag_attempts = stored.as_ref().is_none_or(|meta| {
        meta.mtime != mtime
            || meta.bytes != bytes
            || meta.mtime_ns.is_some_and(|stored| stored != mtime_ns)
    });
    let exif_done = stored
        .as_ref()
        .is_some_and(|meta| meta.exif_state == "done");
    let cache_current = stored.as_ref().is_some_and(|meta| {
        thumb_cache_current(meta, path, &state.cache_dir, mtime, mtime_ns, bytes)
    });
    if stored
        .as_ref()
        .is_some_and(|meta| meta.is_unchanged_at(mtime, mtime_ns, bytes))
        && exif_done
        && cache_current
    {
        if let Some(meta) = stored.as_ref()
            && meta.mtime_ns.is_none()
        {
            let _ = db.set_mtime_ns(path, mtime_ns);
        }
        return Ok(FileIndexOutcome::default());
    }

    let mut outcome = FileIndexOutcome::default();
    let hashes = stored
        .as_ref()
        .and_then(|meta| meta.content_if_current_at(mtime, mtime_ns, bytes));
    let hashes = match hashes {
        Some(hashes) => {
            outcome.hash_reused = true;
            hashes
        }
        None => {
            let started = Instant::now();
            let hashes = match media::hash_file(path) {
                Ok(hashes) => {
                    outcome.hash_computed = true;
                    hashes
                }
                Err(error) => {
                    outcome.hash_failed = true;
                    log::warn!("hash {}: {error:#}", path.display());
                    crate::media::ContentHashes {
                        decode_error: Some("无法读取图片内容".into()),
                        ..Default::default()
                    }
                }
            };
            outcome.hash_secs = started.elapsed().as_secs_f64();
            hashes
        }
    };
    // F-037 哈希粒度忽略：内容命中后不再入库，也不走重命名/缩略图。
    if ignore.hash_ignored(&hashes.sha1) {
        outcome.kind = IndexedFile::Ignored;
        return Ok(outcome);
    }
    // F-040：视频先探测时长/分辨率（失败不阻塞导入），再走 ffmpeg 首帧。
    let video_kind = crate::model::is_video(path);
    // 文件未变化且已落库过时长/编码时直接复用，避免每次扫描都为同一批视频启动 ffprobe。
    let cached_video = stored
        .as_ref()
        .filter(|meta| {
            video_kind
                && meta.mtime == mtime
                && meta.bytes == bytes
                && meta.mtime_ns.is_none_or(|stored| stored == mtime_ns)
        })
        .and_then(|meta| serde_json::from_str::<media::ExifData>(&meta.metadata_json).ok())
        .filter(|exif| exif.duration_secs.is_some() || !exif.codec.is_empty());
    let probe = if video_kind && cached_video.is_none() {
        ffmpeg::probe_media(path)
    } else {
        None
    };
    let (mut exif, captured_at, color_hint) = prefetched_exif.unwrap_or_else(|| {
        if video_kind {
            (
                media::ExifData::default(),
                None,
                color::ExifColorSpace::Unspecified,
            )
        } else {
            media::read_exif_with_color(path)
        }
    });
    if let Some(cached) = cached_video {
        exif = cached;
    } else if let Some(probe) = &probe {
        exif.duration_secs = probe.duration_secs;
        exif.codec = probe.codec.clone();
    }
    let metadata_json = serde_json::to_string(&exif).unwrap_or_else(|_| "{}".to_string());
    if !cache_current {
        // 同一秒同字节数的覆盖写入不会改变缓存键；先删旧 512/256 档强制重建。
        let expected = thumb_target(path, &state.cache_dir, mtime, bytes, exif.orientation);
        invalidate_thumb_cache(&expected);
        if let Some(meta) = stored.as_ref() {
            invalidate_thumb_cache(Path::new(&meta.thumb));
        }
    }
    let thumb_started = Instant::now();
    let thumbnail = ensure_thumb_with_hint(
        path,
        &state.cache_dir,
        mtime,
        bytes,
        exif.orientation,
        color_hint,
    );
    outcome.thumb_secs = thumb_started.elapsed().as_secs_f64();
    let stored_dimensions = stored_media
        .as_ref()
        .map(|(stored_width, stored_height, _)| (*stored_width, *stored_height));
    let (thumb, mut width, mut height) = match thumbnail {
        Ok(value) => value,
        Err(error) => {
            outcome.thumb_failed = true;
            // 缩略图失败仍保留哈希与 media_kind；已有尺寸时继续沿用，避免把记录清零。
            log::warn!("thumbnail {}: {error:#}", path.display());
            match stored_media {
                // 容错修复过的缩略图对 Rust 解码器仍不可读，同文件沿用已有缓存与尺寸。
                Some((width, height, thumb)) => (Some(thumb), width, height),
                None => (None, 0, 0),
            }
        }
    };
    if video_kind {
        // 视频尺寸只来自 ffprobe；没有 ffprobe 时沿用旧记录，绝不用 512 缩略图尺寸冒充原图。
        match &probe {
            Some(probe) if probe.width > 0 && probe.height > 0 => {
                width = probe.width;
                height = probe.height;
            }
            _ => {
                if (width == 0 || height == 0)
                    && let Some((stored_width, stored_height)) = stored_dimensions
                {
                    width = stored_width;
                    height = stored_height;
                }
            }
        }
    }
    if !existed_before && !hashes.sha1.is_empty() {
        let candidate = match rename {
            RenamePolicy::Disabled => None,
            RenamePolicy::Scan(files) => {
                match rename_candidate(db, folder_string, &hashes.sha1, path, files) {
                    Ok(candidate) => candidate,
                    Err(error) => {
                        log::warn!("rename lookup {}: {error:#}", path.display());
                        None
                    }
                }
            }
            RenamePolicy::MissingOnDisk => {
                match rename_candidate_missing(db, folder_string, &hashes.sha1, path) {
                    Ok(candidate) => candidate,
                    Err(error) => {
                        log::warn!("rename lookup {}: {error:#}", path.display());
                        None
                    }
                }
            }
        }
        .or_else(|| {
            if matches!(rename, RenamePolicy::Disabled) {
                None
            } else {
                cross_source_candidate(db, other_roots, &hashes.sha1, path)
            }
        });
        if let Some(old_path) = candidate {
            match db.move_asset_media(
                &old_path,
                path,
                folder_string,
                thumb.as_deref(),
                width,
                height,
                bytes,
                mtime,
                &hashes,
            ) {
                Ok(mut asset) => {
                    db.set_exif(path, captured_at, &metadata_json)?;
                    if let Some(thumb) = thumb.as_deref() {
                        db.record_thumb_source(thumb, path, mtime, bytes, exif.orientation)?;
                    }
                    asset.captured_at = captured_at;
                    asset.metadata_json = metadata_json;
                    {
                        let mut shared = state.shared.lock().unwrap();
                        shared.move_asset(&old_path, asset);
                        shared.clear_pending_cleanup_path(&old_path);
                    }
                    log::info!(
                        "renamed asset: {} -> {}",
                        old_path.display(),
                        path.display()
                    );
                    outcome.kind = IndexedFile::Renamed;
                    outcome.renamed_from = Some(old_path);
                    return Ok(outcome);
                }
                Err(error) => {
                    log::warn!(
                        "rename adopt {} -> {} failed: {error:#}; falling back to upsert",
                        old_path.display(),
                        path.display()
                    );
                }
            }
        }
    }
    // 同路径文件内容被替换时，旧自动标签/候选/评级/分组全部失效；人工标签与
    // 收藏/星级仍保留。哈希读取失败时保持保守，避免误清已有分析结果。
    let content_changed = existed_before
        && !hashes.sha1.is_empty()
        && stored.as_ref().and_then(|meta| meta.sha1.as_deref()) != Some(hashes.sha1.as_str());
    if content_changed {
        db.reset_asset_analysis(path)?;
    }
    let mut asset = db.upsert_meta_precise(
        folder_string,
        path,
        thumb.as_deref(),
        width,
        height,
        bytes,
        mtime,
        mtime_ns,
        &hashes,
        reset_tag_attempts,
    )?;
    db.set_exif(path, captured_at, &metadata_json)?;
    if let Some(thumb) = thumb.as_deref() {
        db.record_thumb_source(thumb, path, mtime, bytes, exif.orientation)?;
    }
    asset.captured_at = captured_at;
    asset.metadata_json = metadata_json;
    {
        let mut shared = state.shared.lock().unwrap();
        shared.upsert(asset);
    }
    outcome.kind = if existed_before {
        IndexedFile::Updated
    } else {
        IndexedFile::Imported
    };
    Ok(outcome)
}

pub(super) fn process_tag_queue(
    state: &Arc<AppState>,
    db: &Db,
    folder: &str,
    sidecar: &mut Sidecar,
    cancel: &Arc<AtomicBool>,
    stats: &mut ScanStats,
    total: usize,
    mut reporter: Option<&mut ScanProgressReporter>,
) -> Result<()> {
    let tag_start = Instant::now();
    if let Some(reporter) = reporter.as_deref_mut() {
        reporter.set_phase(ScanPhase::Tagging, total);
    }
    let mut done = 0usize;
    loop {
        if tag_queue_stopped(state, cancel) {
            break;
        }
        let jobs = db.claim_tag_jobs(folder, 4)?;
        if jobs.is_empty() {
            break;
        }
        let job_ids = jobs.iter().map(|job| job.id).collect::<Vec<_>>();
        // 认领与暂停在锁外有竞态；暂停/取消落在认领之后时立即归还，不浪费模型推理。
        if tag_queue_stopped(state, cancel) {
            db.release_tag_jobs(&job_ids)?;
            break;
        }
        {
            let counts = db.tag_job_counts(folder)?;
            let mut shared = state.shared.lock().unwrap();
            shared.set_queue_counts(counts.pending, counts.running, counts.error);
            shared.set_tag_progress(
                done,
                stats.tag_errors,
                total,
                tag_start.elapsed().as_secs_f64(),
            );
            if let Some(reporter) = reporter.as_deref_mut() {
                shared.scan_progress = reporter.snapshot(done);
            }
            set_status!(
                shared,
                "notice.tag_queue.progress",
                "打标中 {done}/{total} · 队列 {pending} · 失败 {failed}",
                done = done,
                total = total,
                pending = counts.pending,
                failed = counts.error
            );
        }
        let paths = jobs.iter().map(|job| job.path.clone()).collect::<Vec<_>>();
        let items = match sidecar.tag(&paths) {
            Ok(items) => items,
            Err(error) => {
                db.release_tag_jobs(&job_ids)?;
                let counts = db.tag_job_counts(folder)?;
                let mut shared = state.shared.lock().unwrap();
                shared.set_queue_counts(counts.pending, counts.running, counts.error);
                return Err(error).context("sidecar tag batch");
            }
        };
        let by_path = jobs
            .iter()
            .map(|job| (job.path.clone(), job.id))
            .collect::<HashMap<_, _>>();
        let mut handled = HashSet::new();
        for item in items {
            let path = PathBuf::from(&item.path);
            let job_id = by_path.get(&path).copied();
            if let Some(job_id) = job_id {
                handled.insert(job_id);
            }
            if item.ok {
                if let Some(detail) = &item.error_detail {
                    log::warn!("sidecar detail {}: {detail}", item.path);
                }
                let asset = {
                    let shared = state.shared.lock().unwrap();
                    let existing = shared
                        .assets
                        .read()
                        .unwrap()
                        .iter()
                        .find(|asset| asset.path == path)
                        .cloned();
                    existing.map(|mut asset| {
                        if asset.width == 0 {
                            asset.width = item.width.unwrap_or(0);
                            asset.height = item.height.unwrap_or(0);
                        }
                        asset.rating = item.rating.clone().unwrap_or_default();
                        asset.group = item.group.clone().unwrap_or_else(|| "未分类".to_string());
                        asset.tags = item.tags.clone().unwrap_or_default();
                        asset.tagged = true;
                        asset.tag_attempts = 0;
                        asset.error = None;
                        asset.damage = item.damage.clone();
                        asset
                    })
                };
                let Some(asset) = asset else {
                    if let Some(job_id) = job_id {
                        db.fail_tag_job(job_id, "asset not found")?;
                    }
                    stats.tag_errors += 1;
                    done += 1;
                    continue;
                };
                let mut stored = db.store_tag_result(&asset, item.candidates.as_deref())?;
                if stored.width == 0 && asset.width > 0 {
                    stored.width = asset.width;
                    stored.height = asset.height;
                }
                if let Some(job_id) = job_id {
                    db.complete_tag_job(job_id)?;
                }
                state.shared.lock().unwrap().upsert(stored);
                stats.tagged += 1;
            } else {
                let error = item
                    .error
                    .clone()
                    .unwrap_or_else(|| "sidecar image error".to_string());
                if let Some(detail) = &item.error_detail {
                    log::warn!("sidecar detail {}: {detail}", item.path);
                }
                let attempts = db.mark_error(&path, &error, item.damage.as_deref())?;
                if let Some(job_id) = job_id {
                    db.fail_tag_job(job_id, &error)?;
                }
                stats.tag_errors += 1;
                {
                    let mut shared = state.shared.lock().unwrap();
                    shared.tag_status.last_error = Some(error.clone());
                    shared.tag_status.last_error_path = Some(path.clone());
                }
                let updated = {
                    let shared = state.shared.lock().unwrap();
                    let mut asset = shared
                        .assets
                        .read()
                        .unwrap()
                        .iter()
                        .find(|asset| asset.path == path)
                        .cloned();
                    if let Some(asset) = asset.as_mut() {
                        asset.error = Some(error);
                        asset.damage = item.damage.clone();
                        asset.tag_attempts = attempts;
                    }
                    asset
                };
                if let Some(asset) = updated {
                    state.shared.lock().unwrap().upsert(asset);
                }
            }
            done += 1;
        }
        let unhandled = jobs
            .iter()
            .filter(|job| !handled.contains(&job.id))
            .map(|job| job.id)
            .collect::<Vec<_>>();
        if !unhandled.is_empty() {
            log::warn!(
                "{} tag jobs returned no result; requeueing",
                unhandled.len()
            );
            db.release_tag_jobs(&unhandled)?;
        }
        let counts = db.tag_job_counts(folder)?;
        let mut shared = state.shared.lock().unwrap();
        shared.set_queue_counts(counts.pending, counts.running, counts.error);
        set_status!(
            shared,
            "notice.tag_queue.progress",
            "打标中 {done}/{total} · 队列 {pending} · 失败 {failed}",
            done = done,
            total = total,
            pending = counts.pending,
            failed = counts.error
        );
    }
    stats.tag_secs = tag_start.elapsed().as_secs_f64();

    let counts = db.tag_job_counts(folder)?;
    let mut shared = state.shared.lock().unwrap();
    shared.set_queue_counts(counts.pending, counts.running, counts.error);
    shared.set_tag_progress(
        done,
        stats.tag_errors,
        total,
        tag_start.elapsed().as_secs_f64(),
    );
    if let Some(reporter) = reporter {
        shared.scan_progress = reporter.snapshot(done);
    }
    shared.sort_assets();
    if cancel.load(Ordering::SeqCst) || shared.tag_status.cancelling {
        shared.tag_status.cancelling = false;
        set_status!(
            shared,
            "notice.tag_queue.cancelled",
            "已取消 · 已完成 {done}/{total} · 队列 {pending} 张未处理",
            done = done,
            total = total,
            pending = counts.pending
        );
    } else if shared.tag_status.paused {
        set_status!(
            shared,
            "notice.tag_queue.paused_queue",
            "打标已暂停 · 队列 {pending} 张待处理 · {failed} 个失败",
            pending = counts.pending,
            failed = counts.error
        );
    } else if counts.pending > 0 {
        set_status!(
            shared,
            "notice.tag_queue.paused_pending",
            "打标暂停 · 队列 {pending} 张待处理 · {failed} 个失败",
            pending = counts.pending,
            failed = counts.error
        );
    } else if counts.error > 0 {
        set_status!(
            shared,
            "notice.scan.complete_errors_simple",
            "完成 · {total} 张图片 · {failed} 个失败待处理",
            total = shared.counts.total(),
            failed = counts.error
        );
    } else {
        set_status!(
            shared,
            "notice.tag_queue.complete",
            "完成 · {total} 张图片已打标",
            total = shared.counts.total()
        );
    }
    shared.scanning = false;
    Ok(())
}

/// 扫描取消、队列暂停与取消任一成立时停止认领新 job；当前批结果仍会落库。
pub(super) fn tag_queue_stopped(state: &Arc<AppState>, cancel: &Arc<AtomicBool>) -> bool {
    if cancel.load(Ordering::SeqCst) {
        return true;
    }
    let shared = state.shared.lock().unwrap();
    shared.tag_status.paused || shared.tag_status.cancelling
}

/// 暂停后“继续”使用的独立 worker：复用 jobs 队列，不重新扫描磁盘。
pub(super) fn run_tag_worker(state: &Arc<AppState>) -> Result<()> {
    let db = Db::open(&state.db_path)?;
    let roots = state.root_strings();
    if roots.is_empty() {
        let mut shared = state.shared.lock().unwrap();
        set_status!(shared, "notice.tag_queue.no_sources", "没有可打标的来源");
        shared.revision = shared.revision.wrapping_add(1);
        return Ok(());
    }
    for root in &roots {
        db.recover_tag_jobs()?;
        db.enqueue_tag_jobs(root)?;
    }
    let mut total = 0;
    for root in &roots {
        total += db.tag_job_counts(root)?.pending;
    }
    {
        let mut shared = state.shared.lock().unwrap();
        shared.tag_status.total = total;
        shared.tag_status.completed = 0;
        shared.tag_status.failed = 0;
        shared.tag_status.cancelling = false;
        shared
            .tag_status
            .message
            .get_or_insert_with(|| "打标队列运行中".into());
        shared.revision = shared.revision.wrapping_add(1);
    }
    if total == 0 {
        let mut shared = state.shared.lock().unwrap();
        set_status!(shared, "notice.tag_queue.no_jobs", "没有待打标任务");
        shared.revision = shared.revision.wrapping_add(1);
        return Ok(());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    if tag_queue_stopped(state, &cancel) {
        return Ok(());
    }

    let (mut sidecar, ready) = Sidecar::spawn()?;
    if let Err(error) = db.seed_category_thresholds(&ready.thresholds) {
        log::warn!("seed category thresholds: {error:#}");
    }
    let device_label = if ready.half {
        format!("{} · FP16", ready.device)
    } else {
        ready.device.clone()
    };
    {
        let mut shared = state.shared.lock().unwrap();
        shared.set_tag_device(&ready.device);
        shared.sidecar_device = Some(device_label.clone());
        shared.tag_status.last_error = None;
        shared.tag_status.last_error_path = None;
    }
    if !ready.device.to_ascii_lowercase().contains("cuda") && !state.allow_cpu_tagging() {
        let mut shared = state.shared.lock().unwrap();
        shared.pause_tag_queue();
        set_status!(
            shared,
            "notice.tag_queue.gpu_unavailable_worker",
            "GPU 不可用（{device}）· 已暂停打标；允许 CPU 慢速打标后可继续",
            device = device_label
        );
        shared.revision = shared.revision.wrapping_add(1);
        return Ok(());
    }

    let mut stats = ScanStats::default();
    for root in &roots {
        if tag_queue_stopped(state, &cancel) {
            break;
        }
        let pending = db.tag_job_counts(root)?.pending;
        if pending == 0 {
            continue;
        }
        process_tag_queue(
            state,
            &db,
            root,
            &mut sidecar,
            &cancel,
            &mut stats,
            pending,
            None,
        )?;
    }
    Ok(())
}

#[derive(Deserialize)]
pub(super) struct ModelConfig {
    tags: Vec<String>,
    #[serde(default)]
    tags_split: Vec<(String, usize)>,
}

/// 把模型词表灌进 tags 表，补全与类别筛选才能在未打标的标签上工作。
pub(super) fn import_vocabulary(db: &Db) -> Result<()> {
    let config_path = crate::sidecar::model_dir().join("config.json");
    let bytes =
        std::fs::read(&config_path).with_context(|| format!("read {}", config_path.display()))?;
    let config: ModelConfig = serde_json::from_slice(&bytes)
        .with_context(|| format!("parse {}", config_path.display()))?;
    let marker = format!(
        "{}:{}",
        config.tags.len(),
        config
            .tags_split
            .iter()
            .map(|(category, count)| format!("{category}-{count}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    if db.setting("tags.vocab_marker").ok().flatten().as_deref() == Some(marker.as_str()) {
        return Ok(());
    }
    let mut categories = vec![String::new(); config.tags.len()];
    let mut start = 0;
    for (category, count) in &config.tags_split {
        let end = (start + count).min(categories.len());
        for slot in &mut categories[start..end] {
            *slot = category.clone();
        }
        start = end;
    }
    let entries = config
        .tags
        .iter()
        .enumerate()
        .map(|(index, name)| (name.clone(), categories[index].clone(), index as u32))
        .collect::<Vec<_>>();
    let inserted = db.import_vocabulary(&entries)?;
    db.set_setting("tags.vocab_marker", &marker)?;
    log::info!(
        "imported vocabulary: {} tags, {} new",
        entries.len(),
        inserted
    );
    Ok(())
}

pub(super) fn backfill_vocab(db: &Db) -> Result<()> {
    let missing = db.tags_missing_vocab()?;
    if missing.is_empty() {
        return Ok(());
    }
    let config_path = crate::sidecar::model_dir().join("config.json");
    let bytes =
        std::fs::read(&config_path).with_context(|| format!("read {}", config_path.display()))?;
    let config: ModelConfig = serde_json::from_slice(&bytes)
        .with_context(|| format!("parse {}", config_path.display()))?;
    let index = config
        .tags
        .iter()
        .enumerate()
        .map(|(index, tag)| (tag.as_str(), index as u32))
        .collect::<HashMap<_, _>>();
    let mappings = missing
        .iter()
        .filter_map(|name| index.get(name.as_str()).map(|index| (name.clone(), *index)))
        .collect::<Vec<_>>();
    if mappings.is_empty() {
        return Ok(());
    }
    db.set_vocab_indices(&mappings)?;
    log::info!("backfilled vocab_index for {} tags", mappings.len());
    Ok(())
}

pub(super) fn absolute(path: PathBuf) -> PathBuf {
    std::path::absolute(&path).unwrap_or(path)
}

/// 文件修改时间：秒 + 亚秒纳秒。旧库/远端没有纳秒时按 0 处理。
pub(super) fn file_mtime(metadata: &std::fs::Metadata) -> (u64, u32) {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| (duration.as_secs(), duration.subsec_nanos()))
        .unwrap_or((0, 0))
}

/// 保护项输入归一化：glob 保留原样（相对 glob 由匹配器补 `**/`），
/// 普通路径必须是已存在的文件夹并转成绝对路径。
pub(super) fn normalize_protected_entry(entry: &str) -> Result<PathBuf> {
    let entry = entry.trim();
    if entry.is_empty() {
        bail!("保护项不能为空");
    }
    let path = PathBuf::from(entry);
    validate_protected_entry(&path)?;
    if is_glob_pattern(entry) {
        Ok(path)
    } else {
        let path = absolute(path);
        if !path.is_dir() {
            bail!("保护路径必须是文件夹，或使用 * ? [ ] {{ }} 通配符: {entry}");
        }
        Ok(path)
    }
}

pub(super) fn validate_under_roots(roots: &[PathBuf], paths: &[PathBuf]) -> Result<()> {
    // 根目录先规范化一次：既解析符号链接，也统一 Windows 的 verbatim 前缀。
    let roots: Vec<PathBuf> = roots.iter().map(|root| resolve_for_compare(root)).collect();
    for path in paths {
        if !path.is_absolute() {
            bail!("拒绝处理相对路径: {}", path.display());
        }
        if path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            bail!("拒绝处理包含 .. 的路径: {}", path.display());
        }
        let resolved = resolve_for_compare(path);
        if !roots.iter().any(|root| path_is_under(&resolved, root)) {
            bail!("拒绝处理当前图库之外的文件: {}", path.display());
        }
    }
    Ok(())
}

/// 尽量解析成真实路径；叶子不存在时规范化父目录再拼回文件名，
/// 这样 `root/link-out/new-file` 也会按链接目标比较。
fn resolve_for_compare(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(parent) = parent.canonicalize()
    {
        return parent.join(name);
    }
    path.to_path_buf()
}

#[cfg(windows)]
fn path_is_under(path: &Path, root: &Path) -> bool {
    // Windows 文件系统大小写不敏感；按组件比较，避免 `C:\lib2` 匹配 `C:\lib`。
    let mut path = path.components();
    for component in root.components() {
        let Some(candidate) = path.next() else {
            return false;
        };
        if !candidate
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&component.as_os_str().to_string_lossy())
        {
            return false;
        }
    }
    true
}

#[cfg(not(windows))]
fn path_is_under(path: &Path, root: &Path) -> bool {
    path.starts_with(root)
}

/// 只读来源（Immich/WebDAV/本地只读）不能删除/移动/回收；与保护路径共用匹配器。
pub(super) fn reject_read_only_assets(
    paths: &[PathBuf],
    protected: &ProtectedMatcher,
    action: &str,
) -> Result<()> {
    for path in paths {
        match protected.read_only_kind(path) {
            Some(SourceKind::Local) => bail!("本地只读来源的资产不能{action}: {}", path.display()),
            Some(kind) => bail!("{kind} 只读来源的资产不能{action}: {}", path.display()),
            None => {}
        }
    }
    Ok(())
}

/// 本地 roots 在前，远端来源 locator 在后；供初始化时一次加载全库。
pub(super) fn folders_with_remote(roots: &[String], sources: &[SourceInfo]) -> Vec<String> {
    let mut folders = roots.to_vec();
    for source in sources.iter().filter(|source| source.is_remote()) {
        if !source.locator.is_empty() && !folders.contains(&source.locator) {
            folders.push(source.locator.clone());
        }
    }
    folders
}

/// 启动时把已存在的小档直接挂到资产上，省掉一次生成与等待。
pub(super) fn load_tile_thumbs(mut assets: Vec<Asset>) -> Vec<Asset> {
    for asset in &mut assets {
        if let Some(thumb) = &asset.thumb {
            let tile = tile_thumb_path(thumb);
            if tile.exists() {
                asset.tile_thumb = Some(tile);
            }
        }
    }
    assets
}

/// 网格用小档缩略图路径：与 512 档同目录同前缀，只加 `-t256`。
pub(super) fn tile_thumb_path(thumb: &Path) -> PathBuf {
    let stem = thumb
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    thumb.with_file_name(format!("{stem}-t256.jpg"))
}

/// 从已有的 512 档再缩到 256；失败时返回 None，网格回退 512 档。
/// 缓存预算淘汰删掉缩略图后，下一次滚动到该图时按需重建。
pub fn rebuild_missing_thumb(db_path: &Path, cache_dir: &Path, thumb_path: &Path) -> bool {
    if thumb_path.exists() {
        return true;
    }
    let Some(name) = thumb_path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
    else {
        return false;
    };
    if let Some(stem) = name.strip_suffix("-t256.jpg") {
        let base = thumb_path.with_file_name(format!("{stem}.jpg"));
        if base.exists() {
            return ensure_tile_thumb(&base).is_some();
        }
        let Ok(db) = Db::open(db_path) else {
            return false;
        };
        let Ok(Some(source)) = db.thumb_source(&base) else {
            return false;
        };
        let Ok((Some(generated), _, _)) = ensure_thumb(
            &source.path,
            cache_dir,
            source.mtime,
            source.bytes,
            source.orientation,
        ) else {
            return false;
        };
        if generated != base {
            let _ = std::fs::copy(&generated, &base);
        }
        return ensure_tile_thumb(&base).is_some();
    }
    let Ok(db) = Db::open(db_path) else {
        return false;
    };
    let Ok(Some(source)) = db.thumb_source(thumb_path) else {
        return false;
    };
    let Ok((Some(generated), _, _)) = ensure_thumb(
        &source.path,
        cache_dir,
        source.mtime,
        source.bytes,
        source.orientation,
    ) else {
        return false;
    };
    if generated != thumb_path {
        let _ = std::fs::copy(&generated, thumb_path);
    }
    let _ = ensure_tile_thumb(thumb_path);
    true
}

pub(super) fn ensure_tile_thumb(thumb: &Path) -> Option<PathBuf> {
    let target = tile_thumb_path(thumb);
    if target.exists() {
        return Some(target);
    }
    let image = image::ImageReader::open(thumb)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    image.thumbnail(256, 256).save(&target).ok()?;
    Some(target)
}

/// 补齐网格小档。图片 IO 全部在锁外，每批写回一次并 bump revision，
/// 这样首屏能在几百毫秒内切到小档，其余边滚边补。
pub(super) fn backfill_tile_thumbs(state: &Arc<AppState>, cancel: &AtomicBool) {
    let started = Instant::now();
    let pending = {
        let shared = state.shared.lock().unwrap();
        let assets = shared.assets.read().unwrap();
        assets
            .iter()
            .enumerate()
            .filter_map(|(index, asset)| match (&asset.thumb, &asset.tile_thumb) {
                (Some(thumb), None) => Some((index, thumb.clone())),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    if pending.is_empty() {
        return;
    }
    let mut filled = 0usize;
    let mut failed = 0usize;
    for batch in pending.chunks(256) {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let done = batch
            .iter()
            .filter_map(|(index, thumb)| ensure_tile_thumb(thumb).map(|tile| (*index, tile)))
            .collect::<Vec<_>>();
        failed += batch.len() - done.len();
        filled += done.len();
        let mut shared = state.shared.lock().unwrap();
        {
            let mut assets = shared.assets.write().unwrap();
            for (index, tile) in done {
                if let Some(asset) = assets.get_mut(index) {
                    asset.tile_thumb = Some(tile);
                }
            }
        }
        shared.revision = shared.revision.wrapping_add(1);
    }
    log::info!(
        "tile tier: pending={} filled={} failed={} secs={:.2}",
        pending.len(),
        filled,
        failed,
        started.elapsed().as_secs_f64()
    );
}

/// 缩略图缓存键版本。
///
/// - v3：旧版（未做颜色管理）。
/// - v4：F-064 起，带非 sRGB ICC / EXIF 色彩空间的图片会先转换到 sRGB 再编码；
///   无 ICC 或 sRGB ICC 的图片仍保持原有字节路径。
///
/// 迁移：v3 文件名哈希与 v4 不同，`thumb_cache_current` 只认精确路径，因此旧
/// 缩略图绝不会被当成新缓存复用；下一次扫描会按当前版本重建一次（与历史上
/// v2→v3 的做法相同）。旧 v3 文件留在目录里，继续由原有 10 GiB 预算/清理逻辑
/// 淘汰，不新增也不改变清理语义。查看器的 sRGB 预览另用 `thumbs/previews/`，
/// 不计入缩略图预算。
pub(crate) const THUMB_CACHE_VERSION: &str = "v4";

pub(crate) fn thumb_target(
    path: &Path,
    cache_dir: &Path,
    mtime: u64,
    bytes: u64,
    orientation: u8,
) -> PathBuf {
    let mut key = format!(
        "{}-{}-{}-{}-{}",
        THUMB_CACHE_VERSION,
        crate::path_key::encode(path),
        mtime,
        bytes,
        path.extension()
            .map(|ext| ext.to_string_lossy())
            .unwrap_or_default()
    );
    // 方向 1 沿用旧键，升级后无需为绝大多数照片重做缩略图。
    if orientation != 1 {
        key.push_str(&format!("-o{orientation}"));
    }
    let hash = blake3::hash(key.as_bytes()).to_hex();
    cache_dir.join(format!("{}.jpg", &hash.as_str()[..24]))
}

pub(super) fn ensure_thumb(
    path: &Path,
    cache_dir: &Path,
    mtime: u64,
    bytes: u64,
    orientation: u8,
) -> Result<(Option<PathBuf>, u32, u32)> {
    ensure_thumb_with_hint(
        path,
        cache_dir,
        mtime,
        bytes,
        orientation,
        color::ExifColorSpace::Unspecified,
    )
}

pub(super) fn ensure_thumb_with_hint(
    path: &Path,
    cache_dir: &Path,
    mtime: u64,
    bytes: u64,
    orientation: u8,
    color_hint: color::ExifColorSpace,
) -> Result<(Option<PathBuf>, u32, u32)> {
    std::fs::create_dir_all(cache_dir)?;
    let target = thumb_target(path, cache_dir, mtime, bytes, orientation);

    // F-040：视频首帧走 ffmpeg（`-map 0:v -frames:v 1`），不进入 image 解码/pHash。
    // 尺寸由调用方用 ffprobe 覆盖，这里对视频返回 (0, 0)。
    if crate::model::is_video(path) {
        if target.exists() && ffmpeg::validate_thumbnail(&target) {
            return Ok((Some(target), 0, 0));
        }
        let _ = std::fs::remove_file(&target);
        let outcome = ffmpeg::generate_thumbnails(
            &[ThumbJob {
                source: path.to_path_buf(),
                target: target.clone(),
                alpha: false,
            }],
            &AtomicBool::new(false),
            &|_, _| {},
        );
        if outcome.generated == 1 && target.exists() {
            return Ok((Some(target), 0, 0));
        }
        return Err(anyhow::anyhow!(
            "无法生成视频首帧缩略图（需要 FFmpeg）：{}",
            path.display()
        ));
    }

    if target.exists() {
        let cached = image::ImageReader::open(&target)
            .ok()
            .and_then(|reader| reader.with_guessed_format().ok())
            .and_then(|reader| reader.into_dimensions().ok())
            .filter(|(width, height)| *width > 0 && *height > 0);
        if let Some((thumb_width, thumb_height)) = cached {
            match image::ImageReader::open(path)
                .ok()
                .and_then(|reader| reader.with_guessed_format().ok())
                .and_then(|reader| reader.into_dimensions().ok())
            {
                Some((mut width, mut height)) => {
                    if (5..=8).contains(&orientation) {
                        std::mem::swap(&mut width, &mut height);
                    }
                    return Ok((Some(target), width, height));
                }
                // FFmpeg can decode formats the image crate only writes; the
                // generated cache is already rotated and sized.
                None => {
                    if let Some((mut width, mut height)) = media::fallback_dimensions(path) {
                        if (5..=8).contains(&orientation) {
                            std::mem::swap(&mut width, &mut height);
                        }
                        return Ok((Some(target), width, height));
                    }
                    return Ok((Some(target), thumb_width, thumb_height));
                }
            }
        }
        let _ = std::fs::remove_file(&target);
    }

    let decoded = color::decode_with_hint(path, color_hint);
    let (mut image, color_profile) = match decoded {
        Ok(decoded) => (decoded.image, decoded.profile),
        Err(error) => {
            // `image` 0.25 has no AVIF/PSD decoder. The scan prefetch normally
            // fills the cache; watch events and evicted thumbnails arrive here
            // without one, so let ffmpeg generate the 512 copy on demand.
            if crate::model::is_ffmpeg_only(path)
                && let Some((mut width, mut height)) = media::fallback_dimensions(path)
            {
                let outcome = ffmpeg::generate_thumbnails(
                    &[ThumbJob {
                        source: path.to_path_buf(),
                        target: target.clone(),
                        alpha: ffmpeg::alpha_source(path),
                    }],
                    &AtomicBool::new(false),
                    &|_, _| {},
                );
                if outcome.generated == 1 && target.exists() {
                    // F-064：ffmpeg 缩放不处理 ICC；能读到源色彩空间时补一次转换。
                    let profile = color::source_profile_with_hint(path, color_hint);
                    if profile.needs_conversion()
                        && let Err(error) = color::convert_file_to_srgb(&target, &profile)
                    {
                        log::warn!(
                            "color-manage thumbnail {}: {error:#}; keeping untagged cache",
                            target.display()
                        );
                    }
                    if (5..=8).contains(&orientation) {
                        std::mem::swap(&mut width, &mut height);
                    }
                    return Ok((Some(target), width, height));
                }
            }
            return Err(error).with_context(|| format!("decode {}", path.display()));
        }
    };
    if let Some(orientation) = image::metadata::Orientation::from_exif(orientation) {
        image.apply_orientation(orientation);
    }
    let (width, height) = (image.width(), image.height());
    let rgba = image.thumbnail(512, 512).to_rgba8();
    let (thumb_width, thumb_height) = rgba.dimensions();
    let mut rgb = RgbImage::new(thumb_width, thumb_height);
    for (source, target_pixel) in rgba.pixels().zip(rgb.pixels_mut()) {
        let alpha = source[3] as u32;
        let inverse = 255 - alpha;
        *target_pixel = Rgb([
            ((source[0] as u32 * alpha + 255 * inverse) / 255) as u8,
            ((source[1] as u32 * alpha + 255 * inverse) / 255) as u8,
            ((source[2] as u32 * alpha + 255 * inverse) / 255) as u8,
        ]);
    }
    // F-064：缩略图缩放完成后再转色，转换成本固定在 512 档，与查看器用的
    // 同一套 lcms2 sRGB 目标保持一致。无 ICC / sRGB 时这里是零拷贝直通。
    let rgb = color::convert_rgb8(rgb, &color_profile);
    image::DynamicImage::ImageRgb8(rgb).save_with_format(&target, ImageFormat::Jpeg)?;
    Ok((Some(target), width, height))
}
