//! Runtime singleton and read-side API for the Flutter wall.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use anyhow::{Context, Result, anyhow};
use kanalib_core::model::{Asset, ScanPhase, SearchQuery};
use kanalib_core::sidecar::{
    TaggerPhase, TaggerSupervisor, tagger_service_health, tagger_supervisor_status,
};
use kanalib_core::state::AppState;
use kanalib_rules::{Decision, RuleConfig, WebScreenSubject, screen_web};

use crate::aggregate::{BucketAccumulator, TagAccumulator};

use super::types::{
    ActionResultDto, BucketFacetDto, ImportLabStatusDto, LibrarySummaryDto, LocalTaggerHealthDto,
    ScanStatusDto, StatusBarSnapshotDto, TagFacetDto, TagItemDto, WallItemDto, WallPageDto,
    WallQueryDto,
};

pub(crate) struct Runtime {
    pub(crate) state: Arc<AppState>,
    rules: RwLock<Option<Arc<RuleConfig>>>,
    tagger_supervisor: Mutex<Option<TaggerSupervisor>>,
    revision: AtomicU64,
    last_fingerprint: AtomicU64,
    rules_generation: AtomicU64,
    summary_cache: Mutex<Option<CachedSummary>>,
}

#[derive(Clone)]
struct CachedSummary {
    revision: u64,
    rules_generation: u64,
    summary: LibrarySummaryDto,
}

static RUNTIME: Mutex<Option<Arc<Runtime>>> = Mutex::new(None);

fn lock_runtime_slot() -> Result<MutexGuard<'static, Option<Arc<Runtime>>>> {
    RUNTIME
        .lock()
        .map_err(|_| anyhow!("library runtime lock poisoned"))
}

pub(crate) fn runtime() -> Result<Arc<Runtime>> {
    lock_runtime_slot()?
        .as_ref()
        .cloned()
        .ok_or_else(|| anyhow!("library not initialized; call init_library first"))
}

impl Runtime {
    fn rule_config(&self) -> Result<Option<Arc<RuleConfig>>> {
        self.rules
            .read()
            .map(|guard| guard.clone())
            .map_err(|_| anyhow!("rules lock poisoned"))
    }

    pub(crate) fn bump_revision(&self) {
        self.revision.fetch_add(1, AtomicOrdering::SeqCst);
    }

    fn cached_summary(
        &self,
        revision: u64,
        rules_generation: u64,
    ) -> Result<Option<LibrarySummaryDto>> {
        let guard = self
            .summary_cache
            .lock()
            .map_err(|_| anyhow!("summary cache lock poisoned"))?;
        Ok(guard
            .as_ref()
            .filter(|cached| {
                cached.revision == revision && cached.rules_generation == rules_generation
            })
            .map(|cached| cached.summary.clone()))
    }

    fn store_summary(
        &self,
        revision: u64,
        rules_generation: u64,
        summary: &LibrarySummaryDto,
    ) -> Result<()> {
        let mut guard = self
            .summary_cache
            .lock()
            .map_err(|_| anyhow!("summary cache lock poisoned"))?;
        *guard = Some(CachedSummary {
            revision,
            rules_generation,
            summary: summary.clone(),
        });
        Ok(())
    }

    pub(crate) fn invalidate_summary_cache(&self) {
        if let Ok(mut guard) = self.summary_cache.lock() {
            *guard = None;
        }
    }

    pub(crate) fn observe_revision(
        &self,
        shared_revision: u64,
        asset_count: usize,
        scanning: bool,
        scan_done: usize,
    ) -> u64 {
        let assets = u64::try_from(asset_count).unwrap_or(u64::MAX);
        let done = u64::try_from(scan_done).unwrap_or(u64::MAX);
        let rules_generation = self.rules_generation.load(AtomicOrdering::Relaxed);
        let observed =
            revision_fingerprint(shared_revision, assets, scanning, done, rules_generation);

        let mut last = self.last_fingerprint.load(AtomicOrdering::Relaxed);
        loop {
            if last == observed {
                return self.revision.load(AtomicOrdering::SeqCst);
            }
            match self.last_fingerprint.compare_exchange_weak(
                last,
                observed,
                AtomicOrdering::SeqCst,
                AtomicOrdering::Relaxed,
            ) {
                Ok(_) => {
                    self.revision.fetch_add(1, AtomicOrdering::SeqCst);
                    return self.revision.load(AtomicOrdering::SeqCst);
                }
                Err(actual) => last = actual,
            }
        }
    }

