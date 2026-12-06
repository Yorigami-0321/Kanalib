//! 公开可见性回归：未审核条目与下架作品不得从任何公开入口泄露。

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
    response::Response,
};
use http_body_util::BodyExt;
use kanalib_web::{AppState, db, routes};
use serde_json::Value;
use tower::ServiceExt;

struct Fixture {
    _dir: tempfile::TempDir,
    public: routes::PublicRouter,
    db_path: std::path::PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("kanalib.db");
    db::seed_sample(&db_path).expect("seed sample");

    let media = dir.path().join("media");
    for tier in ["t256", "t512", "t1024", "t2048"] {
        std::fs::create_dir_all(media.join(tier)).expect("media tier");
    }
    for id in [db::SAMPLE_ITEM_A, db::SAMPLE_ITEM_B] {
        std::fs::write(
            media.join("t256").join(format!("{id}.jpg")),
            [0xFF, 0xD8, 0xFF, 0xD9],
        )
        .expect("dummy thumb");
    }

    let state = AppState::new(db_path.clone(), media, None);
    Fixture {
        _dir: dir,
        public: routes::public_router(state),
        db_path,
    }
}

async fn get(app: &routes::PublicRouter, uri: &str) -> (StatusCode, Response) {
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .expect("request");
    let response = app.clone().oneshot(request).await.expect("response");
    (response.status(), response)
}

async fn get_json(app: &routes::PublicRouter, uri: &str) -> Value {
    let (status, response) = get(app, uri).await;
    assert_eq!(status, StatusCode::OK, "{uri}");
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    serde_json::from_slice(&body).expect("json")
}

fn ids(value: &Value) -> Vec<String> {
    value["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_str().expect("id").to_string())
        .collect()
}

#[tokio::test]
async fn allow_item_under_draft_work_is_hidden_everywhere() {
    let fixture = fixture();
    {
        let conn = db::open(&fixture.db_path).expect("open");
        conn.execute(
            "UPDATE works SET status = 'draft' WHERE id = ?1",
            [db::SAMPLE_WORK],
        )
        .expect("draft work");
        db::refresh_search_index(
            &conn,
            &[db::SAMPLE_ITEM_A.to_string(), db::SAMPLE_ITEM_B.to_string()],
        )
        .expect("refresh index");
        let indexed: i64 = conn
            .query_row("SELECT COUNT(*) FROM item_search", [], |row| row.get(0))
            .expect("index count");
        assert_eq!(indexed, 0, "draft work rows must leave FTS");
    }

    for uri in [
        format!("/api/items/{}", db::SAMPLE_ITEM_A),
        format!("/api/items/{}/neighbors", db::SAMPLE_ITEM_A),
        format!("/api/works/{}", db::SAMPLE_WORK),
        format!("/media/t256/{}.jpg", db::SAMPLE_ITEM_A),
    ] {
        assert_eq!(
            get(&fixture.public, &uri).await.0,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }

    let list = get_json(&fixture.public, "/api/items?limit=100").await;
    assert!(ids(&list).is_empty(), "{list}");
    let search = get_json(&fixture.public, "/api/items?q=girl").await;
    assert!(ids(&search).is_empty(), "{search}");

    let index = get_json(&fixture.public, "/api/index").await;
    assert_eq!(index["counts"]["items"].as_u64(), Some(0), "{index}");
    assert_eq!(index["counts"]["works"].as_u64(), Some(0), "{index}");
    assert_eq!(index["counts"]["authors"].as_u64(), Some(0), "{index}");

    let tags = get_json(&fixture.public, "/api/tags?limit=100").await;
    assert!(tags["items"].as_array().expect("tags").is_empty(), "{tags}");

    let collections = get_json(&fixture.public, "/api/collections?limit=100").await;
    assert_eq!(
        collections["items"][0]["item_count"].as_u64(),
        Some(0),
        "{collections}"
    );
    assert!(
        collections["items"][0]["covers"]
            .as_array()
            .expect("covers")
            .is_empty(),
        "{collections}"
    );

    let detail = get_json(&fixture.public, "/api/collections/1?limit=100").await;
    assert!(
        detail["items"].as_array().expect("items").is_empty(),
        "{detail}"
    );
}

#[tokio::test]
async fn review_item_is_hidden_but_sibling_stays_visible() {
    let fixture = fixture();
    {
        let conn = db::open(&fixture.db_path).expect("open");
        conn.execute(
            "UPDATE items SET decision = 'review' WHERE id = ?1",
            [db::SAMPLE_ITEM_A],
        )
        .expect("review item");
        db::refresh_search_index(&conn, &[db::SAMPLE_ITEM_A.to_string()]).expect("refresh index");
    }

    assert_eq!(
        get(
            &fixture.public,
            &format!("/api/items/{}", db::SAMPLE_ITEM_A)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(
            &fixture.public,
            &format!("/media/t256/{}.jpg", db::SAMPLE_ITEM_A)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    let list = get_json(&fixture.public, "/api/items?limit=100").await;
    let listed = ids(&list);
    assert!(!listed.iter().any(|id| id == db::SAMPLE_ITEM_A), "{list}");
    assert!(listed.iter().any(|id| id == db::SAMPLE_ITEM_B), "{list}");

    let collections = get_json(&fixture.public, "/api/collections?limit=100").await;
    let covers = collections["items"][0]["covers"]
        .as_array()
        .expect("covers")
        .iter()
        .map(|cover| cover.as_str().expect("cover"))
        .collect::<Vec<_>>();
    assert!(!covers.contains(&db::SAMPLE_ITEM_A), "{collections}");
    assert!(covers.contains(&db::SAMPLE_ITEM_B), "{collections}");
    assert_eq!(
        collections["items"][0]["item_count"].as_u64(),
        Some(1),
        "{collections}"
    );

    let index = get_json(&fixture.public, "/api/index").await;
    assert_eq!(index["counts"]["items"].as_u64(), Some(1), "{index}");
    assert_eq!(index["counts"]["works"].as_u64(), Some(1), "{index}");
}

#[tokio::test]
async fn repair_search_index_drops_draft_work_rows() {
    let fixture = fixture();
    {
        let conn = db::open(&fixture.db_path).expect("open");
        conn.execute(
            "UPDATE works SET status = 'draft' WHERE id = ?1",
            [db::SAMPLE_WORK],
        )
        .expect("draft work");
    }

    assert!(
        db::repair_search_index_if_needed(&fixture.db_path).expect("repair"),
        "mismatched FTS must be rebuilt"
    );
    let conn = db::open(&fixture.db_path).expect("open");
    let indexed: i64 = conn
        .query_row("SELECT COUNT(*) FROM item_search", [], |row| row.get(0))
        .expect("index count");
    assert_eq!(indexed, 0);
}
