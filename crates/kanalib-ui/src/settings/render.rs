use crate::app::{KanalibApp, push_toast};
use crate::localization::{t, t_args};
use crate::sidebar::source_label;
use crate::status_bar::{format_scan_summary, scan_phase_label, scan_progress_counts};
use ely_gpui_component::i18n::I18n;

use super::*;

impl KanalibApp {
    pub(crate) fn render_settings(
        &self,
        this: &Entity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
        roots: &[PathBuf],
        source_aliases: &HashMap<PathBuf, String>,
        protected_paths: &[PathBuf],
        similar_threshold: u8,
        queue_pending: usize,
        queue_running: usize,
        queue_error: usize,
        status: &kanalib_core::model::StatusMessage,
        error: Option<&str>,
        cache_hits: u64,
        cache_misses: u64,
        width: Pixels,
        colors: UiColors,
    ) -> AnyElement {
        let page_padding = px(SPACE_6);
        let tag_override_name =
            window.use_keyed_state("kanalib-tag-override-name", cx, |window, cx| {
                TextInput::new(window, cx).placeholder_key("settings.tag.override_name_placeholder")
            });
        let tag_override_value =
            window.use_keyed_state("kanalib-tag-override-value", cx, |window, cx| {
                TextInput::new(window, cx).placeholder("0.00–1.00")
            });
        let protected_entry_input =
            window.use_keyed_state("kanalib-protected-entry", cx, |window, cx| {
                TextInput::new(window, cx).placeholder_key("settings.protected.entry_placeholder")
            });
        let this_back = this.clone();
        let this_locale = this.clone();
        let this_refresh_cache = this.clone();
        let this_cleanup_cache = this.clone();
        let this_budget_less = this.clone();
        let this_budget_more = this.clone();
        let this_budget_cleanup = this.clone();
        let this_backup = this.clone();
        let this_open_backups = this.clone();
        let this_restore = this.clone();
        let this_backup_toggle = this.clone();
        let this_backup_daily = this.clone();
        let this_backup_weekly = this.clone();
        let this_backup_keep_less = this.clone();
        let this_backup_keep_more = this.clone();
        let this_backup_days_toggle = this.clone();
        let this_backup_days_less = this.clone();
        let this_backup_days_more = this.clone();
        let this_backup_cancel = this.clone();
        let this_copy_diagnostics = this.clone();
        let this_open_logs = this.clone();
        let cache_stats = self.cache_stats.clone();
        let thumb_budget_gb = self.thumb_budget_gb;
        let cache_last_cleanup = self.cache_last_cleanup.clone();
        let cache_hit_rate = if cache_hits + cache_misses == 0 {
            0.0
        } else {
            cache_hits as f64 * 100.0 / (cache_hits + cache_misses) as f64
        };
        let db_path = self.state.db_path();
        let cache_dir = self.state.cache_dir();
        let db_bytes = std::fs::metadata(&db_path)
            .map(|meta| meta.len())
            .unwrap_or(0);
        let cache_summary = cache_stats
            .as_ref()
            .map(|stats| {
                t_args(
                    cx,
                    "settings.cache.summary",
                    &[
                        ("files", &stats.files.to_string()),
                        ("bytes", &format_bytes(stats.bytes)),
                        ("orphans", &stats.orphan_files.to_string()),
                        ("orphan_bytes", &format_bytes(stats.orphan_bytes)),
                    ],
                )
                .to_string()
            })
            .unwrap_or_else(|| t(cx, "settings.cache.not_measured").to_string());
        let orphan_count = cache_stats.as_ref().map_or(0, |stats| stats.orphan_files);
        let data_dir = db_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| db_path.clone());
        let data_dir_for_open = data_dir.clone();
        let backup_status = self.state.backup_status();
        let backup_plan = backup_status.plan.clone();
        let backup_next_text = backup_next_due_text(cx.global::<I18n>(), &backup_status);
        let backup_pending = backup_status.pending_restore.clone();
        let backup_has_pending = backup_pending.is_some();
        let backup_skipped = backup_status
            .skipped_reason
            .as_ref()
            .map(|reason| t_args(cx, "settings.backup.skipped", &[("reason", reason)]).to_string());
        let backup_error = backup_status.last_error.clone();
        let backup_last_text = if self.last_backup.is_none() {
            backup_status.last_path.as_ref().map(|path| {
                t_args(
                    cx,
                    "settings.backup.last_path",
                    &[("path", &path.display().to_string())],
                )
                .to_string()
            })
        } else {
            None
        };
        let notice = self
            .settings_notice
            .clone()
            .or_else(|| Some(crate::localization::core_status(cx, status).to_string()));
        let banner = error
            .map(|message| {
                (
                    message.to_string(),
                    colors.danger,
                    self.error_retry_action(message).is_some(),
                )
            })
            .or_else(|| notice.map(|message| (message, colors.muted, false)))
            .map(|(message, color, retry)| {
                let this_retry = this.clone();
                div()
                    .px(page_padding)
                    .py(px(8.))
                    .border_b_1()
                    .border_color(colors.border)
                    .bg(colors.sunken)
                    .text_xs()
                    .text_color(color)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w(px(0.)).child(message))
                    .children(retry.then(|| {
                        Button::new(
                            "settings-error-retry",
                            crate::localization::t(cx, "status.retry"),
                        )
                        .size(ControlSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .on_click(move |_, _, cx| {
                            let _ = this_retry.update(cx, |app, cx| app.retry_ui_error(cx));
                        })
                    }))
                    .into_any_element()
            });

