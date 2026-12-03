use crate::app::{KanalibApp, push_toast};
use crate::components::*;
use crate::format::*;
use crate::localization::{t, t_args};
use crate::platform::*;
use crate::theme::*;
use crate::*;
use ely_gpui_component::i18n::I18n;
use kanalib_core::sources::{SourceInfo, SourceKind};

mod render;

pub(crate) const SETTINGS_MAX_WIDTH: f32 = 1080.;
pub(crate) const TAG_ROW_HEIGHT: f32 = 54.;

/// 重打标范围在 `TagRetagConfirm` 里以中文词保存（确认框由 app.rs 渲染），消息侧按它取目录键。
const SCOPE_SELECTED: &str = "选中";
const SCOPE_VIEW: &str = "当前视图";

fn scope_key(scope: &str) -> &'static str {
    if scope == SCOPE_SELECTED {
        "settings.scope.selected"
    } else {
        "settings.scope.view"
    }
}

/// 设置页阈值编辑器按 sidecar 的类别顺序展示；未知类别不会出现在这里。
pub(crate) const TAG_CATEGORY_KEYS: [(&str, &str); 6] = [
    ("general", "settings.category.general"),
    ("character", "settings.category.character"),
    ("copyright", "settings.category.copyright"),
    ("style", "settings.category.style"),
    ("meta", "settings.category.meta"),
    ("rating", "settings.category.rating"),
];

/// 重打标超过这个数量先弹确认，避免误点把整个视图重新入队。
pub(crate) const TAG_RETAG_CONFIRM_THRESHOLD: usize = 500;

/// 队列区块最多展示的失败任务数。
pub(crate) const TAG_JOB_ERROR_LIMIT: usize = 5;

/// F-035：网络来源添加弹窗的类型入口。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RemoteAddKind {
    Immich,
    WebDav,
}

impl RemoteAddKind {
    pub(crate) fn kind(self) -> SourceKind {
        match self {
            Self::Immich => SourceKind::Immich,
            Self::WebDav => SourceKind::WebDav,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        remote_kind_label(self.kind())
    }

    pub(crate) fn url_placeholder(self) -> &'static str {
        match self {
            Self::Immich => "https://immich.example.com",
            Self::WebDav => "https://dav.example.com/remote.php/dav/files/user",
        }
    }

    pub(crate) fn from_kind(kind: SourceKind) -> Option<Self> {
        match kind {
            SourceKind::Immich => Some(Self::Immich),
            SourceKind::WebDav => Some(Self::WebDav),
            SourceKind::Local => None,
        }
    }
}

/// 网络来源行的一条结果反馈；消息不含密钥。
#[derive(Clone, Debug)]
pub(crate) struct RemoteSourceFeedback {
    pub(crate) message: String,
    pub(crate) severity: Severity,
}

/// 进行中的远端任务类型；F-073 6.2 要求按钮只为自己的任务显示加载态。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RemoteTask {
    Test,
    Sync,
}

#[derive(Clone, Debug)]
pub(crate) struct RemoteBusy {
    pub(crate) task: RemoteTask,
    pub(crate) label: String,
}

/// F-035 网络来源设置页的全部 UI 状态；凭据只留在系统凭据库与输入框。
#[derive(Default)]
pub(crate) struct RemoteSourcesState {
    pub(crate) loaded: bool,
    pub(crate) infos: Vec<SourceInfo>,
    /// `Ok(true)` 已保存，`Ok(false)` 未保存，`Err` 表示读取凭据库失败。
    pub(crate) credentials: HashMap<i64, Result<bool, String>>,
    pub(crate) busy: HashMap<i64, RemoteBusy>,
    pub(crate) feedback: HashMap<i64, RemoteSourceFeedback>,
    pub(crate) add_kind: Option<RemoteAddKind>,
    pub(crate) add_epoch: u64,
    pub(crate) add_error: Option<String>,
    pub(crate) api_key_target: Option<i64>,
    pub(crate) api_key_epoch: u64,
    pub(crate) remove_confirm: Option<i64>,
}

/// 远端来源只读徽标文案；本地来源不该走到这里（品牌名与名称不翻译）。
pub(crate) fn remote_kind_label(kind: SourceKind) -> &'static str {
    match kind {
        SourceKind::Immich => "Immich",
        SourceKind::WebDav => "WebDAV",
        SourceKind::Local => {
            if crate::localization::is_english() {
                "Local"
            } else {
                "本地"
            }
        }
    }
}

/// 添加来源前的前置校验：非空、http(s)、有主机名且不含空白；错误原文由 app.rs 弹窗显示。
pub(crate) fn validate_remote_url(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(if crate::localization::is_english() {
            "Enter a base URL".to_string()
        } else {
            "请输入 base URL".to_string()
        });
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err(if crate::localization::is_english() {
            "The URL cannot contain whitespace".to_string()
        } else {
            "URL 不能包含空白字符".to_string()
        });
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("https://") {
        rest
    } else if let Some(rest) = lower.strip_prefix("http://") {
        rest
    } else {
        return Err(if crate::localization::is_english() {
            "The URL must start with http:// or https://".to_string()
        } else {
            "URL 必须以 http:// 或 https:// 开头".to_string()
        });
    };
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() || host.starts_with(':') {
        return Err(if crate::localization::is_english() {
            "The URL is missing a host name".to_string()
        } else {
            "URL 缺少主机名".to_string()
        });
    }
    Ok(trimmed.to_string())
}

/// 远端“上次同步”展示文案；0 与 None 都读作从未。
pub(crate) fn remote_last_sync_text(i18n: &I18n, last_sync_at: Option<u64>) -> String {
    match last_sync_at {
        Some(seconds) if seconds > 0 => relative_time(seconds),
        _ => i18n.text("settings.remote.never", &[]).to_string(),
    }
}

fn remote_severity_color(severity: Severity, colors: UiColors) -> Hsla {
    match severity {
        Severity::Info => colors.accent,
        Severity::Success => colors.success,
        Severity::Warning => colors.warning,
        Severity::Danger => colors.danger,
    }
}

pub(crate) fn tag_category_label(i18n: &I18n, category: &str) -> SharedString {
    let key = TAG_CATEGORY_KEYS
        .iter()
        .find(|(name, _)| *name == category)
        .map(|(_, key)| *key)
        .unwrap_or("settings.category.unknown");
    i18n.text(key, &[])
}

/// 阈值按钮按 0.01 步进；保留两位小数并夹在 0–1，避免浮点累积成 0.18000001。
pub(crate) fn threshold_step(current: f32, delta: f32) -> f32 {
    (((current + delta).clamp(0.0, 1.0)) * 100.0).round() / 100.0
}

pub(crate) fn parse_tag_threshold_text(i18n: &I18n, text: &str) -> Result<f32, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(i18n.text("settings.tag.threshold_empty", &[]).to_string());
    }
    let value = trimmed
        .parse::<f32>()
        .map_err(|_| i18n.text("settings.tag.threshold_number", &[]).to_string())?;
    if !value.is_finite() {
        return Err(i18n.text("settings.tag.threshold_finite", &[]).to_string());
    }
    if !(0.0..=1.0).contains(&value) {
        return Err(i18n.text("settings.tag.threshold_range", &[]).to_string());
    }
    Ok(value)
}

pub(crate) fn tag_queue_phase(i18n: &I18n, status: &TagQueueStatus) -> SharedString {
    let key = if status.cancelling {
        "settings.tag.phase.cancelling"
    } else if status.paused {
        "settings.tag.phase.paused"
    } else if status.running > 0 {
        "settings.tag.phase.running"
    } else if status.pending > 0 {
        "settings.tag.phase.pending"
    } else if status.error > 0 {
        "settings.tag.phase.idle_failed"
    } else {
        "settings.tag.phase.idle"
    };
    i18n.text(key, &[])
}

pub(crate) fn format_tag_throughput(i18n: &I18n, rate: f32) -> String {
    if rate > 0.0 && rate.is_finite() {
        i18n.text("scan.throughput", &[("rate", &format!("{rate:.1}"))])
            .to_string()
    } else {
        "—".to_string()
    }
}

