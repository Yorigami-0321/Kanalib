//! 精确/相似去重、相似查询与批量详情 FFI。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, bail};
use kanalib_core::dedup::{
    DuplicateGroup, GroupKind, ProtectedMatcher, ReviewState, clamp_similar_threshold,
    compute_similar_groups_matched,
};
use kanalib_core::model::Asset;

use super::library::{Runtime, action_result, asset_to_dto, runtime};
use super::types::{
    DedupGroupDto, DedupItemDto, DedupSummaryDto, SimilarMatchDto, SimilarThresholdPreviewDto,
    WallItemDto,
};

struct DedupSnapshot {
    groups: Arc<Vec<DuplicateGroup>>,
    protected: ProtectedMatcher,
    similar_threshold: u8,
    similar_scanning: bool,
    similar_scanned: bool,
    status_text: String,
}

fn parse_kind(kind: &str) -> Result<GroupKind> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "exact" => Ok(GroupKind::Exact),
        "similar" => Ok(GroupKind::Similar),
        other => bail!("未知的去重类型：{other}"),
    }
}

fn kind_label(kind: GroupKind) -> &'static str {
    match kind {
        GroupKind::Exact => "exact",
        GroupKind::Similar => "similar",
    }
}

#[derive(Clone, Copy)]
enum StatusFilter {
    All,
    Pending,
    Ignored,
    Related,
    Done,
}

impl StatusFilter {
    fn parse(filter: &str) -> Result<Self> {
        match filter.trim().to_ascii_lowercase().as_str() {
            "" | "all" => Ok(Self::All),
            "pending" => Ok(Self::Pending),
            "ignored" => Ok(Self::Ignored),
            "related" => Ok(Self::Related),
            "done" => Ok(Self::Done),
            other => bail!("未知的去重状态筛选：{other}"),
        }
    }

    fn matches(self, state: ReviewState) -> bool {
        match self {
            Self::All => true,
            Self::Pending => state == ReviewState::Pending,
            Self::Ignored => state == ReviewState::Ignored,
            Self::Related => state == ReviewState::Related,
            Self::Done => state == ReviewState::Done,
        }
    }
}

#[derive(Clone, Copy)]
enum GroupSort {
    Default,
    Path,
    Name,
    Size,
    Reclaimable,
}

impl GroupSort {
    fn default_descending(self) -> bool {
        matches!(self, Self::Size | Self::Reclaimable)
    }
}

fn parse_sort(sort: &str) -> Result<(GroupSort, bool)> {
    let raw = sort.trim().to_ascii_lowercase();
    let (explicit_descending, name) = if let Some(rest) = raw.strip_prefix('-') {
        (Some(true), rest)
    } else if let Some(rest) = raw.strip_prefix('+') {
        (Some(false), rest)
    } else {
        (None, raw.as_str())
    };
    let mode = match name {
        "" | "default" => GroupSort::Default,
        "path" => GroupSort::Path,
        "name" => GroupSort::Name,
        "size" => GroupSort::Size,
        "reclaim" | "reclaimable" => GroupSort::Reclaimable,
        other => bail!("未知的去重排序方式：{other}"),
    };
    Ok((
        mode,
        explicit_descending.unwrap_or_else(|| mode.default_descending()),
    ))
}

