use super::{Db, NameFold, SearchPageRequest, SearchSort, sort_cover_index, sort_primary_expr};
use crate::dedup::{DuplicateReview, ReviewState};
use crate::media::ContentHashes;
use crate::model::{Asset, Filter, MediaKind, SearchQuery, TagHit, TagReviewState};
use crate::path_key;
use rusqlite::Connection;
use rusqlite::types::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn adds_damage_column_to_existing_assets_table() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE assets (
            id INTEGER PRIMARY KEY,
            path TEXT,
            tag_attempts INTEGER NOT NULL DEFAULT 0,
            favorite INTEGER NOT NULL DEFAULT 0,
            star INTEGER NOT NULL DEFAULT 0,
            tag_state TEXT NOT NULL DEFAULT ''
        );",
    )
    .unwrap();
    super::ensure_asset_columns(&conn).unwrap();
    let has_damage: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('assets') WHERE name = 'damage'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(has_damage, 1);
}

#[test]
fn moving_asset_keeps_tags_favorite_and_star() {
    let root =
        std::env::temp_dir().join(format!("kanalib-rename-asset-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    let old = PathBuf::from("C:\\lib\\old.png");
    let new = PathBuf::from("C:\\lib\\renamed.png");
    let old_thumb = PathBuf::from("C:\\thumbs\\old.jpg");
    let hashes = ContentHashes {
        sha1: "c".repeat(40),
        blake3: "d".repeat(64),
        phash: 42,
        decode_ok: true,
        decode_error: None,
    };
    db.upsert_meta(
        "C:\\lib",
        &old,
        Some(&old_thumb),
        10,
        20,
        100,
        10,
        &hashes,
        false,
    )
    .unwrap();
    db.record_thumb_source(&old_thumb, &old, 10, 100, 0)
        .unwrap();
    let mut asset = db.load_asset(&old).unwrap();
    asset.tagged = true;
    asset.group = "角色: 测试".to_string();
    asset.rating = "S".to_string();
    asset.tags = vec![crate::model::TagHit {
        tag: "1girl".to_string(),
        category: "general".to_string(),
        score: 0.99,
        vocab_index: None,
    }];
    db.update_tags(&asset).unwrap();
    db.set_favorite(std::slice::from_ref(&old), true).unwrap();
    db.set_star(std::slice::from_ref(&old), 4).unwrap();
    db.add_manual_tags(std::slice::from_ref(&old), "manual_tag", "manual")
        .unwrap();

    let moved = db
        .move_asset_media(&old, &new, "C:\\lib", None, 10, 20, 100, 10, &hashes)
        .unwrap();
    assert_eq!(moved.path, new);
    assert!(moved.tagged);
    assert_eq!(moved.group, "角色: 测试");
    assert_eq!(moved.rating, "S");
    assert!(moved.favorite);
    assert_eq!(moved.star, 4);
    assert!(moved.tags.iter().any(|tag| tag.tag == "1girl"));
    assert!(moved.manual_tags.iter().any(|tag| tag.tag == "manual_tag"));
    assert!(!db.asset_paths("C:\\lib").unwrap().contains(&old));
    assert!(
        db.asset_paths_by_sha1("C:\\lib", &hashes.sha1)
            .unwrap()
            .contains(&new)
    );
    let stale_thumb: i64 = db
        .conn
        .query_row(
            "SELECT COUNT(*) FROM thumb_sources WHERE thumb = ?1",
            [old_thumb.to_string_lossy().to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stale_thumb, 0, "改名后旧缩略图映射必须删除");

    drop(db);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn renaming_and_merging_tags_keep_aliases_and_fts() {
    let root = std::env::temp_dir().join(format!("kanalib-tag-alias-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    let path = PathBuf::from("C:\\lib\\a.png");
    let hashes = ContentHashes {
        sha1: "a".repeat(40),
        blake3: "b".repeat(64),
        phash: 7,
        decode_ok: true,
        decode_error: None,
    };
    db.upsert_meta("C:\\lib", &path, None, 10, 20, 100, 10, &hashes, false)
        .unwrap();
    let mut asset = db.load_asset(&path).unwrap();
    asset.tagged = true;
    asset.tags = vec![
        crate::model::TagHit {
            tag: "1girl".into(),
            category: "general".into(),
            score: 0.9,
            vocab_index: None,
        },
        crate::model::TagHit {
            tag: "long_hair".into(),
            category: "general".into(),
            score: 0.8,
            vocab_index: None,
        },
    ];
    db.update_tags(&asset).unwrap();
    db.add_manual_tags(std::slice::from_ref(&path), "manual_tag", "manual")
        .unwrap();

    assert_eq!(db.rename_tag("long_hair", "longhair").unwrap(), 1);
    let asset = db.load_asset(&path).unwrap();
    assert!(asset.tags.iter().any(|tag| tag.tag == "longhair"));
    assert!(!asset.tags.iter().any(|tag| tag.tag == "long_hair"));
    assert_eq!(
        db.load_tag_aliases().unwrap().get("long_hair"),
        Some(&"longhair".to_string())
    );
    assert!(
        !db.search_paths_in(&["C:\\lib".into()], &["long_hair".into()])
            .unwrap()
            .is_empty()
    );
    assert!(
        !db.search_paths_in(&["C:\\lib".into()], &["longhair".into()])
            .unwrap()
            .is_empty()
    );

    assert_eq!(db.merge_tags("longhair", "1girl").unwrap(), 1);
    let asset = db.load_asset(&path).unwrap();
    assert!(asset.tags.iter().any(|tag| tag.tag == "1girl"));
    assert!(!asset.tags.iter().any(|tag| tag.tag == "longhair"));
    assert!(asset.manual_tags.iter().any(|tag| tag.tag == "manual_tag"));
    let aliases = db.load_tag_aliases().unwrap();
    assert_eq!(aliases.get("longhair"), Some(&"1girl".to_string()));
    assert_eq!(aliases.get("long_hair"), Some(&"1girl".to_string()));
    assert!(
        !db.search_paths_in(&["C:\\lib".into()], &["long_hair".into()])
            .unwrap()
            .is_empty()
    );
    drop(db);
    fs::remove_dir_all(&root).unwrap();
}

#[cfg(windows)]
#[test]
fn migrates_legacy_schema_and_searches() {
    let root = std::env::temp_dir().join(format!(
        "kanalib-db-test-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let db_path = root.join("kanalib.db");
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE assets (
                path TEXT PRIMARY KEY,
                folder TEXT NOT NULL,
                width INTEGER NOT NULL DEFAULT 0,
                height INTEGER NOT NULL DEFAULT 0,
                bytes INTEGER NOT NULL DEFAULT 0,
                mtime INTEGER NOT NULL DEFAULT 0,
                thumb TEXT NOT NULL DEFAULT '',
                group_name TEXT NOT NULL DEFAULT '',
                rating TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                tagged INTEGER NOT NULL DEFAULT 0,
                error TEXT
            );
            CREATE INDEX idx_assets_folder ON assets(folder);
            "#,
        )
        .unwrap();
        let tags_a = r#"[{"tag":"1girl","category":"general","score":0.99},{"tag":"克拉拉","category":"character","score":0.9}]"#;
        let tags_b = r#"[{"tag":"sky","category":"general","score":0.8}]"#;
        conn.execute(
            "INSERT INTO assets(path, folder, width, height, bytes, mtime, tags_json, tagged)
             VALUES(?1, 'C:\\lib', 100, 200, 300, 400, ?2, 1)",
            rusqlite::params!["C:\\lib\\克拉拉.png", tags_a],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO assets(path, folder, width, height, bytes, mtime, tags_json, tagged)
             VALUES(?1, 'C:\\lib', 10, 20, 30, 40, ?2, 1)",
            rusqlite::params!["C:\\lib\\other.png", tags_b],
        )
        .unwrap();
    }

    {
        let db = Db::open(&db_path).unwrap();
        let assets = db.load_folder("C:\\lib").unwrap();
        assert_eq!(assets.len(), 2);
        let clara = assets
            .iter()
            .find(|asset| asset.path.ends_with("克拉拉.png"))
            .expect("migrated clara asset");
        assert_eq!(clara.tags.len(), 2);
        let hits = db.search_paths("C:\\lib", &["1girl".to_string()]).unwrap();
        assert_eq!(
            hits,
            std::collections::HashSet::from([PathBuf::from("C:\\lib\\克拉拉.png")])
        );
        let hits = db.search_paths("C:\\lib", &["克拉拉".to_string()]).unwrap();
        assert!(hits.contains(&PathBuf::from("C:\\lib\\克拉拉.png")));
        let hits = db.search_paths("C:\\lib", &["克拉".to_string()]).unwrap();
        assert!(hits.contains(&PathBuf::from("C:\\lib\\克拉拉.png")));
        let conn = Connection::open(&db_path).unwrap();
        let tag_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM tags", [], |row| row.get(0))
            .unwrap();
        assert_eq!(tag_count, 3);
        assert_eq!(db.tags_missing_vocab().unwrap().len(), 3);
        db.set_vocab_indices(&[("1girl".to_string(), 0)]).unwrap();
        assert_eq!(db.tags_missing_vocab().unwrap().len(), 2);

        let clara_path = PathBuf::from("C:\\lib\\克拉拉.png");
        db.set_favorite(std::slice::from_ref(&clara_path), true)
            .unwrap();
        db.set_star(std::slice::from_ref(&clara_path), 4).unwrap();
        let clara = db
            .load_folder("C:\\lib")
            .unwrap()
            .into_iter()
            .find(|asset| asset.path.ends_with("克拉拉.png"))
            .expect("starred clara asset");
        assert!(clara.favorite);
        assert_eq!(clara.star, 4);

        db.add_manual_tags(std::slice::from_ref(&clara_path), "manualtag", "manual")
            .unwrap();
        let clara = db
            .load_folder("C:\\lib")
            .unwrap()
            .into_iter()
            .find(|asset| asset.path.ends_with("克拉拉.png"))
            .expect("manual tagged clara");
        assert_eq!(clara.manual_tags.len(), 1);
        assert_eq!(clara.manual_tags[0].tag, "manualtag");
        assert_eq!(clara.manual_tags[0].category, "manual");
        let hits = db
            .search_paths("C:\\lib", &["manualtag".to_string()])
            .unwrap();
        assert!(hits.contains(&clara_path));
        let summary = db
            .list_tags("C:\\lib")
            .unwrap()
            .into_iter()
            .find(|tag| tag.name == "manualtag")
            .expect("manual tag summary");
        assert_eq!((summary.count, summary.manual_count), (1, 1));
        assert_eq!(
            db.remove_tags(std::slice::from_ref(&clara_path), "manualtag")
                .unwrap(),
            1
        );
        let clara = db
            .load_folder("C:\\lib")
            .unwrap()
            .into_iter()
            .find(|asset| asset.path.ends_with("克拉拉.png"))
            .expect("clara without manual tag");
        assert!(clara.manual_tags.is_empty());
        let hits = db
            .search_paths("C:\\lib", &["manualtag".to_string()])
            .unwrap();
        assert!(!hits.contains(&clara_path));

        let saved_id = db
            .save_saved_search("收藏", &Filter::Favorites, "is:fav")
            .unwrap();
        let saved = db.load_saved_searches().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "收藏");
        assert_eq!(saved[0].filter, Filter::Favorites);
        assert_eq!(saved[0].query, "is:fav");
        assert_eq!(db.delete_saved_search(saved_id).unwrap(), 1);
        assert!(db.load_saved_searches().unwrap().is_empty());

        let attempts = db
            .mark_error(Path::new("C:\\lib\\other.png"), "boom", None)
            .unwrap();
        assert_eq!(attempts, 1);
        let attempts = db
            .mark_error(Path::new("C:\\lib\\other.png"), "boom", None)
            .unwrap();
        assert_eq!(attempts, 2);
        let other = db
            .load_folder("C:\\lib")
            .unwrap()
            .into_iter()
            .find(|asset| asset.path.ends_with("other.png"))
            .expect("other asset");
        assert_eq!(other.tag_attempts, 2);

        let updated = db
            .upsert_meta(
                "C:\\lib",
                Path::new("C:\\lib\\other.png"),
                None,
                10,
                20,
                31,
                41,
                &ContentHashes {
                    sha1: "a".repeat(40),
                    blake3: "b".repeat(64),
                    phash: 1,
                    decode_ok: true,
                    decode_error: None,
                },
                true,
            )
            .unwrap();
        assert_eq!(updated.tag_attempts, 0);

        let retried = db.retry_failed("C:\\lib").unwrap();
        assert_eq!(retried, 1);
        let other = db
            .load_folder("C:\\lib")
            .unwrap()
            .into_iter()
            .find(|asset| asset.path.ends_with("other.png"))
            .expect("other asset");
        assert_eq!(other.tag_attempts, 0);
        assert!(other.error.is_none());
    }
    {
        let db = Db::open(&db_path).unwrap();
        assert_eq!(db.load_folder("C:\\lib").unwrap().len(), 2);
        let review = DuplicateReview {
            group_key: "aaa".to_string(),
            state: ReviewState::Done,
            keeper_path: Some(PathBuf::from("C:\\lib\\other.png")),
            member_count: 2,
            signature: "sig".to_string(),
        };
        db.save_duplicate_review(&review).unwrap();
        let loaded = db.load_duplicate_reviews().unwrap();
        let saved = loaded.get("aaa").expect("saved duplicate review");
        assert_eq!(saved.state, ReviewState::Done);
        assert_eq!(
            saved.keeper_path.as_deref(),
            Some(Path::new("C:\\lib\\other.png"))
        );

        let removed = db
            .delete_assets(&[PathBuf::from("C:\\lib\\other.png")])
            .unwrap();
        assert_eq!(removed, 1);
        assert_eq!(db.load_folder("C:\\lib").unwrap().len(), 1);
        let conn = Connection::open(&db_path).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, super::SCHEMA_VERSION);
    }
    assert!(fs::read_dir(&root).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".bak-v")
    }));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn tag_job_queue_persists_and_recovers() {
    let root = std::env::temp_dir().join(format!("kanalib-jobs-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let db_path = root.join("kanalib.db");
    let hashes = |seed: &str| ContentHashes {
        sha1: format!("{seed:0<40}"),
        blake3: format!("{seed:0<64}"),
        phash: 1,
        decode_ok: true,
        decode_error: None,
    };
    {
        let db = Db::open(&db_path).unwrap();
        for name in ["a.png", "b.png"] {
            let path = format!("C:\\lib\\{name}");
            db.upsert_meta(
                "C:\\lib",
                Path::new(&path),
                None,
                10,
                10,
                100,
                10,
                &hashes(name),
                false,
            )
            .unwrap();
        }
        db.enqueue_tag_jobs("C:\\lib").unwrap();
        let counts = db.tag_job_counts("C:\\lib").unwrap();
        assert_eq!((counts.pending, counts.running, counts.error), (2, 0, 0));

        let first = db.claim_tag_jobs("C:\\lib", 1).unwrap();
        assert_eq!(first.len(), 1);
        let counts = db.tag_job_counts("C:\\lib").unwrap();
        assert_eq!((counts.pending, counts.running), (1, 1));
        let all = db.claim_tag_jobs("C:\\lib", 10).unwrap();
        assert_eq!(all.len(), 1);
        db.recover_tag_jobs().unwrap();
        let counts = db.tag_job_counts("C:\\lib").unwrap();
        assert_eq!((counts.pending, counts.running, counts.error), (2, 0, 0));

        let jobs = db.claim_tag_jobs("C:\\lib", 10).unwrap();
        assert_eq!(jobs.len(), 2);
        db.complete_tag_job(jobs[0].id).unwrap();
        db.fail_tag_job(jobs[1].id, "boom").unwrap();
        let counts = db.tag_job_counts("C:\\lib").unwrap();
        assert_eq!((counts.pending, counts.running, counts.error), (0, 0, 1));
    }
    {
        let db = Db::open(&db_path).unwrap();
        let counts = db.tag_job_counts("C:\\lib").unwrap();
        assert_eq!((counts.pending, counts.running, counts.error), (0, 0, 1));
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn media_kind_and_mime_are_persisted_and_videos_skip_tag_queue() {
    let root = temp_root("media-kind");
    let db_path = root.join("kanalib.db");
    {
        let db = Db::open(&db_path).unwrap();
        let video = PathBuf::from("C:\\lib\\clip.MP4");
        let image = PathBuf::from("C:\\lib\\photo.png");
        let video_hashes = ContentHashes {
            sha1: "a".repeat(40),
            blake3: "b".repeat(64),
            phash: 0,
            decode_ok: false,
            decode_error: None,
        };
        db.upsert_meta(
            "C:\\lib",
            &video,
            None,
            320,
            240,
            100,
            10,
            &video_hashes,
            false,
        )
        .unwrap();
        db.upsert_meta("C:\\lib", &image, None, 10, 20, 100, 10, &hash('c'), false)
            .unwrap();

        let stored = db.stored_meta(&video).unwrap().unwrap();
        assert_eq!(stored.media_kind, MediaKind::Video);
        assert!(stored.phash.is_none(), "videos never store a pHash");
        let reused = stored.content_if_current(10, 100).unwrap();
        assert_eq!(reused.phash, 0);
        assert!(!reused.decode_ok);

        let image_stored = db.stored_meta(&image).unwrap().unwrap();
        assert_eq!(image_stored.media_kind, MediaKind::Image);
        assert!(db.load_asset(&video).unwrap().is_video());
        assert!(!db.load_asset(&image).unwrap().is_video());

        let (kind, mime): (String, String) = db
            .conn
            .query_row(
                "SELECT media_kind, mime FROM assets WHERE path = ?1",
                [video.to_string_lossy().to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((kind.as_str(), mime.as_str()), ("video", "video/mp4"));

        // 视频不进入批量打标队列；图片仍按原逻辑排队。
        db.enqueue_tag_jobs("C:\\lib").unwrap();
        let jobs = db.claim_tag_jobs("C:\\lib", 10).unwrap();
        assert!(jobs.iter().all(|job| job.path != video));
        assert!(jobs.iter().any(|job| job.path == image));
    }
    let _ = fs::remove_dir_all(&root);
}

/// v9 库没有 `assets.media_kind`：升级后旧图必须默认 image，视频可写可读，
/// 且 `stored_meta`（读取 media_kind 的查询）不能报 no such column。
#[test]
fn migrates_v9_to_v10_and_keeps_existing_rows_as_images() {
    let root = temp_root("v9-v10");
    let db_path = root.join("kanalib.db");
    let image = PathBuf::from("C:\\lib\\old.png");
    let video = PathBuf::from("C:\\lib\\clip.mp4");
    let image_text = image.to_string_lossy().to_string();
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(super::SCHEMA_V2).unwrap();
        conn.execute_batch(super::SCHEMA_V4).unwrap();
        conn.execute_batch(super::SCHEMA_V5).unwrap();
        conn.execute_batch(super::SCHEMA_V8).unwrap();
        super::ensure_saved_search_columns(&conn).unwrap();
        conn.execute_batch(super::SCHEMA_V9).unwrap();
        conn.execute(
            "INSERT INTO sources(kind, name, locator) VALUES('local', '图库', 'C:\\lib')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO assets(
                source_id, path, folder, name, media_kind, mime, width, height, bytes,
                mtime, thumb, sha1, blake3, phash
             ) VALUES(1, ?1, 'C:\\lib', 'old.png', 'image', 'image/png', 10, 20, 100, 10,
                '', ?2, ?3, 7)",
            rusqlite::params![image_text, "a".repeat(40), "b".repeat(64)],
        )
        .unwrap();
        // 还原成 v9 的真实形态：assets 表没有 media_kind 列。
        conn.execute_batch("ALTER TABLE assets DROP COLUMN media_kind;")
            .unwrap();
        conn.pragma_update(None, "user_version", 9).unwrap();
    }

    let db = Db::open(&db_path).unwrap();
    {
        let conn = Connection::open(&db_path).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            version,
            super::SCHEMA_VERSION,
            "v9 must upgrade to the current schema"
        );
        let has_mtime_ns: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('assets') WHERE name = 'mtime_ns'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(has_mtime_ns, 1);
        let kind: String = conn
            .query_row(
                "SELECT media_kind FROM assets WHERE path = ?1",
                [&image_text],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kind, "image", "existing rows default to image");
    }

    // 读路径：旧图仍是 image，phash 与哈希不变。
    let stored = db.stored_meta(&image).unwrap().unwrap();
    assert_eq!(stored.media_kind, MediaKind::Image);
    assert_eq!(stored.phash, Some(7));
    assert_eq!(
        db.load_asset(&image).unwrap().media_kind(),
        MediaKind::Image
    );

    // 写路径：同一库里的视频写 video，图片写回 image。
    let video_hashes = ContentHashes {
        sha1: "c".repeat(40),
        blake3: "d".repeat(64),
        phash: 0,
        decode_ok: false,
        decode_error: None,
    };
    db.upsert_meta(
        "C:\\lib",
        &video,
        None,
        320,
        240,
        100,
        10,
        &video_hashes,
        false,
    )
    .unwrap();
    assert_eq!(
        db.stored_meta(&video).unwrap().map(|meta| meta.media_kind),
        Some(MediaKind::Video)
    );
    assert!(db.load_asset(&video).unwrap().is_video());

    db.upsert_meta("C:\\lib", &image, None, 10, 20, 100, 10, &hash('e'), false)
        .unwrap();
    assert_eq!(
        db.stored_meta(&image).unwrap().map(|meta| meta.media_kind),
        Some(MediaKind::Image)
    );
    // 视频不进入打标队列；升级后的旧图仍排队。
    db.enqueue_tag_jobs("C:\\lib").unwrap();
    let jobs = db.claim_tag_jobs("C:\\lib", 10).unwrap();
    assert!(jobs.iter().all(|job| job.path != video));
    assert!(jobs.iter().any(|job| job.path == image));
    let _ = fs::remove_dir_all(&root);
}

fn temp_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "kanalib-{tag}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn hash(seed: char) -> ContentHashes {
    ContentHashes {
        sha1: seed.to_string().repeat(40),
        blake3: seed.to_string().repeat(64),
        phash: 7,
        decode_ok: true,
        decode_error: None,
    }
}

fn candidate(tag: &str, category: &str, score: f32) -> crate::model::TagHit {
    crate::model::TagHit {
        tag: tag.to_string(),
        category: category.to_string(),
        score,
        vocab_index: None,
    }
}

#[test]
fn migrates_v7_to_v8_and_preserves_data() {
    let root = temp_root("v7-v8");
    let db_path = root.join("kanalib.db");
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(super::SCHEMA_V2).unwrap();
        conn.execute_batch(super::SCHEMA_V4).unwrap();
        conn.execute_batch(super::SCHEMA_V5).unwrap();
        conn.execute_batch(
            "INSERT INTO sources(kind, name, locator) VALUES('local', 'C:\\lib', 'C:\\lib');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO assets(
                source_id, path, folder, name, width, height, bytes, mtime, tagged,
                tags_json, tags_text
             ) VALUES(1, 'C:\\lib\\a.png', 'C:\\lib', 'a.png', 10, 20, 100, 10, 1,
                '[{\"tag\":\"1girl\",\"category\":\"general\",\"score\":0.9}]', '1girl')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO tags(name, category, vocab_index, threshold_override)
             VALUES('1girl', 'general', 0, 0.33)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO asset_tags(asset_id, tag_id, confidence, origin)
             VALUES(1, 1, 1.0, 'manual')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO settings(key, value) VALUES('theme', 'dark')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO jobs(kind, asset_id, state, attempts) VALUES('tag', 1, 'pending', 0)",
            [],
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 7).unwrap();
    }

    {
        let db = Db::open(&db_path).unwrap();
        let asset = db.load_asset(Path::new("C:\\lib\\a.png")).unwrap();
        assert!(asset.tagged);
        assert!(asset.tags.iter().any(|tag| tag.tag == "1girl"));
        assert!(asset.manual_tags.iter().any(|tag| tag.tag == "1girl"));
        assert_eq!(db.setting("theme").unwrap().as_deref(), Some("dark"));
        assert_eq!(
            db.tag_thresholds().unwrap().overrides.get("1girl").copied(),
            Some(0.33)
        );
        assert_eq!(db.tag_queue_totals(&["C:\\lib".into()]).unwrap().pending, 1);
        let conn = Connection::open(&db_path).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, super::SCHEMA_VERSION);
        let has_scores: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'asset_scores'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(has_scores, 1);
        drop(conn);
    }
    let backups = fs::read_dir(&root)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".bak-v7-"))
        .count();
    assert_eq!(backups, 1);

    // 再打开一次：版本已是 8，不重复备份，数据保持。
    {
        let db = Db::open(&db_path).unwrap();
        assert_eq!(db.load_folder("C:\\lib").unwrap().len(), 1);
    }
    let backups_again = fs::read_dir(&root)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".bak-v7-"))
        .count();
    assert_eq!(backups_again, 1);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn candidates_are_capped_and_threshold_recompute_keeps_manual_tags() {
    let root = temp_root("candidates");
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    let path = PathBuf::from("C:\\lib\\a.png");
    db.upsert_meta("C:\\lib", &path, None, 10, 20, 100, 10, &hash('a'), false)
        .unwrap();
    db.add_manual_tags(std::slice::from_ref(&path), "keep_me", "manual")
        .unwrap();
    let asset = db.load_asset(&path).unwrap();

    let mut candidates = Vec::new();
    for index in 0..60 {
        candidates.push(candidate(
            &format!("g{index:02}"),
            "general",
            0.90 - index as f32 * 0.01,
        ));
    }
    for index in 0..30 {
        candidates.push(candidate(
            &format!("c{index:02}"),
            "character",
            0.80 - index as f32 * 0.01,
        ));
    }
    for index in 0..20 {
        candidates.push(candidate(
            &format!("p{index:02}"),
            "copyright",
            0.70 - index as f32 * 0.005,
        ));
    }
    for index in 0..30 {
        candidates.push(candidate(
            &format!("s{index:02}"),
            "style",
            0.60 - index as f32 * 0.01,
        ));
    }
    for index in 0..20 {
        candidates.push(candidate(
            &format!("m{index:02}"),
            "meta",
            0.50 - index as f32 * 0.01,
        ));
    }
    for (index, (tag, score)) in [
        ("rating:g", 0.90),
        ("rating:s", 0.50),
        ("rating:q", 0.20),
        ("rating:e", 0.10),
        ("rating:x", 0.05),
        ("rating:y", 0.01),
    ]
    .into_iter()
    .enumerate()
    {
        candidates.push(candidate(tag, "rating", score));
        let _ = index;
    }

    let stored = db.store_tag_result(&asset, Some(&candidates)).unwrap();
    let scores = db.asset_candidates(&path).unwrap();
    let count = |category: &str| {
        scores
            .iter()
            .filter(|candidate| candidate.category == category)
            .count()
    };
    assert_eq!(count("general"), 40);
    assert_eq!(count("character"), 30);
    assert_eq!(count("copyright"), 20);
    assert_eq!(count("style"), 30);
    assert_eq!(count("meta"), 20);
    assert_eq!(count("rating"), 4);
    assert!(!scores.iter().any(|candidate| candidate.tag == "g59"));
    assert!(!stored.tags.iter().any(|tag| tag.tag == "keep_me"));
    assert!(stored.manual_tags.iter().any(|tag| tag.tag == "keep_me"));
    assert_eq!(stored.rating, "g");
    assert!(stored.group.starts_with("作品: "));

    db.set_category_threshold("general", 0.545).unwrap();
    let summary = db
        .recompute_thresholds(std::slice::from_ref(&path))
        .unwrap();
    assert_eq!(summary.updated, 1);
    let recomputed = db.load_asset(&path).unwrap();
    assert_eq!(
        recomputed
            .tags
            .iter()
            .filter(|tag| tag.category == "general")
            .count(),
        36
    );
    assert!(
        recomputed
            .manual_tags
            .iter()
            .any(|tag| tag.tag == "keep_me")
    );

    db.set_tag_threshold("g00", Some(0.95)).unwrap();
    db.recompute_thresholds(std::slice::from_ref(&path))
        .unwrap();
    let recomputed = db.load_asset(&path).unwrap();
    assert!(!recomputed.tags.iter().any(|tag| tag.tag == "g00"));
    db.set_tag_threshold("g00", None).unwrap();
    db.recompute_thresholds(std::slice::from_ref(&path))
        .unwrap();
    assert!(
        db.load_asset(&path)
            .unwrap()
            .tags
            .iter()
            .any(|tag| tag.tag == "g00")
    );

    assert_eq!(db.set_category_threshold("general", 2.5).unwrap(), 1.0);
    assert_eq!(db.set_category_threshold("general", -1.0).unwrap(), 0.0);
    assert!(db.set_category_threshold("unknown", 0.2).is_err());
    assert_eq!(
        db.set_tag_threshold("never_used", Some(0.4)).unwrap(),
        Some(0.4)
    );
    assert_eq!(
        db.tag_thresholds()
            .unwrap()
            .overrides
            .get("never_used")
            .copied(),
        Some(0.4)
    );
    drop(db);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn low_confidence_candidates_can_be_accepted_or_ignored() {
    let root = temp_root("review");
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    let path = PathBuf::from("C:\\lib\\a.png");
    db.upsert_meta("C:\\lib", &path, None, 10, 20, 100, 10, &hash('b'), false)
        .unwrap();
    let asset = db.load_asset(&path).unwrap();
    let candidates = vec![
        candidate("hit", "general", 0.90),
        candidate("low", "general", 0.10),
        candidate("original", "copyright", 0.50),
        candidate("rating:g", "rating", 0.80),
    ];
    db.store_tag_result(&asset, Some(&candidates)).unwrap();

    let pending = db.pending_tag_candidates(&["C:\\lib".into()], 10).unwrap();
    assert!(pending.iter().any(|candidate| candidate.tag == "low"));
    assert!(!pending.iter().any(|candidate| candidate.tag == "hit"));

    db.review_tag_candidate(&path, "low", TagReviewState::Accepted)
        .unwrap();
    assert!(
        db.load_asset(&path)
            .unwrap()
            .tags
            .iter()
            .any(|tag| tag.tag == "low")
    );
    assert!(
        db.pending_tag_candidates(&["C:\\lib".into()], 10)
            .unwrap()
            .is_empty()
    );

    db.review_tag_candidate(&path, "low", TagReviewState::Ignored)
        .unwrap();
    let asset = db.load_asset(&path).unwrap();
    assert!(!asset.tags.iter().any(|tag| tag.tag == "low"));
    assert!(asset.tags.iter().any(|tag| tag.tag == "hit"));
    let ignored = db
        .asset_candidates(&path)
        .unwrap()
        .into_iter()
        .find(|candidate| candidate.tag == "low")
        .unwrap();
    assert_eq!(ignored.state, TagReviewState::Ignored);

    let changed = db
        .review_asset_candidates(&path, TagReviewState::Ignored)
        .unwrap();
    assert!(changed >= 3);
    assert!(
        db.pending_tag_candidates(&["C:\\lib".into()], 10)
            .unwrap()
            .is_empty()
    );

    // 阈值一旦降到候选分数以下，待审列表必须立即为空（单标签与类别两条路径）。
    db.review_tag_candidate(&path, "low", TagReviewState::Pending)
        .unwrap();
    assert!(
        db.pending_tag_candidates(&["C:\\lib".into()], 10)
            .unwrap()
            .iter()
            .any(|candidate| candidate.tag == "low")
    );
    db.set_tag_threshold("low", Some(0.05)).unwrap();
    assert!(
        db.pending_tag_candidates(&["C:\\lib".into()], 10)
            .unwrap()
            .is_empty()
    );
    db.set_tag_threshold("low", None).unwrap();
    db.set_category_threshold("general", 0.05).unwrap();
    assert!(
        db.pending_tag_candidates(&["C:\\lib".into()], 10)
            .unwrap()
            .is_empty()
    );
    drop(db);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn selective_retag_uses_candidates_and_queue_is_idempotent() {
    let root = temp_root("retag");
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    let a = PathBuf::from("C:\\lib\\a.png");
    let b = PathBuf::from("C:\\lib\\b.png");
    let c = PathBuf::from("C:\\lib\\c.png");
    for (path, seed) in [(&a, 'c'), (&b, 'd'), (&c, 'e')] {
        db.upsert_meta("C:\\lib", path, None, 10, 20, 100, 10, &hash(seed), false)
            .unwrap();
    }
    db.add_manual_tags(std::slice::from_ref(&a), "keep_me", "manual")
        .unwrap();
    let asset = db.load_asset(&a).unwrap();
    db.store_tag_result(
        &asset,
        Some(&[
            candidate("hit", "general", 0.9),
            candidate("low", "general", 0.1),
        ]),
    )
    .unwrap();

    let summary = db
        .retag_paths(&[
            a.clone(),
            a.clone(),
            b.clone(),
            PathBuf::from("C:\\lib\\missing.png"),
        ])
        .unwrap();
    assert_eq!(summary.recomputed, 1);
    assert_eq!(summary.queued, 1);
    assert_eq!(summary.missing, 1);
    assert_eq!(db.tag_queue_totals(&["C:\\lib".into()]).unwrap().pending, 1);
    assert!(
        db.load_asset(&a)
            .unwrap()
            .manual_tags
            .iter()
            .any(|tag| tag.tag == "keep_me")
    );

    let again = db.retag_paths(std::slice::from_ref(&b)).unwrap();
    assert_eq!((again.queued, again.recomputed), (1, 0));
    assert_eq!(db.tag_queue_totals(&["C:\\lib".into()]).unwrap().pending, 1);

    db.retag_paths(std::slice::from_ref(&c)).unwrap();
    assert_eq!(
        db.prioritize_tag_jobs(std::slice::from_ref(&b), 10)
            .unwrap(),
        1
    );
    let jobs = db.claim_tag_jobs("C:\\lib", 10).unwrap();
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0].path, b);
    db.fail_tag_job(jobs[0].id, "boom").unwrap();
    let errors = db.tag_job_errors(&["C:\\lib".into()], 10).unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].path, b);
    assert_eq!(errors[0].last_error.as_deref(), Some("boom"));
    let totals = db.tag_queue_totals(&["C:\\lib".into()]).unwrap();
    assert_eq!((totals.error, totals.pending, totals.running), (1, 0, 1));
    drop(db);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn multi_root_library_loads_searches_and_counts() {
    let root = std::env::temp_dir().join(format!("kanalib-multi-root-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let db_path = root.join("kanalib.db");
    let hashes = |seed: &str| ContentHashes {
        sha1: format!("{seed:0<40}"),
        blake3: format!("{seed:0<64}"),
        phash: 7,
        decode_ok: true,
        decode_error: None,
    };
    let db = Db::open(&db_path).unwrap();
    let a = db
        .upsert_meta(
            "C:\\lib",
            Path::new("C:\\lib\\alpha.png"),
            None,
            10,
            10,
            100,
            10,
            &hashes("a"),
            false,
        )
        .unwrap();
    let b = db
        .upsert_meta(
            "C:\\lib2",
            Path::new("C:\\lib2\\beta.png"),
            None,
            20,
            20,
            200,
            20,
            &hashes("b"),
            false,
        )
        .unwrap();
    db.add_manual_tags(&[a.path.clone(), b.path.clone()], "sharedtag", "manual")
        .unwrap();
    let roots = vec!["C:\\lib".to_string(), "C:\\lib2".to_string()];
    let assets = db.load_library(&roots).unwrap();
    assert_eq!(assets.len(), 2);
    assert!(assets.iter().any(|asset| asset.library_root == *"C:\\lib2"));
    assert!(
        assets
            .iter()
            .all(|asset| asset.manual_tags.iter().any(|tag| tag.tag == "sharedtag"))
    );
    let hits = db
        .search_paths_in(&roots, &["sharedtag".to_string()])
        .unwrap();
    assert_eq!(hits.len(), 2);
    let summary = db
        .list_tags_in(&roots)
        .unwrap()
        .into_iter()
        .find(|tag| tag.name == "sharedtag")
        .expect("multi-root tag summary");
    assert_eq!((summary.count, summary.manual_count), (2, 2));
    assert_eq!(db.load_library(&["C:\\lib".to_string()]).unwrap().len(), 1);
    let _ = fs::remove_dir_all(&root);
}
const SEARCH_SORTS: [SearchSort; 8] = [
    SearchSort::Name,
    SearchSort::Modified,
    SearchSort::Captured,
    SearchSort::Size,
    SearchSort::Resolution,
    SearchSort::Star,
    SearchSort::Favorite,
    SearchSort::Rating,
];

fn legacy_search_paths(db: &Db, folders: &[String], tokens: &[String]) -> HashSet<PathBuf> {
    if tokens.is_empty() || folders.is_empty() {
        return HashSet::new();
    }
    let placeholders = vec!["?"; folders.len()].join(", ");
    let use_fts = tokens.iter().all(|token| token.chars().count() >= 3);
    if use_fts {
        let query = tokens
            .iter()
            .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" ");
        let sql = format!(
            "SELECT path FROM assets
             WHERE folder IN ({placeholders})
               AND id IN (SELECT rowid FROM assets_fts WHERE assets_fts MATCH ?)"
        );
        let result = (|| -> anyhow::Result<HashSet<PathBuf>> {
            let mut statement = db.conn.prepare(&sql)?;
            let rows = statement.query_map(
                rusqlite::params_from_iter(folders.iter().chain(std::iter::once(&query))),
                |row| row.get::<_, String>(0),
            )?;
            Ok(rows
                .collect::<rusqlite::Result<Vec<_>>>()?
                .into_iter()
                .map(PathBuf::from)
                .collect())
        })();
        match result {
            Ok(paths) if !paths.is_empty() => return paths,
            Ok(_) => {}
            Err(_) => {}
        }
    }
    let mut sql = format!("SELECT path FROM assets WHERE folder IN ({placeholders})");
    let mut values = Vec::with_capacity(tokens.len());
    for (index, token) in tokens.iter().enumerate() {
        let slot = folders.len() + index + 1;
        sql.push_str(&format!(
            " AND (name LIKE ?{slot} ESCAPE '\\' OR path LIKE ?{slot} ESCAPE '\\' OR tags_text LIKE ?{slot} ESCAPE '\\')"
        ));
        values.push(format!("%{}%", super::escape_like(token)));
    }
    let mut statement = db.conn.prepare(&sql).unwrap();
    let mut parameters: Vec<&dyn rusqlite::ToSql> =
        Vec::with_capacity(folders.len() + values.len());
    for folder in folders {
        parameters.push(folder);
    }
    for value in &values {
        parameters.push(value);
    }
    let rows = statement
        .query_map(rusqlite::params_from_iter(parameters), |row| {
            row.get::<_, String>(0)
        })
        .unwrap();
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

fn rating_rank(rating: &str) -> u64 {
    match rating.to_ascii_lowercase().as_str() {
        "g" => 1,
        "s" => 2,
        "q" => 3,
        "e" => 4,
        _ => 0,
    }
}

fn memory_search_paths(
    db: &Db,
    roots: &[String],
    filter: &Filter,
    query: &SearchQuery,
    duplicates: &HashSet<PathBuf>,
    sort: SearchSort,
    ascending: bool,
) -> Vec<PathBuf> {
    let assets = db.load_library(roots).unwrap();
    let free = query.free_text();
    let fts_paths = if free.is_empty() {
        None
    } else {
        let tokens = free
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        Some(legacy_search_paths(db, roots, &tokens))
    };
    let mut hits = assets
        .iter()
        .filter(|asset| {
            filter.matches(asset) && query.matches(asset, fts_paths.as_ref(), Some(duplicates))
        })
        .collect::<Vec<&Asset>>();
    match sort {
        SearchSort::Name => {
            hits.sort_by_cached_key(|asset| (asset.title().to_lowercase(), asset.path.clone()));
            if !ascending {
                hits.reverse();
            }
        }
        mode => {
            hits.sort_by_cached_key(|asset| {
                let primary = match mode {
                    SearchSort::Modified => asset.mtime,
                    SearchSort::Captured => asset.taken_or_modified(),
                    SearchSort::Size => asset.bytes,
                    SearchSort::Resolution => asset.width as u64 * asset.height as u64,
                    SearchSort::Star => asset.star as u64,
                    SearchSort::Favorite => asset.favorite as u64,
                    SearchSort::Rating => rating_rank(&asset.rating),
                    SearchSort::Name => unreachable!(),
                };
                let primary = if ascending {
                    primary
                } else {
                    u64::MAX - primary
                };
                (primary, asset.title().to_lowercase(), asset.path.clone())
            });
        }
    }
    hits.into_iter().map(|asset| asset.path.clone()).collect()
}

fn search_fixture() -> (PathBuf, Vec<String>, Db, HashSet<PathBuf>) {
    let root = temp_root("search-page");
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    let roots = vec!["C:\\lib".to_string(), "C:\\lib2".to_string()];
    let dirs = ["a", "a!", "b", "c"];
    let names = [
        "Alpha.JPG",
        "alpha.jpg",
        "Éclair.jpg",
        "风景_合成.jpg",
        "sky_Beta.png",
        "beta.png",
        "omega.webp",
        "Synth_10.jpg",
        "zeta.png",
    ];
    let ratings = ["", "G", "S", "Q", "E"];
    let groups = ["角色: A", "作品: B", ""];
    for index in 0..64usize {
        let root = &roots[index % roots.len()];
        let name = if index < 3 {
            "same.jpg".to_string()
        } else {
            format!("{:02}_{}", index, names[index % names.len()])
        };
        let dir = dirs[index % dirs.len()];
        let path = PathBuf::from(format!("{root}\\{dir}\\{name}"));
        let hashes = ContentHashes {
            sha1: format!("{index:0>40}"),
            blake3: format!("{index:0>64}"),
            phash: index as u64 + 1,
            decode_ok: true,
            decode_error: None,
        };
        let width = [100u32, 200, 320, 64][index % 4];
        let height = [80u32, 100, 240, 64][index % 4];
        let bytes = 1_000u64 + index as u64 * 137;
        let mtime = 1_700_000_000u64 + index as u64 * 3_600;
        db.upsert_meta(
            root, &path, None, width, height, bytes, mtime, &hashes, false,
        )
        .unwrap();
        db.set_exif(
            &path,
            if index % 3 == 0 {
                None
            } else if index % 17 == 0 {
                Some(0)
            } else {
                Some(1_680_000_000 + index as u64 * 86_400)
            },
            "{}",
        )
        .unwrap();
        if index % 4 != 0 {
            let mut asset = db.load_asset(&path).unwrap();
            asset.tagged = true;
            asset.rating = ratings[index % ratings.len()].to_string();
            asset.group = groups[index % groups.len()].to_string();
            let mut tags = Vec::new();
            if index % 2 == 0 {
                tags.push(TagHit {
                    tag: "sky".to_string(),
                    category: "general".to_string(),
                    score: 0.9,
                    vocab_index: None,
                });
            }
            if index % 3 == 0 {
                tags.push(TagHit {
                    tag: "1girl".to_string(),
                    category: "general".to_string(),
                    score: 0.8,
                    vocab_index: None,
                });
            }
            if index % 5 == 0 {
                tags.push(TagHit {
                    tag: "克拉拉".to_string(),
                    category: "character".to_string(),
                    score: 0.7,
                    vocab_index: None,
                });
            }
            if index % 7 == 0 {
                tags.push(TagHit {
                    tag: "Étag".to_string(),
                    category: "style".to_string(),
                    score: 0.6,
                    vocab_index: None,
                });
            }
            asset.tags = tags;
            db.update_tags(&asset).unwrap();
        }
        if index % 6 == 0 {
            let asset = db.load_asset(&path).unwrap();
            if asset.tagged {
                db.add_manual_tags(std::slice::from_ref(&path), "manual_tag", "manual")
                    .unwrap();
            }
        }
        if index % 5 == 0 {
            db.set_favorite(std::slice::from_ref(&path), true).unwrap();
        }
        db.set_star(std::slice::from_ref(&path), (index % 6) as u8)
            .unwrap();
        if index % 11 == 0 {
            db.mark_error(&path, "boom", None).unwrap();
        }
        if index % 13 == 0 {
            db.conn
                .execute(
                    "UPDATE assets SET damage = 'bad' WHERE path = ?1",
                    [path_key::encode(&path)],
                )
                .unwrap();
        }
    }
    let duplicates = db
        .load_library(&roots)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter(|(index, _)| index % 5 == 0)
        .map(|(_, asset)| asset.path)
        .collect::<HashSet<_>>();
    (root, roots, db, duplicates)
}

fn search_cases(roots: &[String]) -> Vec<(Filter, String)> {
    vec![
        (Filter::All, String::new()),
        (Filter::All, "synthetic".to_string()),
        (Filter::All, "syn".to_string()),
        (Filter::All, "sky".to_string()),
        (Filter::All, "合成".to_string()),
        (Filter::All, "alpha sky".to_string()),
        (Filter::All, "synthetic nomatch".to_string()),
        (Filter::All, "rating:s".to_string()),
        (Filter::All, "-rating:s".to_string()),
        (Filter::All, "is:fav".to_string()),
        (Filter::All, "is:untagged".to_string()),
        (Filter::All, "is:failed".to_string()),
        (Filter::All, "is:damaged".to_string()),
        (Filter::All, "star:>=3".to_string()),
        (Filter::All, "star:2".to_string()),
        (Filter::All, "-star:2".to_string()),
        (Filter::All, "size:>500b".to_string()),
        (Filter::All, "width:>=100".to_string()),
        (Filter::All, "height:<150".to_string()),
        (Filter::All, "ratio:>1".to_string()),
        (Filter::All, "-ratio:>=1".to_string()),
        (Filter::All, "date:2024-02".to_string()),
        (Filter::All, "date:>2024-02-15".to_string()),
        (Filter::All, "date:<=2024".to_string()),
        (Filter::All, "date:2024-02-31".to_string()),
        (Filter::All, "group:角色".to_string()),
        (Filter::All, "name:alpha".to_string()),
        (Filter::All, "-name:alpha".to_string()),
        (Filter::All, "path:lib2".to_string()),
        (Filter::All, "tag:sky".to_string()),
        (Filter::All, "#SKY".to_string()),
        (Filter::All, "-tag:sky".to_string()),
        (Filter::All, "general:girl".to_string()),
        (Filter::All, "-general:girl".to_string()),
        (Filter::All, "source:local".to_string()),
        (Filter::All, "dup:true".to_string()),
        (Filter::All, "dup:true is:fav".to_string()),
        (Filter::Favorites, String::new()),
        (Filter::Rating("s".to_string()), String::new()),
        (Filter::Group("角色: A".to_string()), String::new()),
        (Filter::Tag("sky".to_string()), String::new()),
        (Filter::Tag("SKY".to_string()), String::new()),
        (Filter::Source(PathBuf::from(&roots[1])), String::new()),
        (Filter::Failed, String::new()),
        (Filter::Damaged, String::new()),
        (Filter::Untagged, String::new()),
        (Filter::Favorites, "synthetic".to_string()),
    ]
}

#[test]
fn search_page_matches_memory_filter_sort_and_paging() {
    let (root, roots, db, duplicates) = search_fixture();
    for (filter, text) in search_cases(&roots) {
        let query = SearchQuery::parse(&text);
        for sort in SEARCH_SORTS {
            for ascending in [true, false] {
                let expected =
                    memory_search_paths(&db, &roots, &filter, &query, &duplicates, sort, ascending);
                let full = db
                    .search_page(
                        &roots,
                        SearchPageRequest {
                            filter: &filter,
                            query: &query,
                            sort,
                            ascending,
                            limit: 500,
                            cursor: None,
                            duplicate_paths: Some(&duplicates),
                            include_total: true,
                        },
                    )
                    .unwrap();
                assert_eq!(
                    full.paths, expected,
                    "filter={filter:?} query={text:?} sort={sort:?} ascending={ascending}"
                );
                assert_eq!(full.total, Some(expected.len()));
                assert!(full.next.is_none());
                let mut actual = Vec::new();
                let mut cursor = None;
                let mut pages = 0;
                loop {
                    let page = db
                        .search_page(
                            &roots,
                            SearchPageRequest {
                                filter: &filter,
                                query: &query,
                                sort,
                                ascending,
                                limit: 3,
                                cursor: cursor.as_ref(),
                                duplicate_paths: Some(&duplicates),
                                include_total: false,
                            },
                        )
                        .unwrap();
                    actual.extend(page.paths);
                    pages += 1;
                    assert!(pages < 1_000, "paging loop did not terminate");
                    match page.next {
                        Some(next) => cursor = Some(next),
                        None => break,
                    }
                }
                assert_eq!(
                    actual, expected,
                    "paged filter={filter:?} query={text:?} sort={sort:?} ascending={ascending}"
                );
                let unique = actual.iter().collect::<HashSet<_>>();
                assert_eq!(unique.len(), actual.len(), "duplicate paged paths");
            }
        }
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn search_paths_short_and_mixed_tokens_keep_legacy_semantics() {
    let (root, roots, db, _) = search_fixture();
    let cases = [
        vec!["same".to_string()],
        vec!["syn".to_string()],
        vec!["synthetic".to_string()],
        vec!["alpha".to_string(), "sk".to_string()],
        vec!["synthetic".to_string(), "zz".to_string()],
        vec!["zzzz".to_string(), "a".to_string()],
        vec!["zzzz".to_string()],
        vec!["风景".to_string()],
        vec!["Éclair".to_string()],
        vec!["Éc".to_string(), "air".to_string()],
        vec!["alpha".to_string(), "sky".to_string()],
    ];
    for tokens in cases {
        let legacy = legacy_search_paths(&db, &roots, &tokens);
        let optimized = db.search_paths_in(&roots, &tokens).unwrap();
        assert_eq!(legacy, optimized, "tokens={tokens:?}");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn search_page_edges_and_cursor_validation() {
    let (root, roots, db, duplicates) = search_fixture();
    let filter = Filter::All;
    let query = SearchQuery::parse("");
    assert!(
        db.search_page(
            &roots,
            SearchPageRequest {
                filter: &filter,
                query: &query,
                sort: SearchSort::Name,
                ascending: true,
                limit: 0,
                cursor: None,
                duplicate_paths: None,
                include_total: false,
            }
        )
        .is_err()
    );
    let first = db
        .search_page(
            &roots,
            SearchPageRequest {
                filter: &filter,
                query: &query,
                sort: SearchSort::Name,
                ascending: true,
                limit: 2,
                cursor: None,
                duplicate_paths: None,
                include_total: true,
            },
        )
        .unwrap();
    assert_eq!(first.paths.len(), 2);
    assert_eq!(first.total, Some(64));
    let cursor = first.next.expect("next cursor");
    assert!(
        db.search_page(
            &roots,
            SearchPageRequest {
                filter: &filter,
                query: &query,
                sort: SearchSort::Star,
                ascending: true,
                limit: 2,
                cursor: Some(&cursor),
                duplicate_paths: None,
                include_total: false,
            }
        )
        .is_err()
    );
    let dup_query = SearchQuery::parse("dup:true");
    let empty = db
        .search_page(
            &roots,
            SearchPageRequest {
                filter: &filter,
                query: &dup_query,
                sort: SearchSort::Name,
                ascending: true,
                limit: 10,
                cursor: None,
                duplicate_paths: None,
                include_total: true,
            },
        )
        .unwrap();
    assert!(empty.paths.is_empty());
    assert_eq!(empty.total, Some(0));
    let dup = db
        .search_page(
            &roots,
            SearchPageRequest {
                filter: &filter,
                query: &dup_query,
                sort: SearchSort::Name,
                ascending: true,
                limit: 10,
                cursor: None,
                duplicate_paths: Some(&duplicates),
                include_total: true,
            },
        )
        .unwrap();
    assert!(!dup.paths.is_empty());
    let impossible = SearchQuery::parse("source:webdav");
    assert!(
        db.search_page(
            &roots,
            SearchPageRequest {
                filter: &filter,
                query: &impossible,
                sort: SearchSort::Name,
                ascending: true,
                limit: 10,
                cursor: None,
                duplicate_paths: None,
                include_total: true,
            }
        )
        .unwrap()
        .paths
        .is_empty()
    );
    assert!(
        db.search_page(
            &[],
            SearchPageRequest {
                filter: &filter,
                query: &query,
                sort: SearchSort::Name,
                ascending: true,
                limit: 10,
                cursor: None,
                duplicate_paths: None,
                include_total: false,
            }
        )
        .unwrap()
        .paths
        .is_empty()
    );
    let _ = fs::remove_dir_all(&root);
}

/// 320 行、每个排序键都有大量并列值的合成库：用来覆盖「命中很多 →
/// 走覆盖索引/临时排序」与游标跨并列值翻页。名称全部为 ASCII，
/// 因此排序索引可用；所有名称都含 `synthetic`，自由文本命中全库。
fn broad_search_fixture(rows: usize) -> (PathBuf, Vec<String>, Db) {
    let root = temp_root("search-broad");
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    let roots = vec!["C:\\broad".to_string()];
    let dirs = ["a", "a!", "b", "c", "d", "e", "f", "g"];
    let names = [
        "synthetic_same.jpg",
        "synthetic_Alpha.JPG",
        "synthetic_alpha.jpg",
        "synthetic_beta.png",
        "synthetic_sky_Beta.png",
        "synthetic_omega.webp",
        "synthetic_zeta.png",
        "synthetic_same.jpg",
    ];
    for index in 0..rows {
        let path = PathBuf::from(format!(
            "{}\\{}\\set{index:03}\\{}",
            roots[0],
            dirs[index % dirs.len()],
            names[index % names.len()]
        ));
        db.upsert_meta(
            &roots[0],
            &path,
            None,
            [100u32, 200, 320, 640][index % 4],
            [80u32, 100, 240, 480][index % 4],
            1_000 + (index % 3) as u64 * 500,
            1_700_000_000 + (index % 5) as u64 * 3_600,
            &hash('a'),
            false,
        )
        .unwrap();
    }
    db.conn
        .execute_batch(
            "UPDATE assets SET
                mtime = 1700000000 + (id % 5) * 3600,
                captured_at = CASE WHEN id % 7 = 0 THEN NULL
                                   ELSE 1680000000 + (id % 4) * 86400 END,
                rating = CASE id % 5 WHEN 0 THEN '' WHEN 1 THEN 'G'
                                     WHEN 2 THEN 'S' WHEN 3 THEN 'Q' ELSE 'E' END,
                star = id % 6,
                favorite = id % 2,
                group_name = CASE id % 3 WHEN 0 THEN '角色: A' ELSE '' END;",
        )
        .unwrap();
    (root, roots, db)
}

#[test]
fn search_page_broad_sorts_use_cover_index_and_match_memory() {
    let (root, roots, db) = broad_search_fixture(320);
    let filter = Filter::All;
    let query = SearchQuery::parse("synthetic");
    let duplicates = HashSet::new();
    let limit = 5;
    // 320 > limit * 8（且 >= 256），search_page 会走“命中很多”的分支。
    for sort in SEARCH_SORTS {
        for ascending in [true, false] {
            let expected =
                memory_search_paths(&db, &roots, &filter, &query, &duplicates, sort, ascending);
            assert_eq!(expected.len(), 320);
            let mut actual = Vec::new();
            let mut cursor = None;
            loop {
                let page = db
                    .search_page(
                        &roots,
                        SearchPageRequest {
                            filter: &filter,
                            query: &query,
                            sort,
                            ascending,
                            limit,
                            cursor: cursor.as_ref(),
                            duplicate_paths: None,
                            include_total: false,
                        },
                    )
                    .unwrap();
                actual.extend(page.paths);
                match page.next {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
                assert!(actual.len() <= 320);
            }
            assert_eq!(
                actual, expected,
                "broad paging sort={sort:?} ascending={ascending}"
            );
            let unique = actual.iter().collect::<HashSet<_>>();
            assert_eq!(unique.len(), actual.len(), "duplicate broad paths");
        }
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn search_page_sort_cover_index_matches_order_by() {
    let (root, roots, db) = broad_search_fixture(400);
    let filter = Filter::All;
    let query = SearchQuery::parse("synthetic");
    let parts = query.parts();
    for sort in SEARCH_SORTS {
        let index = if sort == SearchSort::Name {
            Some("idx_assets_name_lower")
        } else {
            sort_cover_index(sort)
        };
        // 只对保留下来的正收益排序验证索引计划；被淘汰的排序继续走临时排序。
        let Some(index) = index else { continue };
        let request = SearchPageRequest {
            filter: &filter,
            query: &query,
            sort,
            ascending: false,
            limit: 5,
            cursor: None,
            duplicate_paths: None,
            include_total: false,
        };
        let mut built = db.build_search_sql(&roots, &request, &parts).unwrap();
        built.force_index = Some(index);
        let mut params = built.where_params.clone();
        params.push(Value::Integer(6));
        let plan = explain_with(&db, &built.page_sql(), &params);
        assert!(
            plan.iter().any(|line| line.contains(index)),
            "sort={sort:?} plan={plan:?}"
        );
        assert!(
            !plan.iter().any(|line| line.contains("TEMP B-TREE")),
            "sort={sort:?} still sorts: {plan:?}"
        );
    }
    // Unicode 名称折叠下 ORDER BY 使用 kanalib_lower，与索引里的
    // lower(name) 不一致；这时不能强推索引，宽查询退回临时排序。
    db.remember_name_fold("Éclair.jpg");
    db.invalidate_name_fold();
    assert_eq!(db.detect_name_fold().unwrap(), NameFold::Unicode);
    let request = SearchPageRequest {
        filter: &filter,
        query: &query,
        sort: SearchSort::Modified,
        ascending: false,
        limit: 5,
        cursor: None,
        duplicate_paths: None,
        include_total: false,
    };
    let mut built = db.build_search_sql(&roots, &request, &parts).unwrap();
    built.force_index = sort_cover_index(SearchSort::Modified);
    let mut params = built.where_params.clone();
    params.push(Value::Integer(6));
    let plan = explain_with(&db, &built.page_sql(), &params);
    assert!(
        plan.iter().any(|line| line.contains("TEMP B-TREE")),
        "unicode fold should not use lower() index: {plan:?}"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn search_page_all_ties_paginate_without_gaps() {
    let (root, roots, db) = broad_search_fixture(300);
    // 所有排序主键都相同：顺序完全由名称/路径 tie-breaker 决定。
    db.conn
        .execute_batch(
            "UPDATE assets SET mtime = 100, captured_at = NULL, star = 0,
                favorite = 0, rating = 'S', bytes = 777, width = 10, height = 10;",
        )
        .unwrap();
    let filter = Filter::All;
    let query = SearchQuery::parse("synthetic");
    let duplicates = HashSet::new();
    for sort in [
        SearchSort::Modified,
        SearchSort::Captured,
        SearchSort::Size,
        SearchSort::Resolution,
        SearchSort::Star,
        SearchSort::Favorite,
        SearchSort::Rating,
    ] {
        for ascending in [true, false] {
            let combo_started = std::time::Instant::now();
            let expected =
                memory_search_paths(&db, &roots, &filter, &query, &duplicates, sort, ascending);
            let mut actual = Vec::new();
            let mut cursor = None;
            let mut first_page = true;
            loop {
                let page = db
                    .search_page(
                        &roots,
                        SearchPageRequest {
                            filter: &filter,
                            query: &query,
                            sort,
                            ascending,
                            limit: 3,
                            cursor: cursor.as_ref(),
                            duplicate_paths: None,
                            include_total: false,
                        },
                    )
                    .unwrap();
                if first_page {
                    first_page = false;
                }
                actual.extend(page.paths);
                match page.next {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
                assert!(actual.len() <= 300);
            }
            assert_eq!(
                actual, expected,
                "all-ties paging sort={sort:?} ascending={ascending}"
            );
            eprintln!(
                "all-ties combo sort={sort:?} ascending={ascending} pages={} ms={:.1}",
                actual.len() / 3,
                combo_started.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn search_page_extent_handles_free_text_with_filters_and_totals() {
    let (root, roots, db) = broad_search_fixture(320);
    let filter = Filter::All;
    let query = SearchQuery::parse("synthetic is:failed");
    let empty = db
        .search_page(
            &roots,
            SearchPageRequest {
                filter: &filter,
                query: &query,
                sort: SearchSort::Modified,
                ascending: false,
                limit: 5,
                cursor: None,
                duplicate_paths: None,
                include_total: false,
            },
        )
        .unwrap();
    assert!(empty.paths.is_empty());
    assert_eq!(empty.total, None);

    // 只有 2 行命中额外筛选：走小结果分支但仍要按完整排序输出。
    db.conn
        .execute_batch(
            "UPDATE assets SET error = 'boom'
             WHERE id IN (SELECT id FROM assets ORDER BY id LIMIT 2);",
        )
        .unwrap();
    let query = SearchQuery::parse("synthetic is:failed");
    let expected = memory_search_paths(
        &db,
        &roots,
        &filter,
        &query,
        &HashSet::new(),
        SearchSort::Modified,
        false,
    );
    assert_eq!(expected.len(), 2);
    let page = db
        .search_page(
            &roots,
            SearchPageRequest {
                filter: &filter,
                query: &query,
                sort: SearchSort::Modified,
                ascending: false,
                limit: 5,
                cursor: None,
                duplicate_paths: None,
                include_total: true,
            },
        )
        .unwrap();
    assert_eq!(page.paths, expected);
    assert_eq!(page.total, Some(2));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn fts_extent_query_plan_prefers_fts_driver() {
    let (root, roots, db) = broad_search_fixture(320);
    let filter = Filter::All;
    let query = SearchQuery::parse("omega");
    let request = SearchPageRequest {
        filter: &filter,
        query: &query,
        sort: SearchSort::Name,
        ascending: true,
        limit: 512,
        cursor: None,
        duplicate_paths: None,
        include_total: false,
    };
    let parts = query.parts();
    let built = db.build_search_sql(&roots, &request, &parts).unwrap();
    let fts = built.fts_query.clone().expect("omega should use FTS");
    let (sql, mut params) = db.fts_extent_query(&roots, &request, &parts, &fts).unwrap();
    params.push(Value::Integer(4097));
    let plan = explain_with(&db, &sql, &params);
    assert!(
        plan.iter().any(|line| line.contains("SCAN assets_fts")),
        "extent should drive from FTS: {plan:?}"
    );
    assert!(
        !plan.iter().any(|line| line.contains("idx_assets_folder")),
        "extent must not scan folder index per asset: {plan:?}"
    );
    let _ = fs::remove_dir_all(&root);
}

fn asset_index_names(db: &Db) -> HashSet<String> {
    let mut statement = db
        .conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'assets'")
        .unwrap();
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap();
    rows.collect::<rusqlite::Result<HashSet<_>>>().unwrap()
}

fn explain(db: &Db, sql: &str) -> Vec<String> {
    let mut statement = db
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap();
    let rows = statement
        .query_map([], |row| row.get::<_, String>(3))
        .unwrap();
    rows.collect::<rusqlite::Result<Vec<_>>>().unwrap()
}

fn explain_with(db: &Db, sql: &str, params: &[Value]) -> Vec<String> {
    let mut statement = db
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap();
    let rows = statement
        .query_map(rusqlite::params_from_iter(params.iter()), |row| {
            row.get::<_, String>(3)
        })
        .unwrap();
    rows.collect::<rusqlite::Result<Vec<_>>>().unwrap()
}

#[test]
fn search_indexes_are_idempotent_and_used() {
    let (root, _, db, _) = search_fixture();
    let names = asset_index_names(&db);
    for expected in [
        "idx_assets_folder_path",
        "idx_assets_rating_nocase",
        "idx_assets_star",
        "idx_assets_favorite",
        "idx_assets_tagged",
        "idx_assets_group_name",
        "idx_assets_bytes",
        "idx_assets_width",
        "idx_assets_height",
        "idx_assets_mtime",
        "idx_assets_error_not_null",
        "idx_assets_damage_not_null",
        "idx_assets_name_lower",
        "idx_assets_sort_modified_desc",
        "idx_assets_sort_captured_desc",
        "idx_assets_sort_size_desc",
        "idx_assets_sort_rating_desc",
    ] {
        assert!(names.contains(expected), "missing index {expected}");
    }
    for removed in [
        "idx_assets_sort_resolution_desc",
        "idx_assets_sort_star_desc",
        "idx_assets_sort_favorite_desc",
    ] {
        assert!(
            !names.contains(removed),
            "retired index still exists: {removed}"
        );
    }
    drop(db);
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    assert_eq!(names, asset_index_names(&db));
    let separator = std::path::MAIN_SEPARATOR as u32;
    let plan = explain(
        &db,
        &format!(
            "SELECT assets.path FROM assets
             ORDER BY lower(assets.name), replace(assets.path, char({separator}), char(1)), assets.id
             LIMIT 5"
        ),
    );
    assert!(
        plan.iter()
            .any(|line| line.contains("idx_assets_name_lower")),
        "name plan: {plan:?}"
    );
    // 非名称排序的覆盖索引必须与 ORDER BY 完全匹配（含并列值 tie-breaker），
    // 否则 SQLite 仍会建临时 B 树。
    for sort in [
        SearchSort::Modified,
        SearchSort::Captured,
        SearchSort::Size,
        SearchSort::Rating,
    ] {
        let index = sort_cover_index(sort).unwrap();
        let primary = sort_primary_expr(sort).unwrap();
        let plan = explain(
            &db,
            &format!(
                "SELECT assets.path FROM assets INDEXED BY {index}
                 ORDER BY {primary} DESC, lower(assets.name),
                          replace(assets.path, char({separator}), char(1)), assets.id
                 LIMIT 5"
            ),
        );
        assert!(
            plan.iter().any(|line| line.contains(index)),
            "{sort:?} plan: {plan:?}"
        );
        assert!(
            !plan.iter().any(|line| line.contains("TEMP B-TREE")),
            "{sort:?} still sorts: {plan:?}"
        );
    }
    let plan = explain(&db, "SELECT assets.path FROM assets WHERE assets.star = 3");
    assert!(
        plan.iter().any(|line| line.contains("idx_assets_star")),
        "star plan: {plan:?}"
    );
    let plan = explain(
        &db,
        "SELECT assets.path FROM assets WHERE assets.rating = 'S' COLLATE NOCASE",
    );
    assert!(
        plan.iter()
            .any(|line| line.contains("idx_assets_rating_nocase")),
        "rating plan: {plan:?}"
    );
    let plan = explain(
        &db,
        "SELECT assets.path FROM assets WHERE assets.folder = 'C:\\lib' AND assets.path > 'a'",
    );
    assert!(
        plan.iter()
            .any(|line| line.contains("idx_assets_folder_path")),
        "folder/path plan: {plan:?}"
    );
    let plan = explain(
        &db,
        "SELECT assets.path FROM assets WHERE assets.error IS NOT NULL",
    );
    assert!(
        plan.iter()
            .any(|line| line.contains("idx_assets_error_not_null")),
        "error plan: {plan:?}"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn name_fold_setting_is_cached_and_updated_by_upsert() {
    let root = temp_root("name-fold");
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    let ascii = PathBuf::from("C:/lib/plain.jpg");
    db.upsert_meta("C:/lib", &ascii, None, 10, 10, 1_000, 1, &hash('a'), false)
        .unwrap();
    let query = SearchQuery::parse("");
    db.search_page(
        &["C:/lib".to_string()],
        SearchPageRequest::new(&Filter::All, &query, SearchSort::Name, true, 10),
    )
    .unwrap();
    assert_eq!(
        db.setting(super::NAME_FOLD_KEY).unwrap().as_deref(),
        Some("0")
    );
    let unicode = PathBuf::from("C:/lib/Éclair.jpg");
    db.upsert_meta(
        "C:/lib",
        &unicode,
        None,
        10,
        10,
        1_000,
        1,
        &hash('b'),
        false,
    )
    .unwrap();
    assert_eq!(
        db.setting(super::NAME_FOLD_KEY).unwrap().as_deref(),
        Some("1")
    );
    drop(db);
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    assert_eq!(
        db.setting(super::NAME_FOLD_KEY).unwrap().as_deref(),
        Some("1")
    );
    let page = db
        .search_page(
            &["C:/lib".to_string()],
            SearchPageRequest::new(&Filter::All, &query, SearchSort::Name, true, 10),
        )
        .unwrap();
    assert_eq!(page.paths.len(), 2);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn migrates_v8_to_v9_and_reads_legacy_saved_searches() {
    use crate::model::SavedSearchView;

    let root = temp_root("v8-v9");
    let db_path = root.join("kanalib.db");
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(super::SCHEMA_V2).unwrap();
        conn.execute_batch(super::SCHEMA_V4).unwrap();
        conn.execute_batch(super::SCHEMA_V5).unwrap();
        conn.execute_batch(super::SCHEMA_V8).unwrap();
        conn.execute(
            "INSERT INTO saved_searches(name, query_json)
             VALUES('旧收藏', '{\"filter\":\"Favorites\",\"query\":\"is:fav\"}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO saved_searches(name, query_json)
             VALUES('旧搜索', '{\"filter\":\"All\",\"query\":\"夕阳\"}')",
            [],
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 8).unwrap();
    }

    {
        let db = Db::open(&db_path).unwrap();
        let saved = db.load_saved_searches().unwrap();
        assert_eq!(saved.len(), 2);
        // 旧行按 id 顺序读取，视图字段为默认语义，updated_at 保持 0。
        assert_eq!(saved[0].name, "旧收藏");
        assert_eq!(saved[0].filter, Filter::Favorites);
        assert_eq!(saved[0].query, "is:fav");
        assert_eq!(saved[0].view, SavedSearchView::default());
        assert!(!saved[0].pinned);
        assert_eq!(saved[0].position, saved[0].id);
        assert_eq!(saved[0].updated_at, 0);
        assert_eq!(saved[1].name, "旧搜索");
        assert_eq!(saved[1].query, "夕阳");

        let conn = Connection::open(&db_path).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, super::SCHEMA_VERSION);
        for column in [
            "sort_key",
            "sort_ascending",
            "view_mode",
            "pane_mode",
            "show_sidebar",
            "show_extensions",
            "pinned",
            "position",
            "updated_at",
        ] {
            let present: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('saved_searches') WHERE name = ?1",
                    [column],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(present, 1, "缺少列 {column}");
        }
        let reverse_index: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'index' AND name = 'idx_collection_assets_asset'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(reverse_index, 1);
        drop(conn);

        // 迁移后新集合顺延在末尾，旧集合视图仍可正常使用。
        let created = db
            .create_saved_search(
                "新集合",
                &Filter::All,
                "新",
                &SavedSearchView {
                    sort_key: "name".into(),
                    ..SavedSearchView::default()
                },
            )
            .unwrap();
        assert_eq!(created.position, 3);
        assert_eq!(created.view.sort_key, "name");
    }

    let backups = fs::read_dir(&root)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains(".bak-v8-"))
        .count();
    assert_eq!(backups, 1);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn saved_search_edit_rename_pin_and_reorder_keep_ids() {
    use crate::model::{DuplicateNameError, OrganizationKind, SavedSearchView};

    let root = temp_root("saved-search-edit");
    let db_path = root.join("kanalib.db");
    let db = Db::open(&db_path).unwrap();
    let view = SavedSearchView {
        sort_key: "name".into(),
        sort_ascending: false,
        view_mode: "icons-lg".into(),
        pane_mode: "split".into(),
        show_sidebar: false,
        show_extensions: true,
    };
    let first = db
        .create_saved_search("收藏", &Filter::Favorites, "is:fav", &view)
        .unwrap();
    assert_eq!(first.view, view);
    assert!(first.updated_at > 0);
    let second = db
        .create_saved_search("全部", &Filter::All, "", &SavedSearchView::default())
        .unwrap();
    assert_eq!(db.load_saved_searches().unwrap()[0].id, first.id);

    let error = db
        .create_saved_search("收藏", &Filter::All, "", &SavedSearchView::default())
        .unwrap_err();
    let duplicate = error
        .downcast_ref::<DuplicateNameError>()
        .expect("duplicate");
    assert_eq!(duplicate.kind, OrganizationKind::SavedSearch);
    assert_eq!(duplicate.name, "收藏");

    // 重命名不改 id，也不改手动顺序。
    let renamed = db.rename_saved_search(second.id, "全部图片").unwrap();
    assert_eq!(renamed.id, second.id);
    assert_eq!(renamed.name, "全部图片");
    assert_eq!(renamed.position, second.position);
    let error = db.rename_saved_search(second.id, "收藏").unwrap_err();
    assert_eq!(
        error.downcast_ref::<DuplicateNameError>().map(|e| e.kind),
        Some(OrganizationKind::SavedSearch)
    );

    // 用当前视图更新：id 与名称不变，内容与视图一起覆盖。
    let updated = db
        .update_saved_search(
            first.id,
            &Filter::Tag("风景".into()),
            "山",
            &SavedSearchView {
                view_mode: "tiles".into(),
                ..view.clone()
            },
        )
        .unwrap();
    assert_eq!(updated.id, first.id);
    assert_eq!(updated.name, "收藏");
    assert_eq!(updated.filter, Filter::Tag("风景".into()));
    assert_eq!(updated.query, "山");
    assert_eq!(updated.view.view_mode, "tiles");
    assert_eq!(updated.view.sort_key, "name");

    // 置顶只改分组，不改手动顺序。
    let pinned = db.set_saved_search_pinned(second.id, true).unwrap();
    assert!(pinned.pinned);
    let ids = db
        .load_saved_searches()
        .unwrap()
        .into_iter()
        .map(|search| search.id)
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![second.id, first.id]);
    db.set_saved_search_pinned(second.id, false).unwrap();

    assert_eq!(
        db.reorder_saved_searches(&[first.id, second.id]).unwrap(),
        2
    );
    assert!(db.reorder_saved_searches(&[first.id]).is_err());

    // 重启后顺序、置顶与视图保持。
    db.set_saved_search_pinned(second.id, true).unwrap();
    drop(db);
    let db = Db::open(&db_path).unwrap();
    let restored = db.load_saved_searches().unwrap();
    assert_eq!(restored[0].id, second.id);
    assert!(restored[0].pinned);
    assert_eq!(restored[1].id, first.id);
    assert_eq!(restored[1].position, 1);
    assert_eq!(restored[1].view.view_mode, "tiles");
    assert_eq!(restored[1].query, "山");
    assert_eq!(db.delete_saved_search(first.id).unwrap(), 1);
    assert_eq!(db.load_saved_searches().unwrap().len(), 1);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn collections_track_batches_counts_and_survive_asset_deletion() {
    use crate::model::{DuplicateNameError, OrganizationKind};

    let root = temp_root("collections");
    let db_path = root.join("kanalib.db");
    let db = Db::open(&db_path).unwrap();
    let a = PathBuf::from("C:\\lib\\a.png");
    let b = PathBuf::from("C:\\lib\\b.png");
    let c = PathBuf::from("C:\\lib\\c.png");
    for (path, seed) in [(&a, 'a'), (&b, 'b'), (&c, 'c')] {
        db.upsert_meta("C:\\lib", path, None, 10, 20, 100, 10, &hash(seed), false)
            .unwrap();
    }

    let trip = db.create_collection("旅行").unwrap();
    let picks = db.create_collection("精选").unwrap();
    assert_eq!(trip.kind, "manual");
    assert_eq!(trip.asset_count, 0);
    let error = db.create_collection("旅行").unwrap_err();
    assert_eq!(
        error.downcast_ref::<DuplicateNameError>().map(|e| e.kind),
        Some(OrganizationKind::Collection)
    );

    assert_eq!(
        db.add_assets_to_collection(trip.id, &[a.clone(), b.clone()])
            .unwrap(),
        2
    );
    // 重复加入幂等；同一资产可属于多个相册。
    assert_eq!(
        db.add_assets_to_collection(trip.id, std::slice::from_ref(&a))
            .unwrap(),
        0
    );
    assert_eq!(
        db.add_assets_to_collection(picks.id, std::slice::from_ref(&a))
            .unwrap(),
        1
    );
    assert_eq!(db.collection_asset_count(trip.id).unwrap(), 2);
    assert_eq!(db.collection_asset_count(picks.id).unwrap(), 1);
    let listed = db.load_collections().unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(
        listed
            .iter()
            .find(|collection| collection.id == trip.id)
            .unwrap()
            .asset_count,
        2
    );
    assert_eq!(
        db.collection_paths(trip.id).unwrap(),
        vec![a.clone(), b.clone()]
    );
    assert_eq!(db.load_collection_assets(trip.id).unwrap().len(), 2);
    assert_eq!(db.asset_collections(&a).unwrap().len(), 2);

    let renamed = db.rename_collection(trip.id, "旅行 2026").unwrap();
    assert_eq!(renamed.id, trip.id);
    assert_eq!(renamed.asset_count, 2);
    assert!(db.rename_collection(picks.id, "旅行 2026").is_err());
    assert_eq!(
        db.remove_assets_from_collection(trip.id, std::slice::from_ref(&b))
            .unwrap(),
        1
    );
    assert_eq!(db.collection_asset_count(trip.id).unwrap(), 1);

    // 导出只写路径清单，已存在的目标拒绝覆盖。
    let export = root.join("trip.txt");
    assert_eq!(db.export_collection_paths(trip.id, &export).unwrap(), 1);
    let content = fs::read_to_string(&export).unwrap();
    assert_eq!(content, format!("{}\n", a.display()));
    assert!(db.export_collection_paths(trip.id, &export).is_err());

    // 删除相册只删关系，资产仍在。
    assert_eq!(db.delete_collection(trip.id).unwrap(), 1);
    assert_eq!(db.load_folder("C:\\lib").unwrap().len(), 3);
    assert_eq!(db.collection_asset_count(picks.id).unwrap(), 1);
    let orphan: i64 = db
        .conn
        .query_row(
            "SELECT COUNT(*) FROM collection_assets WHERE collection_id = ?1",
            [trip.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(orphan, 0);

    // 删除资产时级联清理关系行。
    assert_eq!(db.delete_assets(std::slice::from_ref(&a)).unwrap(), 1);
    assert_eq!(db.collection_asset_count(picks.id).unwrap(), 0);
    let relations: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM collection_assets", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(relations, 0);

    // 来源移除只清关系行，资产行与相册本身保留。
    db.add_assets_to_collection(picks.id, &[b.clone(), c.clone()])
        .unwrap();
    assert_eq!(db.forget_source_collections("C:\\lib").unwrap(), 2);
    assert_eq!(db.collection_asset_count(picks.id).unwrap(), 0);
    assert_eq!(db.load_folder("C:\\lib").unwrap().len(), 2);

    drop(db);
    // 重启后相册与计数保持。
    let db = Db::open(&db_path).unwrap();
    assert_eq!(db.load_collections().unwrap().len(), 1);
    assert_eq!(db.load_collections().unwrap()[0].name, "精选");
    assert_eq!(db.load_collections().unwrap()[0].asset_count, 0);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn migrates_v10_to_v11_adds_mtime_ns_without_touching_rows() {
    let root = temp_root("v10-v11");
    let db_path = root.join("kanalib.db");
    let path = PathBuf::from("C:\\lib\\a.png");
    {
        let db = Db::open(&db_path).unwrap();
        db.upsert_meta("C:\\lib", &path, None, 10, 20, 100, 10, &hash('a'), false)
            .unwrap();
    }
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch("ALTER TABLE assets DROP COLUMN mtime_ns;")
            .unwrap();
        conn.pragma_update(None, "user_version", 10).unwrap();
    }
    let db = Db::open(&db_path).unwrap();
    {
        let conn = Connection::open(&db_path).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, super::SCHEMA_VERSION);
        let has_mtime_ns: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('assets') WHERE name = 'mtime_ns'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(has_mtime_ns, 1);
    }
    assert_eq!(db.stored_meta(&path).unwrap().unwrap().mtime_ns, None);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn subsecond_mtime_is_stored_and_guards_same_second_rewrites() {
    let root = temp_root("mtime-ns");
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    let path = PathBuf::from("C:\\lib\\a.png");
    db.upsert_meta_precise(
        "C:\\lib",
        &path,
        None,
        10,
        20,
        100,
        10,
        123_456_789,
        &hash('a'),
        false,
    )
    .unwrap();
    let meta = db.stored_meta(&path).unwrap().unwrap();
    assert_eq!(meta.mtime_ns, Some(123_456_789));
    assert!(meta.content_if_current_at(10, 123_456_789, 100).is_some());
    assert!(
        meta.content_if_current_at(10, 123_456_790, 100).is_none(),
        "a same-second change must not reuse the old hashes"
    );
    let _ = fs::remove_dir_all(&root);
}

#[cfg(windows)]
#[test]
fn lossy_path_collisions_stay_distinct_in_database() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    let root = temp_root("path-key-surrogate");
    let db = Db::open(&root.join("kanalib.db")).unwrap();
    let make_path = |unit: u16| {
        PathBuf::from(OsString::from_wide(&[
            'C' as u16,
            ':' as u16,
            '\\' as u16,
            unit,
            '.' as u16,
            'p' as u16,
            'n' as u16,
            'g' as u16,
        ]))
    };
    let first = make_path(0xD800);
    let second = make_path(0xD801);
    for path in [&first, &second] {
        db.upsert_meta("C:\\", path, None, 10, 20, 100, 10, &hash('a'), false)
            .unwrap();
    }
    let assets = db.load_library(&["C:\\".to_string()]).unwrap();
    assert_eq!(assets.len(), 2);
    assert!(assets.iter().any(|asset| asset.path == first));
    assert!(assets.iter().any(|asset| asset.path == second));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn deleting_source_row_cascades_collection_links() {
    let root = temp_root("collection-source-cascade");
    let db_path = root.join("kanalib.db");
    let path = PathBuf::from("C:\\lib\\a.png");
    let collection_id = {
        let db = Db::open(&db_path).unwrap();
        db.upsert_meta("C:\\lib", &path, None, 10, 20, 100, 10, &hash('a'), false)
            .unwrap();
        let collection = db.create_collection("相册").unwrap();
        db.add_assets_to_collection(collection.id, std::slice::from_ref(&path))
            .unwrap();
        collection.id
    };
    {
        // 直接删来源行：外键链 sources → assets → collection_assets。
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute("DELETE FROM sources WHERE locator = ?1", ["C:\\lib"])
            .unwrap();
        let assets: i64 = conn
            .query_row("SELECT COUNT(*) FROM assets", [], |row| row.get(0))
            .unwrap();
        let links: i64 = conn
            .query_row("SELECT COUNT(*) FROM collection_assets", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!((assets, links), (0, 0));
    }
    let db = Db::open(&db_path).unwrap();
    assert_eq!(db.collection_asset_count(collection_id).unwrap(), 0);
    assert!(db.load_collections().unwrap()[0].asset_count == 0);
    let _ = fs::remove_dir_all(&root);
}