/// ETA 的中文时间单位；底栏（status_bar.rs）直接调用，设置页改用 `format_tag_eta_text`。
pub(crate) fn format_tag_eta(eta: Option<u64>) -> String {
    match eta {
        None => "—".to_string(),
        Some(0) => {
            if crate::localization::is_english() {
                "0 s".to_string()
            } else {
                "0 秒".to_string()
            }
        }
        Some(seconds) if seconds < 60 => {
            if crate::localization::is_english() {
                format!("{seconds} s")
            } else {
                format!("{seconds} 秒")
            }
        }
        Some(seconds) if seconds < 3_600 => {
            if crate::localization::is_english() {
                format!("{} min {:02} s", seconds / 60, seconds % 60)
            } else {
                format!("{} 分 {:02} 秒", seconds / 60, seconds % 60)
            }
        }
        Some(seconds) => {
            if crate::localization::is_english() {
                format!("{} h {:02} min", seconds / 3_600, (seconds % 3_600) / 60)
            } else {
                format!("{} 小时 {:02} 分", seconds / 3_600, (seconds % 3_600) / 60)
            }
        }
    }
}

/// 设置页队列行的 ETA 文案，时间单位走目录。
pub(crate) fn format_tag_eta_text(i18n: &I18n, eta: Option<u64>) -> String {
    match eta {
        None => i18n.text("settings.eta.none", &[]).to_string(),
        Some(0) => i18n.text("settings.eta.zero", &[]).to_string(),
        Some(seconds) if seconds < 60 => i18n
            .text("settings.eta.seconds", &[("n", &seconds.to_string())])
            .to_string(),
        Some(seconds) if seconds < 3_600 => i18n
            .text(
                "settings.eta.minutes",
                &[
                    ("m", &(seconds / 60).to_string()),
                    ("s", &format!("{:02}", seconds % 60)),
                ],
            )
            .to_string(),
        Some(seconds) => i18n
            .text(
                "settings.eta.hours",
                &[
                    ("h", &(seconds / 3_600).to_string()),
                    ("m", &format!("{:02}", (seconds % 3_600) / 60)),
                ],
            )
            .to_string(),
    }
}

/// Debug 覆盖全部展示字段；只用于判断 1s 轮询结果是否有变化，避免空闲时反复重绘。
pub(crate) fn tag_queue_signature(status: &TagQueueStatus) -> String {
    format!("{status:?}")
}

/// 来源排除规则的一行只读摘要。
pub(crate) fn scan_filter_summary(i18n: &I18n, filter: &ScanFilterConfig) -> String {
    let hidden = i18n.text(
        if filter.include_hidden {
            "settings.filters.hidden_included"
        } else {
            "settings.filters.hidden_excluded"
        },
        &[],
    );
    let unlimited = || i18n.text("settings.filters.unlimited", &[]).to_string();
    let min = filter.min_bytes.map(format_bytes).unwrap_or_else(unlimited);
    let max = filter.max_bytes.map(format_bytes).unwrap_or_else(unlimited);
    i18n.text(
        "settings.filters.summary",
        &[
            ("n", &filter.exclude_globs.len().to_string()),
            ("hidden", hidden.as_ref()),
            ("min", &min),
            ("max", &max),
        ],
    )
    .to_string()
}

/// 排除规则编辑器的大小输入：空串表示不限制，其余必须是整数字节数。
#[cfg(test)]
pub(crate) fn parse_optional_bytes(text: &str, label: &str) -> Result<Option<u64>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<u64>()
        .map(Some)
        .map_err(|_| format!("{label}必须是整数字节数（留空表示不限）"))
}

/// 备份频率的中文名来自 core；设置页按目录给出本地化名称。
fn backup_frequency_label(i18n: &I18n, frequency: backup::BackupFrequency) -> SharedString {
    let key = match frequency {
        backup::BackupFrequency::Daily => "settings.backup.daily",
        backup::BackupFrequency::Weekly => "settings.backup.weekly",
    };
    i18n.text(key, &[])
}

/// 自动备份计划的一行摘要（设置页只读展示）。
pub(crate) fn backup_plan_summary(i18n: &I18n, plan: &backup::BackupPlan) -> String {
    if !plan.enabled {
        return i18n
            .text("settings.backup.summary_disabled", &[])
            .to_string();
    }
    let frequency = backup_frequency_label(i18n, plan.frequency);
    let mut text = i18n
        .text(
            "settings.backup.summary_enabled",
            &[
                ("frequency", frequency.as_ref()),
                ("keep", &plan.keep_files.to_string()),
            ],
        )
        .to_string();
    if let Some(days) = plan.keep_days {
        text.push_str(
            i18n.text(
                "settings.backup.summary_keep_days",
                &[("days", &days.to_string())],
            )
            .as_ref(),
        );
    }
    text
}

/// 下次备份/待恢复信息的展示文本；纯函数便于单测。
pub(crate) fn backup_next_due_text(i18n: &I18n, status: &backup::BackupStatus) -> String {
    if let Some(pending) = &status.pending_restore {
        return i18n
            .text(
                "settings.backup.next_pending",
                &[("path", &pending.candidate.display().to_string())],
            )
            .to_string();
    }
    if !status.plan.enabled {
        return i18n.text("settings.backup.next_disabled", &[]).to_string();
    }
    match status.next_due {
        Some(due) if due <= SystemTime::now() => {
            i18n.text("settings.backup.next_due_now", &[]).to_string()
        }
        Some(due) => i18n
            .text(
                "settings.backup.next_due",
                &[("time", &backup::format_utc_datetime(due))],
            )
            .to_string(),
        None => i18n.text("settings.backup.next_unknown", &[]).to_string(),
    }
}

impl KanalibApp {
    /// 读取阈值、队列状态、CPU 开关与最近失败；设置页打开/操作后/轮询时调用。
    pub(crate) fn refresh_tag_settings(&mut self, cx: &mut Context<Self>) {
        match self.state.tag_thresholds() {
            Ok(thresholds) => self.tag_thresholds = Some(thresholds),
            Err(error) => {
                log::warn!("tag thresholds: {error:#}");
                self.tag_settings_notice = Some(
                    t_args(
                        cx,
                        "settings.notice.tag_thresholds_failed",
                        &[("error", &format!("{error:#}"))],
                    )
                    .to_string(),
                );
            }
        }
        self.tag_cpu_allowed = self.state.allow_cpu_tagging();
        self.refresh_tag_queue_status(cx);
        self.refresh_tag_job_errors();
        cx.notify();
    }

    /// 只刷新队列快照与失败首条；状态签名不变时不触发重绘。
    pub(crate) fn refresh_tag_queue_status(&mut self, cx: &mut Context<Self>) {
        let status = self.state.tag_queue_status();
        let signature = tag_queue_signature(&status);
        let changed = self.tag_queue_signature.as_deref() != Some(signature.as_str());
        self.tag_queue_status = Some(status);
        self.tag_queue_signature = Some(signature);
        if changed {
            cx.notify();
        }
    }

    pub(crate) fn refresh_tag_job_errors(&mut self) {
        match self.state.tag_job_errors(TAG_JOB_ERROR_LIMIT) {
            Ok(errors) => self.tag_job_errors = errors,
            Err(error) => log::warn!("tag job errors: {error:#}"),
        }
    }

    pub(crate) fn category_threshold_value(&self, category: &str) -> f32 {
        self.tag_thresholds
            .as_ref()
            .and_then(|thresholds| thresholds.categories.get(category).copied())
            .unwrap_or_else(|| {
                default_category_thresholds()
                    .get(category)
                    .copied()
                    .unwrap_or(0.2)
            })
    }

