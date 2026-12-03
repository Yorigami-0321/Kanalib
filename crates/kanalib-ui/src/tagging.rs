//! 打标页：box 私网来源与队列开关、本地打标队列、低置信度审核。
//!
//! 这里只做展示与触发；所有耗时操作（box 管理 API、Python tagger 探测）都走
//! 后台线程，GPUI 线程不阻塞。

use std::time::Instant;

use crate::app::KanalibApp;
use crate::components::card;
use crate::localization::{t, t_args};
use crate::settings::{
    SETTINGS_MAX_WIDTH, format_tag_eta_text, format_tag_throughput, tag_queue_phase,
};
use crate::tags::group_reviews_by_asset;
use crate::theme::*;
use crate::*;
use ely_gpui_component::buttons::{Button, ButtonVariant};
use ely_gpui_component::forms::Input;
use ely_gpui_component::primitives::IconName;
use ely_gpui_component::theme::ControlSize;
use gpui::{
    AnyElement, App, Context, Entity, FontWeight, Hsla, IntoElement, SharedString, Window, div, px,
    white,
};
use kanalib_core::ingest_admin::{ReviewItem, Snapshot};
use kanalib_core::model::{TagQueueStatus, TagReviewState};

/// box 管理面在本次运行期的 UI 快照；token 存在便携数据目录/系统凭据库。
#[derive(Clone, Debug)]
pub(crate) enum TaggerProbe {
    Loaded {
        device: String,
        classes: usize,
    },
    Idle {
        device: String,
    },
    /// 托管器已拉起进程、等 `/health` 通过；与「模型待加载」区分开。
    Starting {
        detail: String,
    },
    Failed(String),
}

#[derive(Clone, Default)]
pub(crate) struct BoxIngestState {
    pub snapshot: Option<Snapshot>,
    /// 用户主动点击「刷新」时为 true；只有它会让状态 chip 显示“连接中”、
    /// 刷新按钮转圈。自动轮询走 `refreshing`，不能碰这两个视觉效果。
    pub loading: bool,
    /// 后台静默刷新是否在途；用于防重入，不驱动任何 loading 视觉。
    pub refreshing: bool,
    pub toggling: bool,
    pub token_saved: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub last_refresh: Option<Instant>,
    /// (是否连通, 说明)；本地 tagger 端口探测结果。
    pub tagger_probe: Option<TaggerProbe>,
    /// 正在把 box 的失败 review 批量重新入队。
    pub requeueing: bool,
    pub requeue_notice: Option<String>,
    /// box 待审核条目（低频刷新，避免每 14 秒拉一次带标签的大响应）。
    pub reviews: Vec<ReviewItem>,
    pub reviews_loaded: bool,
    pub reviews_loading: bool,
}

impl BoxIngestState {
    pub(crate) fn tagging(&self) -> Option<&kanalib_core::ingest_admin::TaggingState> {
        self.snapshot.as_ref().map(|snapshot| &snapshot.tagging)
    }
}

fn chip(label: SharedString, tone: Hsla, colors: UiColors) -> impl IntoElement {
    div()
        .flex_none()
        .px(px(SPACE_1_5))
        .py(px(1.))
        .rounded(px(999.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.sunken)
        .text_xs()
        .text_color(tone)
        .child(label)
}

fn info_row(label: SharedString, value: String, tone: Hsla, colors: UiColors) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap(px(SPACE_2))
        .text_xs()
        .child(
            div()
                .flex_none()
                .w(px(108.))
                .text_color(colors.subtle)
                .child(label),
        )
        .child(div().flex_1().min_w(px(0.)).text_color(tone).child(value))
        .into_any_element()
}

fn switch(id: &'static str, on: bool, disabled: bool, colors: UiColors) -> impl IntoElement {
    div()
        .id(id)
        .w(px(46.))
        .h(px(24.))
        .flex_none()
        .relative()
        .rounded(px(999.))
        .bg(if on {
            colors.success
        } else {
            colors.border_strong
        })
        .when(disabled, |node| node.opacity(0.45))
        .when(!disabled, |node| node.cursor_pointer())
        .child(
            div()
                .absolute()
                .top(px(3.))
                .left(px(if on { 25. } else { 3. }))
                .w(px(18.))
                .h(px(18.))
                .rounded_full()
                .bg(white()),
        )
}

/// box 端因打标后端不可用而落到 review 的原因。
pub(crate) fn is_tagger_failure(reason: Option<&str>) -> bool {
    matches!(
        reason,
        Some("model tagging failed" | "tag budget short; tagger unavailable")
    )
}

fn source_name(cx: &App, id: &str) -> SharedString {
    match id {
        "public" => t(cx, "tagging.sources.name.public"),
        "pixiv" => t(cx, "tagging.sources.name.pixiv"),
        "mock" => t(cx, "tagging.sources.name.mock"),
        other => SharedString::from(other.to_string()),
    }
}

fn target_text(cx: &App, target: &kanalib_core::ingest_admin::SourceTarget) -> String {
    let mut parts = vec![target.kind.clone()];
    for value in [
        target.mode.as_ref(),
        target.content.as_ref(),
        target.tag.as_ref(),
        target.order.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        parts.push(value.clone());
    }
    if let Some(user) = &target.user_id {
        parts.push(format!("user {user}"));
    }
    let pages = target.pages.unwrap_or(1);
    let limit = target.limit.unwrap_or(50);
    parts.push(
        t_args(
            cx,
            "tagging.sources.pages_limit",
            &[("pages", &pages.to_string()), ("limit", &limit.to_string())],
        )
        .to_string(),
    );
    parts.join(" · ")
}

impl KanalibApp {
    pub(crate) fn open_tagging(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::Tagging;
        self.tag_return_pending = false;
        self.dedup_confirm = None;
        self.tag_retag_confirm = None;
        self.refresh_tag_settings(cx);
        self.refresh_tag_reviews(cx);
        self.refresh_ingest_snapshot(cx);
        self.refresh_box_reviews(cx);
        self.probe_local_tagger(cx);
    }