    fn stop_tagger_supervisor(&self) -> Result<()> {
        let supervisor = self
            .tagger_supervisor
            .lock()
            .map_err(|_| anyhow!("tagger supervisor lock poisoned"))?
            .take();
        if let Some(supervisor) = supervisor {
            supervisor.stop();
            drop(supervisor);
        }
        Ok(())
    }
}

fn revision_fingerprint(
    shared_revision: u64,
    asset_count: u64,
    scanning: bool,
    scan_done: u64,
    rules_generation: u64,
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in [
        shared_revision,
        asset_count,
        u64::from(scanning),
        scan_done,
        rules_generation,
    ] {
        hash ^= part;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        hash ^= hash >> 32;
        hash = hash.wrapping_mul(0x9e37_79b1_85eb_ca87);
    }
    hash
}

pub(crate) struct StatusSnapshot {
    pub(crate) can_undo: bool,
    pub(crate) undo_label: Option<String>,
    pub(crate) status_text: String,
    pub(crate) shared_revision: u64,
    pub(crate) asset_count: usize,
    pub(crate) scanning: bool,
    pub(crate) scan_done: usize,
    pub(crate) scan_phase: ScanPhase,
    pub(crate) scan_total: usize,
    pub(crate) scan_summary_files: Option<u64>,
}

pub(crate) fn status_snapshot(state: &AppState) -> Result<StatusSnapshot> {
    let (
        shared_revision,
        asset_count,
        scanning,
        status_text,
        scan_phase,
        scan_done,
        scan_total,
        scan_summary_files,
    ) = {
        let shared = state
            .shared
            .lock()
            .map_err(|_| anyhow!("library state lock poisoned"))?;
        let asset_count = shared
            .assets
            .read()
            .map_err(|_| anyhow!("asset list lock poisoned"))?
            .len();
        (
            shared.revision,
            asset_count,
            shared.scanning,
            shared.status.text().to_string(),
            shared.scan_progress.phase,
            shared.scan_progress.done,
            shared.scan_progress.total,
            shared
                .scan_summary
                .as_ref()
                .map(|summary| u64::try_from(summary.files).unwrap_or(u64::MAX)),
        )
    };
    Ok(StatusSnapshot {
        can_undo: state.can_undo(),
        undo_label: state.peek_undo_label(),
        status_text,
        shared_revision,
        asset_count,
        scanning,
        scan_done,
        scan_phase,
        scan_total,
        scan_summary_files,
    })
}

pub(crate) fn action_result(rt: &Runtime, affected: usize) -> Result<ActionResultDto> {
    let snapshot = status_snapshot(&rt.state)?;
    Ok(ActionResultDto {
        affected: u32::try_from(affected).unwrap_or(u32::MAX),
        can_undo: snapshot.can_undo,
        undo_label: snapshot.undo_label,
        message: snapshot.status_text,
        revision: rt.observe_revision(
            snapshot.shared_revision,
            snapshot.asset_count,
            snapshot.scanning,
            snapshot.scan_done,
        ),
    })
}

