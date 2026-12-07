//! AR-15：网页库迁移只跑一次，请求路径不建表，更高版本库拒绝打开。

use kanalib_web::db;

#[test]
fn open_migrates_fresh_database_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("kanalib.db");

    let conn = db::open(&path).expect("migrate fresh db");
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("user_version");
    assert_eq!(version, i64::from(db::DB_SCHEMA_VERSION));
    let items: i64 = conn
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .expect("items table exists");
    assert_eq!(items, 0);
}

#[test]
fn rejects_database_newer_than_binary() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("kanalib.db");
    let conn = db::open(&path).expect("migrate");
    conn.pragma_update(None, "user_version", db::DB_SCHEMA_VERSION + 1)
        .expect("bump version");
    drop(conn);

    assert!(db::open(&path).is_err(), "open 必须拒绝更高版本");
    assert!(
        db::open_write(&path).is_err(),
        "open_write 必须拒绝更高版本"
    );
}

#[test]
fn open_write_does_not_create_schema() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("kanalib.db");
    let conn = rusqlite::Connection::open(&path).expect("create empty file");
    conn.pragma_update(None, "user_version", db::DB_SCHEMA_VERSION)
        .expect("set version");
    drop(conn);

    let conn = db::open_write(&path).expect("open write");
    let tables: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table'",
            [],
            |row| row.get(0),
        )
        .expect("count tables");
    assert_eq!(tables, 0, "open_write 不应建表");
}
