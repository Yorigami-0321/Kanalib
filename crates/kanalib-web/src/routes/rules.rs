//! 私网规则管理：状态查询与强制重载 + 全量复核。

use axum::{extract::State, http::StatusCode, response::Response};
use serde::Serialize;
use serde_json::json;
use std::sync::Arc;

use crate::{
    AppState, db,
    response::{api_error, internal, json_response},
    rules_state::ReloadOutcome,
};

#[derive(Serialize)]
struct StatusResponse {
    ok: bool,
    configured: bool,
    version: Option<String>,
    hash: Option<String>,
    path: Option<String>,
    tag_blacklist_empty: bool,
    last_error: Option<String>,
    blocked_items: u32,
}

#[derive(Serialize)]
struct ReloadResponse {
    ok: bool,
    outcome: &'static str,
    version: Option<String>,
    hash: Option<String>,
    screened: u32,
    blocked: u32,
    unblocked: u32,
    changed: u32,
}

pub async fn status(State(state): State<AppState>) -> Response {
    let current = state.rules.current();
    let configured = current.is_some();
    let version = current.as_ref().map(|loaded| loaded.version.clone());
    let hash = current.as_ref().map(|loaded| loaded.config_hash.clone());
    let tag_blacklist_empty = current
        .as_ref()
        .map(|loaded| loaded.config.tag_blacklist_is_empty())
        .unwrap_or(true);
    let path = state.rules.path().map(|path| path.display().to_string());
    let last_error = state.rules.last_error();

    let db_path = state.db_path.as_ref().clone();
    let count = tokio::task::spawn_blocking(move || {
        let conn = db::open_read(&db_path)?;
        db::count_rule_blocked(&conn)
    })
    .await;
    match count {
        Ok(Ok(blocked_items)) => json_response(
            StatusCode::OK,
            StatusResponse {
                ok: true,
                configured,
                version,
                hash,
                path,
                tag_blacklist_empty,
                last_error,
                blocked_items,
            },
        ),
        Ok(Err(error)) => {
            tracing::error!(%error, "rules status count failed");
            internal()
        }
        Err(error) => {
            tracing::error!(%error, "rules status task failed");
            internal()
        }
    }
}

pub async fn reload(State(state): State<AppState>) -> Response {
    let db_path = state.db_path.as_ref().clone();
    let rules = Arc::clone(&state.rules);
    let result = tokio::task::spawn_blocking(move || {
        let outcome = rules.reload()?;
        if outcome == ReloadOutcome::Unconfigured {
            return Ok::<_, anyhow::Error>((outcome, None));
        }
        let loaded = rules
            .current()
            .ok_or_else(|| anyhow::anyhow!("rules configured but no active snapshot"))?;
        let mut conn = db::open_write(&db_path)?;
        let report = db::rescreen_all(&mut conn, &loaded.config)?;
        Ok((
            outcome,
            Some((loaded.version.clone(), loaded.config_hash.clone(), report)),
        ))
    })
    .await;

    match result {
        Ok(Ok((ReloadOutcome::Unconfigured, _))) => api_error(
            StatusCode::CONFLICT,
            "rules_unconfigured",
            "rules file is not configured",
        ),
        Ok(Ok((outcome, Some((version, hash, report))))) => json_response(
            StatusCode::OK,
            ReloadResponse {
                ok: true,
                outcome: outcome.as_str(),
                version: Some(version),
                hash: Some(hash),
                screened: report.screened,
                blocked: report.blocked,
                unblocked: report.unblocked,
                changed: report.changed,
            },
        ),
        Ok(Ok((_outcome, None))) => internal(),
        Ok(Err(error)) => {
            tracing::warn!(%error, "web rules reload failed; keeping previous snapshot");
            json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "ok": false,
                    "error": {
                        "code": "rules_reload_failed",
                        "message": error.to_string(),
                    }
                }),
            )
        }
        Err(error) => {
            tracing::error!(%error, "web rules reload task failed");
            internal()
        }
    }
}