fn blocked_by_rules(config: &RuleConfig, asset: &Asset) -> bool {
    let subject = WebScreenSubject {
        author_ids: Vec::new(),
        tags: asset
            .all_tags()
            .map(|tag| (tag.tag.clone(), None))
            .collect(),
        width: asset.width,
        height: asset.height,
    };
    screen_web(config, &subject).decision == Decision::Block
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn thumb_256(asset: &Asset) -> Option<String> {
    asset
        .tile_thumb
        .as_ref()
        .or(asset.thumb.as_ref())
        .map(|path| path_string(path))
}

fn thumb_512(asset: &Asset) -> Option<String> {
    asset.thumb.as_ref().map(|path| path_string(path))
}

pub(crate) fn asset_to_dto(asset: &Asset) -> WallItemDto {
    let mut tags = Vec::with_capacity(asset.tags.len() + asset.manual_tags.len());
    tags.extend(asset.tags.iter().map(|tag| TagItemDto {
        name: tag.tag.clone(),
        category: tag.category.clone(),
        score: tag.score,
        manual: false,
    }));
    tags.extend(asset.manual_tags.iter().map(|tag| TagItemDto {
        name: tag.tag.clone(),
        category: tag.category.clone(),
        score: tag.score,
        manual: true,
    }));
    WallItemDto {
        id: path_string(&asset.path),
        path: path_string(&asset.path),
        title: asset.title(),
        width: asset.width,
        height: asset.height,
        group: asset.group.clone(),
        rating: asset.rating.clone(),
        star: asset.star,
        favorite: asset.favorite,
        bytes: asset.bytes,
        mtime: asset.mtime,
        captured_at: asset.captured_at,
        thumb_256: thumb_256(asset),
        thumb_512: thumb_512(asset),
        tags,
        metadata_json: asset.metadata_json.clone(),
        phash: asset.phash.map(|value| format!("{value:016x}")),
        library_root: path_string(&asset.library_root),
    }
}

#[derive(Clone, Copy)]
enum SortMode {
    Time,
    Name,
    Stars,
    Resolution,
    Aspect,
    Random,
}

fn sort_mode(label: &str) -> SortMode {
    match label.trim().to_ascii_lowercase().as_str() {
        "name" => SortMode::Name,
        "stars" | "star" => SortMode::Stars,
        "resolution" => SortMode::Resolution,
        "aspect" => SortMode::Aspect,
        "random" => SortMode::Random,
        "time" | "updated" | "modified" | "captured" => SortMode::Time,
        _ => SortMode::Time,
    }
}

fn seeded_hash(seed: i64, value: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64 ^ (seed as u64);
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

enum SortKey {
    Text(String),
    Number(u64),
    Float(f32),
    Hash(u64),
}

fn sort_key(asset: &Asset, mode: SortMode, seed: i64) -> SortKey {
    match mode {
        SortMode::Time => SortKey::Number(asset.mtime),
        SortMode::Name => SortKey::Text(asset.title().to_lowercase()),
        SortMode::Stars => SortKey::Number(u64::from(asset.star)),
        SortMode::Resolution => SortKey::Number(u64::from(asset.width) * u64::from(asset.height)),
        SortMode::Aspect => SortKey::Float(if asset.height == 0 {
            0.0
        } else {
            asset.width as f32 / asset.height as f32
        }),
        SortMode::Random => SortKey::Hash(seeded_hash(seed, &path_string(&asset.path))),
    }
}

fn compare_keys(left: &SortKey, right: &SortKey) -> Ordering {
    match (left, right) {
        (SortKey::Text(left), SortKey::Text(right)) => left.cmp(right),
        (SortKey::Number(left), SortKey::Number(right)) => left.cmp(right),
        (SortKey::Float(left), SortKey::Float(right)) => left.total_cmp(right),
        (SortKey::Hash(left), SortKey::Hash(right)) => left.cmp(right),
        _ => Ordering::Equal,
    }
}

fn sort_indices(indices: &mut Vec<usize>, assets: &[Asset], query: &WallQueryDto) {
    let mode = sort_mode(&query.sort);
    let mut entries = std::mem::take(indices)
        .into_iter()
        .map(|index| (sort_key(&assets[index], mode, query.seed), index))
        .collect::<Vec<_>>();
    entries.sort_by(|(left_key, left_index), (right_key, right_index)| {
        let ordering = compare_keys(left_key, right_key)
            .then_with(|| assets[*left_index].path.cmp(&assets[*right_index].path));
        if query.ascending {
            ordering
        } else {
            ordering.reverse()
        }
    });
    indices.extend(entries.into_iter().map(|(_, index)| index));
}

fn add_bucket(map: &mut HashMap<String, BucketAccumulator>, key: String, asset: &Asset) {
    let entry = map.entry(key).or_insert_with(|| BucketAccumulator {
        count: 0,
        cover_thumb: thumb_256(asset),
    });
    entry.count = entry.count.saturating_add(1);
}

fn add_tag(
    map: &mut HashMap<(String, String), TagAccumulator>,
    tag: &str,
    category: &str,
    asset: &Asset,
) {
    let entry = map
        .entry((tag.to_string(), category.to_string()))
        .or_insert_with(|| TagAccumulator {
            count: 0,
            cover_path: Some(path_string(&asset.path)),
            cover_thumb: thumb_256(asset),
        });
    entry.count = entry.count.saturating_add(1);
}

fn bucket_facets(map: HashMap<String, BucketAccumulator>) -> Vec<BucketFacetDto> {
    let mut facets = map
        .into_iter()
        .map(|(key, acc)| BucketFacetDto {
            label: key.clone(),
            key,
            count: acc.count,
            cover_thumb: acc.cover_thumb,
        })
        .collect::<Vec<_>>();
    facets.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.key.cmp(&right.key))
    });
    facets
}

