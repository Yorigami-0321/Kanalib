//! AR-04：同一份 golden fixture 走「私网入库 → 网页库 → 公开 API」，
//! 断言推送端、网页端与共享契约字段一致。

use axum::{
    body::Body,
    http::{Request, StatusCode},
    response::Response,
};
use http_body_util::BodyExt;
use kanalib_wall_model::{IngestTag, LocalItemWire, LocalItemsRequest, WALL_CONTRACT_SCHEMA};
use kanalib_web::{AppState, crypto, db, routes, state::WriteConfig};
use serde_json::Value;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

const INGEST_SECRET: &str = "contract-ingest-secret";
const DEVICE_TOKEN: &str = "contract-device-token";

struct Fixture {
    _dir: tempfile::TempDir,
    db_path: PathBuf,
    public: routes::PublicRouter,
    private: routes::PrivateRouter,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("kanalib.db");
    db::seed_sample(&db_path).expect("seed sample");

    let media = dir.path().join("media");
    for tier in ["t256", "t512", "t1024", "t2048"] {
        std::fs::create_dir_all(media.join(tier)).expect("media tier");
    }

    let state = AppState::new(db_path.clone(), media, None).with_writes(WriteConfig {
        ingest_secret: Some(Arc::from(INGEST_SECRET)),
        box_origin: None,
        media_signing_key: None,
        upload_limit_bytes: 32 * 1024 * 1024,
        signed_url_ttl: Duration::from_secs(300),
    });
    Fixture {
        _dir: dir,
        db_path,
        public: routes::public_router(state.clone()),
        private: routes::private_router(state),
    }
}

fn golden() -> Value {
    serde_json::from_str(include_str!("../../../fixtures/contract/item.golden.json"))
        .expect("golden fixture json")
}

async fn execute<S>(app: &S, request: Request<Body>) -> (StatusCode, Vec<u8>)
where
    S: tower::Service<Request<Body>, Response = Response, Error = Infallible> + Clone,
{
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes()
        .to_vec();
    (status, body)
}

fn signed_headers(body: &[u8], batch_id: &str, timestamp: i64) -> Vec<(String, String)> {
    let payload = format!(
        "POST\n/internal/ingest/batch\n{batch_id}\n{timestamp}\n{}",
        crypto::sha256_hex(body)
    );
    vec![
        ("x-kanalib-batch-id".to_string(), batch_id.to_string()),
        ("x-kanalib-timestamp".to_string(), timestamp.to_string()),
        (
            "x-kanalib-signature".to_string(),
            crypto::hmac_sha256_hex(INGEST_SECRET.as_bytes(), payload.as_bytes()).expect("sign"),
        ),
        ("content-type".to_string(), "application/json".to_string()),
    ]
}

#[tokio::test]
async fn ingest_push_and_public_api_share_the_golden_item() {
    let fixture = fixture();
    let golden = golden();
    let body = serde_json::to_vec(&golden["ingest"]).expect("batch json");

    let mut request = Request::builder()
        .method("POST")
        .uri("/internal/ingest/batch");
    for (name, value) in signed_headers(&body, "contract-batch", crypto::unix_now()) {
        request = request.header(name, value);
    }
    let (status, response) = execute(
        &fixture.private,
        request.body(Body::from(body)).expect("request"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "ingest failed: {}",
        String::from_utf8_lossy(&response)
    );

    let (status, body) = execute(
        &fixture.public,
        Request::builder()
            .uri("/api/items?limit=50")
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let page: Value = serde_json::from_slice(&body).expect("api json");
    let shared = golden["shared"].as_object().expect("shared object");
    let extra = golden["api_extra"].as_object().expect("api_extra object");
    let item = page["items"]
        .as_array()
        .expect("items array")
        .iter()
        .find(|item| item["id"] == shared["id"])
        .expect("golden item returned by public api");

    for (key, value) in shared.iter().chain(extra.iter()) {
        assert_eq!(
            item.get(key),
            Some(value),
            "public API field `{key}` drifted from the golden fixture: {item}"
        );
    }
}

#[tokio::test]
async fn public_index_reports_wall_contract_schema() {
    let fixture = fixture();
    let (status, body) = execute(
        &fixture.public,
        Request::builder()
            .uri("/api/index")
            .body(Body::empty())
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let index: Value = serde_json::from_slice(&body).expect("index json");
    assert_eq!(index["schema"], WALL_CONTRACT_SCHEMA);
    assert_eq!(index["api_version"], 1);
}

fn add_device(fixture: &Fixture) {
    let conn = db::open(&fixture.db_path).expect("open db");
    let hash = crypto::sha256_hex(DEVICE_TOKEN.as_bytes());
    db::insert_device(&conn, "dev_contract", "contract test", &hash).expect("insert device");
}

fn golden_local_item(golden: &Value) -> LocalItemWire {
    let shared = golden["shared"].as_object().expect("shared");
    let extra = golden["api_extra"].as_object().expect("api_extra");
    let text = |key: &str| shared[key].as_str().expect(key).to_string();
    let tags = shared["tags"]
        .as_array()
        .expect("tags")
        .iter()
        .map(|tag| {
            let parts = tag.as_array().expect("tag tuple");
            IngestTag {
                name: parts[0].as_str().expect("tag name").to_string(),
                category: parts[1].as_str().expect("tag category").to_string(),
                score: parts[2].as_f64().expect("tag score"),
            }
        })
        .collect();
    LocalItemWire {
        id: text("id"),
        name: text("n"),
        title: extra["title"].as_str().unwrap_or_default().to_string(),
        width: shared["w"].as_u64().expect("w") as u32,
        height: shared["h"].as_u64().expect("h") as u32,
        rating: text("rt"),
        star: shared["st"].as_u64().expect("st") as u8,
        favorite: shared["fav"].as_bool().expect("fav"),
        mtime: shared["mtime"].as_i64().expect("mtime"),
        posted_at: Some(shared["mtime"].as_i64().expect("mtime")),
        orig: Some("jpg".to_string()),
        group: text("g"),
        tags,
        work_id: Some(extra["wid"].as_str().expect("wid").to_string()),
        work_title: extra["title"].as_str().unwrap_or_default().to_string(),
        page: extra["pg"].as_u64().map(|page| page as u32),
        page_count: extra["pc"].as_u64().map(|count| count as u32),
        source: Some("local".to_string()),
    }
}

/// AR-16：`kanalib-sync` 形状的本地发布请求必须被网页端接受。
#[tokio::test]
async fn local_publish_uses_the_shared_wire_contract() {
    let fixture = fixture();
    add_device(&fixture);
    let golden = golden();
    let item = golden_local_item(&golden);
    let id = item.id.clone();
    let body = serde_json::to_vec(&LocalItemsRequest { items: vec![item] }).expect("wire json");

    let (status, response) = execute(
        &fixture.private,
        Request::builder()
            .method("POST")
            .uri("/api/desktop/items")
            .header("authorization", format!("Bearer {DEVICE_TOKEN}"))
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("request"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "local publish failed: {}",
        String::from_utf8_lossy(&response)
    );
    let result: Value = serde_json::from_slice(&response).expect("response json");
    assert_eq!(result["results"][0]["id"], id);
    assert_eq!(result["results"][0]["status"], "created");

    let conn = db::open_read(&fixture.db_path).expect("open read");
    let (origin, decision): (String, String) = conn
        .query_row(
            "SELECT origin, decision FROM items WHERE id = ?1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("local item row");
    assert_eq!(origin, "local");
    assert_eq!(decision, "review", "原图上传前必须保持待审核");
}
