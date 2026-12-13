//! Unit tests for the FFI adapter.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use kanalib_core::db::Db;
use kanalib_core::media::ContentHashes;
use kanalib_core::model::{ScanPhase, ScanSummary, TagHit};

use super::actions::{
    add_library_roots, add_tag, batch_add_tag, batch_remove_tag, batch_set_favorite,
    batch_set_star, export_assets, ffmpeg_available, get_setting, remove_library_root, remove_tag,
    set_favorite, set_setting, set_star, undo_last,
};
use super::backup::{get_data_paths, get_diagnostics_report};
use super::collections::{
    add_assets_to_collection, create_collection, delete_collection, export_collection_paths,
    get_asset_collections, list_collections, remove_assets_from_collection, rename_collection,
};
use super::dedup::{
    find_similar, get_dedup_summary, get_items_detail, list_dedup_groups, mark_dedup_group,
    preselect_dedup, preview_similar_threshold, set_dedup_keeper, set_similar_threshold,
    start_similar_scan, trash_dedup_group, trash_preselected_dedup,
};
use super::library::{
    get_import_lab_status, get_item_detail, get_library_summary, get_recent_imports,
    get_scan_status, get_status_bar_snapshot, init_library_with_data_root, query_wall,
    reload_rules, runtime, shutdown_library,
};
use super::saved_searches::{
    delete_saved_search, list_saved_searches, rename_saved_search, reorder_saved_searches,
    save_saved_search, set_saved_search_pinned, update_saved_search,
};
use super::settings::{
    add_protected_entry, get_cache_stats, get_ignore_rules, list_protected_paths,
};
use super::sources::{list_sources, set_source_alias};
use super::tagging::{
    clear_ingest_token, fetch_ingest_reviews, get_allow_cpu_tagging, get_ingest_config,
    get_pending_tag_reviews, get_tag_job_errors, get_tag_queue_status, get_tag_thresholds,
    set_allow_cpu_tagging, set_category_threshold, set_ingest_connection, set_tag_threshold,
};
use super::tags::{list_tag_vocabulary, merge_tags, rename_tag, set_tag_blocked};
use super::types::{LibrarySummaryDto, SavedSearchViewDto, WallPageDto, WallQueryDto};

static TEST_SERIAL: Mutex<()> = Mutex::new(());

struct Seed {
    name: &'static str,
    width: u32,
    height: u32,
    mtime: u64,
    group: &'static str,
    rating: &'static str,
    tags: &'static [&'static str],
    manual: &'static [&'static str],
    star: u8,
    favorite: bool,
    captured: Option<u64>,
}

const SEEDS: &[Seed] = &[
    Seed {
        name: "alpha.jpg",
        width: 800,
        height: 600,
        mtime: 100,
        group: "Portrait",
        rating: "R18",
        tags: &["sunset", "blue"],
        manual: &[],
        star: 1,
        favorite: false,
        captured: Some(111),
    },
    Seed {
        name: "beta.jpg",
        width: 1920,
        height: 1080,
        mtime: 200,
        group: "Landscape",
        rating: "ALL",
        tags: &["sunset"],
        manual: &[],
        star: 5,
        favorite: true,
        captured: None,
    },
    Seed {
        name: "gamma.jpg",
        width: 600,
        height: 1200,
        mtime: 300,
        group: "Portrait",
        rating: "R18",
        tags: &["mist"],
        manual: &[],
        star: 3,
        favorite: false,
        captured: None,
    },
    Seed {
        name: "delta.jpg",
        width: 1000,
        height: 1000,
        mtime: 50,
        group: "People",
        rating: "",
        tags: &["blue", "secret"],
        manual: &[],
        star: 0,
        favorite: true,
        captured: None,
    },
    Seed {
        name: "epsilon.jpg",
        width: 4000,
        height: 1000,
        mtime: 400,
        group: "Panorama",
        rating: "ALL",
        tags: &["sunset", "excluded_word"],
        manual: &[],
        star: 2,
        favorite: false,
        captured: None,
    },
    Seed {
        name: "zeta.jpg",
        width: 500,
        height: 1500,
        mtime: 250,
        group: "Portrait",
        rating: "R18",
        tags: &["mist"],
        manual: &["curated"],
        star: 4,
        favorite: false,
        captured: None,
    },
];

struct TestLibrary {
    _guard: MutexGuard<'static, ()>,
    root: PathBuf,
    images: PathBuf,
}

impl TestLibrary {
    fn image(&self, name: &str) -> String {
        self.images.join(name).to_string_lossy().to_string()
    }
}

