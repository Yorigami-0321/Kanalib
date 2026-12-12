//! 双 listener 路由：公开只读 + 私网写入。

pub mod desktop;
pub mod ingest;
pub mod original;
pub mod read;
pub mod rules;

use axum::{
    Router,
    body::Body,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderName, HeaderValue, header},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
};
use std::{
    convert::Infallible,
    task::{Context, Poll},
};
use tower::ServiceExt;
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::{
    AppState,
    response::{internal, not_found},
};

const CSP: &str = "default-src 'self'; base-uri 'none'; object-src 'none'; \
frame-ancestors 'none'; form-action 'none'; script-src 'self'; \
style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'";

/// 反代之外的最后一道：HTML/JSON/媒体响应都带上基线安全头。
async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static("max-age=31536000"),
    );
    headers.insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(CSP),
    );
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    response
}

/// 公网 listener 专用路由。
///
/// 不对 `Router` 实现 `Deref`/`From`，只能通过 [`serve_public`] 交给公开 listener；
/// 把私网路由挂到公网在类型上就不成立。
#[derive(Clone)]
pub struct PublicRouter(Router);

/// 私网（EasyTier）listener 专用路由。
#[derive(Clone)]
pub struct PrivateRouter(Router);

impl tower::Service<Request<Body>> for PublicRouter {
    type Response = Response;
    type Error = Infallible;
    type Future = <Router as tower::Service<Request<Body>>>::Future;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        <Router as tower::Service<Request<Body>>>::poll_ready(&mut self.0, cx)
    }

    fn call(&mut self, request: Request<Body>) -> Self::Future {
        <Router as tower::Service<Request<Body>>>::call(&mut self.0, request)
    }
}

impl tower::Service<Request<Body>> for PrivateRouter {
    type Response = Response;
    type Error = Infallible;
    type Future = <Router as tower::Service<Request<Body>>>::Future;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        <Router as tower::Service<Request<Body>>>::poll_ready(&mut self.0, cx)
    }

    fn call(&mut self, request: Request<Body>) -> Self::Future {
        <Router as tower::Service<Request<Body>>>::call(&mut self.0, request)
    }
}

/// 把新type接到 axum 的 listener 上：内部仍是同一个 `Router`，只是外层类型绑定了 listener 角色。
macro_rules! impl_incoming_service {
    ($router:ty) => {
        impl<'a> tower::Service<axum::serve::IncomingStream<'a, tokio::net::TcpListener>>
            for $router
        {
            type Response = <Router as tower::Service<
                axum::serve::IncomingStream<'a, tokio::net::TcpListener>,
            >>::Response;
            type Error = <Router as tower::Service<
                axum::serve::IncomingStream<'a, tokio::net::TcpListener>,
            >>::Error;
            type Future = <Router as tower::Service<
                axum::serve::IncomingStream<'a, tokio::net::TcpListener>,
            >>::Future;

            fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
                <Router as tower::Service<
                    axum::serve::IncomingStream<'a, tokio::net::TcpListener>,
                >>::poll_ready(&mut self.0, cx)
            }

            fn call(
                &mut self,
                stream: axum::serve::IncomingStream<'a, tokio::net::TcpListener>,
            ) -> Self::Future {
                <Router as tower::Service<
                    axum::serve::IncomingStream<'a, tokio::net::TcpListener>,
                >>::call(&mut self.0, stream)
            }
        }
    };
}

impl_incoming_service!(PublicRouter);
impl_incoming_service!(PrivateRouter);

/// 公开 listener 服务循环：只接受 [`PublicRouter`]。
pub async fn serve_public<F>(
    listener: tokio::net::TcpListener,
    router: PublicRouter,
    shutdown: F,
) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await
}

/// 私网 listener 服务循环：只接受 [`PrivateRouter`]。
pub async fn serve_private(
    listener: tokio::net::TcpListener,
    router: PrivateRouter,
) -> std::io::Result<()> {
    axum::serve(listener, router).await
}

pub fn public_router(state: AppState) -> PublicRouter {
    let inner = Router::new()
        .route("/api/health", get(read::health))
        .route("/api/index", get(read::index))
        .route("/api/items", get(read::items))
        .route("/api/items/{id}", get(read::item))
        .route("/api/items/{id}/neighbors", get(read::neighbors))
        .route("/api/items/{id}/original", get(original_not_available))
        .route("/api/works", get(read::works))
        .route("/api/works/{id}", get(read::work))
        .route("/api/authors", get(read::authors))
        .route("/api/authors/{id}", get(read::author))
        .route("/api/authors/{id}/works", get(read::author_works))
        .route("/api/collections", get(read::collections))
        .route("/api/collections/{id}", get(read::collection))
        .route("/api/collections/{id}/works", get(read::collection_works))
        .route("/api/tags", get(read::tags))
        .route("/media/{tier}/{file}", get(crate::media::serve_media))
        .route("/original/{id}", get(original_not_available))
        .fallback(public_fallback)
        .layer(middleware::from_fn(security_headers))
        .layer(CompressionLayer::new())
        .with_state(state);
    PublicRouter(inner)
}

pub fn private_router(state: AppState) -> PrivateRouter {
    let inner = Router::new()
        .route("/api/health", get(read::health))
        .route("/internal/ingest/batch", post(ingest::batch))
        .route("/internal/rules/status", get(rules::status))
        .route("/internal/rules/reload", post(rules::reload))
        .route("/internal/ingest/delete", post(ingest::delete_batch))
        .route("/internal/ingest/thumb/{tier}/{file}", post(ingest::thumb))
        .route("/api/desktop/pull", get(desktop::pull))
        .route("/api/desktop/push", post(desktop::push))
        .route("/api/desktop/items", post(desktop::items))
        .route("/api/desktop/upload", post(desktop::upload))
        .route("/api/desktop/uploads/{file}", get(desktop::serve_upload))
        .route("/api/items/{id}/original", get(original::original))
        .route("/original/{id}", get(original::serve))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .fallback(private_fallback)
        .layer(middleware::from_fn(security_headers))
        .layer(CompressionLayer::new())
        .with_state(state);
    PrivateRouter(inner)
}

async fn private_fallback() -> Response {
    not_found()
}

/// 公网 listener 永远不暴露原图或它的回源代理。
async fn original_not_available() -> Response {
    not_found()
}

async fn public_fallback(State(state): State<AppState>, request: Request<Body>) -> Response {
    let path = request.uri().path();
    if path == "/api"
        || path.starts_with("/api/")
        || path == "/internal"
        || path.starts_with("/internal/")
        || path == "/original"
        || path.starts_with("/original/")
    {
        return not_found();
    }

    let Some(web_root) = state.web_root.as_ref().map(|root| root.as_ref().clone()) else {
        return not_found();
    };
    let index = web_root.join("index.html");
    if !index.is_file() {
        return not_found();
    }

    let service = ServeDir::new(&web_root).fallback(ServeFile::new(index));
    service
        .oneshot(request)
        .await
        .map(|response| response.map(Body::new))
        .unwrap_or_else(|_| internal())
}