    pub(crate) fn apply_category_threshold(
        &mut self,
        category: &str,
        value: f32,
        cx: &mut Context<Self>,
    ) {
        if !TAG_CATEGORY_KEYS.iter().any(|(key, _)| *key == category) {
            self.tag_settings_notice = Some(
                t_args(
                    cx,
                    "settings.notice.tag_unknown_category",
                    &[("category", category)],
                )
                .to_string(),
            );
            cx.notify();
            return;
        }
        let label = tag_category_label(cx.global::<I18n>(), category);
        match self.state.set_category_threshold(category, value) {
            Ok(saved) => {
                self.tag_settings_notice = Some(
                    t_args(
                        cx,
                        "settings.notice.tag_threshold_saved",
                        &[("label", label.as_ref()), ("value", &format!("{saved:.2}"))],
                    )
                    .to_string(),
                );
            }
            Err(error) => {
                let message = t_args(
                    cx,
                    "settings.notice.tag_threshold_failed",
                    &[("label", label.as_ref()), ("error", &format!("{error:#}"))],
                )
                .to_string();
                self.tag_settings_notice = Some(message.clone());
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        self.refresh_tag_settings(cx);
        cx.notify();
    }

    pub(crate) fn step_category_threshold(
        &mut self,
        category: &str,
        delta: f32,
        cx: &mut Context<Self>,
    ) {
        let current = self.category_threshold_value(category);
        let next = threshold_step(current, delta);
        if (next - current).abs() < 0.0005 {
            let label = tag_category_label(cx.global::<I18n>(), category);
            self.tag_settings_notice = Some(
                t_args(
                    cx,
                    "settings.notice.tag_threshold_bound",
                    &[
                        ("label", label.as_ref()),
                        ("value", &format!("{current:.2}")),
                    ],
                )
                .to_string(),
            );
            cx.notify();
            return;
        }
        self.apply_category_threshold(category, next, cx);
    }

    pub(crate) fn reset_category_threshold(&mut self, category: &str, cx: &mut Context<Self>) {
        let default = default_category_thresholds()
            .get(category)
            .copied()
            .unwrap_or(0.2);
        self.apply_category_threshold(category, default, cx);
    }

    pub(crate) fn apply_tag_override(&mut self, name: &str, value: &str, cx: &mut Context<Self>) {
        let tag = normalize_tag_name(name);
        if tag.is_empty() {
            let message = t(cx, "settings.notice.tag_override_name");
            self.tag_settings_notice = Some(message.to_string());
            push_toast(&self.toaster, cx, message, Severity::Warning);
            cx.notify();
            return;
        }
        let value = match parse_tag_threshold_text(cx.global::<I18n>(), value) {
            Ok(value) => value,
            Err(message) => {
                let notice = t_args(
                    cx,
                    "settings.notice.tag_override_invalid",
                    &[("error", &message)],
                );
                self.tag_settings_notice = Some(notice.to_string());
                push_toast(&self.toaster, cx, notice, Severity::Warning);
                cx.notify();
                return;
            }
        };
        match self.state.set_tag_threshold(&tag, Some(value)) {
            Ok(saved) => {
                self.tag_settings_notice = Some(
                    t_args(
                        cx,
                        "settings.notice.tag_override_saved",
                        &[
                            ("tag", &tag),
                            ("value", &format!("{:.2}", saved.unwrap_or(value))),
                        ],
                    )
                    .to_string(),
                );
            }
            Err(error) => {
                let message = t_args(
                    cx,
                    "settings.notice.tag_override_failed",
                    &[("tag", &tag), ("error", &format!("{error:#}"))],
                )
                .to_string();
                self.tag_settings_notice = Some(message.clone());
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        self.refresh_tag_settings(cx);
        cx.notify();
    }

    pub(crate) fn clear_tag_override(&mut self, tag: &str, cx: &mut Context<Self>) {
        match self.state.set_tag_threshold(tag, None) {
            Ok(_) => {
                self.tag_settings_notice = Some(
                    t_args(cx, "settings.notice.tag_override_cleared", &[("tag", tag)]).to_string(),
                );
            }
            Err(error) => {
                let message = t_args(
                    cx,
                    "settings.notice.tag_override_clear_failed",
                    &[("tag", tag), ("error", &format!("{error:#}"))],
                )
                .to_string();
                self.tag_settings_notice = Some(message.clone());
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        self.refresh_tag_settings(cx);
        cx.notify();
    }

    /// 重算/重打标的目标路径：选中优先，否则当前可见视图。
    pub(crate) fn tag_target_paths(&self) -> (Vec<PathBuf>, &'static str) {
        let selected = self.selected_paths();
        if selected.is_empty() {
            let mut paths = self.visible_paths();
            paths.sort();
            paths.dedup();
            (paths, SCOPE_VIEW)
        } else {
            let mut paths = selected;
            paths.sort();
            paths.dedup();
            (paths, SCOPE_SELECTED)
        }
    }

    pub(crate) fn start_recompute_tag_thresholds(&mut self, cx: &mut Context<Self>) {
        if self.tag_recompute_running {
            return;
        }
        let (paths, scope) = self.tag_target_paths();
        let scope_label = t(cx, scope_key(scope));
        if paths.is_empty() {
            self.tag_settings_notice = Some(t(cx, "settings.notice.recompute_empty").to_string());
            let toast = t(cx, "settings.notice.recompute_empty_toast");
            push_toast(&self.toaster, cx, toast, Severity::Warning);
            cx.notify();
            return;
        }
        let count = paths.len();
        self.tag_recompute_running = true;
        self.tag_settings_notice = Some(
            t_args(
                cx,
                "settings.notice.recompute_running",
                &[
                    ("scope", scope_label.as_ref()),
                    ("count", &count.to_string()),
                ],
            )
            .to_string(),
        );
        let state = self.state.clone();
        let task = cx
            .background_executor()
            .spawn(async move { state.recompute_tag_thresholds(&paths) });
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.tag_recompute_running = false;
                let scope_label = t(cx, scope_key(scope));
                match result {
                    Ok(TagRecomputeSummary { updated, skipped }) => {
                        let message = t_args(
                            cx,
                            "settings.notice.recompute_done",
                            &[
                                ("scope", scope_label.as_ref()),
                                ("updated", &updated.to_string()),
                                ("skipped", &skipped.to_string()),
                            ],
                        );
                        app.tag_settings_notice = Some(message.to_string());
                        push_toast(&app.toaster, cx, message, Severity::Success);
                    }
                    Err(error) => {
                        let message = t_args(
                            cx,
                            "settings.notice.recompute_failed",
                            &[("error", &format!("{error:#}"))],
                        );
                        app.tag_settings_notice = Some(message.to_string());
                        push_toast(&app.toaster, cx, message, Severity::Danger);
                    }
                }
                app.refresh_tag_settings(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn request_retag(&mut self, selected_only: bool, cx: &mut Context<Self>) {
        let (mut paths, scope) = if selected_only {
            (self.selected_paths(), SCOPE_SELECTED)
        } else {
            (self.visible_paths(), SCOPE_VIEW)
        };
        paths.sort();
        paths.dedup();
        if paths.is_empty() {
            let message = t(
                cx,
                if selected_only {
                    "settings.notice.retag_select_first"
                } else {
                    "settings.notice.retag_view_empty"
                },
            );
            self.tag_settings_notice = Some(message.to_string());
            push_toast(&self.toaster, cx, message, Severity::Warning);
            cx.notify();
            return;
        }
        if paths.len() >= TAG_RETAG_CONFIRM_THRESHOLD {
            self.tag_retag_confirm = Some(TagRetagConfirm { paths, scope });
        } else {
            self.start_retag(paths, scope, cx);
        }
        cx.notify();
    }

    pub(crate) fn start_retag(
        &mut self,
        paths: Vec<PathBuf>,
        scope: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.tag_retag_running {
            self.tag_settings_notice = Some(t(cx, "settings.notice.retag_busy").to_string());
            cx.notify();
            return;
        }
        let count = paths.len();
        self.tag_retag_running = true;
        let scope_label = t(cx, scope_key(scope));
        self.tag_settings_notice = Some(
            t_args(
                cx,
                "settings.notice.retag_running",
                &[
                    ("scope", scope_label.as_ref()),
                    ("count", &count.to_string()),
                ],
            )
            .to_string(),
        );
        let state = self.state.clone();
        let task = cx
            .background_executor()
            .spawn(async move { state.retag_paths(&paths) });
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.tag_retag_running = false;
                let scope_label = t(cx, scope_key(scope));
                match result {
                    Ok(RetagSummary {
                        recomputed,
                        queued,
                        missing,
                    }) => {
                        let message = t_args(
                            cx,
                            "settings.notice.retag_done",
                            &[
                                ("scope", scope_label.as_ref()),
                                ("recomputed", &recomputed.to_string()),
                                ("queued", &queued.to_string()),
                                ("missing", &missing.to_string()),
                            ],
                        );
                        app.tag_settings_notice = Some(message.to_string());
                        push_toast(&app.toaster, cx, message, Severity::Success);
                    }
                    Err(error) => {
                        let message = t_args(
                            cx,
                            "settings.notice.retag_failed",
                            &[("error", &format!("{error:#}"))],
                        );
                        app.tag_settings_notice = Some(message.to_string());
                        push_toast(&app.toaster, cx, message, Severity::Danger);
                    }
                }
                app.refresh_tag_settings(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn prioritize_selected(&mut self, cx: &mut Context<Self>) {
        let mut paths = self.selected_paths();
        paths.sort();
        paths.dedup();
        if paths.is_empty() {
            let message = t(cx, "settings.notice.prioritize_select_first");
            self.tag_settings_notice = Some(message.to_string());
            push_toast(&self.toaster, cx, message, Severity::Warning);
            cx.notify();
            return;
        }
        match self.state.prioritize_tag_jobs(&paths, 100) {
            Ok(0) => {
                self.tag_settings_notice =
                    Some(t(cx, "settings.notice.prioritize_none").to_string());
            }
            Ok(count) => {
                self.tag_settings_notice = Some(
                    t_args(
                        cx,
                        "settings.notice.prioritize_done",
                        &[("n", &count.to_string())],
                    )
                    .to_string(),
                );
            }
            Err(error) => {
                let message = t_args(
                    cx,
                    "settings.notice.prioritize_failed",
                    &[("error", &format!("{error:#}"))],
                );
                self.tag_settings_notice = Some(message.to_string());
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        self.refresh_tag_settings(cx);
        cx.notify();
    }

    pub(crate) fn toggle_tag_queue(&mut self, cx: &mut Context<Self>) {
        let paused = self.state.shared.lock().unwrap().tag_status.paused;
        if paused {
            match self.state.resume_tag_queue() {
                Ok(()) => {
                    self.tag_settings_notice =
                        Some(t(cx, "settings.notice.queue_resumed").to_string());
                }
                Err(error) => {
                    let message = t_args(
                        cx,
                        "settings.notice.queue_resume_failed",
                        &[("error", &format!("{error:#}"))],
                    );
                    self.tag_settings_notice = Some(message.to_string());
                    push_toast(&self.toaster, cx, message, Severity::Danger);
                }
            }
        } else {
            self.state.pause_tag_queue();
            self.tag_settings_notice = Some(t(cx, "settings.notice.queue_paused").to_string());
        }
        self.refresh_tag_settings(cx);
        cx.notify();
    }

    pub(crate) fn cancel_tag_queue(&mut self, cx: &mut Context<Self>) {
        self.state.cancel_tag_queue();
        self.tag_settings_notice = Some(t(cx, "settings.notice.queue_cancelling").to_string());
        self.refresh_tag_settings(cx);
        cx.notify();
    }

    pub(crate) fn toggle_cpu_tagging(&mut self, cx: &mut Context<Self>) {
        let allow = !self.tag_cpu_allowed;
        match self.state.set_allow_cpu_tagging(allow) {
            Ok(()) => {
                self.tag_settings_notice = Some(
                    t(
                        cx,
                        if allow {
                            "settings.notice.cpu_on"
                        } else {
                            "settings.notice.cpu_off"
                        },
                    )
                    .to_string(),
                );
            }
            Err(error) => {
                let message = t_args(
                    cx,
                    "settings.notice.cpu_failed",
                    &[("error", &format!("{error:#}"))],
                );
                self.tag_settings_notice = Some(message.to_string());
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        self.refresh_tag_settings(cx);
        cx.notify();
    }

    pub(crate) fn refresh_cache_stats(&mut self, cx: &mut Context<Self>) {
        match self.state.cache_stats() {
            Ok(stats) => self.cache_stats = Some(stats),
            Err(error) => {
                log::warn!("cache stats: {error:#}");
                let message = t_args(
                    cx,
                    "settings.notice.cache_stats_failed",
                    &[("error", &format!("{error:#}"))],
                );
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        cx.notify();
    }

    /// 采集只读诊断快照；包含资产/队列/来源/错误/日志路径。
    pub(crate) fn refresh_diagnostics(&mut self) {
        let db_path = self.state.db_path();
        let Some(data_dir) = db_path.parent().map(Path::to_path_buf) else {
            return;
        };
        let (asset_count, queue_pending, queue_running, queue_error, last_error, sidecar_device) = {
            let shared = self.state.shared.lock().unwrap();
            (
                shared.counts.total(),
                shared.queue_pending,
                shared.queue_running,
                shared.queue_error,
                shared.error.clone(),
                shared.sidecar_device.clone(),
            )
        };
        let log_path = std::env::var_os("KANALIB_LOG_FILE").map(PathBuf::from);
        let context = DiagnosticsContext {
            asset_count: Some(asset_count),
            queue_pending: Some(queue_pending),
            queue_running: Some(queue_running),
            queue_error: Some(queue_error),
            sources: self.state.source_statuses(),
            last_scan: None,
            last_error,
            sidecar_device,
            log_path,
        };
        match diagnostics::collect(&data_dir, context) {
            Ok(snapshot) => self.diagnostic_snapshot = Some(snapshot),
            Err(error) => log::warn!("diagnostics: {error:#}"),
        }
        self.sync_source_statuses();
    }

    /// 立即备份数据库；阻塞的备份在后台执行器上跑，不占 UI 线程。
    pub(crate) fn start_backup(&mut self, cx: &mut Context<Self>) {
        if self.backup_running {
            return;
        }
        if self.state.shared.lock().unwrap().scanning {
            self.settings_notice = Some(t(cx, "settings.notice.backup_scanning").to_string());
            let toast = t(cx, "settings.notice.backup_scanning_toast");
            push_toast(&self.toaster, cx, toast, Severity::Warning);
            cx.notify();
            return;
        }
        let state = self.state.clone();
        self.backup_running = true;
        self.settings_notice = Some(t(cx, "settings.notice.backup_running").to_string());
        let task = cx
            .background_executor()
            .spawn(async move { state.backup_now() });
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.backup_running = false;
                match result {
                    Ok(report) => {
                        let integrity = t(
                            cx,
                            if report.integrity_ok {
                                "settings.backup.integrity_ok"
                            } else {
                                "settings.backup.integrity_bad"
                            },
                        );
                        let mut summary = t_args(
                            cx,
                            "settings.backup.result",
                            &[
                                ("path", &report.destination.display().to_string()),
                                ("size", &format_bytes(report.bytes)),
                                ("elapsed", &report.elapsed_ms.to_string()),
                                ("integrity", integrity.as_ref()),
                            ],
                        )
                        .to_string();
                        if !report.warnings.is_empty() {
                            summary.push_str(
                                t_args(
                                    cx,
                                    "settings.backup.warning_suffix",
                                    &[("warnings", &report.warnings.join("；"))],
                                )
                                .as_ref(),
                            );
                        }
                        app.last_backup = Some(summary);
                        let done = t_args(
                            cx,
                            "settings.notice.backup_done",
                            &[("path", &report.destination.display().to_string())],
                        );
                        app.settings_notice = Some(done.to_string());
                        push_toast(&app.toaster, cx, done, Severity::Success);
                        app.refresh_diagnostics();
                    }
                    Err(error) => {
                        let message = t_args(
                            cx,
                            "settings.notice.backup_failed",
                            &[("error", &format!("{error:#}"))],
                        );
                        app.last_backup = Some(message.to_string());
                        app.settings_notice = Some(message.to_string());
                        push_toast(&app.toaster, cx, message, Severity::Danger);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn open_backups_dir(&mut self, cx: &mut Context<Self>) {
        let data_dir = self.data_dir();
        match backup::ensure_backups_dir(&data_dir) {
            Ok(dir) => open_path(&dir),
            Err(error) => {
                self.settings_notice = Some(
                    t_args(
                        cx,
                        "settings.notice.backup_open_failed",
                        &[("error", &format!("{error:#}"))],
                    )
                    .to_string(),
                );
            }
        }
        cx.notify();
    }

    fn save_backup_plan(
        &mut self,
        plan: backup::BackupPlan,
        notice: String,
        cx: &mut Context<Self>,
    ) {
        match self.state.set_backup_plan(&plan) {
            Ok(()) => {
                self.settings_notice = Some(notice);
            }
            Err(error) => {
                self.settings_notice = Some(
                    t_args(
                        cx,
                        "settings.notice.backup_plan_failed",
                        &[("error", &format!("{error:#}"))],
                    )
                    .to_string(),
                );
            }
        }
        cx.notify();
    }

    pub(crate) fn toggle_backup_plan(&mut self, cx: &mut Context<Self>) {
        let mut plan = self.state.backup_status().plan;
        plan.enabled = !plan.enabled;
        let summary = backup_plan_summary(cx.global::<I18n>(), &plan);
        self.save_backup_plan(plan, summary, cx);
    }

    pub(crate) fn set_backup_frequency(
        &mut self,
        frequency: backup::BackupFrequency,
        cx: &mut Context<Self>,
    ) {
        let mut plan = self.state.backup_status().plan;
        if plan.frequency == frequency {
            return;
        }
        plan.frequency = frequency;
        let summary = backup_plan_summary(cx.global::<I18n>(), &plan);
        self.save_backup_plan(plan, summary, cx);
    }

    pub(crate) fn adjust_backup_keep_files(&mut self, delta: i64, cx: &mut Context<Self>) {
        let mut plan = self.state.backup_status().plan;
        plan.keep_files = (plan.keep_files as i64 + delta).clamp(1, 365) as usize;
        let summary = backup_plan_summary(cx.global::<I18n>(), &plan);
        self.save_backup_plan(plan, summary, cx);
    }

    pub(crate) fn toggle_backup_keep_days(&mut self, cx: &mut Context<Self>) {
        let mut plan = self.state.backup_status().plan;
        plan.keep_days = if plan.keep_days.is_some() {
            None
        } else {
            Some(30)
        };
        let summary = backup_plan_summary(cx.global::<I18n>(), &plan);
        self.save_backup_plan(plan, summary, cx);
    }

    pub(crate) fn adjust_backup_keep_days(&mut self, delta: i64, cx: &mut Context<Self>) {
        let mut plan = self.state.backup_status().plan;
        let Some(days) = plan.keep_days else {
            return;
        };
        plan.keep_days = Some((days as i64 + delta).clamp(1, 3_650) as u32);
        let summary = backup_plan_summary(cx.global::<I18n>(), &plan);
        self.save_backup_plan(plan, summary, cx);
    }

    /// 异步选择恢复候选并确认；不阻塞 UI 线程。
    pub(crate) fn pick_restore_backup(&mut self, cx: &mut Context<Self>) {
        if self.backup_running {
            self.settings_notice = Some(t(cx, "settings.notice.backup_busy").to_string());
            cx.notify();
            return;
        }
        let start_dir = backup::backups_dir(&self.data_dir());
        let title = t(cx, "settings.backup.pick_title").to_string();
        let filter = t(cx, "settings.backup.pick_filter").to_string();
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let Some(handle) = rfd::AsyncFileDialog::new()
                .set_title(title)
                .set_directory(start_dir)
                .add_filter(filter, &["db", "sqlite", "sqlite3"])
                .pick_file()
                .await
            else {
                return;
            };
            let candidate = handle.path().to_path_buf();
            // F-073：确认层走项目内建 ConfirmDialog（见 app.rs 的 restore_dialog），
            // 不再混用 rfd 原生消息框，Esc/焦点/危险按钮语义与其它确认一致。
            let _ = weak.update(cx, |app, cx| {
                app.restore_confirm = Some(candidate);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 后台校验候选、创建安全备份并暂存恢复；完成后提示重启。
    pub(crate) fn begin_restore(&mut self, candidate: PathBuf, cx: &mut Context<Self>) {
        if self.backup_running {
            self.settings_notice = Some(t(cx, "settings.notice.backup_busy").to_string());
            cx.notify();
            return;
        }
        self.backup_running = true;
        self.settings_notice = Some(
            t_args(
                cx,
                "settings.notice.restore_preparing",
                &[("path", &candidate.display().to_string())],
            )
            .to_string(),
        );
        let state = self.state.clone();
        let task = cx
            .background_executor()
            .spawn(async move { state.restore_backup(&candidate) });
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.backup_running = false;
                match result {
                    Ok(report) => {
                        let safety = report
                            .safety_backup
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_else(|| t(cx, "settings.backup.safety_none").to_string());
                        let mut summary = t_args(
                            cx,
                            "settings.backup.restore_prepared",
                            &[
                                ("path", &report.candidate.display().to_string()),
                                ("safety", &safety),
                            ],
                        )
                        .to_string();
                        for warning in &report.warnings {
                            summary.push_str(
                                t_args(cx, "settings.backup.note_suffix", &[("warning", warning)])
                                    .as_ref(),
                            );
                        }
                        app.last_backup = Some(summary);
                        app.settings_notice =
                            Some(t(cx, "settings.notice.restore_verified").to_string());
                        let toast = t(cx, "settings.notice.restore_verified_toast");
                        push_toast(&app.toaster, cx, toast, Severity::Warning);
                        app.refresh_pending_restore_hint(cx);
                    }
                    Err(error) => {
                        let message = t_args(
                            cx,
                            "settings.notice.restore_failed",
                            &[("error", &format!("{error:#}"))],
                        );
                        app.last_backup = Some(message.to_string());
                        app.settings_notice = Some(message.to_string());
                        push_toast(&app.toaster, cx, message, Severity::Danger);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 取消已暂存、等待重启的恢复请求；当前库不受影响，下次启动不再替换。
    pub(crate) fn cancel_pending_restore(&mut self, cx: &mut Context<Self>) {
        let data_dir = self.data_dir();
        match backup::discard_pending_restore(&data_dir) {
            Ok(true) => {
                let message = t(cx, "settings.notice.restore_cancelled");
                self.last_backup = Some(message.to_string());
                self.settings_notice = Some(message.to_string());
                push_toast(&self.toaster, cx, message, Severity::Success);
            }
            Ok(false) => {
                let message = t(cx, "settings.notice.restore_none");
                self.settings_notice = Some(message.to_string());
                push_toast(&self.toaster, cx, message, Severity::Warning);
            }
            Err(error) => {
                let message = t_args(
                    cx,
                    "settings.notice.restore_cancel_failed",
                    &[("error", &format!("{error:#}"))],
                );
                self.settings_notice = Some(message.to_string());
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        self.refresh_pending_restore_hint(cx);
        cx.notify();
    }

    pub(crate) fn copy_diagnostics(&mut self, cx: &mut Context<Self>) {
        self.refresh_diagnostics();
        let text = self
            .diagnostic_snapshot
            .as_ref()
            .map(DiagnosticSnapshot::to_text);
        match text {
            Some(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.settings_notice =
                    Some(t(cx, "settings.notice.diagnostics_copied").to_string());
            }
            None => {
                self.settings_notice =
                    Some(t(cx, "settings.notice.diagnostics_unavailable").to_string());
            }
        }
        cx.notify();
    }

    pub(crate) fn open_log_dir(&mut self, cx: &mut Context<Self>) {
        let log_path = diagnostics::default_log_path(&self.data_dir());
        if let Some(dir) = log_path.parent().map(Path::to_path_buf) {
            let _ = std::fs::create_dir_all(&dir);
            open_path(&dir);
        }
        cx.notify();
    }

    pub(crate) fn cleanup_cache(&mut self, cx: &mut Context<Self>) {
        if self.state.shared.lock().unwrap().scanning {
            let message = t(cx, "settings.notice.cache_scanning");
            push_toast(&self.toaster, cx, message, Severity::Warning);
            return;
        }
        match self.state.cleanup_orphan_thumbs() {
            Ok((files, bytes)) => {
                let message = t_args(
                    cx,
                    "settings.notice.cache_cleaned",
                    &[
                        ("files", &files.to_string()),
                        ("bytes", &format_bytes(bytes)),
                    ],
                );
                push_toast(&self.toaster, cx, message, Severity::Success);
                self.refresh_cache_stats(cx);
            }
            Err(error) => {
                let message = t_args(
                    cx,
                    "settings.notice.cache_cleanup_failed",
                    &[("error", &format!("{error:#}"))],
                );
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        cx.notify();
    }

    pub(crate) fn set_thumb_budget(&mut self, gb: u64, cx: &mut Context<Self>) {
        self.thumb_budget_gb = gb.clamp(1, 1000);
        self.persist_setting(
            "cache.thumb_budget_gb",
            self.thumb_budget_gb.to_string(),
            cx,
        );
        cx.notify();
    }

    pub(crate) fn run_cache_budget_cleanup(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.state.shared.lock().unwrap().scanning {
            if manual {
                let message = t(cx, "settings.notice.cache_scanning");
                push_toast(&self.toaster, cx, message, Severity::Warning);
            }
            return;
        }
        if self.cache_cleanup_running {
            return;
        }
        self.cache_cleanup_running = true;
        let budget = self.thumb_budget_gb.saturating_mul(1024 * 1024 * 1024);
        let (cache_dir, access, protected) = self
            .thumb_cache
            .update(cx, |cache, _| cache.cleanup_snapshot());
        let state = self.state.clone();
        let task = cx.background_executor().spawn(async move {
            let report = crate::thumb_cache::ThumbCache::cleanup_budget(
                &cache_dir, &access, &protected, budget,
            );
            let stats = (report.removed_files > 0)
                .then(|| state.cache_stats().ok())
                .flatten();
            (report, stats)
        });
        let weak = cx.entity().downgrade();
        let toaster = self.toaster.clone();
        cx.spawn(async move |_, cx| {
            let (report, stats) = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.cache_cleanup_running = false;
                app.thumb_cache
                    .update(cx, |cache, cx| cache.apply_cleanup(&report, cx));
                app.cache_last_cleanup = Some(
                    t_args(
                        cx,
                        "settings.cache.last_cleanup",
                        &[
                            ("files", &report.removed_files.to_string()),
                            ("bytes", &format_bytes(report.removed_bytes)),
                            ("after", &format_bytes(report.after_bytes)),
                            ("budget", &format_bytes(report.budget_bytes)),
                        ],
                    )
                    .to_string(),
                );
                if let Some(stats) = stats {
                    app.cache_stats = Some(stats);
                }
                if manual {
                    let message = if report.removed_files == 0 {
                        t_args(
                            cx,
                            "settings.notice.cache_within_budget",
                            &[
                                ("after", &format_bytes(report.after_bytes)),
                                ("budget", &format_bytes(report.budget_bytes)),
                            ],
                        )
                    } else {
                        t_args(
                            cx,
                            "settings.notice.cache_evicted",
                            &[
                                ("files", &report.removed_files.to_string()),
                                ("bytes", &format_bytes(report.removed_bytes)),
                            ],
                        )
                    };
                    push_toast(&toaster, cx, message, Severity::Success);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn render_remote_sources_section(
        &self,
        this: &Entity<Self>,
        cx: &App,
        colors: UiColors,
    ) -> AnyElement {
        let this_refresh = this.clone();
        let this_immich = this.clone();
        let this_webdav = this.clone();
        let mut rows = div().flex().flex_col().gap(px(6.));
        if self.remote_sources.infos.is_empty() {
            rows = rows.child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "settings.remote.empty")),
            );
        } else {
            for info in &self.remote_sources.infos {
                let Some(id) = info.id else {
                    continue;
                };
                let kind = info.kind;
                let name = info.name.clone();
                let locator = info.locator.clone();
                let last_sync = remote_last_sync_text(cx.global::<I18n>(), info.last_sync_at);
                let read_only = info.read_only || kind.is_read_only();
                let (credentials_text, credentials_color) =
                    match self.remote_sources.credentials.get(&id) {
                        Some(Ok(true)) => (t(cx, "settings.remote.cred_saved"), colors.success),
                        Some(Ok(false)) => (t(cx, "settings.remote.cred_unsaved"), colors.warning),
                        Some(Err(error)) => (
                            t_args(
                                cx,
                                "settings.remote.cred_unknown_error",
                                &[("error", error)],
                            ),
                            colors.danger,
                        ),
                        None => (t(cx, "settings.remote.cred_unknown"), colors.subtle),
                    };
                let has_key = matches!(self.remote_sources.credentials.get(&id), Some(Ok(true)));
                let busy = self.remote_sources.busy.get(&id).cloned();
                let busy_now = busy.is_some();
                let test_running =
                    matches!(busy.as_ref(), Some(state) if state.task == RemoteTask::Test);
                let sync_running =
                    matches!(busy.as_ref(), Some(state) if state.task == RemoteTask::Sync);
                let (status_text, status_color) = if let Some(state) = busy {
                    (SharedString::from(state.label), colors.accent)
                } else if let Some(feedback) = self.remote_sources.feedback.get(&id) {
                    (
                        SharedString::from(feedback.message.clone()),
                        remote_severity_color(feedback.severity, colors),
                    )
                } else {
                    (t(cx, "settings.remote.idle"), colors.subtle)
                };
                let this_test = this.clone();
                let this_sync = this.clone();
                let this_key = this.clone();
                let this_clear_key = this.clone();
                let this_remove = this.clone();
                rows = rows.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(6.))
                        .bg(colors.sunken)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .child(
                                    div()
                                        .flex_none()
                                        .px(px(5.))
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .bg(colors.selection)
                                        .text_xs()
                                        .text_color(colors.accent)
                                        .child(remote_kind_label(kind)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .truncate()
                                        .text_xs()
                                        .text_color(colors.fg)
                                        .child(name),
                                )
                                .children(read_only.then(|| {
                                    div()
                                        .flex_none()
                                        .px(px(5.))
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .bg(colors.surface)
                                        .text_xs()
                                        .text_color(colors.subtle)
                                        .child(t(cx, "settings.remote.read_only"))
                                })),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(colors.subtle)
                                .child(locator),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.))
                                .child(div().text_xs().text_color(colors.subtle).child(t_args(
                                    cx,
                                    "settings.remote.last_sync",
                                    &[("time", &last_sync)],
                                )))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(credentials_color)
                                        .child(credentials_text),
                                ),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(status_color)
                                .child(status_text),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    Button::new(
                                        SharedString::from(format!("remote-test-{id}")),
                                        t(cx, "settings.remote.test"),
                                    )
                                    .size(ControlSize::Sm)
                                    .loading(test_running)
                                    .disabled(sync_running)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_test.update(cx, |app, cx| {
                                                app.test_remote_source(id, cx)
                                            });
                                        },
                                    ),
                                )
                                .child(
                                    Button::new(
                                        SharedString::from(format!("remote-sync-{id}")),
                                        t(cx, "settings.remote.sync"),
                                    )
                                    .size(ControlSize::Sm)
                                    .loading(sync_running)
                                    .disabled(test_running)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_sync.update(cx, |app, cx| {
                                                app.sync_remote_source(id, cx)
                                            });
                                        },
                                    ),
                                )
                                .child(
                                    Button::new(
                                        SharedString::from(format!("remote-key-{id}")),
                                        t(cx, "settings.remote.set_credentials"),
                                    )
                                    .size(ControlSize::Sm)
                                    .disabled(busy_now)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_key.update(cx, |app, cx| {
                                                app.open_remote_api_key(id, cx)
                                            });
                                        },
                                    ),
                                )
                                .children(has_key.then(|| {
                                    let this_clear_key = this_clear_key.clone();
                                    Button::new(
                                        SharedString::from(format!("remote-clear-key-{id}")),
                                        t(cx, "settings.remote.clear_credentials"),
                                    )
                                    .size(ControlSize::Sm)
                                    .disabled(busy_now)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_clear_key.update(cx, |app, cx| {
                                                app.clear_remote_api_key(id, cx)
                                            });
                                        },
                                    )
                                }))
                                .child(
                                    Button::new(
                                        SharedString::from(format!("remote-remove-{id}")),
                                        t(cx, "settings.common.remove"),
                                    )
                                    .size(ControlSize::Sm)
                                    .disabled(busy_now)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_remove.update(cx, |app, cx| {
                                                app.open_remote_remove_confirm(id, cx)
                                            });
                                        },
                                    ),
                                ),
                        ),
                );
            }
        }
        card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t(cx, "settings.section.remote")),
                    )
                    .child(
                        Button::new("refresh-remote-sources", t(cx, "settings.common.refresh"))
                            .size(ControlSize::Sm)
                            .on_click(move |_, _, cx| {
                                let _ = this_refresh.update(cx, |app, cx| {
                                    app.refresh_remote_sources(cx);
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.remote.desc")),
            )
            .child(rows)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(
                        Button::new("add-immich-source", t(cx, "settings.remote.add_immich"))
                            .primary()
                            .on_click(move |_, _, cx| {
                                let _ = this_immich.update(cx, |app, cx| {
                                    app.open_remote_add(RemoteAddKind::Immich, cx)
                                });
                            }),
                    )
                    .child(
                        Button::new("add-webdav-source", t(cx, "settings.remote.add_webdav"))
                            .on_click(move |_, _, cx| {
                                let _ = this_webdav.update(cx, |app, cx| {
                                    app.open_remote_add(RemoteAddKind::WebDav, cx)
                                });
                            }),
                    ),
            )
            .into_any_element()
    }

    /// 读取来源列表并刷新每个远端来源的凭据保存状态（系统凭据库）。
    pub(crate) fn refresh_remote_sources(&mut self, cx: &mut Context<Self>) {
        self.reload_remote_source_infos();
        let ids = self
            .remote_sources
            .infos
            .iter()
            .filter_map(|info| info.id)
            .collect::<Vec<_>>();
        let mut credentials = HashMap::new();
        let mut errors = Vec::new();
        for id in ids {
            match self.state.has_source_api_key(id) {
                Ok(has) => {
                    credentials.insert(id, Ok(has));
                }
                Err(error) => {
                    let message = t_args(
                        cx,
                        "settings.notice.remote_credentials_failed",
                        &[("error", &format!("{error:#}"))],
                    )
                    .to_string();
                    credentials.insert(id, Err(message.clone()));
                    errors.push((id, message));
                }
            }
        }
        self.remote_sources.credentials = credentials;
        for (id, message) in errors {
            self.remote_sources.feedback.insert(
                id,
                RemoteSourceFeedback {
                    message,
                    severity: Severity::Warning,
                },
            );
        }
        self.remote_sources.loaded = true;
    }

    /// 只重读来源快照，不访问凭据库；测试/同步完成后调用。
    fn reload_remote_source_infos(&mut self) {
        let infos = self
            .state
            .source_infos()
            .into_iter()
            .filter(|info| info.is_remote() && info.id.is_some())
            .collect::<Vec<_>>();
        let ids = infos
            .iter()
            .filter_map(|info| info.id)
            .collect::<HashSet<_>>();
        self.remote_sources.infos = infos;
        self.remote_sources.busy.retain(|id, _| ids.contains(id));
        self.remote_sources
            .feedback
            .retain(|id, _| ids.contains(id));
        self.remote_sources
            .credentials
            .retain(|id, _| ids.contains(id));
    }

    fn remote_info(&self, id: i64) -> Option<SourceInfo> {
        self.remote_sources
            .infos
            .iter()
            .find(|info| info.id == Some(id))
            .cloned()
    }

    pub(crate) fn open_remote_add(&mut self, kind: RemoteAddKind, cx: &mut Context<Self>) {
        self.remote_sources.add_kind = Some(kind);
        self.remote_sources.add_epoch = self.remote_sources.add_epoch.wrapping_add(1);
        self.remote_sources.add_error = None;
        cx.notify();
    }

    /// 添加弹窗提交；返回 true 时调用方关闭弹窗。参数与错误文本都不含凭据。
    pub(crate) fn submit_remote_add(
        &mut self,
        kind: RemoteAddKind,
        name: &str,
        base_url: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let url = match validate_remote_url(base_url) {
            Ok(url) => url,
            Err(message) => {
                self.remote_sources.add_error = Some(message);
                cx.notify();
                return false;
            }
        };
        let result = match kind {
            RemoteAddKind::Immich => self.state.add_immich_source(name, &url),
            RemoteAddKind::WebDav => self.state.add_webdav_source(name, &url),
        };
        match result {
            Ok(info) => {
                self.remote_sources.add_kind = None;
                self.remote_sources.add_error = None;
                let message = t_args(
                    cx,
                    "settings.notice.remote_added",
                    &[("kind", kind.label()), ("name", &info.name)],
                )
                .to_string();
                self.settings_notice = Some(
                    t_args(
                        cx,
                        "settings.notice.remote_added_hint",
                        &[("message", &message)],
                    )
                    .to_string(),
                );
                push_toast(&self.toaster, cx, message, Severity::Success);
                self.refresh_remote_sources(cx);
                cx.notify();
                true
            }
            Err(error) => {
                self.remote_sources.add_error = Some(
                    t_args(
                        cx,
                        "settings.notice.remote_add_failed",
                        &[("error", &format!("{error:#}"))],
                    )
                    .to_string(),
                );
                cx.notify();
                false
            }
        }
    }

    pub(crate) fn open_remote_api_key(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.remote_info(id).is_none() {
            return;
        }
        self.remote_sources.api_key_target = Some(id);
        self.remote_sources.api_key_epoch = self.remote_sources.api_key_epoch.wrapping_add(1);
        cx.notify();
    }

    /// 保存新的 API key / WebDAV 凭据；空串表示不修改，密钥不进入状态或日志。
    pub(crate) fn save_remote_api_key(&mut self, id: i64, api_key: &str, cx: &mut Context<Self>) {
        let key = api_key.trim();
        if key.is_empty() {
            self.settings_notice = Some(t(cx, "settings.notice.remote_key_empty").to_string());
            cx.notify();
            return;
        }
        let fallback_name = t_args(
            cx,
            "app.remote_remove.fallback_name",
            &[("id", &id.to_string())],
        )
        .to_string();
        let name = self
            .remote_info(id)
            .map(|info| info.name)
            .unwrap_or(fallback_name);
        match self.state.set_source_api_key(id, key) {
            Ok(()) => {
                let message =
                    t_args(cx, "settings.notice.remote_key_saved", &[("name", &name)]).to_string();
                self.settings_notice = Some(message.clone());
                push_toast(&self.toaster, cx, message, Severity::Success);
            }
            Err(error) => {
                let message = t_args(
                    cx,
                    "settings.notice.remote_key_save_failed",
                    &[("error", &format!("{error:#}"))],
                )
                .to_string();
                self.settings_notice = Some(message.clone());
                self.remote_sources.feedback.insert(
                    id,
                    RemoteSourceFeedback {
                        message,
                        severity: Severity::Danger,
                    },
                );
                let toast = t(cx, "settings.notice.remote_key_save_failed_toast").to_string();
                push_toast(&self.toaster, cx, toast, Severity::Danger);
            }
        }
        self.refresh_remote_sources(cx);
        cx.notify();
    }

    pub(crate) fn clear_remote_api_key(&mut self, id: i64, cx: &mut Context<Self>) {
        match self.state.clear_source_api_key(id) {
            Ok(()) => {
                let message = t(cx, "settings.notice.remote_key_cleared").to_string();
                self.settings_notice = Some(message.clone());
                push_toast(&self.toaster, cx, message, Severity::Success);
            }
            Err(error) => {
                let message = t_args(
                    cx,
                    "settings.notice.remote_key_clear_failed",
                    &[("error", &format!("{error:#}"))],
                )
                .to_string();
                self.settings_notice = Some(message.clone());
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        self.refresh_remote_sources(cx);
        cx.notify();
    }

    pub(crate) fn open_remote_remove_confirm(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.remote_sources.busy.contains_key(&id) {
            self.settings_notice = Some(t(cx, "settings.notice.remote_busy").to_string());
            cx.notify();
            return;
        }
        self.remote_sources.remove_confirm = Some(id);
        cx.notify();
    }

    pub(crate) fn remove_remote_source(&mut self, id: i64, cx: &mut Context<Self>) {
        self.remote_sources.remove_confirm = None;
        if self.remote_sources.busy.contains_key(&id) {
            self.settings_notice = Some(t(cx, "settings.notice.remote_busy").to_string());
            cx.notify();
            return;
        }
        let fallback_name = t_args(
            cx,
            "app.remote_remove.fallback_name",
            &[("id", &id.to_string())],
        )
        .to_string();
        let name = self
            .remote_info(id)
            .map(|info| info.name)
            .unwrap_or(fallback_name);
        match self.state.remove_remote_source(id) {
            Ok(()) => {
                self.remote_sources.busy.remove(&id);
                self.remote_sources.feedback.remove(&id);
                self.remote_sources.credentials.remove(&id);
                self.settings_notice = Some(
                    t_args(cx, "settings.notice.remote_removed", &[("name", &name)]).to_string(),
                );
                let toast = t_args(
                    cx,
                    "settings.notice.remote_removed_toast",
                    &[("name", &name)],
                )
                .to_string();
                push_toast(&self.toaster, cx, toast, Severity::Success);
                self.refresh_remote_sources(cx);
                self.clear_multi_selection();
                self.auto_select_pending = true;
            }
            Err(error) => {
                let message = t_args(
                    cx,
                    "settings.notice.remote_remove_failed",
                    &[("error", &format!("{error:#}"))],
                )
                .to_string();
                self.settings_notice = Some(message.clone());
                self.remote_sources.feedback.insert(
                    id,
                    RemoteSourceFeedback {
                        message: message.clone(),
                        severity: Severity::Danger,
                    },
                );
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        cx.notify();
    }

    /// 测试连接：阻塞 API 放在 background_executor，完成后回填状态。
    pub(crate) fn test_remote_source(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.remote_sources.busy.contains_key(&id) {
            return;
        }
        let Some(info) = self.remote_info(id) else {
            return;
        };
        let has_key = matches!(self.remote_sources.credentials.get(&id), Some(Ok(true)));
        if has_key {
            self.remote_sources.feedback.remove(&id);
        } else {
            self.remote_sources.feedback.insert(
                id,
                RemoteSourceFeedback {
                    message: t(cx, "settings.notice.remote_test_no_key").to_string(),
                    severity: Severity::Warning,
                },
            );
        }
        self.remote_sources.busy.insert(
            id,
            RemoteBusy {
                task: RemoteTask::Test,
                label: t(cx, "settings.remote.testing").to_string(),
            },
        );
        self.settings_notice = Some(
            t_args(
                cx,
                "settings.notice.remote_testing",
                &[("name", &info.name)],
            )
            .to_string(),
        );
        cx.notify();
        let state = self.state.clone();
        let task = cx
            .background_executor()
            .spawn(async move { state.test_source_connection(id) });
        let weak = cx.entity().downgrade();
        let name = info.name.clone();
        let kind_label = remote_kind_label(info.kind);
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.remote_sources.busy.remove(&id);
                match result {
                    Ok(status) => {
                        let assets = status.asset_count.to_string();
                        let message = t_args(
                            cx,
                            "settings.remote.test_ok",
                            &[("kind", kind_label), ("n", &assets)],
                        )
                        .to_string();
                        app.remote_sources.feedback.insert(
                            id,
                            RemoteSourceFeedback {
                                message: message.clone(),
                                severity: Severity::Success,
                            },
                        );
                        app.settings_notice = Some(
                            t_args(
                                cx,
                                "settings.notice.remote_feedback",
                                &[("name", &name), ("message", &message)],
                            )
                            .to_string(),
                        );
                    }
                    Err(error) => {
                        let message = t_args(
                            cx,
                            "settings.remote.test_failed",
                            &[("error", &error.to_string())],
                        )
                        .to_string();
                        app.remote_sources.feedback.insert(
                            id,
                            RemoteSourceFeedback {
                                message: message.clone(),
                                severity: Severity::Danger,
                            },
                        );
                        app.settings_notice = Some(
                            t_args(
                                cx,
                                "settings.notice.remote_feedback",
                                &[("name", &name), ("message", &message)],
                            )
                            .to_string(),
                        );
                        let toast = t_args(
                            cx,
                            "settings.notice.remote_test_failed_toast",
                            &[("name", &name)],
                        )
                        .to_string();
                        push_toast(&app.toaster, cx, toast, Severity::Danger);
                    }
                }
                app.reload_remote_source_infos();
                cx.notify();
            });
        })
        .detach();
    }

    /// 立即同步：sync_source_blocking 只在后台线程执行，完成后刷新列表。
    pub(crate) fn sync_remote_source(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.remote_sources.busy.contains_key(&id) {
            return;
        }
        let Some(info) = self.remote_info(id) else {
            return;
        };
        let has_key = matches!(self.remote_sources.credentials.get(&id), Some(Ok(true)));
        if !has_key {
            self.remote_sources.feedback.insert(
                id,
                RemoteSourceFeedback {
                    message: t(cx, "settings.notice.remote_sync_no_key").to_string(),
                    severity: Severity::Warning,
                },
            );
        }
        self.remote_sources.busy.insert(
            id,
            RemoteBusy {
                task: RemoteTask::Sync,
                label: t(cx, "settings.remote.syncing").to_string(),
            },
        );
        self.settings_notice = Some(
            t_args(
                cx,
                "settings.notice.remote_syncing",
                &[("name", &info.name)],
            )
            .to_string(),
        );
        cx.notify();
        let state = self.state.clone();
        let task = cx
            .background_executor()
            .spawn(async move { state.sync_source_blocking(id) });
        let weak = cx.entity().downgrade();
        let name = info.name.clone();
        cx.spawn(async move |_, cx| {
            let result = task.await;
            let _ = weak.update(cx, |app, cx| {
                app.remote_sources.busy.remove(&id);
                match result {
                    Ok(report) => {
                        let imported = report.imported.to_string();
                        let updated = report.updated.to_string();
                        let skipped = report.skipped.to_string();
                        let thumbnails = report.thumbnails_downloaded.to_string();
                        let message = t_args(
                            cx,
                            "settings.remote.sync_ok",
                            &[
                                ("imported", &imported),
                                ("updated", &updated),
                                ("skipped", &skipped),
                                ("thumbnails", &thumbnails),
                            ],
                        )
                        .to_string();
                        app.remote_sources.feedback.insert(
                            id,
                            RemoteSourceFeedback {
                                message: message.clone(),
                                severity: Severity::Success,
                            },
                        );
                        app.settings_notice = Some(
                            t_args(
                                cx,
                                "settings.notice.remote_feedback",
                                &[("name", &name), ("message", &message)],
                            )
                            .to_string(),
                        );
                    }
                    Err(error) => {
                        let message = t_args(
                            cx,
                            "settings.remote.sync_failed",
                            &[("error", &error.to_string())],
                        )
                        .to_string();
                        app.remote_sources.feedback.insert(
                            id,
                            RemoteSourceFeedback {
                                message: message.clone(),
                                severity: Severity::Danger,
                            },
                        );
                        app.settings_notice = Some(
                            t_args(
                                cx,
                                "settings.notice.remote_feedback",
                                &[("name", &name), ("message", &message)],
                            )
                            .to_string(),
                        );
                        let toast = t_args(
                            cx,
                            "settings.notice.remote_sync_failed_toast",
                            &[("name", &name)],
                        )
                        .to_string();
                        push_toast(&app.toaster, cx, toast, Severity::Danger);
                    }
                }
                app.reload_remote_source_infos();
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
