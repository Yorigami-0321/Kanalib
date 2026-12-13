use serde::{Deserialize, Serialize};

/// One tag hit shown on a wall tile or in the inspector.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagItemDto {
    pub name: String,
    pub category: String,
    pub score: f32,
    pub manual: bool,
}

/// A wall item flattened for Flutter; paths are UTF-8 strings on purpose.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WallItemDto {
    pub id: String,
    pub path: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub group: String,
    pub rating: String,
    pub star: u8,
    pub favorite: bool,
    pub bytes: u64,
    pub mtime: u64,
    pub captured_at: Option<u64>,
    pub thumb_256: Option<String>,
    pub thumb_512: Option<String>,
    pub tags: Vec<TagItemDto>,
    pub metadata_json: String,
    pub phash: Option<String>,
    pub library_root: String,
}

/// Sidebar tag facet with a representative cover image.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagFacetDto {
    pub name: String,
    pub category: String,
    pub count: u32,
    pub cover_path: Option<String>,
    pub cover_thumb: Option<String>,
}

/// Rating or group bucket facet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BucketFacetDto {
    pub key: String,
    pub label: String,
    pub count: u32,
    pub cover_thumb: Option<String>,
}

/// Library-wide counters and undo affordance used by the Flutter shell.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LibrarySummaryDto {
    pub total_items: u32,
    pub favorite_count: u32,
    pub roots: Vec<String>,
    pub rating_counts: Vec<BucketFacetDto>,
    pub group_facets: Vec<BucketFacetDto>,
    pub tag_facets: Vec<TagFacetDto>,
    pub can_undo: bool,
    pub undo_label: Option<String>,
    pub scanning: bool,
    pub status_text: String,
    pub revision: u64,
}

/// Wall query parameters; every field is directly representable in Dart.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WallQueryDto {
    pub q: Option<String>,
    pub tag: Option<String>,
    pub group: Option<String>,
    pub rating: Option<String>,
    pub favorite_only: bool,
    pub sort: String,
    pub ascending: bool,
    pub seed: i64,
    pub offset: u32,
    pub limit: u32,
    /// `all` / `untagged` / `failed` / `damaged`；空值与 `all` 等价。
    #[serde(default)]
    pub filter_kind: Option<String>,
    /// 只显示该本地来源根目录下的资产。
    #[serde(default)]
    pub source_root: Option<String>,
    /// 只显示该手动相册中的资产。
    #[serde(default)]
    pub collection_id: Option<i64>,
}

/// One page of wall items plus enough metadata for infinite scrolling.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WallPageDto {
    pub items: Vec<WallItemDto>,
    pub total: u32,
    pub has_more: bool,
    pub revision: u64,
}

/// 手动相册；`count` 为该相册当前资产数，封面取按路径排序后的第一张。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CollectionDto {
    pub id: i64,
    pub name: String,
    pub count: u64,
    pub cover_path: Option<String>,
    pub cover_thumb_256: Option<String>,
    pub cover_thumb_512: Option<String>,
}

/// Scan progress snapshot; also bumped by watcher-driven library changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScanStatusDto {
    pub scanning: bool,
    pub phase: String,
    pub discovered: u64,
    pub processed: u64,
    pub total: u64,
    pub status_text: String,
    pub revision: u64,
}

/// Result of a mutating library action.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ActionResultDto {
    pub affected: u32,
    pub can_undo: bool,
    pub undo_label: Option<String>,
    pub message: String,
    pub revision: u64,
}

/// 轻量状态栏快照；直接从 `Shared` 计数与扫描进度读取，不克隆资产列表。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StatusBarSnapshotDto {
    pub total: u32,
    pub tagged: u32,
    pub untagged: u32,
    pub failed: u32,
    pub damaged: u32,
    pub scanning: bool,
    pub phase: String,
    pub discovered: u64,
    pub processed: u64,
    pub scan_total: u64,
    pub status_text: String,
    pub undo_depth: u32,
    pub undo_label: Option<String>,
    pub last_error: Option<String>,
    pub pending_restore_hint: Option<String>,
    pub revision: u64,
}