fn tag_facets(map: HashMap<(String, String), TagAccumulator>) -> Vec<TagFacetDto> {
    let mut facets = map
        .into_iter()
        .map(|((name, category), acc)| TagFacetDto {
            name,
            category,
            count: acc.count,
            cover_path: acc.cover_path,
            cover_thumb: acc.cover_thumb,
        })
        .collect::<Vec<_>>();
    facets.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.category.cmp(&right.category))
    });
    facets
}

fn summary_for(rt: &Runtime) -> Result<LibrarySummaryDto> {
    let status = status_snapshot(&rt.state)?;
    let rules_generation = rt.rules_generation.load(AtomicOrdering::SeqCst);
    let observed = rt.observe_revision(
        status.shared_revision,
        status.asset_count,
        status.scanning,
        status.scan_done,
    );
    if let Some(cached) = rt.cached_summary(observed, rules_generation)? {
        return Ok(cached);
    }

    let rules = rt.rule_config()?;
    let (summary, revision) = {
        let shared = rt
            .state
            .shared
            .lock()
            .map_err(|_| anyhow!("library state lock poisoned"))?;
        let assets = shared
            .assets
            .read()
            .map_err(|_| anyhow!("asset list lock poisoned"))?;
        let revision = rt.observe_revision(
            shared.revision,
            assets.len(),
            shared.scanning,
            shared.scan_progress.done,
        );
        let roots = shared
            .roots
            .iter()
            .map(|root| root.to_string_lossy().to_string())
            .collect::<Vec<_>>();
        let scanning = shared.scanning;
        let status_text = shared.status.text().to_string();

        let mut total_items = 0_u32;
        let mut favorite_count = 0_u32;
        let mut ratings = HashMap::new();
        let mut groups = HashMap::new();
        let mut tags = HashMap::new();
        for asset in assets.iter() {
            if rules
                .as_deref()
                .is_some_and(|config| blocked_by_rules(config, asset))
            {
                continue;
            }
            total_items = total_items.saturating_add(1);
            if asset.favorite {
                favorite_count = favorite_count.saturating_add(1);
            }
            if !asset.rating.is_empty() {
                add_bucket(&mut ratings, asset.rating.to_uppercase(), asset);
            }
            if !asset.group.is_empty() {
                add_bucket(&mut groups, asset.group.clone(), asset);
            }
            let mut seen = HashSet::new();
            for tag in asset.all_tags() {
                if !seen.insert((tag.tag.clone(), tag.category.clone())) {
                    continue;
                }
                add_tag(&mut tags, &tag.tag, &tag.category, asset);
            }
        }

        (
            LibrarySummaryDto {
                total_items,
                favorite_count,
                roots,
                rating_counts: bucket_facets(ratings),
                group_facets: bucket_facets(groups),
                tag_facets: tag_facets(tags),
                can_undo: status.can_undo,
                undo_label: status.undo_label,
                scanning,
                status_text,
                revision,
            },
            revision,
        )
    };
    if rt.rules_generation.load(AtomicOrdering::SeqCst) == rules_generation {
        rt.store_summary(revision, rules_generation, &summary)?;
    }
    Ok(summary)
}

fn phase_key(phase: ScanPhase) -> &'static str {
    match phase {
        ScanPhase::Idle => "idle",
        ScanPhase::Discovering => "discovering",
        ScanPhase::Hashing => "hashing",
        ScanPhase::Thumbnails => "thumbnails",
        ScanPhase::Tagging => "tagging",
        ScanPhase::Reconciling => "reconciling",
        ScanPhase::Done => "done",
        ScanPhase::Failed => "failed",
    }
}

fn scan_status_for(rt: &Runtime, status: &StatusSnapshot) -> ScanStatusDto {
    let total = u64::try_from(status.scan_total).unwrap_or(u64::MAX);
    let processed = u64::try_from(status.scan_done).unwrap_or(u64::MAX);
    let discovered = status.scan_summary_files.unwrap_or(total).max(total);
    ScanStatusDto {
        scanning: status.scanning,
        phase: phase_key(status.scan_phase).to_string(),
        discovered,
        processed,
        total,
        status_text: status.status_text.clone(),
        revision: rt.observe_revision(
            status.shared_revision,
            status.asset_count,
            status.scanning,
            status.scan_done,
        ),
    }
}

