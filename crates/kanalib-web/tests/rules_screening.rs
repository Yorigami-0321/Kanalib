//! 网页侧独立规则筛查回归：标签/作者/组合/尺寸拦截、热重载与写入即时筛查。

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
    response::Response,
};
use http_body_util::BodyExt;
use kanalib_web::{AppState, crypto, db, routes, rules_state::WebRulesState, state::WriteConfig};
use serde_json::Value;
use std::{
    convert::Infallible,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tower::ServiceExt;

const INGEST_SECRET: &str = "rules-ingest-secret";
const DEVICE_TOKEN: &str = "rules-device-token";

struct Fixture {
    _dir: tempfile::TempDir,
    public: routes::PublicRouter,
    private: routes::PrivateRouter,
    db_path: PathBuf,
    rules: Option<Arc<WebRulesState>>,
}

fn quote_list(items: &[&str]) -> String {
    items
        .iter()
        .map(|item| format!("\"{item}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

fn rules_with_tags(version: &str, tags: &[&str]) -> String {
    format!(
        "[rules]\nversion = \"{version}\"\n\n[rules.blacklist]\ntags = [{}]\n",
        quote_list(tags)
    )
}

fn rules_with_users(version: &str, users: &[&str]) -> String {
    format!(
        "[rules]\nversion = \"{version}\"\n\n[rules.blacklist]\nusers = [{}]\n",
        quote_list(users)
    )
}

fn rules_with_watch(version: &str, watch: &[&str]) -> String {
    format!(
        "[rules]\nversion = \"{version}\"\n\n[rules.blacklist]\nwatch = [{}]\n",
        quote_list(watch)
    )
}

fn rules_with_combo(version: &str, action: &str, any: &[&str], none: &[&str]) -> String {
    format!(
        "[rules]\nversion = \"{version}\"\n\n[[rules.blacklist.combos]]\nname = \"test\"\nany = [{}]\nnone = [{}]\naction = \"{action}\"\n",
        quote_list(any),
        quote_list(none)
    )
}

fn write_config() -> WriteConfig {
    WriteConfig {
        ingest_secret: Some(Arc::from(INGEST_SECRET)),
        box_origin: None,
        media_signing_key: None,
        upload_limit_bytes: 32 * 1024 * 1024,
        signed_url_ttl: Duration::from_secs(300),
    }
}

fn seed_media(dir: &Path) -> PathBuf {
    let media = dir.join("media");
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
    media
}

fn make_fixture(rules: Option<&str>, writes: Option<WriteConfig>) -> Fixture {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("kanalib_web=debug")
        .try_init();
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("kanalib.db");
    db::seed_sample(&db_path).expect("seed sample");
    let media = seed_media(dir.path());

    let mut state = AppState::new(db_path.clone(), media, None);
    if let Some(writes) = writes {
        state = state.with_writes(writes);
    }
    let mut rules_state = None;
    if let Some(text) = rules {
        let active = Arc::new(WebRulesState::from_str_for_test(text).expect("parse rules"));
        let loaded = active.current().expect("rules snapshot");
        let mut conn = db::open(&db_path).expect("open db");
        db::rescreen_all(&mut conn, &loaded.config).expect("rescreen");
        drop(conn);
        state = state.with_rules(active.clone());
        rules_state = Some(active);
    }

    Fixture {
        _dir: dir,
        public: routes::public_router(state.clone()),
        private: routes::private_router(state),
        db_path,
        rules: rules_state,
    }
}

fn write_fixture(rules: &str) -> Fixture {
    let fixture = make_fixture(Some(rules), Some(write_config()));
    install_device(&fixture.db_path);
    fixture
}

fn install_device(db_path: &Path) {
    let conn = db::open(db_path).expect("open db");
    db::insert_device(
        &conn,
        "dev_rules",
        "rules test device",
        &crypto::sha256_hex(DEVICE_TOKEN.as_bytes()),
    )
    .expect("insert device");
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

async fn call<S>(
    app: &S,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<Vec<u8>>,
) -> (StatusCode, Vec<u8>)
where
    S: tower::Service<Request<Body>, Response = Response, Error = Infallible> + Clone,
{
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(body.map(Body::from).unwrap_or_else(Body::empty))
        .expect("request");
    execute(app, request).await
}

async fn get<S>(app: &S, uri: &str) -> (StatusCode, Vec<u8>)
where
    S: tower::Service<Request<Body>, Response = Response, Error = Infallible> + Clone,
{
    call(app, Method::GET, uri, &[], None).await
}

async fn get_json<S>(app: &S, uri: &str) -> (StatusCode, Value)
where
    S: tower::Service<Request<Body>, Response = Response, Error = Infallible> + Clone,
{
    let (status, body) = get(app, uri).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn item_ids(value: &Value) -> Vec<String> {
    value["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_str().expect("id").to_string())
        .collect()
}

fn tag_names(value: &Value) -> Vec<String> {
    value["items"]
        .as_array()
        .expect("tags")
        .iter()
        .map(|tag| tag["name"].as_str().expect("name").to_string())
        .collect()
}

fn signed_headers(
    path: &str,
    body: &[u8],
    batch_id: &str,
    timestamp: i64,
) -> Vec<(String, String)> {
    let payload = format!(
        "POST\n{path}\n{batch_id}\n{timestamp}\n{}",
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

async fn post_signed<S>(
    app: &S,
    uri: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> (StatusCode, Value)
where
    S: tower::Service<Request<Body>, Response = Response, Error = Infallible> + Clone,
{
    let mut builder = Request::builder().method(Method::POST).uri(uri);
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    let request = builder.body(Body::from(body.to_vec())).expect("request");
    let (status, body) = execute(app, request).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn ingest_item(id: &str, tag: &str, author_id: &str, work_id: &str) -> Value {
    serde_json::json!({
        "revision": 1,
        "decision": "allow",
        "source_id": "300",
        "id": id,
        "width": 900,
        "height": 1200,
        "name": "rules.jpg",
        "rating": "s",
        "star": 4,
        "favorite": true,
        "tags": [{"name": tag, "category": "general", "score": 0.9}],
        "mtime": 1_700_000_000u64,
        "group": "rules-group",
        "orig": ".JPG",
        "sharp": 512,
        "work_id": work_id,
        "page_count": 1,
        "page": 0,
        "author": "Rules Author",
        "author_id": author_id,
        "title": "Rules Title"
    })
}

fn batch_body(items: Value) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "source": "pixiv",
        "rules_version": "rules-web",
        "items": items,
    }))
    .expect("batch json")
}

#[tokio::test]
async fn tag_blacklist_hides_item_from_every_public_surface() {
    let rules = rules_with_tags("v1", &["solo"]);
    let fixture = make_fixture(Some(&rules), None);

    let (status, list) = get_json(&fixture.public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item_ids(&list), vec![db::SAMPLE_ITEM_B.to_string()]);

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
            &format!("/api/items/{}", db::SAMPLE_ITEM_B)
        )
        .await
        .0,
        StatusCode::OK
    );

    let (status, index) = get_json(&fixture.public, "/api/index").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(index["counts"]["items"].as_u64(), Some(1));
    assert_eq!(index["counts"]["works"].as_u64(), Some(1));
    assert_eq!(index["counts"]["authors"].as_u64(), Some(1));

    let (status, tags) = get_json(&fixture.public, "/api/tags?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    let tags = tag_names(&tags);
    assert!(!tags.iter().any(|tag| tag == "solo"), "{tags:?}");
    assert!(tags.iter().any(|tag| tag == "1girl"), "{tags:?}");

    assert_eq!(
        get(
            &fixture.public,
            &format!("/media/t256/{}.jpg", db::SAMPLE_ITEM_A)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(
            &fixture.public,
            &format!("/media/t256/{}.jpg", db::SAMPLE_ITEM_B)
        )
        .await
        .0,
        StatusCode::OK
    );

    let (status, search) = get_json(&fixture.public, "/api/items?q=solo").await;
    assert_eq!(status, StatusCode::OK);
    assert!(item_ids(&search).is_empty(), "{search}");
}

#[tokio::test]
async fn author_blacklist_matches_external_and_prefixed_ids() {
    let rules = rules_with_users("v1", &["100"]);
    let fixture = make_fixture(Some(&rules), None);
    let (status, list) = get_json(&fixture.public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert!(item_ids(&list).is_empty(), "{list}");

    let rules = rules_with_users("v1", &["pixiv:100"]);
    let fixture = make_fixture(Some(&rules), None);
    {
        let conn = db::open(&fixture.db_path).expect("open db");
        conn.execute(
            "UPDATE authors SET id = 'pixiv:100' WHERE id = ?1",
            [db::SAMPLE_AUTHOR],
        )
        .expect("rekey author");
        conn.execute(
            "UPDATE works SET author_id = 'pixiv:100' WHERE id = ?1",
            [db::SAMPLE_WORK],
        )
        .expect("rekey work author");
    }
    let loaded = fixture
        .rules
        .as_ref()
        .expect("rules state")
        .current()
        .expect("rules snapshot");
    let mut conn = db::open(&fixture.db_path).expect("open db");
    db::rescreen_all(&mut conn, &loaded.config).expect("rescreen prefixed author");
    drop(conn);

    let (status, list) = get_json(&fixture.public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert!(item_ids(&list).is_empty(), "{list}");
    assert_eq!(
        get(
            &fixture.public,
            &format!("/api/items/{}", db::SAMPLE_ITEM_A)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn combo_block_requires_any_and_no_none_match() {
    let rules = rules_with_combo("v1", "block", &["solo"], &["1boy"]);
    let fixture = make_fixture(Some(&rules), None);
    let (status, list) = get_json(&fixture.public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item_ids(&list), vec![db::SAMPLE_ITEM_B.to_string()]);

    let rules = rules_with_combo("v1", "block", &["solo"], &["1girl"]);
    let fixture = make_fixture(Some(&rules), None);
    let (status, list) = get_json(&fixture.public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item_ids(&list).len(), 2, "{list}");

    let rules = rules_with_combo("v1", "review", &["solo"], &["1boy"]);
    let fixture = make_fixture(Some(&rules), None);
    let (status, list) = get_json(&fixture.public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item_ids(&list).len(), 2, "{list}");
}

#[tokio::test]
async fn watch_tags_do_not_block_the_web_wall() {
    let rules = rules_with_watch("v1", &["solo"]);
    let fixture = make_fixture(Some(&rules), None);
    let (status, list) = get_json(&fixture.public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item_ids(&list).len(), 2, "{list}");
    assert_eq!(
        get(
            &fixture.public,
            &format!("/api/items/{}", db::SAMPLE_ITEM_A)
        )
        .await
        .0,
        StatusCode::OK
    );
}

async fn reload_rules<S>(app: &S) -> (StatusCode, Value)
where
    S: tower::Service<Request<Body>, Response = Response, Error = Infallible> + Clone,
{
    let (status, body) = call(app, Method::POST, "/internal/rules/reload", &[], None).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[tokio::test]
async fn hot_reload_blocks_unblocks_and_keeps_review_items_hidden() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("kanalib.db");
    db::seed_sample(&db_path).expect("seed sample");
    let media = seed_media(dir.path());
    let rules_path = dir.path().join("rules.toml");
    std::fs::write(&rules_path, rules_with_tags("v1", &[])).expect("initial rules");

    let rules = Arc::new(WebRulesState::load(rules_path.clone()).expect("load rules"));
    let loaded = rules.current().expect("rules snapshot");
    let mut conn = db::open(&db_path).expect("open db");
    db::rescreen_all(&mut conn, &loaded.config).expect("initial rescreen");
    drop(conn);

    let state = AppState::new(db_path.clone(), media, None).with_rules(rules);
    let public = routes::public_router(state.clone());
    let private = routes::private_router(state);

    let (status, list) = get_json(&public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item_ids(&list).len(), 2);

    std::fs::write(&rules_path, rules_with_tags("v2", &["solo"])).expect("blocking rules");
    let (status, reloaded) = reload_rules(&private).await;
    assert_eq!(status, StatusCode::OK, "{reloaded}");
    assert_eq!(reloaded["outcome"], "reloaded");
    assert_eq!(reloaded["version"], "v2");
    assert_eq!(reloaded["blocked"], 1);
    assert_eq!(reloaded["unblocked"], 0);

    let (status, list) = get_json(&public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item_ids(&list), vec![db::SAMPLE_ITEM_B.to_string()]);
    assert_eq!(
        get(&public, &format!("/api/items/{}", db::SAMPLE_ITEM_A))
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let (status, status_json) = get_json(&private, "/internal/rules/status").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(status_json["configured"], true);
    assert_eq!(status_json["version"], "v2");
    assert_eq!(status_json["tag_blacklist_empty"], false);
    assert_eq!(status_json["blocked_items"], 1);

    {
        let conn = db::open(&db_path).expect("open db");
        conn.execute(
            "UPDATE items SET decision = 'review' WHERE id = ?1",
            [db::SAMPLE_ITEM_B],
        )
        .expect("mark review");
        db::refresh_search_index(&conn, &[db::SAMPLE_ITEM_B.to_string()]).expect("refresh");
    }

    std::fs::write(&rules_path, rules_with_tags("v3", &[])).expect("restoring rules");
    let (status, reloaded) = reload_rules(&private).await;
    assert_eq!(status, StatusCode::OK, "{reloaded}");
    assert_eq!(reloaded["outcome"], "reloaded");
    assert_eq!(reloaded["version"], "v3");
    assert_eq!(reloaded["unblocked"], 1);

    let (status, list) = get_json(&public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item_ids(&list), vec![db::SAMPLE_ITEM_A.to_string()]);
    assert_eq!(
        get(&public, &format!("/api/items/{}", db::SAMPLE_ITEM_A))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        get(&public, &format!("/api/items/{}", db::SAMPLE_ITEM_B))
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let conn = db::open(&db_path).expect("open db");
    let (blocked, decision): (i64, String) = conn
        .query_row(
            "SELECT rule_blocked, decision FROM items WHERE id = ?1",
            [db::SAMPLE_ITEM_A],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("item state");
    assert_eq!(blocked, 0);
    assert_eq!(decision, "allow");
    drop(conn);

    let (status, unchanged) = reload_rules(&private).await;
    assert_eq!(status, StatusCode::OK, "{unchanged}");
    assert_eq!(unchanged["outcome"], "unchanged");
    assert_eq!(unchanged["version"], "v3");
}

#[tokio::test]
async fn ingest_batch_applies_active_rules_and_fills_author_external_id() {
    let rules = rules_with_tags("v1", &["w4-blocked"]);
    let fixture = write_fixture(&rules);
    let item_id = "cccccccccccccccccccccccccccccccccccccccc";
    let body = batch_body(serde_json::json!([ingest_item(
        item_id,
        "w4-blocked",
        "pixiv:777",
        "rules-work"
    )]));
    let headers = signed_headers(
        "/internal/ingest/batch",
        &body,
        "rules-batch-1",
        crypto::unix_now(),
    );
    let (status, value) =
        post_signed(&fixture.private, "/internal/ingest/batch", &headers, &body).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["accepted"], 1);

    assert_eq!(
        get(&fixture.public, &format!("/api/items/{item_id}"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (status, list) = get_json(&fixture.public, "/api/items?limit=100").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!item_ids(&list).iter().any(|id| id == item_id), "{list}");

    let conn = db::open(&fixture.db_path).expect("open db");
    let (blocked, reason): (i64, Option<String>) = conn
        .query_row(
            "SELECT rule_blocked, rule_reason FROM items WHERE id = ?1",
            [item_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("rule state");
    assert_eq!(blocked, 1);
    assert!(
        reason
            .as_deref()
            .is_some_and(|reason| reason.contains("tag blacklist")),
        "{reason:?}"
    );
    let external: Option<String> = conn
        .query_row(
            "SELECT external_id FROM authors WHERE id = 'pixiv:777'",
            [],
            |row| row.get(0),
        )
        .expect("author external id");
    assert_eq!(external.as_deref(), Some("777"));
}

#[tokio::test]
async fn desktop_push_applies_active_rules_before_index_refresh() {
    let rules = rules_with_tags("v1", &["desktop-blocked"]);
    let fixture = write_fixture(&rules);
    let auth = format!("Bearer {DEVICE_TOKEN}");
    let body = serde_json::to_vec(&serde_json::json!({
        "items": [{
            "id": db::SAMPLE_ITEM_A,
            "base_revision": 1,
            "tags": [{"name": "desktop-blocked", "category": "general"}]
        }]
    }))
    .expect("push json");
    let (status, response) = call(
        &fixture.private,
        Method::POST,
        "/api/desktop/push",
        &[
            ("authorization", auth.as_str()),
            ("content-type", "application/json"),
        ],
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let value: Value = serde_json::from_slice(&response).expect("json");
    assert_eq!(value["applied"], 1);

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
            &format!("/api/items/{}", db::SAMPLE_ITEM_B)
        )
        .await
        .0,
        StatusCode::OK
    );

    let conn = db::open(&fixture.db_path).expect("open db");
    let blocked: i64 = conn
        .query_row(
            "SELECT rule_blocked FROM items WHERE id = ?1",
            [db::SAMPLE_ITEM_A],
            |row| row.get(0),
        )
        .expect("rule state");
    assert_eq!(blocked, 1);
}