impl Drop for TestLibrary {
    fn drop(&mut self) {
        let _ = shutdown_library();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn test_library(tag: &str) -> TestLibrary {
    let guard = TEST_SERIAL
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("kanalib-ffi-{}-{tag}-{stamp}", std::process::id()));
    let images = root.join("library");
    std::fs::create_dir_all(&images).expect("create library root");
    let images = std::path::absolute(&images).unwrap_or(images);
    seed_library(&root, &images).expect("seed library");
    let summary = init_library_with_data_root(root.clone(), Some(images.clone()), None)
        .expect("init library");
    assert_eq!(
        summary.total_items,
        u32::try_from(SEEDS.len()).unwrap_or_default(),
        "fixture should be fully visible before rules are loaded"
    );
    TestLibrary {
        _guard: guard,
        root,
        images,
    }
}

fn wait_for_scan_to_finish() {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        let finished = {
            let rt = runtime().expect("runtime");
            let shared = rt.state.shared.lock().expect("shared");
            !shared.scanning && shared.scan_summary.is_some()
        };
        if finished {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for scan to finish"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn seed_library(root: &Path, images: &Path) -> anyhow::Result<()> {
    let db_path = root.join(".kanalib").join("kanalib.db");
    std::fs::create_dir_all(root.join(".kanalib").join("thumbs"))?;
    let db = Db::open(&db_path)?;
    let folder = images.to_string_lossy().to_string();
    for (index, seed) in SEEDS.iter().enumerate() {
        let index = u64::try_from(index).unwrap_or_default();
        let path = images.join(seed.name);
        std::fs::write(&path, b"seed")?;
        let thumb = root
            .join(".kanalib")
            .join("thumbs")
            .join(format!("{index}-512.jpg"));
        let tile = root
            .join(".kanalib")
            .join("thumbs")
            .join(format!("{index}-512-t256.jpg"));
        std::fs::write(&thumb, b"thumb")?;
        std::fs::write(&tile, b"tile")?;
        let exact_duplicate = matches!(seed.name, "alpha.jpg" | "beta.jpg");
        let hashes = ContentHashes {
            sha1: if exact_duplicate {
                "sha1-exact".to_string()
            } else {
                format!("sha1-{index}")
            },
            blake3: format!("blake3-{index}"),
            phash: if exact_duplicate {
                0x0123_4567_89ab_cdef_u64
            } else {
                0x0123_4567_89ab_cdef_u64 ^ index
            },
            decode_ok: true,
            decode_error: None,
        };
        let mut asset = db.upsert_meta(
            &folder,
            &path,
            Some(&thumb),
            seed.width,
            seed.height,
            1000 + index,
            seed.mtime,
            &hashes,
            true,
        )?;
        asset.group = seed.group.to_string();
        asset.rating = seed.rating.to_string();
        asset.tags = seed
            .tags
            .iter()
            .map(|name| TagHit {
                tag: name.to_string(),
                category: "general".to_string(),
                score: 0.9,
                vocab_index: None,
            })
            .collect();
        db.update_tags(&asset)?;
        let paths = vec![path.clone()];
        for tag in seed.manual {
            db.add_manual_tags(&paths, tag, "manual")?;
        }
        if seed.favorite {
            db.set_favorite(&paths, true)?;
        }
        if seed.star > 0 {
            db.set_star(&paths, seed.star)?;
        }
        if let Some(captured) = seed.captured {
            db.set_exif(&path, Some(captured), "{\"camera\":\"seed\"}")?;
        }
    }
    Ok(())
}

fn base_query() -> WallQueryDto {
    WallQueryDto {
        sort: "name".to_string(),
        ascending: true,
        limit: 100,
        ..WallQueryDto::default()
    }
}

fn names(page: &WallPageDto) -> Vec<String> {
    page.items.iter().map(|item| item.title.clone()).collect()
}

fn sorted_names(names: &[&str]) -> Vec<String> {
    let mut values = names
        .iter()
        .map(|name| (*name).to_string())
        .collect::<Vec<_>>();
    values.sort();
    values
}

#[test]
fn query_wall_applies_text_tag_group_rating_and_favorite_filters() {
    let fixture = test_library("filters");
    let _ = &fixture;

    let mut query = base_query();
    query.q = Some("sunset -blue".to_string());
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["beta.jpg", "epsilon.jpg"]
    );

    let mut query = base_query();
    query.q = Some("-sunset".to_string());
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["delta.jpg", "gamma.jpg", "zeta.jpg"]
    );

    let mut query = base_query();
    query.q = Some("tag:sunset group:panorama".to_string());
    assert_eq!(names(&query_wall(query).unwrap()), vec!["epsilon.jpg"]);

    let mut query = base_query();
    query.tag = Some("SUNSET".to_string());
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["alpha.jpg", "beta.jpg", "epsilon.jpg"]
    );

    let mut query = base_query();
    query.group = Some("portrait".to_string());
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["alpha.jpg", "gamma.jpg", "zeta.jpg"]
    );

    let mut query = base_query();
    query.rating = Some("r18".to_string());
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["alpha.jpg", "gamma.jpg", "zeta.jpg"]
    );

    let mut query = base_query();
    query.favorite_only = true;
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["beta.jpg", "delta.jpg"]
    );
}

#[test]
fn query_wall_sorts_by_supported_keys() {
    let fixture = test_library("sorting");
    let _ = &fixture;

    let sorted = |sort: &str, ascending: bool, seed: i64| {
        let mut query = base_query();
        query.sort = sort.to_string();
        query.ascending = ascending;
        query.seed = seed;
        names(&query_wall(query).unwrap())
    };

    assert_eq!(
        sorted("time", true, 0),
        vec![
            "delta.jpg",
            "alpha.jpg",
            "beta.jpg",
            "zeta.jpg",
            "gamma.jpg",
            "epsilon.jpg"
        ]
    );
    assert_eq!(
        sorted("updated", true, 0),
        vec![
            "delta.jpg",
            "alpha.jpg",
            "beta.jpg",
            "zeta.jpg",
            "gamma.jpg",
            "epsilon.jpg"
        ]
    );
    assert_eq!(
        sorted("name", true, 0),
        vec![
            "alpha.jpg",
            "beta.jpg",
            "delta.jpg",
            "epsilon.jpg",
            "gamma.jpg",
            "zeta.jpg"
        ]
    );
    assert_eq!(
        sorted("stars", true, 0),
        vec![
            "delta.jpg",
            "alpha.jpg",
            "epsilon.jpg",
            "gamma.jpg",
            "zeta.jpg",
            "beta.jpg"
        ]
    );
    assert_eq!(
        sorted("resolution", true, 0),
        vec![
            "alpha.jpg",
            "gamma.jpg",
            "zeta.jpg",
            "delta.jpg",
            "beta.jpg",
            "epsilon.jpg"
        ]
    );
    assert_eq!(
        sorted("aspect", true, 0),
        vec![
            "zeta.jpg",
            "gamma.jpg",
            "delta.jpg",
            "alpha.jpg",
            "beta.jpg",
            "epsilon.jpg"
        ]
    );
    assert_eq!(
        sorted("time", false, 0),
        vec![
            "epsilon.jpg",
            "gamma.jpg",
            "zeta.jpg",
            "beta.jpg",
            "alpha.jpg",
            "delta.jpg"
        ]
    );

    let first = sorted("random", true, 42);
    assert_eq!(first, sorted("random", true, 42));
    assert_eq!(
        sorted_names(&first.iter().map(String::as_str).collect::<Vec<_>>()),
        sorted_names(&SEEDS.iter().map(|seed| seed.name).collect::<Vec<_>>())
    );
    let mut another_seed_differs = false;
    for seed in 1..=20 {
        if sorted("random", true, seed) != first {
            another_seed_differs = true;
            break;
        }
    }
    assert!(
        another_seed_differs,
        "changing the seed should change the order"
    );
}

#[test]
fn query_wall_pages_results() {
    let fixture = test_library("paging");
    let _ = &fixture;

    let mut query = base_query();
    query.limit = 2;
    let first = query_wall(query.clone()).unwrap();
    assert_eq!(names(&first), vec!["alpha.jpg", "beta.jpg"]);
    assert_eq!(first.total, 6);
    assert!(first.has_more);

    query.offset = 4;
    let last = query_wall(query.clone()).unwrap();
    assert_eq!(names(&last), vec!["gamma.jpg", "zeta.jpg"]);
    assert_eq!(last.total, 6);
    assert!(!last.has_more);

    query.offset = 6;
    let beyond = query_wall(query.clone()).unwrap();
    assert!(beyond.items.is_empty());
    assert!(!beyond.has_more);

    query.offset = 2;
    query.limit = 0;
    let empty_page = query_wall(query).unwrap();
    assert!(empty_page.items.is_empty());
    assert!(empty_page.has_more);
}

