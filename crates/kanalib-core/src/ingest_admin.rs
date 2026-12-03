//! box 端 ingest 管理 API 的只读客户端。
//!
//! 桌面端只通过 `x-admin-token` 访问私网管理面；token 存在便携数据目录或
//! 系统凭据库，不写数据库、不写日志。请求全部走阻塞 reqwest，调用方应在
//! 后台线程执行。

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

/// 默认 box 管理面（EasyTier 虚拟网络内）。
pub const DEFAULT_ENDPOINT: &str = "http://10.126.126.3:8792";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TaggingState {
    pub enabled: bool,
    pub configured: bool,
    pub endpoint: Option<String>,
    pub pending: i64,
    /// 队列里最早等待打标的条目；旧版 ingest 不返回时为空。
    pub pending_items: Vec<ReviewItem>,
    pub tagger_requests_total: u64,
    pub model_errors_total: u64,
    pub model_error_streak: u64,
    pub tagger_unavailable_reviews: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SourceTarget {
    pub kind: String,
    pub mode: Option<String>,
    pub content: Option<String>,
    pub tag: Option<String>,
    pub order: Option<String>,
    pub user_id: Option<String>,
    pub pages: Option<usize>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SourceSummary {
    pub id: String,
    pub kind: String,
    pub enabled: bool,
    pub active: bool,
    pub items: i64,
    pub bookmark_users: usize,
    pub last_sync_at: Option<i64>,
    pub last_error: Option<String>,
    pub targets: Vec<SourceTarget>,
}

/// box 端停留在 review 的条目；桌面端用它显示待补标队列。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ReviewItem {
    pub id: String,
    pub reason: Option<String>,
    pub width: u32,
    pub height: u32,
    pub updated_at: i64,
    pub source: String,
    pub title: String,
    pub author_name: Option<String>,
    pub score: Option<f64>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub tagging: TaggingState,
    pub sources: Vec<SourceSummary>,
    /// box 全部 review 数量（含非打标失败原因）。
    pub review_total: i64,
}

#[derive(Deserialize)]
struct TaggingEnvelope {
    #[serde(flatten)]
    tagging: TaggingState,
}

#[derive(Deserialize)]
struct SourcesEnvelope {
    sources: Vec<SourceSummary>,
}

#[derive(Deserialize, Default)]
struct StatusEnvelope {
    #[serde(default)]
    review: ReviewCount,
}

#[derive(Deserialize, Default)]
struct ReviewCount {
    #[serde(default)]
    count: i64,
}

#[derive(Deserialize)]
struct QueueResult {
    requeued: u64,
}

/// 去掉尾部 `/` 与误贴的 `/admin` 后缀，返回可直接拼 API 路径的基址。
pub fn normalize_endpoint(raw: &str) -> String {
    let mut value = raw.trim();
    while let Some(stripped) = value.strip_suffix('/') {
        value = stripped;
    }
    if let Some(stripped) = value.strip_suffix("/admin") {
        value = stripped;
    }
    while let Some(stripped) = value.strip_suffix('/') {
        value = stripped;
    }
    value.to_string()
}

fn client() -> Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .build()
        .context("创建管理 API 客户端失败")
}

fn get_json<T: for<'de> Deserialize<'de>>(
    client: &reqwest::blocking::Client,
    base: &str,
    path: &str,
    token: &str,
) -> Result<T> {
    let url = format!("{base}{path}");
    let response = client
        .get(&url)
        .header("x-admin-token", token)
        .send()
        .with_context(|| format!("无法连接 {url}"))?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        bail!("管理 token 无效或未设置");
    }
    if !response.status().is_success() {
        bail!("管理 API 返回 {}", response.status());
    }
    response
        .json::<T>()
        .with_context(|| format!("解析 {url} 响应失败"))
}

/// 一次读取打标状态与私网来源；box 未启动时返回可读错误。
pub fn fetch_snapshot(endpoint: &str, token: &str) -> Result<Snapshot> {
    let base = normalize_endpoint(endpoint);
    if base.is_empty() {
        bail!("未配置 box 管理地址");
    }
    let client = client()?;
    let tagging = get_json::<TaggingEnvelope>(&client, &base, "/admin/api/tagging", token)?;
    let sources = get_json::<SourcesEnvelope>(&client, &base, "/admin/api/sources", token)?;
    let status = get_json::<StatusEnvelope>(&client, &base, "/admin/api/status", token)?;
    Ok(Snapshot {
        tagging: tagging.tagging,
        sources: sources.sources,
        review_total: status.review.count,
    })
}

/// 单独读取 review 列表；调用频率应低于状态快照（列表带标签，响应更大）。
pub fn fetch_reviews(endpoint: &str, token: &str) -> Result<Vec<ReviewItem>> {
    let base = normalize_endpoint(endpoint);
    if base.is_empty() {
        bail!("未配置 box 管理地址");
    }
    let client = client()?;
    get_json::<Vec<ReviewItem>>(&client, &base, "/admin/api/review?limit=200", token)
}

/// 把单条 review 重新放回 pending，让 box 重新跑规则/打标。
pub fn recheck_item(endpoint: &str, token: &str, item_id: &str) -> Result<()> {
    let base = normalize_endpoint(endpoint);
    if base.is_empty() {
        bail!("未配置 box 管理地址");
    }
    let url = format!("{base}/admin/api/items/{item_id}/recheck");
    let response = client()?
        .post(&url)
        .header("x-admin-token", token)
        .json(&serde_json::json!({ "force": true }))
        .send()
        .with_context(|| format!("无法连接 {url}"))?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        bail!("管理 token 无效或未设置");
    }
    if !response.status().is_success() {
        bail!("重新入队失败：HTTP {}", response.status());
    }
    Ok(())
}

/// 手动开启/暂停 box 端来源打标队列；返回重新入队的 review 条数。
pub fn set_queue(endpoint: &str, token: &str, enabled: bool) -> Result<u64> {
    let base = normalize_endpoint(endpoint);
    if base.is_empty() {
        bail!("未配置 box 管理地址");
    }
    let url = format!("{base}/admin/api/tagging/queue");
    let response = client()?
        .post(&url)
        .header("x-admin-token", token)
        .json(&serde_json::json!({ "enabled": enabled }))
        .send()
        .with_context(|| format!("无法连接 {url}"))?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        bail!("管理 token 无效或未设置");
    }
    if !response.status().is_success() {
        bail!("管理 API 返回 {}", response.status());
    }
    Ok(response.json::<QueueResult>()?.requeued)
}

#[cfg(test)]
mod tests {
    use super::normalize_endpoint;

    #[test]
    fn endpoint_normalization_accepts_admin_urls() {
        assert_eq!(
            normalize_endpoint("http://10.126.126.3:8792/"),
            "http://10.126.126.3:8792"
        );
        assert_eq!(
            normalize_endpoint(" http://10.126.126.3:8792/admin/ "),
            "http://10.126.126.3:8792"
        );
    }
}
