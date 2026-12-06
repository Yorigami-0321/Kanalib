use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::model::{Filter, SavedSearch, SavedSearchView};

use super::*;

pub(super) const SCHEMA_V2: &str = r#"
CREATE TABLE IF NOT EXISTS sources (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    locator TEXT NOT NULL DEFAULT '',
    config_json TEXT NOT NULL DEFAULT '{}',
    read_only INTEGER NOT NULL DEFAULT 1,
    last_sync_at INTEGER,
    sync_cursor TEXT,
    UNIQUE(kind, locator)
);
CREATE TABLE IF NOT EXISTS assets (
    id INTEGER PRIMARY KEY,
    source_id INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    folder TEXT NOT NULL,
    name TEXT NOT NULL,
    -- v10（F-040）：新库直接建列；v9 及更早的库由 `ensure_media_kind_column` 补列。
    media_kind TEXT NOT NULL DEFAULT 'image',
    mime TEXT NOT NULL DEFAULT '',
    width INTEGER NOT NULL DEFAULT 0,
    height INTEGER NOT NULL DEFAULT 0,
    bytes INTEGER NOT NULL DEFAULT 0,
    mtime INTEGER NOT NULL DEFAULT 0,
    -- v11：同一秒内同字节数的覆盖写入需要亚秒精度才能识别；旧库为 NULL（未知）。
    mtime_ns INTEGER,
    captured_at INTEGER,
    sha1 TEXT,
    blake3 TEXT,
    phash INTEGER,
    thumb TEXT NOT NULL DEFAULT '',
    group_name TEXT NOT NULL DEFAULT '',
    rating TEXT NOT NULL DEFAULT '',
    tags_json TEXT NOT NULL DEFAULT '[]',
    tags_text TEXT NOT NULL DEFAULT '',
    tagged INTEGER NOT NULL DEFAULT 0,
    favorite INTEGER NOT NULL DEFAULT 0,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    exif_state TEXT NOT NULL DEFAULT '',
    thumb_state TEXT NOT NULL DEFAULT '',
    tag_state TEXT NOT NULL DEFAULT '',
    tag_attempts INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    damage TEXT,
    deleted_at INTEGER,
    UNIQUE(source_id, path)
);
CREATE INDEX IF NOT EXISTS idx_assets_folder ON assets(folder);
CREATE INDEX IF NOT EXISTS idx_assets_path ON assets(path);
CREATE INDEX IF NOT EXISTS idx_assets_sha1 ON assets(sha1);
CREATE INDEX IF NOT EXISTS idx_assets_phash ON assets(phash);
CREATE TABLE IF NOT EXISTS tags (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    category TEXT NOT NULL DEFAULT '',
    vocab_index INTEGER,
    threshold_override REAL,
    parent_id INTEGER REFERENCES tags(id) ON DELETE SET NULL,
    color TEXT,
    alias_of INTEGER
);
CREATE TABLE IF NOT EXISTS asset_tags (
    asset_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    confidence REAL NOT NULL DEFAULT 0,
    origin TEXT NOT NULL DEFAULT 'auto',
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY(asset_id, tag_id, origin)
);
CREATE INDEX IF NOT EXISTS idx_asset_tags_tag ON asset_tags(tag_id);
CREATE TABLE IF NOT EXISTS collections (
    id INTEGER PRIMARY KEY,
    source_id INTEGER REFERENCES sources(id) ON DELETE CASCADE,
    locator TEXT NOT NULL DEFAULT '',
    name TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS collection_assets (
    collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    asset_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    PRIMARY KEY(collection_id, asset_id)
);
CREATE TABLE IF NOT EXISTS jobs (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    asset_id INTEGER REFERENCES assets(id) ON DELETE CASCADE,
    priority INTEGER NOT NULL DEFAULT 0,
    state TEXT NOT NULL DEFAULT 'pending',
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    run_after INTEGER
);
CREATE TABLE IF NOT EXISTS saved_searches (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    query_json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE VIRTUAL TABLE IF NOT EXISTS assets_fts USING fts5(
    name,
    path,
    tags_text,
    content='assets',
    content_rowid='id',
    tokenize='trigram'
);
CREATE TRIGGER IF NOT EXISTS assets_ai AFTER INSERT ON assets BEGIN
    INSERT INTO assets_fts(rowid, name, path, tags_text)
    VALUES (new.id, new.name, new.path, new.tags_text);
END;
CREATE TRIGGER IF NOT EXISTS assets_ad AFTER DELETE ON assets BEGIN
    INSERT INTO assets_fts(assets_fts, rowid, name, path, tags_text)
    VALUES ('delete', old.id, old.name, old.path, old.tags_text);
END;
CREATE TRIGGER IF NOT EXISTS assets_au AFTER UPDATE OF name, path, tags_text ON assets BEGIN
    INSERT INTO assets_fts(assets_fts, rowid, name, path, tags_text)
    VALUES ('delete', old.id, old.name, old.path, old.tags_text);
    INSERT INTO assets_fts(rowid, name, path, tags_text)
    VALUES (new.id, new.name, new.path, new.tags_text);
END;
"#;

pub(super) const SCHEMA_V4: &str = r#"
CREATE TABLE IF NOT EXISTS duplicate_reviews (
    group_key TEXT PRIMARY KEY,
    state TEXT NOT NULL DEFAULT 'pending',
    keeper_path TEXT,
    member_count INTEGER NOT NULL DEFAULT 0,
    signature TEXT NOT NULL DEFAULT '',
    reviewed_at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX IF NOT EXISTS idx_duplicate_reviews_state ON duplicate_reviews(state);
"#;

pub(super) const SCHEMA_V5: &str = r#"
DELETE FROM jobs
WHERE kind = 'tag'
  AND id NOT IN (SELECT MIN(id) FROM jobs WHERE kind = 'tag' GROUP BY asset_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_jobs_kind_asset ON jobs(kind, asset_id);
CREATE INDEX IF NOT EXISTS idx_jobs_state_kind ON jobs(kind, state, priority);
"#;

/// v8：每个资产每类只保留有限个模型候选（含阈值下分数），供阈值重算与低置信度审核。
/// 主键 (asset_id, tag) 同时承担按资产的查询索引；只有 top-K 候选落库，行数有上限。
pub(super) const SCHEMA_V8: &str = r#"
CREATE TABLE IF NOT EXISTS asset_scores (
    asset_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    tag TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT '',
    score REAL NOT NULL DEFAULT 0,
    vocab_index INTEGER,
    review_state TEXT NOT NULL DEFAULT 'pending',
    reviewed_at INTEGER,
    PRIMARY KEY(asset_id, tag)
);
CREATE INDEX IF NOT EXISTS idx_asset_scores_review
    ON asset_scores(review_state, category);
CREATE INDEX IF NOT EXISTS idx_tags_threshold_override
    ON tags(threshold_override) WHERE threshold_override IS NOT NULL;
"#;

/// v9：智能集合补齐排序/视图状态、置顶与手动顺序；手动相册补反向索引。
///
/// 新增列一律带默认值，v8 及更早写入的 `saved_searches` 行不需要改写：
/// `query_json` 仍只保存 filter/query，旧行读取后视图字段就是默认语义，
/// `updated_at = 0` 表示「迁移前的集合」。
///
/// `ALTER TABLE ADD COLUMN` 不是幂等语句，因此列添加放在 `ensure_saved_search_columns`
/// 里按 `PRAGMA table_info` 守卫；本常量只保留可重复执行的索引与顺序回填。
pub(super) const SCHEMA_V9: &str = r#"
CREATE INDEX IF NOT EXISTS idx_saved_searches_order
    ON saved_searches(pinned DESC, position, id);
CREATE INDEX IF NOT EXISTS idx_collection_assets_asset
    ON collection_assets(asset_id);
"#;

/// v9 新增的集合列；顺序即写入顺序。
pub(super) const SAVED_SEARCH_V9_COLUMNS: &[(&str, &str)] = &[
    ("sort_key", "TEXT NOT NULL DEFAULT ''"),
    ("sort_ascending", "INTEGER NOT NULL DEFAULT 1"),
    ("view_mode", "TEXT NOT NULL DEFAULT ''"),
    ("pane_mode", "TEXT NOT NULL DEFAULT ''"),
    ("show_sidebar", "INTEGER NOT NULL DEFAULT 1"),
    ("show_extensions", "INTEGER NOT NULL DEFAULT 1"),
    ("pinned", "INTEGER NOT NULL DEFAULT 0"),
    ("position", "INTEGER NOT NULL DEFAULT 0"),
    ("updated_at", "INTEGER NOT NULL DEFAULT 0"),
];

pub(super) fn table_exists(conn: &Connection, name: &str) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

pub(super) fn table_row_count(conn: &Connection, name: &str) -> Result<i64> {
    conn.query_row(&format!("SELECT COUNT(*) FROM \"{name}\""), [], |row| {
        row.get(0)
    })
    .with_context(|| format!("统计表 {name} 行数"))
}

pub(super) fn migration_version(path: &Path) -> Result<Option<i64>> {
    if !path.exists() {
        return Ok(None);
    }
    let conn = Connection::open(path)?;
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap_or(0);
    if version >= SCHEMA_VERSION {
        return Ok(None);
    }
    let has_assets: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'assets'",
        [],
        |row| row.get(0),
    )?;
    if has_assets == 0 {
        return Ok(None);
    }
    Ok(Some(version))
}

pub(super) fn backup_database(path: &Path, version: i64) -> Result<()> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let file_name = path
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "kanalib.db".into());
    let mut backup = path.with_file_name(format!("{file_name}.bak-v{version}-{stamp}"));
    let mut attempt = 1u32;
    while backup.exists() {
        backup = path.with_file_name(format!("{file_name}.bak-v{version}-{stamp}-{attempt}"));
        attempt += 1;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id();
    let temp = path.with_file_name(format!(".{file_name}.{pid}-{nonce}.tmp"));

    // 用 SQLite Backup API 复制一致快照；逐文件复制主库/-wal 会在并发写入时得到
    // 不同时刻的三份文件，-shm 也不应作为备份的一部分。
    let result = copy_database_view(path, &temp);
    if let Err(error) = result {
        let _ = fs::remove_file(&temp);
        return Err(error).with_context(|| format!("backup database to {}", backup.display()));
    }
    if let Err(error) = fs::rename(&temp, &backup) {
        let _ = fs::remove_file(&temp);
        return Err(error).with_context(|| format!("rename backup to {}", backup.display()));
    }
    log::warn!(
        "migrating database from v{version}; backup at {}",
        backup.display()
    );
    Ok(())
}

fn copy_database_view(path: &Path, temp: &Path) -> Result<()> {
    let source =
        Connection::open(path).with_context(|| format!("打开源数据库 {}", path.display()))?;
    source.busy_timeout(Duration::from_secs(5))?;
    // checkpoint 只用于减少 WAL 体积；即使失败，Backup API 仍复制当前事务视图。
    let _ = source.query_row("PRAGMA wal_checkpoint(FULL)", [], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    });

    let mut target =
        Connection::open(temp).with_context(|| format!("创建备份临时文件 {}", temp.display()))?;
    target.busy_timeout(Duration::from_secs(5))?;
    {
        let backup = Backup::new(&source, &mut target)
            .with_context(|| format!("启动数据库备份到 {}", temp.display()))?;
        let mut busy_retries = 0u32;
        loop {
            match backup.step(1024)? {
                StepResult::Done => break,
                StepResult::More => busy_retries = 0,
                _ => {
                    busy_retries += 1;
                    if busy_retries > 200 {
                        bail!("源数据库持续被占用，备份在 10 秒内未能完成");
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
    // 备份产物改成 DELETE 模式，恢复时只依赖单个文件。
    let _: String = target
        .query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))
        .unwrap_or_default();
    Ok(())
}

pub(super) fn ensure_asset_columns(conn: &Connection) -> Result<()> {
    let mut statement = conn.prepare("PRAGMA table_info(assets)")?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !columns.iter().any(|column| column == "tag_attempts") {
        conn.execute_batch(
            "ALTER TABLE assets ADD COLUMN tag_attempts INTEGER NOT NULL DEFAULT 0;
             UPDATE assets SET tag_attempts = 3 WHERE tag_state = 'error';",
        )?;
    }
    if !columns.iter().any(|column| column == "favorite") {
        conn.execute_batch("ALTER TABLE assets ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;")?;
    }
    if !columns.iter().any(|column| column == "star") {
        conn.execute_batch("ALTER TABLE assets ADD COLUMN star INTEGER NOT NULL DEFAULT 0;")?;
    }
    if !columns.iter().any(|column| column == "damage") {
        conn.execute_batch("ALTER TABLE assets ADD COLUMN damage TEXT;")?;
    }
    if !columns.iter().any(|column| column == "exif_state") {
        conn.execute_batch("ALTER TABLE assets ADD COLUMN exif_state TEXT NOT NULL DEFAULT '';")?;
    }
    if !columns.iter().any(|column| column == "captured_at") {
        conn.execute_batch("ALTER TABLE assets ADD COLUMN captured_at INTEGER;")?;
    }
    if !columns.iter().any(|column| column == "metadata_json") {
        conn.execute_batch(
            "ALTER TABLE assets ADD COLUMN metadata_json TEXT NOT NULL DEFAULT '{}';",
        )?;
    }
    if !columns.iter().any(|column| column == "mtime_ns") {
        conn.execute_batch("ALTER TABLE assets ADD COLUMN mtime_ns INTEGER;")?;
        log::info!("v11: added assets.mtime_ns (existing rows unknown)");
    }
    // v10：`migrate` 已加列，这里再按列名守卫一次，覆盖「user_version 已写、
    // ALTER 前进程被杀」的窗口，以及跳过 migrate 的只读/手工打开。
    ensure_media_kind_column(conn)?;
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_assets_captured_at ON assets(captured_at);",
    )?;
    Ok(())
}

/// v9 → v10：补 `assets.media_kind`。
///
/// 老库（v9 及更早）没有这一列，旧行一律按 `'image'` 解释：`ALTER TABLE ... NOT NULL
/// DEFAULT 'image'` 让既有行读出该默认值，不需要回填或重写全表。列已存在时不做任何事，
/// 因此迁移中途失败后重开可以继续。
pub(super) fn ensure_media_kind_column(conn: &Connection) -> Result<()> {
    let mut statement = conn.prepare("PRAGMA table_info(assets)")?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if columns.iter().any(|column| column == "media_kind") {
        return Ok(());
    }
    conn.execute_batch("ALTER TABLE assets ADD COLUMN media_kind TEXT NOT NULL DEFAULT 'image';")?;
    log::info!("v10: added assets.media_kind (existing rows are images)");
    Ok(())
}

/// 搜索/筛选下推使用的幂等索引；不改变 schema 版本，重复打开无副作用。
pub(super) fn ensure_search_indexes(conn: &Connection) -> Result<()> {
    let separator = std::path::MAIN_SEPARATOR as u32;
    // 非名称排序的覆盖索引：列顺序与 `sort_primary_expr` + ORDER BY 完全一致，
    // 使命中很多的查询可以直接按索引顺序扫描并在取满一页后停止，不再对全部
    // 命中做临时 B 树排序。只建默认的降序方向（所有非名称排序的 UI 默认值）；
    // 升序仍走临时排序。索引里不重复写 `id`：普通索引自带 rowid 作为最后的
    // tie-breaker，且隐式 rowid 升序正好等于 `assets.id ASC`。
    conn.execute_batch(&format!(
        "CREATE INDEX IF NOT EXISTS idx_assets_sort_modified_desc
             ON assets(mtime DESC, lower(name) ASC, replace(path, char({separator}), char(1)) ASC);
         CREATE INDEX IF NOT EXISTS idx_assets_sort_captured_desc
             ON assets(COALESCE(captured_at, mtime) DESC, lower(name) ASC,
                       replace(path, char({separator}), char(1)) ASC);
         CREATE INDEX IF NOT EXISTS idx_assets_sort_size_desc
             ON assets(bytes DESC, lower(name) ASC, replace(path, char({separator}), char(1)) ASC);
         CREATE INDEX IF NOT EXISTS idx_assets_sort_rating_desc
             ON assets(CASE lower(rating) WHEN 'g' THEN 1 WHEN 's' THEN 2
                          WHEN 'q' THEN 3 WHEN 'e' THEN 4 ELSE 0 END DESC,
                       lower(name) ASC, replace(path, char({separator}), char(1)) ASC);"
    ))?;
    // 第四轮基准显示低基数的 Star/Favorite 与收益不足的 Resolution 用覆盖
    // 索引反而更慢；清掉开发/基准库可能留下的旧索引，避免查询计划退化。
    conn.execute_batch(
        "DROP INDEX IF EXISTS idx_assets_sort_resolution_desc;
         DROP INDEX IF EXISTS idx_assets_sort_star_desc;
         DROP INDEX IF EXISTS idx_assets_sort_favorite_desc;",
    )?;
    conn.execute_batch(&format!(
        "CREATE INDEX IF NOT EXISTS idx_assets_folder_path ON assets(folder, path);
         CREATE INDEX IF NOT EXISTS idx_assets_rating_nocase ON assets(rating COLLATE NOCASE);
         CREATE INDEX IF NOT EXISTS idx_assets_star ON assets(star);
         CREATE INDEX IF NOT EXISTS idx_assets_favorite ON assets(favorite);
         CREATE INDEX IF NOT EXISTS idx_assets_tagged ON assets(tagged);
         CREATE INDEX IF NOT EXISTS idx_assets_group_name ON assets(group_name);
         CREATE INDEX IF NOT EXISTS idx_assets_bytes ON assets(bytes);
         CREATE INDEX IF NOT EXISTS idx_assets_width ON assets(width);
         CREATE INDEX IF NOT EXISTS idx_assets_height ON assets(height);
         CREATE INDEX IF NOT EXISTS idx_assets_mtime ON assets(mtime);
         CREATE INDEX IF NOT EXISTS idx_assets_error_not_null ON assets(error) WHERE error IS NOT NULL;
         CREATE INDEX IF NOT EXISTS idx_assets_damage_not_null ON assets(damage) WHERE damage IS NOT NULL;
         CREATE INDEX IF NOT EXISTS idx_assets_name_lower
             ON assets(lower(name), replace(path, char({separator}), char(1)), id);"
    ))?;
    Ok(())
}

pub(super) fn ensure_tag_columns(conn: &Connection) -> Result<()> {
    let mut statement = conn.prepare("PRAGMA table_info(tags)")?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    if !columns.iter().any(|column| column == "alias_of") {
        conn.execute_batch("ALTER TABLE tags ADD COLUMN alias_of INTEGER;")?;
    }
    conn.execute_batch("CREATE INDEX IF NOT EXISTS idx_tags_alias_of ON tags(alias_of);")?;
    Ok(())
}

/// 缩略图缓存淘汰后，用这张表把丢失的 512 档从原图按需重建。
pub(super) fn ensure_thumb_sources(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS thumb_sources (
            thumb TEXT PRIMARY KEY,
            source TEXT NOT NULL,
            mtime INTEGER NOT NULL DEFAULT 0,
            bytes INTEGER NOT NULL DEFAULT 0,
            orientation INTEGER NOT NULL DEFAULT 1
        );",
    )?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM thumb_sources", [], |row| row.get(0))?;
    if count == 0 {
        conn.execute_batch(
            "INSERT OR IGNORE INTO thumb_sources(thumb, source, mtime, bytes, orientation)
             SELECT thumb, path, mtime, bytes,
                    COALESCE(CAST(json_extract(metadata_json, '$.orientation') AS INTEGER), 1)
             FROM assets WHERE thumb <> '';",
        )?;
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
pub(super) struct SavedSearchPayload {
    pub(super) filter: Filter,
    #[serde(default)]
    pub(super) query: String,
}

/// 集合查询列顺序必须与 `row_to_saved_search` 一一对应。
pub(super) const SAVED_SEARCH_COLUMNS: &str = "id, name, query_json, sort_key, sort_ascending, view_mode, \
     pane_mode, show_sidebar, show_extensions, pinned, position, updated_at";

/// 旧行的 `query_json` 只含 filter/query；解析失败时退回「全部 + 空搜索」而不是报错，
/// 与 v8 之前的读取行为一致。
pub(super) fn row_to_saved_search(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavedSearch> {
    let payload: Option<SavedSearchPayload> = serde_json::from_str(&row.get::<_, String>(2)?).ok();
    Ok(SavedSearch {
        id: row.get(0)?,
        name: row.get(1)?,
        filter: payload
            .as_ref()
            .map(|payload| payload.filter.clone())
            .unwrap_or(Filter::All),
        query: payload.map(|payload| payload.query).unwrap_or_default(),
        view: SavedSearchView {
            sort_key: row.get(3)?,
            sort_ascending: row.get::<_, i64>(4)? != 0,
            view_mode: row.get(5)?,
            pane_mode: row.get(6)?,
            show_sidebar: row.get::<_, i64>(7)? != 0,
            show_extensions: row.get::<_, i64>(8)? != 0,
        },
        pinned: row.get::<_, i64>(9)? != 0,
        position: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

/// v9 集合列：逐列检查后补齐，保证迁移中途失败后重开可以继续而不是报重复列。
pub(super) fn ensure_saved_search_columns(conn: &Connection) -> Result<()> {
    let mut statement = conn.prepare("PRAGMA table_info(saved_searches)")?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    for (name, declaration) in SAVED_SEARCH_V9_COLUMNS {
        if !columns.iter().any(|column| column == name) {
            conn.execute_batch(&format!(
                "ALTER TABLE saved_searches ADD COLUMN {name} {declaration};"
            ))?;
        }
    }
    // 迁移前的集合没有手动顺序：用 id 作为初始顺序；新集合写入 position >= 1，不受影响。
    conn.execute_batch("UPDATE saved_searches SET position = id WHERE position = 0;")?;
    Ok(())
}

pub(super) fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap_or(0);
    if version >= SCHEMA_VERSION {
        return Ok(());
    }
    let mut statement = conn
        .prepare("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'assets'")?;
    let has_assets: i64 = statement.query_row([], |row| row.get(0))?;
    let mut old = false;
    if has_assets > 0 {
        let mut statement = conn.prepare("PRAGMA table_info(assets)")?;
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        old = !columns
            .iter()
            .any(|column| column == "id" || column == "sha1");
    }
    if old {
        migrate_v1(conn)?;
    } else {
        conn.execute_batch(SCHEMA_V2)?;
    }
    conn.execute_batch(SCHEMA_V4)?;
    conn.execute_batch(SCHEMA_V5)?;
    conn.execute_batch(SCHEMA_V8)?;
    ensure_saved_search_columns(conn)?;
    conn.execute_batch(SCHEMA_V9)?;
    // v10（F-040）：视频作为新的 media_kind 需要 assets.media_kind；v9 库在此补列，
    // 既有行保持 'image'（读取语义不变），新库的表在 SCHEMA_V2 里已带该列。
    ensure_media_kind_column(conn)?;
    ensure_asset_columns(conn)?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

pub(super) fn migrate_v1(conn: &Connection) -> Result<()> {
    let mut statement = conn.prepare(
        "SELECT path, folder, width, height, bytes, mtime, thumb, group_name, rating,
                tags_json, tagged, error
         FROM assets",
    )?;
    let rows = statement
        .query_map([], |row| {
            Ok(OldAsset {
                path: row.get(0)?,
                folder: row.get(1)?,
                width: row.get(2)?,
                height: row.get(3)?,
                bytes: row.get(4)?,
                mtime: row.get(5)?,
                thumb: row.get(6)?,
                group_name: row.get(7)?,
                rating: row.get(8)?,
                tags_json: row.get(9)?,
                tagged: row.get(10)?,
                error: row.get(11)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);

    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("DROP INDEX IF EXISTS idx_assets_folder;")?;
    tx.execute_batch("ALTER TABLE assets RENAME TO assets_v1;")?;
    tx.execute_batch(SCHEMA_V2)?;

    let folders = rows
        .iter()
        .map(|row| row.folder.clone())
        .collect::<HashSet<_>>();
    let mut source_ids = HashMap::new();
    for folder in folders {
        let config = serde_json::json!({ "path": folder }).to_string();
        tx.execute(
            "INSERT OR IGNORE INTO sources(kind, name, locator, config_json, read_only)
             VALUES('local', ?1, ?1, ?2, 1)",
            params![folder, config],
        )?;
        let id: i64 = tx.query_row(
            "SELECT id FROM sources WHERE kind = 'local' AND locator = ?1",
            [&folder],
            |row| row.get(0),
        )?;
        source_ids.insert(folder, id);
    }

    for row in rows {
        let tags = serde_json::from_str::<Vec<TagHit>>(&row.tags_json).unwrap_or_default();
        let tags_text = tags
            .iter()
            .map(|hit| hit.tag.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let name = Path::new(&row.path)
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
            .unwrap_or_else(|| row.path.clone());
        let source_id = source_ids
            .get(&row.folder)
            .copied()
            .context("missing local source during migration")?;
        tx.execute(
            "INSERT INTO assets(
                source_id, path, folder, name, media_kind, mime, width, height, bytes, mtime,
                thumb, group_name, rating, tags_json, tags_text, tagged, error
             ) VALUES(?1, ?2, ?3, ?4, 'image', ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                source_id,
                row.path,
                row.folder,
                name,
                mime_for(Path::new(&row.path)),
                row.width,
                row.height,
                row.bytes,
                row.mtime,
                row.thumb,
                row.group_name,
                row.rating,
                row.tags_json,
                tags_text,
                row.tagged,
                row.error,
            ],
        )?;
        let asset_id = tx.last_insert_rowid();
        for tag in &tags {
            let tag_id = upsert_tag(&tx, tag)?;
            tx.execute(
                "INSERT OR IGNORE INTO asset_tags(asset_id, tag_id, confidence, origin)
                 VALUES(?1, ?2, ?3, 'auto')",
                params![asset_id, tag_id, tag.score as f64],
            )?;
        }
    }
    tx.execute_batch("DROP TABLE assets_v1;")?;
    tx.commit()?;
    conn.execute("INSERT INTO assets_fts(assets_fts) VALUES('rebuild')", [])?;
    Ok(())
}