#[test]
fn rules_hide_blacklisted_tags_from_wall_and_summary() {
    let fixture = test_library("rules");
    let before = get_library_summary().unwrap();
    assert_eq!(before.total_items, 6);

    let rules_path = fixture.root.join("rules.toml");
    std::fs::write(
        &rules_path,
        "[rules]\nversion = \"ffi-test\"\n\n[rules.blacklist]\ntags = [\"secret\"]\n",
    )
    .unwrap();
    let summary: LibrarySummaryDto =
        reload_rules(Some(rules_path.to_string_lossy().to_string())).unwrap();
    assert_eq!(summary.total_items, 5);
    assert!(
        !summary
            .tag_facets
            .iter()
            .any(|facet| facet.name == "secret")
    );
    assert!(
        !summary
            .group_facets
            .iter()
            .any(|facet| facet.key == "People")
    );
    let blue = summary
        .tag_facets
        .iter()
        .find(|facet| facet.name == "blue")
        .expect("blue facet remains");
    assert_eq!(blue.count, 1);

    let page = query_wall(base_query()).unwrap();
    assert_eq!(page.total, 5);
    assert!(!page.items.iter().any(|item| item.title == "delta.jpg"));

    let mut query = base_query();
    query.q = Some("blue".to_string());
    assert_eq!(names(&query_wall(query).unwrap()), vec!["alpha.jpg"]);

    let reloaded = reload_rules(None).unwrap();
    assert_eq!(reloaded.total_items, 6);
}

#[test]
fn actions_and_undo_roundtrip_on_temp_library() {
    let fixture = test_library("actions");
    let alpha = fixture.image("alpha.jpg");
    let beta = fixture.image("beta.jpg");
    let detail = |path: &str| get_item_detail(path.to_string()).unwrap().unwrap();

    let result = set_favorite(vec![alpha.clone()], true).unwrap();
    assert_eq!(result.affected, 1);
    assert!(result.can_undo);
    assert!(result.undo_label.is_some());
    assert!(detail(&alpha).favorite);
    let undo = undo_last().unwrap();
    assert_eq!(undo.affected, 1);
    assert!(!detail(&alpha).favorite);

    let result = set_star(vec![beta.clone()], 2).unwrap();
    assert_eq!(result.affected, 1);
    assert_eq!(detail(&beta).star, 2);
    assert_eq!(undo_last().unwrap().affected, 1);
    assert_eq!(detail(&beta).star, 5);

    let result = add_tag(vec![alpha.clone()], "Curated_New".to_string()).unwrap();
    assert_eq!(result.affected, 1);
    let item = detail(&alpha);
    assert!(
        item.tags
            .iter()
            .any(|tag| tag.name == "curated_new" && tag.manual)
    );
    assert_eq!(undo_last().unwrap().affected, 1);
    assert!(
        !detail(&alpha)
            .tags
            .iter()
            .any(|tag| tag.name == "curated_new")
    );

    let result = remove_tag(vec![alpha.clone()], "sunset".to_string()).unwrap();
    assert_eq!(result.affected, 1);
    assert!(!detail(&alpha).tags.iter().any(|tag| tag.name == "sunset"));
    assert_eq!(undo_last().unwrap().affected, 1);
    let item = detail(&alpha);
    assert!(
        item.tags
            .iter()
            .any(|tag| tag.name == "sunset" && !tag.manual)
    );

    assert_eq!(get_setting("theme".to_string()).unwrap(), None);
    set_setting("theme".to_string(), "dark".to_string()).unwrap();
    assert_eq!(
        get_setting("theme".to_string()).unwrap(),
        Some("dark".to_string())
    );
}

#[test]
fn observe_revision_advances_on_every_scan_transition() {
    let fixture = test_library("revision-transitions");
    let _ = &fixture;
    let rt = runtime().expect("runtime");

    let mut previous = rt.observe_revision(7, 6, false, 0);
    for scanning in [true, false] {
        let next = rt.observe_revision(7, 6, scanning, 0);
        assert!(
            next > previous,
            "revision must advance when scanning changes to {scanning}"
        );
        previous = next;
    }

    let unchanged = rt.observe_revision(7, 6, false, 0);
    assert_eq!(unchanged, previous, "identical snapshots must not advance");
}

#[test]
fn set_setting_does_not_bump_revision() {
    let fixture = test_library("settings-revision");
    let _ = &fixture;

    let baseline = get_library_summary().expect("summary").revision;
    let stable = get_library_summary().expect("summary").revision;
    assert_eq!(baseline, stable);

    set_setting("desktop.window.bounds".to_string(), "{}".to_string()).expect("persist setting");

    let after = get_library_summary().expect("summary").revision;
    assert_eq!(
        after, baseline,
        "settings persistence must not trigger a wall reload"
    );
}

#[test]
fn scan_status_reads_progress_without_asset_snapshot() {
    let fixture = test_library("scan-status");
    let _ = &fixture;

    let summary = get_library_summary().expect("summary");
    let status = get_scan_status().expect("scan status");
    assert_eq!(status.revision, summary.revision);
    assert_eq!(status.status_text, summary.status_text);
    assert_eq!(status.scanning, summary.scanning);
    assert!(!status.phase.is_empty());

    let cached = get_scan_status().expect("scan status again");
    assert_eq!(status, cached);
}

#[test]
fn summary_cache_refreshes_on_revision_and_rules_generation() {
    let fixture = test_library("summary-cache");
    let first = get_library_summary().expect("summary");
    let second = get_library_summary().expect("cached summary");
    assert_eq!(first, second);

    let alpha = fixture.image("alpha.jpg");
    set_favorite(vec![alpha], true).expect("favorite alpha");
    let updated = get_library_summary().expect("updated summary");
    assert_eq!(updated.favorite_count, first.favorite_count + 1);
    assert!(updated.revision > first.revision);

    let rules_path = fixture.root.join("rules.toml");
    std::fs::write(
        &rules_path,
        "[rules]\nversion = \"summary-cache\"\n\n[rules.blacklist]\ntags = [\"secret\"]\n",
    )
    .expect("write rules");
    let reloaded =
        reload_rules(Some(rules_path.to_string_lossy().to_string())).expect("reload rules");
    assert_eq!(reloaded.total_items, 5);
    let after_reload = get_library_summary().expect("summary after rules reload");
    assert_eq!(after_reload, reloaded);
}

