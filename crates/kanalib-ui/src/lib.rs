use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ely_gpui_component::{
    buttons::{Button, ButtonVariant, IconButton, SegmentedControl},
    feedback::{Toast, ToastViewport, Toaster},
    forms::{Choice, Input, Rating, Slider, TagInput, TextInput},
    media::ImageViewer,
    menus::{ContextMenu, DropdownMenu, Menu, MenuItem, OverflowMenu},
    navigation::{Command, CommandPalette},
    overlays::{ConfirmDialog, Dialog, PromptDialog},
    primitives::{FocusScope, Icon, IconName, Severity, Tooltip},
    theme::{ActiveTheme, ControlSize, IconSize, Mode, Theme},
};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, DispatchPhase, Entity, FocusHandle,
    Focusable, FontWeight, Hsla, ImageCache, ImageCacheError, ImageCacheItem, IntoElement,
    KeyBinding, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit,
    ParentElement, Pixels, Render, RenderImage, Resource, Role, ScrollStrategy, SharedString,
    Styled, Task, Unbind, UniformListScrollHandle, WeakEntity, Window, canvas, div, image_cache,
    img, px, uniform_list, white,
};
#[cfg(feature = "frame-profiler")]
use hdrhistogram::Histogram;

use kanalib_core::backup;
use kanalib_core::db::{SearchPageRequest, SearchSort};
use kanalib_core::dedup::{
    DedupSummary, DuplicateGroup, GroupKind, ReviewState, is_protected,
    similarity_pct_from_distance,
};
use kanalib_core::diagnostics::{self, DiagnosticsContext};
use kanalib_core::export;
use kanalib_core::model::{
    Asset, Counts, DiagnosticSnapshot, Filter, RetagSummary, SavedSearch, ScanFilterConfig,
    SearchQuery, SourceScanStatus, TAG_CANDIDATE_MIN_SCORE, TagCandidateReview, TagHit,
    TagJobError, TagQueueStatus, TagRecomputeSummary, TagReviewState, TagSummary, TagThresholds,
    default_category_thresholds, is_ffmpeg_only, normalize_tag_name,
};
use kanalib_core::state::{AppState, CacheStats};

pub use app::KanalibApp;

/// 安装项目侧 i18n 目录（zh-CN / en-US），供主程序在 GPUI 启动时调用。
pub fn install_i18n(cx: &mut App) {
    localization::install(cx);
}

/// F-075 / F-076：下线 Ely 在 `ElyFocus` 上的 Tab / Shift+Tab 焦点遍历。
///
/// 必须在 `ely_gpui_component::init(cx)` 之后调用，用定向 `Unbind` 覆盖 vendor
/// 默认的 `tab` → `FocusNext`、`shift-tab` → `FocusPrev`；F6 / Shift+F6 保持不变。
pub fn disable_tab_focus_traversal(cx: &mut App) {
    cx.bind_keys(tab_focus_unbindings());
}

fn tab_focus_unbindings() -> [KeyBinding; 2] {
    [
        KeyBinding::new("tab", Unbind("ely::FocusNext".into()), Some("ElyFocus")),
        KeyBinding::new(
            "shift-tab",
            Unbind("ely::FocusPrev".into()),
            Some("ElyFocus"),
        ),
    ]
}

pub use platform::{
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, ResolvedWindowState, WINDOW_STATE_DIR, WINDOW_STATE_FILE,
    WindowState, WorkArea, window_state_path,
};
pub use thumb_cache::{CacheCleanup, ThumbCache};

mod app;
mod compare;
mod components;
mod dedup;
mod format;
mod import_lab;
mod inspector;
mod localization;
mod platform;
mod search;
mod settings;
mod sidebar;
mod status_bar;
mod tagging;
mod tags;
mod theme;
mod thumb_cache;
mod viewer;
mod views;