fn load_rules(rules_file: Option<&str>) -> Result<Option<Arc<RuleConfig>>> {
    match rules_file {
        Some(path) => {
            let loaded = kanalib_rules::load_file(Path::new(path))
                .with_context(|| format!("load rules file {path}"))?;
            Ok(Some(loaded.config))
        }
        None => Ok(None),
    }
}

fn init_library_impl(
    folder: Option<PathBuf>,
    rules_file: Option<String>,
    data_root: Option<PathBuf>,
    force: bool,
) -> Result<LibrarySummaryDto> {
    let mut slot = lock_runtime_slot()?;
    if let Some(rt) = slot.as_ref()
        && !force
    {
        return summary_for(rt);
    }
    if let Some(old) = slot.take() {
        old.stop_tagger_supervisor()?;
        old.state.stop();
        old.state.stop_watching();
    }
    if let Some(root) = data_root.as_ref() {
        #[cfg(test)]
        {
            // SAFETY: FFI tests hold the process-wide TEST_SERIAL lock and set
            // the data root before the fresh AppState reads the environment.
            unsafe {
                std::env::set_var("KANALIB_ROOT", root);
                std::env::set_var("KANALIB_HEADLESS", "1");
                std::env::set_var("KANALIB_DISABLE_WATCH", "1");
                std::env::set_var("KANALIB_DISABLE_BACKUP_SCHEDULER", "1");
                std::env::set_var("KANALIB_SKIP_TAG", "1");
            }
        }
        #[cfg(not(test))]
        {
            let _ = root;
        }
    }
    let rules = load_rules(rules_file.as_deref())?;
    let state = AppState::new(folder);
    let rt = Arc::new(Runtime {
        state,
        rules: RwLock::new(rules),
        tagger_supervisor: Mutex::new(None),
        revision: AtomicU64::new(1),
        last_fingerprint: AtomicU64::new(0),
        rules_generation: AtomicU64::new(0),
        summary_cache: Mutex::new(None),
    });
    log::info!(
        "kanalib-ffi library initialized at {}",
        rt.state.data_dir().display()
    );
    *slot = Some(rt.clone());
    summary_for(&rt)
}

pub fn init_library(
    folder: Option<String>,
    rules_file: Option<String>,
) -> Result<LibrarySummaryDto> {
    init_library_impl(folder.map(PathBuf::from), rules_file, None, false)
}

#[cfg(test)]
pub(crate) fn init_library_with_data_root(
    data_root: PathBuf,
    folder: Option<PathBuf>,
    rules_file: Option<String>,
) -> Result<LibrarySummaryDto> {
    init_library_impl(folder, rules_file, Some(data_root), true)
}

pub fn get_library_summary() -> Result<LibrarySummaryDto> {
    let rt = runtime()?;
    summary_for(&rt)
}

struct QueryFilters<'a> {
    tag: Option<&'a str>,
    parsed: Option<&'a SearchQuery>,
    fts_paths: Option<&'a HashSet<PathBuf>>,
    duplicate_paths: Option<&'a HashSet<PathBuf>>,
}

fn matches_query(asset: &Asset, query: &WallQueryDto, filters: &QueryFilters<'_>) -> bool {
    if query.favorite_only && !asset.favorite {
        return false;
    }
    if let Some(rating) = query.rating.as_deref()
        && !asset.rating.eq_ignore_ascii_case(rating)
    {
        return false;
    }
    if let Some(group) = query.group.as_deref()
        && !asset.group.eq_ignore_ascii_case(group)
    {
        return false;
    }
    if let Some(tag) = filters.tag
        && !asset
            .all_tags()
            .any(|hit| hit.tag.eq_ignore_ascii_case(tag))
    {
        return false;
    }
    if let Some(parsed) = filters.parsed
        && !parsed.matches(asset, filters.fts_paths, filters.duplicate_paths)
    {
        return false;
    }
    true
}

fn filter_kind_matches(asset: &Asset, kind: Option<&str>) -> bool {
    match kind.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("untagged") => !asset.tagged,
        Some("failed") => asset.error.is_some(),
        Some("damaged") => asset.damage.is_some(),
        _ => true,
    }
}

/// 与 `kanalib-ui` 的 `query_wants_duplicates` 保持一致：整词、非取反。
fn wants_duplicates(text: &str) -> bool {
    text.split_whitespace().any(|raw| {
        if raw.starts_with('-') {
            return false;
        }
        raw.to_ascii_lowercase()
            .strip_prefix("dup:")
            .is_some_and(|value| value.trim() == "true")
    })
}

