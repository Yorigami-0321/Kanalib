//! AR-01：只读快路径、迁移只跑一次、busy 计数可观测。
//!
//! 指标是进程级全局量，用例必须串行执行，否则互相污染计数。

use kanalib_core::db::{Db, open_stats, reset_open_state};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kanalib-db-open-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn second_open_skips_migration() {
    let _guard = serial();
    reset_open_state();
    let dir = temp_dir("fast-path");
    let path = dir.join("library.db");

    let first = Db::open(&path).expect("first open");
    drop(first);
    let after_first = open_stats();
    assert_eq!(after_first.migrations, 1, "首次打开必须迁移");
    assert_eq!(after_first.fast_path_opens, 0);

    let second = Db::open(&path).expect("second open");
    drop(second);
    let after_second = open_stats();
    assert_eq!(after_second.migrations, 1, "第二次打开不应重复迁移");
    assert_eq!(after_second.fast_path_opens, 1);
    assert_eq!(after_second.opens, 2);
    assert!(after_second.max_open_micros > 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_read_rejects_writes_and_does_not_migrate() {
    let _guard = serial();
    reset_open_state();
    let dir = temp_dir("read-only");
    let path = dir.join("library.db");
    drop(Db::open(&path).expect("seed schema"));
    let before = open_stats();

    let read = Db::open_read(&path).expect("read-only open");
    assert!(
        read.set_setting("ar01.probe", "x").is_err(),
        "只读连接必须拒绝写入"
    );

    let after = open_stats();
    assert_eq!(after.migrations, before.migrations, "只读打开不应触发迁移");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_read_missing_file_fails_without_creating() {
    let _guard = serial();
    reset_open_state();
    let dir = temp_dir("missing");
    let path = dir.join("absent.db");

    assert!(Db::open_read(&path).is_err());
    assert!(!path.exists(), "只读打开不应创建空库");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn immutable_read_opens_without_creating_side_files() {
    let _guard = serial();
    reset_open_state();
    let dir = temp_dir("immutable");
    let path = dir.join("library.db");
    {
        let db = Db::open(&path).expect("seed schema");
        db.set_setting("immutable.probe", "42").expect("write");
    }

    let copy_dir = temp_dir("immutable-copy");
    let copy = copy_dir.join("library.db");
    std::fs::copy(&path, &copy).expect("copy database");

    let read = Db::open_read_immutable(&copy).expect("immutable open");
    assert_eq!(
        read.setting("immutable.probe").expect("read").as_deref(),
        Some("42")
    );
    assert!(
        read.set_setting("immutable.probe", "changed").is_err(),
        "immutable 连接必须拒绝写入"
    );
    assert!(
        !copy_dir.join("library.db-shm").exists(),
        "immutable 打开不应创建 -shm"
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&copy_dir);
}
