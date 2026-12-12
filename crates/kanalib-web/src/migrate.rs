//! 网页库 schema 迁移：只在进程启动或 CLI 初始化时执行一次。
//!
//! 请求路径必须用 [`crate::db::open_write`]，它只校验版本，不跑 DDL。

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail};
use rusqlite::Connection;

use crate::db::{DB_SCHEMA_VERSION, SCHEMA_SQL};

/// 进程内串行化，避免同一进程多个启动路径同时迁移。
static MIGRATE_LOCK: Mutex<()> = Mutex::new(());

/// 跨进程迁移互斥：OS 文件锁在进程退出（含崩溃）时自动释放。
struct MigrationFileLock {
    file: File,
}

impl MigrationFileLock {
    fn acquire(path: &Path) -> Result<Self> {
        let mut lock_path = path.as_os_str().to_owned();
        lock_path.push(".migrate.lock");
        let lock_path = PathBuf::from(lock_path);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .with_context(|| format!("创建迁移锁 {}", lock_path.display()))?;
        file.lock()
            .with_context(|| format!("等待迁移锁 {}", lock_path.display()))?;
        Ok(Self { file })
    }
}

impl Drop for MigrationFileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

fn reject_newer(version: i64, path: &Path) -> Result<()> {
    if version > i64::from(DB_SCHEMA_VERSION) {
        bail!(
            "数据库 {} 的 schema v{version} 高于当前支持的 v{DB_SCHEMA_VERSION}；\
             拒绝启动，避免旧二进制写坏新库",
            path.display()
        );
    }
    Ok(())
}

/// 启动时调用：必要时加锁迁移，已是最新版本则直接返回。
pub fn ensure_schema(conn: &Connection, path: &Path) -> Result<()> {
    let version = user_version(conn)?;
    reject_newer(version, path)?;
    if version == i64::from(DB_SCHEMA_VERSION) {
        return Ok(());
    }

    let _process = MIGRATE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _file = MigrationFileLock::acquire(path)?;
    // 等锁期间另一个进程可能已完成迁移，必须重新读取。
    let version = user_version(conn)?;
    reject_newer(version, path)?;
    if version == i64::from(DB_SCHEMA_VERSION) {
        return Ok(());
    }
    migrate(conn, version, path)
}

/// 请求路径调用：只校验，不迁移。
pub fn check_write_schema(conn: &Connection, path: &Path) -> Result<()> {
    let version = user_version(conn)?;
    reject_newer(version, path)?;
    if version < i64::from(DB_SCHEMA_VERSION) {
        bail!(
            "数据库 {} 的 schema v{version} 尚未迁移到 v{DB_SCHEMA_VERSION}；\
             先启动一次 kanalib-web 完成迁移",
            path.display()
        );
    }
    Ok(())
}

fn migrate(conn: &Connection, from: i64, path: &Path) -> Result<()> {
    tracing::info!(path = %path.display(), from, to = DB_SCHEMA_VERSION, "网页库迁移开始");
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let result = (|| -> Result<()> {
        conn.execute_batch(SCHEMA_SQL)?;
        ensure_origin_column(conn)?;
        ensure_rule_columns(conn)?;
        conn.pragma_update(None, "user_version", DB_SCHEMA_VERSION)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT")?;
            tracing::info!(path = %path.display(), "网页库迁移完成");
            Ok(())
        }
        Err(error) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(error.context(format!("迁移网页库 {}", path.display())))
        }
    }
}

/// 旧库没有 `origin` 列；只做一次 additive 迁移，不改动已有行。
fn ensure_origin_column(conn: &Connection) -> Result<()> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('items') WHERE name = 'origin')",
        [],
        |row| row.get(0),
    )?;
    if !exists {
        conn.execute(
            "ALTER TABLE items ADD COLUMN origin TEXT NOT NULL DEFAULT 'ingest'",
            [],
        )?;
    }
    Ok(())
}

/// v3：网页侧独立规则筛查结果。旧库只补列，不改动已有行。
fn ensure_rule_columns(conn: &Connection) -> Result<()> {
    let blocked: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('items') WHERE name = 'rule_blocked')",
        [],
        |row| row.get(0),
    )?;
    if !blocked {
        conn.execute(
            "ALTER TABLE items ADD COLUMN rule_blocked INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    let reason: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('items') WHERE name = 'rule_reason')",
        [],
        |row| row.get(0),
    )?;
    if !reason {
        conn.execute("ALTER TABLE items ADD COLUMN rule_reason TEXT", [])?;
    }
    Ok(())
}