#[test]
fn paginated_query_matches_full_result_exactly() {
    let fixture = test_library("paged-equality");
    let _ = &fixture;

    let full = query_wall(base_query()).expect("full page");
    assert_eq!(query_wall(base_query()).expect("repeat full page"), full);

    for page_size in [1_u32, 2, 4, 7] {
        let mut combined = Vec::new();
        let mut offset = 0_u32;
        loop {
            let mut query = base_query();
            query.offset = offset;
            query.limit = page_size;
            let page = query_wall(query).expect("paged query");
            assert_eq!(page.total, full.total);
            combined.extend(page.items);
            if !page.has_more {
                break;
            }
            offset = offset.saturating_add(page_size);
        }
        assert_eq!(combined, full.items, "page size {page_size}");
    }
}

#[test]
fn status_bar_snapshot_reads_shared_counts() {
    let _fixture = test_library("status-bar");

    let status = get_status_bar_snapshot().expect("status bar snapshot");
    assert_eq!(status.total, 6);
    assert_eq!(status.tagged + status.untagged, status.total);
    assert_eq!(status.failed, 0);
    assert_eq!(status.damaged, 0);
    assert!(!status.scanning);
    assert!(!status.phase.is_empty());
    assert_eq!(status.undo_depth, 0);
    assert!(status.undo_label.is_none());
    assert!(status.last_error.is_none());
    assert!(status.pending_restore_hint.is_none());
    assert!(status.revision > 0);
}

#[test]
fn query_wall_uses_fts_text_and_filter_kind() {
    let fixture = test_library("fts-filter");
    let _ = &fixture;

    let mut query = base_query();
    query.q = Some("sunset".to_string());
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["alpha.jpg", "beta.jpg", "epsilon.jpg"]
    );

    let mut query = base_query();
    query.q = Some("sunset -blue".to_string());
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["beta.jpg", "epsilon.jpg"]
    );

    let rt = runtime().expect("runtime");
    {
        let shared = rt.state.shared.lock().expect("shared");
        let mut assets = shared.assets.write().expect("assets");
        let zeta = assets
            .iter_mut()
            .find(|asset| asset.title() == "zeta.jpg")
            .expect("zeta asset");
        zeta.tagged = false;
    }

    let mut query = base_query();
    query.filter_kind = Some("untagged".to_string());
    assert_eq!(names(&query_wall(query).unwrap()), vec!["zeta.jpg"]);

    let mut query = base_query();
    query.filter_kind = Some("damaged".to_string());
    assert!(query_wall(query).unwrap().items.is_empty());
}

#[test]
fn query_wall_resolves_tag_aliases() {
    let _fixture = test_library("tag-aliases");
    let rt = runtime().expect("runtime");
    let merged = rt
        .state
        .merge_tags("blue", "azure")
        .expect("merge blue into azure");
    assert!(merged > 0, "fixture should contain blue tags");
    rt.bump_revision();

    let mut query = base_query();
    query.tag = Some("blue".to_string());
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["alpha.jpg", "delta.jpg"]
    );

    let mut query = base_query();
    query.q = Some("tag:blue".to_string());
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["alpha.jpg", "delta.jpg"]
    );

    let mut query = base_query();
    query.q = Some("blue".to_string());
    assert_eq!(
        names(&query_wall(query).unwrap()),
        vec!["alpha.jpg", "delta.jpg"]
    );
}

#[test]
fn saved_search_crud_roundtrip() {
    let _fixture = test_library("saved-searches");
    assert!(list_saved_searches().expect("empty list").is_empty());

    let saved = save_saved_search(
        "Favorites".to_string(),
        "favorites".to_string(),
        None,
        String::new(),
        None,
    )
    .expect("save saved search");
    assert_eq!(saved.name, "Favorites");
    assert_eq!(saved.filter_kind, "favorites");
    assert_eq!(list_saved_searches().expect("list").len(), 1);

    let view = SavedSearchViewDto {
        sort_key: "time".to_string(),
        sort_ascending: false,
        view_mode: "grid".to_string(),
        pane_mode: "single".to_string(),
        show_sidebar: false,
        show_extensions: true,
    };
    let updated = update_saved_search(
        saved.id,
        "tag".to_string(),
        Some("sunset".to_string()),
        "tag:sunset".to_string(),
        Some(view.clone()),
    )
    .expect("update saved search");
    assert_eq!(updated.filter_kind, "tag");
    assert_eq!(updated.filter_value.as_deref(), Some("sunset"));
    assert_eq!(updated.view, view);

    let renamed = rename_saved_search(saved.id, "Top sunset".to_string()).expect("rename");
    assert_eq!(renamed.name, "Top sunset");
    let pinned = set_saved_search_pinned(saved.id, true).expect("pin");
    assert!(pinned.pinned);
    reorder_saved_searches(vec![saved.id]).expect("reorder");
    delete_saved_search(saved.id).expect("delete");
    assert!(list_saved_searches().expect("list after delete").is_empty());
}

#[test]
fn sources_cache_ignore_protected_paths_and_diagnostics_are_exposed() {
    let fixture = test_library("settings-ffi");
    let root = fixture.images.to_string_lossy().to_string();

    let sources = list_sources().expect("sources");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].kind, "local");
    assert_eq!(sources[0].id, None);
    assert!(!sources[0].has_api_key);
    assert!(!sources[0].read_only);

    set_source_alias(root, "My Library".to_string()).expect("set alias");
    let sources = list_sources().expect("sources after alias");
    assert_eq!(sources[0].alias.as_deref(), Some("My Library"));

    let cache = get_cache_stats().expect("cache stats");
    assert!(cache.files > 0);

    let rules = get_ignore_rules().expect("ignore rules");
    assert!(rules.paths.is_empty());
    assert!(rules.sha1.is_empty());
    assert!(rules.globs.is_empty());
    assert!(list_protected_paths().expect("protected paths").is_empty());

    let paths = get_data_paths().expect("data paths");
    let data_dir = fixture.root.join(".kanalib");
    assert_eq!(PathBuf::from(&paths.data_dir), data_dir);
    assert_eq!(PathBuf::from(&paths.db_path), data_dir.join("kanalib.db"));

    let report = get_diagnostics_report().expect("diagnostics report");
    assert!(report.contains("Kanalib"));
    assert!(report.contains("数据目录"));
}

