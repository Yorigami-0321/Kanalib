use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use image::{ImageFormat, Rgb, RgbImage};
use serde::Deserialize;

use crate::backup::{self, BackupPlan, BackupStatus};
use crate::color;
use crate::db::{Db, JobCounts, SearchPage, SearchPageRequest, StoredMeta};
use crate::dedup::{
    DEFAULT_SIMILAR_THRESHOLD, DuplicateReview, GroupKind, ProtectedMatcher, ProtectedPreview,
    ReviewState, clamp_similar_threshold, is_glob_pattern, protected_entries_equal,
    validate_protected_entry,
};
use crate::ffmpeg::{self, ThumbJob};
use crate::media;
use crate::model::{
    Asset, Collection, CountAccumulator, ExcludedAssetAction, Filter, PendingCleanup, RetagSummary,
    SavedSearch, SavedSearchView, ScanCounts, ScanFilterApply, ScanFilterConfig, ScanFilterImpact,
    ScanPhase, ScanProgress, ScanSummary, Shared, SimilarQueryResult, SimilarThresholdPreview,
    SourceScanStatus, StatusMessage, TagCandidateReview, TagHit, TagJobError, TagQueueStatus,
    TagRecomputeSummary, TagReviewState, TagSummary, TagThresholds, normalize_tag_name,
};
use crate::scan_filter::{self, CompiledIgnoreRules, IgnoreRules, ScanFilterPreview};
use crate::sidecar::{Sidecar, project_root, repair_file};
use crate::sources::{
    Credentials, ImmichConfig, ImmichSource, Source, SourceError, SourceInfo, SourceKind,
    SourceStatus, SourceSyncContext, SourceSyncReport, WebDavConfig, WebDavSource, is_remote_path,
    read_only_local_roots, source_infos,
};
use crate::undo::{UndoAction, UndoEntry, UndoOutcome, UndoStack};
use crate::watch;

/// 结构化状态写入：格式化中文回退文本，同时把命名参数交给 UI 目录。
///
/// 只允许通过它写 `shared.status`；`check_ui_invariants.py` 会拦截裸赋值。
macro_rules! set_status {
    ($shared:expr, $key:literal, $fmt:literal $(, $name:ident = $value:expr)* $(,)?) => {{
        $(let $name = $value;)*
        let text = format!($fmt $(, $name = $name)*);
        let args = vec![$((stringify!($name), format!("{}", $name))),*];
        $shared.set_status($key, text, args);
    }};
}
pub(crate) use set_status;

#[derive(Clone, Copy, Debug, Default)]
pub struct TrashSummary {
    pub groups: usize,
    pub assets: usize,
    pub failed: usize,
    pub protected_skipped: usize,
}

#[derive(Clone, Debug, Default)]
pub struct CacheStats {
    pub files: usize,
    pub bytes: u64,
    pub orphan_files: usize,
    pub orphan_bytes: u64,
}

pub struct AppState {
    pub shared: Mutex<Shared>,
    cancel: Mutex<Option<Arc<AtomicBool>>>,
    similar_scan_id: Mutex<u64>,
    /// 每个来源一个防抖监听器；清空即停止监听。
    watchers: Mutex<HashMap<PathBuf, watch::WatchHandle>>,
    /// 离线来源的监听重试开关；None 表示重试线程未运行。
    watch_retry: Mutex<Option<Arc<AtomicBool>>>,
    /// 自身弱引用；`add_roots`/`remove_root` 只有 `&self`，启动监听时需要升级为 Arc。
    self_ref: Mutex<Weak<AppState>>,
    /// 是否允许启动文件监听（headless / KANALIB_DISABLE_WATCH 或测试时为 false）。
    watch_allowed: bool,
    /// 扫描期间收到的监听事件；扫描结束后补一次全量扫描，避免变化被静默丢弃。
    watch_dirty: AtomicBool,
    /// 独立打标 worker（暂停后继续）是否在运行；与扫描线程互斥使用。
    tag_worker: Mutex<bool>,
    /// 备份/恢复串行锁；同一时刻只允许一个备份或恢复准备。
    backup_lock: Mutex<()>,
    /// 自动备份调度线程的停止开关；None 表示线程未启动。
    backup_scheduler: Mutex<Option<Arc<AtomicBool>>>,
    /// 备份运行时快照；UI 通过 [`AppState::backup_status`] 只读。
    backup_runtime: Mutex<BackupStatus>,
    /// 会话内撤销栈；只在内存，不跨重启持久化。
    undo: Mutex<UndoStack>,
    /// 来源凭据（API key 只在 Windows Credential Manager / 注入后端）。
    credentials: Credentials,
    db_path: PathBuf,
    cache_dir: PathBuf,
}

impl Drop for AppState {
    fn drop(&mut self) {
        // 通知调度线程退出；线程只持 Weak，实际退出最长约 1 秒。
        if let Ok(mut guard) = self.backup_scheduler.lock()
            && let Some(stop) = guard.take()
        {
            stop.store(true, Ordering::SeqCst);
        }
    }
}

impl AppState {
    pub fn new(folder: Option<PathBuf>) -> Arc<Self> {
        let watch_allowed = std::env::var_os("KANALIB_HEADLESS").is_none()
            && std::env::var_os("KANALIB_DISABLE_WATCH").is_none();
        let state = Self::open(project_root(), folder, watch_allowed);
        // 自动备份只在正常 GUI 进程启动；headless/测试不拉起后台线程。
        if watch_allowed && std::env::var_os("KANALIB_DISABLE_BACKUP_SCHEDULER").is_none() {
            state.start_backup_scheduler();
        }
        state
    }

    /// 打开指定数据根目录；测试与 headless 复用同一套初始化逻辑。
    fn open(data_root: PathBuf, folder: Option<PathBuf>, watch_allowed: bool) -> Arc<Self> {
        Self::open_with_credentials(data_root, folder, watch_allowed, Credentials::system())
    }

