//! Local tagging queue, thresholds, candidate reviews, and box ingest admin.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow, bail};
use kanalib_core::ingest_admin::{self, ReviewItem, SourceSummary, SourceTarget};
use kanalib_core::model::{TagReviewState, TagThresholds};
use kanalib_core::state::AppState;

use super::library::{Runtime, runtime};
use super::types::{
    IngestConfigDto, IngestReviewItemDto, IngestSnapshotDto, IngestSourceDto, TagCandidateDto,
    TagJobErrorDto, TagQueueStatusDto, TagReviewAssetDto, TagThresholdOverrideDto,
    TagThresholdsDto,
};

const INGEST_ENDPOINT_KEY: &str = "ingest.admin_endpoint";

fn touch_library(rt: &Runtime) -> Result<()> {
    rt.invalidate_summary_cache();
    rt.bump_revision();
    let snapshot = super::library::status_snapshot(&rt.state)?;
    rt.observe_revision(
        snapshot.shared_revision,
        snapshot.asset_count,
        snapshot.scanning,
        snapshot.scan_done,
    );
    Ok(())
}

fn path_vec(paths: Vec<String>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter(|path| seen.insert(path.clone()))
        .map(PathBuf::from)
        .collect()
}

fn review_state(value: &str) -> Result<TagReviewState> {
    match value.trim().to_ascii_lowercase().as_str() {
        "accepted" => Ok(TagReviewState::Accepted),
        "ignored" => Ok(TagReviewState::Ignored),
        "pending" => Ok(TagReviewState::Pending),
        other => bail!("无效的候选状态：{other}"),
    }
}

fn threshold_entries(values: impl Iterator<Item = (String, f32)>) -> Vec<TagThresholdOverrideDto> {
    let mut entries = values
        .map(|(name, threshold)| TagThresholdOverrideDto { name, threshold })
        .collect::<Vec<_>>();
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    entries
}

fn thresholds_to_dto(thresholds: TagThresholds) -> TagThresholdsDto {
    TagThresholdsDto {
        categories: threshold_entries(thresholds.categories.into_iter()),
        overrides: threshold_entries(thresholds.overrides.into_iter()),
    }
}

fn queue_status_to_dto(status: kanalib_core::model::TagQueueStatus) -> TagQueueStatusDto {
    let count = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    TagQueueStatusDto {
        paused: status.paused,
        cancelling: status.cancelling,
        pending: count(status.pending),
        running: count(status.running),
        error: count(status.error),
        done: count(status.done),
        total: count(status.total),
        completed: count(status.completed),
        failed: count(status.failed),
        elapsed_secs: status.elapsed_secs,
        throughput_per_sec: status.throughput_per_sec,
        eta_secs: status.eta_secs,
        last_error: status.last_error,
        last_error_path: status
            .last_error_path
            .map(|path| path.to_string_lossy().to_string()),
        device: status.device,
        gpu_available: status.gpu_available,
        message: status.message,
    }
}

pub fn get_tag_queue_status() -> Result<TagQueueStatusDto> {
    let rt = runtime()?;
    Ok(queue_status_to_dto(rt.state.tag_queue_status()))
}

pub fn pause_tag_queue() -> Result<()> {
    let rt = runtime()?;
    rt.state.pause_tag_queue();
    Ok(())
}

pub fn resume_tag_queue() -> Result<()> {
    let rt = runtime()?;
    rt.state.resume_tag_queue()
}

pub fn cancel_tag_queue() -> Result<()> {
    let rt = runtime()?;
    rt.state.cancel_tag_queue();
    Ok(())
}

pub fn retag_paths(paths: Vec<String>) -> Result<u64> {
    let rt = runtime()?;
    let paths = path_vec(paths);
    let summary = rt.state.retag_paths(&paths)?;
    touch_library(&rt)?;
    Ok(u64::try_from(summary.recomputed.saturating_add(summary.queued)).unwrap_or(u64::MAX))
}

pub fn prioritize_tag_jobs(paths: Vec<String>) -> Result<u64> {
    let rt = runtime()?;
    let paths = path_vec(paths);
    let affected = rt.state.prioritize_tag_jobs(&paths, 100)?;
    if affected > 0 {
        touch_library(&rt)?;
    }
    Ok(u64::try_from(affected).unwrap_or(u64::MAX))
}

pub fn get_tag_job_errors(limit: u32) -> Result<Vec<TagJobErrorDto>> {
    let rt = runtime()?;
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    Ok(rt
        .state
        .tag_job_errors(limit)?
        .into_iter()
        .map(|error| TagJobErrorDto {
            job_id: error.job_id,
            path: error.path.to_string_lossy().to_string(),
            attempts: error.attempts,
            last_error: error.last_error,
            priority: error.priority,
        })
        .collect())
}