#[test]
fn add_library_roots_updates_sources_without_restart() {
    let fixture = test_library("add-root-source");
    let extra = fixture.root.join("second-library");
    std::fs::create_dir_all(&extra).expect("create second library");
    let extra = std::path::absolute(&extra).unwrap_or(extra);
    let locator = extra.to_string_lossy().to_string();

    let result = add_library_roots(vec![locator.clone()]).expect("add library root");
    assert_eq!(result.affected, 1);

    let sources = list_sources().expect("sources after add");
    assert_eq!(sources.len(), 2);
    assert!(
        sources
            .iter()
            .any(|source| source.kind == "local" && source.locator == locator),
        "new local root must be visible without restarting AppState"
    );
    wait_for_scan_to_finish();
}

#[test]
fn remove_library_root_updates_sources_without_restart() {
    let fixture = test_library("remove-root-source");
    let root = fixture.images.to_string_lossy().to_string();

    remove_library_root(root.clone()).expect("remove library root");

    let sources = list_sources().expect("sources after remove");
    assert!(
        sources.iter().all(|source| source.locator != root),
        "removed local root must disappear without restarting AppState"
    );
    assert!(sources.is_empty());
}

#[test]
fn readding_existing_root_after_stopped_scan_restarts_scan() {
    let fixture = test_library("readd-root-scan");
    let root = fixture.images.to_string_lossy().to_string();
    {
        let rt = runtime().expect("runtime");
        rt.state.start_scan();
        rt.state.stop();
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        let stopped = {
            let rt = runtime().expect("runtime");
            let shared = rt.state.shared.lock().expect("shared");
            !shared.scanning
        };
        if stopped {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for scan to stop"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    {
        let rt = runtime().expect("runtime");
        let mut shared = rt.state.shared.lock().expect("shared");
        shared.scan_summary = None;
    }

    let result = add_library_roots(vec![root.clone()]).expect("re-add existing root");
    assert_eq!(result.affected, 0);
    wait_for_scan_to_finish();

    let sources = list_sources().expect("sources after re-add");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].locator, root);
}

#[test]
fn collection_crud_assets_query_and_export_roundtrip() {
    let fixture = test_library("collections");
    let alpha = fixture.image("alpha.jpg");
    let beta = fixture.image("beta.jpg");

    assert!(list_collections().expect("empty collections").is_empty());

    let album = create_collection("旅行".to_string()).expect("create collection");
    assert_eq!(album.id, 1);
    assert_eq!(album.name, "旅行");
    assert_eq!(album.count, 0);
    assert!(album.cover_path.is_none());

    let added =
        add_assets_to_collection(album.id, vec![beta.clone(), alpha.clone()]).expect("add assets");
    assert_eq!(added, 2);

    let listed = list_collections().expect("list collections");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].count, 2);
    assert_eq!(listed[0].cover_path.as_deref(), Some(alpha.as_str()));
    assert!(
        listed[0]
            .cover_thumb_256
            .as_deref()
            .is_some_and(|path| path.ends_with("-t256.jpg"))
    );
    assert!(
        listed[0]
            .cover_thumb_512
            .as_deref()
            .is_some_and(|path| path.ends_with("-512.jpg"))
    );

    assert_eq!(
        get_asset_collections(alpha.clone()).expect("asset collections"),
        vec![album.id]
    );

    let mut query = base_query();
    query.collection_id = Some(album.id);
    let page = query_wall(query).expect("collection wall");
    assert_eq!(page.total, 2);
    assert_eq!(names(&page), vec!["alpha.jpg", "beta.jpg"]);

    let export = fixture.root.join("album-paths.txt");
    let written = export_collection_paths(album.id, export.to_string_lossy().to_string())
        .expect("export collection paths");
    assert_eq!(written, 2);
    let content = std::fs::read_to_string(&export).expect("read album export");
    let lines = content.lines().collect::<Vec<_>>();
    assert_eq!(lines, vec![alpha.as_str(), beta.as_str()]);

    let removed =
        remove_assets_from_collection(album.id, vec![alpha.clone()]).expect("remove asset");
    assert_eq!(removed, 1);
    assert!(
        get_asset_collections(alpha.clone())
            .expect("alpha collections")
            .is_empty()
    );
    assert_eq!(list_collections().expect("collection count")[0].count, 1);

    rename_collection(album.id, "旅行 2026".to_string()).expect("rename collection");
    assert_eq!(
        list_collections().expect("renamed collection")[0].name,
        "旅行 2026"
    );

    delete_collection(album.id).expect("delete collection");
    assert!(
        list_collections()
            .expect("collections after delete")
            .is_empty()
    );
    assert!(
        get_asset_collections(beta)
            .expect("beta collections after delete")
            .is_empty()
    );
}

#[test]
fn batch_actions_create_one_undo_entry_each() {
    let fixture = test_library("batch-actions");
    let alpha = fixture.image("alpha.jpg");
    let beta = fixture.image("beta.jpg");
    let gamma = fixture.image("gamma.jpg");
    let detail = |path: &str| get_item_detail(path.to_string()).unwrap().unwrap();

    let affected =
        batch_set_favorite(vec![alpha.clone(), gamma.clone()], true).expect("batch favorite");
    assert_eq!(affected, 2);
    assert!(detail(&alpha).favorite);
    assert!(detail(&gamma).favorite);
    assert_eq!(get_status_bar_snapshot().unwrap().undo_depth, 1);
    assert_eq!(undo_last().unwrap().affected, 2);
    assert!(!detail(&alpha).favorite);
    assert!(!detail(&gamma).favorite);

    let affected = batch_set_star(vec![alpha.clone(), beta.clone()], 4).expect("batch star");
    assert_eq!(affected, 2);
    assert_eq!(detail(&alpha).star, 4);
    assert_eq!(detail(&beta).star, 4);
    assert_eq!(get_status_bar_snapshot().unwrap().undo_depth, 1);
    assert_eq!(undo_last().unwrap().affected, 2);
    assert_eq!(detail(&alpha).star, 1);
    assert_eq!(detail(&beta).star, 5);

    let affected = batch_add_tag(vec![alpha.clone(), beta.clone()], "Batch_New".to_string())
        .expect("batch tag");
    assert_eq!(affected, 2);
    for path in [&alpha, &beta] {
        assert!(
            detail(path)
                .tags
                .iter()
                .any(|tag| tag.name == "batch_new" && tag.manual)
        );
    }
    assert_eq!(get_status_bar_snapshot().unwrap().undo_depth, 1);
    assert_eq!(undo_last().unwrap().affected, 2);
    for path in [&alpha, &beta] {
        assert!(!detail(path).tags.iter().any(|tag| tag.name == "batch_new"));
    }

    let affected = batch_remove_tag(vec![alpha.clone(), beta.clone()], "sunset".to_string())
        .expect("batch remove tag");
    assert_eq!(affected, 2);
    for path in [&alpha, &beta] {
        assert!(!detail(path).tags.iter().any(|tag| tag.name == "sunset"));
    }
    assert_eq!(get_status_bar_snapshot().unwrap().undo_depth, 1);
    assert_eq!(undo_last().unwrap().affected, 2);
    for path in [&alpha, &beta] {
        assert!(
            detail(path)
                .tags
                .iter()
                .any(|tag| tag.name == "sunset" && !tag.manual)
        );
    }
}

