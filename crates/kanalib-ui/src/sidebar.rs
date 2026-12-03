use crate::app::{KanalibApp, push_toast};
use crate::platform::*;
use crate::theme::*;
use crate::*;
use kanalib_core::model::{Collection, DuplicateNameError};

pub(crate) const SIDEBAR_MIN_WIDTH: f32 = 200.;
pub(crate) const SIDEBAR_MAX_WIDTH: f32 = 420.;
pub(crate) const SIDEBAR_DEFAULT_WIDTH: f32 = 260.;

/// 侧栏分区 id。注意：`collections` 是「智能集合」（`saved_searches` 表），
/// 手动相册用独立的 `albums`（`collections`/`collection_assets` 表），两者不可混用。
pub(crate) const SIDEBAR_SECTIONS: [&str; 8] = [
    "sources",
    "filters",
    "ratings",
    "groups",
    "tags",
    "collections",
    "albums",
    "organize",
];

/// F-070 方案 A：设置页分区导航，值为目录键；顺序与 `render_settings` 的 14 个 `*_section` 一致，
/// 下标同时用作 `ScrollHandle::scroll_to_top_of_item` 的锚点索引。
pub(crate) const SETTINGS_SECTIONS: [&str; 14] = [
    "sidebar.settings.section.tagging",
    "sidebar.settings.section.local_sources",
    "sidebar.settings.section.remote_sources",
    "sidebar.settings.section.protected_paths",
    "sidebar.settings.section.similar",
    "sidebar.settings.section.data",
    "sidebar.settings.section.backup",
    "sidebar.settings.section.diagnostics",
    "sidebar.settings.section.jobs",
    "sidebar.settings.section.input",
    "sidebar.settings.section.safety",
    "sidebar.settings.section.scan",
    "sidebar.settings.section.exclusions",
    "sidebar.settings.section.ignored",
];

/// 打标页分区导航；下标同时用作 `tagging_scroll.scroll_to_top_of_item` 的锚点。
pub(crate) const TAGGING_SECTIONS: [&str; 6] = [
    "sidebar.tagging.section.box_queue",
    "sidebar.tagging.section.pending",
    "sidebar.tagging.section.sources",
    "sidebar.tagging.section.box_reviews",
    "sidebar.tagging.section.local_queue",
    "sidebar.tagging.section.review",
];

/// F-070 方案 A：每个侧栏上下文各自的可折叠分区。
/// 标签/设置/去重上下文的分区由 S3/S4 补齐；在那之前返回空，不会误用资源管理器分区。
pub(crate) fn sidebar_sections(ctx: SidebarContext) -> &'static [&'static str] {
    match ctx {
        SidebarContext::Library => &SIDEBAR_SECTIONS[..],
        _ => &[],
    }
}