        let protected_rows = if protected_paths.is_empty() {
            div()
                .text_xs()
                .text_color(colors.subtle)
                .child(t(cx, "settings.protected.empty"))
                .into_any_element()
        } else {
            let mut list = div().flex().flex_col().gap(px(6.));
            for (index, path) in protected_paths.iter().enumerate() {
                let path = path.clone();
                let label = path.display().to_string();
                let is_glob = kanalib_core::dedup::is_glob_pattern(&label);
                let this_remove = this.clone();
                let this_preview = this.clone();
                let preview_path = path.clone();
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(6.))
                        .bg(colors.sunken)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .min_w(px(0.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(colors.fg)
                                        .child(label),
                                )
                                .children(is_glob.then(|| {
                                    div()
                                        .px(px(4.))
                                        .rounded(px(3.))
                                        .bg(colors.surface)
                                        .text_xs()
                                        .text_color(colors.accent)
                                        .child("glob")
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    Button::new(
                                        SharedString::from(format!("preview-protected-{index}")),
                                        t(cx, "settings.common.preview_hits"),
                                    )
                                    .size(ControlSize::Sm)
                                    .icon(IconName::Eye)
                                    .on_click(
                                        move |_, _, cx| {
                                            let path = preview_path.clone();
                                            let _ = this_preview.update(cx, |app, cx| {
                                                match app.state.preview_protected_path(&path) {
                                                    Ok(preview) => {
                                                        app.settings_notice = Some(
                                                            t_args(
                                                                cx,
                                                                "settings.notice.protected_preview",
                                                                &[
                                                                    (
                                                                        "name",
                                                                        &path.display().to_string(),
                                                                    ),
                                                                    (
                                                                        "matched",
                                                                        &preview.matched.to_string(),
                                                                    ),
                                                                    (
                                                                        "total",
                                                                        &preview.total.to_string(),
                                                                    ),
                                                                ],
                                                            )
                                                            .to_string(),
                                                        );
                                                    }
                                                    Err(error) => {
                                                        app.settings_notice = Some(
                                                            t_args(
                                                                cx,
                                                                "settings.notice.protected_preview_failed",
                                                                &[(
                                                                    "error",
                                                                    &format!("{error:#}"),
                                                                )],
                                                            )
                                                            .to_string(),
                                                        );
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        },
                                    ),
                                )
                                .child(
                                    Button::new(
                                        SharedString::from(format!("remove-protected-{index}")),
                                        t(cx, "settings.common.remove"),
                                    )
                                    .size(ControlSize::Sm)
                                    .on_click(
                                        move |_, _, cx| {
                                            let path = path.clone();
                                            let _ = this_remove.update(cx, |app, cx| {
                                                match app.state.remove_protected_path(&path) {
                                                    Ok(()) => {
                                                        app.settings_notice = Some(
                                                            t_args(
                                                                cx,
                                                                "settings.notice.protected_removed",
                                                                &[(
                                                                    "path",
                                                                    &path.display().to_string(),
                                                                )],
                                                            )
                                                            .to_string(),
                                                        );
                                                    }
                                                    Err(error) => {
                                                        app.settings_notice = Some(
                                                            t_args(
                                                                cx,
                                                                "settings.notice.protected_remove_failed",
                                                                &[(
                                                                    "error",
                                                                    &format!("{error:#}"),
                                                                )],
                                                            )
                                                            .to_string(),
                                                        );
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        },
                                    ),
                                ),
                        ),
                );
            }
            list.into_any_element()
        };

        let this_add_entry = this.clone();
        let this_preview_entry = this.clone();
        let this_add_folder = this.clone();
        let entry_for_add = protected_entry_input.clone();
        let entry_for_preview = protected_entry_input.clone();
        let entry_for_clear = protected_entry_input.clone();
        let protected_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.protected")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.protected.desc")),
            )
            .child(protected_rows)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .w(px(320.))
                            .child(Input::new(&protected_entry_input).clearable()),
                    )
                    .child(
                        Button::new(
                            "preview-protected-entry",
                            t(cx, "settings.common.preview_hits"),
                        )
                        .size(ControlSize::Sm)
                        .icon(IconName::Eye)
                        .on_click(move |_, _, cx| {
                            let text = entry_for_preview.read(cx).text().to_string();
                            let _ = this_preview_entry.update(cx, |app, cx| {
                                match app.state.preview_protected_entry(&text) {
                                    Ok(preview) => {
                                        app.settings_notice = Some(
                                            t_args(
                                                cx,
                                                "settings.notice.protected_preview",
                                                &[
                                                    ("name", text.trim()),
                                                    ("matched", &preview.matched.to_string()),
                                                    ("total", &preview.total.to_string()),
                                                ],
                                            )
                                            .to_string(),
                                        );
                                    }
                                    Err(error) => {
                                        app.settings_notice = Some(
                                            t_args(
                                                cx,
                                                "settings.notice.protected_preview_failed",
                                                &[("error", &format!("{error:#}"))],
                                            )
                                            .to_string(),
                                        );
                                    }
                                }
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        Button::new("add-protected-entry", t(cx, "settings.protected.add_entry"))
                            .primary()
                            .size(ControlSize::Sm)
                            .on_click(move |_, _, cx| {
                                let text = entry_for_add.read(cx).text().to_string();
                                let _ = this_add_entry.update(cx, |app, cx| {
                                    match app.state.add_protected_entry(&text) {
                                        Ok(preview) => {
                                            app.settings_notice = Some(
                                                t_args(
                                                    cx,
                                                    "settings.notice.protected_added",
                                                    &[
                                                        ("name", text.trim()),
                                                        ("matched", &preview.matched.to_string()),
                                                        ("total", &preview.total.to_string()),
                                                    ],
                                                )
                                                .to_string(),
                                            );
                                        }
                                        Err(error) => {
                                            app.settings_notice = Some(
                                                t_args(
                                                    cx,
                                                    "settings.notice.add_failed",
                                                    &[("error", &format!("{error:#}"))],
                                                )
                                                .to_string(),
                                            );
                                        }
                                    }
                                    cx.notify();
                                });
                                entry_for_clear.update(cx, |input, cx| input.set_text("", cx));
                            }),
                    )
                    .child(
                        Button::new("add-protected", t(cx, "settings.protected.add_folder"))
                            .size(ControlSize::Sm)
                            .on_click(move |_, _, cx| {
                                let weak = this_add_folder.downgrade();
                                cx.spawn(async move |cx| {
                                    let Some(handle) =
                                        rfd::AsyncFileDialog::new().pick_folder().await
                                    else {
                                        return;
                                    };
                                    let folder = handle.path().to_path_buf();
                                    let _ = weak.update(cx, |app, cx| {
                                        match app.state.add_protected_path(folder) {
                                            Ok(()) => {
                                                app.settings_notice = Some(
                                                    t(cx, "settings.notice.protected_folder_added")
                                                        .to_string(),
                                                );
                                            }
                                            Err(error) => {
                                                app.settings_notice = Some(
                                                    t_args(
                                                        cx,
                                                        "settings.notice.add_failed",
                                                        &[("error", &format!("{error:#}"))],
                                                    )
                                                    .to_string(),
                                                );
                                            }
                                        }
                                        cx.notify();
                                    });
                                })
                                .detach();
                            }),
                    ),
            );

        // F-045：0–32 滑杆（保留 6/10/14 快捷档）+ 临时值/默认值 + 后台预估。
        let threshold_editor = self.render_threshold_editor(
            cx,
            this,
            similar_threshold,
            self.settings_threshold_draft,
            true,
            colors,
        );
        let similar_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.similar")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.similar.desc")),
            )
            .child(threshold_editor);

        let path_row = |label: SharedString, value: PathBuf, colors: UiColors| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .bg(colors.sunken)
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(colors.subtle)
                        .child(label),
                )
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(colors.fg)
                        .child(value.display().to_string()),
                )
        };
        let info_row = |label: SharedString, value: String, color: Hsla| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .bg(colors.sunken)
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(colors.subtle)
                        .child(label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_xs()
                        .text_color(color)
                        .child(value),
                )
        };
        let this_add_source = this.clone();
        let mut source_rows = div().flex().flex_col().gap(px(6.));
        if roots.is_empty() {
            source_rows = source_rows.child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "settings.sources.empty")),
            );
        } else {
            for root in roots {
                let root_for_remove = root.clone();
                let root_for_rename = root.clone();
                let root_for_rescan = root.clone();
                let this_remove = this.clone();
                let this_rename = this.clone();
                let this_rescan = this.clone();
                let status = self
                    .source_statuses
                    .iter()
                    .find(|status| &status.root == root)
                    .cloned()
                    .unwrap_or_else(|| SourceScanStatus {
                        root: root.clone(),
                        online: root.is_dir(),
                        ..SourceScanStatus::default()
                    });
                let last_scan_text = status
                    .last_scan
                    .map(relative_time)
                    .unwrap_or_else(|| t(cx, "settings.common.never").to_string());
                let scan_counts_text = t_args(
                    cx,
                    "settings.sources.last_counts",
                    &[
                        ("imported", &status.counts.imported.to_string()),
                        ("updated", &status.counts.updated.to_string()),
                        ("removed", &status.counts.removed.to_string()),
                        ("failed", &status.counts.failed.to_string()),
                    ],
                )
                .to_string();
                let filter_summary =
                    scan_filter_summary(cx.global::<I18n>(), &self.state.scan_filter(root));
                let asset_count = status.asset_count;
                let online = status.online;
                let error = status.error.clone();
                source_rows = source_rows.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(6.))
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
                                        .flex()
                                        .items_center()
                                        .gap(px(5.))
                                        .children((!online).then(|| {
                                            div()
                                                .flex_none()
                                                .flex()
                                                .items_center()
                                                .gap(px(3.))
                                                .child(
                                                    div()
                                                        .size(px(6.))
                                                        .rounded_full()
                                                        .bg(colors.danger),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(colors.danger)
                                                        .child(t(cx, "settings.sources.offline")),
                                                )
                                        }))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .truncate()
                                                .text_xs()
                                                .text_color(colors.fg)
                                                .child(source_label(root, source_aliases)),
                                        ),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(colors.subtle)
                                        .child(root.display().to_string()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if online {
                                                    colors.subtle
                                                } else {
                                                    colors.danger
                                                })
                                                .child(t_args(
                                                    cx,
                                                    "settings.sources.last_scan",
                                                    &[("time", &last_scan_text)],
                                                )),
                                        )
                                        .child(div().text_xs().text_color(colors.subtle).child(
                                            t_args(
                                                cx,
                                                "settings.sources.asset_count",
                                                &[("n", &asset_count.to_string())],
                                            ),
                                        ))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(colors.subtle)
                                                .child(scan_counts_text),
                                        ),
                                )
                                .children(error.map(|error| {
                                    let error_text = crate::localization::core_status(cx, &error);
                                    div().truncate().text_xs().text_color(colors.danger).child(
                                        t_args(
                                            cx,
                                            "settings.sources.error",
                                            &[("error", error_text.as_ref())],
                                        ),
                                    )
                                }))
                                .child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(colors.subtle)
                                        .child(filter_summary),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    Button::new(
                                        SharedString::from(format!(
                                            "rescan-source-{}",
                                            root.display()
                                        )),
                                        t(cx, "settings.sources.rescan"),
                                    )
                                    .size(ControlSize::Sm)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_rescan.update(cx, |app, cx| {
                                                app.rescan_source(root_for_rescan.clone(), cx);
                                            });
                                        },
                                    ),
                                )
                                .child(
                                    Button::new(
                                        SharedString::from(format!(
                                            "rename-source-{}",
                                            root.display()
                                        )),
                                        t(cx, "settings.sources.rename"),
                                    )
                                    .size(ControlSize::Sm)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_rename.update(cx, |app, cx| {
                                                app.open_source_rename(root_for_rename.clone(), cx);
                                            });
                                        },
                                    ),
                                )
                                .child(
                                    Button::new(
                                        SharedString::from(format!(
                                            "remove-source-{}",
                                            root.display()
                                        )),
                                        t(cx, "settings.common.remove"),
                                    )
                                    .size(ControlSize::Sm)
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = this_remove.update(cx, |app, cx| {
                                                app.source_remove_confirm =
                                                    Some(root_for_remove.clone());
                                                cx.notify();
                                            });
                                        },
                                    ),
                                ),
                        ),
                );
            }
        }
        let sources_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.sources")),
            )
            .child(source_rows)
            .child(
                div().flex().child(
                    Button::new("add-source", t(cx, "settings.sources.add_folder"))
                        .primary()
                        .on_click(move |_, _, cx| {
                            let _ = this_add_source.update(cx, |app, cx| app.choose_folder(cx));
                        }),
                ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.sources.footnote")),
            );

        // F-035：网络来源设置区块；本地来源之后，操作全部后台执行。
        let remote_section = self.render_remote_sources_section(this, cx, colors);

        let thresholds = self.tag_thresholds.clone().unwrap_or_default();
        let thresholds_loaded = self.tag_thresholds.is_some();
        let threshold_defaults = default_category_thresholds();
        let mut threshold_rows = div()
            .id("tag-thresholds")
            .aria_label(t(cx, "settings.tag.thresholds_aria"))
            .flex()
            .flex_col()
            .gap(px(3.));
        for (category, label_key) in TAG_CATEGORY_KEYS {
            let current = thresholds
                .categories
                .get(category)
                .copied()
                .or_else(|| threshold_defaults.get(category).copied())
                .unwrap_or(0.2);
            let default = threshold_defaults.get(category).copied().unwrap_or(0.2);
            let label = t(cx, label_key);
            let minus_category = category.to_string();
            let plus_category = category.to_string();
            let reset_category = category.to_string();
            let this_minus = this.clone();
            let this_plus = this.clone();
            let this_reset = this.clone();
            threshold_rows = threshold_rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .w(px(64.))
                            .text_xs()
                            .text_color(colors.fg)
                            .child(label.clone()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("tag-threshold-{category}")))
                            .aria_label(t_args(
                                cx,
                                "settings.tag.threshold_aria",
                                &[
                                    ("label", label.as_ref()),
                                    ("value", &format!("{current:.2}")),
                                ],
                            ))
                            .w(px(44.))
                            .text_xs()
                            .text_color(colors.muted)
                            .child(format!("{current:.2}")),
                    )
                    .child(
                        Button::new(
                            SharedString::from(format!("tag-threshold-{category}-minus")),
                            "−0.01",
                        )
                        .size(ControlSize::Sm)
                        .disabled(current <= 0.0)
                        .on_click(move |_, _, cx| {
                            let _ = this_minus.update(cx, |app, cx| {
                                app.step_category_threshold(&minus_category, -0.01, cx);
                            });
                        }),
                    )
                    .child(
                        Button::new(
                            SharedString::from(format!("tag-threshold-{category}-plus")),
                            "+0.01",
                        )
                        .size(ControlSize::Sm)
                        .disabled(current >= 1.0)
                        .on_click(move |_, _, cx| {
                            let _ = this_plus.update(cx, |app, cx| {
                                app.step_category_threshold(&plus_category, 0.01, cx);
                            });
                        }),
                    )
                    .child(
                        Button::new(
                            SharedString::from(format!("tag-threshold-{category}-reset")),
                            t(cx, "settings.tag.reset"),
                        )
                        .size(ControlSize::Sm)
                        .disabled((current - default).abs() < 0.0005)
                        .on_click(move |_, _, cx| {
                            let _ = this_reset.update(cx, |app, cx| {
                                app.reset_category_threshold(&reset_category, cx);
                            });
                        }),
                    )
                    .child(div().text_xs().text_color(colors.subtle).child(t_args(
                        cx,
                        "settings.tag.default_value",
                        &[("value", &format!("{default:.2}"))],
                    ))),
            );
        }

        let mut overrides = thresholds.overrides.iter().collect::<Vec<_>>();
        overrides.sort_by_key(|(left, _)| *left);
        let override_count = overrides.len();
        let override_rows: AnyElement = if overrides.is_empty() {
            div()
                .text_xs()
                .text_color(colors.subtle)
                .child(t(cx, "settings.tag.no_overrides"))
                .into_any_element()
        } else {
            let mut rows = div().flex().flex_col().gap(px(3.));
            for (tag, value) in overrides.into_iter().take(8) {
                let this_clear = this.clone();
                let tag_name = tag.clone();
                rows = rows.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(4.))
                        .bg(colors.sunken)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_xs()
                                .text_color(colors.fg)
                                .child(format!("#{tag} · {value:.2}")),
                        )
                        .child(
                            Button::new(
                                SharedString::from(format!("tag-override-clear-{tag}")),
                                t(cx, "settings.tag.clear_override"),
                            )
                            .size(ControlSize::Sm)
                            .on_click(move |_, _, cx| {
                                let _ = this_clear.update(cx, |app, cx| {
                                    app.clear_tag_override(&tag_name, cx);
                                });
                            }),
                        ),
                );
            }
            if override_count > 8 {
                rows = rows.child(div().text_xs().text_color(colors.subtle).child(t_args(
                    cx,
                    "settings.tag.overrides_more",
                    &[("n", &(override_count - 8).to_string())],
                )));
            }
            rows.into_any_element()
        };

        let selected_target_count = if !self.selection.is_empty() {
            self.selection.len()
        } else if self.state.shared.lock().unwrap().selected.is_some() {
            1
        } else {
            0
        };
        let target_count = if selected_target_count > 0 {
            selected_target_count
        } else {
            self.view.visible_indices.len()
        };
        let this_recompute = this.clone();
        let this_apply_override = this.clone();
        let this_clear_override = this.clone();
        let override_name_field = tag_override_name.clone();
        let override_value_field = tag_override_value.clone();
        let clear_name_field = tag_override_name.clone();
        let override_inputs = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(
                div().w(px(220.)).child(
                    Input::new(&tag_override_name)
                        .least(t(cx, "settings.tag.override_name_placeholder"))
                        .clearable(),
                ),
            )
            .child(
                div().w(px(110.)).child(
                    Input::new(&tag_override_value)
                        .least("0.00–1.00")
                        .clearable(),
                ),
            )
            .child(
                Button::new("tag-override-apply", t(cx, "settings.tag.apply_override"))
                    .size(ControlSize::Sm)
                    .on_click(move |_, _, cx| {
                        let name = override_name_field.read(cx).text().to_string();
                        let value = override_value_field.read(cx).text().to_string();
                        let _ = this_apply_override.update(cx, |app, cx| {
                            app.apply_tag_override(&name, &value, cx);
                        });
                    }),
            )
            .child(
                Button::new(
                    "tag-override-clear",
                    t(cx, "settings.tag.clear_override_by_name"),
                )
                .size(ControlSize::Sm)
                .on_click(move |_, _, cx| {
                    let name = clear_name_field.read(cx).text().to_string();
                    let _ = this_clear_override.update(cx, |app, cx| {
                        app.clear_tag_override(&name, cx);
                    });
                }),
            );

        let tag_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.tagging")),
            )
            .child(div().text_xs().text_color(colors.muted).child(t(
                cx,
                if thresholds_loaded {
                    "settings.tag.desc_loaded"
                } else {
                    "settings.tag.desc_unloaded"
                },
            )))
            .children(
                self.tag_settings_notice
                    .clone()
                    .map(|notice| div().text_xs().text_color(colors.accent).child(notice)),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.tag.categories")),
            )
            .child(threshold_rows)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Button::new(
                            "tag-recompute",
                            if self.tag_recompute_running {
                                t(cx, "settings.tag.recomputing")
                            } else {
                                t(cx, "settings.tag.recompute")
                            },
                        )
                        .size(ControlSize::Sm)
                        .loading(self.tag_recompute_running)
                        .on_click(move |_, _, cx| {
                            let _ = this_recompute
                                .update(cx, |app, cx| app.start_recompute_tag_thresholds(cx));
                        }),
                    )
                    .child(div().text_xs().text_color(colors.subtle).child(t_args(
                        cx,
                        "settings.tag.target_count",
                        &[("n", &target_count.to_string())],
                    ))),
            )
            .child(div().text_xs().text_color(colors.subtle).child(t_args(
                cx,
                "settings.tag.candidate_note",
                &[("score", &format!("{TAG_CANDIDATE_MIN_SCORE:.3}"))],
            )))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t_args(
                        cx,
                        "settings.tag.overrides",
                        &[("n", &override_count.to_string())],
                    )),
            )
            .child(override_inputs)
            .child(override_rows);

        let data_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.data")),
            )
            .child(path_row(t(cx, "settings.data.database"), db_path, colors))
            .child(div().text_xs().text_color(colors.subtle).child(t_args(
                cx,
                "settings.data.db_size",
                &[("size", &format_bytes(db_bytes))],
            )))
            .child(path_row(
                t(cx, "settings.data.thumb_cache"),
                cache_dir,
                colors,
            ))
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(cache_summary),
            )
            .child({
                let (label, color) = match kanalib_core::ffmpeg::status() {
                    Some(build) if build.license == kanalib_core::ffmpeg::License::Gpl => (
                        t_args(
                            cx,
                            "settings.data.ffmpeg_gpl",
                            &[("version", &build.version)],
                        ),
                        colors.warning,
                    ),
                    Some(build) => (
                        t_args(
                            cx,
                            "settings.data.ffmpeg",
                            &[
                                ("version", &build.version),
                                ("license", build.license.label()),
                            ],
                        ),
                        colors.muted,
                    ),
                    None => (t(cx, "settings.data.ffmpeg_missing"), colors.subtle),
                };
                div().text_xs().text_color(color).child(label)
            })
            .child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "settings.data.cache_note")),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted)
                            .child(t(cx, "settings.data.disk_budget")),
                    )
                    .child(
                        Button::new("thumb-budget-less", "−")
                            .size(ControlSize::Sm)
                            .disabled(thumb_budget_gb <= 1)
                            .on_click(move |_, _, cx| {
                                let _ = this_budget_less.update(cx, |app, cx| {
                                    let value = app.thumb_budget_gb.saturating_sub(1);
                                    app.set_thumb_budget(value, cx);
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.fg)
                            .child(format!("{thumb_budget_gb} GB")),
                    )
                    .child(
                        Button::new("thumb-budget-more", "+")
                            .size(ControlSize::Sm)
                            .disabled(thumb_budget_gb >= 1000)
                            .on_click(move |_, _, cx| {
                                let _ = this_budget_more.update(cx, |app, cx| {
                                    let value = app.thumb_budget_gb.saturating_add(1);
                                    app.set_thumb_budget(value, cx);
                                });
                            }),
                    )
                    .child(
                        Button::new(
                            "thumb-budget-cleanup",
                            t(cx, "settings.data.cleanup_budget"),
                        )
                        .size(ControlSize::Sm)
                        .on_click(move |_, _, cx| {
                            let _ = this_budget_cleanup.update(cx, |app, cx| {
                                app.run_cache_budget_cleanup(true, cx);
                            });
                        }),
                    ),
            )
            .child(div().text_xs().text_color(colors.subtle).child(t_args(
                cx,
                "settings.cache.hit_rate",
                &[
                    ("rate", &format!("{cache_hit_rate:.1}")),
                    ("hits", &cache_hits.to_string()),
                    ("misses", &cache_misses.to_string()),
                ],
            )))
            .child(
                div().text_xs().text_color(colors.subtle).child(
                    cache_last_cleanup
                        .unwrap_or_else(|| t(cx, "settings.cache.no_cleanup").to_string()),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Button::new("open-data-dir", t(cx, "settings.data.open_dir")).on_click(
                            move |_, _, _| {
                                open_path(&data_dir_for_open);
                            },
                        ),
                    )
                    .child(
                        Button::new("refresh-cache", t(cx, "settings.cache.refresh"))
                            .size(ControlSize::Sm)
                            .icon(IconName::RefreshCw)
                            .on_click(move |_, _, cx| {
                                let _ = this_refresh_cache
                                    .update(cx, |app, cx| app.refresh_cache_stats(cx));
                            }),
                    )
                    .child(
                        Button::new("cleanup-cache", t(cx, "settings.cache.cleanup_orphans"))
                            .size(ControlSize::Sm)
                            .disabled(orphan_count == 0)
                            .on_click(move |_, _, cx| {
                                let _ = this_cleanup_cache.update(cx, |app, cx| {
                                    app.cache_cleanup_confirm = Some(orphan_count);
                                    cx.notify();
                                });
                            }),
                    ),
            );

        let plan_enabled = backup_plan.enabled;
        let plan_frequency = backup_plan.frequency;
        let plan_keep_files = backup_plan.keep_files;
        let plan_keep_days = backup_plan.keep_days;
        let daily_button = Button::new("backup-frequency-daily", t(cx, "settings.backup.daily"))
            .size(ControlSize::Sm)
            .disabled(!plan_enabled);
        let daily_button = if plan_frequency == backup::BackupFrequency::Daily {
            daily_button.primary()
        } else {
            daily_button
        }
        .on_click(move |_, _, cx| {
            let _ = this_backup_daily.update(cx, |app, cx| {
                app.set_backup_frequency(backup::BackupFrequency::Daily, cx);
            });
        });
        let weekly_button = Button::new("backup-frequency-weekly", t(cx, "settings.backup.weekly"))
            .size(ControlSize::Sm)
            .disabled(!plan_enabled);
        let weekly_button = if plan_frequency == backup::BackupFrequency::Weekly {
            weekly_button.primary()
        } else {
            weekly_button
        }
        .on_click(move |_, _, cx| {
            let _ = this_backup_weekly.update(cx, |app, cx| {
                app.set_backup_frequency(backup::BackupFrequency::Weekly, cx);
            });
        });

        let mut backup_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(SPACE_2))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.backup")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.backup.desc")),
            )
            .child(path_row(
                t(cx, "settings.backup.directory"),
                backup::backups_dir(&data_dir),
                colors,
            ))
            .child(
                div()
                    .text_xs()
                    .text_color(colors.fg)
                    .child(backup_plan_summary(cx.global::<I18n>(), &backup_plan)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Button::new(
                            "backup-plan-toggle",
                            if plan_enabled {
                                t(cx, "settings.backup.plan_on")
                            } else {
                                t(cx, "settings.backup.plan_off")
                            },
                        )
                        .size(ControlSize::Sm)
                        .on_click(move |_, _, cx| {
                            let _ =
                                this_backup_toggle.update(cx, |app, cx| app.toggle_backup_plan(cx));
                        }),
                    )
                    .child(daily_button)
                    .child(weekly_button),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted)
                            .child(t(cx, "settings.backup.keep_files")),
                    )
                    .child(
                        Button::new("backup-keep-less", "−")
                            .size(ControlSize::Sm)
                            .disabled(!plan_enabled || plan_keep_files <= 1)
                            .on_click(move |_, _, cx| {
                                let _ = this_backup_keep_less.update(cx, |app, cx| {
                                    app.adjust_backup_keep_files(-1, cx);
                                });
                            }),
                    )
                    .child(div().text_xs().text_color(colors.fg).child(t_args(
                        cx,
                        "settings.backup.keep_files_value",
                        &[("n", &plan_keep_files.to_string())],
                    )))
                    .child(
                        Button::new("backup-keep-more", "+")
                            .size(ControlSize::Sm)
                            .disabled(!plan_enabled || plan_keep_files >= 365)
                            .on_click(move |_, _, cx| {
                                let _ = this_backup_keep_more.update(cx, |app, cx| {
                                    app.adjust_backup_keep_files(1, cx);
                                });
                            }),
                    )
                    .child(
                        Button::new(
                            "backup-keep-days-toggle",
                            if plan_keep_days.is_some() {
                                t(cx, "settings.backup.keep_days_on")
                            } else {
                                t(cx, "settings.backup.keep_days_off")
                            },
                        )
                        .size(ControlSize::Sm)
                        .disabled(!plan_enabled)
                        .on_click(move |_, _, cx| {
                            let _ = this_backup_days_toggle.update(cx, |app, cx| {
                                app.toggle_backup_keep_days(cx);
                            });
                        }),
                    ),
            );
        if let Some(days) = plan_keep_days {
            backup_section = backup_section.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted)
                            .child(t(cx, "settings.backup.keep_days_only")),
                    )
                    .child(
                        Button::new("backup-days-less", "−")
                            .size(ControlSize::Sm)
                            .disabled(days <= 1)
                            .on_click(move |_, _, cx| {
                                let _ = this_backup_days_less.update(cx, |app, cx| {
                                    app.adjust_backup_keep_days(-7, cx);
                                });
                            }),
                    )
                    .child(div().text_xs().text_color(colors.fg).child(t_args(
                        cx,
                        "settings.backup.keep_days_value",
                        &[("n", &days.to_string())],
                    )))
                    .child(
                        Button::new("backup-days-more", "+")
                            .size(ControlSize::Sm)
                            .disabled(days >= 3_650)
                            .on_click(move |_, _, cx| {
                                let _ = this_backup_days_more.update(cx, |app, cx| {
                                    app.adjust_backup_keep_days(7, cx);
                                });
                            }),
                    ),
            );
        }
        if let Some(pending) = &backup_pending {
            let cancel = this_backup_cancel.clone();
            let mut detail = t_args(
                cx,
                "settings.backup.pending_candidate",
                &[("path", &pending.candidate.display().to_string())],
            )
            .to_string();
            if let Some(safety) = &pending.safety_backup {
                detail.push('\n');
                detail.push_str(
                    t_args(
                        cx,
                        "settings.backup.pending_safety",
                        &[("path", &safety.display().to_string())],
                    )
                    .as_ref(),
                );
            }
            if let Some(created) = pending.created_at {
                detail.push('\n');
                detail.push_str(
                    t_args(
                        cx,
                        "settings.backup.pending_created",
                        &[("time", &backup::format_utc_datetime(created))],
                    )
                    .as_ref(),
                );
            }
            detail.push('\n');
            detail.push_str(
                t_args(
                    cx,
                    "settings.backup.pending_version",
                    &[("version", &pending.user_version.to_string())],
                )
                .as_ref(),
            );
            backup_section = backup_section.child(
                div()
                    .id("backup-pending")
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(colors.warning)
                    .bg(colors.sunken)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.warning)
                            .child(t(cx, "settings.backup.pending_title")),
                    )
                    .child(div().text_xs().text_color(colors.fg).child(detail))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted)
                            .child(t(cx, "settings.backup.pending_note")),
                    )
                    .child(
                        Button::new(
                            "backup-cancel-pending",
                            t(cx, "settings.backup.cancel_pending"),
                        )
                        .size(ControlSize::Sm)
                        .on_click(move |_, _, cx| {
                            let _ = cancel.update(cx, |app, cx| app.cancel_pending_restore(cx));
                        }),
                    ),
            );
        }
        backup_section = backup_section
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(backup_next_text),
            )
            .children(
                backup_skipped.map(|text| div().text_xs().text_color(colors.muted).child(text)),
            )
            .children(backup_error.map(|text| {
                div().text_xs().text_color(colors.danger).child(t_args(
                    cx,
                    "settings.backup.last_error",
                    &[("error", &text)],
                ))
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Button::new(
                            "backup-now",
                            if self.backup_running {
                                t(cx, "settings.backup.running")
                            } else {
                                t(cx, "settings.backup.now")
                            },
                        )
                        .primary()
                        // F-073 6.2：进行中显示 spinner、保留宽度并吞掉重复点击，
                        // 不再叠加 disabled（否则会被宣读成「不可用」）。
                        .loading(self.backup_running)
                        .on_click(move |_, _, cx| {
                            let _ = this_backup.update(cx, |app, cx| app.start_backup(cx));
                        }),
                    )
                    .child(
                        Button::new("open-backups", t(cx, "settings.backup.open_dir"))
                            .size(ControlSize::Sm)
                            .icon(IconName::FolderOpen)
                            .on_click(move |_, _, cx| {
                                let _ = this_open_backups
                                    .update(cx, |app, cx| app.open_backups_dir(cx));
                            }),
                    )
                    .child(
                        Button::new("restore-backup", t(cx, "settings.backup.restore"))
                            .size(ControlSize::Sm)
                            .disabled(self.backup_running || backup_has_pending)
                            .on_click(move |_, _, cx| {
                                let _ =
                                    this_restore.update(cx, |app, cx| app.pick_restore_backup(cx));
                            }),
                    ),
            )
            .children(
                backup_last_text.map(|text| div().text_xs().text_color(colors.muted).child(text)),
            )
            .children(
                self.last_backup
                    .clone()
                    .map(|summary| div().text_xs().text_color(colors.muted).child(summary)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "settings.backup.retention_note")),
            );

        let diagnostics_rows: AnyElement = if let Some(snapshot) = &self.diagnostic_snapshot {
            let mut rows = div().flex().flex_col().gap(px(4.));
            rows = rows.child(info_row(
                t(cx, "settings.diag.version"),
                snapshot.app_version.clone(),
                colors.fg,
            ));
            rows = rows.child(info_row(
                t(cx, "settings.diag.data_dir"),
                snapshot.data_dir.display().to_string(),
                colors.fg,
            ));
            rows = rows.child(info_row(
                t(cx, "settings.data.database"),
                format!(
                    "{} · {}",
                    snapshot.db_path.display(),
                    format_bytes(snapshot.db_bytes)
                ),
                colors.fg,
            ));
            rows = rows.child(info_row(
                t(cx, "settings.data.thumb_cache"),
                format!(
                    "{} · {}",
                    snapshot.thumb_cache_dir.display(),
                    format_bytes(snapshot.thumb_cache_bytes)
                ),
                colors.fg,
            ));
            rows = rows.child(info_row(
                t(cx, "settings.diag.assets"),
                snapshot.asset_count.to_string(),
                colors.fg,
            ));
            rows = rows.child(info_row(
                t(cx, "settings.diag.queue"),
                t_args(
                    cx,
                    "settings.common.queue_counts",
                    &[
                        ("pending", &snapshot.queue_pending.to_string()),
                        ("running", &snapshot.queue_running.to_string()),
                        ("failed", &snapshot.queue_error.to_string()),
                    ],
                )
                .to_string(),
                colors.fg,
            ));
            rows = rows.child(info_row(
                t(cx, "settings.diag.device"),
                snapshot
                    .sidecar_device
                    .clone()
                    .unwrap_or_else(|| t(cx, "settings.diag.unknown").to_string()),
                colors.fg,
            ));
            rows = rows.child(info_row(
                t(cx, "settings.diag.last_scan"),
                snapshot
                    .last_scan
                    .map(|seconds| {
                        t_args(
                            cx,
                            "settings.diag.last_scan_value",
                            &[
                                ("relative", &relative_time(seconds)),
                                ("date", &format_date(seconds)),
                            ],
                        )
                        .to_string()
                    })
                    .unwrap_or_else(|| t(cx, "settings.common.never").to_string()),
                colors.fg,
            ));
            rows = rows.child(info_row(
                t(cx, "settings.diag.last_error"),
                snapshot
                    .last_error
                    .clone()
                    .unwrap_or_else(|| t(cx, "settings.diag.none").to_string()),
                if snapshot.last_error.is_some() {
                    colors.danger
                } else {
                    colors.fg
                },
            ));
            rows = rows.child(info_row(
                t(cx, "settings.diag.log"),
                snapshot
                    .log_path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| t(cx, "settings.diag.log_disabled").to_string()),
                colors.fg,
            ));
            if snapshot.sources.is_empty() {
                rows = rows.child(info_row(
                    t(cx, "settings.diag.source"),
                    t(cx, "settings.diag.none").to_string(),
                    colors.fg,
                ));
            } else {
                for source in &snapshot.sources {
                    let mut text = t_args(
                        cx,
                        "settings.diag.source_row",
                        &[
                            ("name", &source_label(&source.root, source_aliases)),
                            ("n", &source.asset_count.to_string()),
                            (
                                "time",
                                &source.last_scan.map(relative_time).unwrap_or_else(|| {
                                    t(cx, "settings.diag.never_scanned").to_string()
                                }),
                            ),
                        ],
                    )
                    .to_string();
                    if !source.online {
                        text.push(' ');
                        text.push_str(t(cx, "settings.diag.offline_suffix").as_ref());
                    }
                    if let Some(error) = &source.error {
                        let error_text = crate::localization::core_status(cx, error);
                        text.push(' ');
                        text.push_str(
                            t_args(
                                cx,
                                "settings.diag.error_suffix",
                                &[("error", error_text.as_ref())],
                            )
                            .as_ref(),
                        );
                    }
                    rows = rows.child(info_row(
                        t(cx, "settings.diag.source"),
                        text,
                        if source.online && source.error.is_none() {
                            colors.fg
                        } else {
                            colors.danger
                        },
                    ));
                }
            }
            rows.into_any_element()
        } else {
            div()
                .text_xs()
                .text_color(colors.subtle)
                .child(t(cx, "settings.diag.empty"))
                .into_any_element()
        };
        let diagnostics_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.diagnostics")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.diag.desc")),
            )
            .child(diagnostics_rows)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Button::new("copy-diagnostics", t(cx, "settings.diag.copy"))
                            .size(ControlSize::Sm)
                            .icon(IconName::Copy)
                            .on_click(move |_, _, cx| {
                                let _ = this_copy_diagnostics
                                    .update(cx, |app, cx| app.copy_diagnostics(cx));
                            }),
                    )
                    .child(
                        Button::new("open-log-dir", t(cx, "settings.diag.open_logs"))
                            .size(ControlSize::Sm)
                            .icon(IconName::FolderOpen)
                            .on_click(move |_, _, cx| {
                                let _ = this_open_logs.update(cx, |app, cx| app.open_log_dir(cx));
                            }),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "settings.diag.footnote")),
            );

        let safety_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.jobs")),
            )
            .child(div().text_xs().text_color(colors.muted).child(t_args(
                cx,
                "settings.common.queue_counts",
                &[
                    ("pending", &queue_pending.to_string()),
                    ("running", &queue_running.to_string()),
                    ("failed", &queue_error.to_string()),
                ],
            )))
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.jobs.note")),
            );

        let mut shortcut_rows = div().flex().flex_col().gap(px(4.));
        let arrow_keys = t(cx, "settings.keys.arrows").to_string();
        let click_keys = t(cx, "settings.keys.click").to_string();
        for (keys, description) in [
            ("Ctrl+K".to_string(), t(cx, "settings.shortcuts.palette")),
            (
                "Ctrl+F".to_string(),
                t(cx, "settings.shortcuts.focus_search"),
            ),
            (
                arrow_keys.clone(),
                t(cx, "settings.shortcuts.move_selection"),
            ),
            (
                "Enter / Space".to_string(),
                t(cx, "settings.shortcuts.quick_view"),
            ),
            ("F".to_string(), t(cx, "settings.shortcuts.toggle_favorite")),
            ("1–5 / 0".to_string(), t(cx, "settings.shortcuts.rating")),
            ("Ctrl+A".to_string(), t(cx, "settings.shortcuts.select_all")),
            (
                "Ctrl+Shift+1–8".to_string(),
                t(cx, "settings.shortcuts.switch_views"),
            ),
            (
                "Esc".to_string(),
                t(cx, "settings.shortcuts.clear_selection"),
            ),
            (click_keys.clone(), t(cx, "settings.shortcuts.mouse")),
        ] {
            shortcut_rows = shortcut_rows.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(div().text_xs().text_color(colors.fg).child(description))
                    .child(div().text_xs().text_color(colors.subtle).child(keys)),
            );
        }
        let shortcut_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.shortcuts")),
            )
            .child(shortcut_rows)
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.shortcuts.note")),
            );

        let rules_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.safety")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.safety.dedup")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.safety.groups")),
            );

        // ---- F-063：扫描进度与结束摘要（只读快照，底栏同步展示）。 ----
        let scan_progress = self.state.scan_progress();
        let scan_summary = self.state.scan_summary();
        let scanning_now = self.state.shared.lock().unwrap().scanning;
        let mut scan_rows = div().flex().flex_col().gap(px(4.));
        scan_rows = scan_rows.child(info_row(
            t(cx, "settings.scan.status"),
            if scanning_now {
                let rate = if scan_progress.throughput > 0.0 {
                    crate::localization::t_args(
                        cx,
                        "scan.throughput",
                        &[("rate", &format!("{:.1}", scan_progress.throughput))],
                    )
                } else {
                    SharedString::from("—")
                };
                crate::localization::t_args(
                    cx,
                    "scan.current_scanning",
                    &[
                        ("progress", &scan_progress_counts(cx, &scan_progress)),
                        ("rate", rate.as_ref()),
                        (
                            "eta",
                            &format_tag_eta_text(cx.global::<I18n>(), scan_progress.eta_secs),
                        ),
                    ],
                )
                .to_string()
            } else {
                crate::localization::t_args(
                    cx,
                    "scan.idle_recent",
                    &[("phase", &scan_phase_label(cx, scan_progress.phase))],
                )
                .to_string()
            },
            if scanning_now {
                colors.accent
            } else {
                colors.fg
            },
        ));
        if scanning_now {
            let source_text = scan_progress
                .source
                .as_ref()
                .map(|source| {
                    if scan_progress.source_total > 1 {
                        format!(
                            "{}/{} · {}",
                            scan_progress.source_index,
                            scan_progress.source_total,
                            source_label(source, source_aliases)
                        )
                    } else {
                        source_label(source, source_aliases)
                    }
                })
                .unwrap_or_else(|| "—".to_string());
            scan_rows = scan_rows.child(info_row(
                t(cx, "settings.scan.source"),
                source_text,
                colors.muted,
            ));
            if let Some(current) = &scan_progress.current {
                scan_rows = scan_rows.child(info_row(
                    t(cx, "settings.scan.file"),
                    current
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| current.display().to_string()),
                    colors.subtle,
                ));
            }
        }
        if let Some(summary) = scan_summary.as_ref() {
            scan_rows = scan_rows.child(info_row(
                t(cx, "settings.scan.last"),
                format_scan_summary(cx, summary, false),
                if summary.failed > 0 {
                    colors.warning
                } else {
                    colors.fg
                },
            ));
            for source in summary.sources.iter().take(8) {
                let stopped = if source.cancelled {
                    t(cx, "scan.stopped")
                } else {
                    SharedString::default()
                };
                scan_rows = scan_rows.child(info_row(
                    t(cx, "settings.scan.source_row"),
                    t_args(
                        cx,
                        "settings.scan.source_value",
                        &[
                            ("name", &source_label(&source.root, source_aliases)),
                            ("imported", &source.counts.imported.to_string()),
                            ("updated", &source.counts.updated.to_string()),
                            ("skipped", &source.counts.skipped.to_string()),
                            ("removed", &source.counts.removed.to_string()),
                            ("failed", &source.counts.failed.to_string()),
                            ("elapsed", &format!("{:.1}", source.elapsed_secs)),
                            ("stopped", stopped.as_ref()),
                            (
                                "error",
                                &source
                                    .error
                                    .as_ref()
                                    .map(|error| format!(" · {error}"))
                                    .unwrap_or_default(),
                            ),
                        ],
                    )
                    .to_string(),
                    if source.error.is_some() {
                        colors.danger
                    } else {
                        colors.muted
                    },
                ));
            }
            if summary.sources.len() > 8 {
                scan_rows =
                    scan_rows.child(div().text_xs().text_color(colors.subtle).child(t_args(
                        cx,
                        "settings.scan.sources_more",
                        &[("n", &(summary.sources.len() - 8).to_string())],
                    )));
            }
        } else {
            scan_rows = scan_rows.child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "settings.scan.empty")),
            );
        }
        let scan_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.scan")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.scan.desc")),
            )
            .child(scan_rows);

        // ---- F-032：来源排除/忽略规则编辑器 ----
        let mut filter_rows = div().flex().flex_col().gap(px(8.));
        if roots.is_empty() {
            filter_rows = filter_rows.child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "settings.filters.empty")),
            );
        }
        for root in roots {
            let is_open = self
                .scan_filter_draft
                .as_ref()
                .is_some_and(|draft| &draft.root == root);
            let summary = scan_filter_summary(cx.global::<I18n>(), &self.state.scan_filter(root));
            let this_toggle = this.clone();
            let root_toggle = root.clone();
            filter_rows = filter_rows.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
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
                                    .text_color(colors.fg)
                                    .child(source_label(root, source_aliases)),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(colors.subtle)
                                    .child(summary),
                            ),
                    )
                    .child(
                        Button::new(
                            SharedString::from(format!("edit-scan-filter-{}", root.display())),
                            if is_open {
                                t(cx, "settings.filters.collapse")
                            } else {
                                t(cx, "settings.filters.edit")
                            },
                        )
                        .size(ControlSize::Sm)
                        .on_click(move |_, _, cx| {
                            let _ = this_toggle.update(cx, |app, cx| {
                                app.open_scan_filter_editor(root_toggle.clone(), cx);
                            });
                        }),
                    ),
            );
            if !is_open {
                continue;
            }
            let Some(draft) = self.scan_filter_draft.as_ref() else {
                continue;
            };
            let globs = draft.config.exclude_globs.clone();
            let include_hidden = draft.config.include_hidden;
            let impact = draft.impact.clone();
            let notice = draft.notice.clone();
            let confirm_remove = draft.confirm_remove;
            let excluded_count = impact.as_ref().map_or(0, |impact| impact.excluded.len());
            let glob_field = window.use_keyed_state(
                SharedString::from(format!("kanalib-filter-glob-{}", root.display())),
                cx,
                |window, cx| {
                    TextInput::new(window, cx).placeholder_key("settings.filters.glob_placeholder")
                },
            );
            let min_initial = draft
                .config
                .min_bytes
                .map(|value| value.to_string())
                .unwrap_or_default();
            let max_initial = draft
                .config
                .max_bytes
                .map(|value| value.to_string())
                .unwrap_or_default();
            let min_holder = window.use_keyed_state(
                SharedString::from(format!("kanalib-filter-min-{}", root.display())),
                cx,
                move |window, cx| {
                    let input = cx.new(|cx| {
                        TextInput::new(window, cx)
                            .placeholder_key("settings.filters.min_placeholder")
                    });
                    if !min_initial.is_empty() {
                        input.update(cx, |input, cx| input.set_text(min_initial.clone(), cx));
                    }
                    input
                },
            );
            let min_field = min_holder.read(cx).clone();
            let max_holder = window.use_keyed_state(
                SharedString::from(format!("kanalib-filter-max-{}", root.display())),
                cx,
                move |window, cx| {
                    let input = cx.new(|cx| {
                        TextInput::new(window, cx)
                            .placeholder_key("settings.filters.max_placeholder")
                    });
                    if !max_initial.is_empty() {
                        input.update(cx, |input, cx| input.set_text(max_initial.clone(), cx));
                    }
                    input
                },
            );
            let max_field = max_holder.read(cx).clone();
            let ignore_field = window.use_keyed_state(
                SharedString::from(format!("kanalib-ignore-glob-{}", root.display())),
                cx,
                |window, cx| {
                    TextInput::new(window, cx)
                        .placeholder_key("settings.filters.ignore_placeholder")
                },
            );
            let mut glob_chips = div().flex().flex_wrap().items_center().gap(px(6.));
            if globs.is_empty() {
                glob_chips = glob_chips.child(
                    div()
                        .text_xs()
                        .text_color(colors.subtle)
                        .child(t(cx, "settings.filters.no_globs")),
                );
            }
            for (index, glob) in globs.iter().enumerate() {
                let this_remove = this.clone();
                glob_chips = glob_chips.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(colors.surface)
                        .child(div().text_xs().text_color(colors.fg).child(glob.clone()))
                        .child(
                            Button::new(
                                SharedString::from(format!(
                                    "filter-glob-remove-{}-{index}",
                                    root.display()
                                )),
                                "×",
                            )
                            .size(ControlSize::Sm)
                            .on_click(move |_, _, cx| {
                                let _ = this_remove.update(cx, |app, cx| {
                                    app.remove_scan_filter_glob(index, cx);
                                });
                            }),
                        ),
                );
            }
            let this_hidden = this.clone();
            let this_add_glob = this.clone();
            let this_preview = this.clone();
            let this_keep = this.clone();
            let this_remove_hits = this.clone();
            let this_cancel = this.clone();
            let this_add_ignore = this.clone();
            let min_for_preview = min_field.clone();
            let max_for_preview = max_field.clone();
            let min_for_keep = min_field.clone();
            let max_for_keep = max_field.clone();
            let min_for_remove = min_field.clone();
            let max_for_remove = max_field.clone();
            let glob_for_add = glob_field.clone();
            let glob_for_clear = glob_field.clone();
            let ignore_for_add = ignore_field.clone();
            let ignore_for_clear = ignore_field.clone();
            let root_for_ignore = root.clone();
            let impact_rows = impact.as_ref().map(|impact| {
                let mut rows = div().flex().flex_col().gap(px(2.));
                rows = rows.child(div().text_xs().text_color(colors.fg).child(t_args(
                    cx,
                    "settings.filters.impact",
                    &[
                        ("indexed", &impact.indexed.to_string()),
                        ("excluded", &impact.excluded.len().to_string()),
                        ("kept", &impact.kept.to_string()),
                    ],
                )));
                for path in impact.excluded.iter().take(5) {
                    rows = rows.child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(colors.muted)
                            .child(path.display().to_string()),
                    );
                }
                if impact.excluded.len() > 5 {
                    rows = rows.child(div().text_xs().text_color(colors.subtle).child(t_args(
                        cx,
                        "settings.filters.impact_more",
                        &[("n", &(impact.excluded.len() - 5).to_string())],
                    )));
                }
                rows
            });
            filter_rows = filter_rows.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted)
                            .child(t(cx, "settings.filters.draft_note")),
                    )
                    .child(glob_chips)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .child(div().w(px(240.)).child(Input::new(&glob_field).clearable()))
                            .child(
                                Button::new("filter-glob-add", t(cx, "settings.filters.add_glob"))
                                    .size(ControlSize::Sm)
                                    .on_click(move |_, _, cx| {
                                        let text = glob_for_add.read(cx).text().to_string();
                                        let _ = this_add_glob.update(cx, |app, cx| {
                                            app.add_scan_filter_glob(&text, cx);
                                        });
                                        glob_for_clear
                                            .update(cx, |input, cx| input.set_text("", cx));
                                    }),
                            )
                            .child(
                                Button::new(
                                    "filter-hidden-toggle",
                                    if include_hidden {
                                        t(cx, "settings.filters.hidden_include")
                                    } else {
                                        t(cx, "settings.filters.hidden_exclude")
                                    },
                                )
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let _ = this_hidden
                                        .update(cx, |app, cx| app.toggle_scan_filter_hidden(cx));
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .child(div().w(px(150.)).child(Input::new(&min_field).clearable()))
                            .child(div().w(px(150.)).child(Input::new(&max_field).clearable()))
                            .child(
                                Button::new(
                                    "filter-preview",
                                    t(cx, "settings.common.preview_hits"),
                                )
                                .size(ControlSize::Sm)
                                .icon(IconName::Eye)
                                .on_click(move |_, _, cx| {
                                    let min = min_for_preview.read(cx).text().to_string();
                                    let max = max_for_preview.read(cx).text().to_string();
                                    let _ = this_preview.update(cx, |app, cx| {
                                        app.preview_scan_filter_draft(&min, &max, cx);
                                    });
                                }),
                            )
                            .child(
                                Button::new(
                                    "filter-save-keep",
                                    t(cx, "settings.filters.save_keep"),
                                )
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let min = min_for_keep.read(cx).text().to_string();
                                    let max = max_for_keep.read(cx).text().to_string();
                                    let _ = this_keep.update(cx, |app, cx| {
                                        app.apply_scan_filter_draft(false, &min, &max, cx);
                                    });
                                }),
                            )
                            .child(
                                Button::new(
                                    "filter-save-remove",
                                    if confirm_remove {
                                        t_args(
                                            cx,
                                            "settings.filters.confirm_remove",
                                            &[("n", &excluded_count.to_string())],
                                        )
                                    } else {
                                        t(cx, "settings.filters.save_remove")
                                    },
                                )
                                .size(ControlSize::Sm)
                                .variant(ButtonVariant::Danger)
                                .on_click(move |_, _, cx| {
                                    let min = min_for_remove.read(cx).text().to_string();
                                    let max = max_for_remove.read(cx).text().to_string();
                                    let _ = this_remove_hits.update(cx, |app, cx| {
                                        app.apply_scan_filter_draft(true, &min, &max, cx);
                                    });
                                }),
                            )
                            .child(
                                Button::new(
                                    "filter-editor-cancel",
                                    t(cx, "settings.common.cancel"),
                                )
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let _ = this_cancel.update(cx, |app, cx| {
                                        if app
                                            .scan_filter_draft
                                            .as_ref()
                                            .is_some_and(|draft| draft.confirm_remove)
                                        {
                                            app.cancel_scan_filter_remove(cx);
                                        } else {
                                            app.close_scan_filter_editor(cx);
                                        }
                                    });
                                }),
                            ),
                    )
                    .children(impact_rows)
                    .children(
                        notice.map(|message| {
                            div().text_xs().text_color(colors.accent).child(message)
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div().w(px(240.)).child(
                                    Input::new(&ignore_field)
                                        .least(t(cx, "settings.filters.ignore_placeholder"))
                                        .clearable(),
                                ),
                            )
                            .child(
                                Button::new(
                                    "ignore-glob-add",
                                    t(cx, "settings.filters.add_ignore"),
                                )
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let text = ignore_for_add.read(cx).text().to_string();
                                    let root = root_for_ignore.clone();
                                    let _ = this_add_ignore.update(cx, |app, cx| {
                                        app.add_ignored_glob(root, text, cx);
                                    });
                                    ignore_for_clear.update(cx, |input, cx| input.set_text("", cx));
                                }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.subtle)
                                    .child(t(cx, "settings.filters.ignore_note")),
                            ),
                    ),
            );
        }
        let filter_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.filters")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.filters.desc")),
            )
            .child(filter_rows);

        // ---- F-037：忽略列表查看与恢复 ----
        let ignore_rules = self.state.ignore_rules();
        let ignore_total = ignore_rules.paths.len()
            + ignore_rules.sha1.len()
            + ignore_rules.globs.values().map(Vec::len).sum::<usize>();
        let mut ignore_rows = div().flex().flex_col().gap(px(4.));
        if ignore_total == 0 {
            ignore_rows = ignore_rows.child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(t(cx, "settings.ignore.empty")),
            );
        } else {
            if !ignore_rules.paths.is_empty() {
                ignore_rows =
                    ignore_rows.child(div().text_xs().text_color(colors.fg).child(t_args(
                        cx,
                        "settings.ignore.paths",
                        &[("n", &ignore_rules.paths.len().to_string())],
                    )));
                for (index, path) in ignore_rules.paths.iter().take(12).enumerate() {
                    let this_restore = this.clone();
                    let restore_path = PathBuf::from(path);
                    ignore_rows = ignore_rows.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(4.))
                            .bg(colors.sunken)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .child(path.clone()),
                            )
                            .child(
                                Button::new(
                                    SharedString::from(format!("restore-ignore-path-{index}")),
                                    t(cx, "settings.common.restore"),
                                )
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let path = restore_path.clone();
                                    let _ = this_restore.update(cx, |app, cx| {
                                        app.restore_ignored_paths(vec![path], cx);
                                    });
                                }),
                            ),
                    );
                }
                if ignore_rules.paths.len() > 12 {
                    ignore_rows =
                        ignore_rows.child(div().text_xs().text_color(colors.subtle).child(t_args(
                            cx,
                            "settings.ignore.paths_more",
                            &[("n", &(ignore_rules.paths.len() - 12).to_string())],
                        )));
                }
            }
            if !ignore_rules.sha1.is_empty() {
                ignore_rows =
                    ignore_rows.child(div().text_xs().text_color(colors.fg).child(t_args(
                        cx,
                        "settings.ignore.hashes",
                        &[("n", &ignore_rules.sha1.len().to_string())],
                    )));
                for (index, hash) in ignore_rules.sha1.iter().take(8).enumerate() {
                    let this_restore = this.clone();
                    let restore_hash = hash.clone();
                    let short = hash.chars().take(12).collect::<String>();
                    ignore_rows = ignore_rows.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(4.))
                            .bg(colors.sunken)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .child(format!("{short}…")),
                            )
                            .child(
                                Button::new(
                                    SharedString::from(format!("restore-ignore-hash-{index}")),
                                    t(cx, "settings.common.restore"),
                                )
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let hash = restore_hash.clone();
                                    let _ = this_restore.update(cx, |app, cx| {
                                        app.restore_ignored_hashes(vec![hash], cx);
                                    });
                                }),
                            ),
                    );
                }
                if ignore_rules.sha1.len() > 8 {
                    ignore_rows =
                        ignore_rows.child(div().text_xs().text_color(colors.subtle).child(t_args(
                            cx,
                            "settings.ignore.hashes_more",
                            &[("n", &(ignore_rules.sha1.len() - 8).to_string())],
                        )));
                }
            }
            for (root, globs) in &ignore_rules.globs {
                let root_path = PathBuf::from(root);
                ignore_rows =
                    ignore_rows.child(div().truncate().text_xs().text_color(colors.fg).child(
                        t_args(
                            cx,
                            "settings.ignore.globs",
                            &[
                                ("name", &source_label(&root_path, source_aliases)),
                                ("n", &globs.len().to_string()),
                            ],
                        ),
                    ));
                for (index, glob) in globs.iter().take(12).enumerate() {
                    let this_restore = this.clone();
                    let restore_root = root_path.clone();
                    let restore_glob = glob.clone();
                    ignore_rows = ignore_rows.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(4.))
                            .bg(colors.sunken)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .child(glob.clone()),
                            )
                            .child(
                                Button::new(
                                    SharedString::from(format!(
                                        "restore-ignore-glob-{}-{index}",
                                        root_path.display()
                                    )),
                                    t(cx, "settings.common.restore"),
                                )
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let root = restore_root.clone();
                                    let glob = restore_glob.clone();
                                    let _ = this_restore.update(cx, |app, cx| {
                                        app.restore_ignored_glob(root, glob, cx);
                                    });
                                }),
                            ),
                    );
                }
                if globs.len() > 12 {
                    ignore_rows =
                        ignore_rows.child(div().text_xs().text_color(colors.subtle).child(t_args(
                            cx,
                            "settings.ignore.globs_more",
                            &[("n", &(globs.len() - 12).to_string())],
                        )));
                }
            }
            let this_restore_all = this.clone();
            let this_rescan = this.clone();
            ignore_rows = ignore_rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Button::new("restore-all-ignores", t(cx, "settings.ignore.restore_all"))
                            .size(ControlSize::Sm)
                            .on_click(move |_, _, cx| {
                                let _ = this_restore_all
                                    .update(cx, |app, cx| app.restore_all_ignores(cx));
                            }),
                    )
                    .child(
                        Button::new("ignores-rescan", t(cx, "settings.ignore.rescan"))
                            .size(ControlSize::Sm)
                            .icon(IconName::RefreshCw)
                            .on_click(move |_, _, cx| {
                                let _ = this_rescan.update(cx, |app, cx| {
                                    app.request_rescan(RescanOrigin::Library, cx)
                                });
                            }),
                    ),
            );
        }
        let ignore_section = card(colors)
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings.section.ignore")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted)
                    .child(t(cx, "settings.ignore.desc")),
            )
            .child(ignore_rows);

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
                                    .child(crate::localization::t(cx, "settings.title")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .child(crate::localization::t(cx, "settings.subtitle")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(SPACE_2))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .child(crate::localization::t(cx, "settings.language")),
                            )
                            .child(
                                SegmentedControl::new(
                                    "settings-locale",
                                    crate::localization::current(cx),
                                )
                                .size(ControlSize::Sm)
                                .segment("zh-CN", "中文", None)
                                .segment("en-US", "English", None)
                                .on_change(move |value, _, cx| {
                                    let tag = value.to_string();
                                    let _ = this_locale.update(cx, |app, cx| {
                                        if let Err(error) = app
                                            .state
                                            .set_setting(crate::localization::LOCALE_SETTING, &tag)
                                        {
                                            let message = t_args(
                                                cx,
                                                "settings.notice.language_save_failed",
                                                &[("error", &error.to_string())],
                                            );
                                            push_toast(
                                                &app.toaster,
                                                cx,
                                                message,
                                                Severity::Warning,
                                            );
                                        }
                                        crate::localization::set_locale(&tag, cx);
                                    });
                                }),
                            )
                            .child(
                                Button::new(
                                    "settings-back",
                                    crate::localization::t(cx, "common.back_to_library"),
                                )
                                .on_click(move |_, _, cx| {
                                    let _ = this_back.update(cx, |app, cx| {
                                        app.screen = Screen::Library;
                                        cx.notify();
                                    });
                                }),
                            ),
                    ),
            )
            .children(banner)
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&self.settings_scroll)
                    .px(page_padding)
                    .py(px(SPACE_6))
                    .flex()
                    .flex_col()
                    .gap(px(SPACE_3))
                    .child(div().w(column_width).child(tag_section))
                    .child(div().w(column_width).child(sources_section))
                    .child(div().w(column_width).child(remote_section))
                    .child(div().w(column_width).child(protected_section))
                    .child(div().w(column_width).child(similar_section))
                    .child(div().w(column_width).child(data_section))
                    .child(div().w(column_width).child(backup_section))
                    .child(div().w(column_width).child(diagnostics_section))
                    .child(div().w(column_width).child(safety_section))
                    .child(div().w(column_width).child(shortcut_section))
                    .child(div().w(column_width).child(rules_section))
                    .child(div().w(column_width).child(scan_section))
                    .child(div().w(column_width).child(filter_section))
                    .child(div().w(column_width).child(ignore_section)),
            )
            .into_any_element()
    }
}