gpui::actions!(
    kanalib,
    [
        OpenPalette,
        FocusSearch,
        ClearSelection,
        SelectAllVisible,
        SelectPrev,
        SelectNext,
        SelectPrevRow,
        SelectNextRow,
        SelectFirst,
        SelectLast,
        CloseSimilar,
        OpenQuickView,
        ToggleFavorite,
        Undo,
        Rate0,
        Rate1,
        Rate2,
        Rate3,
        Rate4,
        Rate5,
        ToggleSidebar,
        ViewIconsLarge,
        ViewIconsMedium,
        ViewIconsSmall,
        ViewList,
        ViewDetails,
        ViewContent,
        ViewerClose,
        ViewerPrev,
        ViewerNext,
        ViewerFullscreen,
        CompareClose,
        CompareZoomIn,
        CompareZoomOut,
        CompareFit,
        ComparePanLeft,
        ComparePanRight,
        ComparePanUp,
        ComparePanDown,
    ]
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum SortMode {
    #[default]
    Name,
    Modified,
    Captured,
    Size,
    Resolution,
    Star,
    Favorite,
    Rating,
}

impl SortMode {
    fn label(self) -> &'static str {
        match self {
            Self::Name => {
                if crate::localization::is_english() {
                    "File name"
                } else {
                    "文件名"
                }
            }
            Self::Modified => {
                if crate::localization::is_english() {
                    "Modified"
                } else {
                    "修改时间"
                }
            }
            Self::Captured => {
                if crate::localization::is_english() {
                    "Captured"
                } else {
                    "拍摄时间"
                }
            }
            Self::Size => {
                if crate::localization::is_english() {
                    "File size"
                } else {
                    "文件大小"
                }
            }
            Self::Resolution => {
                if crate::localization::is_english() {
                    "Resolution"
                } else {
                    "分辨率"
                }
            }
            Self::Star => {
                if crate::localization::is_english() {
                    "Rating"
                } else {
                    "星级"
                }
            }
            Self::Favorite => {
                if crate::localization::is_english() {
                    "Favorites first"
                } else {
                    "收藏优先"
                }
            }
            Self::Rating => {
                if crate::localization::is_english() {
                    "Model rating"
                } else {
                    "模型评级"
                }
            }
        }
    }

    fn default_ascending(self) -> bool {
        matches!(self, Self::Name)
    }

    fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Modified => "modified",
            Self::Captured => "captured",
            Self::Size => "size",
            Self::Resolution => "resolution",
            Self::Star => "star",
            Self::Favorite => "favorite",
            Self::Rating => "rating",
        }
    }

    fn from_key(value: &str) -> Option<Self> {
        Some(match value {
            "name" => Self::Name,
            "modified" => Self::Modified,
            "captured" => Self::Captured,
            "size" => Self::Size,
            "resolution" => Self::Resolution,
            "star" => Self::Star,
            "favorite" => Self::Favorite,
            "rating" => Self::Rating,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum ViewMode {
    IconsLarge,
    #[default]
    IconsMedium,
    IconsSmall,
    List,
    Details,
    Content,
}

/// 网格无级缩放的上下限；超出后卡片会失去可读性。
pub(crate) const GRID_ZOOM_MIN: f32 = 0.6;
pub(crate) const GRID_ZOOM_MAX: f32 = 1.8;

impl ViewMode {
    const ALL: [ViewMode; 6] = [
        Self::IconsLarge,
        Self::IconsMedium,
        Self::IconsSmall,
        Self::List,
        Self::Details,
        Self::Content,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::IconsLarge => "icons-large",
            Self::IconsMedium => "icons-medium",
            Self::IconsSmall => "icons-small",
            Self::List => "list",
            Self::Details => "details",
            Self::Content => "content",
        }
    }

    fn from_key(value: &str) -> Option<Self> {
        Some(match value {
            "icons-large" | "icons-xl" | "icons-lg" => Self::IconsLarge,
            "icons-medium" | "icons-md" | "tiles" => Self::IconsMedium,
            "icons-small" | "icons-sm" => Self::IconsSmall,
            "list" => Self::List,
            "details" => Self::Details,
            "content" => Self::Content,
            _ => return None,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::IconsLarge => {
                if crate::localization::is_english() {
                    "Large icons"
                } else {
                    "大图标"
                }
            }
            Self::IconsMedium => {
                if crate::localization::is_english() {
                    "Medium icons"
                } else {
                    "中图标"
                }
            }
            Self::IconsSmall => {
                if crate::localization::is_english() {
                    "Small icons"
                } else {
                    "小图标"
                }
            }
            Self::List => {
                if crate::localization::is_english() {
                    "List"
                } else {
                    "列表"
                }
            }
            Self::Details => {
                if crate::localization::is_english() {
                    "Details"
                } else {
                    "详细信息"
                }
            }
            Self::Content => {
                if crate::localization::is_english() {
                    "Content"
                } else {
                    "内容"
                }
            }
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::IconsLarge => IconName::Image,
            Self::IconsMedium => IconName::LayoutGrid,
            Self::IconsSmall => IconName::Columns3,
            Self::List => IconName::List,
            Self::Details => IconName::Table,
            Self::Content => IconName::AlignJustify,
        }
    }

    fn shortcut(self) -> &'static str {
        match self {
            Self::IconsLarge => "ctrl-shift-1",
            Self::IconsMedium => "ctrl-shift-3",
            Self::IconsSmall => "ctrl-shift-4",
            Self::List => "ctrl-shift-5",
            Self::Details => "ctrl-shift-6",
            Self::Content => "ctrl-shift-8",
        }
    }

    fn is_grid(self) -> bool {
        matches!(
            self,
            Self::IconsLarge | Self::IconsMedium | Self::IconsSmall
        )
    }

    fn min_width(self) -> f32 {
        match self {
            Self::IconsLarge => 288.,
            Self::IconsMedium => 160.,
            Self::IconsSmall => 128.,
            Self::List | Self::Details => 1.,
            Self::Content => 1.,
        }
    }

    /// 网格密度缩放后的最小卡片宽度；列表/详情/内容视图不受缩放影响。
    fn min_width_at(self, zoom: f32) -> f32 {
        if self.is_grid() {
            (self.min_width() * zoom).max(64.)
        } else {
            self.min_width()
        }
    }

    fn image_height(self) -> f32 {
        match self {
            Self::IconsLarge => 268.,
            Self::IconsMedium => 150.,
            Self::IconsSmall => 112.,
            Self::List | Self::Details | Self::Content => 0.,
        }
    }

    /// 网格密度缩放后的图片高度；列表/详情/内容视图不受缩放影响。
    fn image_height_at(self, zoom: f32) -> f32 {
        if self.is_grid() {
            (self.image_height() * zoom).max(48.)
        } else {
            self.image_height()
        }
    }

    fn row_height_at(self, zoom: f32) -> f32 {
        match self {
            // 行高 = 图片 + 卡片页脚 + 行上下留白（见 views::ROW_PADDING）。
            Self::IconsLarge | Self::IconsMedium | Self::IconsSmall => {
                self.image_height_at(zoom)
                    + crate::theme::CARD_FOOTER_HEIGHT
                    + crate::views::ROW_PADDING * 2.
            }
            Self::List | Self::Details => 32.,
            Self::Content => 84.,
        }
    }

    fn prefers_large_thumb(self) -> bool {
        matches!(self, Self::IconsLarge)
    }
}

/// F-005 分组浏览的维度；`None` 表示平铺（默认，旧行为）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum GroupMode {
    #[default]
    None,
    Modified,
    Captured,
    Source,
    Rating,
}

impl GroupMode {
    const ALL: [GroupMode; 5] = [
        Self::None,
        Self::Modified,
        Self::Captured,
        Self::Source,
        Self::Rating,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Modified => "modified",
            Self::Captured => "captured",
            Self::Source => "source",
            Self::Rating => "rating",
        }
    }

    fn from_key(value: &str) -> Option<Self> {
        Some(match value {
            "none" => Self::None,
            "modified" => Self::Modified,
            "captured" => Self::Captured,
            "source" => Self::Source,
            "rating" => Self::Rating,
            _ => return None,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::None => {
                if crate::localization::is_english() {
                    "No grouping"
                } else {
                    "不分组"
                }
            }
            Self::Modified => {
                if crate::localization::is_english() {
                    "Modified"
                } else {
                    "修改时间"
                }
            }
            Self::Captured => {
                if crate::localization::is_english() {
                    "Captured"
                } else {
                    "拍摄时间"
                }
            }
            Self::Source => {
                if crate::localization::is_english() {
                    "Source"
                } else {
                    "来源"
                }
            }
            Self::Rating => {
                if crate::localization::is_english() {
                    "Rating"
                } else {
                    "评级"
                }
            }
        }
    }
}

fn resolve_view_mode(saved: Option<&str>, legacy_density: Option<&str>) -> ViewMode {
    saved
        .and_then(ViewMode::from_key)
        .unwrap_or(match legacy_density {
            Some("small") => ViewMode::IconsSmall,
            Some("large") => ViewMode::IconsLarge,
            _ => ViewMode::IconsMedium,
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum PaneMode {
    #[default]
    Details,
    Preview,
    Hidden,
}

impl PaneMode {
    fn key(self) -> &'static str {
        match self {
            Self::Details => "details",
            Self::Preview => "preview",
            Self::Hidden => "hidden",
        }
    }

    fn from_key(value: &str) -> Self {
        match value {
            "preview" => Self::Preview,
            "hidden" => Self::Hidden,
            _ => Self::Details,
        }
    }

    fn width(self) -> f32 {
        match self {
            Self::Hidden => 0.,
            Self::Details | Self::Preview => 310.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Library,
    /// F-004：单锚点相似查询的临时结果视图；只保留当前一次查询，不写库。
    Similar,
    /// F-003：图片对比；只加载当前 2–4 张，保留标记仅存内存。
    Compare,
    Duplicates,
    Tags,
    Tagging,
    Settings,
}

/// F-070 方案 A：侧栏内容随活动栏目的地切换，折叠状态也按上下文分别保存。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SidebarContext {
    Library,
    Tags,
    Tagging,
    Settings,
    Duplicates,
}

impl SidebarContext {
    pub(crate) fn from_screen(screen: Screen) -> Self {
        match screen {
            Screen::Tags => Self::Tags,
            Screen::Tagging => Self::Tagging,
            Screen::Settings => Self::Settings,
            Screen::Duplicates => Self::Duplicates,
            // 相似结果/图片对比仍是图库的临时视图，沿用资源管理器上下文。
            Screen::Library | Screen::Similar | Screen::Compare => Self::Library,
        }
    }

    /// Library 沿用既有键，升级后旧折叠状态不会丢；其余上下文各自一个 settings JSON 键。
    pub(crate) fn persist_key(self) -> &'static str {
        match self {
            Self::Library => "ui.sidebar_collapsed",
            Self::Tags => "ui.sidebar_collapsed_tags",
            Self::Tagging => "ui.sidebar_collapsed_tagging",
            Self::Settings => "ui.sidebar_collapsed_settings",
            Self::Duplicates => "ui.sidebar_collapsed_dedup",
        }
    }

    pub(crate) fn all() -> [Self; 5] {
        [
            Self::Library,
            Self::Tags,
            Self::Tagging,
            Self::Settings,
            Self::Duplicates,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActivityTarget {
    Library,
    Duplicates,
    Tags,
    Tagging,
    Settings,
    Theme,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DedupFilter {
    Pending,
    Ignored,
    Related,
    Done,
    All,
}

impl DedupFilter {
    fn matches(self, state: ReviewState) -> bool {
        match self {
            Self::Pending => state == ReviewState::Pending,
            Self::Ignored => state == ReviewState::Ignored,
            Self::Related => state == ReviewState::Related,
            Self::Done => state == ReviewState::Done,
            Self::All => true,
        }
    }
}

#[derive(Clone, Debug)]
enum DedupConfirm {
    Group(String),
    Batch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RescanOrigin {
    Library,
    Dedup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TagDialogMode {
    Add,
    Remove,
}

/// 大范围重打标的确认信息；`scope` 只用于展示来源（选中/当前视图）。
#[derive(Clone)]
struct TagRetagConfirm {
    paths: Vec<PathBuf>,
    scope: &'static str,
}

#[derive(Clone)]
struct SourceMenuState {
    request: u64,
    root: PathBuf,
    position: gpui::Point<Pixels>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExportFormat {
    Csv,
    Json,
}

impl ExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExportTarget {
    Selected,
    View,
}

impl ExportTarget {
    fn slug(self) -> &'static str {
        match self {
            Self::Selected => "selected",
            Self::View => "view",
        }
    }
}

#[cfg(test)]
mod tests {
    use ely_gpui_component::primitives::{FocusNext, FocusPrev};
    use gpui::{KeyBinding, KeyContext, Keymap, Keystroke};

    #[test]
    fn tab_focus_traversal_is_unbound_but_f6_stays() {
        let mut keymap = Keymap::default();
        keymap.add_bindings([
            KeyBinding::new("tab", FocusNext, Some("ElyFocus")),
            KeyBinding::new("shift-tab", FocusPrev, Some("ElyFocus")),
            KeyBinding::new("f6", FocusNext, Some("ElyFocus")),
            KeyBinding::new("shift-f6", FocusPrev, Some("ElyFocus")),
        ]);
        keymap.add_bindings(super::tab_focus_unbindings());

        let contexts = [KeyContext::parse("ElyFocus").unwrap()];
        for key in ["tab", "shift-tab"] {
            let (bindings, pending) =
                keymap.bindings_for_input(&[Keystroke::parse(key).unwrap()], &contexts);
            assert!(!pending, "{key} should not wait for more keys");
            assert!(bindings.is_empty(), "{key} still moves focus");
        }

        let (bindings, _) =
            keymap.bindings_for_input(&[Keystroke::parse("f6").unwrap()], &contexts);
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].action().name(), "ely::FocusNext");
    }

    #[test]
    fn view_mode_keys_round_trip() {
        for mode in super::ViewMode::ALL {
            assert_eq!(super::ViewMode::from_key(mode.key()), Some(mode));
        }
        assert_eq!(super::ViewMode::from_key("unknown"), None);
    }

    #[test]
    fn grid_cards_fit_their_row_height() {
        // 卡片页脚必须完整落在虚拟列表行内，否则缩略图会压到下一行。
        for mode in [
            super::ViewMode::IconsLarge,
            super::ViewMode::IconsMedium,
            super::ViewMode::IconsSmall,
        ] {
            let available = mode.row_height_at(1.) - super::views::ROW_PADDING * 2.;
            assert!(
                available >= mode.image_height_at(1.) + crate::theme::CARD_FOOTER_HEIGHT,
                "{:?} 行高 {} 放不下图片 {} + 页脚 {}",
                mode,
                mode.row_height_at(1.),
                mode.image_height_at(1.),
                crate::theme::CARD_FOOTER_HEIGHT
            );
        }
    }

    #[test]
    fn grid_zoom_scales_rows_and_columns() {
        let mode = super::ViewMode::IconsMedium;
        assert!(
            mode.row_height_at(1.3) > mode.row_height_at(1.),
            "放大后行高必须同步增大"
        );
        assert!(
            mode.min_width_at(0.7) < mode.min_width_at(1.),
            "缩小后列宽必须同步减小"
        );
        assert_eq!(
            mode.row_height_at(1.),
            150. + crate::theme::CARD_FOOTER_HEIGHT + 16.
        );
    }

    #[test]
    fn view_mode_migrates_legacy_density() {
        use super::{ViewMode, resolve_view_mode};
        assert_eq!(resolve_view_mode(None, Some("small")), ViewMode::IconsSmall);
        assert_eq!(
            resolve_view_mode(None, Some("medium")),
            ViewMode::IconsMedium
        );
        assert_eq!(resolve_view_mode(None, Some("large")), ViewMode::IconsLarge);
        assert_eq!(resolve_view_mode(None, None), ViewMode::IconsMedium);
        assert_eq!(
            resolve_view_mode(Some("details"), Some("large")),
            ViewMode::Details
        );
    }

    #[test]
    fn view_modes_are_converged_to_six() {
        use super::ViewMode;
        assert_eq!(ViewMode::ALL.len(), 6);
        assert_eq!(ViewMode::from_key("tiles"), Some(ViewMode::IconsMedium));
        assert_eq!(ViewMode::from_key("icons-lg"), Some(ViewMode::IconsLarge));
        assert_eq!(ViewMode::from_key("icons-xl"), Some(ViewMode::IconsLarge));
        assert_eq!(ViewMode::IconsSmall.icon().name(), "columns-3");
        assert_eq!(ViewMode::IconsMedium.icon().name(), "layout-grid");
    }

    #[test]
    fn group_mode_keys_round_trip_and_default_off() {
        use super::GroupMode;
        for mode in GroupMode::ALL {
            assert_eq!(GroupMode::from_key(mode.key()), Some(mode));
        }
        assert_eq!(GroupMode::from_key("unknown"), None);
        assert_eq!(GroupMode::default(), GroupMode::None);
        assert_eq!(GroupMode::None.label(), "不分组");
    }

    #[test]
    fn undo_binding_parses_text_input_exclusion() {
        // F-067：Ctrl+Z 的上下文排除必须能被解析，否则启动时 `KeyBinding::new` 会 panic。
        let binding = gpui::KeyBinding::new("ctrl-z", super::Undo, Some("!ElyInput"));
        assert_eq!(binding.keystrokes().len(), 1);
        assert!(binding.predicate().is_some());
    }
}