pub fn query_wall(query: WallQueryDto) -> Result<WallPageDto> {
    let rt = runtime()?;
    let rules = rt.rule_config()?;
    let (tag_aliases, duplicate_paths) = {
        let shared = rt
            .state
            .shared
            .lock()
            .map_err(|_| anyhow!("library state lock poisoned"))?;
        let duplicates = query.q.as_deref().is_some_and(wants_duplicates).then(|| {
            shared
                .dedup
                .groups
                .iter()
                .chain(shared.dedup.similar_groups.iter())
                .flat_map(|group| group.assets.iter().map(|asset| asset.path.clone()))
                .collect::<HashSet<PathBuf>>()
        });
        (shared.tag_aliases.clone(), duplicates)
    };

    let parsed = query.q.as_deref().map(|text| {
        let mut parsed = SearchQuery::parse(text);
        parsed.resolve_tag_aliases(&tag_aliases);
        parsed
    });
    let fts_paths = parsed.as_ref().and_then(|parsed| {
        let free = parsed.free_text();
        if free.is_empty() {
            None
        } else {
            rt.state.search_paths(&free).ok()
        }
    });
    let source_root = query.source_root.as_ref().map(|root| {
        let path = PathBuf::from(root);
        std::path::absolute(&path).unwrap_or(path)
    });
    let collection_paths = match query.collection_id {
        Some(id) => Some(
            rt.state
                .collection_paths(id)?
                .into_iter()
                .collect::<HashSet<PathBuf>>(),
        ),
        None => None,
    };
    let tag_filter = query.tag.as_deref().map(|tag| {
        tag_aliases
            .get(tag)
            .cloned()
            .unwrap_or_else(|| tag.to_string())
    });
    let filters = QueryFilters {
        tag: tag_filter.as_deref(),
        parsed: parsed.as_ref(),
        fts_paths: fts_paths.as_ref(),
        duplicate_paths: duplicate_paths.as_ref(),
    };

    let shared = rt
        .state
        .shared
        .lock()
        .map_err(|_| anyhow!("library state lock poisoned"))?;
    let assets = shared
        .assets
        .read()
        .map_err(|_| anyhow!("asset list lock poisoned"))?;
    let revision = rt.observe_revision(
        shared.revision,
        assets.len(),
        shared.scanning,
        shared.scan_progress.done,
    );

    let mut visible = Vec::new();
    for (index, asset) in assets.iter().enumerate() {
        if rules
            .as_deref()
            .is_some_and(|config| blocked_by_rules(config, asset))
        {
            continue;
        }
        if !filter_kind_matches(asset, query.filter_kind.as_deref()) {
            continue;
        }
        if let Some(root) = source_root.as_ref()
            && &asset.library_root != root
        {
            continue;
        }
        if let Some(paths) = collection_paths.as_ref()
            && !paths.contains(&asset.path)
        {
            continue;
        }
        if !matches_query(asset, &query, &filters) {
            continue;
        }
        visible.push(index);
    }
    let total = visible.len();
    sort_indices(&mut visible, &assets, &query);
    let offset = query.offset as usize;
    let limit = query.limit as usize;
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    let items = visible[start..end]
        .iter()
        .map(|index| asset_to_dto(&assets[*index]))
        .collect();
    Ok(WallPageDto {
        items,
        total: u32::try_from(total).unwrap_or(u32::MAX),
        has_more: end < total,
        revision,
    })
}