/// 智能集合保存的视图状态。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedSearchViewDto {
    pub sort_key: String,
    pub sort_ascending: bool,
    pub view_mode: String,
    pub pane_mode: String,
    pub show_sidebar: bool,
    pub show_extensions: bool,
}

/// 智能集合；`filter_kind` + `filter_value` 是 `Filter` 的可移植展开形式。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedSearchDto {
    pub id: i64,
    pub name: String,
    pub filter_kind: String,
    pub filter_value: Option<String>,
    pub query: String,
    pub view: SavedSearchViewDto,
    pub pinned: bool,
    pub position: i64,
    pub updated_at: i64,
}

/// 来源信息；绝不包含 API key 或密码，只暴露是否已保存凭据。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SourceInfoDto {
    pub id: Option<i64>,
    pub kind: String,
    pub name: String,
    /// 用户设置的来源显示别名；未设置时为 None。
    pub alias: Option<String>,
    /// 本地来源为绝对根目录；远端来源为 base URL。
    pub locator: String,
    pub read_only: bool,
    pub has_api_key: bool,
    pub last_sync_at: Option<u64>,
    pub sync_cursor: Option<String>,
}

/// 来源连接测试结果；错误消息已由 core 脱敏。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SourceStatusDto {
    pub kind: String,
    pub locator: String,
    pub online: bool,
    pub asset_count: u32,
    pub last_sync_at: Option<u64>,
    pub last_error: Option<String>,
}

/// 一次远端同步的计数报告；不包含凭据。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SourceSyncReportDto {
    pub source_id: i64,
    pub discovered: u32,
    pub imported: u32,
    pub updated: u32,
    pub skipped: u32,
    pub failed: u32,
    pub thumbnails_downloaded: u32,
    pub thumbnails_reused: u32,
    pub cursor: Option<String>,
    pub last_sync_at: Option<u64>,
    pub cancelled: bool,
    pub warnings: Vec<String>,
}

/// 来源扫描排除规则。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScanFilterDto {
    pub exclude_globs: Vec<String>,
    pub include_hidden: bool,
    pub min_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
}

impl Default for ScanFilterDto {
    fn default() -> Self {
        Self {
            exclude_globs: Vec::new(),
            include_hidden: true,
            min_bytes: None,
            max_bytes: None,
        }
    }
}

/// 规则预览：会被排除的图片计数与样例。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScanFilterPreviewDto {
    pub matched: u32,
    pub excluded: u32,
    pub sample_excluded: Vec<String>,
}

/// 保存规则并处理已入库命中资产的结果。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScanFilterApplyDto {
    pub root: String,
    pub indexed: u32,
    pub kept: u32,
    pub excluded: u32,
    pub removed: u32,
    pub sample_excluded: Vec<String>,
}

/// 某个来源的忽略 glob 列表。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IgnoreGlobDto {
    pub root: String,
    pub patterns: Vec<String>,
}

/// 持久忽略列表（路径 / 内容哈希 / 来源 glob）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IgnoreRulesDto {
    pub paths: Vec<String>,
    pub sha1: Vec<String>,
    pub globs: Vec<IgnoreGlobDto>,
}

/// 一条保护路径或 glob。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProtectedPathDto {
    pub path: String,
    pub is_glob: bool,
    pub exists: bool,
}

/// 保护项命中预览。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProtectedPreviewDto {
    pub matched: u32,
    pub total: u32,
}

/// 缩略图缓存统计。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CacheStatsDto {
    pub files: u32,
    pub bytes: u64,
    pub orphan_files: u32,
    pub orphan_bytes: u64,
}

/// 清理孤儿缩略图的结果。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CacheCleanupDto {
    pub removed: u32,
    pub bytes: u64,
}