fn parse_human_bytes(raw: &str) -> Option<u64> {
    let raw = raw.trim().to_lowercase();
    let (number, scale) = if let Some(value) = raw.strip_suffix("gb") {
        (value, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(value) = raw.strip_suffix("mb") {
        (value, 1024.0 * 1024.0)
    } else if let Some(value) = raw.strip_suffix("kb") {
        (value, 1024.0)
    } else if let Some(value) = raw.strip_suffix('b') {
        (value, 1.0)
    } else {
        (raw.as_str(), 1.0)
    };
    let number = number.trim().parse::<f64>().ok()?;
    (number.is_finite() && number >= 0.0).then_some((number * scale) as u64)
}

fn parse_size_comparison(raw: &str) -> Option<(&'static str, u64)> {
    let raw = raw.trim();
    let (op, value) = if let Some(value) = raw.strip_prefix(">=") {
        (">=", value)
    } else if let Some(value) = raw.strip_prefix("<=") {
        ("<=", value)
    } else if let Some(value) = raw.strip_prefix('>') {
        (">", value)
    } else if let Some(value) = raw.strip_prefix('<') {
        ("<", value)
    } else if let Some(value) = raw.strip_prefix('=') {
        ("=", value)
    } else {
        ("=", raw)
    };
    Some((op, parse_human_bytes(value)?))
}

fn compare_bytes(value: u64, op: &str, threshold: u64) -> bool {
    match op {
        ">=" => value >= threshold,
        "<=" => value <= threshold,
        ">" => value > threshold,
        "<" => value < threshold,
        _ => value == threshold,
    }
}

fn group_path_key(group: &DuplicateGroup) -> String {
    group
        .keeper_asset()
        .or_else(|| group.suggested_asset())
        .or_else(|| group.assets.first())
        .map(|asset| asset.path.to_string_lossy().to_lowercase())
        .unwrap_or_else(|| group.key.to_lowercase())
}

fn group_matches_query(group: &DuplicateGroup, query: &str) -> bool {
    let name = group.title().to_lowercase();
    for term in query.split_whitespace() {
        let lower = term.to_lowercase();
        let matched = if let Some(raw) = lower.strip_prefix("size:") {
            parse_size_comparison(raw)
                .is_some_and(|(op, threshold)| compare_bytes(group.total_bytes, op, threshold))
        } else if let Some(raw) = lower.strip_prefix("reclaim:") {
            parse_size_comparison(raw)
                .is_some_and(|(op, threshold)| compare_bytes(group.reclaimable(), op, threshold))
        } else if let Some(raw) = lower.strip_prefix("name:") {
            name.contains(raw)
        } else if let Some(raw) = lower.strip_prefix("path:") {
            group
                .assets
                .iter()
                .any(|asset| asset.path.to_string_lossy().to_lowercase().contains(raw))
        } else {
            name.contains(&lower)
                || group
                    .assets
                    .iter()
                    .any(|asset| asset.path.to_string_lossy().to_lowercase().contains(&lower))
        };
        if !matched {
            return false;
        }
    }
    true
}

fn dedup_snapshot(rt: &Runtime, kind: GroupKind) -> Result<DedupSnapshot> {
    let shared = rt
        .state
        .shared
        .lock()
        .map_err(|_| anyhow::anyhow!("library state lock poisoned"))?;
    let groups = match kind {
        GroupKind::Exact => shared.dedup.groups.clone(),
        GroupKind::Similar => shared.dedup.similar_groups.clone(),
    };
    Ok(DedupSnapshot {
        groups,
        protected: shared.dedup.protected_matcher().clone(),
        similar_threshold: shared.dedup.similar_threshold,
        similar_scanning: shared.dedup.similar_scanning,
        similar_scanned: shared.dedup.similar_scanned,
        status_text: shared.status.text().to_string(),
    })
}

fn touch_revision(rt: &Runtime) -> Result<()> {
    rt.invalidate_summary_cache();
    let _ = action_result(rt, 0)?;
    Ok(())
}

fn summary_from_snapshot(kind: GroupKind, snapshot: &DedupSnapshot) -> DedupSummaryDto {
    let mut dto = DedupSummaryDto {
        kind: kind_label(kind).to_string(),
        similar_threshold: u32::from(snapshot.similar_threshold),
        similar_scanning: snapshot.similar_scanning,
        similar_progress_text: if kind == GroupKind::Similar && snapshot.similar_scanning {
            snapshot.status_text.clone()
        } else {
            String::new()
        },
        ..DedupSummaryDto::default()
    };
    for group in snapshot.groups.iter() {
        dto.group_count = dto.group_count.saturating_add(1);
        dto.item_count = dto
            .item_count
            .saturating_add(u64::try_from(group.assets.len()).unwrap_or(u64::MAX));
        match group.state {
            ReviewState::Pending => {
                dto.pending_count = dto.pending_count.saturating_add(1);
                dto.reclaimable_bytes = dto.reclaimable_bytes.saturating_add(group.reclaimable());
                if group.keeper.as_ref() == Some(&group.suggested) {
                    dto.preselected_count = dto.preselected_count.saturating_add(1);
                }
            }
            ReviewState::Ignored => {
                dto.ignored_count = dto.ignored_count.saturating_add(1);
            }
            ReviewState::Done => {
                dto.done_count = dto.done_count.saturating_add(1);
            }
            ReviewState::Related => {}
        }
    }
    if kind == GroupKind::Similar && !snapshot.similar_scanning && snapshot.similar_scanned {
        dto.similar_progress_text.clear();
    }
    dto
}

fn group_to_dto(group: &DuplicateGroup, protected: &ProtectedMatcher) -> DedupGroupDto {
    let items = group
        .assets
        .iter()
        .map(|asset| DedupItemDto {
            item: asset_to_dto(asset),
            is_keeper: group.keeper.as_ref() == Some(&asset.path),
            is_protected: protected.is_protected(&asset.path),
            distance: group.distance_to_keeper(asset).unwrap_or(0),
        })
        .collect();
    DedupGroupDto {
        group_key: group.key.clone(),
        kind: kind_label(group.kind).to_string(),
        status: group.state.as_str().to_string(),
        keeper_path: group
            .keeper
            .as_ref()
            .map(|path| path.to_string_lossy().to_string()),
        reclaimable_bytes: group.reclaimable(),
        items,
    }
}

fn parse_review_state(status: &str) -> Result<ReviewState> {
    match status.trim().to_ascii_lowercase().as_str() {
        "pending" => Ok(ReviewState::Pending),
        "ignored" => Ok(ReviewState::Ignored),
        "related" => Ok(ReviewState::Related),
        "done" => Ok(ReviewState::Done),
        other => bail!("未知的去重状态：{other}"),
    }
}

fn clamped_threshold(threshold: u32) -> u8 {
    clamp_similar_threshold(threshold.min(32) as u8)
}

fn asset_snapshot(rt: &Runtime) -> Result<Arc<std::sync::RwLock<Vec<Asset>>>> {
    Ok(rt
        .state
        .shared
        .lock()
        .map_err(|_| anyhow::anyhow!("library state lock poisoned"))?
        .assets
        .clone())
}

pub fn get_dedup_summary(kind: String) -> Result<DedupSummaryDto> {
    let rt = runtime()?;
    let kind = parse_kind(&kind)?;
    let snapshot = dedup_snapshot(&rt, kind)?;
    Ok(summary_from_snapshot(kind, &snapshot))
}

pub fn list_dedup_groups(
    kind: String,
    query: String,
    status_filter: String,
    sort: String,
) -> Result<Vec<DedupGroupDto>> {
    let rt = runtime()?;
    let kind = parse_kind(&kind)?;
    let filter = StatusFilter::parse(&status_filter)?;
    let (sort, descending) = parse_sort(&sort)?;
    let snapshot = dedup_snapshot(&rt, kind)?;

    let mut groups = snapshot
        .groups
        .iter()
        .filter(|group| filter.matches(group.state) && group_matches_query(group, &query))
        .collect::<Vec<_>>();
    match sort {
        GroupSort::Default => {}
        GroupSort::Path => {
            groups.sort_by_cached_key(|group| (group_path_key(group), group.key.clone()));
        }
        GroupSort::Name => {
            groups.sort_by_cached_key(|group| (group.title().to_lowercase(), group.key.clone()));
        }
        GroupSort::Size => {
            groups.sort_by_cached_key(|group| (group.total_bytes, group.key.clone()));
        }
        GroupSort::Reclaimable => {
            groups.sort_by_cached_key(|group| (group.reclaimable(), group.key.clone()));
        }
    }
    if descending {
        groups.reverse();
    }
    Ok(groups
        .into_iter()
        .map(|group| group_to_dto(group, &snapshot.protected))
        .collect())
}

pub fn set_dedup_keeper(kind: String, group_key: String, keeper_path: String) -> Result<()> {
    let rt = runtime()?;
    let kind = parse_kind(&kind)?;
    if !rt
        .state
        .set_dedup_keeper(&group_key, PathBuf::from(keeper_path), kind)
    {
        bail!("重复组不存在或保留项不在该组内：{group_key}");
    }
    touch_revision(&rt)
}

pub fn preselect_dedup(kind: String) -> Result<u64> {
    let rt = runtime()?;
    let kind = parse_kind(&kind)?;
    let selected = rt.state.preselect_dedup(kind);
    touch_revision(&rt)?;
    Ok(u64::try_from(selected).unwrap_or(u64::MAX))
}

pub fn mark_dedup_group(kind: String, group_key: String, status: String) -> Result<()> {
    let rt = runtime()?;
    let kind = parse_kind(&kind)?;
    let state = parse_review_state(&status)?;
    rt.state.mark_dedup(&group_key, state, kind)?;
    touch_revision(&rt)
}

pub fn trash_dedup_group(kind: String, group_key: String) -> Result<u64> {
    let rt = runtime()?;
    let _ = parse_kind(&kind)?;
    let summary = rt.state.trash_dedup_group(&group_key)?;
    touch_revision(&rt)?;
    Ok(u64::try_from(summary.assets).unwrap_or(u64::MAX))
}

pub fn trash_preselected_dedup(kind: String) -> Result<u64> {
    let rt = runtime()?;
    let kind = parse_kind(&kind)?;
    let snapshot = dedup_snapshot(&rt, kind)?;
    let pending = snapshot
        .groups
        .iter()
        .filter(|group| group.state == ReviewState::Pending)
        .collect::<Vec<_>>();
    if pending.is_empty() {
        return Ok(0);
    }
    if kind == GroupKind::Exact {
        let summary = rt.state.trash_preselected()?;
        touch_revision(&rt)?;
        return Ok(u64::try_from(summary.assets).unwrap_or(u64::MAX));
    }

    let mut moved = 0usize;
    for group in pending {
        let copies = group.duplicate_paths();
        if copies
            .iter()
            .any(|path| snapshot.protected.is_protected(path))
        {
            continue;
        }
        let summary = rt.state.trash_dedup_group(&group.key)?;
        moved = moved.saturating_add(summary.assets);
    }
    touch_revision(&rt)?;
    Ok(u64::try_from(moved).unwrap_or(u64::MAX))
}

pub fn start_similar_scan() -> Result<()> {
    let rt = runtime()?;
    rt.state.start_similar_scan();
    touch_revision(&rt)
}

pub fn preview_similar_threshold(threshold: u32) -> Result<SimilarThresholdPreviewDto> {
    let rt = runtime()?;
    let threshold = clamped_threshold(threshold);
    let (assets, reviews, old_groups, protected) = {
        let shared = rt
            .state
            .shared
            .lock()
            .map_err(|_| anyhow::anyhow!("library state lock poisoned"))?;
        (
            shared.assets.clone(),
            shared.dedup.review_snapshot(),
            shared.dedup.similar_groups.clone(),
            shared.dedup.protected_matcher().clone(),
        )
    };
    let snapshot = assets
        .read()
        .map_err(|_| anyhow::anyhow!("asset list lock poisoned"))?;
    let groups =
        compute_similar_groups_matched(&snapshot, threshold, &reviews, &old_groups, &protected);
    let item_count = groups.iter().map(|group| group.assets.len()).sum::<usize>();
    let reclaimable_bytes = groups.iter().map(DuplicateGroup::reclaimable).sum();
    Ok(SimilarThresholdPreviewDto {
        threshold: u32::from(threshold),
        group_count: u64::try_from(groups.len()).unwrap_or(u64::MAX),
        item_count: u64::try_from(item_count).unwrap_or(u64::MAX),
        reclaimable_bytes,
    })
}

pub fn set_similar_threshold(threshold: u32) -> Result<()> {
    let rt = runtime()?;
    rt.state.set_similar_threshold(clamped_threshold(threshold));
    touch_revision(&rt)
}

pub fn find_similar(
    anchor_path: String,
    threshold: u32,
    limit: u32,
) -> Result<Vec<SimilarMatchDto>> {
    let rt = runtime()?;
    let threshold = clamped_threshold(threshold);
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let result = rt
        .state
        .similar_to_anchor(Path::new(&anchor_path), threshold, limit)?;
    let assets = asset_snapshot(&rt)?;
    let assets = assets
        .read()
        .map_err(|_| anyhow::anyhow!("asset list lock poisoned"))?;
    let by_path = assets
        .iter()
        .map(|asset| (asset.path.as_path(), asset))
        .collect::<HashMap<_, _>>();
    Ok(result
        .hits
        .iter()
        .filter_map(|hit| {
            by_path
                .get(hit.path.as_path())
                .map(|asset| SimilarMatchDto {
                    item: asset_to_dto(asset),
                    distance: hit.distance,
                })
        })
        .collect())
}

pub fn get_items_detail(paths: Vec<String>) -> Result<Vec<WallItemDto>> {
    let rt = runtime()?;
    let mut seen = HashSet::new();
    let requested = paths
        .into_iter()
        .filter(|path| seen.insert(path.clone()))
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    if requested.is_empty() {
        return Ok(Vec::new());
    }
    let assets = asset_snapshot(&rt)?;
    let assets = assets
        .read()
        .map_err(|_| anyhow::anyhow!("asset list lock poisoned"))?;
    let by_path = assets
        .iter()
        .map(|asset| (asset.path.as_path(), asset))
        .collect::<HashMap<_, _>>();
    Ok(requested
        .iter()
        .filter_map(|path| by_path.get(path.as_path()).map(|asset| asset_to_dto(asset)))
        .collect())
}
