//! AR-04：同一份 golden fixture 走「私网入库 → 网页库 → 公开 API」，
//! 断言推送端、网页端与共享契约字段一致。

use axum::{
    body::Body,
    http::{Request, StatusCode},
    response::Response,
};
use http_body_util::BodyExt;
use kanalib_web::{AppState, crypto, db, routes, state::WriteConfig};
use serde_json::Value;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

const INGEST_SECRET: &str = "contract-ingest-secret";

struct Fixture {
    _dir: tempfile::TempDir,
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

    let state = AppState::new(db_path, media, None).with_writes(WriteConfig {
        ingest_secret: Some(Arc::from(INGEST_SECRET)),
        box_origin: None,
        media_signing_key: None,
        upload_limit_bytes: 32 * 1024 * 1024,
        signed_url_ttl: Duration::from_secs(300),
    });
    Fixture {
        _dir: dir,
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