#[test]
fn export_assets_writes_csv_and_json_in_requested_order() {
    let fixture = test_library("export-assets");
    let alpha = fixture.image("alpha.jpg");
    let beta = fixture.image("beta.jpg");
    let paths = vec![beta.clone(), alpha.clone()];

    let csv_path = fixture.root.join("assets.csv");
    let written = export_assets(
        paths.clone(),
        "CSV".to_string(),
        csv_path.to_string_lossy().to_string(),
    )
    .expect("export csv");
    assert_eq!(written, 2);
    let csv = std::fs::read_to_string(&csv_path).expect("read csv");
    let lines = csv.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("path,name,"));
    assert!(lines[1].contains("beta.jpg"));
    assert!(lines[2].contains("alpha.jpg"));

    let json_path = fixture.root.join("assets.json");
    let written = export_assets(
        paths,
        "json".to_string(),
        json_path.to_string_lossy().to_string(),
    )
    .expect("export json");
    assert_eq!(written, 2);
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).expect("read json"))
            .expect("parse json");
    let rows = json.as_array().expect("json rows");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["name"], "beta.jpg");
    assert_eq!(rows[1]["name"], "alpha.jpg");

    assert!(
        export_assets(
            vec![alpha],
            "toml".to_string(),
            fixture.root.join("bad.toml").to_string_lossy().to_string(),
        )
        .is_err()
    );
}

#[test]
fn ffmpeg_available_matches_core_probe() {
    assert_eq!(ffmpeg_available(), kanalib_core::ffmpeg::available());
}

fn wait_for_similar_scan() -> super::types::DedupSummaryDto {
    for _ in 0..250 {
        let summary = get_dedup_summary("similar".to_string()).expect("similar summary");
        if !summary.similar_scanning {
            return summary;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("similar scan did not finish in time");
}

#[test]
fn dedup_summary_and_groups_cover_exact_and_similar() {
    let fixture = test_library("dedup-summary");

    let exact = get_dedup_summary("exact".to_string()).expect("exact summary");
    assert_eq!(exact.kind, "exact");
    assert_eq!(exact.group_count, 1);
    assert_eq!(exact.item_count, 2);
    assert_eq!(exact.pending_count, 1);
    assert_eq!(exact.ignored_count, 0);
    assert_eq!(exact.done_count, 0);
    assert_eq!(exact.preselected_count, 1);
    assert_eq!(exact.reclaimable_bytes, 1001);

    let groups = list_dedup_groups(
        "exact".to_string(),
        String::new(),
        "all".to_string(),
        "default".to_string(),
    )
    .expect("exact groups");
    assert_eq!(groups.len(), 1);
    let group = &groups[0];
    assert_eq!(group.group_key, "sha1-exact");
    assert_eq!(group.kind, "exact");
    assert_eq!(group.status, "pending");
    assert_eq!(group.items.len(), 2);
    assert_eq!(group.items.iter().filter(|item| item.is_keeper).count(), 1);
    assert!(group.items.iter().all(|item| item.distance == 0));
    assert!(group.items.iter().all(|item| !item.is_protected));
    assert_eq!(
        group.keeper_path.as_deref(),
        Some(fixture.image("alpha.jpg").as_str())
    );

    start_similar_scan().expect("start similar scan");
    let similar = wait_for_similar_scan();
    assert_eq!(similar.kind, "similar");
    assert_eq!(similar.group_count, 1);
    assert_eq!(similar.item_count, 6);
    assert_eq!(similar.pending_count, 1);
    assert_eq!(similar.similar_threshold, 10);
    assert!(similar.similar_progress_text.is_empty());

    let similar_groups = list_dedup_groups(
        "similar".to_string(),
        String::new(),
        "all".to_string(),
        "-reclaim".to_string(),
    )
    .expect("similar groups");
    assert_eq!(similar_groups.len(), 1);
    assert_eq!(similar_groups[0].items.len(), 6);
    assert!(similar_groups[0].group_key.starts_with("sim:"));
    assert_eq!(
        similar_groups[0]
            .items
            .iter()
            .filter(|item| item.is_keeper)
            .count(),
        1
    );
    assert!(similar_groups[0].items.iter().any(|item| item.distance > 0));
}

#[test]
fn dedup_mutations_update_keeper_status_and_preselection() {
    let _fixture = test_library("dedup-mutations");
    let groups = list_dedup_groups(
        "exact".to_string(),
        "name:alpha".to_string(),
        "pending".to_string(),
        "name".to_string(),
    )
    .expect("exact groups");
    assert_eq!(groups.len(), 1);
    let key = groups[0].group_key.clone();
    let keeper = groups[0]
        .items
        .iter()
        .find(|item| item.is_keeper)
        .expect("suggested keeper")
        .item
        .path
        .clone();
    let replacement = groups[0]
        .items
        .iter()
        .find(|item| !item.is_keeper)
        .expect("duplicate copy")
        .item
        .path
        .clone();
    assert_ne!(keeper, replacement);

    set_dedup_keeper("exact".to_string(), key.clone(), replacement.clone()).expect("set keeper");
    let groups = list_dedup_groups(
        "exact".to_string(),
        String::new(),
        "all".to_string(),
        "name".to_string(),
    )
    .expect("groups after keeper");
    assert_eq!(groups[0].keeper_path.as_deref(), Some(replacement.as_str()));
    assert!(
        groups[0]
            .items
            .iter()
            .any(|item| item.item.path == replacement && item.is_keeper)
    );
    assert_eq!(
        get_dedup_summary("exact".to_string())
            .expect("summary after keeper")
            .preselected_count,
        0
    );

    mark_dedup_group("exact".to_string(), key.clone(), "ignored".to_string())
        .expect("mark ignored");
    let ignored = list_dedup_groups(
        "exact".to_string(),
        String::new(),
        "ignored".to_string(),
        "default".to_string(),
    )
    .expect("ignored groups");
    assert_eq!(ignored.len(), 1);
    assert_eq!(ignored[0].status, "ignored");
    let summary = get_dedup_summary("exact".to_string()).expect("ignored summary");
    assert_eq!(summary.pending_count, 0);
    assert_eq!(summary.ignored_count, 1);
    assert_eq!(summary.reclaimable_bytes, 0);

    mark_dedup_group("exact".to_string(), key.clone(), "pending".to_string())
        .expect("reopen group");
    assert_eq!(preselect_dedup("exact".to_string()).expect("preselect"), 1);
    let summary = get_dedup_summary("exact".to_string()).expect("preselected summary");
    assert_eq!(summary.pending_count, 1);
    assert_eq!(summary.preselected_count, 1);

    mark_dedup_group("exact".to_string(), key, "done".to_string()).expect("mark done");
    assert_eq!(
        preselect_dedup("exact".to_string()).expect("preselect done"),
        0
    );
    let summary = get_dedup_summary("exact".to_string()).expect("done summary");
    assert_eq!(summary.done_count, 1);
    assert_eq!(summary.pending_count, 0);
}

#[test]
fn similar_preview_threshold_find_and_threshold_updates() {
    let fixture = test_library("dedup-similar-api");
    let alpha = fixture.image("alpha.jpg");

    let preview = preview_similar_threshold(10).expect("preview similar");
    assert_eq!(preview.threshold, 10);
    assert_eq!(preview.group_count, 1);
    assert_eq!(preview.item_count, 6);
    assert!(preview.reclaimable_bytes > 0);

    let strict = preview_similar_threshold(0).expect("strict preview");
    assert_eq!(strict.threshold, 0);
    assert_eq!(strict.group_count, 0);
    assert_eq!(strict.item_count, 0);
    assert_eq!(strict.reclaimable_bytes, 0);

    set_similar_threshold(6).expect("set threshold");
    assert_eq!(
        get_dedup_summary("similar".to_string())
            .expect("threshold summary")
            .similar_threshold,
        6
    );
    set_similar_threshold(99).expect("clamped threshold");
    assert_eq!(
        get_dedup_summary("similar".to_string())
            .expect("clamped summary")
            .similar_threshold,
        32
    );

    let hits = find_similar(alpha.clone(), 0, 10).expect("find similar");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].item.path, fixture.image("beta.jpg"));
    assert_eq!(hits[0].distance, 0);
    assert_eq!(
        find_similar(alpha.clone(), 0, 1)
            .expect("limited hits")
            .len(),
        1
    );
    assert!(find_similar(fixture.image("missing.jpg"), 0, 10).is_err());
}