    fn open_with_credentials(
        data_root: PathBuf,
        folder: Option<PathBuf>,
        watch_allowed: bool,
        credentials: Credentials,
    ) -> Arc<Self> {
        let data_dir = data_root.join(".kanalib");
        let db_path = data_dir.join("kanalib.db");
        let cache_dir = data_dir.join("thumbs");
        let _ = std::fs::create_dir_all(&cache_dir);
        // 恢复请求在打开任何数据库连接之前应用；失败会回滚到当前库。
        let (restored_notice, restore_error) = match backup::apply_pending_restore(&data_dir) {
            Ok(Some(applied)) => {
                log::warn!(
                    "pending restore applied from {} (safety: {:?})",
                    applied.candidate.display(),
                    applied.safety_backup
                );
                let path = applied.candidate.display().to_string();
                (
                    Some(StatusMessage::keyed(
                        "notice.library.restore_applied",
                        format!("已应用备份 {path} · 请检查图库"),
                        vec![("path", path.clone())],
                    )),
                    None,
                )
            }
            Ok(None) => (None, None),
            Err(error) => {
                log::error!("apply pending restore: {error:#}");
                (None, Some(format!("应用待恢复备份失败：{error:#}")))
            }
        };
        let initial_folder = folder.map(absolute);
        let (
            roots,
            sources,
            assets,
            reviews,
            similar_threshold,
            protected_paths,
            read_only_roots,
            queue_counts,
            saved_searches,
            blocked_tags,
        ) = match Db::open(&db_path) {
            Ok(db) => {
                if let Err(error) = import_vocabulary(&db) {
                    log::warn!("vocab import: {error:#}");
                }
                if let Err(error) = backfill_vocab(&db) {
                    log::warn!("vocab backfill: {error:#}");
                }
                let saved_roots = db.setting("library.local_roots").ok().flatten();
                let mut roots = match saved_roots.as_deref() {
                    Some(value) => serde_json::from_str::<Vec<String>>(value)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|path| absolute(PathBuf::from(path)))
                        .collect::<Vec<_>>(),
                    None => initial_folder.clone().into_iter().collect(),
                };
                let mut seen = HashSet::new();
                roots.retain(|root| seen.insert(root.clone()));
                if saved_roots.is_none() {
                    let values = roots
                        .iter()
                        .map(|root| root.to_string_lossy().to_string())
                        .collect::<Vec<_>>();
                    if let Err(error) = db.set_setting(
                        "library.local_roots",
                        &serde_json::to_string(&values).unwrap_or_default(),
                    ) {
                        log::warn!("save local roots: {error:#}");
                    }
                }
                let root_strings = roots
                    .iter()
                    .map(|root| root.to_string_lossy().to_string())
                    .collect::<Vec<_>>();
                let source_records = db.list_sources().unwrap_or_else(|error| {
                    log::warn!("load sources: {error:#}");
                    Vec::new()
                });
                let sources = source_infos(&roots, &source_records);
                let read_only_roots = read_only_local_roots(&roots, &source_records);
                let folders = folders_with_remote(&root_strings, &sources);
                let assets = load_tile_thumbs(match db.load_library(&folders) {
                    Ok(assets) => assets,
                    Err(error) => {
                        log::error!("load assets: {error:#}");
                        Vec::new()
                    }
                });
                let reviews = match db.load_duplicate_reviews() {
                    Ok(reviews) => reviews,
                    Err(error) => {
                        log::warn!("load duplicate reviews: {error:#}");
                        Default::default()
                    }
                };
                let threshold = db
                    .setting("dedup.similar_threshold")
                    .ok()
                    .flatten()
                    .and_then(|value| value.parse::<u8>().ok())
                    .map(clamp_similar_threshold)
                    .unwrap_or(DEFAULT_SIMILAR_THRESHOLD);
                let protected_paths = db
                    .setting("dedup.protected_paths")
                    .ok()
                    .flatten()
                    .and_then(|value| serde_json::from_str::<Vec<String>>(&value).ok())
                    .unwrap_or_default()
                    .into_iter()
                    .map(|value| crate::path_key::decode(&value))
                    .collect::<Vec<_>>();
                if let Err(error) = db.recover_tag_jobs() {
                    log::warn!("recover tag jobs: {error:#}");
                }
                let mut queue_counts = JobCounts::default();
                for root in &root_strings {
                    if let Err(error) = db.enqueue_tag_jobs(root) {
                        log::warn!("enqueue tag jobs for {root}: {error:#}");
                    }
                    if let Ok(counts) = db.tag_job_counts(root) {
                        queue_counts.pending += counts.pending;
                        queue_counts.running += counts.running;
                        queue_counts.error += counts.error;
                    }
                }
                let saved_searches = db.load_saved_searches().unwrap_or_else(|error| {
                    log::warn!("load saved searches: {error:#}");
                    Vec::new()
                });
                let blocked_tags = db
                    .setting("tags.blocked")
                    .ok()
                    .flatten()
                    .and_then(|value| serde_json::from_str::<Vec<String>>(&value).ok())
                    .unwrap_or_default();
                (
                    roots,
                    sources,
                    assets,
                    reviews,
                    threshold,
                    protected_paths,
                    read_only_roots,
                    queue_counts,
                    saved_searches,
                    blocked_tags,
                )
            }
            Err(error) => {
                log::error!("open database: {error:#}");
                let roots = initial_folder.into_iter().collect::<Vec<_>>();
                let sources = source_infos(&roots, &[]);
                (
                    roots,
                    sources,
                    Vec::new(),
                    Default::default(),
                    DEFAULT_SIMILAR_THRESHOLD,
                    Vec::new(),
                    Vec::new(),
                    JobCounts::default(),
                    Vec::new(),
                    Vec::new(),
                )
            }
        };
        let mut shared = Shared::new(
            roots,
            assets,
            reviews,
            similar_threshold,
            protected_paths,
            read_only_roots,
        );
        shared.sources = sources;
        if let Some(notice) = &restored_notice {
            shared.set_status_message(notice.clone());
        }
        shared.saved_searches = saved_searches;
        shared.blocked_tags = blocked_tags.into_iter().collect();
        shared.tag_aliases = Db::open(&db_path)
            .ok()
            .and_then(|db| db.load_tag_aliases().ok())
            .unwrap_or_default();
        shared.source_aliases = Db::open(&db_path)
            .ok()
            .and_then(|db| db.setting("library.source_aliases").ok().flatten())
            .and_then(|value| serde_json::from_str::<HashMap<String, String>>(&value).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|(path, alias)| (absolute(PathBuf::from(path)), alias))
            .collect();
        shared.scan_filters = Db::open(&db_path)
            .ok()
            .and_then(|db| scan_filter::load_filters(&db).ok())
            .unwrap_or_default();
        shared.ignore_rules = Db::open(&db_path)
            .ok()
            .and_then(|db| scan_filter::load_ignore_rules(&db).ok())
            .unwrap_or_default();
        shared.set_queue_counts(
            queue_counts.pending,
            queue_counts.running,
            queue_counts.error,
        );
        let state = Arc::new(Self {
            shared: Mutex::new(shared),
            cancel: Mutex::new(None),
            similar_scan_id: Mutex::new(0),
            watchers: Mutex::new(HashMap::new()),
            watch_retry: Mutex::new(None),
            self_ref: Mutex::new(Weak::new()),
            watch_allowed,
            watch_dirty: AtomicBool::new(false),
            tag_worker: Mutex::new(false),
            backup_lock: Mutex::new(()),
            backup_scheduler: Mutex::new(None),
            backup_runtime: Mutex::new(BackupStatus {
                last_error: restore_error,
                ..BackupStatus::default()
            }),
            undo: Mutex::new(UndoStack::default()),
            credentials,
            db_path,
            cache_dir,
        });
        *state.self_ref.lock().unwrap() = Arc::downgrade(&state);
        if watch_allowed {
            state.start_watching();
        }
        state
    }

    /// 测试用：隔离数据根目录，不启动文件监听。
    #[cfg(test)]
    pub(crate) fn open_for_test(data_root: PathBuf, folder: Option<PathBuf>) -> Arc<Self> {
        Self::open(data_root, folder, false)
    }

    /// 测试用：隔离数据根 + 注入内存凭据后端，不触碰系统 Credential Manager。
    #[cfg(test)]
    pub(crate) fn open_for_test_with_credentials(
        data_root: PathBuf,
        folder: Option<PathBuf>,
        credentials: Credentials,
    ) -> Arc<Self> {
        Self::open_with_credentials(data_root, folder, false, credentials)
    }

    /// 测试用：隔离数据根目录，但启用真实 `notify` 监听（headless 可跑）。
    #[cfg(test)]
    pub(crate) fn open_for_test_with_watch(
        data_root: PathBuf,
        folder: Option<PathBuf>,
    ) -> Arc<Self> {
        Self::open(data_root, folder, true)
    }

    pub fn add_roots(&self, paths: Vec<PathBuf>) -> Result<usize> {
        let mut added = Vec::new();
        {
            let shared = self.shared.lock().unwrap();
            for path in paths {
                let path = absolute(path);
                if !path.is_dir() {
                    bail!("不是文件夹: {}", path.display());
                }
                if !shared.roots.contains(&path) && !added.contains(&path) {
                    added.push(path);
                }
            }
        }
        if added.is_empty() {
            return Ok(0);
        }
        let roots = {
            let shared = self.shared.lock().unwrap();
            let mut roots = shared.roots.clone();
            roots.extend(added.iter().cloned());
            roots
        };
        self.save_roots(&roots)?;
        {
            let mut shared = self.shared.lock().unwrap();
            shared.roots = roots;
            for root in &added {
                let online = root.is_dir();
                shared
                    .source_statuses
                    .entry(root.clone())
                    .or_insert_with(|| SourceScanStatus {
                        root: root.clone(),
                        online,
                        ..SourceScanStatus::default()
                    })
                    .online = online;
            }
            shared.revision = shared.revision.wrapping_add(1);
            set_status!(
                shared,
                "notice.sources.added",
                "已添加 {n} 个来源",
                n = added.len()
            );
            shared.error = None;
        }
        self.start_watching();
        Ok(added.len())
    }

    pub fn remove_root(&self, root: &Path) -> Result<usize> {
        let root = absolute(root.to_path_buf());
        let roots = {
            let shared = self.shared.lock().unwrap();
            let mut roots = shared.roots.clone();
            let before = roots.len();
            roots.retain(|item| item != &root);
            if roots.len() == before {
                return Ok(0);
            }
            roots
        };
        self.save_roots(&roots)?;
        // 相册关系只跟随当前图库成员：来源移除后清掉该来源的相册关系行。
        // 资产行与磁盘文件都不动（重新加入来源时资产会重新扫描，标签/评分不丢）。
        if let Ok(db) = Db::open(&self.db_path)
            && let Err(error) = db.forget_source_collections(&root.to_string_lossy())
        {
            log::warn!("clear collection links after removing root: {error:#}");
        }
        let removed_paths = {
            let shared = self.shared.lock().unwrap();
            let assets = shared.assets.read().unwrap();
            assets
                .iter()
                .filter(|asset| asset.library_root == root)
                .map(|asset| asset.path.clone())
                .collect::<HashSet<_>>()
        };
        let mut queue_counts = JobCounts::default();
        if let Ok(db) = Db::open(&self.db_path) {
            for folder in &roots {
                if let Ok(counts) = db.tag_job_counts(&folder.to_string_lossy()) {
                    queue_counts.pending += counts.pending;
                    queue_counts.running += counts.running;
                    queue_counts.error += counts.error;
                }
            }
        }
        let filters = {
            let shared = self.shared.lock().unwrap();
            let mut filters = shared.scan_filters.clone();
            filters.remove(&root);
            filters
        };
        if let Err(error) = scan_filter::save_filters(&Db::open(&self.db_path)?, &filters) {
            log::warn!("save scan filters after removing root: {error:#}");
        }
        let removed = {
            let mut shared = self.shared.lock().unwrap();
            shared.roots = roots;
            if matches!(&shared.filter, Filter::Source(source) if source == &root) {
                shared.filter = Filter::All;
            }
            let removed = shared.remove_assets(&removed_paths);
            shared.refresh_after_removal(&removed_paths);
            shared.source_statuses.remove(&root);
            shared.scan_filters = filters;
            shared.set_queue_counts(
                queue_counts.pending,
                queue_counts.running,
                queue_counts.error,
            );
            if shared.roots.is_empty() {
                set_status!(shared, "notice.library.add_folder", "请添加文件夹");
            } else {
                set_status!(
                    shared,
                    "notice.sources.removed",
                    "已移除来源 · 磁盘文件未删除 · 剩余 {sources} 个来源",
                    sources = shared.roots.len()
                );
            }
            shared.error = None;
            removed
        };
        self.bump_similar_scan_id();
        self.start_watching();
        Ok(removed)
    }

    fn save_roots(&self, roots: &[PathBuf]) -> Result<()> {
        let values = roots
            .iter()
            .map(|root| root.to_string_lossy().to_string())
            .collect::<Vec<_>>();
        Db::open(&self.db_path)?
            .set_setting("library.local_roots", &serde_json::to_string(&values)?)
    }

    fn bump_similar_scan_id(&self) -> u64 {
        let mut id = self.similar_scan_id.lock().unwrap();
        *id = id.wrapping_add(1);
        *id
    }

    pub(crate) fn mark_watch_dirty(&self) {
        self.watch_dirty.store(true, Ordering::SeqCst);
    }

    /// 扫描收尾后若期间有监听事件被丢弃，补一次全量扫描对账。
    fn rescan_if_watch_dirty(self: &Arc<Self>) {
        if self.watch_dirty.swap(false, Ordering::SeqCst) {
            log::info!("watch events arrived during scan; scheduling follow-up scan");
            self.start_scan();
        }
    }

    fn invalidate_similar_scan(&self) {
        self.bump_similar_scan_id();
        let mut shared = self.shared.lock().unwrap();
        shared.dedup.clear_similar();
        shared.revision = shared.revision.wrapping_add(1);
    }

    pub fn start_scan(self: &Arc<Self>) {
        // 扫描线程收尾会无条件写 scanning=false；若扫描中再起一个，旧线程会把
        // 新扫描误标为空闲，导致备份/监听/恢复在写库期间以为自己可以工作。
        if self.shared.lock().unwrap().scanning {
            log::info!("scan already running; ignoring duplicate start");
            return;
        }
        self.invalidate_similar_scan();
        if let Some(flag) = self.cancel.lock().unwrap().take() {
            flag.store(true, Ordering::SeqCst);
        }
        let flag = Arc::new(AtomicBool::new(false));
        *self.cancel.lock().unwrap() = Some(flag.clone());
        let roots = self.shared.lock().unwrap().roots.clone();
        if roots.is_empty() {
            let mut shared = self.shared.lock().unwrap();
            shared.scanning = false;
            shared.scan_imports.clear();
            set_status!(shared, "notice.library.add_folder", "请添加文件夹");
            shared.revision = shared.revision.wrapping_add(1);
            return;
        }
        {
            let mut shared = self.shared.lock().unwrap();
            shared.scanning = true;
            shared.scan_imports.clear();
            shared.error = None;
            shared.pending_cleanup = None;
            shared.tag_status.cancelling = false;
            set_status!(shared, "notice.scan.started", "扫描中...");
        }
        let state = self.clone();
        let skip_tag = std::env::var_os("KANALIB_SKIP_TAG").is_some();
        let spawned = std::thread::Builder::new()
            .name("kanalib-indexer".into())
            .spawn(move || {
                let (summary, failure) = scan_roots(&state, &roots, &flag, skip_tag);
                let root_strings = roots
                    .iter()
                    .map(|root| root.to_string_lossy().to_string())
                    .collect::<Vec<_>>();
                let mut queue = JobCounts::default();
                if let Ok(db) = Db::open(&state.db_path) {
                    for root in &root_strings {
                        if let Ok(counts) = db.tag_job_counts(root) {
                            queue.pending += counts.pending;
                            queue.running += counts.running;
                            queue.error += counts.error;
                        }
                    }
                }
                let suffix = scan_summary_suffix(&summary);
                let mut shared = state.shared.lock().unwrap();
                shared.refresh_dedup();
                shared.set_queue_counts(queue.pending, queue.running, queue.error);
                shared.scanning = false;
                shared.scan_summary = Some(summary.clone());
                shared.scan_progress.done = summary.files;
                shared.scan_progress.total = summary.files;
                shared.scan_progress.current = None;
                shared.scan_progress.throughput = 0.0;
                shared.scan_progress.eta_secs = None;
                shared.scan_progress.phase = if failure.is_some() {
                    ScanPhase::Failed
                } else {
                    ScanPhase::Done
                };
                if let Some(error) = failure {
                    shared.error = Some(format!("{error:#}"));
                    set_status!(shared, "notice.scan.failed", "索引失败");
                } else {
                    let mut args = scan_summary_args(&summary);
                    let key;
                    let text;
                    if summary.cancelled {
                        key = "notice.scan.stopped_summary";
                        text = format!("已停止{suffix}");
                    } else if queue.pending > 0 {
                        let total = shared.counts.total();
                        let sources = roots.len();
                        key = "notice.scan.complete_queue";
                        text = format!(
                            "完成 · {total} 张图片 · 队列 {pending} 张待处理 · {sources} 个来源{suffix}",
                            pending = queue.pending
                        );
                        args.push(("total", total.to_string()));
                        args.push(("pending", queue.pending.to_string()));
                        args.push(("sources", sources.to_string()));
                    } else if queue.error > 0 {
                        let total = shared.counts.total();
                        let sources = roots.len();
                        key = "notice.scan.complete_errors";
                        text = format!(
                            "完成 · {total} 张图片 · {failed} 个失败待处理 · {sources} 个来源{suffix}",
                            failed = queue.error
                        );
                        args.push(("total", total.to_string()));
                        args.push(("queue_failed", queue.error.to_string()));
                        args.push(("sources", sources.to_string()));
                    } else {
                        let total = shared.counts.total();
                        let sources = roots.len();
                        key = "notice.scan.complete";
                        text = format!("完成 · {total} 张图片 · {sources} 个来源{suffix}");
                        args.push(("total", total.to_string()));
                        args.push(("sources", sources.to_string()));
                    }
                    args.push(("suffix", suffix));
                    shared.set_status_message(StatusMessage::keyed(key, text, args));
                }
                shared.revision = shared.revision.wrapping_add(1);
                drop(shared);
                state.rescan_if_watch_dirty();
            });
        if spawned.is_err() {
            let mut shared = self.shared.lock().unwrap();
            shared.error = Some("无法创建索引线程".into());
            shared.scanning = false;
        }
    }

    pub fn scan_blocking(self: &Arc<Self>, skip_tag: bool) -> Result<()> {
        self.invalidate_similar_scan();
        let roots = self.shared.lock().unwrap().roots.clone();
        if roots.is_empty() {
            let mut shared = self.shared.lock().unwrap();
            shared.scanning = false;
            shared.scan_imports.clear();
            set_status!(shared, "notice.library.add_folder", "请添加文件夹");
            return Ok(());
        }
        {
            let mut shared = self.shared.lock().unwrap();
            shared.scanning = true;
            shared.scan_imports.clear();
            shared.error = None;
            shared.pending_cleanup = None;
            shared.tag_status.cancelling = false;
            set_status!(shared, "notice.scan.started", "扫描中...");
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (summary, failure) = scan_roots(self, &roots, &cancel, skip_tag);
        {
            let mut shared = self.shared.lock().unwrap();
            shared.refresh_dedup();
            shared.scanning = false;
            shared.scan_summary = Some(summary.clone());
            shared.scan_progress.done = summary.files;
            shared.scan_progress.total = summary.files;
            shared.scan_progress.current = None;
            shared.scan_progress.throughput = 0.0;
            shared.scan_progress.eta_secs = None;
            shared.scan_progress.phase = if failure.is_some() {
                ScanPhase::Failed
            } else {
                ScanPhase::Done
            };
            if failure.is_none() {
                let suffix = scan_summary_suffix(&summary);
                let mut args = scan_summary_args(&summary);
                if summary.cancelled {
                    let text = format!("已停止{suffix}");
                    args.push(("suffix", suffix));
                    shared.set_status_message(StatusMessage::keyed(
                        "notice.scan.stopped_summary",
                        text,
                        args,
                    ));
                } else {
                    let total = shared.counts.total();
                    let sources = roots.len();
                    let text = format!("完成 · {total} 张图片 · {sources} 个来源{suffix}");
                    args.push(("total", total.to_string()));
                    args.push(("sources", sources.to_string()));
                    args.push(("suffix", suffix));
                    shared.set_status_message(StatusMessage::keyed(
                        "notice.scan.complete",
                        text,
                        args,
                    ));
                }
            }
        }
        if let Some(error) = failure {
            let mut shared = self.shared.lock().unwrap();
            shared.error = Some(format!("{error:#}"));
            set_status!(shared, "notice.scan.failed", "索引失败");
            drop(shared);
            self.rescan_if_watch_dirty();
            return Err(error);
        }
        self.rescan_if_watch_dirty();
        Ok(())
    }

    /// 各来源最近扫描状态快照（按根目录排序，在线状态实时刷新）。
    pub fn source_statuses(&self) -> Vec<SourceScanStatus> {
        self.shared.lock().unwrap().refresh_source_statuses()
    }

    /// 当前扫描结构化进度快照；扫描结束后保留最后一帧（阶段 Done/Failed）。
    pub fn scan_progress(&self) -> ScanProgress {
        self.shared.lock().unwrap().scan_progress.clone()
    }

    /// 最近一次扫描结束后的结构化摘要；尚未扫描时为 None。
    pub fn scan_summary(&self) -> Option<ScanSummary> {
        self.shared.lock().unwrap().scan_summary.clone()
    }

    /// 读取来源排除规则；未配置时返回默认（包含隐藏文件、无排除 glob）。
    pub fn scan_filter(&self, root: &Path) -> ScanFilterConfig {
        let root = absolute(root.to_path_buf());
        self.shared
            .lock()
            .unwrap()
            .scan_filters
            .get(&root)
            .cloned()
            .unwrap_or_default()
    }

    /// 保存来源排除规则；非法 glob 直接报错，不写入 settings。
    pub fn set_scan_filter(&self, root: &Path, config: ScanFilterConfig) -> Result<()> {
        let root = absolute(root.to_path_buf());
        scan_filter::CompiledScanFilter::new(&root, &config)?;
        let mut filters = {
            let shared = self.shared.lock().unwrap();
            if !shared.roots.contains(&root) {
                bail!("来源不存在: {}", root.display());
            }
            shared.scan_filters.clone()
        };
        if config.is_active() {
            filters.insert(root.clone(), config);
        } else {
            filters.remove(&root);
        }
        scan_filter::save_filters(&Db::open(&self.db_path)?, &filters)?;
        let mut shared = self.shared.lock().unwrap();
        shared.scan_filters = filters;
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(
            shared,
            "notice.source.scan_filter_updated",
            "已更新来源排除规则 · {path}",
            path = root.display()
        );
        shared.error = None;
        Ok(())
    }

    /// 预览规则会命中的图片数与被排除样例；供来源设置 UI 使用。
    pub fn preview_scan_filter(
        &self,
        root: &Path,
        config: &ScanFilterConfig,
    ) -> Result<ScanFilterPreview> {
        let root = absolute(root.to_path_buf());
        {
            let shared = self.shared.lock().unwrap();
            if !shared.roots.contains(&root) {
                bail!("来源不存在: {}", root.display());
            }
        }
        scan_filter::preview_scan_filter(&root, config)
    }

    /// 列出已入库、但会被给定排除规则排除的资产。
    ///
    /// 只读：不保存规则、不删除记录。大小规则在文件缺失时无法判断，按保留处理。
    pub fn scan_filter_indexed_impact(
        &self,
        root: &Path,
        config: &ScanFilterConfig,
    ) -> Result<ScanFilterImpact> {
        let root = absolute(root.to_path_buf());
        {
            let shared = self.shared.lock().unwrap();
            if !shared.roots.contains(&root) {
                bail!("来源不存在: {}", root.display());
            }
        }
        let compiled = scan_filter::CompiledScanFilter::new(&root, config)?;
        let folder = root.to_string_lossy().to_string();
        let paths = Db::open(&self.db_path)?.asset_paths(&folder)?;
        let mut excluded = Vec::new();
        for path in &paths {
            let bytes = std::fs::metadata(path).ok().map(|meta| meta.len());
            if compiled.excludes(path, false, bytes) {
                excluded.push(path.clone());
            }
        }
        excluded.sort();
        Ok(ScanFilterImpact {
            root,
            indexed: paths.len(),
            kept: paths.len().saturating_sub(excluded.len()),
            excluded,
        })
    }

    /// 保存排除规则，并按 `action` 处理已入库但被新规则命中的资产。
    ///
    /// `RemoveFromLibrary` 只删 DB 与内存记录，绝不删除磁盘文件；被移出的资产
    /// 不会加入 F-037 忽略列表，移除规则后重扫即可重新导入。
    pub fn apply_scan_filter(
        &self,
        root: &Path,
        config: ScanFilterConfig,
        action: ExcludedAssetAction,
    ) -> Result<ScanFilterApply> {
        let root = absolute(root.to_path_buf());
        let impact = self.scan_filter_indexed_impact(&root, &config)?;
        self.set_scan_filter(&root, config)?;
        let mut removed = 0usize;
        if action == ExcludedAssetAction::RemoveFromLibrary && !impact.excluded.is_empty() {
            let db = Db::open(&self.db_path)?;
            removed = db.delete_assets(&impact.excluded)?;
            let targets = impact.excluded.iter().cloned().collect::<HashSet<_>>();
            let mut shared = self.shared.lock().unwrap();
            shared.remove_assets(&targets);
            shared.refresh_after_removal(&targets);
            shared.error = None;
            set_status!(
                shared,
                "notice.source.scan_filter_saved_removed",
                "已保存排除规则 · 从图库移出 {removed} 张 · 磁盘文件未删除",
                removed = removed
            );
            shared.revision = shared.revision.wrapping_add(1);
        } else {
            let mut shared = self.shared.lock().unwrap();
            set_status!(
                shared,
                "notice.source.scan_filter_saved_hits",
                "已保存排除规则 · 已入库命中 {n} 张 · 保留记录",
                n = impact.excluded.len()
            );
            shared.error = None;
            shared.revision = shared.revision.wrapping_add(1);
        }
        Ok(ScanFilterApply { impact, removed })
    }

    /// 当前持久忽略列表快照；供设置页查看路径/哈希/glob 三种粒度。
    pub fn ignore_rules(&self) -> IgnoreRules {
        self.shared.lock().unwrap().ignore_rules.clone()
    }

    /// 从图库移除所选资产（只删 DB 记录），并把路径加入持久忽略列表。
    pub fn remove_from_library(&self, paths: &[PathBuf]) -> Result<usize> {
        self.remove_from_library_inner(paths, false)
    }

    /// 从图库移除所选资产，并把路径与内容 SHA1 都加入忽略列表；
    /// 之后同内容的副本重扫/监听也不会重新导入。
    pub fn remove_from_library_with_hash(&self, paths: &[PathBuf]) -> Result<usize> {
        self.remove_from_library_inner(paths, true)
    }

    fn remove_from_library_inner(&self, paths: &[PathBuf], remember_hash: bool) -> Result<usize> {
        if paths.is_empty() {
            return Ok(0);
        }
        let paths = paths
            .iter()
            .map(|path| absolute(path.clone()))
            .collect::<Vec<_>>();
        let mut rules = self.ignore_rules();
        let hashes = if remember_hash {
            let shared = self.shared.lock().unwrap();
            let assets = shared.assets.read().unwrap();
            paths
                .iter()
                .filter_map(|path| {
                    assets
                        .iter()
                        .find(|asset| &asset.path == path)
                        .and_then(|asset| asset.sha1.clone())
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let db = Db::open(&self.db_path)?;
        for path in &paths {
            rules.insert_path(path);
        }
        for hash in &hashes {
            rules.insert_hash(hash);
        }
        // 先持久化忽略规则，再删记录；规则写失败时资产仍留在图库，不会丢数据。
        scan_filter::save_ignore_rules(&db, &rules)?;
        let removed = db.delete_assets(&paths)?;

        let targets = paths.iter().cloned().collect::<HashSet<_>>();
        let mut shared = self.shared.lock().unwrap();
        shared.ignore_rules = rules;
        let clear_pending = if let Some(pending) = shared.pending_cleanup.as_mut() {
            pending.paths.retain(|path| !targets.contains(path));
            pending.paths.is_empty()
        } else {
            false
        };
        if clear_pending {
            shared.pending_cleanup = None;
        }
        shared.remove_assets(&targets);
        shared.refresh_after_removal(&targets);
        shared.error = None;
        if remember_hash {
            set_status!(
                shared,
                "notice.library.removed_ignored_hash",
                "已从图库移除 {removed} 张并忽略其路径与内容哈希 · 磁盘文件未删除",
                removed = removed
            );
        } else {
            set_status!(
                shared,
                "notice.library.removed_ignored_path",
                "已从图库移除 {removed} 张并忽略路径 · 磁盘文件未删除",
                removed = removed
            );
        }
        shared.revision = shared.revision.wrapping_add(1);
        Ok(removed)
    }

    /// 新增一条来源 glob 忽略规则；只影响后续扫描/监听，不删除磁盘文件。
    pub fn add_ignored_glob(&self, root: &Path, pattern: &str) -> Result<bool> {
        let root = absolute(root.to_path_buf());
        {
            let shared = self.shared.lock().unwrap();
            if !shared.roots.contains(&root) {
                bail!("来源不存在: {}", root.display());
            }
        }
        let mut rules = self.ignore_rules();
        let added = rules.insert_glob(&root, pattern)?;
        if !added {
            return Ok(false);
        }
        scan_filter::save_ignore_rules(&Db::open(&self.db_path)?, &rules)?;
        let mut shared = self.shared.lock().unwrap();
        shared.ignore_rules = rules;
        set_status!(
            shared,
            "notice.ignore.added",
            "已添加忽略规则 · {pattern}",
            pattern = pattern.trim()
        );
        shared.error = None;
        shared.revision = shared.revision.wrapping_add(1);
        Ok(true)
    }

    /// 移除路径忽略项；不会自动重新扫描，调用方可在之后触发重扫。
    pub fn restore_ignored_paths(&self, paths: &[PathBuf]) -> Result<usize> {
        let mut rules = self.ignore_rules();
        let mut restored = 0;
        for path in paths {
            if rules.remove_path(&absolute(path.clone())) {
                restored += 1;
            }
        }
        if restored > 0 {
            scan_filter::save_ignore_rules(&Db::open(&self.db_path)?, &rules)?;
            let mut shared = self.shared.lock().unwrap();
            shared.ignore_rules = rules;
            set_status!(
                shared,
                "notice.ignore.restored_paths",
                "已恢复 {restored} 条路径忽略项 · 重扫后重新导入",
                restored = restored
            );
            shared.error = None;
            shared.revision = shared.revision.wrapping_add(1);
        }
        Ok(restored)
    }

    /// 移除内容哈希忽略项；不会自动重新扫描。
    pub fn restore_ignored_hashes(&self, hashes: &[String]) -> Result<usize> {
        let mut rules = self.ignore_rules();
        let mut restored = 0;
        for hash in hashes {
            if rules.remove_hash(hash) {
                restored += 1;
            }
        }
        if restored > 0 {
            scan_filter::save_ignore_rules(&Db::open(&self.db_path)?, &rules)?;
            let mut shared = self.shared.lock().unwrap();
            shared.ignore_rules = rules;
            set_status!(
                shared,
                "notice.ignore.restored_hashes",
                "已恢复 {restored} 条哈希忽略项 · 重扫后重新导入",
                restored = restored
            );
            shared.error = None;
            shared.revision = shared.revision.wrapping_add(1);
        }
        Ok(restored)
    }

    /// 移除来源 glob 忽略项；返回是否实际移除。
    pub fn restore_ignored_glob(&self, root: &Path, pattern: &str) -> Result<bool> {
        let root = absolute(root.to_path_buf());
        let mut rules = self.ignore_rules();
        if !rules.remove_glob(&root, pattern) {
            return Ok(false);
        }
        scan_filter::save_ignore_rules(&Db::open(&self.db_path)?, &rules)?;
        let mut shared = self.shared.lock().unwrap();
        shared.ignore_rules = rules;
        set_status!(
            shared,
            "notice.ignore.restored_glob",
            "已恢复忽略规则 · {pattern}",
            pattern = pattern.trim()
        );
        shared.error = None;
        shared.revision = shared.revision.wrapping_add(1);
        Ok(true)
    }

    /// 重新扫描单个来源；扫描进行中拒绝。来源离线时只标记错误，不触发清理。
    ///
    /// 同一入口供来源右键菜单与监听事件风暴回退使用。
    pub fn rescan_root(self: &Arc<Self>, root: PathBuf) -> Result<()> {
        let skip_tag = std::env::var_os("KANALIB_SKIP_TAG").is_some();
        self.start_rescan(root, skip_tag)
    }

    fn start_rescan(self: &Arc<Self>, root: PathBuf, skip_tag: bool) -> Result<()> {
        let root = absolute(root);
        self.prepare_rescan(&root)?;
        // 与全量重扫保持一致：单来源扫描后旧相似组可能已失效。
        self.invalidate_similar_scan();
        let state = self.clone();
        let thread_root = root.clone();
        let spawned = std::thread::Builder::new()
            .name("kanalib-rescan".into())
            .spawn(move || {
                if let Err(error) = state.run_rescan(&thread_root, skip_tag) {
                    log::warn!("rescan {}: {error:#}", thread_root.display());
                }
            });
        if spawned.is_err() {
            let mut shared = self.shared.lock().unwrap();
            shared.scanning = false;
            shared.error = Some("无法创建重扫线程".into());
            set_status!(shared, "notice.scan.rescan_failed", "重扫失败");
            shared.revision = shared.revision.wrapping_add(1);
            bail!("无法创建重扫线程");
        }
        Ok(())
    }

    fn prepare_rescan(&self, root: &Path) -> Result<()> {
        {
            let shared = self.shared.lock().unwrap();
            if !shared.roots.iter().any(|item| item == root) {
                bail!("来源不存在: {}", root.display());
            }
            if shared.scanning {
                bail!("扫描进行中，请完成后再重新扫描来源");
            }
        }
        if !root.is_dir() {
            let mut shared = self.shared.lock().unwrap();
            let status = shared.source_status_mut(root);
            status.online = false;
            status.error = Some(StatusMessage::keyed(
                "notice.source.unreachable",
                format!("来源不可访问：{}", root.display()),
                vec![("path", root.display().to_string())],
            ));
            shared.error = Some(format!("来源离线，已保留图库记录：{}", root.display()));
            set_status!(
                shared,
                "notice.source.offline",
                "来源离线 · {path}",
                path = root.display()
            );
            shared.revision = shared.revision.wrapping_add(1);
            bail!("来源不可访问: {}", root.display());
        }
        let mut shared = self.shared.lock().unwrap();
        if shared.scanning {
            bail!("扫描进行中，请完成后再重新扫描来源");
        }
        shared.scanning = true;
        shared.error = None;
        set_status!(
            shared,
            "notice.scan.rescan_started",
            "重新扫描来源 · {source}",
            source = root
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| root.display().to_string())
        );
        let status = shared.source_status_mut(root);
        status.online = true;
        status.error = None;
        status.watch_retry = false;
        shared.revision = shared.revision.wrapping_add(1);
        Ok(())
    }

    fn run_rescan(self: &Arc<Self>, root: &Path, skip_tag: bool) -> Result<()> {
        let cancel = Arc::new(AtomicBool::new(false));
        *self.cancel.lock().unwrap() = Some(cancel.clone());
        let result = scan_one_root(self, root, &cancel, skip_tag, 1, 1);
        let mut queue = JobCounts::default();
        if let Ok(db) = Db::open(&self.db_path)
            && let Ok(counts) = db.tag_job_counts(&root.to_string_lossy())
        {
            queue = counts;
        }
        let mut shared = self.shared.lock().unwrap();
        shared.refresh_dedup();
        shared.set_queue_counts(queue.pending, queue.running, queue.error);
        shared.scanning = false;
        let mut summary = ScanSummary::default();
        match &result {
            Ok(stats) => {
                let cancelled = stats.cancelled;
                summary.record(root, stats.scan_counts(), stats.total_secs, cancelled, None);
                let source = root
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| root.display().to_string());
                let suffix = scan_summary_suffix(&summary);
                let total = shared.counts.total();
                let mut args = scan_summary_args(&summary);
                args.push(("source", source.clone()));
                args.push(("total", total.to_string()));
                args.push(("suffix", suffix.clone()));
                shared.set_status_message(StatusMessage::keyed(
                    "notice.scan.source_complete",
                    format!("来源扫描完成 · {source} · {total} 张图片{suffix}"),
                    args,
                ));
                shared.scan_progress.phase = ScanPhase::Done;
            }
            Err(error) => {
                summary.record(
                    root,
                    ScanCounts::default(),
                    0.0,
                    false,
                    Some(format!("{error:#}")),
                );
                shared.error = Some(format!("{error:#}"));
                set_status!(shared, "notice.scan.source_failed", "来源扫描失败");
                shared.scan_progress.phase = ScanPhase::Failed;
            }
        }
        summary.elapsed_secs = summary.sources.iter().map(|item| item.elapsed_secs).sum();
        summary.cancelled = summary.sources.iter().any(|item| item.cancelled);
        shared.scan_summary = Some(summary);
        shared.scan_progress.done = shared.scan_progress.total;
        shared.scan_progress.current = None;
        shared.scan_progress.throughput = 0.0;
        shared.scan_progress.eta_secs = None;
        shared.revision = shared.revision.wrapping_add(1);
        let succeeded = result.is_ok();
        drop(shared);
        // 手动重扫成功后恢复该来源的监听；离线/失败时保留原状态，等下次重扫。
        if succeeded && root.is_dir() {
            self.start_watching();
        }
        self.rescan_if_watch_dirty();
        result.map(|_| ())
    }

    /// 启动（或重启）所有来源的文件监听；headless/禁用时为空操作。
    pub fn start_watching(&self) {
        if !self.watch_allowed {
            return;
        }
        self.ensure_watchers();
        self.ensure_watch_retry_loop();
    }

    /// 为尚未挂上监听的来源补建 watcher；已存在且状态正常的 watcher 原样保留。
    /// 运行中断线/监听报错的来源在目录恢复可访问后重建 watcher，避免一直持有失效句柄。
    fn ensure_watchers(&self) {
        let Some(state) = self.self_ref.lock().unwrap().clone().upgrade() else {
            return;
        };
        let (roots, retry_roots) = {
            let shared = self.shared.lock().unwrap();
            let retry_roots = shared
                .source_statuses
                .iter()
                .filter(|(_, status)| status.watch_retry)
                .map(|(root, _)| root.clone())
                .collect::<HashSet<_>>();
            (shared.roots.clone(), retry_roots)
        };
        let mut watchers = self.watchers.lock().unwrap();
        watchers.retain(|root, _| roots.contains(root));
        for root in roots {
            if watchers.contains_key(&root) {
                if !(retry_roots.contains(&root) && root.is_dir()) {
                    continue;
                }
                // 来源断线重连或监听报错：丢弃旧句柄，下面重新挂监听。
                watchers.remove(&root);
            }
            match watch::spawn(&state, root.clone()) {
                Ok(handle) => {
                    watchers.insert(root.clone(), handle);
                    let mut shared = state.shared.lock().unwrap();
                    let status = shared.source_status_mut(&root);
                    let recovered = status.watch_retry;
                    status.online = true;
                    if recovered {
                        status.error = None;
                        status.watch_retry = false;
                        set_status!(
                            shared,
                            "notice.source.watch_recovered",
                            "来源已恢复监听 · {source}",
                            source = source_label(&root)
                        );
                        shared.revision = shared.revision.wrapping_add(1);
                    }
                }
                Err(error) => {
                    log::warn!("watch {}: {error:#}", root.display());
                    let online = root.is_dir();
                    let message = if online {
                        StatusMessage::keyed(
                            "notice.source.watch_unavailable",
                            format!("无法监听来源：{error:#}；将在后台自动重试"),
                            vec![("error", format!("{error:#}"))],
                        )
                    } else {
                        StatusMessage::keyed(
                            "notice.source.offline_watch_retry",
                            format!("来源离线，恢复后自动重试监听：{}", root.display()),
                            vec![("path", root.display().to_string())],
                        )
                    };
                    let mut shared = state.shared.lock().unwrap();
                    let status = shared.source_status_mut(&root);
                    status.online = online;
                    status.watch_retry = true;
                    if status.error.as_ref() != Some(&message) {
                        status.error = Some(message);
                        set_status!(
                            shared,
                            "notice.source.watch_failed",
                            "文件监听失败 · {path}",
                            path = root.display()
                        );
                        shared.revision = shared.revision.wrapping_add(1);
                    }
                }
            }
        }
    }

    fn ensure_watch_retry_loop(&self) {
        let stop = {
            let mut guard = self.watch_retry.lock().unwrap();
            if guard.is_some() {
                return;
            }
            let stop = Arc::new(AtomicBool::new(false));
            *guard = Some(stop.clone());
            stop
        };
        let weak = self.self_ref.lock().unwrap().clone();
        let spawned = std::thread::Builder::new()
            .name("kanalib-watch-retry".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(WATCH_RETRY_INTERVAL);
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Some(state) = weak.upgrade() else {
                        break;
                    };
                    state.ensure_watchers();
                }
            });
        if spawned.is_err() {
            log::warn!("无法创建来源监听重试线程");
            *self.watch_retry.lock().unwrap() = None;
        }
    }

    #[cfg(test)]
    pub(crate) fn retry_watchers_once(&self) {
        self.ensure_watchers();
    }

    /// 停止所有来源监听；监听线程由 `Debouncer` drop 干净退出。
    pub fn stop_watching(&self) {
        if let Some(stop) = self.watch_retry.lock().unwrap().take() {
            stop.store(true, Ordering::SeqCst);
        }
        self.watchers.lock().unwrap().clear();
    }

    pub(crate) fn is_scanning(&self) -> bool {
        self.shared.lock().unwrap().scanning
    }

    /// 监听线程的增量单文件索引入口；复用批处理已打开的数据库连接。
    pub(crate) fn watch_index_file(
        self: &Arc<Self>,
        db: &Db,
        root: &Path,
        path: &Path,
    ) -> Result<FileIndexOutcome> {
        let folder = root.to_string_lossy();
        let (rules, other_roots) = {
            let shared = self.shared.lock().unwrap();
            (
                shared.ignore_rules.clone(),
                shared
                    .roots
                    .iter()
                    .filter(|item| item.as_path() != root)
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        };
        let ignores = CompiledIgnoreRules::new(root, &rules);
        index_file(
            self,
            db,
            &folder,
            path,
            RenamePolicy::MissingOnDisk,
            &ignores,
            &other_roots,
            None,
        )
    }

    #[cfg(test)]
    pub(crate) fn rescan_root_blocking(
        self: &Arc<Self>,
        root: PathBuf,
        skip_tag: bool,
    ) -> Result<()> {
        let root = absolute(root);
        self.prepare_rescan(&root)?;
        self.run_rescan(&root, skip_tag)
    }

    pub fn set_filter(&self, filter: Filter) {
        let mut shared = self.shared.lock().unwrap();
        let resolved = match &filter {
            Filter::Tag(name) => shared.tag_aliases.get(name).cloned().map(Filter::Tag),
            _ => None,
        };
        shared.filter = resolved.unwrap_or(filter);
    }

    pub fn select(&self, path: Option<PathBuf>) {
        self.shared.lock().unwrap().selected = path;
    }

    pub fn set_favorite(&self, paths: &[PathBuf], favorite: bool) -> Result<usize> {
        if paths.is_empty() {
            return Ok(0);
        }
        let before = Db::open(&self.db_path)?.asset_marks(paths)?;
        let targets = before
            .keys()
            .map(|path| (path.clone(), favorite))
            .collect::<Vec<_>>();
        let changes = before
            .iter()
            .filter(|(_, (current, _))| *current != favorite)
            .map(|(path, (current, _))| (path.clone(), *current))
            .collect::<Vec<_>>();
        let updated = self.apply_favorite_values(&targets, |updated| {
            if favorite {
                StatusMessage::keyed(
                    "notice.favorite.added",
                    format!("已收藏 {updated} 张"),
                    vec![("n", updated.to_string())],
                )
            } else {
                StatusMessage::keyed(
                    "notice.favorite.removed",
                    format!("已取消收藏 {updated} 张"),
                    vec![("n", updated.to_string())],
                )
            }
        })?;
        if !changes.is_empty() {
            self.record_undo(
                if favorite { "收藏" } else { "取消收藏" },
                UndoAction::Favorite { changes },
            );
        }
        Ok(updated)
    }

    pub fn set_star(&self, paths: &[PathBuf], star: u8) -> Result<usize> {
        if paths.is_empty() {
            return Ok(0);
        }
        let star = star.min(5);
        let before = Db::open(&self.db_path)?.asset_marks(paths)?;
        let targets = before
            .keys()
            .map(|path| (path.clone(), star))
            .collect::<Vec<_>>();
        let changes = before
            .iter()
            .filter(|(_, (_, current))| *current != star)
            .map(|(path, (_, current))| (path.clone(), *current))
            .collect::<Vec<_>>();
        let updated = self.apply_star_values(&targets, |updated| {
            if star == 0 {
                StatusMessage::keyed(
                    "notice.star.cleared",
                    format!("已清除 {updated} 张的星级"),
                    vec![("n", updated.to_string())],
                )
            } else {
                StatusMessage::keyed(
                    "notice.star.set",
                    format!("已设置 {updated} 张为 {star} 星"),
                    vec![("n", updated.to_string()), ("stars", star.to_string())],
                )
            }
        })?;
        if !changes.is_empty() {
            self.record_undo(
                if star == 0 {
                    "清除星级".to_string()
                } else {
                    format!("设置 {star} 星")
                },
                UndoAction::Star { changes },
            );
        }
        Ok(updated)
    }

    pub fn add_tags(&self, paths: &[PathBuf], name: &str) -> Result<usize> {
        let name = normalize_tag_name(name);
        if name.is_empty() {
            bail!("标签名不能为空");
        }
        if paths.is_empty() {
            return Ok(0);
        }
        let targets = paths.iter().map(PathBuf::as_path).collect::<HashSet<_>>();
        let (name, to_add) = {
            let shared = self.shared.lock().unwrap();
            let name = shared.tag_aliases.get(&name).cloned().unwrap_or(name);
            let assets = shared.assets.read().unwrap();
            let to_add = assets
                .iter()
                .filter(|asset| {
                    targets.contains(asset.path.as_path())
                        && !asset
                            .all_tags()
                            .any(|tag| tag.tag.eq_ignore_ascii_case(&name))
                })
                .map(|asset| asset.path.clone())
                .collect::<Vec<_>>();
            (name, to_add)
        };
        if to_add.is_empty() {
            return Ok(0);
        }
        let inserted =
            Db::open(&self.db_path)?.add_manual_tags_tracked(&to_add, &name, "manual")?;
        let updated = inserted.len();
        let added = inserted
            .iter()
            .map(PathBuf::as_path)
            .collect::<HashSet<_>>();
        {
            let mut shared = self.shared.lock().unwrap();
            let Shared {
                assets,
                counts,
                revision,
                status,
                error,
                ..
            } = &mut *shared;
            {
                let mut assets = assets.write().unwrap();
                for asset in assets.iter_mut() {
                    if added.contains(asset.path.as_path())
                        && !asset
                            .all_tags()
                            .any(|tag| tag.tag.eq_ignore_ascii_case(&name))
                    {
                        counts.remove(asset);
                        asset.manual_tags.push(TagHit {
                            tag: name.clone(),
                            category: "manual".into(),
                            score: 1.0,
                            vocab_index: None,
                        });
                        counts.add(asset);
                    }
                }
            }
            *revision = revision.wrapping_add(1);
            *status = StatusMessage::keyed(
                "notice.tags.added",
                format!("已为 {updated} 张添加标签 #{name}"),
                vec![("n", updated.to_string()), ("name", name.clone())],
            );
            *error = None;
        }
        if !inserted.is_empty() {
            self.record_undo(
                format!("添加标签 #{name}"),
                UndoAction::ManualTagsAdded {
                    paths: inserted,
                    name,
                },
            );
        }
        Ok(updated)
    }

    pub fn remove_tags(&self, paths: &[PathBuf], name: &str) -> Result<usize> {
        let name = normalize_tag_name(name);
        if name.is_empty() || paths.is_empty() {
            return Ok(0);
        }
        let name = {
            let shared = self.shared.lock().unwrap();
            shared.tag_aliases.get(&name).cloned().unwrap_or(name)
        };
        let db = Db::open(&self.db_path)?;
        let rows = db.tag_snapshots(paths, &name)?;
        let updated = db.remove_tags(paths, &name)?;
        drop(db);
        {
            let targets = paths.iter().map(PathBuf::as_path).collect::<HashSet<_>>();
            let mut shared = self.shared.lock().unwrap();
            let Shared {
                assets,
                counts,
                revision,
                status,
                error,
                ..
            } = &mut *shared;
            {
                let mut assets = assets.write().unwrap();
                for asset in assets.iter_mut() {
                    if !targets.contains(asset.path.as_path()) {
                        continue;
                    }
                    let has_tag = asset
                        .all_tags()
                        .any(|tag| tag.tag.eq_ignore_ascii_case(&name));
                    if !has_tag {
                        continue;
                    }
                    counts.remove(asset);
                    asset
                        .tags
                        .retain(|tag| !tag.tag.eq_ignore_ascii_case(&name));
                    asset
                        .manual_tags
                        .retain(|tag| !tag.tag.eq_ignore_ascii_case(&name));
                    counts.add(asset);
                }
            }
            *revision = revision.wrapping_add(1);
            *status = StatusMessage::keyed(
                "notice.tags.removed",
                format!("已从 {updated} 张移除标签 #{name}"),
                vec![("n", updated.to_string()), ("name", name.clone())],
            );
            *error = None;
        }
        if updated > 0 && !rows.is_empty() {
            self.record_undo(
                format!("移除标签 #{name}"),
                UndoAction::TagsRemoved { name, rows },
            );
        }
        Ok(updated)
    }

    /// 收藏 mutation 的内部 apply；撤销复用它但不再记录新条目。
    fn apply_favorite_values<F>(&self, values: &[(PathBuf, bool)], status: F) -> Result<usize>
    where
        F: FnOnce(usize) -> StatusMessage,
    {
        let updated = Db::open(&self.db_path)?.set_favorite_values(values)?;
        let targets = values
            .iter()
            .map(|(path, value)| (path.as_path(), *value))
            .collect::<HashMap<_, _>>();
        let mut shared = self.shared.lock().unwrap();
        let Shared {
            assets,
            counts,
            revision,
            status: shared_status,
            error,
            ..
        } = &mut *shared;
        {
            let mut assets = assets.write().unwrap();
            for asset in assets.iter_mut() {
                if let Some(&value) = targets.get(asset.path.as_path())
                    && asset.favorite != value
                {
                    counts.remove(asset);
                    asset.favorite = value;
                    counts.add(asset);
                }
            }
        }
        *revision = revision.wrapping_add(1);
        *shared_status = status(updated);
        *error = None;
        Ok(updated)
    }

    /// 星级 mutation 的内部 apply；撤销复用它但不再记录新条目。
    fn apply_star_values<F>(&self, values: &[(PathBuf, u8)], status: F) -> Result<usize>
    where
        F: FnOnce(usize) -> StatusMessage,
    {
        let updated = Db::open(&self.db_path)?.set_star_values(values)?;
        let targets = values
            .iter()
            .map(|(path, value)| (path.as_path(), (*value).min(5)))
            .collect::<HashMap<_, _>>();
        let mut shared = self.shared.lock().unwrap();
        let Shared {
            assets,
            revision,
            status: shared_status,
            error,
            ..
        } = &mut *shared;
        {
            let mut assets = assets.write().unwrap();
            for asset in assets.iter_mut() {
                if let Some(&value) = targets.get(asset.path.as_path()) {
                    asset.star = value;
                }
            }
        }
        *revision = revision.wrapping_add(1);
        *shared_status = status(updated);
        *error = None;
        Ok(updated)
    }

    fn record_undo(&self, label: impl Into<String>, action: UndoAction) {
        self.undo.lock().unwrap().record(label, action);
    }

    pub fn can_undo(&self) -> bool {
        self.undo.lock().unwrap().can_undo()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.lock().unwrap().depth()
    }

    pub fn peek_undo_label(&self) -> Option<String> {
        self.undo.lock().unwrap().peek_label().map(str::to_string)
    }

    /// 撤销上一条可逆编辑；失败时条目保留，本次改动已由 DB 事务保证不半写。
    pub fn undo_last(&self) -> Result<UndoOutcome> {
        let mut undo = self.undo.lock().unwrap();
        undo.undo_last(|entry| self.apply_undo(entry))
    }

    fn apply_undo(&self, entry: &UndoEntry) -> Result<usize> {
        match &entry.action {
            UndoAction::Favorite { changes } => self.apply_favorite_values(changes, |updated| {
                StatusMessage::keyed(
                    "notice.undo.favorite",
                    format!("已撤销「{}」· 恢复 {updated} 张收藏", entry.label),
                    vec![("label", entry.label.clone()), ("n", updated.to_string())],
                )
            }),
            UndoAction::Star { changes } => self.apply_star_values(changes, |updated| {
                StatusMessage::keyed(
                    "notice.undo.star",
                    format!("已撤销「{}」· 恢复 {updated} 张星级", entry.label),
                    vec![("label", entry.label.clone()), ("n", updated.to_string())],
                )
            }),
            UndoAction::ManualTagsAdded { paths, name } => {
                let affected = Db::open(&self.db_path)?.remove_manual_tags(paths, name)?;
                self.reload_after_tag_change(StatusMessage::keyed(
                    "notice.undo.tag_removed",
                    format!(
                        "已撤销「{}」· 移除手工标签 #{name} · {affected} 张",
                        entry.label
                    ),
                    vec![
                        ("label", entry.label.clone()),
                        ("name", name.clone()),
                        ("n", affected.to_string()),
                    ],
                ))?;
                Ok(affected)
            }
            UndoAction::TagsRemoved { rows, .. } => {
                Db::open(&self.db_path)?.restore_tag_rows(rows)?;
                let affected = rows
                    .iter()
                    .map(|row| row.path.as_path())
                    .collect::<HashSet<_>>()
                    .len();
                self.reload_after_tag_change(StatusMessage::keyed(
                    "notice.undo.tags_restored",
                    format!("已撤销「{}」· 恢复 {affected} 张的标签", entry.label),
                    vec![("label", entry.label.clone()), ("n", affected.to_string())],
                ))?;
                Ok(affected)
            }
        }
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        Db::open(&self.db_path)
            .ok()
            .and_then(|db| db.setting(key).ok().flatten())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        Db::open(&self.db_path)?.set_setting(key, value)
    }

    pub fn list_tags(&self) -> Result<Vec<TagSummary>> {
        let roots = self.all_folder_strings();
        Db::open(&self.db_path)?.list_tags_in(&roots)
    }

    /// 全词表 + 当前图库用量；未使用的标签保留 0 次，供补全使用。
    pub fn tag_vocabulary(&self) -> Result<Vec<TagSummary>> {
        let roots = self.all_folder_strings();
        let db = Db::open(&self.db_path)?;
        let used = db.list_tags_in(&roots)?;
        let names = db.list_tag_names()?;
        let mut used = used
            .into_iter()
            .map(|tag| (tag.name.clone(), tag))
            .collect::<HashMap<_, _>>();
        let mut vocabulary = names
            .into_iter()
            .map(|(name, category)| {
                used.remove(&name).unwrap_or(TagSummary {
                    name,
                    category,
                    count: 0,
                    manual_count: 0,
                })
            })
            .collect::<Vec<_>>();
        vocabulary.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        Ok(vocabulary)
    }

    pub fn set_source_alias(&self, root: &Path, alias: &str) -> Result<()> {
        let root = absolute(root.to_path_buf());
        let alias = alias.trim();
        let mut aliases = {
            let shared = self.shared.lock().unwrap();
            if !shared.roots.contains(&root) {
                bail!("来源不存在: {}", root.display());
            }
            shared.source_aliases.clone()
        };
        if alias.is_empty() {
            aliases.remove(&root);
        } else {
            aliases.insert(root.clone(), alias.to_string());
        }
        let values = aliases
            .iter()
            .map(|(path, alias)| (path.to_string_lossy().to_string(), alias.to_string()))
            .collect::<HashMap<_, _>>();
        Db::open(&self.db_path)?
            .set_setting("library.source_aliases", &serde_json::to_string(&values)?)?;
        let mut shared = self.shared.lock().unwrap();
        shared.source_aliases = aliases;
        shared.revision = shared.revision.wrapping_add(1);
        if alias.is_empty() {
            set_status!(
                shared,
                "notice.source.alias_reset",
                "已恢复来源默认名称 · {path}",
                path = root.display()
            );
        } else {
            set_status!(
                shared,
                "notice.source.alias_set",
                "已重命名来源为 {alias}",
                alias = alias
            );
        }
        shared.error = None;
        Ok(())
    }

    pub fn set_tag_blocked(&self, name: &str, blocked: bool) -> Result<()> {
        let name = normalize_tag_name(name);
        if name.is_empty() {
            bail!("标签名不能为空");
        }
        let mut values = {
            let shared = self.shared.lock().unwrap();
            shared.blocked_tags.iter().cloned().collect::<HashSet<_>>()
        };
        let changed = if blocked {
            values.insert(name.clone())
        } else {
            values.remove(&name)
        };
        if !changed {
            return Ok(());
        }
        let mut list = values.into_iter().collect::<Vec<_>>();
        list.sort();
        Db::open(&self.db_path)?.set_setting("tags.blocked", &serde_json::to_string(&list)?)?;
        let mut shared = self.shared.lock().unwrap();
        shared.blocked_tags = list.into_iter().collect();
        shared.revision = shared.revision.wrapping_add(1);
        if blocked {
            set_status!(
                shared,
                "notice.tags.blocked",
                "已屏蔽标签 #{name}",
                name = name
            );
        } else {
            set_status!(
                shared,
                "notice.tags.unblocked",
                "已取消屏蔽标签 #{name}",
                name = name
            );
        }
        shared.error = None;
        Ok(())
    }

    fn reload_after_tag_change(&self, status: StatusMessage) -> Result<()> {
        let roots = self.all_folder_strings();
        let db = Db::open(&self.db_path)?;
        let assets = load_tile_thumbs(db.load_library(&roots)?);
        let aliases = db.load_tag_aliases()?;
        let mut shared = self.shared.lock().unwrap();
        let target = shared.assets.clone();
        *target.write().unwrap() = assets;
        {
            let assets = target.read().unwrap();
            shared.counts = CountAccumulator::from_assets(&assets);
            shared.dedup.rebuild(&assets);
        }
        shared.tag_aliases = aliases;
        shared.revision = shared.revision.wrapping_add(1);
        shared.set_status_message(status);
        shared.error = None;
        Ok(())
    }

    pub fn rename_tag(&self, old: &str, new: &str) -> Result<usize> {
        let affected = Db::open(&self.db_path)?.rename_tag(old, new)?;
        self.reload_after_tag_change(StatusMessage::keyed(
            "notice.tags.renamed",
            format!("已重命名标签 #{old} → #{new} · 影响 {affected} 张"),
            vec![
                ("old", old.to_string()),
                ("new", new.to_string()),
                ("n", affected.to_string()),
            ],
        ))?;
        Ok(affected)
    }

    pub fn merge_tags(&self, source: &str, target: &str) -> Result<usize> {
        let affected = Db::open(&self.db_path)?.merge_tags(source, target)?;
        self.reload_after_tag_change(StatusMessage::keyed(
            "notice.tags.merged",
            format!("已合并标签 #{source} → #{target} · 影响 {affected} 张"),
            vec![
                ("source", source.to_string()),
                ("target", target.to_string()),
                ("n", affected.to_string()),
            ],
        ))?;
        Ok(affected)
    }

    /// 兼容旧调用：不记录视图状态，按默认视图保存。
    pub fn save_saved_search(
        &self,
        name: &str,
        filter: &Filter,
        query: &str,
    ) -> Result<SavedSearch> {
        self.save_saved_search_with_view(name, filter, query, &SavedSearchView::default())
    }

    /// 保存集合时同时记录当前排序/视图/窗格状态；同名冲突由 DB 返回可判定错误。
    pub fn save_saved_search_with_view(
        &self,
        name: &str,
        filter: &Filter,
        query: &str,
        view: &SavedSearchView,
    ) -> Result<SavedSearch> {
        let db = Db::open(&self.db_path)?;
        let saved = db.create_saved_search(name, filter, query, view)?;
        let saved_searches = db.load_saved_searches()?;
        let mut shared = self.shared.lock().unwrap();
        shared.saved_searches = saved_searches;
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(
            shared,
            "notice.saved_search.saved",
            "已保存智能集合「{name}」",
            name = saved.name.clone()
        );
        shared.error = None;
        Ok(saved)
    }

    /// 重命名不改 id，也不改手动顺序。
    pub fn rename_saved_search(&self, id: i64, name: &str) -> Result<SavedSearch> {
        let db = Db::open(&self.db_path)?;
        let saved = db.rename_saved_search(id, name)?;
        let saved_searches = db.load_saved_searches()?;
        let mut shared = self.shared.lock().unwrap();
        shared.saved_searches = saved_searches;
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(
            shared,
            "notice.saved_search.renamed",
            "已重命名智能集合为「{name}」",
            name = saved.name.clone()
        );
        shared.error = None;
        Ok(saved)
    }

    /// 用当前筛选/搜索/视图覆盖集合内容；集合 id 与名称不变。
    pub fn update_saved_search(
        &self,
        id: i64,
        filter: &Filter,
        query: &str,
        view: &SavedSearchView,
    ) -> Result<SavedSearch> {
        let db = Db::open(&self.db_path)?;
        let saved = db.update_saved_search(id, filter, query, view)?;
        let saved_searches = db.load_saved_searches()?;
        let mut shared = self.shared.lock().unwrap();
        shared.saved_searches = saved_searches;
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(
            shared,
            "notice.saved_search.updated",
            "已用当前视图更新集合「{name}」",
            name = saved.name.clone()
        );
        shared.error = None;
        Ok(saved)
    }

    pub fn set_saved_search_pinned(&self, id: i64, pinned: bool) -> Result<SavedSearch> {
        let db = Db::open(&self.db_path)?;
        let saved = db.set_saved_search_pinned(id, pinned)?;
        let saved_searches = db.load_saved_searches()?;
        let mut shared = self.shared.lock().unwrap();
        shared.saved_searches = saved_searches;
        shared.revision = shared.revision.wrapping_add(1);
        if pinned {
            set_status!(shared, "notice.saved_search.pinned", "已置顶智能集合");
        } else {
            set_status!(shared, "notice.saved_search.unpinned", "已取消置顶智能集合");
        }
        shared.error = None;
        Ok(saved)
    }

    /// 侧栏拖动排序：必须传入全部集合 id 的新顺序。
    pub fn reorder_saved_searches(&self, ordered_ids: &[i64]) -> Result<()> {
        let db = Db::open(&self.db_path)?;
        db.reorder_saved_searches(ordered_ids)?;
        let saved_searches = db.load_saved_searches()?;
        let mut shared = self.shared.lock().unwrap();
        shared.saved_searches = saved_searches;
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(
            shared,
            "notice.saved_search.reordered",
            "已调整智能集合顺序"
        );
        shared.error = None;
        Ok(())
    }

    pub fn delete_saved_search(&self, id: i64) -> Result<()> {
        let db = Db::open(&self.db_path)?;
        db.delete_saved_search(id)?;
        let saved_searches = db.load_saved_searches()?;
        let mut shared = self.shared.lock().unwrap();
        shared.saved_searches = saved_searches;
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(shared, "notice.saved_search.deleted", "已删除智能集合");
        shared.error = None;
        Ok(())
    }

    /// 手动相册列表（含计数）；每次从 DB 现查，增删后立即可见。
    pub fn collections(&self) -> Result<Vec<Collection>> {
        Db::open(&self.db_path)?.load_collections()
    }

    pub fn create_collection(&self, name: &str) -> Result<Collection> {
        let collection = Db::open(&self.db_path)?.create_collection(name)?;
        let mut shared = self.shared.lock().unwrap();
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(
            shared,
            "notice.album.created",
            "已新建相册「{name}」",
            name = collection.name.clone()
        );
        shared.error = None;
        Ok(collection)
    }

    pub fn rename_collection(&self, id: i64, name: &str) -> Result<Collection> {
        let collection = Db::open(&self.db_path)?.rename_collection(id, name)?;
        let mut shared = self.shared.lock().unwrap();
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(
            shared,
            "notice.album.renamed",
            "已重命名相册为「{name}」",
            name = collection.name.clone()
        );
        shared.error = None;
        Ok(collection)
    }

    /// 删除相册只删相册与关系行，资产仍在图库中。
    pub fn delete_collection(&self, id: i64) -> Result<()> {
        let removed = Db::open(&self.db_path)?.delete_collection(id)?;
        if removed == 0 {
            bail!("相册不存在: {id}");
        }
        let mut shared = self.shared.lock().unwrap();
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(shared, "notice.album.deleted", "已删除相册（未删除图片）");
        shared.error = None;
        Ok(())
    }

    pub fn add_assets_to_collection(&self, id: i64, paths: &[PathBuf]) -> Result<usize> {
        let added = Db::open(&self.db_path)?.add_assets_to_collection(id, paths)?;
        let mut shared = self.shared.lock().unwrap();
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(
            shared,
            "notice.album.added",
            "已向相册加入 {added} 张图片",
            added = added
        );
        shared.error = None;
        Ok(added)
    }

    pub fn remove_assets_from_collection(&self, id: i64, paths: &[PathBuf]) -> Result<usize> {
        let removed = Db::open(&self.db_path)?.remove_assets_from_collection(id, paths)?;
        let mut shared = self.shared.lock().unwrap();
        shared.revision = shared.revision.wrapping_add(1);
        set_status!(
            shared,
            "notice.album.removed",
            "已从相册移出 {removed} 张图片",
            removed = removed
        );
        shared.error = None;
        Ok(removed)
    }

    pub fn collection_assets(&self, id: i64) -> Result<Vec<Asset>> {
        Db::open(&self.db_path)?.load_collection_assets(id)
    }

    pub fn collection_paths(&self, id: i64) -> Result<Vec<PathBuf>> {
        Db::open(&self.db_path)?.collection_paths(id)
    }

    pub fn asset_collections(&self, path: &Path) -> Result<Vec<Collection>> {
        Db::open(&self.db_path)?.asset_collections(path)
    }

    /// 导出相册路径清单（不复制文件）；已存在的目标文件不会被覆盖。
    pub fn export_collection_paths(&self, id: i64, destination: &Path) -> Result<usize> {
        Db::open(&self.db_path)?.export_collection_paths(id, destination)
    }

    pub fn retry_failed(&self) -> Result<usize> {
        let roots = self.all_folder_strings();
        let db = Db::open(&self.db_path)?;
        let mut total = 0;
        for root in &roots {
            total += db.retry_failed(root)?;
        }
        Ok(total)
    }

    fn root_strings(&self) -> Vec<String> {
        self.shared.lock().unwrap().local_folders()
    }

    /// 加载/搜索/标签统计使用：本地 roots + 远端只读来源 locator。
    fn all_folder_strings(&self) -> Vec<String> {
        self.shared.lock().unwrap().all_folders()
    }

    /// 重算/审核后把受影响的资产从 DB 读回共享列表，计数与筛选同步更新。
    fn sync_assets(&self, paths: &[PathBuf]) -> Result<()> {
        let db = Db::open(&self.db_path)?;
        let mut updated = Vec::new();
        for path in paths {
            if let Ok(asset) = db.load_asset(path) {
                updated.push(asset);
            }
        }
        let updated = load_tile_thumbs(updated);
        let mut shared = self.shared.lock().unwrap();
        for asset in updated {
            shared.upsert(asset);
        }
        shared.revision = shared.revision.wrapping_add(1);
        Ok(())
    }

    pub fn tag_thresholds(&self) -> Result<TagThresholds> {
        Db::open(&self.db_path)?.tag_thresholds()
    }

    pub fn set_category_threshold(&self, category: &str, value: f32) -> Result<f32> {
        let value = Db::open(&self.db_path)?.set_category_threshold(category, value)?;
        let mut shared = self.shared.lock().unwrap();
        set_status!(
            shared,
            "notice.tag.threshold_category",
            "{category} 阈值已设为 {value}",
            category = category,
            value = format!("{value:.3}")
        );
        shared.error = None;
        shared.revision = shared.revision.wrapping_add(1);
        Ok(value)
    }

    pub fn set_tag_threshold(&self, tag: &str, value: Option<f32>) -> Result<Option<f32>> {
        let value = Db::open(&self.db_path)?.set_tag_threshold(tag, value)?;
        let mut shared = self.shared.lock().unwrap();
        if let Some(value) = value {
            set_status!(
                shared,
                "notice.tag.threshold_tag",
                "标签 #{tag} 阈值已设为 {value}",
                tag = tag,
                value = format!("{value:.3}")
            );
        } else {
            set_status!(
                shared,
                "notice.tag.threshold_reset",
                "标签 #{tag} 已恢复类别阈值",
                tag = tag
            );
        }
        shared.error = None;
        shared.revision = shared.revision.wrapping_add(1);
        Ok(value)
    }

    /// 仅用已存候选重算；候选缺失的资产计入 skipped，不会自动调用模型。
    pub fn recompute_tag_thresholds(&self, paths: &[PathBuf]) -> Result<TagRecomputeSummary> {
        if paths.is_empty() {
            return Ok(TagRecomputeSummary::default());
        }
        let roots = self.shared.lock().unwrap().roots.clone();
        validate_under_roots(&roots, paths)?;
        let summary = Db::open(&self.db_path)?.recompute_thresholds(paths)?;
        self.sync_assets(paths)?;
        let mut shared = self.shared.lock().unwrap();
        set_status!(
            shared,
            "notice.tag.recomputed",
            "阈值重算完成 · {updated} 张更新 · {skipped} 张缺候选",
            updated = summary.updated,
            skipped = summary.skipped
        );
        shared.error = None;
        shared.revision = shared.revision.wrapping_add(1);
        Ok(summary)
    }

    pub fn pending_tag_reviews(&self, limit: usize) -> Result<Vec<TagCandidateReview>> {
        let folders = self.all_folder_strings();
        Db::open(&self.db_path)?.pending_tag_candidates(&folders, limit)
    }

    pub fn review_tag_candidate(
        &self,
        path: &Path,
        tag: &str,
        state: TagReviewState,
    ) -> Result<()> {
        Db::open(&self.db_path)?.review_tag_candidate(path, tag, state)?;
        self.sync_assets(&[path.to_path_buf()])?;
        let mut shared = self.shared.lock().unwrap();
        match state {
            TagReviewState::Accepted => {
                set_status!(
                    shared,
                    "notice.tag.candidate_accepted",
                    "已接受候选 #{tag}",
                    tag = tag
                );
            }
            TagReviewState::Ignored => {
                set_status!(
                    shared,
                    "notice.tag.candidate_ignored",
                    "已忽略候选 #{tag}",
                    tag = tag
                );
            }
            TagReviewState::Pending => {
                set_status!(
                    shared,
                    "notice.tag.candidate_pending",
                    "候选 #{tag} 已恢复待审",
                    tag = tag
                );
            }
        }
        shared.error = None;
        Ok(())
    }

    pub fn review_asset_candidates(&self, path: &Path, state: TagReviewState) -> Result<usize> {
        let changed = Db::open(&self.db_path)?.review_asset_candidates(path, state)?;
        self.sync_assets(&[path.to_path_buf()])?;
        let mut shared = self.shared.lock().unwrap();
        set_status!(
            shared,
            "notice.tag.batch_reviewed",
            "已批量处理 {changed} 条候选",
            changed = changed
        );
        shared.error = None;
        Ok(changed)
    }

    /// 选中/当前视图重打标：有候选先做阈值重算，缺候选才入队；manual 标签始终保留。
    pub fn retag_paths(self: &Arc<Self>, paths: &[PathBuf]) -> Result<RetagSummary> {
        if paths.is_empty() {
            return Ok(RetagSummary::default());
        }
        let roots = self.shared.lock().unwrap().roots.clone();
        validate_under_roots(&roots, paths)?;
        let summary = Db::open(&self.db_path)?.retag_paths(paths)?;
        self.sync_assets(paths)?;
        let (paused, scanning) = {
            let mut shared = self.shared.lock().unwrap();
            set_status!(
                shared,
                "notice.tag.retag",
                "重打标 · {recomputed} 张按候选重算 · {queued} 张已入队",
                recomputed = summary.recomputed,
                queued = summary.queued
            );
            shared.error = None;
            shared.revision = shared.revision.wrapping_add(1);
            (shared.tag_status.paused, shared.scanning)
        };
        if summary.queued > 0
            && !paused
            && !scanning
            && let Err(error) = self.resume_tag_queue()
        {
            log::warn!("start tag worker after retag: {error:#}");
        }
        Ok(summary)
    }

    pub fn prioritize_tag_jobs(&self, paths: &[PathBuf], priority: i64) -> Result<usize> {
        if paths.is_empty() {
            return Ok(0);
        }
        Db::open(&self.db_path)?.prioritize_tag_jobs(paths, priority)
    }

    pub fn tag_job_errors(&self, limit: usize) -> Result<Vec<TagJobError>> {
        Db::open(&self.db_path)?.tag_job_errors(&self.all_folder_strings(), limit)
    }

    pub fn pause_tag_queue(&self) {
        {
            let mut shared = self.shared.lock().unwrap();
            shared.pause_tag_queue();
            set_status!(
                shared,
                "notice.tag_queue.paused",
                "打标已暂停 · 当前批完成后不再认领新任务"
            );
            shared.error = None;
            shared.revision = shared.revision.wrapping_add(1);
        }
        log::info!("tag queue paused");
    }

    pub fn cancel_tag_queue(&self) {
        {
            let mut shared = self.shared.lock().unwrap();
            shared.cancel_tag_queue();
            set_status!(
                shared,
                "notice.tag_queue.cancelling",
                "正在取消打标 · 已完成结果会保留"
            );
            shared.error = None;
            shared.revision = shared.revision.wrapping_add(1);
        }
        log::info!("tag queue cancel requested");
    }

    /// 继续打标：不再扫描磁盘，直接消费 pending jobs；已暂停/取消的标志会清除。
    pub fn resume_tag_queue(self: &Arc<Self>) -> Result<()> {
        {
            let shared = self.shared.lock().unwrap();
            if shared.scanning {
                bail!("扫描进行中，暂不能单独继续打标队列");
            }
        }
        let mut worker = self.tag_worker.lock().unwrap();
        if *worker {
            let mut shared = self.shared.lock().unwrap();
            shared.resume_tag_queue();
            set_status!(shared, "notice.tag_queue.running", "打标已在运行");
            return Ok(());
        }
        *worker = true;
        drop(worker);
        {
            let mut shared = self.shared.lock().unwrap();
            shared.resume_tag_queue();
            set_status!(shared, "notice.tag_queue.resuming", "继续打标...");
            shared.error = None;
            shared.revision = shared.revision.wrapping_add(1);
        }
        let state = self.clone();
        let spawned = std::thread::Builder::new()
            .name("kanalib-tagger".into())
            .spawn(move || {
                let result = run_tag_worker(&state);
                if let Err(error) = result {
                    let mut shared = state.shared.lock().unwrap();
                    shared.tag_status.last_error = Some(format!("{error:#}"));
                    shared.tag_status.paused = true;
                    set_status!(shared, "notice.tag_queue.failed_paused", "打标失败，已暂停");
                    shared.error = Some(format!("{error:#}"));
                    shared.revision = shared.revision.wrapping_add(1);
                }
                *state.tag_worker.lock().unwrap() = false;
            });
        if spawned.is_err() {
            *self.tag_worker.lock().unwrap() = false;
            let mut shared = self.shared.lock().unwrap();
            shared.error = Some("无法创建打标线程".into());
            bail!("无法创建打标线程");
        }
        Ok(())
    }

    pub fn tag_queue_status(&self) -> TagQueueStatus {
        let mut status = self.shared.lock().unwrap().tag_status.clone();
        if let Ok(db) = Db::open(&self.db_path) {
            let folders = self.all_folder_strings();
            if let Ok(totals) = db.tag_queue_totals(&folders) {
                status.pending = totals.pending;
                status.running = totals.running;
                status.error = totals.error;
                status.done = totals.done;
            }
            if let Ok(errors) = db.tag_job_errors(&folders, 1)
                && let Some(error) = errors.first()
            {
                status.last_error = error.last_error.clone();
                status.last_error_path = Some(error.path.clone());
            }
        }
        status
    }

    pub fn allow_cpu_tagging(&self) -> bool {
        Db::open(&self.db_path)
            .map(|db| db.allow_cpu_tagging())
            .unwrap_or(false)
    }

    pub fn set_allow_cpu_tagging(&self, allow: bool) -> Result<()> {
        Db::open(&self.db_path)?.set_allow_cpu_tagging(allow)?;
        let mut shared = self.shared.lock().unwrap();
        if allow {
            set_status!(
                shared,
                "notice.tag_queue.cpu_allowed",
                "已允许 CPU 慢速打标；继续队列后生效"
            );
        } else {
            set_status!(
                shared,
                "notice.tag_queue.gpu_paused",
                "GPU 不可用时默认暂停打标"
            );
        }
        shared.error = None;
        shared.revision = shared.revision.wrapping_add(1);
        Ok(())
    }

    pub fn cancel_pending_cleanup(&self) {
        let mut shared = self.shared.lock().unwrap();
        let Some(pending) = shared.pending_cleanup.take() else {
            return;
        };
        shared.error = None;
        set_status!(
            shared,
            "notice.cleanup.kept",
            "已保留 {n} 张缺失图片记录",
            n = pending.paths.len()
        );
        shared.revision = shared.revision.wrapping_add(1);
    }

    /// 用户在弹窗中确认后，移除完整扫描确认缺失的资产记录；不触碰磁盘文件。
    pub fn confirm_pending_cleanup(&self) -> Result<usize> {
        let pending = self.shared.lock().unwrap().pending_cleanup.clone();
        let Some(pending) = pending else {
            return Ok(0);
        };
        let db = Db::open(&self.db_path)?;
        // 确认弹窗可能停留很久；期间文件可能被恢复/重新出现，删除前必须复查磁盘。
        let paths = pending
            .paths
            .iter()
            .filter(|path| match std::fs::symlink_metadata(path) {
                Ok(_) => false,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
                // 权限错误等瞬态问题不能当成文件已删除，否则会误删记录。
                Err(_) => false,
            })
            .cloned()
            .collect::<Vec<_>>();
        let kept = pending.paths.len() - paths.len();
        let removed = if paths.is_empty() {
            0
        } else {
            db.delete_assets(&paths)?
        };
        let mut queue = JobCounts::default();
        for root in &pending.roots {
            let root = root.to_string_lossy();
            if let Ok(counts) = db.tag_job_counts(&root) {
                queue.pending += counts.pending;
                queue.running += counts.running;
                queue.error += counts.error;
            }
        }
        let removed_paths = paths.iter().cloned().collect::<HashSet<_>>();
        let mut shared = self.shared.lock().unwrap();
        shared.pending_cleanup = None;
        shared.remove_assets(&removed_paths);
        shared.refresh_after_removal(&removed_paths);
        shared.set_queue_counts(queue.pending, queue.running, queue.error);
        shared.error = None;
        if kept > 0 {
            set_status!(
                shared,
                "notice.cleanup.removed_kept",
                "已从图库移除 {removed} 张缺失记录，保留 {kept} 张已恢复文件",
                removed = removed,
                kept = kept
            );
        } else {
            set_status!(
                shared,
                "notice.cleanup.removed",
                "已从图库移除 {removed} 张缺失图片记录",
                removed = removed
            );
        }
        shared.revision = shared.revision.wrapping_add(1);
        Ok(removed)
    }

    /// 容错重解单张图片：重建预览缓存并用容错模式重新打标，不修改原文件。
    pub fn repair_asset(self: &Arc<Self>, path: PathBuf) -> Result<()> {
        {
            let shared = self.shared.lock().unwrap();
            if shared.scanning {
                bail!("图库扫描进行中，完成后再修复");
            }
        }
        let state = self.clone();
        let label = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        {
            let mut shared = self.shared.lock().unwrap();
            set_status!(
                shared,
                "notice.repair.running",
                "修复中 · {label}",
                label = label.clone()
            );
            shared.error = None;
            shared.revision = shared.revision.wrapping_add(1);
        }
        let thread_path = path.clone();
        let spawned = std::thread::Builder::new()
            .name("kanalib-repair".into())
            .spawn(move || {
                if let Err(error) = state.repair_asset_blocking(&thread_path) {
                    log::warn!("repair {}: {error:#}", thread_path.display());
                    let mut shared = state.shared.lock().unwrap();
                    shared.error = Some(format!("修复失败：{error:#}"));
                    set_status!(
                        shared,
                        "notice.repair.failed",
                        "修复失败 · {label}",
                        label = label.clone()
                    );
                    shared.revision = shared.revision.wrapping_add(1);
                }
            });
        if spawned.is_err() {
            let mut shared = self.shared.lock().unwrap();
            shared.error = Some("无法创建修复线程".into());
            set_status!(shared, "notice.repair.failed_plain", "修复失败");
            shared.revision = shared.revision.wrapping_add(1);
        }
        Ok(())
    }

    fn repair_asset_blocking(&self, path: &Path) -> Result<()> {
        let (mtime, bytes) = {
            let shared = self.shared.lock().unwrap();
            let assets = shared.assets.read().unwrap();
            let asset = assets
                .iter()
                .find(|asset| asset.path == path)
                .with_context(|| format!("资产不存在：{}", path.display()))?;
            (asset.mtime, asset.bytes)
        };
        let db = Db::open(&self.db_path)?;
        std::fs::create_dir_all(&self.cache_dir)?;
        let target = thumb_target(path, &self.cache_dir, mtime, bytes, 1);
        let outcome = repair_file(path, &target, Some(512))
            .with_context(|| format!("容错解码 {}", path.display()))?;
        // F-064：修复副本同样要落到 sRGB，避免与正常缩略图颜色不一致。
        let profile = color::source_profile(path);
        if profile.needs_conversion()
            && let Err(error) = color::convert_file_to_srgb(&target, &profile)
        {
            log::warn!(
                "color-manage repaired thumbnail {}: {error:#}; keeping untagged cache",
                target.display()
            );
        }
        let tile = ensure_tile_thumb(&target);
        let mut asset = db.update_media(
            path,
            Some(&target),
            outcome.width,
            outcome.height,
            outcome.damage.as_deref(),
        )?;
        db.record_thumb_source(&target, path, mtime, bytes, 1)?;
        asset.tile_thumb = tile;
        {
            let mut shared = self.shared.lock().unwrap();
            shared.upsert(asset);
            set_status!(
                shared,
                "notice.repair.cache_rebuilt_loading",
                "预览缓存已重建 · 加载打标模型..."
            );
            shared.revision = shared.revision.wrapping_add(1);
        }

        let (mut sidecar, ready) = match Sidecar::spawn() {
            Ok(value) => value,
            Err(error) => {
                let mut shared = self.shared.lock().unwrap();
                shared.error = Some(format!("预览已重建，但打标模型加载失败：{error:#}"));
                set_status!(
                    shared,
                    "notice.repair.cache_rebuilt_incomplete",
                    "预览已重建，打标未完成"
                );
                shared.revision = shared.revision.wrapping_add(1);
                return Ok(());
            }
        };
        {
            let mut shared = self.shared.lock().unwrap();
            shared.sidecar_device = Some(if ready.half {
                format!("{} · FP16", ready.device)
            } else {
                ready.device
            });
            set_status!(
                shared,
                "notice.repair.cache_rebuilt_retag",
                "预览已重建 · 重新打标..."
            );
            shared.revision = shared.revision.wrapping_add(1);
        }
        let item = sidecar
            .tag(&[path.to_path_buf()])?
            .into_iter()
            .next()
            .context("sidecar 未返回打标结果")?;
        if item.ok {
            let updated = {
                let shared = self.shared.lock().unwrap();
                let existing = shared
                    .assets
                    .read()
                    .unwrap()
                    .iter()
                    .find(|asset| asset.path == path)
                    .cloned();
                existing.map(|mut asset| {
                    asset.width = item.width.unwrap_or(asset.width);
                    asset.height = item.height.unwrap_or(asset.height);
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
            let Some(asset) = updated else {
                bail!("资产在修复期间被移除：{}", path.display());
            };
            let mut stored = db.store_tag_result(&asset, item.candidates.as_deref())?;
            if stored.width == 0 && asset.width > 0 {
                stored.width = asset.width;
                stored.height = asset.height;
            }
            let damage = stored.damage.clone();
            let name = stored.title();
            {
                let mut shared = self.shared.lock().unwrap();
                shared.upsert(stored);
                if let Some(damage) = damage {
                    set_status!(
                        shared,
                        "notice.repair.done_damage",
                        "修复完成（{damage}） · {name}",
                        damage = damage,
                        name = name
                    );
                } else {
                    set_status!(
                        shared,
                        "notice.repair.done",
                        "修复完成，文件可正常读取 · {name}",
                        name = name
                    );
                }
                shared.revision = shared.revision.wrapping_add(1);
            }
        } else {
            let error = item
                .error
                .clone()
                .unwrap_or_else(|| "图片解码失败".to_string());
            if let Some(detail) = &item.error_detail {
                log::warn!("sidecar detail {}: {detail}", item.path);
            }
            let attempts = db.mark_error(path, &error, item.damage.as_deref())?;
            let updated = {
                let shared = self.shared.lock().unwrap();
                let mut asset = shared
                    .assets
                    .read()
                    .unwrap()
                    .iter()
                    .find(|asset| asset.path == path)
                    .cloned();
                if let Some(asset) = asset.as_mut() {
                    asset.error = Some(error.clone());
                    asset.damage = item.damage.clone();
                    asset.tag_attempts = attempts;
                }
                asset
            };
            if let Some(asset) = updated {
                let mut shared = self.shared.lock().unwrap();
                shared.upsert(asset);
                shared.error = Some(format!("预览已重建，但仍无法打标：{error}"));
                set_status!(
                    shared,
                    "notice.repair.incomplete",
                    "修复未完成 · 文件仍不可完整读取"
                );
                shared.revision = shared.revision.wrapping_add(1);
            }
        }
        Ok(())
    }

    /// 把容错重编码的结果另存为新文件；原文件不会被改写。
    pub fn export_repaired_copy(self: &Arc<Self>, path: PathBuf, output: PathBuf) -> Result<()> {
        let state = self.clone();
        let label = output
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| output.display().to_string());
        {
            let mut shared = self.shared.lock().unwrap();
            set_status!(
                shared,
                "notice.repair.exporting",
                "正在导出修复副本 · {label}",
                label = label.clone()
            );
            shared.error = None;
            shared.revision = shared.revision.wrapping_add(1);
        }
        let thread_output = output.clone();
        let spawned = std::thread::Builder::new()
            .name("kanalib-repair-export".into())
            .spawn(move || match repair_file(&path, &thread_output, None) {
                Ok(outcome) => {
                    let mut shared = state.shared.lock().unwrap();
                    let path = thread_output.display().to_string();
                    if let Some(damage) = outcome.damage {
                        set_status!(
                            shared,
                            "notice.repair.exported_damage",
                            "已导出修复副本（{damage}） · {path}",
                            damage = damage,
                            path = path
                        );
                    } else {
                        set_status!(
                            shared,
                            "notice.repair.exported",
                            "已导出修复副本 · {path}",
                            path = path
                        );
                    }
                    shared.error = None;
                    shared.revision = shared.revision.wrapping_add(1);
                }
                Err(error) => {
                    log::warn!("export repair {}: {error:#}", path.display());
                    let mut shared = state.shared.lock().unwrap();
                    shared.error = Some(format!("导出修复副本失败：{error:#}"));
                    set_status!(shared, "notice.repair.export_failed", "导出修复副本失败");
                    shared.revision = shared.revision.wrapping_add(1);
                }
            });
        if spawned.is_err() {
            let mut shared = self.shared.lock().unwrap();
            shared.error = Some("无法创建导出线程".into());
            set_status!(shared, "notice.repair.export_failed", "导出修复副本失败");
            shared.revision = shared.revision.wrapping_add(1);
        }
        Ok(())
    }

    pub fn set_dedup_keeper(&self, key: &str, path: PathBuf, kind: GroupKind) -> bool {
        let review = {
            let mut shared = self.shared.lock().unwrap();
            let review = shared.dedup.set_keeper(key, &path, kind);
            if review.is_some() {
                shared.revision = shared.revision.wrapping_add(1);
            }
            review
        };
        let Some(review) = review else {
            return false;
        };
        match Db::open(&self.db_path).and_then(|db| db.save_duplicate_review(&review)) {
            Ok(()) => true,
            Err(error) => {
                log::warn!("save duplicate keeper: {error:#}");
                true
            }
        }
    }

    pub fn preselect_dedup(&self, kind: GroupKind) -> usize {
        let mut shared = self.shared.lock().unwrap();
        let selected = shared.dedup.preselect(kind);
        if selected > 0 {
            set_status!(
                shared,
                "notice.dedup.preselected",
                "已按规则预选 {selected} 组",
                selected = selected
            );
            shared.revision = shared.revision.wrapping_add(1);
        }
        selected
    }

    pub fn mark_dedup(&self, key: &str, state: ReviewState, kind: GroupKind) -> Result<()> {
        let review = {
            let mut shared = self.shared.lock().unwrap();
            shared.dedup.set_state(key, state, kind)
        };
        let Some(review) = review else {
            bail!("duplicate group not found: {key}");
        };
        Db::open(&self.db_path)?.save_duplicate_review(&review)?;
        let mut shared = self.shared.lock().unwrap();
        shared.error = None;
        shared.revision = shared.revision.wrapping_add(1);
        match state {
            ReviewState::Ignored => {
                set_status!(shared, "notice.dedup.marked_ignored", "已标记为不是重复");
            }
            ReviewState::Related => {
                set_status!(shared, "notice.dedup.marked_related", "已标记为相关变体");
            }
            ReviewState::Done => {
                set_status!(shared, "notice.dedup.marked_done", "已保留整组");
            }
            ReviewState::Pending => {
                set_status!(shared, "notice.dedup.marked_reopened", "已重新打开此组");
            }
        }
        Ok(())
    }

    pub fn set_similar_threshold(&self, threshold: u8) -> u8 {
        let threshold = clamp_similar_threshold(threshold);
        {
            let mut shared = self.shared.lock().unwrap();
            shared.dedup.similar_threshold = threshold;
            shared.revision = shared.revision.wrapping_add(1);
        }
        if let Err(error) = Db::open(&self.db_path)
            .and_then(|db| db.set_setting("dedup.similar_threshold", &threshold.to_string()))
        {
            log::warn!("save similar threshold: {error:#}");
        }
        threshold
    }

    /// 以当前图库中已存的 `phash` 查找单张锚点的相似图：不重新解码，也不触发扫描。
    /// 只读取内存快照；阈值收敛到 0–32，锚点不存在或没有 pHash 时返回可判定的错误。
    pub fn similar_to_anchor(
        &self,
        path: &Path,
        threshold: u8,
        limit: usize,
    ) -> Result<SimilarQueryResult> {
        let assets = self.shared.lock().unwrap().assets.clone();
        let snapshot = assets.read().unwrap();
        crate::dedup::similar_to_anchor(&snapshot, path, threshold, limit)
    }

    /// 预览候选阈值下的相似组数/成员数；只读估算，不改阈值、分组与既有评审状态。
    ///
    /// 密集链式库会退回精确全扫（与现有相似扫描同量级，10 万库约 2–3s），
    /// 因此 UI 侧应在后台线程调用，不要占着渲染线程。
    pub fn preview_similar_threshold(&self, threshold: u8) -> SimilarThresholdPreview {
        let assets = self.shared.lock().unwrap().assets.clone();
        let snapshot = assets.read().unwrap();
        crate::dedup::preview_similar_threshold(&snapshot, threshold)
    }

    pub fn add_protected_path(&self, path: PathBuf) -> Result<()> {
        let path = absolute(path);
        if !path.is_dir() {
            bail!("保护路径必须是文件夹: {}", path.display());
        }
        let paths = {
            let shared = self.shared.lock().unwrap();
            if shared
                .dedup
                .protected_paths
                .iter()
                .any(|item| protected_entries_equal(item, &path))
            {
                return Ok(());
            }
            let mut paths = shared.dedup.protected_paths.clone();
            paths.push(path.clone());
            paths
        };
        self.save_protected_paths(&paths)?;
        let mut shared = self.shared.lock().unwrap();
        shared.dedup.set_protected_paths(paths);
        shared.refresh_dedup();
        shared.error = None;
        set_status!(
            shared,
            "notice.dedup.protected_added_path",
            "已添加保护路径：{path}",
            path = path.display()
        );
        Ok(())
    }

    /// 添加保护项：已存在的文件夹按目录前缀；含通配符的文本按 glob，可相对。
    ///
    /// 返回当前图库的命中预览（添加前计算），设置页据此提示命中资产数。
    pub fn add_protected_entry(&self, entry: &str) -> Result<ProtectedPreview> {
        let path = normalize_protected_entry(entry)?;
        let preview = self.preview_protected_path(&path)?;
        let paths = {
            let shared = self.shared.lock().unwrap();
            if shared
                .dedup
                .protected_paths
                .iter()
                .any(|item| protected_entries_equal(item, &path))
            {
                return Ok(preview);
            }
            let mut paths = shared.dedup.protected_paths.clone();
            paths.push(path.clone());
            paths
        };
        self.save_protected_paths(&paths)?;
        let mut shared = self.shared.lock().unwrap();
        shared.dedup.set_protected_paths(paths);
        shared.refresh_dedup();
        shared.error = None;
        set_status!(
            shared,
            "notice.dedup.protected_added_entry",
            "已添加保护项：{path}",
            path = path.display()
        );
        Ok(preview)
    }

    /// 预览用户输入的保护项（文件夹或 glob）会命中当前图库多少资产。
    pub fn preview_protected_entry(&self, entry: &str) -> Result<ProtectedPreview> {
        let path = normalize_protected_entry(entry)?;
        self.preview_protected_path(&path)
    }

    /// 预览已保存保护条目的命中数；不要求普通目录仍然存在。
    pub fn preview_protected_path(&self, entry: &Path) -> Result<ProtectedPreview> {
        let matcher = ProtectedMatcher::from_entry(entry)?;
        let assets = self.shared.lock().unwrap().assets.clone();
        let assets = assets.read().unwrap();
        Ok(ProtectedPreview {
            matched: assets
                .iter()
                .filter(|asset| matcher.matches_entry(&asset.path))
                .count(),
            total: assets.len(),
        })
    }

    pub fn remove_protected_path(&self, path: &Path) -> Result<()> {
        let absolute_path = absolute(path.to_path_buf());
        let paths = {
            let shared = self.shared.lock().unwrap();
            let mut paths = shared.dedup.protected_paths.clone();
            let before = paths.len();
            paths.retain(|item| !protected_entries_equal(item, path));
            if paths.len() == before {
                // 旧调用方可能传入规范化前的路径；再按绝对路径比较一次。
                paths.retain(|item| item != &absolute_path);
            }
            if paths.len() == before {
                return Ok(());
            }
            paths
        };
        self.save_protected_paths(&paths)?;
        let mut shared = self.shared.lock().unwrap();
        shared.dedup.set_protected_paths(paths);
        shared.refresh_dedup();
        shared.error = None;
        set_status!(
            shared,
            "notice.dedup.protected_removed",
            "已移除保护路径：{path}",
            path = path.display()
        );
        Ok(())
    }

    fn save_protected_paths(&self, paths: &[PathBuf]) -> Result<()> {
        let values = paths
            .iter()
            .map(|path| {
                let text = path.to_string_lossy();
                if is_glob_pattern(&text) {
                    text.into_owned()
                } else {
                    crate::path_key::encode(path)
                }
            })
            .collect::<Vec<_>>();
        let json = serde_json::to_string(&values)?;
        Db::open(&self.db_path)?.set_setting("dedup.protected_paths", &json)
    }

    pub fn db_path(&self) -> PathBuf {
        self.db_path.clone()
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.cache_dir.clone()
    }

    /// `.kanalib` 数据目录；备份/恢复/待恢复标记都在这里。
    pub fn data_dir(&self) -> PathBuf {
        self.db_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// 备份计划（来自 `settings.backup.plan`）；解析失败回退默认值。
    pub fn backup_plan(&self) -> BackupPlan {
        Db::open(&self.db_path)
            .map(|db| backup::load_plan(&db))
            .unwrap_or_default()
    }

    /// 保存备份计划；值只写 `settings` JSON，不迁移 schema。
    pub fn set_backup_plan(&self, plan: &BackupPlan) -> Result<()> {
        let plan = plan.clone().sanitized();
        backup::save_plan(&Db::open(&self.db_path)?, &plan)?;
        let now = SystemTime::now();
        let last = backup::latest_managed_backup(&backup::backups_dir(&self.data_dir()))
            .map(|(_, time)| time);
        let next_due = plan.next_due_at(now, last);
        self.update_backup_status(|status| {
            status.plan = plan;
            status.next_due = next_due;
        });
        Ok(())
    }

    /// 备份状态快照：计划、最近一次备份、跳过原因、下次到期与待恢复标记。
    ///
    /// UI 只读；每次调用会打开一次数据库读取计划，不要放在每帧渲染的热路径。
    pub fn backup_status(&self) -> BackupStatus {
        let plan = self.backup_plan();
        let data_dir = self.data_dir();
        let latest = backup::latest_managed_backup(&backup::backups_dir(&data_dir));
        let last = latest.as_ref().map(|(_, time)| *time);
        let mut status = self
            .backup_runtime
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        status.plan = plan.clone();
        status.next_due = plan.next_due_at(SystemTime::now(), last);
        if status.last_path.is_none() {
            status.last_path = latest.map(|(path, _)| path);
            status.last_at = last;
        }
        status.pending_restore = backup::pending_restore(&data_dir);
        status
    }

    /// 立即备份：串行锁、扫描中拒绝、WAL checkpoint + 备份 + 完整性/计数校验；
    /// 计划启用时顺带按保留策略清理旧备份。可在后台线程调用。
    pub fn backup_now(&self) -> Result<crate::model::BackupReport> {
        let _guard = match self.backup_lock.try_lock() {
            Ok(guard) => guard,
            Err(_) => bail!("已有备份或恢复任务在进行，请稍候"),
        };
        if self.shared.lock().unwrap().scanning {
            bail!("图库正在扫描，数据库持续写入，请等待扫描结束后再备份。");
        }
        self.update_backup_status(|status| {
            status.running = true;
            status.last_error = None;
        });
        let result = self.backup_now_locked();
        self.update_backup_status(|status| {
            status.running = false;
            match &result {
                Ok(report) => {
                    status.last_at = Some(SystemTime::now());
                    status.last_path = Some(report.destination.clone());
                    status.last_error = None;
                    status.skipped_reason = None;
                    status.skipped_at = None;
                }
                Err(error) => {
                    status.last_error = Some(format!("{error:#}"));
                }
            }
        });
        result
    }

    fn backup_now_locked(&self) -> Result<crate::model::BackupReport> {
        let data_dir = self.data_dir();
        let dir = backup::ensure_backups_dir(&data_dir)?;
        let destination = backup::default_backup_path(&data_dir);
        let mut report = backup::backup_database(&self.db_path, &destination, false)?;
        let plan = self.backup_plan();
        if plan.enabled {
            match backup::prune_backups(&dir, &plan, SystemTime::now()) {
                Ok(prune) => {
                    if !prune.removed.is_empty() {
                        log::info!("backup retention removed {} files", prune.removed.len());
                    }
                    report.warnings.extend(prune.warnings);
                }
                Err(error) => {
                    log::warn!("backup retention: {error:#}");
                    report.warnings.push(format!("保留策略清理失败：{error:#}"));
                }
            }
        }
        Ok(report)
    }

    /// 恢复备份：扫描/打标运行时拒绝；校验候选并创建安全备份后暂存，
    /// 重启时由 [`AppState::open`] 应用。运行期不替换数据库。
    pub fn restore_backup(&self, candidate: &Path) -> Result<backup::RestoreReport> {
        let _guard = match self.backup_lock.try_lock() {
            Ok(guard) => guard,
            Err(_) => bail!("已有备份或恢复任务在进行，请稍候"),
        };
        if let Some(reason) = self.backup_block_reason() {
            bail!("{reason}，不能恢复备份");
        }
        self.update_backup_status(|status| {
            status.running = true;
            status.last_error = None;
        });
        let result = backup::stage_restore(&self.data_dir(), &self.db_path, candidate);
        self.update_backup_status(|status| {
            status.running = false;
            match &result {
                Ok(report) => {
                    status.pending_restore = backup::pending_restore(&self.data_dir());
                    status.last_error = None;
                    if let Some(warning) = report.warnings.first() {
                        log::warn!("restore warning: {warning}");
                    }
                }
                Err(error) => {
                    status.last_error = Some(format!("{error:#}"));
                }
            }
        });
        result
    }

    /// 自动备份调度：计划启用且到期、当前空闲时执行一次备份。
    ///
    /// 扫描或打标运行中只记录 `skipped_reason` 并等待下一轮；UI 后台线程与
    /// 测试都可以直接调用，不依赖调度线程。
    pub fn run_scheduled_backup(&self) -> Result<Option<crate::model::BackupReport>> {
        let plan = self.backup_plan();
        let now = SystemTime::now();
        if !plan.enabled {
            self.update_backup_status(|status| {
                status.plan = plan;
                status.next_due = None;
            });
            return Ok(None);
        }
        let last = backup::latest_managed_backup(&backup::backups_dir(&self.data_dir()))
            .map(|(_, time)| time);
        let due = plan.next_due_at(now, last).unwrap_or(now);
        self.update_backup_status(|status| {
            status.plan = plan;
            status.next_due = Some(due);
        });
        if now < due {
            return Ok(None);
        }
        if let Some(reason) = self.backup_block_reason() {
            let mut changed = false;
            self.update_backup_status(|status| {
                changed = status.skipped_reason.as_deref() != Some(reason);
                status.skipped_reason = Some(reason.to_string());
                status.skipped_at = Some(now);
            });
            if changed {
                log::info!("scheduled backup skipped: {reason}");
            }
            return Ok(None);
        }
        let report = self.backup_now()?;
        Ok(Some(report))
    }

    /// 启动轻量自动备份调度线程；已在运行或 headless 时为空操作。
    pub fn start_backup_scheduler(self: &Arc<Self>) {
        // `watch_allowed` 为 false 的测试/headless 路径不启动后台线程。
        if !self.watch_allowed {
            return;
        }
        let mut guard = self.backup_scheduler.lock().unwrap();
        if guard.is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        *guard = Some(stop.clone());
        let weak = self.self_ref.lock().unwrap().clone();
        let spawned = std::thread::Builder::new()
            .name("kanalib-backup".into())
            .spawn(move || {
                loop {
                    let Some(state) = weak.upgrade() else {
                        break;
                    };
                    if let Err(error) = state.run_scheduled_backup() {
                        log::warn!("scheduled backup: {error:#}");
                    }
                    drop(state);
                    let mut waited = 0;
                    while waited < BACKUP_SCHEDULER_INTERVAL.as_secs() {
                        if stop.load(Ordering::SeqCst) {
                            return;
                        }
                        std::thread::sleep(Duration::from_secs(1));
                        waited += 1;
                    }
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                }
            });
        if spawned.is_err() {
            log::warn!("无法创建自动备份调度线程");
            *guard = None;
        }
    }

    /// 扫描或打标运行中返回原因；恢复与自动备份共用。
    fn backup_block_reason(&self) -> Option<&'static str> {
        if self.shared.lock().unwrap().scanning {
            return Some("图库正在扫描");
        }
        // 打标真正在跑时 `tag_worker` 为 true；DB 里的 running 计数可能是崩溃
        // 遗留值，不能用它永久阻止恢复。
        if *self.tag_worker.lock().unwrap() {
            return Some("打标队列正在运行");
        }
        None
    }

    fn update_backup_status(&self, update: impl FnOnce(&mut BackupStatus)) {
        if let Ok(mut status) = self.backup_runtime.lock() {
            update(&mut status);
        }
    }

    pub fn cache_stats(&self) -> Result<CacheStats> {
        Ok(self.scan_cache()?.0)
    }

    pub fn cleanup_orphan_thumbs(&self) -> Result<(usize, u64)> {
        let (_, orphans) = self.scan_cache()?;
        let mut removed = 0;
        let mut bytes = 0;
        for (path, size) in orphans {
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    removed += 1;
                    bytes += size;
                }
                Err(error) => log::warn!("remove thumb {}: {error}", path.display()),
            }
        }
        Ok((removed, bytes))
    }

    fn scan_cache(&self) -> Result<(CacheStats, Vec<(PathBuf, u64)>)> {
        let referenced = Db::open(&self.db_path)?.all_thumb_paths()?;
        let names = referenced
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy().to_string())
            .collect::<HashSet<_>>();
        let mut stats = CacheStats::default();
        let mut orphans = Vec::new();
        let entries = match std::fs::read_dir(&self.cache_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((stats, orphans));
            }
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    log::warn!("read cache entry: {error}");
                    continue;
                }
            };
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            stats.files += 1;
            stats.bytes += size;
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            let derived = name
                .strip_suffix("-t256.jpg")
                .map(|stem| format!("{stem}.jpg"));
            let used = names.contains(&name) || derived.is_some_and(|base| names.contains(&base));
            if !used {
                stats.orphan_files += 1;
                stats.orphan_bytes += size;
                orphans.push((path, size));
            }
        }
        Ok((stats, orphans))
    }

    pub fn start_similar_scan(self: &Arc<Self>) {
        let scan_id = self.bump_similar_scan_id();
        let (assets, threshold, revision, reviews, old_groups, protected) = {
            let mut shared = self.shared.lock().unwrap();
            if shared.scanning {
                shared.error = Some("图库扫描进行中，完成后再扫描相似图片".into());
                shared.revision = shared.revision.wrapping_add(1);
                return;
            }
            let assets = shared.assets.read().unwrap().clone();
            if assets.len() < 2 {
                shared.dedup.similar_scanning = false;
                set_status!(
                    shared,
                    "notice.dedup.similar_too_few",
                    "图片不足 2 张，无法扫描相似图片"
                );
                shared.revision = shared.revision.wrapping_add(1);
                return;
            }
            let threshold = shared.dedup.similar_threshold;
            let reviews = shared.dedup.review_snapshot();
            let old_groups = shared.dedup.similar_groups.clone();
            let protected = shared.dedup.protected_matcher().clone();
            shared.dedup.similar_scanning = true;
            shared.dedup.similar_scanned = false;
            shared.dedup.similar_groups = Arc::new(Vec::new());
            set_status!(
                shared,
                "notice.dedup.similar_scanning",
                "相似扫描中 · 汉明距离 ≤{threshold} · {n} 张",
                threshold = threshold,
                n = assets.len()
            );
            shared.error = None;
            shared.revision = shared.revision.wrapping_add(1);
            (
                assets,
                threshold,
                shared.revision,
                reviews,
                old_groups,
                protected,
            )
        };

        let state = self.clone();
        let spawned = std::thread::Builder::new()
            .name("kanalib-similar".into())
            .spawn(move || {
                let groups = crate::dedup::compute_similar_groups_matched(
                    &assets,
                    threshold,
                    &reviews,
                    &old_groups,
                    &protected,
                );
                let current_id = *state.similar_scan_id.lock().unwrap();
                if current_id != scan_id {
                    return;
                }
                let mut shared = state.shared.lock().unwrap();
                if shared.revision != revision {
                    shared.dedup.similar_scanning = false;
                    set_status!(
                        shared,
                        "notice.dedup.similar_stale",
                        "图库已变化，请重新扫描相似图片"
                    );
                    shared.revision = shared.revision.wrapping_add(1);
                    return;
                }
                let count = groups.len();
                let pending = groups
                    .iter()
                    .filter(|group| group.state == ReviewState::Pending)
                    .count();
                shared.dedup.set_similar_groups(groups, threshold);
                set_status!(
                    shared,
                    "notice.dedup.similar_done",
                    "相似扫描完成 · {groups} 组 · 未审 {pending} 组",
                    groups = count,
                    pending = pending
                );
                shared.revision = shared.revision.wrapping_add(1);
            });
        if spawned.is_err() {
            let mut shared = self.shared.lock().unwrap();
            shared.dedup.similar_scanning = false;
            shared.error = Some("无法创建相似扫描线程".into());
            shared.revision = shared.revision.wrapping_add(1);
        }
    }

    pub fn trash_dedup_group(&self, key: &str) -> Result<TrashSummary> {
        let (roots, group, protected) = {
            let shared = self.shared.lock().unwrap();
            let group = shared
                .dedup
                .group(key)
                .cloned()
                .with_context(|| format!("duplicate group not found: {key}"))?;
            (
                shared.roots.clone(),
                group,
                shared.dedup.protected_matcher().clone(),
            )
        };
        let keeper = group
            .keeper
            .clone()
            .context("duplicate group has no keeper")?;
        if !roots.iter().any(|root| keeper.starts_with(root)) {
            bail!("保留项不在当前图库内: {}", keeper.display());
        }
        let paths = group.duplicate_paths();
        if paths.is_empty() {
            bail!("这一组没有待移入回收站的副本");
        }
        reject_read_only_assets(&paths, &protected, "移入回收站/移动")?;
        if let Some(blocked) = paths.iter().find(|path| protected.matches_entry(path)) {
            bail!("受保护路径不能移入回收站: {}", blocked.display());
        }
        validate_under_roots(&roots, &paths)?;

        let report = crate::trash::move_to_recycle_bin(&paths)?;
        let moved = report.moved.iter().cloned().collect::<HashSet<_>>();
        let db = Db::open(&self.db_path)?;
        self.delete_trashed_records(&db, &report.moved)?;
        let all_moved = report.failed.is_empty();
        if all_moved {
            db.save_duplicate_review(&DuplicateReview {
                group_key: group.key.clone(),
                state: ReviewState::Done,
                keeper_path: Some(keeper),
                member_count: group.member_count,
                signature: group.signature.clone(),
            })?;
        }

        let mut shared = self.shared.lock().unwrap();
        shared.remove_assets(&moved);
        shared.refresh_after_removal(&moved);
        if all_moved {
            set_status!(
                shared,
                "notice.dedup.moved",
                "已移入回收站 {moved} 张",
                moved = report.moved.len()
            );
        } else {
            set_status!(
                shared,
                "notice.dedup.moved_partial",
                "已移入回收站 {moved} 张；{failed} 张仍待处理",
                moved = report.moved.len(),
                failed = report.failed.len()
            );
        }
        shared.error = report.error.clone();
        Ok(TrashSummary {
            groups: usize::from(all_moved),
            assets: report.moved.len(),
            failed: report.failed.len(),
            protected_skipped: 0,
        })
    }

    pub fn trash_preselected(&self) -> Result<TrashSummary> {
        let (roots, groups, protected) = {
            let shared = self.shared.lock().unwrap();
            let groups = shared
                .dedup
                .groups
                .iter()
                .filter(|group| group.state == ReviewState::Pending)
                .cloned()
                .collect::<Vec<_>>();
            (
                shared.roots.clone(),
                groups,
                shared.dedup.protected_matcher().clone(),
            )
        };
        if groups.is_empty() {
            bail!("没有待处理的重复组");
        }

        let mut paths = Vec::new();
        let mut protected_skipped = 0usize;
        for group in &groups {
            let keeper = group
                .keeper
                .as_ref()
                .with_context(|| format!("duplicate group has no keeper: {}", group.key))?;
            if !roots.iter().any(|root| keeper.starts_with(root)) {
                bail!("保留项不在当前图库内: {}", keeper.display());
            }
            let copies = group.duplicate_paths();
            // 保护项（用户目录/glob 或只读来源）永远不进入回收站：整组跳过。
            if copies.iter().any(|path| protected.is_protected(path)) {
                protected_skipped += 1;
                continue;
            }
            reject_read_only_assets(&copies, &protected, "移入回收站/移动")?;
            validate_under_roots(&roots, &copies)?;
            paths.extend(copies);
        }
        if paths.is_empty() {
            let mut shared = self.shared.lock().unwrap();
            set_status!(
                shared,
                "notice.dedup.protected_skipped",
                "跳过 {skipped} 个受保护组，没有可移入回收站的副本",
                skipped = protected_skipped
            );
            shared.error = None;
            return Ok(TrashSummary {
                groups: 0,
                assets: 0,
                failed: 0,
                protected_skipped,
            });
        }

        let report = crate::trash::move_to_recycle_bin(&paths)?;
        let moved = report.moved.iter().cloned().collect::<HashSet<_>>();
        let db = Db::open(&self.db_path)?;
        self.delete_trashed_records(&db, &report.moved)?;

        let mut completed = 0usize;
        for group in &groups {
            let copies = group.duplicate_paths();
            if !copies.is_empty() && copies.iter().all(|path| moved.contains(path)) {
                db.save_duplicate_review(&DuplicateReview {
                    group_key: group.key.clone(),
                    state: ReviewState::Done,
                    keeper_path: group.keeper.clone(),
                    member_count: group.member_count,
                    signature: group.signature.clone(),
                })?;
                completed += 1;
            }
        }

        let mut shared = self.shared.lock().unwrap();
        shared.remove_assets(&moved);
        shared.refresh_after_removal(&moved);
        if protected_skipped > 0 {
            set_status!(
                shared,
                "notice.dedup.batch_done_skipped",
                "批量处理完成：{groups} 组 · 移入回收站 {assets} 张；跳过 {skipped} 个受保护组",
                groups = completed,
                assets = report.moved.len(),
                skipped = protected_skipped
            );
        } else {
            set_status!(
                shared,
                "notice.dedup.batch_done",
                "批量处理完成：{groups} 组 · 移入回收站 {assets} 张",
                groups = completed,
                assets = report.moved.len()
            );
        }
        shared.error = report.error.clone();
        Ok(TrashSummary {
            groups: completed,
            assets: report.moved.len(),
            failed: report.failed.len(),
            protected_skipped,
        })
    }

    pub fn set_error(&self, message: String) {
        let mut shared = self.shared.lock().unwrap();
        shared.error = Some(message);
        set_status!(shared, "notice.retry.failed", "重试失败");
    }

    /// UI 侧的瞬时操作失败：只写共享错误条，不覆盖扫描/导入状态文本。
    /// 清除沿用全局 error 的既有语义（core 成功路径会置 None）。
    pub fn set_ui_error(&self, message: String) {
        self.shared.lock().unwrap().error = Some(message);
    }

    /// UI 层本地化状态覆盖；用于把核心写入的中文瞬态状态替换成当前语言文案。
    pub fn set_status(&self, status: String) {
        let mut shared = self.shared.lock().unwrap();
        shared.set_plain_status(status);
        shared.error = None;
    }

    /// 文件已进回收站后删除图库记录；失败时明确告知“文件已移动、记录未删除”，
    /// 不把部分完成伪装成整体失败。
    fn delete_trashed_records(&self, db: &Db, moved: &[PathBuf]) -> Result<()> {
        if let Err(error) = db.delete_assets(moved) {
            let mut shared = self.shared.lock().unwrap();
            shared.error = Some(format!("文件已移入回收站，但删除图库记录失败：{error:#}"));
            set_status!(
                shared,
                "notice.trash.records_failed",
                "回收站已移动 · 记录未删除"
            );
            shared.revision = shared.revision.wrapping_add(1);
            return Err(error).context("文件已移入回收站，但删除图库记录失败");
        }
        Ok(())
    }

    pub fn search_paths(&self, text: &str) -> Result<HashSet<PathBuf>> {
        let roots = self.all_folder_strings();
        let tokens = text
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        Db::open(&self.db_path)?.search_paths_in(&roots, &tokens)
    }

    /// 分页搜索入口；作用范围与 `search_paths` 相同（本地 roots + 只读远端来源）。
    pub fn search_page(&self, request: SearchPageRequest<'_>) -> Result<SearchPage> {
        let roots = self.all_folder_strings();
        if roots.is_empty() {
            return Ok(SearchPage {
                paths: Vec::new(),
                next: None,
                total: request.include_total.then_some(0),
            });
        }
        Db::open(&self.db_path)?.search_page(&roots, request)
    }

    /// 当前来源列表快照（本地 roots + 远端只读来源）。
    pub fn source_infos(&self) -> Vec<SourceInfo> {
        self.shared.lock().unwrap().sources.clone()
    }

    /// 新增/更新一个 Immich 来源；只写 locator 与不含密钥的 config_json。
    pub fn add_immich_source(&self, name: &str, base_url: &str) -> Result<SourceInfo> {
        let info = SourceInfo {
            id: None,
            kind: SourceKind::Immich,
            name: name.trim().to_string(),
            locator: base_url.trim().trim_end_matches('/').to_string(),
            read_only: true,
            last_sync_at: None,
            sync_cursor: None,
        };
        let source =
            ImmichSource::new(info, ImmichConfig::default()).map_err(anyhow::Error::new)?;
        let locator = source.base_url().to_string();
        let name = if name.trim().is_empty() {
            locator.clone()
        } else {
            name.trim().to_string()
        };
        let db = Db::open(&self.db_path)?;
        let id = db.upsert_source(
            SourceKind::Immich.as_str(),
            &name,
            &locator,
            &source.config().to_json(),
            true,
        )?;
        let record = db.source_record(id)?.context("Immich 来源写入后无法读取")?;
        let info = SourceInfo::from_record(&record).context("未知来源类型")?;
        self.refresh_remote_assets()?;
        Ok(info)
    }

    /// 新增/更新一个 WebDAV 来源；只写 locator 与不含密钥的 config_json。
    pub fn add_webdav_source(&self, name: &str, base_url: &str) -> Result<SourceInfo> {
        let info = SourceInfo {
            id: None,
            kind: SourceKind::WebDav,
            name: name.trim().to_string(),
            locator: base_url.trim().trim_end_matches('/').to_string(),
            read_only: true,
            last_sync_at: None,
            sync_cursor: None,
        };
        let source =
            WebDavSource::new(info, WebDavConfig::default()).map_err(anyhow::Error::new)?;
        let locator = source.base_url().to_string();
        let name = if name.trim().is_empty() {
            locator.clone()
        } else {
            name.trim().to_string()
        };
        let db = Db::open(&self.db_path)?;
        let id = db.upsert_source(
            SourceKind::WebDav.as_str(),
            &name,
            &locator,
            &source.config().to_json(),
            true,
        )?;
        let record = db.source_record(id)?.context("WebDAV 来源写入后无法读取")?;
        let info = SourceInfo::from_record(&record).context("未知来源类型")?;
        self.refresh_remote_assets()?;
        Ok(info)
    }

    /// 删除远端来源行；外键级联删除其资产，本地 roots 与文件不受影响。
    pub fn remove_remote_source(&self, id: i64) -> Result<()> {
        let db = Db::open(&self.db_path)?;
        let record = db.source_record(id)?.context("来源不存在")?;
        if record.kind == SourceKind::Local.as_str() {
            bail!("本地来源请通过来源列表移除文件夹，不能按 id 删除");
        }
        db.delete_source(id)?;
        self.refresh_remote_assets()?;
        let mut shared = self.shared.lock().unwrap();
        set_status!(
            shared,
            "notice.remote.removed",
            "已移除来源「{name}」",
            name = record.name
        );
        shared.revision = shared.revision.wrapping_add(1);
        Ok(())
    }

    pub fn set_source_api_key(&self, id: i64, api_key: &str) -> Result<()> {
        let info = self.source_info_by_id(id)?;
        if !info.kind.is_remote() {
            bail!("本地来源不需要凭据");
        }
        self.credentials
            .set_secret(&info.credential_account(), api_key)?;
        let mut shared = self.shared.lock().unwrap();
        set_status!(
            shared,
            "notice.remote.credentials_saved",
            "已保存 {name} 凭据（系统凭据库）",
            name = info.name
        );
        shared.error = None;
        shared.revision = shared.revision.wrapping_add(1);
        Ok(())
    }

    pub fn clear_source_api_key(&self, id: i64) -> Result<()> {
        let info = self.source_info_by_id(id)?;
        self.credentials.clear_secret(&info.credential_account())?;
        let mut shared = self.shared.lock().unwrap();
        set_status!(
            shared,
            "notice.remote.credentials_cleared",
            "已清除 {name} 凭据",
            name = info.name
        );
        shared.revision = shared.revision.wrapping_add(1);
        Ok(())
    }

    pub fn has_source_api_key(&self, id: i64) -> Result<bool> {
        let info = self.source_info_by_id(id)?;
        self.credentials.has_secret(&info.credential_account())
    }

    /// 便携包的 box token 落盘位置。
    ///
    /// Windows Credential Manager 按登录用户隔离；同一台机器上用另一个账户
    /// 启动便携包时会读不到之前保存的 token。这里额外在 `.kanalib` 下存一份
    /// 便携 token（目录 ACL 决定可读范围），系统凭据库仍继续写入。
    fn ingest_admin_token_file(&self) -> PathBuf {
        self.data_dir().join("ingest-admin.token")
    }

    fn read_ingest_admin_token_file(&self) -> Result<Option<String>> {
        let path = self.ingest_admin_token_file();
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let token = text.trim();
                Ok((!token.is_empty()).then(|| token.to_string()))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).with_context(|| format!("读取 {} 失败", path.display())),
        }
    }

    fn write_ingest_admin_token_file(&self, token: &str) -> Result<()> {
        let path = self.ingest_admin_token_file();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("创建 {} 失败", parent.display()))?;
        }
        let mut file = std::fs::File::create(&path)
            .with_context(|| format!("写入 {} 失败", path.display()))?;
        file.write_all(token.trim().as_bytes())
            .with_context(|| format!("写入 {} 失败", path.display()))?;
        file.sync_all()
            .with_context(|| format!("同步 {} 失败", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    /// box 管理面 token；优先读便携文件，兼容旧的系统凭据库记录。
    pub fn set_ingest_admin_token(&self, token: &str) -> Result<()> {
        let token = token.trim();
        let file_result = self.write_ingest_admin_token_file(token);
        let keyring_result = self.credentials.set_secret("ingest-admin", token);
        match (file_result, keyring_result) {
            (Ok(()), Ok(())) => Ok(()),
            (Ok(()), Err(error)) => {
                log::warn!("系统凭据写入失败，已仅保存便携 token：{error:#}");
                Ok(())
            }
            (Err(error), Ok(())) => {
                log::warn!("便携 token 写入失败，已仅保存系统凭据：{error:#}");
                Ok(())
            }
            (Err(file_error), Err(keyring_error)) => Err(anyhow!(
                "保存 box token 失败：便携文件 {file_error:#}；系统凭据 {keyring_error:#}"
            )),
        }
    }

    pub fn clear_ingest_admin_token(&self) -> Result<()> {
        let path = self.ingest_admin_token_file();
        let file_result = match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error).with_context(|| format!("删除 {} 失败", path.display())),
        };
        let keyring_result = self.credentials.clear_secret("ingest-admin");
        match (file_result, keyring_result) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(file_error), Ok(())) => Err(file_error),
            (Ok(()), Err(keyring_error)) => Err(keyring_error),
            (Err(file_error), Err(keyring_error)) => Err(anyhow!(
                "清除 box token 失败：便携文件 {file_error:#}；系统凭据 {keyring_error:#}"
            )),
        }
    }

    pub fn ingest_admin_token(&self) -> Result<Option<String>> {
        match self.read_ingest_admin_token_file() {
            Ok(Some(token)) => return Ok(Some(token)),
            Ok(None) => {}
            Err(error) => log::warn!("读取便携 box token 失败，回退系统凭据：{error:#}"),
        }
        let token = self.credentials.secret("ingest-admin")?;
        if let Some(token) = token.as_deref() {
            // 旧版本只写过 Credential Manager；首次读到后补一份便携文件，
            // 这样换账户启动也能继续连接。
            if let Err(error) = self.write_ingest_admin_token_file(token) {
                log::warn!("迁移 box token 到便携文件失败：{error:#}");
            }
        }
        Ok(token)
    }

    /// 测试连接（阻塞）；调用方应在后台线程执行。
    pub fn test_source_connection(&self, id: i64) -> Result<SourceStatus, SourceError> {
        let source = self.source_by_id(id)?;
        source.test_connection(&self.credentials)
    }

    /// 同步入口（阻塞）；不得在 GPUI 线程直接调用。失败不删除本地记录、
    /// 不推进 cursor/last_sync_at，也不触碰本地 roots。
    pub fn sync_source_blocking(&self, id: i64) -> Result<SourceSyncReport, SourceError> {
        let info = self
            .source_info_by_id(id)
            .map_err(SourceError::from_anyhow)?;
        let source = self.source_by_id(id)?;
        let db = Db::open(&self.db_path).map_err(SourceError::from_anyhow)?;
        let context = SourceSyncContext {
            db: &db,
            cache_dir: &self.cache_dir,
            cancel: None,
        };
        let result = source.sync(&context, &self.credentials);
        drop(db);
        let refresh = self.refresh_remote_assets();
        if let Err(error) = &refresh {
            log::warn!("refresh remote assets: {error:#}");
        }
        match result {
            Ok(report) => {
                if let Err(error) = refresh {
                    return Err(SourceError::from_anyhow(error));
                }
                let mut shared = self.shared.lock().unwrap();
                set_status!(
                    shared,
                    "notice.remote.sync_done",
                    "{name} 同步完成 · 新增 {imported} · 更新 {updated} · 跳过 {skipped} · 缩略图 {thumbs}",
                    name = info.name,
                    imported = report.imported,
                    updated = report.updated,
                    skipped = report.skipped,
                    thumbs = report.thumbnails_downloaded
                );
                shared.error = None;
                shared.revision = shared.revision.wrapping_add(1);
                Ok(report)
            }
            Err(error) => {
                let mut shared = self.shared.lock().unwrap();
                shared.error = Some(error.to_string());
                set_status!(
                    shared,
                    "notice.remote.sync_failed",
                    "{name} 同步失败：{message}",
                    name = info.name,
                    message = error.message.clone()
                );
                shared.revision = shared.revision.wrapping_add(1);
                Err(error)
            }
        }
    }

    fn source_info_by_id(&self, id: i64) -> Result<SourceInfo> {
        let shared = self.shared.lock().unwrap();
        if let Some(info) = shared.source_info(id) {
            return Ok(info.clone());
        }
        drop(shared);
        let record = Db::open(&self.db_path)?
            .source_record(id)?
            .context("来源不存在")?;
        SourceInfo::from_record(&record).context("未知来源类型")
    }

    fn source_by_id(&self, id: i64) -> Result<Box<dyn Source>, SourceError> {
        let record = Db::open(&self.db_path)
            .map_err(SourceError::from_anyhow)?
            .source_record(id)
            .map_err(SourceError::from_anyhow)?
            .ok_or_else(|| {
                SourceError::new(
                    crate::sources::SourceErrorKind::Local,
                    format!("来源不存在：{id}"),
                )
            })?;
        let info = SourceInfo::from_record(&record).ok_or_else(|| {
            SourceError::new(
                crate::sources::SourceErrorKind::Unsupported,
                format!("不支持的来源类型：{}", record.kind),
            )
        })?;
        match info.kind {
            SourceKind::Immich => {
                let config = ImmichConfig::from_json(&record.config_json);
                Ok(Box::new(ImmichSource::new(info, config)?))
            }
            SourceKind::WebDav => {
                let config = WebDavConfig::from_json(&record.config_json);
                Ok(Box::new(WebDavSource::new(info, config)?))
            }
            SourceKind::Local => Err(SourceError::unsupported("本地来源不走远端同步")),
        }
    }

    /// 只合并远端资产并刷新来源列表；不重载、不删除本地资产，扫描中也可安全调用。
    fn refresh_remote_assets(&self) -> Result<()> {
        let db = Db::open(&self.db_path)?;
        let records = db.list_sources()?;
        let (roots, sources, remote) = {
            let shared = self.shared.lock().unwrap();
            let sources = source_infos(&shared.roots, &records);
            let remote = sources
                .iter()
                .filter(|source| source.is_remote())
                .map(|source| source.locator.clone())
                .collect::<Vec<_>>();
            (shared.roots.clone(), sources, remote)
        };
        let read_only_roots = read_only_local_roots(&roots, &records);
        let remote_assets = load_tile_thumbs(db.load_library(&remote)?);
        let keep = remote_assets
            .iter()
            .map(|asset| asset.path.clone())
            .collect::<HashSet<_>>();
        let mut shared = self.shared.lock().unwrap();
        let stale = {
            let assets = shared.assets.read().unwrap();
            assets
                .iter()
                .filter(|asset| is_remote_path(&asset.path) && !keep.contains(&asset.path))
                .map(|asset| asset.path.clone())
                .collect::<HashSet<_>>()
        };
        if !stale.is_empty() {
            shared.remove_assets(&stale);
        }
        for asset in remote_assets {
            shared.upsert(asset);
        }
        shared.sources = sources;
        shared.dedup.set_read_only_roots(read_only_roots);
        let target = shared.assets.clone();
        {
            let assets = target.read().unwrap();
            shared.dedup.rebuild(&assets);
        }
        shared.revision = shared.revision.wrapping_add(1);
        log::debug!(
            "remote sources refreshed: roots={} remote={}",
            roots.len(),
            remote.len()
        );
        Ok(())
    }

    pub fn stop(&self) {
        if let Some(flag) = self.cancel.lock().unwrap().take() {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

#[derive(Default, Debug)]
struct ScanStats {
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
    cancelled: bool,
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
    total_secs: f64,
}

impl ScanStats {
    fn failed(&self) -> usize {
        self.metadata_errors + self.hash_errors + self.thumb_errors + self.tag_errors
    }

    fn scan_counts(&self) -> ScanCounts {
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

fn log_scan_metrics(stats: &ScanStats) {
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
const SCAN_PROGRESS_INTERVAL: Duration = Duration::from_millis(200);

/// 离线来源的监听重试间隔；来源恢复可访问后自动重新挂上 `notify`。
const WATCH_RETRY_INTERVAL: Duration = Duration::from_secs(10);

/// 自动备份调度的检查间隔；计划停用时只读一次设置，开销可忽略。
const BACKUP_SCHEDULER_INTERVAL: Duration = Duration::from_secs(30);

fn source_label(root: &Path) -> String {
    root.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| root.display().to_string())
}

fn eta_label(seconds: u64) -> String {
    if seconds >= 120 {
        format!("{:.1}min", seconds as f64 / 60.0)
    } else {
        format!("{seconds}s")
    }
}

fn format_scan_status(progress: &ScanProgress) -> String {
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
fn scan_status_message(progress: &ScanProgress) -> StatusMessage {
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

fn scan_summary_suffix(summary: &ScanSummary) -> String {
    format!(
        " · 新增 {} · 更新 {} · 跳过 {} · 失败 {} · {:.1}s",
        summary.imported, summary.updated, summary.skipped, summary.failed, summary.elapsed_secs
    )
}

fn scan_summary_args(summary: &ScanSummary) -> Vec<(&'static str, String)> {
    vec![
        ("imported", summary.imported.to_string()),
        ("updated", summary.updated.to_string()),
        ("skipped", summary.skipped.to_string()),
        ("failed", summary.failed.to_string()),
        ("elapsed", format!("{:.1}", summary.elapsed_secs)),
    ]
}

/// 扫描进度写入器：阶段切换立即发布，逐文件推进按 [`SCAN_PROGRESS_INTERVAL`] 节流。
struct ScanProgressReporter {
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
    fn new(state: &Arc<AppState>, source: &Path, source_index: usize, source_total: usize) -> Self {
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

    fn set_phase(&mut self, phase: ScanPhase, total: usize) {
        self.phase = phase;
        self.done = 0;
        self.total = total;
        self.current = None;
        self.phase_started = Instant::now();
        self.publish(true);
    }

    fn tick(&mut self, done: usize, current: Option<&Path>) {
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
    fn cancelled(&mut self) {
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

fn scan_roots(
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
fn scan_one_root(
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

fn record_source_scan(state: &Arc<AppState>, root: &Path, stats: &ScanStats, cancel: &AtomicBool) {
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

fn record_source_error(state: &Arc<AppState>, root: &Path, message: StatusMessage) {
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

fn index(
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

fn rename_candidate(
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
fn rename_candidate_missing(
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
fn cross_source_candidate(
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

fn definitely_missing(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        Ok(_) => false,
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn stored_orientation(meta: &StoredMeta) -> u8 {
    serde_json::from_str::<media::ExifData>(&meta.metadata_json)
        .map(|exif| exif.orientation)
        .unwrap_or(1)
        .clamp(1, 8)
}

fn thumb_cache_current(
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
fn invalidate_thumb_cache(thumb: &Path) {
    if thumb.as_os_str().is_empty() {
        return;
    }
    let _ = std::fs::remove_file(thumb);
    let _ = std::fs::remove_file(tile_thumb_path(thumb));
}

/// F-064：ffmpeg 只缩放、不解释 ICC。生成 512 后再按源文件的 ICC/EXIF 做一次
/// sRGB 转换；无 ICC / sRGB 的文件完全跳过。转换彼此独立，按小线程池并行，
/// 避免 10k 全广色域图库把单线程后处理变成瓶颈。
fn color_manage_prefetched(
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

fn prefetch_thumbnails(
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

fn append_scan_warning(shared: &mut Shared, message: String) {
    shared.error = Some(match shared.error.take() {
        Some(previous) if !previous.is_empty() => format!("{previous}\n{message}"),
        _ => message,
    });
}

fn index_inner(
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
enum RenamePolicy<'a> {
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
fn index_file(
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

fn process_tag_queue(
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
fn tag_queue_stopped(state: &Arc<AppState>, cancel: &Arc<AtomicBool>) -> bool {
    if cancel.load(Ordering::SeqCst) {
        return true;
    }
    let shared = state.shared.lock().unwrap();
    shared.tag_status.paused || shared.tag_status.cancelling
}

/// 暂停后“继续”使用的独立 worker：复用 jobs 队列，不重新扫描磁盘。
fn run_tag_worker(state: &Arc<AppState>) -> Result<()> {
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
struct ModelConfig {
    tags: Vec<String>,
    #[serde(default)]
    tags_split: Vec<(String, usize)>,
}

/// 把模型词表灌进 tags 表，补全与类别筛选才能在未打标的标签上工作。
fn import_vocabulary(db: &Db) -> Result<()> {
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

fn backfill_vocab(db: &Db) -> Result<()> {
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

fn absolute(path: PathBuf) -> PathBuf {
    std::path::absolute(&path).unwrap_or(path)
}

/// 文件修改时间：秒 + 亚秒纳秒。旧库/远端没有纳秒时按 0 处理。
fn file_mtime(metadata: &std::fs::Metadata) -> (u64, u32) {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| (duration.as_secs(), duration.subsec_nanos()))
        .unwrap_or((0, 0))
}

/// 保护项输入归一化：glob 保留原样（相对 glob 由匹配器补 `**/`），
/// 普通路径必须是已存在的文件夹并转成绝对路径。
fn normalize_protected_entry(entry: &str) -> Result<PathBuf> {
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

fn validate_under_roots(roots: &[PathBuf], paths: &[PathBuf]) -> Result<()> {
    for path in paths {
        if !path.is_absolute() {
            bail!("拒绝处理相对路径: {}", path.display());
        }
        if !roots.iter().any(|root| path.starts_with(root)) {
            bail!("拒绝处理当前图库之外的文件: {}", path.display());
        }
    }
    Ok(())
}

/// 只读来源（Immich/WebDAV/本地只读）不能删除/移动/回收；与保护路径共用匹配器。
fn reject_read_only_assets(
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
fn folders_with_remote(roots: &[String], sources: &[SourceInfo]) -> Vec<String> {
    let mut folders = roots.to_vec();
    for source in sources.iter().filter(|source| source.is_remote()) {
        if !source.locator.is_empty() && !folders.contains(&source.locator) {
            folders.push(source.locator.clone());
        }
    }
    folders
}

/// 启动时把已存在的小档直接挂到资产上，省掉一次生成与等待。
fn load_tile_thumbs(mut assets: Vec<Asset>) -> Vec<Asset> {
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
fn tile_thumb_path(thumb: &Path) -> PathBuf {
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

fn ensure_tile_thumb(thumb: &Path) -> Option<PathBuf> {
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
fn backfill_tile_thumbs(state: &Arc<AppState>, cancel: &AtomicBool) {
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

fn ensure_thumb(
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

fn ensure_thumb_with_hint(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::TagOrigin;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kanalib-state-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Windows 上 notify 句柄释放略有延迟；清理临时目录时短暂重试。
    fn cleanup_dir(dir: &Path) {
        for _ in 0..40 {
            if !dir.exists() {
                return;
            }
            if std::fs::remove_dir_all(dir).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn evicted_thumbs_rebuild_from_source_mapping() {
        let dir = temp_dir("thumb-rebuild");
        let cache = dir.join("thumbs");
        let source = dir.join("a.png");
        image::RgbImage::from_pixel(64, 32, image::Rgb([20, 40, 80]))
            .save(&source)
            .unwrap();
        let db_path = dir.join("kanalib.db");
        let db = Db::open(&db_path).unwrap();
        let (thumb, width, height) = ensure_thumb(&source, &cache, 1, 123, 1).unwrap();
        assert_eq!((width, height), (64, 32));
        let thumb = thumb.unwrap();
        db.record_thumb_source(&thumb, &source, 1, 123, 1).unwrap();
        let tile = ensure_tile_thumb(&thumb).unwrap();

        std::fs::remove_file(&tile).unwrap();
        assert!(rebuild_missing_thumb(&db_path, &cache, &tile));
        assert!(tile.exists());

        std::fs::remove_file(&thumb).unwrap();
        assert!(rebuild_missing_thumb(&db_path, &cache, &thumb));
        assert!(thumb.exists());

        drop(db);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn exif_orientation_jpeg(path: &Path, orientation: u8) {
        image::RgbImage::from_pixel(20, 10, image::Rgb([200, 100, 50]))
            .save(path)
            .unwrap();
        let jpeg = std::fs::read(path).unwrap();
        let mut tiff = Vec::new();
        tiff.extend(b"II*\0");
        tiff.extend(8u32.to_le_bytes());
        tiff.extend(1u16.to_le_bytes());
        tiff.extend(0x0112u16.to_le_bytes());
        tiff.extend(3u16.to_le_bytes());
        tiff.extend(1u32.to_le_bytes());
        tiff.extend((orientation as u16).to_le_bytes());
        tiff.extend([0u8, 0u8]);
        tiff.extend(0u32.to_le_bytes());
        let payload = [b"Exif\0\0".as_slice(), tiff.as_slice()].concat();
        let mut app1 = vec![0xFF, 0xE1];
        app1.extend(((payload.len() + 2) as u16).to_be_bytes());
        app1.extend(payload);
        let mut output = Vec::with_capacity(jpeg.len() + app1.len());
        output.extend(&jpeg[..2]);
        output.extend(app1);
        output.extend(&jpeg[2..]);
        std::fs::write(path, output).unwrap();
    }

    #[test]
    fn exif_orientation_rotates_thumbnail_and_swaps_dimensions() {
        let dir = temp_dir("exif-orientation");
        let cache = dir.join("thumbs");
        let source = dir.join("rotated.jpg");
        exif_orientation_jpeg(&source, 6);
        let bytes = std::fs::metadata(&source).unwrap().len();
        let (exif, captured_at) = media::read_exif(&source);
        assert_eq!(exif.orientation, 6);
        assert!(captured_at.is_none());
        let (_thumb, width, height) =
            ensure_thumb(&source, &cache, 1, bytes, exif.orientation).unwrap();
        assert_eq!((width, height), (10, 20));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn new_formats_generate_thumbnails_and_keep_dimensions() {
        let dir = temp_dir("new-formats");
        let cache = dir.join("thumbs");
        let tiff = dir.join("sample.tiff");
        let ico = dir.join("sample.ico");
        let qoi = dir.join("sample.qoi");
        let exr = dir.join("sample.exr");
        image::RgbImage::from_fn(48, 32, |x, y| {
            image::Rgb([(x * 5) as u8, (y * 7) as u8, 90])
        })
        .save(&tiff)
        .unwrap();
        image::RgbaImage::from_fn(48, 32, |x, y| {
            image::Rgba([(x * 5) as u8, (y * 7) as u8, 90, 255])
        })
        .save(&ico)
        .unwrap();
        image::RgbaImage::from_fn(48, 32, |x, y| {
            image::Rgba([(x * 5) as u8, (y * 7) as u8, 90, 200])
        })
        .save(&qoi)
        .unwrap();
        image::Rgb32FImage::from_fn(48, 32, |x, y| {
            image::Rgb([x as f32 / 48.0, y as f32 / 32.0, 0.5])
        })
        .save(&exr)
        .unwrap();

        for path in [&tiff, &ico, &qoi, &exr] {
            let bytes = std::fs::metadata(path).unwrap().len();
            let (exif, _) = media::read_exif(path);
            let (thumb, width, height) =
                ensure_thumb(path, &cache, 1, bytes, exif.orientation).unwrap();
            assert_eq!((width, height), (48, 32), "{}", path.display());
            let thumb = thumb.unwrap();
            assert!(thumb.exists(), "{}", path.display());
            let (thumb_width, thumb_height) = image::ImageReader::open(&thumb)
                .unwrap()
                .with_guessed_format()
                .unwrap()
                .into_dimensions()
                .unwrap();
            // `thumbnail` fills the 512 box even for small sources, keeping 3:2.
            assert_eq!((thumb_width, thumb_height), (512, 341));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 最小合法 PSD：文件头 + 三个空区块 + 未压缩平面数据；`planes` 为空即截断样本。
    fn write_test_psd(
        path: &Path,
        width: u32,
        height: u32,
        channels: u16,
        mode: u16,
        planes: &[Vec<u8>],
    ) {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"8BPS");
        bytes.extend_from_slice(&1u16.to_be_bytes());
        bytes.extend_from_slice(&[0u8; 6]);
        bytes.extend_from_slice(&channels.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&8u16.to_be_bytes());
        bytes.extend_from_slice(&mode.to_be_bytes());
        for _ in 0..3 {
            bytes.extend_from_slice(&0u32.to_be_bytes());
        }
        bytes.extend_from_slice(&0u16.to_be_bytes());
        for plane in planes {
            bytes.extend_from_slice(plane);
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, bytes).unwrap();
    }

    fn solid_plane(width: u32, height: u32, value: u8) -> Vec<u8> {
        vec![value; (width * height) as usize]
    }

    fn psd_rgb_planes(width: u32, height: u32) -> Vec<Vec<u8>> {
        let mut red = Vec::with_capacity((width * height) as usize);
        let mut green = Vec::with_capacity((width * height) as usize);
        for y in 0..height {
            for x in 0..width {
                red.push((x * 2 % 256) as u8);
                green.push((y * 3 % 256) as u8);
            }
        }
        vec![red, green, solid_plane(width, height, 60)]
    }

    fn no_temp_png(cache: &Path) -> bool {
        std::fs::read_dir(cache)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .all(|entry| !entry.file_name().to_string_lossy().ends_with(".ffmpeg.png"))
            })
            .unwrap_or(true)
    }

    #[test]
    fn psd_scan_generates_thumbnail_and_dimensions() {
        if !ffmpeg::available() {
            return;
        }
        let (base, lib, state) = test_state("psd-scan");
        let source = lib.join("sample.psd");
        write_test_psd(&source, 96, 64, 3, 3, &psd_rgb_planes(96, 64));

        state.scan_blocking(true).unwrap();
        let summary = state.scan_summary().unwrap();
        assert_eq!(summary.files, 1);
        assert_eq!(summary.imported, 1);
        assert_eq!(summary.failed, 0);

        let assets = state.shared.lock().unwrap().assets.clone();
        let snapshot = assets.read().unwrap();
        assert_eq!(snapshot.len(), 1);
        let asset = &snapshot[0];
        assert_eq!((asset.width, asset.height), (96, 64));
        assert_eq!(asset.sha1.as_deref().map(str::len), Some(40));
        assert!(asset.phash.is_none());
        let thumb = asset.thumb.clone().expect("PSD thumbnail");
        let (thumb_width, thumb_height) = image::ImageReader::open(&thumb)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .into_dimensions()
            .unwrap();
        assert_eq!((thumb_width, thumb_height), (512, 341));
        assert!(no_temp_png(&base.join("data").join("thumbs")));
        drop(snapshot);
        drop(assets);
        drop(state);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn psd_cmyk_thumbnail_is_not_black() {
        if !ffmpeg::available() {
            return;
        }
        let dir = temp_dir("psd-cmyk");
        let cache = dir.join("thumbs");
        let source = dir.join("magenta.psd");
        // Photoshop 的 CMYK 平面是反相存储：0 = 100% 墨；这里得到纯品红。
        let planes = [
            solid_plane(32, 32, 255),
            solid_plane(32, 32, 0),
            solid_plane(32, 32, 255),
            solid_plane(32, 32, 255),
        ];
        write_test_psd(&source, 32, 32, 4, 4, &planes);
        let bytes = std::fs::metadata(&source).unwrap().len();
        let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
        assert_eq!((width, height), (32, 32));
        let image = image::ImageReader::open(thumb.unwrap())
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8();
        let pixel = image.get_pixel(256, 170);
        assert!(
            pixel[0] > 180 && pixel[1] < 100 && pixel[2] > 180,
            "CMYK conversion should stay magenta, got {pixel:?}"
        );
        assert!(no_temp_png(&cache));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn psd_alpha_uses_temp_png_without_leaving_files() {
        if !ffmpeg::available() {
            return;
        }
        let dir = temp_dir("psd-alpha");
        let cache = dir.join("thumbs");
        let source = dir.join("alpha.psd");
        let planes = [
            solid_plane(32, 32, 255),
            solid_plane(32, 32, 0),
            solid_plane(32, 32, 0),
            solid_plane(32, 32, 128),
        ];
        write_test_psd(&source, 32, 32, 4, 3, &planes);
        let bytes = std::fs::metadata(&source).unwrap().len();
        let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
        assert_eq!((width, height), (32, 32));
        let image = image::ImageReader::open(thumb.unwrap())
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8();
        let pixel = image.get_pixel(256, 256);
        // ffmpeg's psd decoder currently returns the opaque composite; alpha
        // must never fail the thumbnail or leave the intermediate PNG behind.
        assert!(pixel[0] > 180, "unexpected alpha composite: {pixel:?}");
        assert!(no_temp_png(&cache));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn psd_thumbnail_handles_unicode_and_long_paths() {
        if !ffmpeg::available() {
            return;
        }
        let dir = temp_dir("psd-unicode");
        let source = dir
            .join("图库 测试")
            .join("ニホンゴ")
            .join("a".repeat(60))
            .join("写真 サンプル 长路径.psd");
        assert!(source.as_os_str().len() > 150);
        write_test_psd(&source, 48, 32, 3, 3, &psd_rgb_planes(48, 32));
        let bytes = std::fs::metadata(&source).unwrap().len();
        let (thumb, width, height) =
            ensure_thumb(&source, &dir.join("thumbs"), 1, bytes, 1).unwrap();
        assert_eq!((width, height), (48, 32));
        assert!(thumb.unwrap().exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn corrupt_psd_is_indexed_without_blocking_scan() {
        let (base, lib, state) = test_state("psd-corrupt");
        let source = lib.join("broken.psd");
        write_test_psd(&source, 64, 64, 3, 3, &[]);

        state.scan_blocking(true).unwrap();
        let summary = state.scan_summary().unwrap();
        assert_eq!(summary.files, 1);
        assert_eq!(summary.imported, 1);

        let assets = state.shared.lock().unwrap().assets.clone();
        let snapshot = assets.read().unwrap();
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].sha1.as_deref().map(str::len), Some(40));
        match snapshot[0].damage.as_deref() {
            Some(message) => assert!(
                message.contains("FFmpeg"),
                "PSD must stay a decoder dependency, not a corruption: {message}"
            ),
            None => assert!(ffmpeg::available()),
        }
        drop(snapshot);
        drop(assets);
        drop(state);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn qoi_alpha_flattens_onto_white() {
        let dir = temp_dir("qoi-alpha");
        let cache = dir.join("thumbs");
        let source = dir.join("alpha.qoi");
        image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 0, 0, 128]))
            .save(&source)
            .unwrap();
        let bytes = std::fs::metadata(&source).unwrap().len();
        let (thumb, _, _) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
        let thumb = thumb.unwrap();
        let image = image::ImageReader::open(&thumb)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8();
        let pixel = image.get_pixel(16, 16);
        assert!(
            pixel[0] > 200 && pixel[1] > 80 && pixel[2] > 80,
            "alpha should flatten to white, got {pixel:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn animated_webp_first_frame_is_used_by_image_and_ffmpeg() {
        let Some(ffmpeg) = ffmpeg::status() else {
            return;
        };
        let dir = temp_dir("animated-webp");
        let cache = dir.join("thumbs");
        let source = dir.join("animated.webp");
        let status = std::process::Command::new(&ffmpeg.path)
            .args([
                "-hide_banner",
                "-nostdin",
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=red:s=32x24:d=0.2",
                "-f",
                "lavfi",
                "-i",
                "color=blue:s=32x24:d=0.2",
                "-filter_complex",
                "[0:v][1:v]concat=n=2:v=1:a=0[v]",
                "-map",
                "[v]",
                "-loop",
                "0",
                "-c:v",
                "libwebp_anim",
            ])
            .arg(&source)
            .status()
            .unwrap();
        if !status.success() {
            eprintln!("ffmpeg build has no libwebp_anim encoder; skipping");
            std::fs::remove_dir_all(&dir).unwrap();
            return;
        }

        // `image` 的 WebP 解码器（fallback）与 ffmpeg 批处理都只取首帧。
        let bytes = std::fs::metadata(&source).unwrap().len();
        let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
        assert_eq!((width, height), (32, 24));
        let pixel = image::ImageReader::open(thumb.unwrap())
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8()
            .get_pixel(16, 12)
            .0;
        assert!(pixel[0] > 200 && pixel[2] < 80, "expected red: {pixel:?}");

        let target = dir.join("ffmpeg.jpg");
        let outcome = ffmpeg::generate_thumbnails(
            &[ThumbJob {
                source: source.clone(),
                target: target.clone(),
                alpha: true,
            }],
            &AtomicBool::new(false),
            &|_, _| {},
        );
        // n8.1.3 LGPL rejects animated WebP in the `webp` decoder
        // ("image data not found"), so the scan prefetch reports a failure and
        // `ensure_thumb` above is the fallback that actually produces the
        // first-frame thumbnail. A future ffmpeg that decodes it must keep
        // returning the first frame.
        if outcome.generated == 1 {
            let pixel = image::ImageReader::open(&target)
                .unwrap()
                .with_guessed_format()
                .unwrap()
                .decode()
                .unwrap()
                .to_rgb8()
                .get_pixel(16, 12)
                .0;
            assert!(pixel[0] > 200 && pixel[2] < 80, "expected red: {pixel:?}");
        } else {
            assert!(!target.exists());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn animated_gif_thumbnail_uses_first_frame() {
        use image::Frame;
        use image::codecs::gif::GifEncoder;
        let dir = temp_dir("animated-gif");
        let cache = dir.join("thumbs");
        let source = dir.join("animated.gif");
        let first = image::RgbaImage::from_pixel(32, 24, image::Rgba([255, 0, 0, 255]));
        let second = image::RgbaImage::from_pixel(32, 24, image::Rgba([0, 0, 255, 255]));
        let file = std::fs::File::create(&source).unwrap();
        GifEncoder::new(file)
            .encode_frames(vec![Frame::new(first), Frame::new(second)])
            .unwrap();
        let bytes = std::fs::metadata(&source).unwrap().len();
        let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
        assert_eq!((width, height), (32, 24));
        let image = image::ImageReader::open(thumb.unwrap())
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8();
        let pixel = image.get_pixel(16, 12);
        assert!(
            pixel[0] > 200 && pixel[2] < 80,
            "expected the first (red) frame, got {pixel:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "requires ffmpeg with AVIF support (for example KANALIB_FFMPEG=runtime/ffmpeg/bin/ffmpeg.exe)"]
    fn avif_thumbnail_and_dimensions_come_from_ffmpeg() {
        let Some(ffmpeg) = ffmpeg::status() else {
            return;
        };
        let dir = temp_dir("avif");
        let cache = dir.join("thumbs");
        std::fs::create_dir_all(&cache).unwrap();
        let png = dir.join("sample.png");
        let source = dir.join("sample.avif");
        image::RgbImage::from_fn(96, 64, |x, y| {
            image::Rgb([(x * 2) as u8, (y * 3) as u8, 60])
        })
        .save(&png)
        .unwrap();
        let status = std::process::Command::new(&ffmpeg.path)
            .args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-i"])
            .arg(&png)
            .args(["-frames:v", "1"])
            .arg(&source)
            .status()
            .unwrap();
        assert!(status.success(), "ffmpeg failed to create the AVIF sample");

        let bytes = std::fs::metadata(&source).unwrap().len();
        let target = thumb_target(&source, &cache, 1, bytes, 1);
        let outcome = ffmpeg::generate_thumbnails(
            &[ThumbJob {
                source: source.clone(),
                target: target.clone(),
                alpha: ffmpeg::alpha_source(&source),
            }],
            &AtomicBool::new(false),
            &|_, _| {},
        );
        assert_eq!(outcome.generated, 1);
        assert!(target.exists(), "ffmpeg should generate the AVIF thumbnail");

        let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
        assert_eq!(thumb, Some(target));
        assert_eq!((width, height), (96, 64));
        let hashes = media::hash_file(&source).unwrap();
        assert_eq!(hashes.sha1.len(), 40);
        assert!(hashes.decode_error.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn write_test_image(path: &Path, color: [u8; 3]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        image::RgbImage::from_pixel(4, 4, image::Rgb(color))
            .save(path)
            .unwrap();
    }

    /// F-040 测试样本落在 `<repo>/target/kanalib-video-tests`，不触碰真实图库。
    fn video_test_state(tag: &str) -> (PathBuf, PathBuf, Arc<AppState>) {
        // 扫描会用 `absolute()` 归一化根目录（去掉 `..`），测试断言必须用同一形态的路径，
        // 否则入库路径与断言路径字符串不同。
        let base = std::path::absolute(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("target")
                .join("kanalib-video-tests")
                .join(format!(
                    "{tag}-{}-{:?}",
                    std::process::id(),
                    std::thread::current().id()
                )),
        )
        .unwrap();
        let _ = std::fs::remove_dir_all(&base);
        let lib = base.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let state = AppState::open_for_test(base.join("data"), Some(lib.clone()));
        (base, lib, state)
    }

    /// 用被测 ffmpeg 生成 2s 320×240 MPEG-4 样本；没有 ffmpeg 时返回 false。
    fn write_video_sample(path: &Path) -> bool {
        let Some(ffmpeg) = ffmpeg::status() else {
            return false;
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let status = std::process::Command::new(&ffmpeg.path)
            .args([
                "-hide_banner",
                "-nostdin",
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=10:duration=2",
                "-c:v",
                "mpeg4",
            ])
            .arg(path)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "ffmpeg failed to create the video sample {}",
            path.display()
        );
        true
    }

    #[test]
    fn video_scan_persists_media_kind_duration_and_first_frame() {
        if !ffmpeg::available() || !ffmpeg::probe_available() {
            return;
        }
        let (base, lib, state) = video_test_state("video-scan");
        let clip = lib
            .join("图库 视频")
            .join("a".repeat(50))
            .join("サンプル clip.mp4");
        assert!(write_video_sample(&clip));
        let image = lib.join("photo.png");
        write_test_image(&image, [11, 22, 33]);
        state.rescan_root_blocking(lib.clone(), true).unwrap();

        let db = Db::open(&state.db_path()).unwrap();
        let video = db.load_asset(&clip).unwrap();
        assert_eq!(video.media_kind(), crate::model::MediaKind::Video);
        assert!(video.is_video());
        assert_eq!((video.width, video.height), (320, 240));
        assert!(video.phash.is_none(), "videos stay out of the pHash path");
        assert!(video.damage.is_none(), "a video is not a damaged image");

        let thumb = video.thumb.as_ref().expect("video first frame");
        assert!(thumb.exists());
        let (thumb_width, thumb_height) = image::ImageReader::open(thumb)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .into_dimensions()
            .unwrap();
        assert_eq!((thumb_width, thumb_height), (512, 384));

        let exif: media::ExifData = serde_json::from_str(&video.metadata_json).unwrap();
        assert_eq!(exif.codec, "mpeg4");
        let duration = exif
            .duration_secs
            .expect("duration written to metadata_json");
        assert!(
            (1.8..=2.2).contains(&duration),
            "unexpected duration {duration}"
        );

        let stored = db.stored_meta(&clip).unwrap().unwrap();
        assert_eq!(stored.media_kind, crate::model::MediaKind::Video);
        assert!(
            stored.is_unchanged(stored.mtime, stored.bytes),
            "video cache must not require a pHash"
        );
        assert_eq!(
            stored
                .content_if_current(stored.mtime, stored.bytes)
                .map(|hashes| hashes.phash),
            Some(0)
        );

        // 二次扫描：时长/编码从已落库的 metadata_json 复用，首帧缓存不重建。
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        let db = Db::open(&state.db_path()).unwrap();
        let rescanned = db.load_asset(&clip).unwrap();
        let exif: media::ExifData = serde_json::from_str(&rescanned.metadata_json).unwrap();
        assert_eq!(exif.codec, "mpeg4");
        assert!(
            exif.duration_secs
                .is_some_and(|value| (1.8..=2.2).contains(&value))
        );
        assert_eq!(rescanned.thumb.as_deref(), Some(thumb.as_path()));

        // 图片路径回归：仍然有 pHash、media_kind 为 image。
        let image_asset = db.load_asset(&image).unwrap();
        assert_eq!(image_asset.media_kind(), crate::model::MediaKind::Image);
        assert!(image_asset.phash.is_some());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn corrupt_video_keeps_hashes_and_media_kind_without_damage() {
        let (base, lib, state) = test_state("video-corrupt");
        let path = lib.join("broken.mp4");
        std::fs::write(&path, b"definitely not a video").unwrap();
        state.rescan_root_blocking(lib.clone(), true).unwrap();

        let db = Db::open(&state.db_path()).unwrap();
        let asset = db.load_asset(&path).unwrap();
        assert_eq!(asset.media_kind(), crate::model::MediaKind::Video);
        assert_eq!(asset.sha1.as_deref().map(str::len), Some(40));
        assert_eq!(asset.blake3.as_deref().map(str::len), Some(64));
        assert!(
            asset.damage.is_none(),
            "video must not be marked as a damaged image: {:?}",
            asset.damage
        );
        assert!(asset.thumb.is_none() || asset.thumb.as_ref().is_some_and(|thumb| thumb.exists()));
        assert_eq!(
            db.stored_meta(&path).unwrap().map(|meta| meta.media_kind),
            Some(crate::model::MediaKind::Video)
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn watch_batch_indexes_a_new_video() {
        let (base, lib, state) = test_state("video-watch");
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        let clip = lib.join("added.mp4");
        std::fs::write(&clip, b"video bytes for the watcher").unwrap();
        crate::watch::handle_watch_batch(&state, &lib, vec![clip.clone()]);

        let db = Db::open(&state.db_path()).unwrap();
        let asset = db.load_asset(&clip).unwrap();
        assert_eq!(asset.media_kind(), crate::model::MediaKind::Video);
        let shared = state.shared.lock().unwrap();
        let assets = shared.assets.read().unwrap();
        assert!(
            assets
                .iter()
                .any(|item| item.path == clip && item.is_video()),
            "watch event should add the video to the in-memory library"
        );
        drop(assets);
        drop(shared);
        let _ = std::fs::remove_dir_all(&base);
    }

    fn test_state(tag: &str) -> (PathBuf, PathBuf, Arc<AppState>) {
        let base = temp_dir(tag);
        let lib = base.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let state = AppState::open_for_test(base.join("data"), Some(lib.clone()));
        (base, lib, state)
    }

    /// 精确重复组的成员路径（按成员路径排序，便于断言无过期路径）。
    fn exact_group_paths(state: &Arc<AppState>) -> Vec<(String, Vec<PathBuf>)> {
        let shared = state.shared.lock().unwrap();
        shared
            .dedup
            .groups
            .iter()
            .map(|group| {
                (
                    group.key.clone(),
                    group
                        .assets
                        .iter()
                        .map(|asset| asset.path.clone())
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn saved_searches_and_collections_stay_in_sync_with_shared_state() {
        use crate::model::DuplicateNameError;

        let (base, lib, state) = test_state("organization");
        for index in 0..2u8 {
            write_test_image(&lib.join(format!("{index}.png")), [index, 0, 0]);
        }
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        let paths = state
            .shared
            .lock()
            .unwrap()
            .assets
            .read()
            .unwrap()
            .iter()
            .map(|asset| asset.path.clone())
            .collect::<Vec<_>>();
        assert_eq!(paths.len(), 2);

        let saved = state
            .save_saved_search_with_view(
                "收藏",
                &Filter::Favorites,
                "is:fav",
                &SavedSearchView {
                    sort_key: "name".into(),
                    ..SavedSearchView::default()
                },
            )
            .unwrap();
        let renamed = state.rename_saved_search(saved.id, "我的收藏").unwrap();
        assert_eq!(renamed.id, saved.id);
        assert_eq!(
            state.shared.lock().unwrap().saved_searches[0].name,
            "我的收藏"
        );
        let duplicate = state
            .save_saved_search("我的收藏", &Filter::All, "")
            .unwrap_err();
        assert!(duplicate.downcast_ref::<DuplicateNameError>().is_some());

        let updated = state
            .update_saved_search(
                saved.id,
                &Filter::Tag("风景".into()),
                "山",
                &SavedSearchView::default(),
            )
            .unwrap();
        assert_eq!(updated.id, saved.id);
        assert_eq!(updated.filter, Filter::Tag("风景".into()));
        state.set_saved_search_pinned(saved.id, true).unwrap();
        assert!(state.shared.lock().unwrap().saved_searches[0].pinned);

        let album = state.create_collection("旅行").unwrap();
        assert_eq!(state.add_assets_to_collection(album.id, &paths).unwrap(), 2);
        assert_eq!(state.collections().unwrap()[0].asset_count, 2);
        assert_eq!(state.collection_assets(album.id).unwrap().len(), 2);
        assert_eq!(state.asset_collections(&paths[0]).unwrap().len(), 1);
        assert_eq!(
            state
                .remove_assets_from_collection(album.id, &paths[..1])
                .unwrap(),
            1
        );
        assert_eq!(state.collections().unwrap()[0].asset_count, 1);

        // 移除来源：只清相册关系行，资产行与磁盘文件都不动。
        assert_eq!(state.remove_root(&lib).unwrap(), 2);
        assert_eq!(state.collections().unwrap()[0].asset_count, 0);
        assert!(lib.join("0.png").exists());
        assert!(lib.join("1.png").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cross_source_move_preserves_tags_and_clears_pending_cleanup() {
        let (base, lib, state) = test_state("cross-source-move");
        let second = base.join("lib2");
        std::fs::create_dir_all(&second).unwrap();
        let old = lib.join("a.png");
        write_test_image(&old, [11, 22, 33]);
        state.scan_blocking(true).unwrap();
        state
            .add_tags(std::slice::from_ref(&old), "cross-keep")
            .unwrap();

        let moved = second.join("moved.png");
        std::fs::rename(&old, &moved).unwrap();
        state.add_roots(vec![second.clone()]).unwrap();
        state.scan_blocking(true).unwrap();

        let shared = state.shared.lock().unwrap();
        let assets = shared.assets.read().unwrap();
        assert_eq!(assets.len(), 1, "cross-source move must not duplicate rows");
        assert_eq!(assets[0].path, moved);
        assert_eq!(assets[0].library_root, second);
        assert!(
            assets[0]
                .all_tags()
                .any(|tag| tag.tag == "cross-keep" && tag.category == "manual")
        );
        assert!(
            shared
                .pending_cleanup
                .as_ref()
                .is_none_or(|pending| !pending.paths.contains(&old))
        );
        drop(assets);
        drop(shared);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn offline_source_watcher_recovers_when_directory_returns() {
        let base = temp_dir("watch-recover");
        let lib = base.join("lib");
        let state = AppState::open_for_test_with_watch(base.join("data"), Some(lib.clone()));

        let status = state.source_statuses().remove(0);
        assert!(!status.online);
        assert_eq!(
            status.error.as_ref().and_then(|error| error.key()),
            Some("notice.source.offline_watch_retry")
        );
        assert!(status.watch_retry);

        std::fs::create_dir_all(&lib).unwrap();
        state.retry_watchers_once();
        let status = state.source_statuses().remove(0);
        assert!(status.online);
        assert!(status.error.is_none());

        // 恢复的不只是状态：新事件必须真的被监听线程接收。
        let recovered = lib.join("recovered.png");
        write_test_image(&recovered, [7, 7, 7]);
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if state
                .shared
                .lock()
                .unwrap()
                .assets
                .read()
                .unwrap()
                .iter()
                .any(|asset| asset.path == recovered)
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "目录恢复后监听未自动恢复：{}",
                lib.display()
            );
            std::thread::sleep(Duration::from_millis(80));
        }

        state.stop_watching();
        drop(state);
        cleanup_dir(&base);
    }

    #[test]
    fn runtime_watch_error_rebuilds_watcher_when_source_is_accessible() {
        let base = temp_dir("watch-runtime-recover");
        let lib = base.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let state = AppState::open_for_test_with_watch(base.join("data"), Some(lib.clone()));

        // 运行中监听报错（网络盘断线等）：重试线程应丢弃旧句柄并重建 watcher。
        crate::watch::mark_source_error(
            &state,
            &lib,
            "文件监听错误：模拟断线；请手动重新扫描该来源".into(),
            true,
        );
        assert!(state.source_statuses().remove(0).error.is_some());
        state.retry_watchers_once();
        let status = state.source_statuses().remove(0);
        assert!(status.online);
        assert!(status.error.is_none(), "恢复后应清除监听错误");

        // 重建后的监听仍能接收真实事件。
        let recovered = lib.join("after-recover.png");
        write_test_image(&recovered, [9, 8, 7]);
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if state
                .shared
                .lock()
                .unwrap()
                .assets
                .read()
                .unwrap()
                .iter()
                .any(|asset| asset.path == recovered)
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "重建后的监听未接收事件：{}",
                lib.display()
            );
            std::thread::sleep(Duration::from_millis(80));
        }

        state.stop_watching();
        drop(state);
        cleanup_dir(&base);
    }

    #[test]
    fn real_notify_indexes_renames_and_deletes_without_duplicates() {
        let base = temp_dir("notify-integration");
        let lib = base.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let state = AppState::open_for_test_with_watch(base.join("data"), Some(lib.clone()));
        let deadline = Instant::now() + Duration::from_secs(30);
        let wait = |check: &dyn Fn() -> bool, label: &str| {
            while !check() {
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for {label} under {}",
                    lib.display()
                );
                std::thread::sleep(Duration::from_millis(80));
            }
        };

        // 连续写入形成事件批次，验证监听不会重复入库。
        for index in 0..60u8 {
            write_test_image(&lib.join(format!("burst-{index:02}.png")), [index, 40, 70]);
        }
        wait(
            &|| {
                let shared = state.shared.lock().unwrap();
                let assets = shared.assets.read().unwrap();
                assets.len() == 60
                    && assets
                        .iter()
                        .map(|asset| &asset.path)
                        .collect::<HashSet<_>>()
                        .len()
                        == 60
            },
            "60 notify events",
        );

        let old = lib.join("burst-00.png");
        let renamed = lib.join("renamed.png");
        std::fs::rename(&old, &renamed).unwrap();
        wait(
            &|| {
                let shared = state.shared.lock().unwrap();
                let assets = shared.assets.read().unwrap();
                assets.len() == 60
                    && assets.iter().any(|asset| asset.path == renamed)
                    && !assets.iter().any(|asset| asset.path == old)
            },
            "rename event",
        );

        std::fs::remove_file(&renamed).unwrap();
        wait(
            &|| {
                let shared = state.shared.lock().unwrap();
                let assets = shared.assets.read().unwrap();
                assets.len() == 59 && !assets.iter().any(|asset| asset.path == renamed)
            },
            "delete event",
        );

        state.stop_watching();
        drop(state);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn scan_filter_impact_batches_keep_and_remove_existing_assets() {
        let (base, lib, state) = test_state("scan-filter-impact");
        write_test_image(&lib.join("keep.png"), [1, 2, 3]);
        let excluded = lib.join("cache").join("skip.png");
        write_test_image(&excluded, [4, 5, 6]);
        state.scan_blocking(true).unwrap();
        assert_eq!(state.shared.lock().unwrap().counts.total(), 2);

        let config = ScanFilterConfig {
            exclude_globs: vec!["cache/**".into()],
            ..ScanFilterConfig::default()
        };
        let impact = state.scan_filter_indexed_impact(&lib, &config).unwrap();
        assert_eq!(impact.indexed, 2);
        assert_eq!(impact.excluded, vec![excluded.clone()]);
        assert_eq!(impact.kept, 1);

        // 保留：规则只影响后续扫描，已入库记录仍在。
        let applied = state
            .apply_scan_filter(&lib, config.clone(), ExcludedAssetAction::Keep)
            .unwrap();
        assert_eq!(applied.removed, 0);
        assert_eq!(state.shared.lock().unwrap().counts.total(), 2);
        assert_eq!(state.scan_filter(&lib), config);
        state.scan_blocking(true).unwrap();
        assert_eq!(state.shared.lock().unwrap().counts.total(), 2);

        // 移出：只删 DB/内存记录，磁盘文件保留；重扫不再导入。
        let applied = state
            .apply_scan_filter(&lib, config.clone(), ExcludedAssetAction::RemoveFromLibrary)
            .unwrap();
        assert_eq!(applied.removed, 1);
        assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
        assert!(excluded.exists());
        state.scan_blocking(true).unwrap();
        assert_eq!(state.shared.lock().unwrap().counts.total(), 1);

        let invalid = ScanFilterConfig {
            exclude_globs: vec!["[".into()],
            ..ScanFilterConfig::default()
        };
        assert!(
            state
                .apply_scan_filter(&lib, invalid, ExcludedAssetAction::Keep)
                .is_err()
        );
        assert_eq!(state.scan_filter(&lib), config);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn remove_from_library_keeps_disk_file_and_rescan_skips_then_restores() {
        let (base, lib, state) = test_state("remove-ignore-path");
        let keep = lib.join("keep.png");
        let removed = lib.join("removed.png");
        write_test_image(&keep, [1, 2, 3]);
        write_test_image(&removed, [9, 8, 7]);
        state.scan_blocking(true).unwrap();
        state
            .add_tags(std::slice::from_ref(&removed), "gone-tag")
            .unwrap();

        let count = state
            .remove_from_library(std::slice::from_ref(&removed))
            .unwrap();
        assert_eq!(count, 1);
        // 只动 DB：磁盘文件必须原样保留。
        assert!(removed.exists());
        assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
        assert!(state.ignore_rules().contains_path(&removed));
        assert!(
            state
                .setting(scan_filter::IGNORE_RULES_SETTING_KEY)
                .is_some()
        );

        // 重扫不会重新导入已忽略路径。
        state.scan_blocking(true).unwrap();
        assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
        let summary = state.scan_summary().unwrap();
        assert_eq!(summary.skipped, 1);
        assert!(removed.exists());

        // 恢复后下一次重扫重新导入。
        assert_eq!(
            state
                .restore_ignored_paths(std::slice::from_ref(&removed))
                .unwrap(),
            1
        );
        assert!(!state.ignore_rules().contains_path(&removed));
        state.scan_blocking(true).unwrap();
        assert_eq!(state.shared.lock().unwrap().counts.total(), 2);
        assert!(
            state
                .shared
                .lock()
                .unwrap()
                .assets
                .read()
                .unwrap()
                .iter()
                .any(|asset| asset.path == removed)
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn hash_ignore_skips_same_content_copies_until_restored() {
        let (base, lib, state) = test_state("remove-ignore-hash");
        let original = lib.join("original.png");
        write_test_image(&original, [5, 6, 7]);
        state.scan_blocking(true).unwrap();

        state
            .remove_from_library_with_hash(std::slice::from_ref(&original))
            .unwrap();
        assert!(original.exists());
        let rules = state.ignore_rules();
        assert_eq!(rules.sha1.len(), 1);
        assert!(rules.contains_path(&original));

        // 同内容的新副本在哈希粒度上同样被跳过。
        let copy = lib.join("copy.png");
        std::fs::copy(&original, &copy).unwrap();
        state.scan_blocking(true).unwrap();
        assert_eq!(state.shared.lock().unwrap().counts.total(), 0);
        assert_eq!(state.scan_summary().unwrap().skipped, 1);

        state.restore_ignored_hashes(&rules.sha1).unwrap();
        assert!(state.ignore_rules().sha1.is_empty());
        state.scan_blocking(true).unwrap();
        // 原路径仍在路径忽略列表里，只有新副本会被导入。
        assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
        assert!(
            state
                .shared
                .lock()
                .unwrap()
                .assets
                .read()
                .unwrap()
                .iter()
                .any(|asset| asset.path == copy)
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn ignored_glob_persists_and_blocks_scan_until_restored() {
        let (base, lib, state) = test_state("ignore-glob");
        write_test_image(&lib.join("keep.png"), [1, 1, 1]);
        write_test_image(&lib.join("cache").join("skip.png"), [2, 2, 2]);

        assert!(state.add_ignored_glob(&lib, "cache/**").unwrap());
        assert!(!state.add_ignored_glob(&lib, "cache/**").unwrap());
        assert!(
            state
                .setting(scan_filter::IGNORE_RULES_SETTING_KEY)
                .unwrap()
                .contains("cache/**")
        );
        state.scan_blocking(true).unwrap();
        assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
        assert!(lib.join("cache").join("skip.png").exists());

        assert!(state.restore_ignored_glob(&lib, "cache/**").unwrap());
        state.scan_blocking(true).unwrap();
        assert_eq!(state.shared.lock().unwrap().counts.total(), 2);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn scan_summary_reports_imported_updated_and_skipped() {
        let (base, lib, state) = test_state("scan-summary");
        for index in 0..3u8 {
            write_test_image(&lib.join(format!("{index}.png")), [index, 20, 30]);
        }
        state.scan_blocking(true).unwrap();

        let summary = state.scan_summary().unwrap();
        assert_eq!(summary.files, 3);
        assert_eq!(summary.imported, 3);
        assert_eq!(summary.updated, 0);
        assert_eq!(summary.skipped, 0);
        assert_eq!(summary.removed, 0);
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.sources.len(), 1);
        assert_eq!(summary.sources[0].root, lib);
        assert!(summary.elapsed_secs >= 0.0);

        let progress = state.scan_progress();
        assert_eq!(progress.phase, ScanPhase::Done);
        assert_eq!((progress.done, progress.total), (3, 3));
        assert_eq!(progress.source.as_deref(), Some(lib.as_path()));
        assert!(progress.eta_secs.is_none());

        // 暖库重扫：全部计入“跳过”，且耗时与吞吐字段仍然可用。
        state.scan_blocking(true).unwrap();
        let summary = state.scan_summary().unwrap();
        assert_eq!(summary.imported, 0);
        assert_eq!(summary.updated, 0);
        assert_eq!(summary.skipped, 3);
        assert!(summary.elapsed_secs >= 0.0);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn replacing_file_content_clears_derived_tags_but_keeps_manual_tags() {
        let (base, lib, state) = undo_state("content-replace", &["a.png"]);
        let a = lib.join("a.png");
        state
            .add_tags(std::slice::from_ref(&a), "keep_manual")
            .unwrap();
        set_auto_tags(
            &state,
            &a,
            &[TagHit {
                tag: "old_auto".into(),
                category: "general".into(),
                score: 0.9,
                vocab_index: None,
            }],
        );
        assert!(db_asset(&state, &a).tagged);

        // mtime 以秒落库，睡过整秒确保重写被识别为内容变化。
        std::thread::sleep(Duration::from_millis(1100));
        write_test_image(&a, [200, 10, 10]);
        state.scan_blocking(true).unwrap();

        let asset = db_asset(&state, &a);
        assert!(!asset.tagged, "replaced content must be tagged again");
        assert!(asset.tags.is_empty(), "stale auto tags must be cleared");
        assert_eq!(asset.rating, "");
        assert_eq!(asset.group, "");
        assert!(
            asset.manual_tags.iter().any(|tag| tag.tag == "keep_manual"),
            "manual tags belong to the path and stay"
        );
        cleanup_dir(&base);
    }

    #[test]
    fn scan_summary_keeps_each_source_separate() {
        let (base, lib, state) = test_state("scan-summary-multi");
        let second = base.join("lib2");
        std::fs::create_dir_all(&second).unwrap();
        write_test_image(&lib.join("a.png"), [1, 0, 0]);
        write_test_image(&second.join("b.png"), [2, 0, 0]);
        state.add_roots(vec![second.clone()]).unwrap();
        state.scan_blocking(true).unwrap();

        let summary = state.scan_summary().unwrap();
        assert_eq!(summary.files, 2);
        assert_eq!(summary.imported, 2);
        assert_eq!(summary.sources.len(), 2);
        assert!(
            summary
                .sources
                .iter()
                .any(|source| source.root == lib && source.counts.discovered == 1)
        );
        assert!(
            summary
                .sources
                .iter()
                .any(|source| source.root == second && source.counts.discovered == 1)
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn scan_progress_reporter_throttles_updates_and_cancels_cleanly() {
        let (base, lib, state) = test_state("scan-progress");
        let mut reporter = ScanProgressReporter::new(&state, &lib, 2, 3);
        let discovering = state.scan_progress();
        assert_eq!(discovering.phase, ScanPhase::Discovering);
        assert_eq!((discovering.source_index, discovering.source_total), (2, 3));

        reporter.set_phase(ScanPhase::Hashing, 100);
        let file = lib.join("a.png");
        reporter.tick(1, Some(&file));
        // 阶段切换刚发布过，同一节流窗口内的逐文件推进不应再次写共享状态。
        assert_eq!(state.scan_progress().done, 0);
        reporter.tick(2, None);
        assert_eq!(state.scan_progress().done, 0);

        std::thread::sleep(SCAN_PROGRESS_INTERVAL + Duration::from_millis(30));
        reporter.tick(3, None);
        let progress = state.scan_progress();
        assert_eq!(progress.done, 3);
        assert_eq!(progress.total, 100);
        assert!(progress.eta_secs.is_some());

        reporter.cancelled();
        let progress = state.scan_progress();
        assert_eq!(progress.phase, ScanPhase::Done);
        assert!(progress.eta_secs.is_none());
        assert_eq!(progress.current, None);
        assert_eq!(state.shared.lock().unwrap().status, "已停止");
        drop(reporter);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn rescan_root_tracks_status_and_removes_confirmed_missing() {
        let (base, lib, state) = test_state("rescan-status");
        for index in 0..3u8 {
            write_test_image(&lib.join(format!("{index}.png")), [index, 0, 0]);
        }
        state.rescan_root_blocking(lib.clone(), true).unwrap();

        let statuses = state.source_statuses();
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].root, lib);
        assert_eq!(statuses[0].asset_count, 3);
        assert_eq!(statuses[0].counts.discovered, 3);
        assert_eq!(statuses[0].counts.imported, 3);
        assert_eq!(statuses[0].counts.updated, 0);
        assert!(statuses[0].online);
        assert!(statuses[0].last_scan.is_some());
        assert!(statuses[0].error.is_none());
        assert_eq!(state.shared.lock().unwrap().counts.total(), 3);

        std::fs::remove_file(lib.join("1.png")).unwrap();
        state.rescan_root_blocking(lib.clone(), true).unwrap();

        let statuses = state.source_statuses();
        assert_eq!(statuses[0].asset_count, 2);
        assert_eq!(statuses[0].counts.discovered, 2);
        assert_eq!(statuses[0].counts.removed, 1);
        assert_eq!(state.shared.lock().unwrap().counts.total(), 2);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn confirm_pending_cleanup_rechecks_files_restored_after_scan() {
        let (base, lib, state) = test_state("cleanup-recheck");
        let keep = lib.join("keep.png");
        let gone = lib.join("gone.png");
        write_test_image(&keep, [1, 2, 3]);
        write_test_image(&gone, [4, 5, 6]);
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        std::fs::remove_file(&gone).unwrap();
        {
            let mut shared = state.shared.lock().unwrap();
            shared.pending_cleanup = Some(PendingCleanup {
                roots: vec![lib.clone()],
                paths: [gone.clone(), keep.clone()].into_iter().collect(),
            });
        }

        assert_eq!(state.confirm_pending_cleanup().unwrap(), 1);
        let shared = state.shared.lock().unwrap();
        assert_eq!(shared.counts.total(), 1);
        assert!(
            shared
                .assets
                .read()
                .unwrap()
                .iter()
                .any(|asset| asset.path == keep),
            "file restored before confirmation must keep its record"
        );
        assert!(shared.status.contains("保留 1 张已恢复文件"));
        drop(shared);
        cleanup_dir(&base);
    }

    #[test]
    fn rescan_root_preserves_tags_across_rename() {
        let (base, lib, state) = test_state("rescan-rename");
        let old = lib.join("old.png");
        write_test_image(&old, [10, 20, 30]);
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        state
            .add_tags(std::slice::from_ref(&old), "keepme")
            .unwrap();

        let new = lib.join("new.png");
        std::fs::rename(&old, &new).unwrap();
        state.rescan_root_blocking(lib.clone(), true).unwrap();

        let shared = state.shared.lock().unwrap();
        let assets = shared.assets.read().unwrap();
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].path, new);
        assert!(
            assets[0]
                .all_tags()
                .any(|tag| tag.tag == "keepme" && tag.category == "manual")
        );
        drop(assets);
        drop(shared);
        assert_eq!(state.source_statuses()[0].asset_count, 1);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn offline_source_rescan_keeps_records_and_marks_error() {
        let (base, lib, state) = test_state("offline");
        write_test_image(&lib.join("a.png"), [1, 2, 3]);
        state.rescan_root_blocking(lib.clone(), true).unwrap();

        std::fs::rename(&lib, base.join("offline")).unwrap();
        let error = state.rescan_root(lib.clone()).unwrap_err();
        assert!(format!("{error:#}").contains("不可访问"));

        let statuses = state.source_statuses();
        assert_eq!(statuses.len(), 1);
        assert!(!statuses[0].online);
        assert!(statuses[0].error.is_some());
        assert_eq!(statuses[0].asset_count, 1);
        assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn scan_filter_excludes_previews_persists_and_rescans() {
        let (base, lib, state) = test_state("scan-filter");
        write_test_image(&lib.join("keep.png"), [1, 2, 3]);
        write_test_image(&lib.join("cache").join("skip.png"), [4, 5, 6]);

        let config = ScanFilterConfig {
            exclude_globs: vec!["cache/**".into()],
            ..ScanFilterConfig::default()
        };
        let preview = state.preview_scan_filter(&lib, &config).unwrap();
        assert_eq!((preview.matched, preview.excluded), (1, 1));
        assert_eq!(preview.sample_excluded.len(), 1);

        state.set_scan_filter(&lib, config.clone()).unwrap();
        assert_eq!(state.scan_filter(&lib), config);
        let saved = state.setting("scan.filters").unwrap();
        assert!(saved.contains("cache/**"));

        state.scan_blocking(true).unwrap();
        assert_eq!(state.source_statuses()[0].asset_count, 1);
        assert_eq!(state.shared.lock().unwrap().counts.total(), 1);

        state
            .set_scan_filter(&lib, ScanFilterConfig::default())
            .unwrap();
        assert_eq!(state.scan_filter(&lib), ScanFilterConfig::default());
        state.scan_blocking(true).unwrap();
        assert_eq!(state.source_statuses()[0].asset_count, 2);
        assert_eq!(state.shared.lock().unwrap().counts.total(), 2);

        let invalid = ScanFilterConfig {
            exclude_globs: vec!["[".into()],
            ..ScanFilterConfig::default()
        };
        assert!(state.set_scan_filter(&lib, invalid).is_err());
        assert_eq!(state.scan_filter(&lib), ScanFilterConfig::default());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn watch_batch_adds_removes_and_restores_rename_tags() {
        let (base, lib, state) = test_state("watch-batch");
        let old = lib.join("a.png");
        write_test_image(&old, [1, 1, 1]);
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        state
            .add_tags(std::slice::from_ref(&old), "keepme")
            .unwrap();

        // 重命名：只把新路径交给监听批处理，靠 SHA1 + 磁盘缺失恢复标签。
        let renamed = lib.join("b.png");
        std::fs::rename(&old, &renamed).unwrap();
        crate::watch::handle_watch_batch(&state, &lib, vec![renamed.clone()]);
        {
            let shared = state.shared.lock().unwrap();
            let assets = shared.assets.read().unwrap();
            assert_eq!(assets.len(), 1);
            assert_eq!(assets[0].path, renamed);
            assert!(
                assets[0]
                    .all_tags()
                    .any(|tag| tag.tag == "keepme" && tag.category == "manual")
            );
        }

        // 新增
        let added = lib.join("c.png");
        write_test_image(&added, [9, 9, 9]);
        crate::watch::handle_watch_batch(&state, &lib, vec![added.clone()]);
        assert!(
            state
                .shared
                .lock()
                .unwrap()
                .assets
                .read()
                .unwrap()
                .iter()
                .any(|asset| asset.path == added)
        );

        // 删除：确认缺失后只移除 DB/内存记录。
        std::fs::remove_file(&added).unwrap();
        crate::watch::handle_watch_batch(&state, &lib, vec![added.clone()]);
        assert!(
            !state
                .shared
                .lock()
                .unwrap()
                .assets
                .read()
                .unwrap()
                .iter()
                .any(|asset| asset.path == added)
        );
        assert_eq!(state.source_statuses()[0].asset_count, 1);
        assert!(base.join("lib").join("b.png").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn watch_batch_refreshes_exact_groups_once_per_batch() {
        let (base, lib, state) = test_state("watch-dedup");
        let a = lib.join("a.png");
        write_test_image(&a, [12, 34, 56]);
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        assert!(exact_group_paths(&state).is_empty());

        // 新增一个与已有文件完全相同的内容：批次结束立即成组。
        let b = lib.join("b.png");
        std::fs::copy(&a, &b).unwrap();
        let before = state.shared.lock().unwrap().dedup.exact_refresh_count;
        crate::watch::handle_watch_batch(&state, &lib, vec![b.clone()]);
        let groups = exact_group_paths(&state);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1, vec![a.clone(), b.clone()]);
        let sha1 = groups[0].0.clone();
        assert!(!sha1.is_empty());
        assert_eq!(
            state.shared.lock().unwrap().dedup.exact_refresh_count,
            before + 1,
            "单个新增批次只刷新一次"
        );

        // 同一批新增两张：仍然只刷新一次，不按文件重建。
        let c = lib.join("c.png");
        let d = lib.join("d.png");
        std::fs::copy(&a, &c).unwrap();
        std::fs::copy(&a, &d).unwrap();
        let before = state.shared.lock().unwrap().dedup.exact_refresh_count;
        crate::watch::handle_watch_batch(&state, &lib, vec![c.clone(), d.clone()]);
        assert_eq!(
            exact_group_paths(&state),
            vec![(
                sha1.clone(),
                vec![a.clone(), b.clone(), c.clone(), d.clone()]
            )]
        );
        assert_eq!(
            state.shared.lock().unwrap().dedup.exact_refresh_count,
            before + 1,
            "多文件批次也只刷新一次"
        );

        // 删除一张：组立即收缩，无过期成员。
        std::fs::remove_file(&c).unwrap();
        let before = state.shared.lock().unwrap().dedup.exact_refresh_count;
        crate::watch::handle_watch_batch(&state, &lib, vec![c.clone()]);
        assert_eq!(
            exact_group_paths(&state),
            vec![(sha1.clone(), vec![a.clone(), b.clone(), d.clone()])]
        );
        assert_eq!(
            state.shared.lock().unwrap().dedup.exact_refresh_count,
            before + 1
        );

        // 再删两张：只剩一个成员，过期组立即消失。
        std::fs::remove_file(&b).unwrap();
        std::fs::remove_file(&d).unwrap();
        crate::watch::handle_watch_batch(&state, &lib, vec![b.clone(), d.clone()]);
        assert!(exact_group_paths(&state).is_empty(), "不能残留过期去重组");
        assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn watch_batch_rename_updates_exact_group_paths_without_stale_member() {
        let (base, lib, state) = test_state("watch-dedup-rename");
        let a = lib.join("a.png");
        let b = lib.join("b.png");
        write_test_image(&a, [3, 4, 5]);
        std::fs::copy(&a, &b).unwrap();
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        let groups = exact_group_paths(&state);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1, vec![a.clone(), b.clone()]);

        // 只把新路径交给监听批次：靠 SHA1 + 旧路径缺失恢复同一记录。
        let renamed = lib.join("renamed.png");
        std::fs::rename(&b, &renamed).unwrap();
        crate::watch::handle_watch_batch(&state, &lib, vec![renamed.clone()]);
        assert_eq!(
            exact_group_paths(&state),
            vec![(groups[0].0.clone(), vec![a.clone(), renamed.clone()])],
            "重命名后旧路径不得残留在去重组"
        );
        assert_eq!(state.shared.lock().unwrap().counts.total(), 2);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn watch_batch_cross_source_move_updates_exact_group_paths() {
        let (base, lib, state) = test_state("watch-dedup-cross-source");
        let second = base.join("lib2");
        std::fs::create_dir_all(&second).unwrap();
        state.add_roots(vec![second.clone()]).unwrap();
        let a = lib.join("a.png");
        let b = lib.join("b.png");
        write_test_image(&a, [21, 22, 23]);
        std::fs::copy(&a, &b).unwrap();
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        let groups = exact_group_paths(&state);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1, vec![a.clone(), b.clone()]);

        let moved = second.join("moved.png");
        std::fs::rename(&a, &moved).unwrap();
        crate::watch::handle_watch_batch(&state, &second, vec![moved.clone()]);
        assert_eq!(
            exact_group_paths(&state),
            vec![(groups[0].0.clone(), vec![b.clone(), moved.clone()])],
            "跨来源移动后组内只保留新路径"
        );
        {
            let shared = state.shared.lock().unwrap();
            let assets = shared.assets.read().unwrap();
            assert_eq!(assets.len(), 2, "跨来源移动不能复制记录");
            assert!(assets.iter().any(|asset| asset.path == moved));
            assert!(!assets.iter().any(|asset| asset.path == a));
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn watch_batch_keeps_records_and_groups_when_source_offline() {
        let (base, lib, state) = test_state("watch-dedup-offline");
        let a = lib.join("a.png");
        let b = lib.join("b.png");
        write_test_image(&a, [31, 32, 33]);
        std::fs::copy(&a, &b).unwrap();
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        let groups = exact_group_paths(&state);
        assert_eq!(groups.len(), 1);

        // 模拟网络盘/OneDrive 离线：整个来源目录不可见，事件只剩“缺失”。
        let offline = base.join("lib-offline");
        std::fs::rename(&lib, &offline).unwrap();
        let before = state.shared.lock().unwrap().dedup.exact_refresh_count;
        crate::watch::handle_watch_batch(&state, &lib, vec![a.clone(), b.clone()]);
        {
            let shared = state.shared.lock().unwrap();
            assert_eq!(
                shared.dedup.exact_refresh_count, before,
                "离线批次不得重建去重组"
            );
            assert_eq!(
                shared.assets.read().unwrap().len(),
                2,
                "来源离线/不可访问时绝不删除记录"
            );
            assert!(!shared.source_statuses[&lib].online);
            assert_eq!(
                shared.source_statuses[&lib]
                    .error
                    .as_ref()
                    .and_then(|error| error.key()),
                Some("notice.source.offline_kept")
            );
            assert!(shared.source_statuses[&lib].watch_retry);
            assert!(
                shared
                    .error
                    .as_deref()
                    .is_some_and(|error| error.starts_with("来源离线"))
            );
        }
        assert_eq!(exact_group_paths(&state), groups);

        // 目录恢复后下一批次把来源标回在线，记录与组保持不变。
        std::fs::rename(&offline, &lib).unwrap();
        crate::watch::handle_watch_batch(&state, &lib, vec![a.clone()]);
        {
            let shared = state.shared.lock().unwrap();
            assert!(shared.source_statuses[&lib].online);
            assert!(shared.source_statuses[&lib].error.is_none());
            assert!(shared.error.is_none());
        }
        assert_eq!(exact_group_paths(&state), groups);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn directory_rename_updates_exact_group_paths() {
        let (base, lib, state) = test_state("watch-dedup-dir-rename");
        let sub = lib.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let a = sub.join("a.png");
        let b = sub.join("b.png");
        write_test_image(&a, [41, 42, 43]);
        std::fs::copy(&a, &b).unwrap();
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        assert_eq!(exact_group_paths(&state).len(), 1);

        // 平台补发文件级事件时，同一批次内两张新路径各自接管旧记录。
        let sub2 = lib.join("sub2");
        std::fs::rename(&sub, &sub2).unwrap();
        let moved_a = sub2.join("a.png");
        let moved_b = sub2.join("b.png");
        crate::watch::handle_watch_batch(&state, &lib, vec![moved_a.clone(), moved_b.clone()]);
        let groups = exact_group_paths(&state);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1, vec![moved_a.clone(), moved_b.clone()]);

        // 平台只发目录事件时监听层忽略，下一次扫描对账恢复路径且组不留旧路径。
        let sub3 = lib.join("sub3");
        std::fs::rename(&sub2, &sub3).unwrap();
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        assert_eq!(
            exact_group_paths(&state)[0].1,
            vec![sub3.join("a.png"), sub3.join("b.png")]
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn excluded_existing_file_is_not_treated_as_rename_source() {
        let (base, lib, state) = test_state("filter-rename");
        let old = lib.join("old.png");
        write_test_image(&old, [7, 8, 9]);
        state.rescan_root_blocking(lib.clone(), true).unwrap();
        state
            .add_tags(std::slice::from_ref(&old), "keepme")
            .unwrap();

        let filter = ScanFilterConfig {
            exclude_globs: vec!["old.png".into()],
            ..ScanFilterConfig::default()
        };
        state.set_scan_filter(&lib, filter).unwrap();

        // 与 old.png 内容相同的 new.png：old.png 只是被排除，仍在磁盘上，
        // 不能被当成“已迁移”的旧路径而搬走标签。
        let new = lib.join("new.png");
        std::fs::copy(&old, &new).unwrap();
        state.rescan_root_blocking(lib.clone(), true).unwrap();

        let shared = state.shared.lock().unwrap();
        let assets = shared.assets.read().unwrap();
        assert_eq!(assets.len(), 2);
        let old_asset = assets.iter().find(|asset| asset.path == old).unwrap();
        assert!(
            old_asset
                .all_tags()
                .any(|tag| tag.tag == "keepme" && tag.category == "manual")
        );
        let new_asset = assets.iter().find(|asset| asset.path == new).unwrap();
        assert!(!new_asset.all_tags().any(|tag| tag.tag == "keepme"));
        drop(assets);
        drop(shared);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn backup_plan_persists_and_scheduler_runs_once_per_interval() {
        let (base, _lib, state) = test_state("backup-plan");
        assert!(
            state.run_scheduled_backup().unwrap().is_none(),
            "disabled default plan must not back up"
        );
        let plan = BackupPlan {
            enabled: true,
            frequency: crate::backup::BackupFrequency::Daily,
            keep_files: 3,
            keep_days: None,
        };
        state.set_backup_plan(&plan).unwrap();
        let stored = Db::open(&state.db_path)
            .unwrap()
            .setting(backup::BACKUP_PLAN_KEY)
            .unwrap();
        assert!(stored.is_some(), "plan should be stored in settings JSON");
        assert_eq!(state.backup_plan(), plan);

        let first = state.run_scheduled_backup().unwrap();
        assert!(
            first.is_some(),
            "enabled plan with no backup should run now"
        );
        let status = state.backup_status();
        assert!(status.last_path.is_some());
        assert!(status.last_at.is_some());
        assert!(status.next_due.is_some());
        assert!(
            state.run_scheduled_backup().unwrap().is_none(),
            "second tick must wait for the daily interval"
        );
        drop(state);
        cleanup_dir(&base);
    }

    #[test]
    fn scheduled_backup_skips_while_scanning_or_tagging() {
        let (base, _lib, state) = test_state("backup-skip");
        let dir = backup::ensure_backups_dir(&state.data_dir()).unwrap();
        std::fs::write(dir.join("kanalib-20200101-000000.db"), b"old").unwrap();
        let plan = BackupPlan {
            enabled: true,
            keep_files: 5,
            ..Default::default()
        };
        state.set_backup_plan(&plan).unwrap();

        state.shared.lock().unwrap().scanning = true;
        assert!(state.run_scheduled_backup().unwrap().is_none());
        assert!(
            state
                .backup_status()
                .skipped_reason
                .as_deref()
                .is_some_and(|reason| reason.contains("扫描"))
        );
        state.shared.lock().unwrap().scanning = false;

        *state.tag_worker.lock().unwrap() = true;
        assert!(state.run_scheduled_backup().unwrap().is_none());
        assert!(
            state
                .backup_status()
                .skipped_reason
                .as_deref()
                .is_some_and(|reason| reason.contains("打标"))
        );
        *state.tag_worker.lock().unwrap() = false;

        assert!(state.run_scheduled_backup().unwrap().is_some());
        assert!(state.backup_status().skipped_reason.is_none());
        drop(state);
        cleanup_dir(&base);
    }

    #[test]
    fn backup_now_rejects_scanning_and_writes_when_idle() {
        let (base, _lib, state) = test_state("backup-now");
        state.shared.lock().unwrap().scanning = true;
        let error = state.backup_now().unwrap_err().to_string();
        assert!(error.contains("扫描"), "{error}");
        state.shared.lock().unwrap().scanning = false;

        let report = state.backup_now().unwrap();
        assert!(report.integrity_ok);
        assert!(report.destination.is_file());
        drop(state);
        cleanup_dir(&base);
    }

    #[test]
    fn restore_backup_rejects_scanning_or_tagging() {
        let base = temp_dir("restore-busy");
        let data_root = base.join("data");
        let db_path = data_root.join(".kanalib").join("kanalib.db");
        {
            let db = Db::open(&db_path).unwrap();
            db.set_setting("k", "v").unwrap();
        }
        let candidate = base.join("candidate.db");
        {
            let db = Db::open(&candidate).unwrap();
            db.set_setting("k", "restored").unwrap();
        }
        let state = AppState::open_for_test(data_root.clone(), None);
        state.shared.lock().unwrap().scanning = true;
        let error = state.restore_backup(&candidate).unwrap_err().to_string();
        assert!(error.contains("扫描"), "{error}");
        state.shared.lock().unwrap().scanning = false;

        *state.tag_worker.lock().unwrap() = true;
        let error = state.restore_backup(&candidate).unwrap_err().to_string();
        assert!(error.contains("打标"), "{error}");
        *state.tag_worker.lock().unwrap() = false;
        assert!(backup::pending_restore(&state.data_dir()).is_none());
        drop(state);
        cleanup_dir(&base);
    }

    #[test]
    fn restore_stages_then_applies_on_next_open_with_safety_backup() {
        let base = temp_dir("restore-open");
        let data_root = base.join("data");
        let db_path = data_root.join(".kanalib").join("kanalib.db");
        {
            let db = Db::open(&db_path).unwrap();
            db.set_setting("k", "v").unwrap();
            db.set_setting("library.local_roots", "[]").unwrap();
        }
        let candidate = base.join("candidate.db");
        {
            let db = Db::open(&candidate).unwrap();
            db.set_setting("k", "restored").unwrap();
            db.set_setting("library.local_roots", "[]").unwrap();
        }
        let state = AppState::open_for_test(data_root.clone(), None);
        let report = state.restore_backup(&candidate).unwrap();
        assert!(report.requires_restart);
        let safety = report.safety_backup.clone().unwrap();
        assert!(safety.is_file(), "safety backup should exist");
        // 运行中不替换，当前库保持旧数据。
        assert_eq!(
            Db::open(&db_path).unwrap().setting("k").unwrap().as_deref(),
            Some("v")
        );
        assert!(backup::pending_restore(&state.data_dir()).is_some());
        drop(state);

        let state = AppState::open_for_test(data_root.clone(), None);
        assert!(
            state.shared.lock().unwrap().status.contains("已应用备份"),
            "startup should report the applied backup"
        );
        assert_eq!(
            Db::open(&state.db_path())
                .unwrap()
                .setting("k")
                .unwrap()
                .as_deref(),
            Some("restored")
        );
        assert!(backup::pending_restore(&state.data_dir()).is_none());
        assert_eq!(
            Db::open(&safety).unwrap().setting("k").unwrap().as_deref(),
            Some("v")
        );
        drop(state);
        cleanup_dir(&base);
    }

    #[test]
    fn protected_glob_skips_batch_and_blocks_single_group() {
        let (base, lib, state) = test_state("protected-glob");
        let a = lib.join("a.png");
        let b = lib.join("b.png");
        write_test_image(&a, [1, 2, 3]);
        write_test_image(&b, [1, 2, 3]);
        state.rescan_root_blocking(lib.clone(), true).unwrap();

        let (key, keeper, duplicate) = {
            let shared = state.shared.lock().unwrap();
            let group = shared
                .dedup
                .groups
                .iter()
                .find(|group| group.member_count == 2)
                .expect("exact duplicate group");
            let keeper = group.keeper.clone().unwrap();
            let duplicate = group
                .duplicate_paths()
                .into_iter()
                .next()
                .expect("duplicate path");
            (group.key.clone(), keeper, duplicate)
        };

        let preview = state.add_protected_entry("**/*.png").unwrap();
        assert_eq!((preview.matched, preview.total), (2, 2));
        let summary = state.trash_preselected().unwrap();
        assert_eq!(
            (summary.groups, summary.assets, summary.protected_skipped),
            (0, 0, 1)
        );
        assert!(
            state
                .shared
                .lock()
                .unwrap()
                .status
                .contains("跳过 1 个受保护组")
        );
        let error = state.trash_dedup_group(&key).unwrap_err();
        assert!(
            format!("{error:#}").contains("受保护路径"),
            "unexpected error: {error:#}"
        );
        assert!(keeper.is_file() && duplicate.is_file());

        // 移除 glob 后普通路径恢复原判定；不触发实际回收站写入。
        state.remove_protected_path(Path::new("**/*.png")).unwrap();
        let matcher = state
            .shared
            .lock()
            .unwrap()
            .dedup
            .protected_matcher()
            .clone();
        assert!(!matcher.is_protected(&keeper));
        assert_eq!(
            state.preview_protected_entry("**/*.jpg").unwrap().matched,
            0
        );
        assert!(keeper.is_file() && duplicate.is_file());
        drop(state);
        cleanup_dir(&base);
    }

    #[test]
    fn read_only_local_source_is_protected_and_rejects_trash() {
        let base = temp_dir("read-only-local");
        let lib = base.join("lib");
        let archive = lib.join("archive");
        std::fs::create_dir_all(&archive).unwrap();
        let writable = lib.join("a.png");
        let read_only = archive.join("b.png");
        write_test_image(&writable, [4, 5, 6]);
        write_test_image(&read_only, [4, 5, 6]);

        let data = base.join("data");
        {
            let db = Db::open(&data.join(".kanalib").join("kanalib.db")).unwrap();
            db.upsert_source("local", "Archive", &archive.to_string_lossy(), "{}", true)
                .unwrap();
        }
        let state = AppState::open_for_test(data, Some(lib.clone()));
        state.rescan_root_blocking(lib.clone(), true).unwrap();

        let (key, keeper) = {
            let shared = state.shared.lock().unwrap();
            assert!(shared.dedup.is_protected(&read_only));
            assert!(!shared.dedup.is_protected(&writable));
            let group = shared
                .dedup
                .groups
                .iter()
                .find(|group| group.member_count == 2)
                .expect("cross-subdir duplicate group");
            (group.key.clone(), group.keeper.clone().unwrap())
        };
        assert_eq!(keeper, read_only, "只读来源应优先保留");

        assert!(state.set_dedup_keeper(&key, writable.clone(), GroupKind::Exact));
        let error = state.trash_dedup_group(&key).unwrap_err();
        assert!(
            format!("{error:#}").contains("本地只读来源"),
            "unexpected error: {error:#}"
        );
        assert!(writable.is_file() && read_only.is_file());
        drop(state);
        cleanup_dir(&base);
    }

    fn read_rgb(path: &Path) -> RgbImage {
        image::ImageReader::open(path)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8()
    }

    #[test]
    fn v4_thumb_cache_invalidates_v3_files_without_reusing_them() {
        let dir = temp_dir("thumb-v4");
        let cache = dir.join("thumbs");
        std::fs::create_dir_all(&cache).unwrap();
        let source = dir.join("a.png");
        std::fs::write(&source, b"x").unwrap();
        let v4 = thumb_target(&source, &cache, 1, 2, 1);
        let v3_key = format!("v3-{}-{}-{}-{}", source.to_string_lossy(), 1, 2, "png");
        let v3_hash = blake3::hash(v3_key.as_bytes()).to_hex();
        let v3 = cache.join(format!("{}.jpg", &v3_hash.as_str()[..24]));
        std::fs::write(&v3, b"old").unwrap();
        let meta = StoredMeta {
            mtime: 1,
            mtime_ns: None,
            bytes: 2,
            sha1: Some("a".repeat(40)),
            blake3: Some("b".repeat(64)),
            phash: Some(1),
            width: 10,
            height: 10,
            thumb: v3.to_string_lossy().to_string(),
            captured_at: None,
            metadata_json: "{}".into(),
            exif_state: "done".into(),
            media_kind: crate::model::MediaKind::Image,
        };
        assert_ne!(v3, v4, "v4 key must differ from v3");
        assert!(
            !thumb_cache_current(&meta, &source, &cache, 1, 0, 2),
            "an existing v3 file must never satisfy the v4 cache check"
        );
        std::fs::write(&v4, b"new").unwrap();
        let meta = StoredMeta {
            thumb: v4.to_string_lossy().to_string(),
            ..meta
        };
        assert!(thumb_cache_current(&meta, &source, &cache, 1, 0, 2));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn thumbnails_and_viewer_previews_share_the_srgb_conversion() {
        let dir = temp_dir("color-consistency");
        let cache = dir.join("thumbs");
        let source = dir.join("p3.png");
        let p3 = color::test_support::display_p3_icc();
        let raw = RgbImage::from_pixel(256, 192, Rgb([200, 60, 20]));
        color::test_support::write_png_with_icc(&source, &raw, Some(&p3));
        let bytes = std::fs::metadata(&source).unwrap().len();
        let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
        assert_eq!((width, height), (256, 192));
        let thumb = thumb.unwrap();
        let thumb_pixel = *read_rgb(&thumb).get_pixel(0, 0);
        assert!(
            thumb_pixel[0] > 210 && thumb_pixel[1] < 50,
            "P3 orange must be converted in the thumbnail, got {thumb_pixel:?}"
        );

        let preview_target = color::preview_target(&source, &cache, 1, bytes);
        assert_eq!(
            color::prepare_preview(&source, &preview_target).unwrap(),
            color::PreviewOutcome::Converted
        );
        let preview_pixel = *read_rgb(&preview_target).get_pixel(0, 0);
        for channel in 0..3 {
            assert!(
                thumb_pixel[channel].abs_diff(preview_pixel[channel]) <= 8,
                "thumbnail {thumb_pixel:?} and viewer preview {preview_pixel:?} must match"
            );
        }

        // Untagged images keep the historical bytes for both paths.
        let plain = dir.join("plain.png");
        color::test_support::write_png_with_icc(&plain, &raw, None);
        let plain_bytes = std::fs::metadata(&plain).unwrap().len();
        let (plain_thumb, _, _) = ensure_thumb(&plain, &cache, 1, plain_bytes, 1).unwrap();
        let plain_pixel = *read_rgb(&plain_thumb.unwrap()).get_pixel(0, 0);
        for channel in 0..3 {
            assert!(
                plain_pixel[channel].abs_diff(raw.get_pixel(0, 0)[channel]) <= 3,
                "untagged thumbnail must not change: {plain_pixel:?}"
            );
        }
        assert_eq!(
            color::prepare_preview(&plain, &cache.join("plain-preview.png")).unwrap(),
            color::PreviewOutcome::Unchanged
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn exif_only_adobe_rgb_hint_converts_thumbnails() {
        let dir = temp_dir("color-exif-adobe");
        let cache = dir.join("thumbs");
        let source = dir.join("adobe.png");
        let raw = RgbImage::from_pixel(64, 48, Rgb([200, 60, 20]));
        color::test_support::write_png_with_icc(&source, &raw, None);
        let bytes = std::fs::metadata(&source).unwrap().len();
        let (thumb, _, _) = ensure_thumb_with_hint(
            &source,
            &cache,
            1,
            bytes,
            1,
            color::ExifColorSpace::AdobeRgb,
        )
        .unwrap();
        let pixel = *read_rgb(&thumb.unwrap()).get_pixel(0, 0);
        assert!(
            pixel[0].abs_diff(200) > 5 || pixel[1].abs_diff(60) > 5,
            "EXIF-only Adobe RGB must be converted, got {pixel:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn undo_state(tag: &str, names: &[&str]) -> (PathBuf, PathBuf, Arc<AppState>) {
        let (base, lib, state) = test_state(tag);
        for (index, name) in names.iter().enumerate() {
            write_test_image(&lib.join(name), [index as u8 + 1, 2, 3]);
        }
        state.scan_blocking(true).unwrap();
        (base, lib, state)
    }

    fn db_asset(state: &Arc<AppState>, path: &Path) -> Asset {
        Db::open(&state.db_path())
            .unwrap()
            .load_asset(path)
            .unwrap()
    }

    fn memory_asset(state: &Arc<AppState>, path: &Path) -> Asset {
        let shared = state.shared.lock().unwrap();
        let assets = shared.assets.read().unwrap();
        assets
            .iter()
            .find(|asset| asset.path == path)
            .cloned()
            .unwrap()
    }

    fn set_auto_tags(state: &Arc<AppState>, path: &Path, tags: &[TagHit]) {
        let db = Db::open(&state.db_path()).unwrap();
        let mut asset = db.load_asset(path).unwrap();
        asset.tagged = true;
        asset.tags = tags.to_vec();
        if asset.group.is_empty() {
            asset.group = "测试".into();
        }
        if asset.rating.is_empty() {
            asset.rating = "S".into();
        }
        db.update_tags(&asset).unwrap();
        state
            .reload_after_tag_change(StatusMessage::plain("测试初始化"))
            .unwrap();
    }

    fn favorite_count(state: &Arc<AppState>) -> usize {
        state.shared.lock().unwrap().counts.view().favorites
    }

    #[test]
    fn undo_favorite_batch_restores_mixed_before_values_and_counts() {
        let (base, lib, state) = undo_state("undo-favorite", &["a.png", "b.png"]);
        let a = lib.join("a.png");
        let b = lib.join("b.png");
        Db::open(&state.db_path())
            .unwrap()
            .set_favorite(std::slice::from_ref(&a), true)
            .unwrap();
        state
            .reload_after_tag_change(StatusMessage::plain("测试初始化"))
            .unwrap();
        assert_eq!(favorite_count(&state), 1);
        let revision = state.shared.lock().unwrap().revision;

        assert_eq!(
            state.set_favorite(&[a.clone(), b.clone()], false).unwrap(),
            2
        );
        assert_eq!(state.undo_depth(), 1);
        assert_eq!(state.peek_undo_label().as_deref(), Some("取消收藏"));
        assert!(!db_asset(&state, &a).favorite);
        assert!(!db_asset(&state, &b).favorite);
        assert_eq!(favorite_count(&state), 0);

        let outcome = state.undo_last().unwrap();
        assert_eq!(outcome.label, "取消收藏");
        assert_eq!(outcome.affected, 1, "只有 a 实际变化");
        assert!(db_asset(&state, &a).favorite);
        assert!(!db_asset(&state, &b).favorite);
        assert!(memory_asset(&state, &a).favorite);
        assert!(!memory_asset(&state, &b).favorite);
        assert_eq!(favorite_count(&state), 1);
        assert!(state.shared.lock().unwrap().revision > revision);
        assert!(!state.can_undo());
        assert_eq!(state.undo_depth(), 0);
        cleanup_dir(&base);
    }

    #[test]
    fn undo_star_batch_restores_mixed_before_values() {
        let (base, lib, state) = undo_state("undo-star", &["a.png", "b.png"]);
        let a = lib.join("a.png");
        let b = lib.join("b.png");
        {
            let db = Db::open(&state.db_path()).unwrap();
            db.set_star(std::slice::from_ref(&a), 2).unwrap();
            db.set_star(std::slice::from_ref(&b), 5).unwrap();
        }
        state
            .reload_after_tag_change(StatusMessage::plain("测试初始化"))
            .unwrap();

        assert_eq!(state.set_star(&[a.clone(), b.clone()], 4).unwrap(), 2);
        assert_eq!(state.undo_depth(), 1);
        assert_eq!(state.peek_undo_label().as_deref(), Some("设置 4 星"));
        assert_eq!(db_asset(&state, &a).star, 4);
        assert_eq!(db_asset(&state, &b).star, 4);

        let outcome = state.undo_last().unwrap();
        assert_eq!(outcome.label, "设置 4 星");
        assert_eq!(outcome.affected, 2);
        assert_eq!(db_asset(&state, &a).star, 2);
        assert_eq!(db_asset(&state, &b).star, 5);
        assert_eq!(memory_asset(&state, &a).star, 2);
        assert_eq!(memory_asset(&state, &b).star, 5);
        assert_eq!(state.undo_depth(), 0);
        cleanup_dir(&base);
    }

    #[test]
    fn undo_manual_tag_add_never_removes_same_name_auto_tag() {
        let (base, lib, state) = undo_state("undo-add-tag", &["a.png", "b.png"]);
        let a = lib.join("a.png");
        let b = lib.join("b.png");

        assert_eq!(state.add_tags(std::slice::from_ref(&b), "moon").unwrap(), 1);
        assert_eq!(
            state.add_tags(std::slice::from_ref(&a), "sunset").unwrap(),
            1
        );
        assert_eq!(state.undo_depth(), 2);
        assert_eq!(state.peek_undo_label().as_deref(), Some("添加标签 #sunset"));

        // 手工添加后，同一张图又有同名自动标签；撤销只能删 manual 行。
        set_auto_tags(
            &state,
            &a,
            &[TagHit {
                tag: "sunset".into(),
                category: "general".into(),
                score: 0.91,
                vocab_index: Some(3),
            }],
        );
        let outcome = state.undo_last().unwrap();
        assert_eq!(outcome.affected, 1);
        let asset = db_asset(&state, &a);
        assert!(asset.manual_tags.is_empty());
        let auto = asset
            .tags
            .iter()
            .find(|tag| tag.tag == "sunset")
            .expect("同名自动标签必须保留");
        assert_eq!(auto.category, "general");
        assert!((auto.score - 0.91).abs() < 1e-6);
        assert_eq!(auto.vocab_index, Some(3));
        assert!(state.search_paths("sunset").unwrap().contains(&a));
        let summary = state
            .list_tags()
            .unwrap()
            .into_iter()
            .find(|tag| tag.name == "sunset")
            .unwrap();
        assert_eq!((summary.count, summary.manual_count), (1, 0));

        assert_eq!(state.undo_last().unwrap().affected, 1);
        assert!(db_asset(&state, &b).manual_tags.is_empty());
        assert!(!state.search_paths("moon").unwrap().contains(&b));
        assert_eq!(state.undo_depth(), 0);
        cleanup_dir(&base);
    }

    #[test]
    fn undo_tag_removal_restores_auto_and_manual_rows_exactly() {
        let (base, lib, state) = undo_state("undo-remove-tag", &["a.png"]);
        let a = lib.join("a.png");
        set_auto_tags(
            &state,
            &a,
            &[
                TagHit {
                    tag: "long_hair".into(),
                    category: "general".into(),
                    score: 0.87,
                    vocab_index: Some(9),
                },
                TagHit {
                    tag: "dual".into(),
                    category: "general".into(),
                    score: 0.66,
                    vocab_index: None,
                },
            ],
        );
        {
            let db = Db::open(&state.db_path()).unwrap();
            db.add_manual_tags(std::slice::from_ref(&a), "dual", "manual")
                .unwrap();
            db.add_manual_tags(std::slice::from_ref(&a), "solo_manual", "manual")
                .unwrap();
        }
        state
            .reload_after_tag_change(StatusMessage::plain("测试初始化"))
            .unwrap();

        // 自动标签单独移除：category/score/vocab_index 精确恢复。
        assert_eq!(
            state
                .remove_tags(std::slice::from_ref(&a), "long_hair")
                .unwrap(),
            1
        );
        assert_eq!(
            state.peek_undo_label().as_deref(),
            Some("移除标签 #long_hair")
        );
        assert!(!state.search_paths("long_hair").unwrap().contains(&a));
        assert_eq!(state.undo_last().unwrap().affected, 1);
        let restored = db_asset(&state, &a)
            .tags
            .into_iter()
            .find(|tag| tag.tag == "long_hair")
            .expect("long_hair 必须恢复");
        assert_eq!(restored.category, "general");
        assert!((restored.score - 0.87).abs() < 1e-6);
        assert_eq!(restored.vocab_index, Some(9));
        assert!(state.search_paths("long_hair").unwrap().contains(&a));
        let summary = state
            .list_tags()
            .unwrap()
            .into_iter()
            .find(|tag| tag.name == "long_hair")
            .unwrap();
        assert_eq!(summary.count, 1);

        // auto + manual 同名：两条 asset_tags 行都要按原 origin 恢复。
        assert_eq!(
            state.remove_tags(std::slice::from_ref(&a), "dual").unwrap(),
            1
        );
        assert!(
            !db_asset(&state, &a)
                .manual_tags
                .iter()
                .any(|tag| tag.tag == "dual")
        );
        assert!(
            !db_asset(&state, &a)
                .tags
                .iter()
                .any(|tag| tag.tag == "dual")
        );
        assert_eq!(state.undo_last().unwrap().affected, 1);
        let asset = db_asset(&state, &a);
        let auto = asset
            .tags
            .iter()
            .find(|tag| tag.tag == "dual")
            .expect("auto dual 必须恢复");
        assert!((auto.score - 0.66).abs() < 1e-6);
        let manual = asset
            .manual_tags
            .iter()
            .find(|tag| tag.tag == "dual")
            .expect("manual dual 必须恢复");
        assert!((manual.score - 1.0).abs() < 1e-6);
        let conn = rusqlite::Connection::open(state.db_path()).unwrap();
        let origins = conn
            .prepare(
                "SELECT at.origin, at.confidence FROM asset_tags at
                 JOIN assets a ON a.id = at.asset_id
                 JOIN tags t ON t.id = at.tag_id
                 WHERE a.path = ?1 AND t.name = 'dual'
                 ORDER BY at.origin",
            )
            .unwrap()
            .query_map([a.to_string_lossy().to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(origins.len(), 2);
        assert_eq!(origins[0].0, "auto");
        assert!((origins[0].1 - 0.66).abs() < 1e-6);
        assert_eq!(origins[1].0, "manual");
        assert!((origins[1].1 - 1.0).abs() < 1e-6);
        assert!(state.search_paths("dual").unwrap().contains(&a));

        // 仅 manual 的标签移除后也能恢复，且类别保持 manual。
        assert_eq!(
            state
                .remove_tags(std::slice::from_ref(&a), "solo_manual")
                .unwrap(),
            1
        );
        assert!(!state.search_paths("solo_manual").unwrap().contains(&a));
        assert_eq!(state.undo_last().unwrap().affected, 1);
        let manual = db_asset(&state, &a)
            .manual_tags
            .into_iter()
            .find(|tag| tag.tag == "solo_manual")
            .expect("solo_manual 必须恢复");
        assert_eq!(manual.category, "manual");
        assert!((manual.score - 1.0).abs() < 1e-6);
        assert!(state.search_paths("solo_manual").unwrap().contains(&a));
        assert_eq!(state.undo_depth(), 0);
        cleanup_dir(&base);
    }

    #[test]
    fn batch_mutations_each_record_one_undo_entry_and_unwind_lifo() {
        let (base, lib, state) = undo_state("undo-batch", &["a.png", "b.png"]);
        let a = lib.join("a.png");
        let b = lib.join("b.png");
        let paths = [a.clone(), b.clone()];

        assert_eq!(state.set_favorite(&paths, true).unwrap(), 2);
        assert_eq!(state.undo_depth(), 1);
        assert_eq!(state.set_star(&paths, 3).unwrap(), 2);
        assert_eq!(state.undo_depth(), 2);
        assert_eq!(state.add_tags(&paths, "batch").unwrap(), 2);
        assert_eq!(state.undo_depth(), 3);
        assert_eq!(state.remove_tags(&paths, "batch").unwrap(), 2);
        assert_eq!(state.undo_depth(), 4);

        assert_eq!(state.undo_last().unwrap().affected, 2);
        assert!(
            db_asset(&state, &a)
                .manual_tags
                .iter()
                .any(|tag| tag.tag == "batch")
        );
        assert_eq!(state.undo_depth(), 3);
        assert_eq!(state.undo_last().unwrap().affected, 2);
        assert!(db_asset(&state, &a).manual_tags.is_empty());
        assert_eq!(state.undo_depth(), 2);
        assert_eq!(state.undo_last().unwrap().affected, 2);
        assert_eq!(db_asset(&state, &a).star, 0);
        assert_eq!(db_asset(&state, &b).star, 0);
        assert_eq!(state.undo_depth(), 1);
        assert_eq!(state.undo_last().unwrap().affected, 2);
        assert!(!db_asset(&state, &a).favorite);
        assert!(!db_asset(&state, &b).favorite);
        assert_eq!(state.undo_depth(), 0);
        cleanup_dir(&base);
    }

    #[test]
    fn failed_or_noop_mutations_do_not_record_and_empty_undo_errors() {
        let (base, lib, state) = undo_state("undo-errors", &["a.png"]);
        let a = lib.join("a.png");
        let missing = lib.join("missing.png");

        let error = state.undo_last().unwrap_err();
        assert!(error.to_string().contains("没有可撤销的操作"));

        assert_eq!(
            state
                .set_favorite(std::slice::from_ref(&missing), true)
                .unwrap(),
            0
        );
        assert_eq!(
            state.set_star(std::slice::from_ref(&missing), 2).unwrap(),
            0
        );
        assert_eq!(
            state
                .add_tags(std::slice::from_ref(&a), "  ")
                .unwrap_err()
                .to_string(),
            "标签名不能为空"
        );
        assert_eq!(
            state.remove_tags(std::slice::from_ref(&a), "nope").unwrap(),
            0
        );
        assert_eq!(state.undo_depth(), 0);

        // 已是目标值 / 重复添加：返回行数但不算一次可撤销变化。
        assert_eq!(
            state.set_favorite(std::slice::from_ref(&a), false).unwrap(),
            1
        );
        assert_eq!(state.set_star(std::slice::from_ref(&a), 0).unwrap(), 1);
        assert_eq!(state.undo_depth(), 0);

        assert_eq!(state.add_tags(std::slice::from_ref(&a), "once").unwrap(), 1);
        assert_eq!(state.add_tags(std::slice::from_ref(&a), "once").unwrap(), 0);
        assert_eq!(state.undo_depth(), 1);
        assert_eq!(state.undo_last().unwrap().affected, 1);
        assert_eq!(state.undo_depth(), 0);
        cleanup_dir(&base);
    }

    #[test]
    fn tag_mutations_resolve_aliases_before_memory_updates() {
        let (base, lib, state) = undo_state("tag-alias", &["a.png"]);
        let a = lib.join("a.png");
        let hit = TagHit {
            tag: "cat".into(),
            category: "animal".into(),
            score: 0.9,
            vocab_index: Some(3),
        };
        set_auto_tags(&state, &a, &[hit]);
        Db::open(&state.db_path())
            .unwrap()
            .rename_tag("cat", "feline")
            .unwrap();
        state
            .reload_after_tag_change(StatusMessage::plain("测试初始化"))
            .unwrap();
        assert!(
            memory_asset(&state, &a)
                .all_tags()
                .any(|tag| tag.tag == "feline")
        );

        // 规范标签已存在时，用旧别名添加不应产生重复的 manual 行。
        assert_eq!(state.add_tags(std::slice::from_ref(&a), "cat").unwrap(), 0);
        assert_eq!(state.undo_depth(), 0);
        let snapshots = Db::open(&state.db_path())
            .unwrap()
            .tag_snapshots(std::slice::from_ref(&a), "feline")
            .unwrap();
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].origin, TagOrigin::Auto);

        // 用旧别名移除时，内存也必须同步移除规范名。
        assert_eq!(
            state.remove_tags(std::slice::from_ref(&a), "cat").unwrap(),
            1
        );
        assert!(
            memory_asset(&state, &a)
                .all_tags()
                .all(|tag| tag.tag != "feline")
        );
        assert_eq!(state.undo_last().unwrap().affected, 1);
        assert!(
            db_asset(&state, &a)
                .all_tags()
                .any(|tag| tag.tag == "feline")
        );
        cleanup_dir(&base);
    }

    #[test]
    fn ingest_admin_token_reads_portable_file_across_credential_backends() {
        let dir = temp_dir("ingest-token");
        let state =
            AppState::open_for_test_with_credentials(dir.clone(), None, Credentials::in_memory());
        state
            .set_ingest_admin_token("  portable-admin-token  ")
            .unwrap();
        assert_eq!(
            state.ingest_admin_token().unwrap().as_deref(),
            Some("portable-admin-token")
        );
        assert!(dir.join(".kanalib").join("ingest-admin.token").is_file());

        // 另一个 Windows 账户看不到前一个账户的 Credential Manager，
        // 但共享便携数据目录，仍应读到同一份 token。
        let other =
            AppState::open_for_test_with_credentials(dir.clone(), None, Credentials::in_memory());
        assert_eq!(
            other.ingest_admin_token().unwrap().as_deref(),
            Some("portable-admin-token")
        );

        other.clear_ingest_admin_token().unwrap();
        assert!(other.ingest_admin_token().unwrap().is_none());
        cleanup_dir(&dir);
    }
}