    /// 读取 box 管理 API；没有 token 时给出可操作的提示，不发请求。
    pub(crate) fn refresh_ingest_snapshot(&mut self, cx: &mut Context<Self>) {
        if self.box_ingest.loading || self.box_ingest.refreshing {
            return;
        }
        let endpoint = self.ingest_endpoint.clone();
        let state = Arc::clone(&self.state);
        self.box_ingest.loading = true;
        self.box_ingest.error = None;
        let task = cx.background_executor().spawn(async move {
            match state.ingest_admin_token() {
                Ok(Some(token)) if !token.trim().is_empty() => (
                    true,
                    Some(kanalib_core::ingest_admin::fetch_snapshot(
                        &endpoint, &token,
                    )),
                ),
                Ok(_) => (false, None),
                Err(error) => (false, Some(Err(error))),
            }
        });
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let (token_saved, result) = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.box_ingest.loading = false;
                app.box_ingest.refreshing = false;
                app.box_ingest.last_refresh = Some(Instant::now());
                app.box_ingest.token_saved = token_saved;
                match result {
                    Some(Ok(snapshot)) => {
                        app.box_ingest.snapshot = Some(snapshot);
                        app.box_ingest.error = None;
                    }
                    Some(Err(error)) => {
                        app.box_ingest.error = Some(format!("{error:#}"));
                    }
                    None => {
                        app.box_ingest.error = Some(t(cx, "tagging.box.token_missing").to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 低频刷新 box review 列表；失败时保留上一次结果并标记读取失败。
    pub(crate) fn refresh_box_reviews(&mut self, cx: &mut Context<Self>) {
        if self.box_ingest.reviews_loading {
            return;
        }
        let endpoint = self.ingest_endpoint.clone();
        let state = Arc::clone(&self.state);
        self.box_ingest.reviews_loading = true;
        let task = cx.background_executor().spawn(async move {
            match state.ingest_admin_token() {
                Ok(Some(token)) if !token.trim().is_empty() => {
                    Some(kanalib_core::ingest_admin::fetch_reviews(&endpoint, &token))
                }
                Ok(_) => None,
                Err(error) => Some(Err(error)),
            }
        });
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.box_ingest.reviews_loading = false;
                match result {
                    Some(Ok(reviews)) => {
                        app.box_ingest.reviews = reviews;
                        app.box_ingest.reviews_loaded = true;
                    }
                    Some(Err(_)) | None => {
                        app.box_ingest.reviews_loaded = false;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 自动轮询：不清空快照、不切 loading、不清提示；失败时只更新错误文案，
    /// 页面继续显示最后一次成功的结果，避免每十几秒整块复位。
    pub(crate) fn refresh_ingest_snapshot_background(&mut self, cx: &mut Context<Self>) {
        if self.box_ingest.loading || self.box_ingest.refreshing {
            return;
        }
        // 没 token 且已经提示过时不再反复读凭据库；用户保存 token 会走手动刷新。
        if !self.box_ingest.token_saved
            && self.box_ingest.snapshot.is_none()
            && self.box_ingest.error.is_some()
        {
            return;
        }
        let endpoint = self.ingest_endpoint.clone();
        let state = Arc::clone(&self.state);
        self.box_ingest.refreshing = true;
        let task = cx.background_executor().spawn(async move {
            match state.ingest_admin_token() {
                Ok(Some(token)) if !token.trim().is_empty() => (
                    true,
                    Some(kanalib_core::ingest_admin::fetch_snapshot(
                        &endpoint, &token,
                    )),
                ),
                Ok(_) => (false, None),
                Err(error) => (false, Some(Err(error))),
            }
        });
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let (token_saved, result) = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.box_ingest.refreshing = false;
                app.box_ingest.last_refresh = Some(Instant::now());
                app.box_ingest.token_saved = token_saved;
                match result {
                    Some(Ok(snapshot)) => {
                        app.box_ingest.snapshot = Some(snapshot);
                        app.box_ingest.error = None;
                    }
                    Some(Err(error)) => {
                        let message = format!("{error:#}");
                        if app.box_ingest.error.as_deref() != Some(message.as_str()) {
                            app.box_ingest.error = Some(message);
                        }
                    }
                    None => {
                        if app.box_ingest.error.is_none() {
                            app.box_ingest.error =
                                Some(t(cx, "tagging.box.token_missing").to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn set_ingest_queue(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.box_ingest.toggling {
            return;
        }
        let endpoint = self.ingest_endpoint.clone();
        let state = Arc::clone(&self.state);
        self.box_ingest.toggling = true;
        self.box_ingest.notice = None;
        let task = cx.background_executor().spawn(async move {
            match state.ingest_admin_token() {
                Ok(Some(token)) if !token.trim().is_empty() => Some(
                    kanalib_core::ingest_admin::set_queue(&endpoint, &token, enabled),
                ),
                _ => None,
            }
        });
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.box_ingest.toggling = false;
                match result {
                    None => {
                        app.box_ingest.error = Some(t(cx, "tagging.box.token_missing").to_string());
                    }
                    Some(Err(error)) => {
                        app.box_ingest.error = Some(format!("{error:#}"));
                    }
                    Some(Ok(requeued)) => {
                        app.box_ingest.notice = Some(
                            t_args(
                                cx,
                                if enabled {
                                    "tagging.box.queue_started"
                                } else {
                                    "tagging.box.queue_paused"
                                },
                                &[("requeued", &requeued.to_string())],
                            )
                            .to_string(),
                        );
                        app.box_ingest.error = None;
                        app.refresh_ingest_snapshot(cx);
                        app.refresh_box_reviews(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn save_ingest_connection(
        &mut self,
        endpoint: String,
        token: String,
        cx: &mut Context<Self>,
    ) {
        let endpoint = kanalib_core::ingest_admin::normalize_endpoint(&endpoint);
        if endpoint.is_empty() {
            self.box_ingest.error = Some(t(cx, "tagging.box.endpoint_missing").to_string());
            cx.notify();
            return;
        }
        if let Err(error) = self.state.set_setting("ingest.admin_endpoint", &endpoint) {
            self.box_ingest.error = Some(
                t_args(
                    cx,
                    "tagging.box.save_failed",
                    &[("error", &format!("{error:#}"))],
                )
                .to_string(),
            );
            cx.notify();
            return;
        }
        self.ingest_endpoint = endpoint;
        if !token.trim().is_empty() {
            match self.state.set_ingest_admin_token(&token) {
                Ok(()) => {
                    self.box_ingest.token_saved = true;
                    self.box_ingest.notice = Some(t(cx, "tagging.box.saved").to_string());
                    self.box_ingest.error = None;
                }
                Err(error) => {
                    self.box_ingest.error = Some(
                        t_args(
                            cx,
                            "tagging.box.token_save_failed",
                            &[("error", &format!("{error:#}"))],
                        )
                        .to_string(),
                    );
                    cx.notify();
                    return;
                }
            }
        }
        self.refresh_ingest_snapshot(cx);
        self.refresh_box_reviews(cx);
        cx.notify();
    }

    pub(crate) fn clear_ingest_token(&mut self, cx: &mut Context<Self>) {
        match self.state.clear_ingest_admin_token() {
            Ok(()) => {
                self.box_ingest.snapshot = None;
                self.box_ingest.token_saved = false;
                self.box_ingest.notice = Some(t(cx, "tagging.box.token_cleared").to_string());
                self.box_ingest.error = None;
            }
            Err(error) => {
                self.box_ingest.error = Some(
                    t_args(
                        cx,
                        "tagging.box.token_clear_failed",
                        &[("error", &format!("{error:#}"))],
                    )
                    .to_string(),
                );
            }
        }
        cx.notify();
    }

    /// 调用本机 tagger 的 `/health`，同时验证 token 与模型是否就绪。
    pub(crate) fn probe_local_tagger(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move {
            // 先看托管器阶段：进程还没起来或正在退避时，/health 的失败原因没有意义。
            let status = kanalib_core::sidecar::tagger_supervisor_status();
            match status.phase {
                kanalib_core::sidecar::TaggerPhase::Starting => {
                    return TaggerProbe::Starting {
                        detail: "进程已启动，等待健康检查".to_string(),
                    };
                }
                kanalib_core::sidecar::TaggerPhase::Backoff => {
                    let error = status
                        .last_error
                        .unwrap_or_else(|| "打标服务启动失败".to_string());
                    return TaggerProbe::Failed(format!(
                        "{error}（{}s 后重试）",
                        status.backoff_secs
                    ));
                }
                _ => {}
            }
            match kanalib_core::sidecar::tagger_service_health() {
                Ok(health) if health.loaded => TaggerProbe::Loaded {
                    device: health.device,
                    classes: health.classes,
                },
                Ok(health) => TaggerProbe::Idle {
                    device: health.device,
                },
                Err(error) => TaggerProbe::Failed(format!("{error:#}")),
            }
        });
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.box_ingest.tagger_probe = Some(result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 把 box 端打标失败的 review 批量放回 pending。
    pub(crate) fn requeue_box_reviews(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if self.box_ingest.requeueing || ids.is_empty() {
            return;
        }
        let endpoint = self.ingest_endpoint.clone();
        let state = Arc::clone(&self.state);
        let total = ids.len();
        self.box_ingest.requeueing = true;
        self.box_ingest.requeue_notice = None;
        // 整批请求最多 200 条 × 15 秒超时，全部是阻塞 reqwest 调用；
        // 放进独立线程，避免占住 background executor 拖慢数据库与缩略图任务。
        enum Outcome {
            MissingToken,
            Failed(String),
            Done {
                total: usize,
                failed: usize,
                last_error: String,
            },
        }
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            use std::sync::atomic::{AtomicUsize, Ordering};
            let token = match state.ingest_admin_token() {
                Ok(Some(token)) if !token.trim().is_empty() => token,
                Ok(_) => {
                    let _ = tx.send_blocking(Outcome::MissingToken);
                    return;
                }
                Err(error) => {
                    let _ = tx.send_blocking(Outcome::Failed(format!("{error:#}")));
                    return;
                }
            };
            let ids = Arc::new(ids);
            let next = Arc::new(AtomicUsize::new(0));
            let failed = Arc::new(AtomicUsize::new(0));
            let last_error = Arc::new(std::sync::Mutex::new(String::new()));
            let workers = ids.len().min(4).max(1);
            let mut handles = Vec::with_capacity(workers);
            for _ in 0..workers {
                let ids = Arc::clone(&ids);
                let next = Arc::clone(&next);
                let failed = Arc::clone(&failed);
                let last_error = Arc::clone(&last_error);
                let endpoint = endpoint.clone();
                let token = token.clone();
                handles.push(std::thread::spawn(move || {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= ids.len() {
                            break;
                        }
                        if let Err(error) =
                            kanalib_core::ingest_admin::recheck_item(&endpoint, &token, &ids[index])
                        {
                            failed.fetch_add(1, Ordering::Relaxed);
                            if let Ok(mut message) = last_error.lock() {
                                *message = format!("{error:#}");
                            }
                        }
                    }
                }));
            }
            for handle in handles {
                let _ = handle.join();
            }
            let failed = failed.load(Ordering::Relaxed);
            let last_error = last_error
                .lock()
                .map(|message| message.clone())
                .unwrap_or_default();
            let _ = tx.send_blocking(Outcome::Done {
                total,
                failed,
                last_error,
            });
        });
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let Ok(outcome) = rx.recv().await else {
                return;
            };
            let _ = weak.update(cx, |app, cx| {
                app.box_ingest.requeueing = false;
                let message = match outcome {
                    Outcome::MissingToken => t(cx, "tagging.box.token_missing").to_string(),
                    Outcome::Failed(error) => error,
                    Outcome::Done {
                        total,
                        failed,
                        last_error,
                    } => {
                        let mut message = t_args(
                            cx,
                            "tagging.box.requeued",
                            &[
                                ("n", &total.saturating_sub(failed).to_string()),
                                ("failed", &failed.to_string()),
                            ],
                        )
                        .to_string();
                        if failed > 0 && !last_error.is_empty() {
                            message.push_str("：");
                            message.push_str(&last_error);
                        }
                        message
                    }
                };
                app.box_ingest.requeue_notice = Some(message);
                cx.notify();
            });
            let _ = weak.update(cx, |app, cx| {
                app.refresh_ingest_snapshot(cx);
                app.refresh_box_reviews(cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn render_tagging_page(
        &self,
        this: &Entity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
        width: Pixels,
        colors: UiColors,
    ) -> AnyElement {
        let page_padding = px(SPACE_6);
        let endpoint_initial = self.ingest_endpoint.clone();
        let endpoint_input = window.use_keyed_state("kanalib-ingest-endpoint", cx, |window, cx| {
            let mut input = ely_gpui_component::forms::TextInput::new(window, cx)
                .placeholder("http://10.126.126.3:8792");
            input.set_text(endpoint_initial, cx);
            input
        });
        let token_input = window.use_keyed_state("kanalib-ingest-token", cx, |window, cx| {
            ely_gpui_component::forms::TextInput::new(window, cx)
                .placeholder_key("tagging.box.token_placeholder")
                .masked()
        });

        let this_back = this.clone();
        let this_refresh = this.clone();
        let this_toggle = this.clone();
        let this_save = this.clone();
        let this_clear = this.clone();

        let snapshot = self.box_ingest.snapshot.as_ref();
        let tagging = self.box_ingest.tagging();
        let token_saved = self.box_ingest.token_saved;
        let queue_on = tagging.is_some_and(|state| state.enabled);
        let configured = tagging.is_some_and(|state| state.configured);
        let switch_ready = snapshot.is_some() && configured && !self.box_ingest.toggling;

        let (status_label, status_tone) = if self.box_ingest.loading {
            (t(cx, "tagging.box.status_loading"), colors.muted)
        } else if self.box_ingest.error.is_some() {
            (t(cx, "tagging.box.status_offline"), colors.danger)
        } else if let Some(tagging) = tagging {
            if !tagging.configured {
                (t(cx, "tagging.box.status_unconfigured"), colors.warning)
            } else if tagging.enabled {
                (t(cx, "tagging.box.status_running"), colors.success)
            } else {
                (t(cx, "tagging.box.status_paused"), colors.muted)
            }
        } else {
            (t(cx, "tagging.box.status_unknown"), colors.subtle)
        };

        // 服务端计数在旧版 ingest 上只认旧原因串；这里用 review 列表做兜底，
        // 避免页面显示「待补标 0」但实际有大量失败条目。
        let review_failures = self
            .box_ingest
            .reviews
            .iter()
            .filter(|item| is_tagger_failure(item.reason.as_deref()))
            .count();
        let review_failures = review_failures.max(
            tagging
                .map(|state| state.tagger_unavailable_reviews as usize)
                .unwrap_or(0),
        );
        let box_card = card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_3))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t(cx, "tagging.box.title")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .child(t(cx, "tagging.box.desc")),
                            ),
                    )
                    .child(
                        div()
                            .id("box-queue-toggle")
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_2))
                            .child(chip(status_label, status_tone, colors))
                            .child(switch("box-queue-switch", queue_on, !switch_ready, colors))
                            .on_click(move |_, _, cx| {
                                if !switch_ready {
                                    return;
                                }
                                let _ = this_toggle
                                    .update(cx, |app, cx| app.set_ingest_queue(!queue_on, cx));
                            }),
                    ),
            )
            .child(div().h(px(1.)).bg(colors.border))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(SPACE_2))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.subtle)
                                    .child(t(cx, "tagging.box.endpoint")),
                            )
                            .child(div().w(px(300.)).child(Input::new(&endpoint_input))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_xs().text_color(colors.subtle).child(
                                if token_saved {
                                    t(cx, "tagging.box.token_saved")
                                } else {
                                    t(cx, "tagging.box.token_label")
                                },
                            ))
                            .child(div().w(px(240.)).child(Input::new(&token_input))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_1_5))
                            .child(
                                Button::new("box-save", t(cx, "tagging.box.save"))
                                    .size(ControlSize::Sm)
                                    .primary()
                                    .on_click(move |_, _, cx| {
                                        let endpoint = endpoint_input.read(cx).text().to_string();
                                        let token = token_input.read(cx).text().to_string();
                                        let _ = this_save.update(cx, |app, cx| {
                                            app.save_ingest_connection(endpoint, token, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("box-refresh", t(cx, "tagging.box.refresh"))
                                    .size(ControlSize::Sm)
                                    .icon(IconName::RefreshCw)
                                    .loading(self.box_ingest.loading)
                                    .on_click(move |_, _, cx| {
                                        let _ = this_refresh.update(cx, |app, cx| {
                                            app.refresh_ingest_snapshot(cx);
                                            app.refresh_box_reviews(cx);
                                        });
                                    }),
                            )
                            .when(token_saved, |row| {
                                row.child(
                                    Button::new(
                                        "box-clear-token",
                                        t(cx, "tagging.box.clear_token"),
                                    )
                                    .size(ControlSize::Sm)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_clear
                                                .update(cx, |app, cx| app.clear_ingest_token(cx));
                                        },
                                    ),
                                )
                            }),
                    ),
            )
            .children(
                self.box_ingest
                    .notice
                    .clone()
                    .map(|notice| div().text_xs().text_color(colors.accent).child(notice)),
            )
            .children(
                self.box_ingest
                    .error
                    .clone()
                    .map(|error| div().text_xs().text_color(colors.danger).child(error)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(SPACE_4))
                    .when_some(tagging, |grid, tagging| {
                        let endpoint = tagging
                            .endpoint
                            .clone()
                            .unwrap_or_else(|| t(cx, "tagging.box.backend_none").to_string());
                        grid.child(stat_block(
                            t(cx, "tagging.box.stat_pending"),
                            tagging.pending.to_string(),
                            colors.fg,
                            colors,
                        ))
                        .child(stat_block(
                            t(cx, "tagging.box.stat_reviews"),
                            review_failures.to_string(),
                            if review_failures > 0 {
                                colors.warning
                            } else {
                                colors.fg
                            },
                            colors,
                        ))
                        .child(stat_block(
                            t(cx, "tagging.box.stat_requests"),
                            tagging.tagger_requests_total.to_string(),
                            colors.fg,
                            colors,
                        ))
                        .child(stat_block(
                            t(cx, "tagging.box.stat_errors"),
                            t_args(
                                cx,
                                "tagging.box.error_streak",
                                &[
                                    ("total", &tagging.model_errors_total.to_string()),
                                    ("streak", &tagging.model_error_streak.to_string()),
                                ],
                            )
                            .to_string(),
                            if tagging.model_error_streak > 0 {
                                colors.danger
                            } else {
                                colors.muted
                            },
                            colors,
                        ))
                        .child(stat_block(
                            t(cx, "tagging.box.stat_backend"),
                            endpoint,
                            colors.muted,
                            colors,
                        ))
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "tagging.box.switch_note")),
            );

        let pending_total = tagging.map(|state| state.pending).unwrap_or(0);
        let pending_items: &[ReviewItem] = tagging
            .map(|state| state.pending_items.as_slice())
            .unwrap_or(&[]);
        let this_refresh_queue = this.clone();
        let mut pending_rows = div().flex().flex_col().gap(px(SPACE_1_5));
        for item in pending_items.iter().take(12) {
            let short = &item.id[..item.id.len().min(8)];
            let title = if item.title.trim().is_empty() {
                format!("#{short}")
            } else {
                item.title.clone()
            };
            let size = if item.width > 0 && item.height > 0 {
                format!("{}×{}", item.width, item.height)
            } else {
                String::new()
            };
            let mut meta = vec![item.source.clone()];
            if !size.is_empty() {
                meta.push(size);
            }
            meta.push(format!("#{short}"));
            pending_rows = pending_rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .px(px(SPACE_2))
                    .py(px(SPACE_1_5))
                    .rounded(px(RADIUS_MD))
                    .bg(colors.sunken)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.fg)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .child(meta.join(" · ")),
                            ),
                    ),
            );
        }
        let pending_card = card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_2))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t(cx, "tagging.box.pending_title")),
                            )
                            .child(chip(
                                t_args(
                                    cx,
                                    "tagging.sources.items",
                                    &[("n", &pending_total.to_string())],
                                ),
                                if pending_total > 0 {
                                    colors.accent
                                } else {
                                    colors.muted
                                },
                                colors,
                            )),
                    )
                    .child(
                        Button::new("box-pending-refresh", t(cx, "tagging.box.refresh"))
                            .size(ControlSize::Sm)
                            .variant(ButtonVariant::Ghost)
                            .on_click(move |_, _, cx| {
                                let _ = this_refresh_queue.update(cx, |app, cx| {
                                    app.refresh_ingest_snapshot(cx);
                                    app.refresh_box_reviews(cx);
                                });
                            }),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "tagging.box.pending_desc")),
            )
            .child(if self.box_ingest.snapshot.is_none() {
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "tagging.box.pending_offline"))
                    .into_any_element()
            } else if pending_total == 0 {
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "tagging.box.pending_empty"))
                    .into_any_element()
            } else if pending_items.is_empty() {
                div()
                    .text_xs()
                    .text_color(colors.warning)
                    .child(t_args(
                        cx,
                        "tagging.box.pending_no_detail",
                        &[("n", &pending_total.to_string())],
                    ))
                    .into_any_element()
            } else {
                pending_rows.into_any_element()
            })
            .children((pending_total > pending_items.len() as i64).then(|| {
                div().text_xs().text_color(colors.subtle).child(t_args(
                    cx,
                    "tagging.box.pending_more",
                    &[(
                        "n",
                        &(pending_total - pending_items.len() as i64).to_string(),
                    )],
                ))
            }));

        let sources_card = card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "tagging.sources.title")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "tagging.sources.desc")),
            )
            .child(match snapshot {
                Some(snapshot) if !snapshot.sources.is_empty() => {
                    let mut rows = div().flex().flex_col().gap(px(SPACE_1_5));
                    for source in &snapshot.sources {
                        let tone = if source.enabled {
                            colors.success
                        } else {
                            colors.subtle
                        };
                        let mut detail = vec![source.kind.clone()];
                        if source.active {
                            detail.push(t(cx, "tagging.sources.active").to_string());
                        }
                        if source.bookmark_users > 0 {
                            detail.push(
                                t_args(
                                    cx,
                                    "tagging.sources.bookmark_users",
                                    &[("n", &source.bookmark_users.to_string())],
                                )
                                .to_string(),
                            );
                        }
                        let targets = source
                            .targets
                            .iter()
                            .map(|target| target_text(cx, target))
                            .collect::<Vec<_>>()
                            .join("；");
                        rows = rows.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .px(px(SPACE_2))
                                .py(px(SPACE_1_5))
                                .rounded(px(RADIUS_MD))
                                .bg(colors.sunken)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(SPACE_1_5))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .truncate()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(colors.fg)
                                                .child(source_name(cx, &source.id)),
                                        )
                                        .child(chip(
                                            if source.enabled {
                                                t(cx, "tagging.sources.enabled")
                                            } else {
                                                t(cx, "tagging.sources.disabled")
                                            },
                                            tone,
                                            colors,
                                        ))
                                        .child(chip(
                                            t_args(
                                                cx,
                                                "tagging.sources.items",
                                                &[("n", &source.items.to_string())],
                                            ),
                                            colors.muted,
                                            colors,
                                        )),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(colors.muted)
                                        .child(detail.join(" · ")),
                                )
                                .children((!targets.is_empty()).then(|| {
                                    div().text_xs().text_color(colors.subtle).child(targets)
                                }))
                                .children(source.last_error.clone().map(|error| {
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(colors.danger)
                                        .child(error)
                                })),
                        );
                    }
                    rows.into_any_element()
                }
                _ => div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "tagging.sources.empty"))
                    .into_any_element(),
            });

        let queue = self.tag_queue_status.clone().unwrap_or_default();
        let box_reviews: Vec<&ReviewItem> = self
            .box_ingest
            .reviews
            .iter()
            .filter(|item| is_tagger_failure(item.reason.as_deref()))
            .collect();
        let box_review_ids = box_reviews
            .iter()
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        let box_review_ids_for_all = box_review_ids.clone();
        let this_requeue_all = this.clone();
        let this_refresh_reviews = this.clone();
        let mut box_review_rows = div().flex().flex_col().gap(px(SPACE_1_5));
        for item in box_reviews.iter().take(8) {
            let id = item.id.clone();
            let short = &item.id[..item.id.len().min(8)];
            let title = if item.title.trim().is_empty() {
                format!("#{short}")
            } else {
                item.title.clone()
            };
            let reason = item.reason.clone().unwrap_or_default();
            let this_one = this.clone();
            box_review_rows = box_review_rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .px(px(SPACE_2))
                    .py(px(SPACE_1_5))
                    .rounded(px(RADIUS_MD))
                    .bg(colors.sunken)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.fg)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .child(format!("{reason} · {} · #{short}", item.source)),
                            ),
                    )
                    .child(
                        Button::new(
                            SharedString::from(format!("box-requeue-{id}")),
                            t(cx, "tagging.box.requeue_one"),
                        )
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .disabled(self.box_ingest.requeueing)
                        .on_click(move |_, _, cx| {
                            let _ = this_one.update(cx, |app, cx| {
                                app.requeue_box_reviews(vec![id.clone()], cx)
                            });
                        }),
                    ),
            );
        }
        let box_reviews_card = card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_2))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t(cx, "tagging.box.reviews_title")),
                            )
                            .child(chip(
                                t_args(
                                    cx,
                                    "tagging.sources.items",
                                    &[("n", &box_reviews.len().to_string())],
                                ),
                                if box_reviews.is_empty() {
                                    colors.muted
                                } else {
                                    colors.warning
                                },
                                colors,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_1_5))
                            .child(
                                Button::new(
                                    "box-requeue-all",
                                    if self.box_ingest.requeueing {
                                        t(cx, "tagging.box.requeueing")
                                    } else {
                                        t(cx, "tagging.box.requeue_all")
                                    },
                                )
                                .size(ControlSize::Sm)
                                .primary()
                                .loading(self.box_ingest.requeueing)
                                .disabled(self.box_ingest.requeueing || box_review_ids.is_empty())
                                .on_click(move |_, _, cx| {
                                    let ids = box_review_ids_for_all.clone();
                                    let _ = this_requeue_all
                                        .update(cx, |app, cx| app.requeue_box_reviews(ids, cx));
                                }),
                            )
                            .child(
                                Button::new("box-reviews-refresh", t(cx, "tagging.box.refresh"))
                                    .size(ControlSize::Sm)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(move |_, _, cx| {
                                        let _ = this_refresh_reviews.update(cx, |app, cx| {
                                            app.refresh_ingest_snapshot(cx);
                                            app.refresh_box_reviews(cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "tagging.box.reviews_desc")),
            )
            .child(if self.box_ingest.snapshot.is_none() {
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "tagging.box.reviews_offline"))
                    .into_any_element()
            } else if !self.box_ingest.reviews_loaded {
                div()
                    .text_xs()
                    .text_color(colors.warning)
                    .child(t(cx, "tagging.box.reviews_load_failed"))
                    .into_any_element()
            } else if box_reviews.is_empty() {
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "tagging.box.reviews_empty"))
                    .into_any_element()
            } else {
                box_review_rows.into_any_element()
            })
            .children((box_reviews.len() > 8).then(|| {
                div().text_xs().text_color(colors.subtle).child(t_args(
                    cx,
                    "tagging.box.reviews_more",
                    &[("n", &(box_reviews.len() - 8).to_string())],
                ))
            }))
            .children(snapshot.and_then(|snapshot| {
                let other = snapshot.review_total - box_reviews.len() as i64;
                (other > 0).then(|| {
                    div().text_xs().text_color(colors.subtle).child(t_args(
                        cx,
                        "tagging.box.reviews_other",
                        &[("n", &other.to_string())],
                    ))
                })
            }))
            .children(
                self.box_ingest
                    .requeue_notice
                    .clone()
                    .map(|notice| div().text_xs().text_color(colors.accent).child(notice)),
            );

        let local_card = self.render_local_queue_card(this, cx, &queue, colors);
        let review_card = self.render_review_card(this, cx, colors);

        let column_width = (width - page_padding * 2.).min(px(SETTINGS_MAX_WIDTH));
        div()
            .w(width)
            .h_full()
            .flex()
            .flex_col()
            .bg(colors.bg)
            .child(
                div()
                    .h(px(PAGE_HEADER_HEIGHT))
                    .px(page_padding)
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t(cx, "page.tagging")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .child(t(cx, "tagging.subtitle")),
                            ),
                    )
                    .child(
                        Button::new("tagging-back", t(cx, "common.back_to_library")).on_click(
                            move |_, _, cx| {
                                let _ = this_back.update(cx, |app, cx| {
                                    app.screen = Screen::Library;
                                    cx.notify();
                                });
                            },
                        ),
                    ),
            )
            .child(
                div()
                    .id("tagging-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&self.tagging_scroll)
                    .px(page_padding)
                    .py(px(SPACE_6))
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_3))
                    .child(div().w(column_width).child(box_card))
                    .child(div().w(column_width).child(pending_card))
                    .child(div().w(column_width).child(sources_card))
                    .child(div().w(column_width).child(box_reviews_card))
                    .child(div().w(column_width).child(local_card))
                    .child(div().w(column_width).child(review_card)),
            )
            .into_any_element()
    }

    fn render_local_queue_card(
        &self,
        this: &Entity<Self>,
        cx: &App,
        queue: &TagQueueStatus,
        colors: UiColors,
    ) -> AnyElement {
        let this_pause = this.clone();
        let this_cancel = this.clone();
        let this_refresh = this.clone();
        let this_cpu = this.clone();
        let this_retry = this.clone();
        let this_prioritize = this.clone();
        let this_retag_selected = this.clone();
        let this_retag_view = this.clone();
        let service_running = matches!(
            self.box_ingest.tagger_probe,
            Some(TaggerProbe::Loaded { .. } | TaggerProbe::Idle { .. })
        );
        let queue_phase = tag_queue_phase(cx.global::<ely_gpui_component::i18n::I18n>(), queue);
        let gpu = match queue.gpu_available {
            Some(true) => t(cx, "settings.tag.gpu_available"),
            Some(false) => t(cx, "settings.tag.gpu_unavailable"),
            None => t(cx, "settings.tag.gpu_unknown"),
        };
        let device = queue
            .device
            .clone()
            .unwrap_or_else(|| t(cx, "settings.tag.device_none").to_string());
        let mut error_rows = div().flex().flex_col().gap(px(3.));
        if self.tag_job_errors.is_empty() {
            error_rows = error_rows.child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "settings.tag.no_errors")),
            );
        } else {
            for error in self.tag_job_errors.iter().take(8) {
                let name = error
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| error.path.display().to_string());
                error_rows = error_rows.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .px(px(SPACE_2))
                        .py(px(3.))
                        .rounded(px(RADIUS_SM))
                        .bg(colors.sunken)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(colors.fg)
                                .child(t_args(
                                    cx,
                                    "settings.tag.error_row",
                                    &[
                                        ("id", &error.job_id.to_string()),
                                        ("attempts", &error.attempts.to_string()),
                                        ("name", &name),
                                    ],
                                )),
                        )
                        .child(
                            div()
                                .max_w(px(420.))
                                .truncate()
                                .text_xs()
                                .text_color(colors.danger)
                                .child(error.last_error.clone().unwrap_or_else(|| {
                                    t(cx, "settings.tag.error_no_detail").to_string()
                                })),
                        ),
                );
            }
        }

        let probe_row = match &self.box_ingest.tagger_probe {
            Some(TaggerProbe::Loaded { device, classes }) => (
                t_args(
                    cx,
                    "tagging.local.probe_ok",
                    &[("detail", &format!("{device} · {classes}"))],
                )
                .to_string(),
                colors.success,
            ),
            Some(TaggerProbe::Idle { device }) => (
                t_args(
                    cx,
                    "tagging.local.probe_ok",
                    &[(
                        "detail",
                        &format!("{device} · {}", t(cx, "tagging.local.model_idle")),
                    )],
                )
                .to_string(),
                colors.success,
            ),
            Some(TaggerProbe::Starting { detail }) => (
                t_args(cx, "tagging.local.probe_starting", &[("detail", detail)]).to_string(),
                colors.subtle,
            ),
            Some(TaggerProbe::Failed(error)) => (
                t_args(cx, "tagging.local.probe_failed", &[("error", error)]).to_string(),
                colors.warning,
            ),
            None => (
                t(cx, "tagging.local.probe_unknown").to_string(),
                colors.subtle,
            ),
        };

        card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t(cx, "tagging.local.title")),
                    )
                    .child(chip(
                        queue_phase.clone(),
                        if queue.error > 0 {
                            colors.warning
                        } else {
                            colors.muted
                        },
                        colors,
                    )),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "tagging.local.desc")),
            )
            .child(info_row(
                t(cx, "settings.tag.queue_status_label"),
                t_args(
                    cx,
                    "settings.tag.queue_status",
                    &[
                        ("phase", queue_phase.as_ref()),
                        ("pending", &queue.pending.to_string()),
                        ("running", &queue.running.to_string()),
                        ("failed", &queue.error.to_string()),
                        ("done", &queue.done.to_string()),
                    ],
                )
                .to_string(),
                if queue.error > 0 {
                    colors.warning
                } else {
                    colors.fg
                },
                colors,
            ))
            .child(info_row(
                t(cx, "settings.tag.queue_round_label"),
                t_args(
                    cx,
                    "settings.tag.queue_round",
                    &[
                        ("done", &queue.completed.to_string()),
                        ("total", &queue.total.to_string()),
                        ("failed", &queue.failed.to_string()),
                        (
                            "rate",
                            &format_tag_throughput(
                                cx.global::<ely_gpui_component::i18n::I18n>(),
                                queue.throughput_per_sec,
                            ),
                        ),
                        (
                            "eta",
                            &format_tag_eta_text(
                                cx.global::<ely_gpui_component::i18n::I18n>(),
                                queue.eta_secs,
                            ),
                        ),
                    ],
                )
                .to_string(),
                colors.fg,
                colors,
            ))
            .child(info_row(
                t(cx, "tagging.local.gateway_label"),
                probe_row.0.clone(),
                probe_row.1,
                colors,
            ))
            .child(info_row(
                t(cx, "tagging.local.device_label"),
                if queue.device.is_none() {
                    if service_running {
                        t_args(
                            cx,
                            "tagging.local.device_idle_gateway",
                            &[("detail", probe_row.0.as_ref())],
                        )
                        .to_string()
                    } else {
                        t(cx, "tagging.local.device_idle").to_string()
                    }
                } else {
                    t_args(
                        cx,
                        "settings.tag.queue_device",
                        &[("device", &device), ("gpu", gpu.as_ref())],
                    )
                    .to_string()
                },
                colors.muted,
                colors,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(SPACE_1_5))
                    .child(
                        Button::new(
                            "tag-queue-pause",
                            if queue.paused {
                                t(cx, "settings.tag.resume")
                            } else {
                                t(cx, "settings.tag.pause")
                            },
                        )
                        .size(ControlSize::Sm)
                        .primary()
                        .disabled(queue.cancelling)
                        .on_click(move |_, _, cx| {
                            let _ = this_pause.update(cx, |app, cx| app.toggle_tag_queue(cx));
                        }),
                    )
                    .child(
                        Button::new("tag-queue-cancel", t(cx, "settings.tag.cancel"))
                            .size(ControlSize::Sm)
                            .loading(queue.cancelling)
                            .on_click(move |_, _, cx| {
                                let _ = this_cancel.update(cx, |app, cx| app.cancel_tag_queue(cx));
                            }),
                    )
                    .child(
                        Button::new("tag-queue-refresh", t(cx, "settings.tag.refresh_queue"))
                            .size(ControlSize::Sm)
                            .icon(IconName::RefreshCw)
                            .on_click(move |_, _, cx| {
                                let _ =
                                    this_refresh.update(cx, |app, cx| app.refresh_tag_settings(cx));
                            }),
                    )
                    .child(
                        Button::new(
                            "tag-queue-cpu-toggle",
                            if self.tag_cpu_allowed {
                                t(cx, "settings.tag.cpu_on")
                            } else {
                                t(cx, "settings.tag.cpu_off")
                            },
                        )
                        .size(ControlSize::Sm)
                        .on_click(move |_, _, cx| {
                            let _ = this_cpu.update(cx, |app, cx| app.toggle_cpu_tagging(cx));
                        }),
                    )
                    .child(
                        Button::new("tag-queue-retry-failed", t(cx, "settings.tag.retry_failed"))
                            .size(ControlSize::Sm)
                            .on_click(move |_, _, cx| {
                                let _ = this_retry.update(cx, |app, cx| app.retry_failed(cx));
                            }),
                    )
                    .child(
                        Button::new("tag-prioritize-selected", t(cx, "settings.tag.prioritize"))
                            .size(ControlSize::Sm)
                            .icon(IconName::ArrowUp)
                            .on_click(move |_, _, cx| {
                                let _ = this_prioritize
                                    .update(cx, |app, cx| app.prioritize_selected(cx));
                            }),
                    )
                    .child(
                        Button::new("tag-retag-selected", t(cx, "settings.tag.retag_selected"))
                            .size(ControlSize::Sm)
                            .icon(IconName::WandSparkles)
                            .on_click(move |_, _, cx| {
                                let _ = this_retag_selected
                                    .update(cx, |app, cx| app.request_retag(true, cx));
                            }),
                    )
                    .child(
                        Button::new("tag-retag-view", t(cx, "settings.tag.retag_view"))
                            .size(ControlSize::Sm)
                            .on_click(move |_, _, cx| {
                                let _ = this_retag_view
                                    .update(cx, |app, cx| app.request_retag(false, cx));
                            }),
                    ),
            )
            .children(
                queue
                    .message
                    .clone()
                    .map(|message| div().text_xs().text_color(colors.accent).child(message)),
            )
            .children(queue.last_error.clone().map(|error| {
                let path = queue
                    .last_error_path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| t(cx, "settings.tag.unknown_path").to_string());
                div()
                    .truncate()
                    .text_xs()
                    .text_color(colors.danger)
                    .child(t_args(
                        cx,
                        "settings.tag.last_error",
                        &[("path", &path), ("error", &error)],
                    ))
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(SPACE_1_5))
                    .px(px(SPACE_2))
                    .py(px(SPACE_1_5))
                    .rounded(px(RADIUS_MD))
                    .bg(colors.sunken)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_xs()
                            .text_color(colors.muted)
                            .child(t(cx, "tagging.local.tagger_hint")),
                    ),
            )
            .child(div().h(px(1.)).bg(colors.border))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.tag.errors")),
            )
            .child(error_rows)
            .into_any_element()
    }

    fn render_review_card(&self, this: &Entity<Self>, cx: &App, colors: UiColors) -> AnyElement {
        let this_refresh = this.clone();
        let groups = group_reviews_by_asset(&self.tag_reviews);
        let total = self.tag_reviews.len();
        let rows: AnyElement = if groups.is_empty() {
            div()
                .text_xs()
                .text_color(colors.subtle)
                .child(t(
                    cx,
                    if self.tag_review_running {
                        "settings.review.loading_rows"
                    } else {
                        "settings.review.empty"
                    },
                ))
                .into_any_element()
        } else {
            let mut rows = div().flex().flex_col().gap(px(SPACE_1_5));
            for (path, candidates) in groups {
                let file_name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                let mut tag_rows = div().flex().flex_col().gap(px(2.));
                for candidate in &candidates {
                    let this_accept = this.clone();
                    let this_ignore = this.clone();
                    let accept_path = path.clone();
                    let accept_tag = candidate.tag.clone();
                    let ignore_path = path.clone();
                    let ignore_tag = candidate.tag.clone();
                    tag_rows = tag_rows.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_1_5))
                            .px(px(SPACE_2))
                            .py(px(2.))
                            .rounded(px(RADIUS_SM))
                            .bg(colors.sunken)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .text_color(colors.fg)
                                    .child(t_args(
                                        cx,
                                        "settings.review.tag_row",
                                        &[
                                            ("tag", &candidate.tag),
                                            (
                                                "category",
                                                &crate::settings::tag_category_label(
                                                    cx.global::<ely_gpui_component::i18n::I18n>(),
                                                    &candidate.category,
                                                ),
                                            ),
                                        ],
                                    )),
                            )
                            .child(chip(
                                SharedString::from(format!("{:.3}", candidate.score)),
                                if candidate.score >= candidate.threshold {
                                    colors.muted
                                } else {
                                    colors.warning
                                },
                                colors,
                            ))
                            .child(
                                Button::new(
                                    SharedString::from(format!(
                                        "tagging-review-accept-{}-{accept_tag}",
                                        file_name
                                    )),
                                    t(cx, "settings.review.accept"),
                                )
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let _ = this_accept.update(cx, |app, cx| {
                                        app.apply_tag_review(
                                            accept_path.clone(),
                                            accept_tag.clone(),
                                            TagReviewState::Accepted,
                                            cx,
                                        );
                                    });
                                }),
                            )
                            .child(
                                Button::new(
                                    SharedString::from(format!(
                                        "tagging-review-ignore-{}-{ignore_tag}",
                                        file_name
                                    )),
                                    t(cx, "settings.review.ignore"),
                                )
                                .size(ControlSize::Sm)
                                .variant(ButtonVariant::Ghost)
                                .on_click(move |_, _, cx| {
                                    let _ = this_ignore.update(cx, |app, cx| {
                                        app.apply_tag_review(
                                            ignore_path.clone(),
                                            ignore_tag.clone(),
                                            TagReviewState::Ignored,
                                            cx,
                                        );
                                    });
                                }),
                            ),
                    );
                }
                let this_accept_all = this.clone();
                let this_ignore_all = this.clone();
                let accept_all_path = path.clone();
                let ignore_all_path = path.clone();
                let count = candidates.len();
                rows = rows.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(SPACE_1))
                        .px(px(SPACE_2))
                        .py(px(SPACE_1_5))
                        .rounded(px(RADIUS_MD))
                        .border_1()
                        .border_color(colors.border)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(SPACE_2))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .truncate()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.fg)
                                        .child(t_args(
                                            cx,
                                            "settings.review.asset_row",
                                            &[("name", &file_name), ("n", &count.to_string())],
                                        )),
                                )
                                .child(
                                    Button::new(
                                        SharedString::from(format!(
                                            "tagging-review-accept-all-{file_name}"
                                        )),
                                        t(cx, "settings.review.accept_all"),
                                    )
                                    .size(ControlSize::Sm)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_accept_all.update(cx, |app, cx| {
                                                app.apply_asset_review(
                                                    accept_all_path.clone(),
                                                    TagReviewState::Accepted,
                                                    cx,
                                                );
                                            });
                                        },
                                    ),
                                )
                                .child(
                                    Button::new(
                                        SharedString::from(format!(
                                            "tagging-review-ignore-all-{file_name}"
                                        )),
                                        t(cx, "settings.review.ignore_all"),
                                    )
                                    .size(ControlSize::Sm)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_ignore_all.update(cx, |app, cx| {
                                                app.apply_asset_review(
                                                    ignore_all_path.clone(),
                                                    TagReviewState::Ignored,
                                                    cx,
                                                );
                                            });
                                        },
                                    ),
                                ),
                        )
                        .child(tag_rows),
                );
            }
            rows.into_any_element()
        };

        card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t(cx, "tagging.review.title")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_1_5))
                            .child(chip(
                                t_args(cx, "settings.review.count", &[("n", &total.to_string())]),
                                colors.muted,
                                colors,
                            ))
                            .child(
                                Button::new(
                                    "tagging-review-refresh",
                                    if self.tag_review_running {
                                        t(cx, "settings.review.loading")
                                    } else {
                                        t(cx, "settings.review.refresh")
                                    },
                                )
                                .size(ControlSize::Sm)
                                .icon(IconName::RefreshCw)
                                .loading(self.tag_review_running)
                                .on_click(move |_, _, cx| {
                                    let _ = this_refresh
                                        .update(cx, |app, cx| app.refresh_tag_reviews(cx));
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "tagging.review.desc")),
            )
            .children(
                self.tag_review_notice
                    .clone()
                    .map(|notice| div().text_xs().text_color(colors.accent).child(notice)),
            )
            .child(rows)
            .into_any_element()
    }
}

fn stat_block(label: SharedString, value: String, tone: Hsla, colors: UiColors) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(1.))
        .min_w(px(96.))
        .child(div().text_xs().text_color(colors.subtle).child(label))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tone)
                .child(value),
        )
        .into_any_element()
}