#[test]
fn get_items_detail_returns_requested_order_and_skips_missing() {
    let fixture = test_library("dedup-batch-detail");
    let zeta = fixture.image("zeta.jpg");
    let alpha = fixture.image("alpha.jpg");
    let items = get_items_detail(vec![
        zeta.clone(),
        fixture.image("missing.jpg"),
        alpha.clone(),
        zeta.clone(),
    ])
    .expect("batch detail");
    assert_eq!(
        items
            .iter()
            .map(|item| item.path.clone())
            .collect::<Vec<_>>(),
        vec![zeta, alpha]
    );
    assert!(
        get_items_detail(Vec::new())
            .expect("empty detail")
            .is_empty()
    );
}

#[test]
fn protected_paths_block_single_and_batch_trash() {
    let fixture = test_library("dedup-protected-trash");
    let alpha = fixture.image("alpha.jpg");
    let beta = fixture.image("beta.jpg");
    let preview = add_protected_entry("*beta.jpg".to_string()).expect("protect beta");
    assert_eq!(preview.matched, 1);

    let groups = list_dedup_groups(
        "exact".to_string(),
        String::new(),
        "all".to_string(),
        "default".to_string(),
    )
    .expect("protected groups");
    assert_eq!(groups.len(), 1);
    let group = &groups[0];
    let key = group.group_key.clone();
    assert_eq!(group.keeper_path.as_deref(), Some(beta.as_str()));
    assert!(
        group
            .items
            .iter()
            .any(|item| item.item.path == beta && item.is_protected && item.is_keeper)
    );

    set_dedup_keeper("exact".to_string(), key.clone(), alpha.clone())
        .expect("force unprotected keeper");
    let groups = list_dedup_groups(
        "exact".to_string(),
        String::new(),
        "all".to_string(),
        "default".to_string(),
    )
    .expect("groups after keeper");
    assert_eq!(groups[0].keeper_path.as_deref(), Some(alpha.as_str()));
    assert!(
        groups[0]
            .items
            .iter()
            .any(|item| item.item.path == beta && item.is_protected && !item.is_keeper)
    );

    let error = trash_dedup_group("exact".to_string(), key).expect_err("protected trash");
    assert!(format!("{error:#}").contains("受保护"), "{error:#}");
    assert!(Path::new(&alpha).exists());
    assert!(Path::new(&beta).exists());

    let moved = trash_preselected_dedup("exact".to_string()).expect("batch protected skip");
    assert_eq!(moved, 0);
    assert!(Path::new(&alpha).exists());
    assert!(Path::new(&beta).exists());
}

#[test]
fn tag_vocabulary_block_rename_and_merge_update_summary() {
    let _fixture = test_library("tag-vocabulary");

    let vocabulary = list_tag_vocabulary().expect("tag vocabulary");
    let blue = vocabulary
        .iter()
        .find(|tag| tag.name == "blue")
        .expect("blue tag");
    assert_eq!(blue.count, 2);
    assert_eq!(blue.manual_count, 0);
    assert!(!blue.blocked);

    set_tag_blocked("blue".to_string(), true).expect("block blue");
    assert!(
        list_tag_vocabulary()
            .expect("blocked vocabulary")
            .iter()
            .find(|tag| tag.name == "blue")
            .expect("blocked blue")
            .blocked
    );
    set_tag_blocked("blue".to_string(), false).expect("unblock blue");

    assert_eq!(
        rename_tag("blue".to_string(), "cobalt".to_string()).expect("rename blue"),
        2
    );
    let vocabulary = list_tag_vocabulary().expect("renamed vocabulary");
    assert!(!vocabulary.iter().any(|tag| tag.name == "blue"));
    let cobalt = vocabulary
        .iter()
        .find(|tag| tag.name == "cobalt")
        .expect("cobalt tag");
    assert_eq!(cobalt.count, 2);
    let summary = get_library_summary().expect("summary after rename");
    assert!(
        summary.tag_facets.iter().any(|tag| tag.name == "cobalt"),
        "summary cache must be invalidated after rename"
    );

    assert_eq!(
        merge_tags("cobalt".to_string(), "azure".to_string()).expect("merge cobalt"),
        2
    );
    let vocabulary = list_tag_vocabulary().expect("merged vocabulary");
    assert!(!vocabulary.iter().any(|tag| tag.name == "cobalt"));
    assert_eq!(
        vocabulary
            .iter()
            .find(|tag| tag.name == "azure")
            .expect("azure tag")
            .count,
        2
    );
    let summary = get_library_summary().expect("summary after merge");
    assert!(summary.tag_facets.iter().any(|tag| tag.name == "azure"));
    assert!(!summary.tag_facets.iter().any(|tag| tag.name == "cobalt"));
}