pub fn get_allow_cpu_tagging() -> Result<bool> {
    let rt = runtime()?;
    Ok(rt.state.allow_cpu_tagging())
}

pub fn set_allow_cpu_tagging(allow: bool) -> Result<()> {
    let rt = runtime()?;
    rt.state.set_allow_cpu_tagging(allow)
}

pub fn get_tag_thresholds() -> Result<TagThresholdsDto> {
    let rt = runtime()?;
    Ok(thresholds_to_dto(rt.state.tag_thresholds()?))
}

pub fn set_category_threshold(category: String, threshold: f32) -> Result<()> {
    let rt = runtime()?;
    rt.state.set_category_threshold(&category, threshold)?;
    touch_library(&rt)
}

pub fn set_tag_threshold(tag: String, threshold: Option<f32>) -> Result<()> {
    let rt = runtime()?;
    rt.state.set_tag_threshold(&tag, threshold)?;
    touch_library(&rt)
}

pub fn recompute_tag_thresholds(paths: Vec<String>) -> Result<u64> {
    let rt = runtime()?;
    let paths = path_vec(paths);
    let summary = rt.state.recompute_tag_thresholds(&paths)?;
    touch_library(&rt)?;
    Ok(u64::try_from(summary.updated).unwrap_or(u64::MAX))
}

pub fn get_pending_tag_reviews(limit: u32) -> Result<Vec<TagReviewAssetDto>> {
    let rt = runtime()?;
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let reviews = rt.state.pending_tag_reviews(limit)?;
    let mut assets: Vec<TagReviewAssetDto> = Vec::new();
    for review in reviews {
        let path = review.path.to_string_lossy().to_string();
        let candidate = TagCandidateDto {
            tag: review.tag,
            category: review.category,
            score: review.score,
            threshold: review.threshold,
            state: review.state.as_str().to_string(),
        };
        match assets.last_mut() {
            Some(asset) if asset.path == path => {
                asset.candidates.push(candidate);
            }
            _ => {
                let title = review
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.clone());
                assets.push(TagReviewAssetDto {
                    path,
                    title,
                    candidates: vec![candidate],
                });
            }
        }
    }
    Ok(assets)
}

pub fn review_tag_candidate(path: String, tag: String, state: String) -> Result<()> {
    let rt = runtime()?;
    let state = review_state(&state)?;
    rt.state
        .review_tag_candidate(Path::new(&path), &tag, state)?;
    touch_library(&rt)
}

pub fn review_asset_candidates(path: String, state: String) -> Result<()> {
    let rt = runtime()?;
    let state = review_state(&state)?;
    rt.state.review_asset_candidates(Path::new(&path), state)?;
    touch_library(&rt)
}

fn ingest_endpoint(state: &AppState) -> String {
    state
        .setting(INGEST_ENDPOINT_KEY)
        .map(|value| ingest_admin::normalize_endpoint(&value))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| ingest_admin::DEFAULT_ENDPOINT.to_string())
}

fn ingest_token(state: &AppState) -> Result<Option<String>> {
    Ok(state
        .ingest_admin_token()?
        .filter(|token| !token.trim().is_empty()))
}

fn review_item_to_dto(item: ReviewItem) -> IngestReviewItemDto {
    IngestReviewItemDto {
        id: item.id,
        reason: item.reason,
        width: item.width,
        height: item.height,
        updated_at: item.updated_at,
        source: item.source,
        title: item.title,
        author_name: item.author_name,
        score: item.score,
        tags: item.tags,
    }
}

fn source_target_text(target: &SourceTarget) -> String {
    let mut parts = vec![target.kind.clone()];
    for value in [
        target.mode.as_ref(),
        target.content.as_ref(),
        target.tag.as_ref(),
        target.order.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        parts.push(value.clone());
    }
    if let Some(user) = &target.user_id {
        parts.push(format!("user {user}"));
    }
    parts.push(format!(
        "pages {} · limit {}",
        target.pages.unwrap_or(1),
        target.limit.unwrap_or(50)
    ));
    parts.join(" · ")
}

fn source_to_dto(source: SourceSummary) -> IngestSourceDto {
    IngestSourceDto {
        id: source.id,
        kind: source.kind,
        enabled: source.enabled,
        active: source.active,
        items: source.items,
        bookmark_users: u32::try_from(source.bookmark_users).unwrap_or(u32::MAX),
        last_sync_at: source.last_sync_at,
        last_error: source.last_error,
        targets: source.targets.iter().map(source_target_text).collect(),
    }
}