/// 状态栏轻量快照：只读取计数、扫描进度与撤销栈，不克隆 `Vec<Asset>`。
pub fn get_status_bar_snapshot() -> Result<StatusBarSnapshotDto> {
    let rt = runtime()?;
    let (
        total,
        tagged,
        untagged,
        failed,
        damaged,
        shared_revision,
        asset_count,
        scanning,
        status_text,
        scan_phase,
        processed,
        scan_total,
        scan_summary_files,
        last_error,
    ) = {
        let shared = rt
            .state
            .shared
            .lock()
            .map_err(|_| anyhow!("library state lock poisoned"))?;
        let counts = shared.counts.view();
        let asset_count = shared
            .assets
            .read()
            .map_err(|_| anyhow!("asset list lock poisoned"))?
            .len();
        (
            counts.total,
            counts.tagged,
            counts.untagged,
            counts.failed,
            counts.damaged,
            shared.revision,
            asset_count,
            shared.scanning,
            shared.status.text().to_string(),
            shared.scan_progress.phase,
            shared.scan_progress.done,
            shared.scan_progress.total,
            shared
                .scan_summary
                .as_ref()
                .map(|summary| u64::try_from(summary.files).unwrap_or(u64::MAX)),
            shared.error.clone(),
        )
    };
    let processed_u64 = u64::try_from(processed).unwrap_or(u64::MAX);
    let scan_total_u64 = u64::try_from(scan_total).unwrap_or(u64::MAX);
    let discovered = scan_summary_files
        .unwrap_or(scan_total_u64)
        .max(scan_total_u64);
    let pending_restore_hint = kanalib_core::backup::pending_restore(&rt.state.data_dir())
        .map(|pending| format!("重启后将应用备份：{}", pending.candidate.display()));
    Ok(StatusBarSnapshotDto {
        total: u32::try_from(total).unwrap_or(u32::MAX),
        tagged: u32::try_from(tagged).unwrap_or(u32::MAX),
        untagged: u32::try_from(untagged).unwrap_or(u32::MAX),
        failed: u32::try_from(failed).unwrap_or(u32::MAX),
        damaged: u32::try_from(damaged).unwrap_or(u32::MAX),
        scanning,
        phase: phase_key(scan_phase).to_string(),
        discovered,
        processed: processed_u64,
        scan_total: scan_total_u64,
        status_text,
        undo_depth: u32::try_from(rt.state.undo_depth()).unwrap_or(u32::MAX),
        undo_label: rt.state.peek_undo_label(),
        last_error,
        pending_restore_hint,
        revision: rt.observe_revision(shared_revision, asset_count, scanning, processed),
    })
}

pub fn get_item_detail(path: String) -> Result<Option<WallItemDto>> {
    let rt = runtime()?;
    let target = PathBuf::from(path);
    let shared = rt
        .state
        .shared
        .lock()
        .map_err(|_| anyhow!("library state lock poisoned"))?;
    let assets = shared
        .assets
        .read()
        .map_err(|_| anyhow!("asset list lock poisoned"))?;
    Ok(assets
        .iter()
        .find(|asset| asset.path == target)
        .map(asset_to_dto))
}

pub fn get_scan_status() -> Result<ScanStatusDto> {
    let rt = runtime()?;
    let status = status_snapshot(&rt.state)?;
    Ok(scan_status_for(&rt, &status))
}

pub fn reload_rules(rules_file: Option<String>) -> Result<LibrarySummaryDto> {
    let rt = runtime()?;
    let rules = load_rules(rules_file.as_deref())?;
    {
        let mut guard = rt
            .rules
            .write()
            .map_err(|_| anyhow!("rules lock poisoned"))?;
        *guard = rules;
    }
    rt.rules_generation.fetch_add(1, AtomicOrdering::SeqCst);
    log::info!("kanalib-ffi rules reloaded");
    rt.bump_revision();
    rt.invalidate_summary_cache();
    summary_for(&rt)
}

pub fn shutdown_library() -> Result<()> {
    let rt = {
        let mut slot = lock_runtime_slot()?;
        slot.take()
    };
    if let Some(rt) = rt {
        rt.stop_tagger_supervisor()?;
        rt.state.stop();
        rt.state.stop_watching();
    }
    Ok(())
}

/// 显式启动本机打标托管器；返回 true 表示本次新启动，false 表示已在运行。
pub fn start_tagger_supervisor() -> Result<bool> {
    let rt = runtime()?;
    let mut supervisor = rt
        .tagger_supervisor
        .lock()
        .map_err(|_| anyhow!("tagger supervisor lock poisoned"))?;
    if supervisor.is_some() {
        return Ok(false);
    }
    *supervisor = Some(TaggerSupervisor::start());
    Ok(true)
}

/// 停止并回收本机打标子进程；重复调用是安全的。
pub fn stop_tagger_supervisor() -> Result<()> {
    let rt = runtime()?;
    rt.stop_tagger_supervisor()
}

fn tagger_phase_key(phase: TaggerPhase) -> &'static str {
    match phase {
        TaggerPhase::Stopped => "stopped",
        TaggerPhase::Starting => "starting",
        TaggerPhase::Ready => "ready",
        TaggerPhase::Backoff => "backoff",
        TaggerPhase::Stopping => "stopping",
    }
}