#[test]
fn tag_queue_cpu_thresholds_and_pending_reviews_roundtrip() {
    let _fixture = test_library("tag-settings");

    let queue = get_tag_queue_status().expect("tag queue status");
    assert!(!queue.paused);
    assert!(!queue.cancelling);
    assert_eq!(queue.pending, 0);
    assert_eq!(queue.running, 0);
    assert_eq!(queue.error, 0);
    assert!(get_tag_job_errors(10).expect("tag job errors").is_empty());

    assert!(!get_allow_cpu_tagging().expect("cpu default"));
    set_allow_cpu_tagging(true).expect("allow cpu");
    assert!(get_allow_cpu_tagging().expect("cpu allowed"));
    set_allow_cpu_tagging(false).expect("disallow cpu");
    assert!(!get_allow_cpu_tagging().expect("cpu disallowed"));

    let thresholds = get_tag_thresholds().expect("tag thresholds");
    let general = thresholds
        .categories
        .iter()
        .find(|entry| entry.name == "general")
        .expect("general threshold");
    assert!((general.threshold - 0.17).abs() < 0.0001);

    set_category_threshold("general".to_string(), 0.5).expect("set category threshold");
    let thresholds = get_tag_thresholds().expect("updated thresholds");
    assert!(
        (thresholds
            .categories
            .iter()
            .find(|entry| entry.name == "general")
            .expect("general threshold")
            .threshold
            - 0.5)
            .abs()
            < 0.0001
    );

    set_tag_threshold("sunset".to_string(), Some(0.33)).expect("set tag threshold");
    let thresholds = get_tag_thresholds().expect("tag override");
    assert!(
        (thresholds
            .overrides
            .iter()
            .find(|entry| entry.name == "sunset")
            .expect("sunset override")
            .threshold
            - 0.33)
            .abs()
            < 0.0001
    );
    set_tag_threshold("sunset".to_string(), None).expect("clear tag threshold");
    assert!(
        !get_tag_thresholds()
            .expect("cleared thresholds")
            .overrides
            .iter()
            .any(|entry| entry.name == "sunset")
    );

    assert!(
        get_pending_tag_reviews(80)
            .expect("pending tag reviews")
            .is_empty()
    );
}

#[test]
fn ingest_config_never_exposes_token_and_requires_it_for_network_calls() {
    let _fixture = test_library("ingest-config");
    let config = get_ingest_config().expect("default ingest config");
    assert_eq!(
        config.endpoint,
        kanalib_core::ingest_admin::DEFAULT_ENDPOINT
    );
    assert!(!config.has_token);

    let secret = "test-admin-token-value";
    set_ingest_connection(
        " http://127.0.0.1:9/admin/ ".to_string(),
        Some(secret.to_string()),
    )
    .expect("save ingest connection");
    let config = get_ingest_config().expect("saved ingest config");
    assert_eq!(config.endpoint, "http://127.0.0.1:9");
    assert!(config.has_token);
    let encoded = serde_json::to_string(&config).expect("serialize config");
    assert!(!encoded.contains(secret));
    assert!(!encoded.contains("token_value"));

    clear_ingest_token().expect("clear ingest token");
    assert!(
        !get_ingest_config()
            .expect("cleared ingest config")
            .has_token
    );
    let error = fetch_ingest_reviews().expect_err("review fetch needs a token");
    assert!(
        format!("{error:#}").contains("未配置 box 管理 token"),
        "{error:#}"
    );
}

#[test]
fn import_lab_status_and_recent_imports_resolve_without_asset_clone() {
    let fixture = test_library("import-lab");
    let alpha = fixture.image("alpha.jpg");
    let beta = fixture.image("beta.jpg");
    let gamma = fixture.image("gamma.jpg");
    {
        let rt = runtime().expect("runtime");
        let mut shared = rt.state.shared.lock().expect("shared");
        shared.scanning = true;
        shared.set_plain_status("正在扫描");
        shared.scan_progress.phase = ScanPhase::Thumbnails;
        shared.scan_progress.done = 3;
        shared.scan_progress.total = 6;
        shared.scan_progress.source = Some(fixture.images.clone());
        shared.scan_progress.source_index = 1;
        shared.scan_progress.source_total = 2;
        shared.scan_progress.throughput = 1.5;
        shared.scan_progress.eta_secs = Some(4);
        shared
            .source_aliases
            .insert(fixture.images.clone(), "主图库".to_string());
        shared.scan_summary = Some(ScanSummary {
            files: 8,
            imported: 2,
            updated: 1,
            skipped: 3,
            removed: 0,
            failed: 1,
            elapsed_secs: 1.5,
            cancelled: true,
            sources: Vec::new(),
        });
        shared.scan_imports = vec![
            PathBuf::from(&alpha),
            PathBuf::from(&beta),
            PathBuf::from(&gamma),
        ];
    }

    let status = get_import_lab_status().expect("import lab status");
    assert!(status.scanning);
    assert_eq!(status.phase, "thumbnails");
    assert_eq!(status.discovered, 8);
    assert_eq!(status.processed, 3);
    assert_eq!(status.total, 6);
    assert_eq!(status.throughput, 1.5);
    assert_eq!(status.eta_secs, Some(4));
    assert_eq!(status.source_name, "主图库");
    assert_eq!(status.source_index, 1);
    assert_eq!(status.source_total, 2);
    assert_eq!(status.status_text, "正在扫描");
    assert!(status.has_summary);
    assert_eq!(status.imported, 2);
    assert_eq!(status.updated, 1);
    assert_eq!(status.skipped, 3);
    assert_eq!(status.removed, 0);
    assert_eq!(status.failed, 1);
    assert_eq!(status.elapsed_secs, 1.5);
    assert!(status.cancelled);

    let recent = get_recent_imports(2).expect("recent imports");
    assert_eq!(
        recent
            .iter()
            .map(|item| item.path.clone())
            .collect::<Vec<_>>(),
        vec![gamma.clone(), beta.clone()]
    );
    assert!(get_recent_imports(0).expect("empty limit").is_empty());
}