/// 自动备份计划。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BackupPlanDto {
    pub enabled: bool,
    /// `daily` 或 `weekly`。
    pub frequency: String,
    pub keep_files: u32,
    pub keep_days: Option<u32>,
}

impl Default for BackupPlanDto {
    fn default() -> Self {
        Self {
            enabled: false,
            frequency: "daily".to_string(),
            keep_files: 7,
            keep_days: None,
        }
    }
}

/// 已暂存、等待重启应用的恢复请求。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PendingRestoreDto {
    pub candidate: String,
    pub safety_backup: Option<String>,
    pub staged: String,
    pub created_at: Option<u64>,
    pub user_version: i64,
}

/// 备份运行时状态。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BackupStatusDto {
    pub plan: BackupPlanDto,
    pub running: bool,
    pub last_at: Option<u64>,
    pub last_path: Option<String>,
    pub last_error: Option<String>,
    pub skipped_reason: Option<String>,
    pub skipped_at: Option<u64>,
    pub next_due: Option<u64>,
    pub pending_restore: Option<PendingRestoreDto>,
}

/// 备份库中的表行数。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BackupTableCountDto {
    pub table: String,
    pub rows: i64,
}

/// 一次立即备份的结果。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BackupReportDto {
    pub source: String,
    pub destination: String,
    pub bytes: u64,
    pub elapsed_ms: u64,
    pub tables: Vec<BackupTableCountDto>,
    pub integrity_ok: bool,
    pub warnings: Vec<String>,
}

/// 恢复准备结果；`requires_restart` 为 true 时重启后生效。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RestoreReportDto {
    pub candidate: String,
    pub safety_backup: Option<String>,
    pub staged: String,
    pub tables: Vec<BackupTableCountDto>,
    pub user_version: i64,
    pub warnings: Vec<String>,
    pub requires_restart: bool,
}

/// 应用数据目录与关键文件路径。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DataPathsDto {
    pub data_dir: String,
    pub db_path: String,
    pub thumb_cache_dir: String,
    pub log_path: String,
    pub backup_dir: String,
}

/// 去重视图摘要；`reclaimable_bytes` 只统计未审组，与界面批量操作口径一致。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DedupSummaryDto {
    /// `exact` 或 `similar`。
    pub kind: String,
    pub group_count: u64,
    pub item_count: u64,
    pub pending_count: u64,
    pub ignored_count: u64,
    pub done_count: u64,
    /// 未审组中保留项等于推荐项的组数；核心总是给出 keeper，因此预选后等于未审组数。
    pub preselected_count: u64,
    pub reclaimable_bytes: u64,
    pub similar_threshold: u32,
    pub similar_scanning: bool,
    /// 相似扫描进行中的状态文本；未扫描或扫描结束后为空。
    pub similar_progress_text: String,
}

/// 去重组内的一张资产。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DedupItemDto {
    pub item: WallItemDto,
    pub is_keeper: bool,
    /// 用户保护项或只读来源命中；此类副本永远不能被移入回收站。
    pub is_protected: bool,
    /// 与保留项的 64 位 pHash 汉明距离；精确组恒为 0。
    pub distance: u32,
}

/// 一个精确重复组或相似组。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DedupGroupDto {
    pub group_key: String,
    pub kind: String,
    /// `pending` / `ignored` / `related` / `done`。
    pub status: String,
    pub keeper_path: Option<String>,
    pub reclaimable_bytes: u64,
    pub items: Vec<DedupItemDto>,
}

/// 候选相似阈值的预估结果；字段与核心预览语义一致，额外给出可释放字节。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SimilarThresholdPreviewDto {
    pub threshold: u32,
    pub group_count: u64,
    pub item_count: u64,
    pub reclaimable_bytes: u64,
}

/// 单张锚点的相似命中。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SimilarMatchDto {
    pub item: WallItemDto,
    pub distance: u32,
}

