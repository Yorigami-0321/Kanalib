//! 架构守卫：公网 listener 不得暴露私网路由；响应压缩必须生效。
//!
//! 这里不做路由表内省（axum 不公开），而是按「私网路径清单」逐条打请求：
//! 公网 404、私网非 404。新增私网路径时把路径补进 PRIVATE_ONLY，否则守卫失效。

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use http_body_util::BodyExt;
use kanalib_web::{AppState, db, routes};
use std::convert::Infallible;
use tower::ServiceExt;

/// 只允许出现在私网 listener 的路径（方法, 路径）。
const PRIVATE_ONLY: &[(Method, &str)] = &[
    (Method::POST, "/internal/ingest/batch"),
    (Method::GET, "/internal/rules/status"),
    (Method::POST, "/internal/rules/reload"),
    (Method::POST, "/internal/ingest/delete"),
    (Method::POST, "/internal/ingest/thumb/t512/x.jpg"),
    (Method::GET, "/api/desktop/pull"),
    (Method::POST, "/api/desktop/push"),
    (Method::POST, "/api/desktop/items"),
    (Method::POST, "/api/desktop/upload"),
    (
        Method::GET,
        "/original/0000000000000000000000000000000000000001",
    ),
    (
        Method::GET,
        "/api/items/0000000000000000000000000000000000000001/original",
    ),
    (
        Method::GET,
        "/api/desktop/uploads/0000000000000000000000000000000000000001.jpg",
    ),
];

/// 公网必须可用的路径。
const PUBLIC: &[&str] = &[
    "/api/health",
    "/api/index",
    "/api/items?limit=1",
    "/api/works?limit=1",
    "/api/authors?limit=1",
    "/api/tags?limit=1",
];

/// 私网必须可路由的路径。`/original/{id}` 不在内：未配置 `box_origin` 时它本来就返回 404，
/// 用状态码区分不了「路由存在」和「资源不存在」。
const PRIVATE_ROUTED: &[(Method, &str)] = &[
    (Method::POST, "/internal/ingest/batch"),
    (Method::GET, "/internal/rules/status"),
    (Method::POST, "/internal/rules/reload"),
    (Method::POST, "/internal/ingest/delete"),
    (Method::GET, "/api/desktop/pull"),
    (Method::GET, "/api/health"),
];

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

    let state = AppState::new(db_path, media, None);
    Fixture {
        _dir: dir,
        public: routes::public_router(state.clone()),
        private: routes::private_router(state),
    }
}

async fn send<S>(app: &S, method: Method, uri: &str, gzip: bool) -> (StatusCode, Response)
where
    S: tower::Service<Request<Body>, Response = Response, Error = Infallible> + Clone,
{
    let mut builder = Request::builder().method(method).uri(uri);
    if gzip {
        builder = builder.header(header::ACCEPT_ENCODING, "gzip");
    }
    let request = builder.body(Body::empty()).expect("request");
    let response = app.clone().oneshot(request).await.expect("response");
    (response.status(), response)
}

#[tokio::test]
async fn public_listener_never_serves_private_routes() {
    let fixture = fixture();
    for (method, path) in PRIVATE_ONLY {
        let (status, _) = send(&fixture.public, method.clone(), path, false).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "public listener must not expose {method} {path}"
        );
    }
}

#[tokio::test]
async fn private_listener_keeps_private_routes() {
    let fixture = fixture();
    for (method, path) in PRIVATE_ROUTED {
        let (status, _) = send(&fixture.private, method.clone(), path, false).await;
        assert_ne!(
            status,
            StatusCode::NOT_FOUND,
            "private listener should route {method} {path} (got 404)"
        );
    }
}

#[tokio::test]
async fn public_listener_serves_public_api() {
    let fixture = fixture();
    for path in PUBLIC {
        let (status, _) = send(&fixture.public, Method::GET, path, false).await;
        assert_eq!(status, StatusCode::OK, "public route {path} should be 200");
    }
}

#[tokio::test]
async fn json_responses_are_gzip_encoded() {
    let fixture = fixture();
    let (status, response) = send(&fixture.public, Method::GET, "/api/index", true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_ENCODING)
            .and_then(|value| value.to_str().ok()),
        Some("gzip"),
        "accept-encoding: gzip must produce a gzip body"
    );
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    assert!(!body.is_empty(), "compressed body should not be empty");
}

#[tokio::test]
async fn identity_requests_are_not_compressed() {
    let fixture = fixture();
    let (status, response) = send(&fixture.public, Method::GET, "/api/index", false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        response.headers().get(header::CONTENT_ENCODING).is_none(),
        "without accept-encoding the body must stay identity"
    );
}