/// 探测本机打标服务；不启动托管器，只读取当前托管阶段与 `/health`。
pub fn probe_local_tagger() -> Result<LocalTaggerHealthDto> {
    let status = tagger_supervisor_status();
    let phase = tagger_phase_key(status.phase);
    match status.phase {
        TaggerPhase::Starting => {
            return Ok(LocalTaggerHealthDto {
                running: true,
                status: phase.to_string(),
                detail: "进程已启动，等待健康检查".to_string(),
                ..LocalTaggerHealthDto::default()
            });
        }
        TaggerPhase::Backoff => {
            let error = status
                .last_error
                .unwrap_or_else(|| "打标服务启动失败".to_string());
            return Ok(LocalTaggerHealthDto {
                running: false,
                status: phase.to_string(),
                detail: format!("{error}（{}s 后重试）", status.backoff_secs),
                ..LocalTaggerHealthDto::default()
            });
        }
        _ => {}
    }
    match tagger_service_health() {
        Ok(health) => Ok(LocalTaggerHealthDto {
            running: true,
            status: "ready".to_string(),
            device: health.device,
            class_count: u32::try_from(health.classes).unwrap_or(u32::MAX),
            detail: if health.loaded {
                "就绪".to_string()
            } else {
                "服务在线，模型空闲".to_string()
            },
        }),
        Err(error) => Ok(LocalTaggerHealthDto {
            running: false,
            status: phase.to_string(),
            detail: format!("{error:#}"),
            ..LocalTaggerHealthDto::default()
        }),
    }
}

/// 导入灯箱快照：在共享状态锁内只读计数与进度，不克隆资产列表。
pub fn get_import_lab_status() -> Result<ImportLabStatusDto> {
    let rt = runtime()?;
    let shared = rt
        .state
        .shared
        .lock()
        .map_err(|_| anyhow!("library state lock poisoned"))?;
    let progress = &shared.scan_progress;
    let summary = shared.scan_summary.as_ref();
    let source_name = progress
        .source
        .as_ref()
        .map(|source| {
            shared
                .source_aliases
                .get(source)
                .cloned()
                .unwrap_or_else(|| {
                    source
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| source.to_string_lossy().to_string())
                })
        })
        .unwrap_or_default();
    let total = u64::try_from(progress.total).unwrap_or(u64::MAX);
    let processed = u64::try_from(progress.done).unwrap_or(u64::MAX);
    let discovered = summary
        .map(|summary| u64::try_from(summary.files).unwrap_or(u64::MAX))
        .unwrap_or(total)
        .max(total);
    let count = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    Ok(ImportLabStatusDto {
        scanning: shared.scanning,
        phase: phase_key(progress.phase).to_string(),
        discovered,
        processed,
        total,
        throughput: progress.throughput,
        eta_secs: progress.eta_secs,
        source_name,
        source_index: u32::try_from(progress.source_index).unwrap_or(u32::MAX),
        source_total: u32::try_from(progress.source_total).unwrap_or(u32::MAX),
        status_text: shared.status.text().to_string(),
        has_summary: summary.is_some(),
        imported: summary.map_or(0, |summary| count(summary.imported)),
        updated: summary.map_or(0, |summary| count(summary.updated)),
        skipped: summary.map_or(0, |summary| count(summary.skipped)),
        removed: summary.map_or(0, |summary| count(summary.removed)),
        failed: summary.map_or(0, |summary| count(summary.failed)),
        elapsed_secs: summary.map_or(0.0, |summary| summary.elapsed_secs),
        cancelled: summary.is_some_and(|summary| summary.cancelled),
    })
}

/// 最近导入资产：只克隆需要的少量资产，绝不克隆整个 `assets` 向量。
pub fn get_recent_imports(limit: u32) -> Result<Vec<WallItemDto>> {
    let rt = runtime()?;
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if limit == 0 {
        return Ok(Vec::new());
    }
    let shared = rt
        .state
        .shared
        .lock()
        .map_err(|_| anyhow!("library state lock poisoned"))?;
    let imports = shared
        .scan_imports
        .iter()
        .rev()
        .take(limit)
        .cloned()
        .collect::<Vec<_>>();
    if imports.is_empty() {
        return Ok(Vec::new());
    }
    let assets = shared
        .assets
        .read()
        .map_err(|_| anyhow!("asset list lock poisoned"))?;
    let by_path = assets
        .iter()
        .map(|asset| (asset.path.as_path(), asset))
        .collect::<HashMap<_, _>>();
    Ok(imports
        .iter()
        .filter_map(|path| by_path.get(path.as_path()).map(|asset| asset_to_dto(asset)))
        .collect())
}