/// 本机打标服务的探测结果；`status` 来自托管阶段或 `/health` 探测。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalTaggerHealthDto {
    pub running: bool,
    pub status: String,
    pub device: String,
    pub class_count: u32,
    pub detail: String,
}

/// 本地打标队列快照；计数与核心 `TagQueueStatus` 一一对应。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagQueueStatusDto {
    pub paused: bool,
    pub cancelling: bool,
    pub pending: u32,
    pub running: u32,
    pub error: u32,
    pub done: u32,
    pub total: u32,
    pub completed: u32,
    pub failed: u32,
    pub elapsed_secs: f64,
    pub throughput_per_sec: f32,
    pub eta_secs: Option<u64>,
    pub last_error: Option<String>,
    pub last_error_path: Option<String>,
    pub device: Option<String>,
    pub gpu_available: Option<bool>,
    pub message: Option<String>,
}

/// 一条打标失败任务；用于设置页与诊断面板。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagJobErrorDto {
    pub job_id: i64,
    pub path: String,
    pub attempts: u32,
    pub last_error: Option<String>,
    pub priority: i64,
}

/// `categories` 中的 `name` 是类别名；`overrides` 中的 `name` 是标签名。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagThresholdOverrideDto {
    pub name: String,
    pub threshold: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagThresholdsDto {
    pub categories: Vec<TagThresholdOverrideDto>,
    pub overrides: Vec<TagThresholdOverrideDto>,
}

/// 单条低置信度候选；`state` 为 `pending` / `accepted` / `ignored`。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagCandidateDto {
    pub tag: String,
    pub category: String,
    pub score: f32,
    pub threshold: f32,
    pub state: String,
}

/// 按资产分组的待审候选。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagReviewAssetDto {
    pub path: String,
    pub title: String,
    pub candidates: Vec<TagCandidateDto>,
}

/// box 管理面连接配置；绝不包含 token 明文。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IngestConfigDto {
    pub endpoint: String,
    pub has_token: bool,
}

/// box 私网来源摘要；`targets` 是只读展示文本。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IngestSourceDto {
    pub id: String,
    pub kind: String,
    pub enabled: bool,
    pub active: bool,
    pub items: i64,
    pub bookmark_users: u32,
    pub last_sync_at: Option<i64>,
    pub last_error: Option<String>,
    pub targets: Vec<String>,
}

/// box 端待补标条目。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IngestReviewItemDto {
    pub id: String,
    pub reason: Option<String>,
    pub width: u32,
    pub height: u32,
    pub updated_at: i64,
    pub source: String,
    pub title: String,
    pub author_name: Option<String>,
    pub score: Option<f64>,
    pub tags: Vec<String>,
}

/// box 管理面快照；不含 token。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IngestSnapshotDto {
    pub enabled: bool,
    pub configured: bool,
    pub endpoint: Option<String>,
    pub pending: i64,
    pub pending_items: Vec<IngestReviewItemDto>,
    pub tagger_requests_total: u64,
    pub model_errors_total: u64,
    pub model_error_streak: u64,
    pub tagger_unavailable_reviews: i64,
    pub review_total: i64,
    pub sources: Vec<IngestSourceDto>,
}

/// 完整标签词表；`blocked` 只影响显示，不删除标签数据。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagVocabularyItemDto {
    pub name: String,
    pub category: String,
    pub count: u32,
    pub manual_count: u32,
    pub blocked: bool,
}

/// 导入灯箱的零拷贝状态快照。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportLabStatusDto {
    pub scanning: bool,
    pub phase: String,
    pub discovered: u64,
    pub processed: u64,
    pub total: u64,
    pub throughput: f32,
    pub eta_secs: Option<u64>,
    pub source_name: String,
    pub source_index: u32,
    pub source_total: u32,
    pub status_text: String,
    pub has_summary: bool,
    pub imported: u32,
    pub updated: u32,
    pub skipped: u32,
    pub removed: u32,
    pub failed: u32,
    pub elapsed_secs: f64,
    pub cancelled: bool,
}