pub fn get_ingest_config() -> Result<IngestConfigDto> {
    let rt = runtime()?;
    let endpoint = ingest_endpoint(&rt.state);
    let has_token = ingest_token(&rt.state)?.is_some();
    Ok(IngestConfigDto {
        endpoint,
        has_token,
    })
}

pub fn set_ingest_connection(endpoint: String, token: Option<String>) -> Result<()> {
    let rt = runtime()?;
    let endpoint = ingest_admin::normalize_endpoint(&endpoint);
    if endpoint.is_empty() {
        bail!("box 管理地址不能为空");
    }
    rt.state.set_setting(INGEST_ENDPOINT_KEY, &endpoint)?;
    if let Some(token) = token {
        let token = token.trim();
        if !token.is_empty() {
            rt.state.set_ingest_admin_token(token)?;
        }
    }
    Ok(())
}

pub fn clear_ingest_token() -> Result<()> {
    let rt = runtime()?;
    rt.state.clear_ingest_admin_token()
}

pub fn fetch_ingest_snapshot() -> Result<IngestSnapshotDto> {
    // 只复制 AppState Arc 与配置，绝不把外层 RUNTIME 锁带进阻塞 HTTP 调用。
    let state = Arc::clone(&runtime()?.state);
    let endpoint = ingest_endpoint(&state);
    let token = ingest_token(&state)?.ok_or_else(|| anyhow!("未配置 box 管理 token"))?;
    let snapshot = ingest_admin::fetch_snapshot(&endpoint, &token)?;
    let tagging = snapshot.tagging;
    Ok(IngestSnapshotDto {
        enabled: tagging.enabled,
        configured: tagging.configured,
        endpoint: tagging.endpoint,
        pending: tagging.pending,
        pending_items: tagging
            .pending_items
            .into_iter()
            .map(review_item_to_dto)
            .collect(),
        tagger_requests_total: tagging.tagger_requests_total,
        model_errors_total: tagging.model_errors_total,
        model_error_streak: tagging.model_error_streak,
        tagger_unavailable_reviews: tagging.tagger_unavailable_reviews,
        review_total: snapshot.review_total,
        sources: snapshot.sources.into_iter().map(source_to_dto).collect(),
    })
}

pub fn fetch_ingest_reviews() -> Result<Vec<IngestReviewItemDto>> {
    let state = Arc::clone(&runtime()?.state);
    let endpoint = ingest_endpoint(&state);
    let token = ingest_token(&state)?.ok_or_else(|| anyhow!("未配置 box 管理 token"))?;
    Ok(ingest_admin::fetch_reviews(&endpoint, &token)?
        .into_iter()
        .map(review_item_to_dto)
        .collect())
}

pub fn set_ingest_queue(enabled: bool) -> Result<()> {
    let state = Arc::clone(&runtime()?.state);
    let endpoint = ingest_endpoint(&state);
    let token = ingest_token(&state)?.ok_or_else(|| anyhow!("未配置 box 管理 token"))?;
    ingest_admin::set_queue(&endpoint, &token, enabled)?;
    Ok(())
}

pub fn requeue_ingest_reviews(ids: Vec<String>) -> Result<u64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let state = Arc::clone(&runtime()?.state);
    let endpoint = ingest_endpoint(&state);
    let token = ingest_token(&state)?.ok_or_else(|| anyhow!("未配置 box 管理 token"))?;
    let ids = Arc::new(ids);
    let next = Arc::new(AtomicUsize::new(0));
    let succeeded = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicUsize::new(0));
    let last_error = Arc::new(Mutex::new(String::new()));
    let workers = ids.len().clamp(1, 4);
    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let ids = Arc::clone(&ids);
        let next = Arc::clone(&next);
        let succeeded = Arc::clone(&succeeded);
        let failed = Arc::clone(&failed);
        let last_error = Arc::clone(&last_error);
        let endpoint = endpoint.clone();
        let token = token.clone();
        handles.push(std::thread::spawn(move || {
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(id) = ids.get(index) else {
                    break;
                };
                match ingest_admin::recheck_item(&endpoint, &token, id) {
                    Ok(()) => {
                        succeeded.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(error) => {
                        failed.fetch_add(1, Ordering::Relaxed);
                        if let Ok(mut message) = last_error.lock() {
                            *message = format!("{error:#}");
                        }
                    }
                }
            }
        }));
    }
    for handle in handles {
        let _ = handle.join();
    }
    let succeeded = succeeded.load(Ordering::Relaxed);
    let failed = failed.load(Ordering::Relaxed);
    if succeeded == 0 && failed > 0 {
        let message = last_error
            .lock()
            .map(|message| message.clone())
            .unwrap_or_default();
        bail!("重新入队全部失败：{message}");
    }
    Ok(u64::try_from(succeeded).unwrap_or(u64::MAX))
}