/// 从 settings JSON 的逗号分隔值还原折叠状态；只保留该上下文认识的分区，
/// 这样升级后旧 `ui.sidebar_collapsed` 只作用于图库上下文，不会污染新上下文。
pub(crate) fn parse_collapsed(value: Option<&str>, ctx: SidebarContext) -> HashSet<String> {
    value
        .map(|raw| {
            raw.split(',')
                .filter(|key| sidebar_sections(ctx).contains(key))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn serialize_collapsed(keys: &HashSet<String>) -> String {
    let mut keys = keys.iter().cloned().collect::<Vec<_>>();
    keys.sort();
    keys.join(",")
}

/// 组织对象的新建/重命名/删除弹窗；命名冲突由核心 `DuplicateNameError` 判定。
#[derive(Clone, Debug)]
pub(crate) enum OrgDialog {
    RenameSavedSearch { id: i64, name: String },
    NewAlbum,
    RenameAlbum { id: i64, name: String },
    DeleteAlbum { id: i64, name: String, count: usize },
}

/// 相册列表与「资产属于哪些相册」的只读缓存。
///
/// 侧栏/检查器每帧渲染都读它，只在 `shared.revision` 变化（增删资产、增删相册关系、
/// 重命名等）时才重新查库，避免每帧打开数据库。
pub(crate) struct AlbumCache {
    revision: u64,
    albums: Vec<Collection>,
    membership_revision: u64,
    membership: HashMap<PathBuf, Vec<Collection>>,
}

impl Default for AlbumCache {
    fn default() -> Self {
        Self {
            // `u64::MAX` 保证首帧就会加载一次。
            revision: u64::MAX,
            albums: Vec::new(),
            membership_revision: u64::MAX,
            membership: HashMap::new(),
        }
    }
}

/// 侧栏来源卡片的封面与日期跨度；扫描中不计算，扫描结束后按 `shared.revision` 刷新。
#[derive(Clone, Debug, Default)]
pub(crate) struct SourceCard {
    pub(crate) cover: Option<PathBuf>,
    pub(crate) first: u64,
    pub(crate) last: u64,
    cover_at: u64,
}

pub(crate) struct SourceCardCache {
    revision: u64,
    cards: HashMap<PathBuf, SourceCard>,
}

impl Default for SourceCardCache {
    fn default() -> Self {
        Self {
            revision: u64::MAX,
            cards: HashMap::new(),
        }
    }
}

pub(crate) fn canonicalize_org_name(name: &str) -> String {
    name.trim().to_string()
}

/// 同名冲突提示的旧文案；app.rs 保存集合仍调用，侧栏相册/集合改走 `sidebar.org.name_taken`。
/// 判定始终来自核心 `DuplicateNameError`，不看错误字符串。
pub(crate) fn duplicate_name_message(name: &str) -> String {
    if crate::localization::is_english() {
        format!(
            "The name “{}” is already in use; the existing entry was not overwritten. Choose another name.",
            name.trim()
        )
    } else {
        format!(
            "名称「{}」已被占用；未覆盖已有条目，请换一个名称",
            name.trim()
        )
    }
}

pub(crate) fn source_label(root: &Path, aliases: &HashMap<PathBuf, String>) -> String {
    aliases
        .get(root)
        .filter(|alias| !alias.trim().is_empty())
        .cloned()
        .or_else(|| {
            root.file_name()
                .map(|name| name.to_string_lossy().to_string())
        })
        .unwrap_or_else(|| root.display().to_string())
}

pub(crate) fn activity_item(
    target: ActivityTarget,
    icon: IconName,
    label: SharedString,
    active: bool,
    badge: usize,
    this: Entity<KanalibApp>,
    colors: UiColors,
) -> AnyElement {
    let this_click = this.clone();
    let item = div()
        .id(SharedString::from(format!("activity-{label}")))
        .tab_index(0)
        .focus(move |style| style.bg(colors.hover))
        .role(Role::Button)
        .aria_label(label.clone())
        // F-073 6.3：纯图标控件必须同时有可读名称与悬停提示。
        .tooltip(Tooltip::text(label))
        .relative()
        .w_full()
        .h(px(ACTIVITY_ITEM_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(if active { colors.fg } else { colors.muted })
        .hover(move |style| style.bg(colors.hover))
        .on_click(move |_, _, cx| {
            let _ = this_click.update(cx, |app, cx| match target {
                ActivityTarget::Library => {
                    app.screen = Screen::Library;
                    app.tag_return_pending = false;
                    app.dedup_confirm = None;
                    cx.notify();
                }
                ActivityTarget::Duplicates => {
                    app.open_dedup_mode(GroupKind::Exact, cx);
                }
                ActivityTarget::Tags => app.open_tag_manager(cx),
                ActivityTarget::Tagging => app.open_tagging(cx),
                ActivityTarget::Settings => app.open_settings(cx),
                ActivityTarget::Theme => app.toggle_theme(cx),
            });
        })
        .child(Icon::new(icon).size(IconSize::Lg).color(if active {
            colors.accent
        } else {
            colors.muted
        }))
        .children(active.then(|| {
            div()
                .absolute()
                .left_0()
                .top(px(SPACE_2))
                .bottom(px(SPACE_2))
                .w(px(SPACE_HALF))
                .rounded_full()
                .bg(colors.accent)
        }))
        .children((badge > 0).then(|| {
            div()
                .absolute()
                .top(px(3.))
                .right(px(3.))
                .min_w(px(15.))
                .h(px(15.))
                .px(px(3.))
                .rounded_full()
                .bg(colors.danger)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(white())
                .child(if badge > 99 {
                    "99+".to_string()
                } else {
                    badge.to_string()
                })
        }));
    item.into_any_element()
}

/// 分段导航行：统一整行宽度与高度，文字左对齐；避免 Button 按内容宽度居中。
fn section_nav_row(
    id: SharedString,
    label: SharedString,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    colors: UiColors,
) -> AnyElement {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tab_index(0)
        .w_full()
        .h(px(ROW_SM))
        .px(px(SPACE_1_5))
        .flex()
        .items_center()
        .gap(px(SPACE_1_5))
        .rounded(px(RADIUS_SM))
        .text_xs()
        .text_color(colors.muted)
        .cursor_pointer()
        .hover(move |style| style.bg(colors.hover))
        .on_click(on_click)
        .child(
            div()
                .flex_none()
                .w(px(2.))
                .h(px(12.))
                .rounded_full()
                .bg(colors.border_strong),
        )
        .child(div().flex_1().min_w(px(0.)).truncate().child(label))
        .into_any_element()
}

pub(crate) fn source_row(
    id: SharedString,
    root: PathBuf,
    label: String,
    count: usize,
    active: bool,
    status: Option<SourceScanStatus>,
    card: Option<SourceCard>,
    thumb_cache: Entity<ThumbCache>,
    this: Entity<KanalibApp>,
    colors: UiColors,
    cx: &App,
) -> impl IntoElement {
    let filter = Filter::Source(root.clone());
    let this_click = this.clone();
    let this_right = this.clone();
    let root_right = root.clone();
    let path = root.display().to_string();
    let (status_text, status_color, show_status_text) = match &status {
        Some(status) if !status.online => (
            crate::localization::t(cx, "sidebar.source.offline"),
            colors.danger,
            true,
        ),
        Some(status) if status.error.is_some() => (
            crate::localization::t(cx, "sidebar.source.error"),
            colors.warning,
            true,
        ),
        Some(_) => (
            crate::localization::t(cx, "sidebar.source.online"),
            colors.success,
            false,
        ),
        None => (SharedString::default(), colors.subtle, false),
    };
    let error = status
        .as_ref()
        .and_then(|status| status.error.as_ref())
        .map(|error| crate::localization::core_status(cx, error));
    let aria = match (status_text.is_empty(), error) {
        (true, _) => path.clone(),
        (false, Some(error)) => crate::localization::t_args(
            cx,
            "sidebar.source.aria_error",
            &[
                ("path", &path),
                ("text", status_text.as_ref()),
                ("error", error.as_ref()),
            ],
        )
        .to_string(),
        (false, None) => crate::localization::t_args(
            cx,
            "sidebar.source.aria_status",
            &[("path", &path), ("text", status_text.as_ref())],
        )
        .to_string(),
    };
    let aria = format!("{aria} · {count}");
    let cover: AnyElement = match card.as_ref().and_then(|card| card.cover.clone()) {
        Some(thumb) => img(thumb)
            .image_cache(&thumb_cache)
            .size_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::ImageOff)
                    .size(IconSize::Sm)
                    .color(colors.subtle),
            )
            .into_any_element(),
    };
    let span = card.as_ref().and_then(|card| {
        if card.first == 0 && card.last == 0 {
            return None;
        }
        let first = crate::format::format_date(card.first);
        let last = crate::format::format_date(card.last);
        Some(if first == last {
            first
        } else {
            format!("{first} – {last}")
        })
    });
    let mut row = div()
        .id(id)
        .tab_index(0)
        .focus(move |style| style.bg(colors.hover))
        .role(Role::Button)
        .aria_label(aria)
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .py(px(6.))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |style| style.bg(colors.hover));
    if active {
        row = row.bg(colors.selection);
    }
    row.on_click(move |_, _, cx| {
        let _ = this_click.update(cx, |app, cx| {
            app.set_filter(filter.clone(), cx);
            app.dedup_confirm = None;
        });
    })
    .on_mouse_down(MouseButton::Right, move |event, window, cx| {
        window.prevent_default();
        let _ = this_right.update(cx, |app, cx| {
            app.source_menu_epoch = app.source_menu_epoch.wrapping_add(1);
            app.source_menu = Some(SourceMenuState {
                request: app.source_menu_epoch,
                root: root_right.clone(),
                position: event.position,
            });
            cx.notify();
        });
    })
    .child(
        div()
            .w(px(44.))
            .h(px(44.))
            .flex_none()
            .rounded(px(8.))
            .overflow_hidden()
            .bg(colors.sunken)
            .child(cover),
    )
    .child(
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_xs()
                            .text_color(colors.fg)
                            .child(label),
                    )
                    .children((!status_text.is_empty()).then(|| {
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .child(div().size(px(6.)).rounded_full().bg(status_color))
                            .children(show_status_text.then(|| {
                                div()
                                    .text_xs()
                                    .text_color(status_color)
                                    .child(status_text.clone())
                            }))
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(colors.subtle)
                            .child(count.to_string()),
                    )
                    .children(span.map(|span| {
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .text_xs()
                            .text_color(colors.subtle)
                            .child(format!("· {span}"))
                    })),
            ),
    )
}

pub(crate) fn source_menu(root: &Path, this: Entity<KanalibApp>, cx: &App) -> Menu {
    let rename_this = this.clone();
    let rename_root = root.to_path_buf();
    let remove_this = this.clone();
    let remove_root = root.to_path_buf();
    let reveal_root = root.to_path_buf();
    let rescan_this = this.clone();
    let rescan_root = root.to_path_buf();
    let remote = crate::format::is_remote_asset(root);
    Menu::new()
        .item(
            MenuItem::new(crate::localization::t(cx, "sidebar.menu.rename"))
                .icon(IconName::Pencil)
                .on_click(move |_, cx| {
                    let _ = rename_this.update(cx, |app, cx| {
                        app.open_source_rename(rename_root.clone(), cx);
                    });
                }),
        )
        .item(
            MenuItem::new(crate::localization::t(cx, "sidebar.source.rescan"))
                .icon(IconName::RefreshCw)
                .on_click(move |_, cx| {
                    let _ = rescan_this.update(cx, |app, cx| {
                        app.rescan_source(rescan_root.clone(), cx);
                    });
                }),
        )
        .item(
            MenuItem::new(crate::localization::t(cx, "sidebar.source.reveal"))
                .icon(IconName::FolderOpen)
                .disabled(remote)
                .disabled_reason(crate::localization::t(cx, "sidebar.source.reveal_remote"))
                .on_click(move |_, _| reveal_path(&reveal_root)),
        )
        .separator()
        .item(
            MenuItem::new(crate::localization::t(cx, "sidebar.source.remove"))
                .icon(IconName::Trash2)
                .on_click(move |_, cx| {
                    let _ = remove_this.update(cx, |app, cx| {
                        app.source_remove_confirm = Some(remove_root.clone());
                        cx.notify();
                    });
                }),
        )
}

pub(crate) fn filter_row(
    id: SharedString,
    label: String,
    count: usize,
    active: bool,
    filter: Filter,
    _state: Arc<AppState>,
    this: Entity<KanalibApp>,
    colors: UiColors,
) -> impl IntoElement {
    let mut row = div()
        .id(id)
        .tab_index(0)
        .focus(move |style| style.bg(colors.hover))
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .items_center()
        .justify_between()
        .px(px(8.))
        .py(px(5.))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |style| style.bg(colors.hover));
    if active {
        row = row.bg(colors.selection);
    }
    row.on_click(move |_, _, cx| {
        let _ = this.update(cx, |app, cx| {
            app.set_filter(filter.clone(), cx);
            app.dedup_confirm = None;
        });
    })
    .child(
        div()
            .flex_1()
            .min_w(px(0.))
            .truncate()
            .text_xs()
            .text_color(colors.fg)
            .child(label),
    )
    .child(
        div()
            .flex_none()
            .min_w(px(24.))
            .text_right()
            .text_xs()
            .text_color(if active { colors.accent } else { colors.subtle })
            .child(count.to_string()),
    )
}

fn tag_stat_chip(text: SharedString, colors: UiColors, tone: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .flex()
        .items_center()
        .px(px(SPACE_1_5))
        .py(px(1.))
        .rounded(px(999.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.sunken)
        .text_xs()
        .text_color(tone)
        .child(text)
}

pub(crate) fn dedup_row(
    id: SharedString,
    label: SharedString,
    count: String,
    active: bool,
    mode: GroupKind,
    this: Entity<KanalibApp>,
    colors: UiColors,
) -> impl IntoElement {
    let mut row = div()
        .id(id)
        .tab_index(0)
        .focus(move |style| style.bg(colors.hover))
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .items_center()
        .justify_between()
        .px(px(8.))
        .py(px(5.))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(move |style| style.bg(colors.hover));
    if active {
        row = row.bg(colors.selection);
    }
    row.on_click(move |_, _, cx| {
        let _ = this.update(cx, |app, cx| {
            if app.screen != Screen::Duplicates {
                app.open_dedup_mode(mode, cx);
            }
        });
    })
    .child(div().text_xs().text_color(colors.fg).child(label))
    .child(
        div()
            .text_xs()
            .text_color(if active { colors.accent } else { colors.subtle })
            .child(count),
    )
}

impl KanalibApp {
    /// 单来源重扫入口：右键菜单与设置页“重扫”按钮共用。
    pub(crate) fn rescan_source(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        match self.state.rescan_root(root.clone()) {
            Ok(()) => {
                self.settings_notice =
                    Some(crate::localization::t(cx, "sidebar.source.rescan_started").to_string());
            }
            Err(error) => {
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.source.rescan_failed",
                    &[("error", &format!("{error:#}"))],
                )
                .to_string();
                self.settings_notice = Some(message.clone());
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        self.source_menu = None;
        cx.notify();
    }

    pub(crate) fn remove_source(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        match self.state.remove_root(&root) {
            Ok(removed) => {
                self.source_remove_confirm = None;
                self.clear_multi_selection();
                self.auto_select_pending = true;
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.source.removed",
                    &[("removed", &removed.to_string())],
                );
                push_toast(&self.toaster, cx, message, Severity::Success);
            }
            Err(error) => {
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.source.remove_failed",
                    &[("error", &format!("{error:#}"))],
                );
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        cx.notify();
    }

    pub(crate) fn open_source_rename(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.source_rename = Some(root);
        self.source_rename_epoch = self.source_rename_epoch.wrapping_add(1);
        cx.notify();
    }

    pub(crate) fn apply_source_rename(&mut self, alias: &str, cx: &mut Context<Self>) {
        let Some(root) = self.source_rename.clone() else {
            return;
        };
        match self.state.set_source_alias(&root, alias) {
            Ok(()) => {
                self.source_rename = None;
                let message = if alias.trim().is_empty() {
                    crate::localization::t(cx, "sidebar.source.renamed_default")
                } else {
                    crate::localization::t_args(
                        cx,
                        "sidebar.source.renamed",
                        &[("name", alias.trim())],
                    )
                };
                push_toast(&self.toaster, cx, message, Severity::Success);
            }
            Err(error) => {
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.source.rename_failed",
                    &[("error", &format!("{error:#}"))],
                );
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        cx.notify();
    }

    pub(crate) fn set_sidebar_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let width = width.clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH);
        if (width - self.sidebar_width).abs() < 0.5 {
            return;
        }
        self.sidebar_width = width;
        self.anchor_scroll();
        let weak = cx.entity().downgrade();
        self.sidebar_persist_task = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = weak.update(cx, |app, cx| {
                app.persist_setting("ui.sidebar_width", format!("{:.0}", app.sidebar_width), cx);
            });
        }));
        cx.notify();
    }

    pub(crate) fn sidebar_section_open(&self, key: &str) -> bool {
        let ctx = SidebarContext::from_screen(self.screen);
        !self
            .sidebar_collapsed
            .get(&ctx)
            .is_some_and(|set| set.contains(key))
    }

    pub(crate) fn toggle_sidebar_section(&mut self, key: &str, cx: &mut Context<Self>) {
        let ctx = SidebarContext::from_screen(self.screen);
        let serialized = {
            let set = self.sidebar_collapsed.entry(ctx).or_default();
            if !set.remove(key) {
                set.insert(key.to_string());
            }
            serialize_collapsed(set)
        };
        self.persist_setting(ctx.persist_key(), serialized, cx);
        cx.notify();
    }

    pub(crate) fn collapse_sidebar_sections(&mut self, cx: &mut Context<Self>) {
        let ctx = SidebarContext::from_screen(self.screen);
        let serialized = {
            let set = self.sidebar_collapsed.entry(ctx).or_default();
            *set = sidebar_sections(ctx)
                .iter()
                .map(|key| key.to_string())
                .collect();
            serialize_collapsed(set)
        };
        self.persist_setting(ctx.persist_key(), serialized, cx);
        cx.notify();
    }

    pub(crate) fn set_show_sidebar(&mut self, show: bool, cx: &mut Context<Self>) {
        self.anchor_scroll();
        self.show_sidebar = show;
        self.persist_setting("ui.show_sidebar", show.to_string(), cx);
        self.focus_grid_pending = true;
        cx.notify();
    }

    pub(crate) fn sidebar_section_header(
        &self,
        key: &'static str,
        title: SharedString,
        count: Option<usize>,
        this: &Entity<Self>,
        colors: UiColors,
    ) -> AnyElement {
        let open = self.sidebar_section_open(key);
        let this = this.clone();
        div()
            .id(SharedString::from(format!("sidebar-section-{key}")))
            .tab_index(0)
            .focus(move |style| style.bg(colors.hover))
            .role(Role::Button)
            .aria_label(title.clone())
            .w_full()
            .min_w(px(0.))
            .h(px(ROW_SM))
            .px(px(SPACE_1_5))
            .flex()
            .items_center()
            .gap(px(SPACE_1))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .hover(move |style| style.bg(colors.hover))
            .on_click(move |_, _, cx| {
                let _ = this.update(cx, |app, cx| app.toggle_sidebar_section(key, cx));
            })
            .child(
                Icon::new(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(IconSize::Xs)
                .color(colors.subtle),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.subtle)
                    .child(title),
            )
            .children(count.filter(|count| *count > 0).map(|count| {
                div()
                    .flex_none()
                    .min_w(px(18.))
                    .text_right()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(count.to_string())
            }))
            .into_any_element()
    }

    pub(crate) fn render_sidebar(
        &self,
        this: &Entity<Self>,
        roots: &[PathBuf],
        source_aliases: &HashMap<PathBuf, String>,
        scanning: bool,
        filter: &Filter,
        counts: &Counts,
        screen: Screen,
        dedup_pending: usize,
        saved_searches: &[SavedSearch],
        blocked_tags: &HashSet<String>,
        tag_vocab: &[TagSummary],
        tag_search: &Entity<TextInput>,
        tag_query: &str,
        tag_manager_search: &Entity<TextInput>,
        search: &Entity<TextInput>,
        panel_width: f32,
        colors: UiColors,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let ctx = SidebarContext::from_screen(screen);
        let source_cards = if ctx == SidebarContext::Library {
            self.source_cards()
        } else {
            HashMap::new()
        };
        // F-070 方案 A：资源管理器侧栏 body 独立成一段；S3/S4 为其它上下文提供各自的 body。
        let library_body = || {
            let state = self.state.clone();
            let this_dedup = this.clone();
            let library = screen == Screen::Library;
            let mut body = div()
                .id("sidebar-body")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .px(px(SPACE_2))
                .pb(px(SPACE_3))
                .flex()
                .flex_col()
                .gap(px(SPACE_HALF));

            body = body.child(self.sidebar_section_header(
                "sources",
                crate::localization::t(cx, "sidebar.section.sources"),
                Some(roots.len()),
                this,
                colors,
            ));
            if self.sidebar_section_open("sources") {
                if roots.is_empty() {
                    let this_add = this.clone();
                    let this_remote = this.clone();
                    let remote_section = SETTINGS_SECTIONS
                        .iter()
                        .position(|key| *key == "sidebar.settings.section.remote_sources");
                    body = body.child(
                        div()
                            .id("sources-empty")
                            .mb(px(SPACE_1))
                            .p(px(SPACE_3))
                            .rounded(px(RADIUS_LG))
                            .border_1()
                            .border_color(colors.border)
                            .bg(colors.surface)
                            .flex()
                            .flex_col()
                            .gap(px(SPACE_1_5))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(SPACE_1_5))
                                    .child(
                                        Icon::new(IconName::FolderPlus)
                                            .size(IconSize::Sm)
                                            .color(colors.accent),
                                    )
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .truncate()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(colors.fg)
                                            .child(crate::localization::t(
                                                cx,
                                                "sidebar.sources.empty",
                                            )),
                                    ),
                            )
                            .child(
                                div().text_xs().text_color(colors.muted).child(
                                    crate::localization::t(cx, "sidebar.sources.empty_hint"),
                                ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(SPACE_1_5))
                                    .child(
                                        Button::new(
                                            "sources-empty-add",
                                            crate::localization::t(cx, "sidebar.sources.empty_add"),
                                        )
                                        .size(ControlSize::Sm)
                                        .icon(IconName::FolderOpen)
                                        .primary()
                                        .on_click(
                                            move |_, _, cx| {
                                                let _ = this_add
                                                    .update(cx, |app, cx| app.choose_folder(cx));
                                            },
                                        ),
                                    )
                                    .when_some(remote_section, |row, index| {
                                        row.child(
                                            Button::new(
                                                "sources-empty-remote",
                                                crate::localization::t(
                                                    cx,
                                                    "sidebar.sources.empty_remote",
                                                ),
                                            )
                                            .size(ControlSize::Sm)
                                            .variant(ButtonVariant::Ghost)
                                            .on_click(
                                                move |_, _, cx| {
                                                    let _ = this_remote.update(cx, |app, cx| {
                                                        app.open_settings(cx);
                                                        app.settings_scroll
                                                            .scroll_to_top_of_item(index);
                                                        cx.notify();
                                                    });
                                                },
                                            ),
                                        )
                                    }),
                            ),
                    );
                } else {
                    for root in roots {
                        let count = counts
                            .sources
                            .iter()
                            .find(|(path, _)| path == root)
                            .map(|(_, count)| *count)
                            .unwrap_or(0);
                        let status = self
                            .source_statuses
                            .iter()
                            .find(|status| &status.root == root)
                            .cloned();
                        body = body.child(source_row(
                            SharedString::from(format!("filter-source-{}", root.display())),
                            root.clone(),
                            source_label(root, source_aliases),
                            count,
                            library && filter == &Filter::Source(root.clone()),
                            status,
                            source_cards.get(root).cloned(),
                            self.thumb_cache.clone(),
                            this.clone(),
                            colors,
                            cx,
                        ));
                    }
                }
            }

            body = body.child(self.sidebar_section_header(
                "filters",
                crate::localization::t(cx, "sidebar.section.filters"),
                Some(counts.total),
                this,
                colors,
            ));
            if self.sidebar_section_open("filters") {
                body = body.child(filter_row(
                    SharedString::from("filter-all"),
                    crate::localization::t(cx, "sidebar.filter.all").to_string(),
                    counts.total,
                    library && *filter == Filter::All,
                    Filter::All,
                    state.clone(),
                    this.clone(),
                    colors,
                ));
                body = body.child(filter_row(
                    SharedString::from("filter-untagged"),
                    crate::localization::t(cx, "sidebar.filter.untagged").to_string(),
                    counts.untagged,
                    library && *filter == Filter::Untagged,
                    Filter::Untagged,
                    state.clone(),
                    this.clone(),
                    colors,
                ));
                body = body.child(filter_row(
                    SharedString::from("filter-favorites"),
                    crate::localization::t(cx, "sidebar.filter.favorites").to_string(),
                    counts.favorites,
                    library && *filter == Filter::Favorites,
                    Filter::Favorites,
                    state.clone(),
                    this.clone(),
                    colors,
                ));
                if counts.failed > 0 {
                    body = body.child(filter_row(
                        SharedString::from("filter-failed"),
                        crate::localization::t(cx, "sidebar.filter.failed").to_string(),
                        counts.failed,
                        library && filter == &Filter::Failed,
                        Filter::Failed,
                        state.clone(),
                        this.clone(),
                        colors,
                    ));
                }
                if counts.damaged > 0 {
                    body = body.child(filter_row(
                        SharedString::from("filter-damaged"),
                        crate::localization::t(cx, "sidebar.filter.damaged").to_string(),
                        counts.damaged,
                        library && filter == &Filter::Damaged,
                        Filter::Damaged,
                        state.clone(),
                        this.clone(),
                        colors,
                    ));
                }
            }

            if !counts.ratings.is_empty() {
                body = body.child(self.sidebar_section_header(
                    "ratings",
                    crate::localization::t(cx, "sidebar.section.ratings"),
                    Some(counts.ratings.len()),
                    this,
                    colors,
                ));
                if self.sidebar_section_open("ratings") {
                    for (rating, count) in counts.ratings.iter() {
                        body = body.child(filter_row(
                            SharedString::from(format!("filter-rating-{rating}")),
                            crate::localization::t_args(
                                cx,
                                "sidebar.filter.rating",
                                &[("rating", rating)],
                            )
                            .to_string(),
                            *count,
                            library && filter == &Filter::Rating(rating.clone()),
                            Filter::Rating(rating.clone()),
                            state.clone(),
                            this.clone(),
                            colors,
                        ));
                    }
                }
            }

            if !counts.groups.is_empty() {
                body = body.child(self.sidebar_section_header(
                    "groups",
                    crate::localization::t(cx, "sidebar.section.groups"),
                    Some(counts.groups.len()),
                    this,
                    colors,
                ));
                if self.sidebar_section_open("groups") {
                    for (group, count) in counts.groups.iter() {
                        body = body.child(filter_row(
                            SharedString::from(format!("filter-group-{group}")),
                            crate::localization::localize_group_name(cx, group),
                            *count,
                            library && filter == &Filter::Group(group.clone()),
                            Filter::Group(group.clone()),
                            state.clone(),
                            this.clone(),
                            colors,
                        ));
                    }
                }
            }

            // F-070：标签页打开时侧栏不再渲染第二套标签搜索/分类；标签管理入口统一由活动栏提供。
            if screen != Screen::Tags {
                let used_tag_count = tag_vocab
                    .iter()
                    .filter(|tag| tag.count > 0 && !blocked_tags.contains(&tag.name))
                    .count();
                let blocked_tag_count = tag_vocab
                    .iter()
                    .filter(|tag| blocked_tags.contains(&tag.name))
                    .count();
                let this_tag_sort = this.clone();
                let this_tag_manage = this.clone();
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .rounded(px(RADIUS_SM))
                        .hover(move |row| row.bg(colors.hover))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .child(self.sidebar_section_header(
                                    "tags",
                                    crate::localization::t(cx, "sidebar.section.tags"),
                                    Some(used_tag_count),
                                    this,
                                    colors,
                                )),
                        )
                        .child(
                            IconButton::new("tag-pane-sort", IconName::ArrowDownUp)
                                .size(ControlSize::Sm)
                                .tooltip(if self.tag_pane_sort_name {
                                    crate::localization::t(cx, "sidebar.tags.sort_usage")
                                } else {
                                    crate::localization::t(cx, "sidebar.tags.sort_name")
                                })
                                .on_click(move |_, _, cx| {
                                    let _ = this_tag_sort.update(cx, |app, cx| {
                                        app.tag_pane_sort_name = !app.tag_pane_sort_name;
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            IconButton::new("tag-pane-manage", IconName::SlidersHorizontal)
                                .size(ControlSize::Sm)
                                .tooltip(crate::localization::t(cx, "sidebar.tags.manage"))
                                .on_click(move |_, _, cx| {
                                    let _ = this_tag_manage.update(cx, |app, cx| {
                                        app.open_tag_manager(cx);
                                    });
                                }),
                        ),
                );
                body = body.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(SPACE_1))
                        .pb(px(SPACE_1))
                        .child(tag_stat_chip(
                            crate::localization::t_args(
                                cx,
                                "sidebar.tags.summary_used",
                                &[("n", &used_tag_count.to_string())],
                            ),
                            colors,
                            if used_tag_count > 0 {
                                colors.fg
                            } else {
                                colors.subtle
                            },
                        ))
                        .child(tag_stat_chip(
                            crate::localization::t_args(
                                cx,
                                "sidebar.tags.summary_total",
                                &[("n", &tag_vocab.len().to_string())],
                            ),
                            colors,
                            colors.muted,
                        ))
                        .when(blocked_tag_count > 0, |row| {
                            row.child(tag_stat_chip(
                                crate::localization::t_args(
                                    cx,
                                    "sidebar.tags.summary_blocked",
                                    &[("n", &blocked_tag_count.to_string())],
                                ),
                                colors,
                                colors.danger,
                            ))
                        }),
                );
                if self.sidebar_section_open("tags") {
                    body = body.child(
                        div()
                            .w_full()
                            .pb(px(4.))
                            .child(Input::new(tag_search).clearable().least(
                                crate::localization::t(cx, "sidebar.tags.search_placeholder"),
                            )),
                    );
                    let mut category_grid = div().flex().flex_col().gap(px(3.)).pb(px(4.));
                    let mut category_row = div().flex().gap(px(3.));
                    for (index, (key, label)) in [
                        (
                            "general",
                            crate::localization::t(cx, "sidebar.tags.category.general"),
                        ),
                        (
                            "character",
                            crate::localization::t(cx, "sidebar.tags.category.character"),
                        ),
                        (
                            "copyright",
                            crate::localization::t(cx, "sidebar.tags.category.copyright"),
                        ),
                        (
                            "style",
                            crate::localization::t(cx, "sidebar.tags.category.style"),
                        ),
                        (
                            "meta",
                            crate::localization::t(cx, "sidebar.tags.category.meta"),
                        ),
                        (
                            "manual",
                            crate::localization::t(cx, "sidebar.tags.category.manual"),
                        ),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if index > 0 && index % 3 == 0 {
                            category_grid = category_grid.child(category_row);
                            category_row = div().flex().gap(px(3.));
                        }
                        let this = this.clone();
                        let active = self.tag_pane_category == key;
                        category_row = category_row.child(
                            div()
                                .id(SharedString::from(format!("tag-category-{key}")))
                                .flex_1()
                                .min_w(px(0.))
                                .px(px(6.))
                                .py(px(2.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(RADIUS_SM))
                                .text_xs()
                                .truncate()
                                .cursor_pointer()
                                .text_color(if active { colors.fg } else { colors.muted })
                                .when(active, |chip| chip.bg(colors.selection))
                                .hover(move |chip| chip.bg(colors.hover))
                                .on_click(move |_, _, cx| {
                                    let _ = this.update(cx, |app, cx| {
                                        app.tag_pane_category = key.to_string();
                                        app.tag_pane_expanded = false;
                                        cx.notify();
                                    });
                                })
                                .child(label),
                        );
                    }
                    body = body.child(category_grid.child(category_row));

                    let needle = tag_query.trim().to_lowercase();
                    let mut pane_tags = tag_vocab
                        .iter()
                        .filter(|tag| {
                            tag.count > 0
                                && tag.category == self.tag_pane_category
                                && !blocked_tags.contains(&tag.name)
                                && (needle.is_empty() || tag.name.to_lowercase().contains(&needle))
                        })
                        .collect::<Vec<_>>();
                    if self.tag_pane_sort_name {
                        pane_tags.sort_by(|a, b| a.name.cmp(&b.name));
                    } else {
                        pane_tags.sort_by(|a, b| {
                            b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name))
                        });
                    }
                    let total = pane_tags.len();
                    let limit = if self.tag_pane_expanded { 200 } else { 10 };
                    pane_tags.truncate(limit);
                    if pane_tags.is_empty() {
                        body = body.child(
                            div()
                                .px(px(8.))
                                .pb(px(4.))
                                .text_xs()
                                .text_color(colors.subtle)
                                .child(if needle.is_empty() {
                                    crate::localization::t(cx, "sidebar.tags.empty_category")
                                } else {
                                    crate::localization::t(cx, "sidebar.tags.empty_search")
                                }),
                        );
                    }
                    for tag in pane_tags {
                        let name = tag.name.clone();
                        let display_name = name.clone();
                        let count = tag.count;
                        let active = library && filter == &Filter::Tag(name.clone());
                        let this_click = this.clone();
                        let search_click = search.clone();
                        let mut row = div()
                            .id(SharedString::from(format!("filter-tag-{name}")))
                            .tab_index(0)
                            .focus(move |style| style.bg(colors.hover))
                            .role(Role::Button)
                            .aria_label(SharedString::from(format!("#{name}")))
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(8.))
                            .py(px(5.))
                            .rounded(px(RADIUS_SM))
                            .cursor_pointer()
                            .hover(move |row| row.bg(colors.hover));
                        if active {
                            row = row.bg(colors.selection);
                        }
                        body = body.child(
                            row.on_click(move |event, _, cx| {
                                let modifiers = match event {
                                    ClickEvent::Mouse(event) => event.down.modifiers,
                                    ClickEvent::Keyboard(_) | ClickEvent::Touch(_) => {
                                        Modifiers::default()
                                    }
                                };
                                if modifiers.secondary(cx) || modifiers.shift {
                                    let current = search_click.read(cx).text().to_string();
                                    let next = if current.trim().is_empty() {
                                        format!("tag:{name}")
                                    } else {
                                        format!("{current} tag:{name}")
                                    };
                                    search_click.update(cx, |input, cx| input.set_text(next, cx));
                                    let _ = this_click.update(cx, |app, cx| {
                                        app.screen = Screen::Library;
                                        app.tag_return_pending = false;
                                        app.dedup_confirm = None;
                                        cx.notify();
                                    });
                                } else {
                                    let tag = name.clone();
                                    let _ = this_click.update(cx, |app, cx| {
                                        app.set_filter(Filter::Tag(tag), cx);
                                        app.dedup_confirm = None;
                                    });
                                }
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_xs()
                                    .text_color(colors.fg)
                                    .child(format!("#{display_name}")),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_xs()
                                    .text_color(colors.subtle)
                                    .child(count.to_string()),
                            ),
                        );
                    }
                    if total > limit {
                        let this_more = this.clone();
                        body = body.child(
                            div().pb(px(4.)).child(
                                Button::new(
                                    "tag-pane-more",
                                    if self.tag_pane_expanded {
                                        crate::localization::t(cx, "sidebar.tags.collapse")
                                    } else {
                                        crate::localization::t_args(
                                            cx,
                                            "sidebar.tags.more",
                                            &[("n", &total.to_string())],
                                        )
                                    },
                                )
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let _ = this_more.update(cx, |app, cx| {
                                        app.tag_pane_expanded = !app.tag_pane_expanded;
                                        cx.notify();
                                    });
                                }),
                            ),
                        );
                    }
                }
            }

            let this_save_search = this.clone();
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .rounded(px(RADIUS_SM))
                    .hover(move |row| row.bg(colors.hover))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(self.sidebar_section_header(
                                "collections",
                                crate::localization::t(cx, "sidebar.section.collections"),
                                Some(saved_searches.len()),
                                this,
                                colors,
                            )),
                    )
                    .child(
                        IconButton::new("save-saved-search", IconName::Plus)
                            .size(ControlSize::Sm)
                            .tooltip(crate::localization::t(cx, "sidebar.collections.save"))
                            .on_click(move |_, _, cx| {
                                let _ = this_save_search.update(cx, |app, cx| {
                                    app.save_search_open = true;
                                    app.focus_grid_pending = false;
                                    cx.notify();
                                });
                            }),
                    ),
            );
            if self.sidebar_section_open("collections") {
                if saved_searches.is_empty() {
                    body = body.child(
                        div()
                            .px(px(8.))
                            .pb(px(4.))
                            .text_xs()
                            .text_color(colors.subtle)
                            .child(crate::localization::t(cx, "sidebar.collections.empty")),
                    );
                } else {
                    for saved in saved_searches {
                        body = body.child(self.saved_search_row(saved, search, this, colors, cx));
                    }
                }
            }

            // 手动相册：独立分区 id `albums`，与上面的智能集合（`collections`）是两套概念。
            let albums = self.albums_snapshot();
            let selected_count = self.selected_count();
            let this_new_album = this.clone();
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .rounded(px(RADIUS_SM))
                    .hover(move |row| row.bg(colors.hover))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(self.sidebar_section_header(
                                "albums",
                                crate::localization::t(cx, "sidebar.section.albums"),
                                Some(albums.len()),
                                this,
                                colors,
                            )),
                    )
                    .child(
                        IconButton::new("new-album", IconName::FolderPlus)
                            .size(ControlSize::Sm)
                            .tooltip(crate::localization::t(cx, "sidebar.albums.new"))
                            .on_click(move |_, _, cx| {
                                let _ = this_new_album.update(cx, |app, cx| {
                                    app.open_org_dialog(OrgDialog::NewAlbum, cx);
                                });
                            }),
                    ),
            );
            if self.sidebar_section_open("albums") {
                if albums.is_empty() {
                    body = body.child(
                        div()
                            .px(px(8.))
                            .pb(px(4.))
                            .text_xs()
                            .text_color(colors.subtle)
                            .child(crate::localization::t(cx, "sidebar.albums.empty")),
                    );
                } else {
                    for album in &albums {
                        body = body.child(self.album_row(album, selected_count, this, colors, cx));
                    }
                }
            }

            body = body.child(self.sidebar_section_header(
                "organize",
                crate::localization::t(cx, "sidebar.section.organize"),
                Some(dedup_pending),
                this,
                colors,
            ));
            if self.sidebar_section_open("organize") {
                body = body.child(dedup_row(
                    SharedString::from("dedup-entry"),
                    crate::localization::t(cx, "nav.duplicates"),
                    dedup_pending.to_string(),
                    screen == Screen::Duplicates,
                    GroupKind::Exact,
                    this_dedup,
                    colors,
                ));
            }
            body.into_any_element()
        };
        // F-070 方案 A：标签页的上下文侧栏接管搜索/筛选/排序，页内只留列表。
        let tags_body = || {
            let total = self.tag_list.len();
            let (unused, low_frequency, auto_only) =
                crate::tags::tag_manager_counts(&self.tag_list);
            let blocked_count = self
                .tag_list
                .iter()
                .filter(|tag| blocked_tags.contains(&tag.name))
                .count();
            let mut nav = div()
                .id("sidebar-body")
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap(px(SPACE_2))
                .px(px(SPACE_2))
                .py(px(SPACE_2))
                .child(
                    div().w_full().child(
                        Input::new(tag_manager_search)
                            .clearable()
                            .least(crate::localization::t(cx, "sidebar.tags_nav.search")),
                    ),
                )
                .child(div().text_xs().text_color(colors.subtle).child(
                    crate::localization::t_args(
                        cx,
                        "sidebar.tags_nav.summary",
                        &[
                            ("total", &total.to_string()),
                            ("unused", &unused.to_string()),
                            ("low_frequency", &low_frequency.to_string()),
                            ("auto_only", &auto_only.to_string()),
                            ("blocked", &blocked_count.to_string()),
                        ],
                    ),
                ));
            for filter in crate::tags::TagManagerFilter::ALL {
                let count = match filter {
                    crate::tags::TagManagerFilter::All => total,
                    crate::tags::TagManagerFilter::Unused => unused,
                    crate::tags::TagManagerFilter::LowFrequency => low_frequency,
                    crate::tags::TagManagerFilter::AutoOnly => auto_only,
                };
                let this = this.clone();
                let active = self.tag_manager_filter == filter;
                nav = nav.child(crate::components::filter_chip(
                    SharedString::from(format!("sidebar-tag-filter-{}", filter.slug())),
                    format!("{} {}", filter.label(cx), count),
                    active,
                    move |_, _, cx| {
                        let _ = this.update(cx, |app, cx| {
                            app.tag_manager_filter = filter;
                            app.tag_scroll.scroll_to_item(0, ScrollStrategy::Top);
                            cx.notify();
                        });
                    },
                ));
            }
            let mut sort_menu = Menu::new();
            for sort in crate::tags::TagManagerSort::ALL {
                let this = this.clone();
                sort_menu = sort_menu.item(
                    MenuItem::radio(sort.label(cx), self.tag_manager_sort == sort).on_click(
                        move |_, cx| {
                            let _ = this.update(cx, |app, cx| {
                                app.tag_manager_sort = sort;
                                app.tag_scroll.scroll_to_item(0, ScrollStrategy::Top);
                                cx.notify();
                            });
                        },
                    ),
                );
            }
            nav.child(
                div()
                    .text_xs()
                    .text_color(colors.subtle)
                    .child(crate::localization::t(cx, "sidebar.tags_nav.note")),
            )
            .child(
                DropdownMenu::new(
                    "sidebar-tag-sort",
                    crate::localization::t(cx, "sidebar.tags_nav.sort"),
                    sort_menu,
                )
                .icon(IconName::ArrowDownUp)
                .variant(ButtonVariant::Ghost),
            )
            .into_any_element()
        };
        let settings_body = || {
            let mut nav = div()
                .id("sidebar-body")
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap(px(SPACE_1))
                .px(px(SPACE_2))
                .py(px(SPACE_2))
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.subtle)
                        .child(crate::localization::t(cx, "sidebar.settings.nav")),
                );
            for (index, label) in SETTINGS_SECTIONS.iter().enumerate() {
                let this = this.clone();
                nav = nav.child(section_nav_row(
                    SharedString::from(format!("settings-nav-{index}")),
                    crate::localization::t(cx, *label),
                    move |_, _, cx| {
                        let _ = this.update(cx, |app, cx| {
                            app.settings_scroll.scroll_to_top_of_item(index);
                            cx.notify();
                        });
                    },
                    colors,
                ));
            }
            nav.into_any_element()
        };
        let tagging_body = || {
            let mut nav = div()
                .id("sidebar-body")
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap(px(SPACE_1))
                .px(px(SPACE_2))
                .py(px(SPACE_2))
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.subtle)
                        .child(crate::localization::t(cx, "sidebar.tagging.nav")),
                );
            for (index, label) in TAGGING_SECTIONS.iter().enumerate() {
                let this = this.clone();
                nav = nav.child(section_nav_row(
                    SharedString::from(format!("tagging-nav-{index}")),
                    crate::localization::t(cx, *label),
                    move |_, _, cx| {
                        let _ = this.update(cx, |app, cx| {
                            app.tagging_scroll.scroll_to_top_of_item(index);
                            cx.notify();
                        });
                    },
                    colors,
                ));
            }
            nav.into_any_element()
        };
        let dedup_body = || {
            let this_exact = this.clone();
            let this_similar = this.clone();
            let similar = self.dedup_mode == GroupKind::Similar;
            div()
                .id("sidebar-body")
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap(px(SPACE_2))
                .px(px(SPACE_2))
                .py(px(SPACE_2))
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.subtle)
                        .child(crate::localization::t(cx, "sidebar.dedup.mode")),
                )
                .child(
                    Button::new(
                        "sidebar-dedup-exact",
                        crate::localization::t(cx, "sidebar.dedup.exact"),
                    )
                    .size(ControlSize::Sm)
                    .variant(if similar {
                        ButtonVariant::Ghost
                    } else {
                        ButtonVariant::Primary
                    })
                    .on_click(move |_, _, cx| {
                        let _ = this_exact
                            .update(cx, |app, cx| app.open_dedup_mode(GroupKind::Exact, cx));
                    }),
                )
                .child(
                    Button::new(
                        "sidebar-dedup-similar",
                        crate::localization::t(cx, "sidebar.dedup.similar"),
                    )
                    .size(ControlSize::Sm)
                    .variant(if similar {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Ghost
                    })
                    .on_click(move |_, _, cx| {
                        let _ = this_similar
                            .update(cx, |app, cx| app.open_dedup_mode(GroupKind::Similar, cx));
                    }),
                )
                .child(div().text_xs().text_color(colors.subtle).child(
                    crate::localization::t_args(
                        cx,
                        "sidebar.dedup.pending",
                        &[("n", &dedup_pending.to_string())],
                    ),
                ))
                .into_any_element()
        };
        let body: AnyElement = match ctx {
            SidebarContext::Library => library_body(),
            SidebarContext::Tags => tags_body(),
            SidebarContext::Tagging => tagging_body(),
            SidebarContext::Settings => settings_body(),
            SidebarContext::Duplicates => dedup_body(),
        };

        let screen_title = match screen {
            Screen::Similar => crate::localization::t(cx, "page.similar"),
            Screen::Compare => crate::localization::t(cx, "page.compare"),
            _ => match ctx {
                SidebarContext::Library => crate::localization::t(cx, "sidebar.explorer"),
                SidebarContext::Tags => crate::localization::t(cx, "sidebar.tags_nav"),
                SidebarContext::Tagging => crate::localization::t(cx, "sidebar.tagging"),
                SidebarContext::Settings => crate::localization::t(cx, "sidebar.settings"),
                SidebarContext::Duplicates => crate::localization::t(cx, "sidebar.duplicates"),
            },
        };

        let this_choose = this.clone();
        let this_header_add = this.clone();
        let this_rescan = this.clone();
        let this_stop = this.clone();
        let this_retry = this.clone();
        let this_collapse = this.clone();
        let this_library = this.clone();
        let mut more_menu = Menu::new();
        if ctx == SidebarContext::Library {
            more_menu = more_menu
                .item(
                    MenuItem::new(crate::localization::t(cx, "sidebar.more.add_folder"))
                        .icon(IconName::FolderOpen)
                        .on_click(move |_, cx| {
                            let _ = this_choose.update(cx, |app, cx| app.choose_folder(cx));
                        }),
                )
                .item(
                    MenuItem::new(crate::localization::t(cx, "sidebar.more.rescan"))
                        .icon(IconName::RefreshCw)
                        .on_click(move |_, cx| {
                            let _ = this_rescan.update(cx, |app, cx| app.rescan(cx));
                        }),
                );
            if scanning {
                more_menu = more_menu.item(
                    MenuItem::new(crate::localization::t(cx, "sidebar.more.stop_scan"))
                        .icon(IconName::Square)
                        .on_click(move |_, cx| {
                            let _ = this_stop.update(cx, |app, cx| {
                                app.state.stop();
                                cx.notify();
                            });
                        }),
                );
            }
            if counts.failed > 0 {
                more_menu = more_menu.item(
                    MenuItem::new(crate::localization::t(cx, "sidebar.more.retry_failed"))
                        .icon(IconName::RotateCcw)
                        .on_click(move |_, cx| {
                            let _ = this_retry.update(cx, |app, cx| app.retry_failed(cx));
                        }),
                );
            }
            more_menu = more_menu.separator().item(
                MenuItem::new(crate::localization::t(cx, "sidebar.more.collapse_all"))
                    .icon(IconName::ChevronsUpDown)
                    .on_click(move |_, cx| {
                        let _ =
                            this_collapse.update(cx, |app, cx| app.collapse_sidebar_sections(cx));
                    }),
            );
        } else {
            // F-070 方案 A：上下文侧栏没有资源管理器分区，溢出菜单只保留返回图库。
            more_menu = more_menu.item(
                MenuItem::new(crate::localization::t(cx, "common.back_to_library"))
                    .icon(IconName::Library)
                    .on_click(move |_, cx| {
                        let _ = this_library.update(cx, |app, cx| {
                            app.screen = Screen::Library;
                            cx.notify();
                        });
                    }),
            );
        }

        let panel = div()
            .relative()
            .w(px(panel_width))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            // chrome 退后：侧栏与窗口同底，只有内容卡片使用更亮的 surface。
            .bg(colors.bg)
            .border_r_1()
            .border_color(colors.border)
            .child(
                div()
                    .h(px(ROW_MD))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(screen_title),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(SPACE_HALF))
                            .children((ctx == SidebarContext::Library).then(|| {
                                IconButton::new("sidebar-add-folder", IconName::FolderPlus)
                                    .size(ControlSize::Sm)
                                    .tooltip(crate::localization::t(cx, "sidebar.more.add_folder"))
                                    .on_click(move |_, _, cx| {
                                        let _ = this_header_add
                                            .update(cx, |app, cx| app.choose_folder(cx));
                                    })
                            }))
                            .child(
                                OverflowMenu::new("sidebar-more", more_menu)
                                    .tooltip(crate::localization::t(cx, "sidebar.more.tooltip")),
                            ),
                    ),
            )
            .child(body)
            .child(
                div()
                    .id("sidebar-resize")
                    .aria_label(crate::localization::t(cx, "sidebar.resize"))
                    .absolute()
                    .right(px(-3.))
                    .top_0()
                    .bottom_0()
                    .w(px(6.))
                    .cursor_ew_resize()
                    .hover(move |style| style.bg(colors.accent)),
            )
            .child(
                canvas(|_, _, _| {}, {
                    let this = this.clone();
                    move |_, _, window, _| {
                        let pressed = this.clone();
                        let panel_right = ACTIVITY_BAR_WIDTH + panel_width;
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture
                                || event.button != MouseButton::Left
                                || event.position.y.as_f32() < TITLEBAR_HEIGHT
                                || (event.position.x.as_f32() - panel_right).abs() > 4.
                            {
                                return;
                            }
                            cx.stop_propagation();
                            let _ = pressed.update(cx, |app, cx| {
                                app.sidebar_resizing = true;
                                cx.notify();
                            });
                        });
                        let moved = this.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            if !moved.read(cx).sidebar_resizing {
                                return;
                            }
                            let width = event.position.x.as_f32() - ACTIVITY_BAR_WIDTH;
                            let _ = moved.update(cx, |app, cx| app.set_sidebar_width(width, cx));
                        });
                        let lifted = this.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let _ = lifted.update(cx, |app, cx| {
                                if app.sidebar_resizing {
                                    app.sidebar_resizing = false;
                                    app.persist_setting(
                                        "ui.sidebar_width",
                                        format!("{:.0}", app.sidebar_width),
                                        cx,
                                    );
                                    cx.notify();
                                }
                            });
                        });
                    }
                })
                .absolute()
                .top_0()
                .left_0()
                .w(px(1.))
                .h(px(1.)),
            );

        let this_library = this.clone();
        let this_duplicates = this.clone();
        let this_tags = this.clone();
        let this_tagging = this.clone();
        let this_settings = this.clone();
        let this_theme = this.clone();
        let library_badge = counts.failed;
        let review_badge = self.tag_reviews.len();
        let activity = div()
            .id("activity-bar")
            .role(Role::Toolbar)
            .aria_label(crate::localization::t(cx, "sidebar.activity"))
            .w(px(ACTIVITY_BAR_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .py(px(SPACE_1_5))
            .bg(colors.bg)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(SPACE_HALF))
                    .child(activity_item(
                        ActivityTarget::Library,
                        IconName::Library,
                        crate::localization::t(cx, "nav.library"),
                        screen == Screen::Library,
                        library_badge,
                        this_library,
                        colors,
                    ))
                    .child(activity_item(
                        ActivityTarget::Duplicates,
                        IconName::Copy,
                        crate::localization::t(cx, "nav.duplicates"),
                        screen == Screen::Duplicates,
                        dedup_pending,
                        this_duplicates,
                        colors,
                    ))
                    .child(activity_item(
                        ActivityTarget::Tags,
                        IconName::Tag,
                        crate::localization::t(cx, "nav.tags"),
                        screen == Screen::Tags,
                        0,
                        this_tags,
                        colors,
                    ))
                    .child(activity_item(
                        ActivityTarget::Tagging,
                        IconName::Zap,
                        crate::localization::t(cx, "nav.tagging"),
                        screen == Screen::Tagging,
                        review_badge,
                        this_tagging,
                        colors,
                    )),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(SPACE_HALF))
                    .child(activity_item(
                        ActivityTarget::Theme,
                        if self.theme_dark {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        },
                        crate::localization::t(cx, "nav.theme"),
                        false,
                        0,
                        this_theme,
                        colors,
                    ))
                    .child(activity_item(
                        ActivityTarget::Settings,
                        IconName::Settings,
                        crate::localization::t(cx, "nav.settings"),
                        screen == Screen::Settings,
                        0,
                        this_settings,
                        colors,
                    )),
            );

        div()
            .flex_none()
            .h_full()
            .w(px(ACTIVITY_BAR_WIDTH + panel_width))
            .flex()
            .child(activity)
            .child(panel)
    }

    /// 当前选中数量；智能集合/相册的批量菜单用来显示将要作用的张数。
    pub(crate) fn selected_count(&self) -> usize {
        if !self.selection.is_empty() {
            return self.selection.len();
        }
        usize::from(self.state.shared.lock().unwrap().selected.is_some())
    }

    /// 来源封面卡片的数据：扫描中只显示数量/状态，扫描结束后按 revision 一次算全。
    pub(crate) fn source_cards(&self) -> HashMap<PathBuf, SourceCard> {
        let shared = self.state.shared.lock().unwrap();
        if shared.scanning {
            return HashMap::new();
        }
        let revision = shared.revision;
        let mut cache = self.source_card_cache.borrow_mut();
        if cache.revision != revision {
            let mut cards: HashMap<PathBuf, SourceCard> = HashMap::new();
            if let Ok(assets) = shared.assets.read() {
                for asset in assets.iter() {
                    let taken = asset.taken_or_modified();
                    let entry = cards.entry(asset.library_root.clone()).or_default();
                    if taken > 0 {
                        entry.first = if entry.first == 0 {
                            taken
                        } else {
                            entry.first.min(taken)
                        };
                        entry.last = entry.last.max(taken);
                    }
                    let thumb = asset.tile_thumb.clone().or_else(|| asset.thumb.clone());
                    if let Some(thumb) = thumb
                        && (entry.cover.is_none() || taken > entry.cover_at)
                    {
                        entry.cover = Some(thumb);
                        entry.cover_at = taken;
                    }
                }
            }
            cache.cards = cards;
            cache.revision = revision;
        }
        cache.cards.clone()
    }

    /// 相册列表快照：只在 `shared.revision` 变化时重查，避免每帧打开数据库。
    pub(crate) fn albums_snapshot(&self) -> Vec<Collection> {
        let revision = self.state.shared.lock().unwrap().revision;
        let mut cache = self.album_cache.borrow_mut();
        if cache.revision != revision {
            cache.revision = revision;
            match self.state.collections() {
                Ok(albums) => cache.albums = albums,
                Err(error) => log::warn!("load albums: {error:#}"),
            }
        }
        cache.albums.clone()
    }

    /// 某资产所属的相册（含计数）；同样按 revision 失效。
    pub(crate) fn asset_album_names(&self, path: &Path) -> Vec<Collection> {
        let revision = self.state.shared.lock().unwrap().revision;
        let mut cache = self.album_cache.borrow_mut();
        if cache.membership_revision != revision {
            cache.membership_revision = revision;
            cache.membership.clear();
        }
        if let Some(found) = cache.membership.get(path) {
            return found.clone();
        }
        let found = match self.state.asset_collections(path) {
            Ok(found) => found,
            Err(error) => {
                log::warn!("load asset albums: {error:#}");
                Vec::new()
            }
        };
        cache.membership.insert(path.to_path_buf(), found.clone());
        found
    }

    pub(crate) fn open_org_dialog(&mut self, dialog: OrgDialog, cx: &mut Context<Self>) {
        self.org_dialog = Some(dialog);
        self.org_dialog_epoch = self.org_dialog_epoch.wrapping_add(1);
        self.focus_grid_pending = false;
        cx.notify();
    }

    /// 智能集合行：点击名称应用集合（恢复筛选/搜索/排序/视图/窗格）；菜单提供更新、
    /// 重命名、置顶、上下移动与删除。
    fn saved_search_row(
        &self,
        saved: &SavedSearch,
        search: &Entity<TextInput>,
        this: &Entity<Self>,
        colors: UiColors,
        cx: &App,
    ) -> AnyElement {
        let id = saved.id;
        let name = saved.name.clone();
        let pinned = saved.pinned;
        let detail = if saved.query.is_empty() {
            crate::localization::filter_label(cx, &saved.filter)
        } else {
            format!(
                "{} · {}",
                crate::localization::filter_label(cx, &saved.filter),
                saved.query
            )
        };
        let saved_for_apply = saved.clone();
        let search_for_apply = search.clone();
        let this_apply = this.clone();

        let menu_update = this.clone();
        let menu_rename = this.clone();
        let menu_pin = this.clone();
        let menu_up = this.clone();
        let menu_down = this.clone();
        let menu_delete = this.clone();
        let rename_name = name.clone();
        let menu = Menu::new()
            .item(
                MenuItem::new(crate::localization::t(cx, "sidebar.collections.update"))
                    .icon(IconName::RefreshCw)
                    .on_click(move |_, cx| {
                        let _ = menu_update.update(cx, |app, cx| {
                            app.update_saved_search_from_current(id, cx);
                        });
                    }),
            )
            .item(
                MenuItem::new(crate::localization::t(cx, "sidebar.menu.rename"))
                    .icon(IconName::Pencil)
                    .on_click(move |_, cx| {
                        let dialog = OrgDialog::RenameSavedSearch {
                            id,
                            name: rename_name.clone(),
                        };
                        let _ = menu_rename.update(cx, |app, cx| app.open_org_dialog(dialog, cx));
                    }),
            )
            .item(
                MenuItem::new(if pinned {
                    crate::localization::t(cx, "sidebar.collections.unpin")
                } else {
                    crate::localization::t(cx, "sidebar.collections.pin")
                })
                .icon(IconName::Pin)
                .on_click(move |_, cx| {
                    let _ = menu_pin.update(cx, |app, cx| {
                        app.toggle_saved_search_pin(id, cx);
                    });
                }),
            )
            .separator()
            .item(
                MenuItem::new(crate::localization::t(cx, "sidebar.collections.move_up"))
                    .icon(IconName::ArrowUp)
                    .on_click(move |_, cx| {
                        let _ = menu_up.update(cx, |app, cx| {
                            app.move_saved_search(id, -1, cx);
                        });
                    }),
            )
            .item(
                MenuItem::new(crate::localization::t(cx, "sidebar.collections.move_down"))
                    .icon(IconName::ArrowDown)
                    .on_click(move |_, cx| {
                        let _ = menu_down.update(cx, |app, cx| {
                            app.move_saved_search(id, 1, cx);
                        });
                    }),
            )
            .separator()
            .item(
                MenuItem::new(crate::localization::t(cx, "sidebar.collections.delete"))
                    .icon(IconName::Trash2)
                    .on_click(move |_, cx| {
                        let _ = menu_delete.update(cx, |app, cx| {
                            app.delete_saved_search(id, cx);
                        });
                    }),
            );

        div()
            .id(SharedString::from(format!("saved-search-row-{id}")))
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(4.))
            .py(px(2.))
            .rounded(px(RADIUS_MD))
            .hover(move |style| style.bg(colors.hover))
            .child(
                div()
                    .id(SharedString::from(format!("saved-search-{id}")))
                    .tab_index(0)
                    .focus(move |style| style.bg(colors.hover))
                    .role(Role::Button)
                    .aria_label(name.clone())
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(4.))
                    .py(px(2.))
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let _ = this_apply.update(cx, |app, cx| {
                            app.apply_saved_search(&saved_for_apply, &search_for_apply, cx)
                        });
                    })
                    .children(pinned.then(|| {
                        Icon::new(IconName::Pin)
                            .size(IconSize::Xs)
                            .color(colors.accent)
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().truncate().text_xs().text_color(colors.fg).child(name))
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(colors.subtle)
                                    .child(detail),
                            ),
                    ),
            )
            .child(
                OverflowMenu::new(SharedString::from(format!("saved-search-menu-{id}")), menu)
                    .tooltip(crate::localization::t(cx, "sidebar.collections.manage")),
            )
            .into_any_element()
    }

    /// 相册行：显示名称与计数；菜单提供加入/移出选中、重命名与删除。
    fn album_row(
        &self,
        album: &Collection,
        selected_count: usize,
        this: &Entity<Self>,
        colors: UiColors,
        cx: &App,
    ) -> AnyElement {
        let id = album.id;
        let name = album.name.clone();
        let count = album.asset_count;
        let add = this.clone();
        let remove = this.clone();
        let rename = this.clone();
        let delete = this.clone();
        let rename_name = name.clone();
        let delete_name = name.clone();
        let menu = Menu::new()
            .item(
                MenuItem::new(crate::localization::t_args(
                    cx,
                    "sidebar.albums.add_selection",
                    &[("n", &selected_count.to_string())],
                ))
                .icon(IconName::FolderPlus)
                .disabled(selected_count == 0)
                .on_click(move |_, cx| {
                    let _ = add.update(cx, |app, cx| {
                        app.add_selection_to_album(id, cx);
                    });
                }),
            )
            .item(
                MenuItem::new(crate::localization::t_args(
                    cx,
                    "sidebar.albums.remove_selection",
                    &[("n", &selected_count.to_string())],
                ))
                .icon(IconName::FolderOpen)
                .disabled(selected_count == 0)
                .on_click(move |_, cx| {
                    let _ = remove.update(cx, |app, cx| {
                        app.remove_selection_from_album(id, cx);
                    });
                }),
            )
            .separator()
            .item(
                MenuItem::new(crate::localization::t(cx, "sidebar.menu.rename"))
                    .icon(IconName::Pencil)
                    .on_click(move |_, cx| {
                        let dialog = OrgDialog::RenameAlbum {
                            id,
                            name: rename_name.clone(),
                        };
                        let _ = rename.update(cx, |app, cx| app.open_org_dialog(dialog, cx));
                    }),
            )
            .item(
                MenuItem::new(crate::localization::t(cx, "sidebar.albums.delete"))
                    .icon(IconName::Trash2)
                    .on_click(move |_, cx| {
                        let dialog = OrgDialog::DeleteAlbum {
                            id,
                            name: delete_name.clone(),
                            count,
                        };
                        let _ = delete.update(cx, |app, cx| app.open_org_dialog(dialog, cx));
                    }),
            );

        div()
            .id(SharedString::from(format!("album-row-{id}")))
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(4.))
            .py(px(2.))
            .rounded(px(RADIUS_MD))
            .hover(move |style| style.bg(colors.hover))
            .child(
                div()
                    .id(SharedString::from(format!("album-{id}")))
                    .tab_index(0)
                    .focus(move |style| style.bg(colors.hover))
                    .role(Role::Button)
                    .aria_label(crate::localization::t_args(
                        cx,
                        "sidebar.albums.aria",
                        &[("name", &name)],
                    ))
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(4.))
                    .py(px(2.))
                    .child(
                        Icon::new(IconName::Folder)
                            .size(IconSize::Xs)
                            .color(colors.subtle),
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
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(colors.subtle)
                            .child(count.to_string()),
                    ),
            )
            .child(
                OverflowMenu::new(SharedString::from(format!("album-menu-{id}")), menu)
                    .tooltip(crate::localization::t(cx, "sidebar.albums.manage")),
            )
            .into_any_element()
    }

    /// 组织弹窗统一在 `app.rs` 的根节点挂载，避免被侧栏/检查器的滚动容器裁切。
    pub(crate) fn render_org_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        this: &Entity<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.org_dialog.clone()?;
        let epoch = self.org_dialog_epoch;
        let mut prompt = |title: SharedString,
                          placeholder: &'static str,
                          initial: String,
                          label: String,
                          submit_label: SharedString,
                          target: OrgDialog,
                          close: Entity<Self>,
                          submit: Entity<Self>,
                          cx: &mut Context<Self>| {
            let holder = window.use_keyed_state(
                SharedString::from(format!("kanalib-org-field-{epoch}")),
                cx,
                move |window, cx| {
                    let input =
                        cx.new(|cx| TextInput::new(window, cx).placeholder_key(placeholder));
                    if !initial.is_empty() {
                        input.update(cx, |input, cx| input.set_text(initial, cx));
                    }
                    input
                },
            );
            let field = holder.read(cx).clone();
            let empty_name = crate::localization::t(cx, "sidebar.org.name_required");
            PromptDialog::new(
                SharedString::from(format!("kanalib-org-dialog-{epoch}")),
                title,
                &field,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.org_dialog = None;
                        cx.notify();
                    });
                },
            )
            .label(label)
            .submit(submit_label)
            .check(move |text| {
                if canonicalize_org_name(text).is_empty() {
                    Err(empty_name.clone())
                } else {
                    Ok(())
                }
            })
            .on_submit(move |text, _, cx| {
                // PromptDialog 会先执行关闭回调，不能依赖 `self.org_dialog`，目标随闭包传入。
                let target = target.clone();
                let _ = submit.update(cx, |app, cx| app.submit_org_dialog(target, text, cx));
            })
            .into_any_element()
        };
        Some(match dialog.clone() {
            OrgDialog::RenameSavedSearch { name, .. } => prompt(
                crate::localization::t(cx, "sidebar.org.rename_saved_title"),
                "sidebar.org.saved_name",
                name,
                crate::localization::t(cx, "sidebar.org.rename_saved_note").to_string(),
                crate::localization::t(cx, "sidebar.org.save"),
                dialog,
                this.clone(),
                this.clone(),
                cx,
            ),
            OrgDialog::NewAlbum => prompt(
                crate::localization::t(cx, "sidebar.albums.new"),
                "sidebar.org.album_name",
                String::new(),
                crate::localization::t(cx, "sidebar.org.new_album_note").to_string(),
                crate::localization::t(cx, "sidebar.org.create"),
                dialog,
                this.clone(),
                this.clone(),
                cx,
            ),
            OrgDialog::RenameAlbum { name, .. } => prompt(
                crate::localization::t(cx, "sidebar.org.rename_album_title"),
                "sidebar.org.album_name",
                name,
                crate::localization::t(cx, "sidebar.org.rename_album_note").to_string(),
                crate::localization::t(cx, "sidebar.org.save"),
                dialog,
                this.clone(),
                this.clone(),
                cx,
            ),
            OrgDialog::DeleteAlbum { id, name, count } => {
                let close = this.clone();
                let confirm = this.clone();
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.org.delete_message",
                    &[("name", &name), ("count", &count.to_string())],
                );
                ConfirmDialog::new(
                    SharedString::from(format!("kanalib-delete-album-{epoch}")),
                    crate::localization::t(cx, "sidebar.org.delete_title"),
                    message,
                    move |_, cx| {
                        let _ = close.update(cx, |app, cx| {
                            app.org_dialog = None;
                            cx.notify();
                        });
                    },
                )
                .confirm(crate::localization::t(cx, "sidebar.org.delete_album"))
                .destructive()
                .on_confirm(move |_, cx| {
                    let _ = confirm.update(cx, |app, cx| app.delete_album(id, &name, cx));
                })
                .into_any_element()
            }
        })
    }

    pub(crate) fn submit_org_dialog(
        &mut self,
        dialog: OrgDialog,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let name = canonicalize_org_name(text);
        if name.is_empty() {
            let message = crate::localization::t(cx, "sidebar.org.name_required");
            push_toast(&self.toaster, cx, message, Severity::Warning);
            return;
        }
        match dialog {
            OrgDialog::RenameSavedSearch { id, .. } => {
                self.rename_saved_search_checked(id, &name, cx)
            }
            OrgDialog::NewAlbum => self.create_album(&name, cx),
            OrgDialog::RenameAlbum { id, .. } => self.rename_album(id, &name, cx),
            OrgDialog::DeleteAlbum { .. } => {}
        }
    }

    pub(crate) fn rename_saved_search_checked(
        &mut self,
        id: i64,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        match self.state.rename_saved_search(id, name) {
            Ok(saved) => {
                self.org_dialog = None;
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.saved.renamed",
                    &[("name", &saved.name)],
                );
                push_toast(&self.toaster, cx, message, Severity::Success);
            }
            Err(error) => {
                if error.downcast_ref::<DuplicateNameError>().is_some() {
                    let message = crate::localization::t_args(
                        cx,
                        "sidebar.org.name_taken",
                        &[("name", name.trim())],
                    );
                    push_toast(&self.toaster, cx, message, Severity::Warning);
                } else {
                    let message = crate::localization::t_args(
                        cx,
                        "sidebar.saved.rename_failed",
                        &[("error", &format!("{error:#}"))],
                    );
                    push_toast(&self.toaster, cx, message, Severity::Danger);
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn create_album(&mut self, name: &str, cx: &mut Context<Self>) {
        match self.state.create_collection(name) {
            Ok(album) => {
                self.org_dialog = None;
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.albums.created",
                    &[("name", &album.name)],
                );
                push_toast(&self.toaster, cx, message, Severity::Success);
            }
            Err(error) => {
                if error.downcast_ref::<DuplicateNameError>().is_some() {
                    let message = crate::localization::t_args(
                        cx,
                        "sidebar.org.name_taken",
                        &[("name", name.trim())],
                    );
                    push_toast(&self.toaster, cx, message, Severity::Warning);
                } else {
                    let message = crate::localization::t_args(
                        cx,
                        "sidebar.albums.create_failed",
                        &[("error", &format!("{error:#}"))],
                    );
                    push_toast(&self.toaster, cx, message, Severity::Danger);
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn rename_album(&mut self, id: i64, name: &str, cx: &mut Context<Self>) {
        match self.state.rename_collection(id, name) {
            Ok(album) => {
                self.org_dialog = None;
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.albums.renamed",
                    &[("name", &album.name)],
                );
                push_toast(&self.toaster, cx, message, Severity::Success);
            }
            Err(error) => {
                if error.downcast_ref::<DuplicateNameError>().is_some() {
                    let message = crate::localization::t_args(
                        cx,
                        "sidebar.org.name_taken",
                        &[("name", name.trim())],
                    );
                    push_toast(&self.toaster, cx, message, Severity::Warning);
                } else {
                    let message = crate::localization::t_args(
                        cx,
                        "sidebar.albums.rename_failed",
                        &[("error", &format!("{error:#}"))],
                    );
                    push_toast(&self.toaster, cx, message, Severity::Danger);
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn delete_album(&mut self, id: i64, name: &str, cx: &mut Context<Self>) {
        match self.state.delete_collection(id) {
            Ok(()) => {
                self.org_dialog = None;
                let message =
                    crate::localization::t_args(cx, "sidebar.albums.deleted", &[("name", name)]);
                push_toast(&self.toaster, cx, message, Severity::Success);
            }
            Err(error) => {
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.albums.delete_failed",
                    &[("error", &format!("{error:#}"))],
                );
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        cx.notify();
    }

    pub(crate) fn add_selection_to_album(&mut self, id: i64, cx: &mut Context<Self>) {
        let paths = self.selected_paths();
        if paths.is_empty() {
            let message = crate::localization::t(cx, "sidebar.albums.select_first");
            push_toast(&self.toaster, cx, message, Severity::Warning);
            return;
        }
        self.add_paths_to_album(id, paths, cx);
    }

    pub(crate) fn add_paths_to_album(
        &mut self,
        id: i64,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let wanted = paths.len();
        match self.state.add_assets_to_collection(id, &paths) {
            Ok(added) => {
                let message = if added == 0 {
                    crate::localization::t_args(
                        cx,
                        "sidebar.albums.add_none",
                        &[("wanted", &wanted.to_string())],
                    )
                } else {
                    crate::localization::t_args(
                        cx,
                        "sidebar.albums.added",
                        &[
                            ("added", &added.to_string()),
                            ("wanted", &wanted.to_string()),
                        ],
                    )
                };
                push_toast(
                    &self.toaster,
                    cx,
                    message,
                    if added == 0 {
                        Severity::Warning
                    } else {
                        Severity::Success
                    },
                );
            }
            Err(error) => {
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.albums.add_failed",
                    &[("error", &format!("{error:#}"))],
                );
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        cx.notify();
    }

    pub(crate) fn remove_selection_from_album(&mut self, id: i64, cx: &mut Context<Self>) {
        let paths = self.selected_paths();
        if paths.is_empty() {
            let message = crate::localization::t(cx, "sidebar.albums.select_first");
            push_toast(&self.toaster, cx, message, Severity::Warning);
            return;
        }
        self.remove_paths_from_album(id, paths, cx);
    }

    pub(crate) fn remove_paths_from_album(
        &mut self,
        id: i64,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let wanted = paths.len();
        match self.state.remove_assets_from_collection(id, &paths) {
            Ok(removed) => {
                let message = if removed == 0 {
                    crate::localization::t_args(
                        cx,
                        "sidebar.albums.remove_none",
                        &[("wanted", &wanted.to_string())],
                    )
                } else {
                    crate::localization::t_args(
                        cx,
                        "sidebar.albums.removed",
                        &[
                            ("removed", &removed.to_string()),
                            ("wanted", &wanted.to_string()),
                        ],
                    )
                };
                push_toast(
                    &self.toaster,
                    cx,
                    message,
                    if removed == 0 {
                        Severity::Warning
                    } else {
                        Severity::Success
                    },
                );
            }
            Err(error) => {
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.albums.remove_failed",
                    &[("error", &format!("{error:#}"))],
                );
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        cx.notify();
    }

    pub(crate) fn remove_path_from_album(
        &mut self,
        id: i64,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        match self.state.remove_assets_from_collection(id, &[path]) {
            Ok(removed) => {
                let message = if removed == 0 {
                    crate::localization::t(cx, "sidebar.albums.not_in_album")
                } else {
                    crate::localization::t(cx, "sidebar.albums.removed_one")
                };
                push_toast(
                    &self.toaster,
                    cx,
                    message,
                    if removed == 0 {
                        Severity::Warning
                    } else {
                        Severity::Success
                    },
                );
            }
            Err(error) => {
                let message = crate::localization::t_args(
                    cx,
                    "sidebar.albums.remove_failed",
                    &[("error", &format!("{error:#}"))],
                );
                push_toast(&self.toaster, cx, message, Severity::Danger);
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn organization_sections_use_distinct_ids() {
        assert!(SIDEBAR_SECTIONS.contains(&"collections"));
        assert!(SIDEBAR_SECTIONS.contains(&"albums"));
        let unique = SIDEBAR_SECTIONS.iter().collect::<HashSet<_>>();
        assert_eq!(unique.len(), SIDEBAR_SECTIONS.len());
    }

    #[test]
    fn sidebar_contexts_have_separate_persist_keys() {
        assert_eq!(
            SidebarContext::Library.persist_key(),
            "ui.sidebar_collapsed"
        );
        let keys = SidebarContext::all()
            .iter()
            .map(|ctx| ctx.persist_key())
            .collect::<HashSet<_>>();
        assert_eq!(keys.len(), SidebarContext::all().len());
        assert_eq!(
            SidebarContext::from_screen(crate::Screen::Similar),
            SidebarContext::Library
        );
        assert_eq!(
            SidebarContext::from_screen(crate::Screen::Tags),
            SidebarContext::Tags
        );
        assert_eq!(
            SidebarContext::from_screen(crate::Screen::Settings),
            SidebarContext::Settings
        );
        assert_eq!(
            SidebarContext::from_screen(crate::Screen::Duplicates),
            SidebarContext::Duplicates
        );
    }

    #[test]
    fn collapsed_state_is_scoped_and_filters_unknown_sections() {
        let library = parse_collapsed(Some("sources,tags,bogus"), SidebarContext::Library);
        assert!(library.contains("sources"));
        assert!(library.contains("tags"));
        assert!(!library.contains("bogus"));
        // 旧 `ui.sidebar_collapsed` 的值不会串到其它上下文。
        assert!(parse_collapsed(Some("sources,tags"), SidebarContext::Tags).is_empty());
        assert!(parse_collapsed(None, SidebarContext::Library).is_empty());
        assert_eq!(serialize_collapsed(&library), "sources,tags");
    }

    #[test]
    fn settings_sections_are_unique() {
        assert_eq!(SETTINGS_SECTIONS.len(), 14);
        let unique = SETTINGS_SECTIONS.iter().collect::<HashSet<_>>();
        assert_eq!(unique.len(), SETTINGS_SECTIONS.len());
    }

    #[test]
    fn org_names_are_trimmed_for_conflict_checks() {
        assert_eq!(canonicalize_org_name("  旅行  "), "旅行");
        assert!(canonicalize_org_name(" \t ").is_empty());
        assert!(duplicate_name_message("旅行").contains("旅行"));
    }
}
