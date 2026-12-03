use crate::search::{query_wants_duplicates, search_timing_enabled};
use crate::settings::{RemoteAddKind, validate_remote_url};
use crate::sidebar::{SIDEBAR_MIN_WIDTH, source_label, source_menu};
#[cfg(feature = "frame-profiler")]
use crate::thumb_cache::watch_enabled;
use crate::views::grid_columns;
use crate::*;
use ely_gpui_component::forms::InputEvent;
use gpui::ExternalPaths;

use super::*;

impl Render for KanalibApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ui_metrics = std::env::var_os("KANALIB_UI_METRICS").is_some();
        let render_started = Instant::now();
        let colors = UiColors::from_theme(cx);
        let this = cx.entity();
        let search = window.use_keyed_state("kanalib-search", cx, |window, cx| {
            TextInput::new(window, cx).placeholder_key("titlebar.search_placeholder")
        });
        if self.search_input.is_none() {
            self.search_input = Some(search.clone());
        }
        if self.search_history_subscription.is_none() {
            self.search_history_subscription = Some(cx.subscribe(&search, |app, _, event, cx| {
                if matches!(event, InputEvent::Submit | InputEvent::Blur) {
                    app.commit_search_history(cx);
                }
            }));
        }
        let input_text = search.read(cx).text().to_string();
        if input_text != self.search_pending {
            self.search_pending = input_text;
            self.schedule_search(cx);
        }
        // F-004：结果视图内的本地筛选输入；变化时只重建结果下标，不触发图库查询。
        let similar_filter = window.use_keyed_state("kanalib-similar-filter", cx, |window, cx| {
            TextInput::new(window, cx).placeholder_key("app.similar.filter_placeholder")
        });
        if self.similar_filter_input.is_none() {
            self.similar_filter_input = Some(similar_filter.clone());
        }
        let similar_filter_text = similar_filter.read(cx).text().to_string();
        if similar_filter_text != self.similar_filter {
            self.similar_filter = similar_filter_text;
            self.similar_visible_revision = u64::MAX;
            // 筛选变化后隐藏的选中项不应继续计数；下一帧自动选中首个可见结果。
            self.clear_multi_selection();
            self.auto_select_pending = self.screen == Screen::Similar;
        }
        // 结果由“已应用”的查询驱动；输入框还在防抖窗口内时先显示上一次的结果。
        let search_text = self.last_search.clone();
        let mut search_query = SearchQuery::parse(&search_text);
        let tag_aliases = self.state.shared.lock().unwrap().tag_aliases.clone();
        search_query.resolve_tag_aliases(&tag_aliases);
        let search_warnings = search_query.warnings().to_vec();
        // gpui-pre 的 viewport_size 自 0.3.x 起就是逻辑像素，不能再按 DPI 除一次。
        let scale = window.scale_factor();
        let viewport = window.viewport_size();
        let window_width = viewport.width;
        let inspector_width = px(self.pane_mode.width());
        let panel_width = if self.show_sidebar {
            let available = (window_width - px(ACTIVITY_BAR_WIDTH) - inspector_width - px(340.))
                .max(px(SIDEBAR_MIN_WIDTH));
            px(self
                .sidebar_width
                .min(available.as_f32())
                .max(SIDEBAR_MIN_WIDTH))
        } else {
            px(0.)
        };
        let sidebar_width = if self.show_sidebar {
            px(ACTIVITY_BAR_WIDTH) + panel_width
        } else {
            px(0.)
        };
        let mut main_width = window_width - sidebar_width - inspector_width;
        if main_width < px(340.) {
            main_width = px(340.);
        }
        log::debug!(
            "layout viewport={}x{} scale={} main={}",
            viewport.width.as_f32(),
            viewport.height.as_f32(),
            scale,
            main_width.as_f32()
        );
        let counts_started = Instant::now();
        let (
            roots,
            status,
            error,
            scanning,
            device,
            queue_pending,
            queue_running,
            queue_error,
            filter,
            mut selected,
            assets,
            revision,
            counts_view,
            dedup_exact_groups,
            dedup_exact_summary,
            dedup_similar_groups,
            dedup_similar_summary,
            similar_scanned,
            similar_scanning,
            similar_threshold,
            protected_paths,
            saved_searches,
            blocked_tags,
            source_aliases,
            pending_cleanup,
        ) = {
            let shared = self.state.shared.lock().unwrap();
            let revision = shared.revision;
            let counts_view = (revision != self.view.counts_revision).then(|| shared.counts.view());
            (
                shared.roots.clone(),
                shared.status.clone(),
                shared.error.clone(),
                shared.scanning,
                shared.sidecar_device.clone(),
                shared.queue_pending,
                shared.queue_running,
                shared.queue_error,
                shared.filter.clone(),
                shared.selected.clone(),
                shared.assets.clone(),
                revision,
                counts_view,
                shared.dedup.groups.clone(),
                shared.dedup.summary(GroupKind::Exact),
                shared.dedup.similar_groups.clone(),
                shared.dedup.summary(GroupKind::Similar),
                shared.dedup.similar_scanned,
                shared.dedup.similar_scanning,
                shared.dedup.similar_threshold,
                shared.dedup.protected_paths.clone(),
                shared.saved_searches.clone(),
                shared.blocked_tags.clone(),
                shared.source_aliases.clone(),
                shared.pending_cleanup.clone(),
            )
        };
        if let Some(counts) = counts_view {
            let elapsed_us = counts_started.elapsed().as_secs_f64() * 1_000_000.0;
            if ui_metrics {
                log::info!(
                    "ui counts view: us={elapsed_us:.0} total={} revision={revision}",
                    counts.total
                );
            }
            self.view.counts = counts;
            self.view.counts_revision = revision;
        }
        let counts = self.view.counts.clone();
        if !scanning && self.tag_vocab_revision != revision {
            match self.state.tag_vocabulary() {
                Ok(vocabulary) => {
                    self.tag_vocab = vocabulary;
                    self.tag_vocab_revision = revision;
                }
                Err(error) => log::warn!("tag vocabulary: {error:#}"),
            }
        }
        let query_changed = search_text != self.view.visible_search;
        let scan_changed = scanning != self.last_scanning;
        self.last_scanning = scanning;
        // 冷导入（扫描开始时图库为空）自动打开导入灯箱；用户收起后本次扫描不再弹开。
        if scan_changed && scanning {
            if self.view.counts.total == 0 {
                self.import_lab_open = true;
            }
        }
        if scan_changed && !scanning && !self.selection.is_empty() {
            let selected = self.selection.clone();
            let retained = assets
                .read()
                .unwrap()
                .iter()
                .filter(|asset| selected.contains(&asset.path))
                .map(|asset| asset.path.clone())
                .collect::<HashSet<_>>();
            if retained.len() != selected.len() {
                self.selection = Arc::new(retained);
                if self
                    .selection_anchor
                    .as_ref()
                    .is_some_and(|path| !self.selection.contains(path))
                {
                    self.selection_anchor = None;
                }
            }
        }
        self.thumb_cache
            .update(cx, |cache, cx| cache.flush_access_if_due(cx));
        if !scanning && (scan_changed || !self.cache_budget_checked) {
            self.cache_budget_checked = true;
            self.run_cache_budget_cleanup(false, cx);
        }
        if query_changed {
            self.clear_multi_selection();
            self.auto_select_pending = true;
            self.grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        // 资产集合或筛选变了就重跑一次查询；扫描中不重跑，避免和扫描抢数据库。
        let search_sort = SearchSort::from_key(self.sort.key()).unwrap_or(SearchSort::Name);
        let bundle_stale = self.search_bundle.as_ref().is_none_or(|bundle| {
            !bundle.matches(
                &search_text,
                revision,
                &filter,
                search_sort,
                self.sort_ascending,
            )
        });
        if !scanning && bundle_stale && !self.search_refresh_queued {
            self.search_refresh_queued = true;
            self.schedule_search(cx);
        }
        let needs_visible = revision != self.view.visible_revision
            || self.view.visible_filter.as_ref() != Some(&filter)
            || self.view.visible_search != search_text
            || self.view.visible_search_revision != self.view.search_revision
            || self.view.visible_sort != self.sort
            || self.view.visible_sort_ascending != self.sort_ascending;
        if needs_visible {
            let started = Instant::now();
            // 分页结果与当前查询、筛选、排序和数据版本一致时直接用，否则回退到内存过滤。
            let current_bundle = self.search_bundle.clone();
            let bundle = current_bundle.clone().filter(|bundle| {
                bundle.matches(
                    &search_text,
                    revision,
                    &filter,
                    search_sort,
                    self.sort_ascending,
                )
            });
            let page_paths = bundle.as_ref().and_then(|bundle| bundle.page_paths.clone());
            // 快照过期时至少还能复用同一段文本的 FTS 命中集，避免退化成逐条子串匹配。
            let fts_paths = bundle
                .as_ref()
                .and_then(|bundle| bundle.fts_paths.clone())
                .or_else(|| {
                    current_bundle
                        .as_ref()
                        .filter(|bundle| bundle.text == search_text)
                        .and_then(|bundle| bundle.fts_paths.clone())
                });
            let indices = match page_paths {
                Some(paths) => {
                    // search_page 已经完成筛选与排序，按返回顺序映射到资产下标。
                    let assets = assets.read().unwrap();
                    let index_of = assets
                        .iter()
                        .enumerate()
                        .map(|(index, asset)| (asset.path.as_path(), index))
                        .collect::<HashMap<&Path, usize>>();
                    paths
                        .iter()
                        .filter_map(|path| index_of.get(path.as_path()).copied())
                        .collect::<Vec<_>>()
                }
                None => {
                    // 去重路径集合只在 dup:true 时构造：其它查询根本不读它。
                    let duplicate_paths = query_wants_duplicates(&search_text).then(|| {
                        dedup_exact_groups
                            .iter()
                            .chain(dedup_similar_groups.iter())
                            .flat_map(|group| group.assets.iter().map(|asset| asset.path.clone()))
                            .collect::<HashSet<PathBuf>>()
                    });
                    let assets = assets.read().unwrap();
                    let mut indices = assets
                        .iter()
                        .enumerate()
                        .filter(|(_, asset)| {
                            filter.matches(asset)
                                && search_query.matches(
                                    asset,
                                    fts_paths.as_deref(),
                                    duplicate_paths.as_ref(),
                                )
                        })
                        .map(|(index, _)| index)
                        .collect::<Vec<_>>();
                    match self.sort {
                        SortMode::Name => {
                            indices.sort_by_cached_key(|&index| {
                                let asset = &assets[index];
                                (asset.title().to_lowercase(), asset.path.clone())
                            });
                            if !self.sort_ascending {
                                indices.reverse();
                            }
                        }
                        mode => {
                            indices.sort_by_cached_key(|&index| {
                                let asset = &assets[index];
                                let primary = match mode {
                                    SortMode::Modified => asset.mtime,
                                    SortMode::Captured => asset.taken_or_modified(),
                                    SortMode::Size => asset.bytes,
                                    SortMode::Resolution => {
                                        asset.width as u64 * asset.height as u64
                                    }
                                    SortMode::Star => asset.star as u64,
                                    SortMode::Favorite => asset.favorite as u64,
                                    SortMode::Rating => rating_rank(&asset.rating),
                                    SortMode::Name => unreachable!(),
                                };
                                let primary = if self.sort_ascending {
                                    primary
                                } else {
                                    u64::MAX - primary
                                };
                                (primary, asset.title().to_lowercase(), asset.path.clone())
                            });
                        }
                    }
                    indices
                }
            };
            let elapsed_us = started.elapsed().as_secs_f64() * 1_000_000.0;
            self.view.visible_indices = Arc::new(indices);
            self.view.visible_revision = revision;
            self.view.visible_filter = Some(filter.clone());
            self.view.visible_search = search_text.clone();
            self.view.visible_search_revision = self.view.search_revision;
            self.view.visible_sort = self.sort;
            self.view.visible_sort_ascending = self.sort_ascending;
            if ui_metrics {
                log::info!(
                    "ui visible rebuild: us={elapsed_us:.0} visible={} revision={revision} sort={:?}",
                    self.view.visible_indices.len(),
                    self.sort
                );
            }
            // F-012 端到端：输入排入防抖 → 查询完成并应用到可见索引（本帧）。
            // 最后一段“实际呈现”由下一帧回调记录；不参与渲染逻辑。
            if search_timing_enabled()
                && let Some(bundle) = bundle.as_ref()
            {
                let visible_ms = bundle.input_at.elapsed().as_secs_f64() * 1000.0;
                log::info!(
                    "search timing: ui_input_to_visible_ms={visible_ms:.1} \
                     run_search_ms={:.1} hits={} sort={:?}",
                    bundle.run_ms,
                    self.view.visible_indices.len(),
                    self.sort
                );
                self.search_frame_probe = Some(SearchFrameProbe {
                    input_at: bundle.input_at,
                    visible_ms,
                    run_ms: bundle.run_ms,
                    hits: self.view.visible_indices.len(),
                });
            }
        }
        let visible_indices = self.view.visible_indices.clone();
        // F-004：相似结果视图使用自己的有序下标；查询/筛选/数据版本变化时才重建。
        // 不能回写 `view.visible_indices`：它是图库的可见缓存，覆盖后返回图库会变成空列表。
        let visible_indices = if self.screen == Screen::Similar {
            if self.similar_visible_revision != revision
                || self.similar_visible_filter != self.similar_filter
            {
                self.rebuild_similar_visible(&assets, revision);
            }
            self.similar_visible.clone()
        } else {
            visible_indices
        };
        let visible_count = visible_indices.len();
        if self.auto_select_pending {
            self.auto_select_pending = false;
            let selected_visible = selected.as_ref().is_some_and(|path| {
                let assets = assets.read().unwrap();
                visible_indices
                    .iter()
                    .any(|&index| assets.get(index).is_some_and(|asset| &asset.path == path))
            });
            if !selected_visible {
                let first = {
                    let assets = assets.read().unwrap();
                    visible_indices
                        .first()
                        .and_then(|&index| assets.get(index).map(|asset| asset.path.clone()))
                };
                self.state.select(first.clone());
                selected = first.clone();
                if let Some(path) = first {
                    if self.selection.is_empty() {
                        self.selection = Arc::new(HashSet::from([path.clone()]));
                        self.selection_anchor = Some(path);
                    }
                } else {
                    self.selection = Arc::new(HashSet::new());
                    self.selection_anchor = None;
                }
            }
        }
        // 自动化截图用：PostMessage 合成的点击带不上 Ctrl，允许启动时预选前 N 张；
        // 正常启动不设置该环境变量，不影响手动多选。
        if let Some(count) = self.demo_select_first {
            let ready =
                visible_indices.len() >= count || (!scanning && !visible_indices.is_empty());
            if ready {
                let paths = {
                    let assets = assets.read().unwrap();
                    visible_indices
                        .iter()
                        .take(count)
                        .filter_map(|&index| assets.get(index).map(|asset| asset.path.clone()))
                        .collect::<Vec<_>>()
                };
                if !paths.is_empty() {
                    self.selection = Arc::new(paths.iter().cloned().collect());
                    self.selection_anchor = paths.last().cloned();
                    self.state.select(paths.last().cloned());
                    selected = paths.last().cloned();
                }
                self.demo_select_first = None;
            }
        }
        if let Some(origin_filter) = self.viewer_origin_filter.clone()
            && self.viewer_at.is_some()
            && (origin_filter != filter || self.viewer_origin_search != search_text)
        {
            let current_path = self
                .viewer_at
                .and_then(|at| self.viewer_slides.get(at))
                .map(|(path, _)| path.clone());
            let still_visible = current_path.is_some_and(|path| {
                let assets = assets.read().unwrap();
                visible_indices
                    .iter()
                    .any(|&index| assets.get(index).is_some_and(|asset| asset.path == path))
            });
            if still_visible {
                self.viewer_origin_filter = Some(filter.clone());
                self.viewer_origin_search = search_text.clone();
            } else {
                self.close_viewer(cx);
            }
        }
        #[cfg(feature = "frame-profiler")]
        {
            let mut finished = None;
            if let Some(probe) = self.frame_probe.as_mut() {
                if scanning {
                    probe.armed = true;
                } else if probe.armed && !visible_indices.is_empty() {
                    if probe.baseline_presents.is_none() {
                        let baseline = window
                            .frame_duration_snapshot()
                            .present_interval_histogram
                            .len();
                        probe.baseline_presents = Some(baseline);
                        probe.started_at = Instant::now();
                        log::info!(
                            "frame probe start: secs={} assets={} baseline_presents={baseline} viewport={}x{} scale={}",
                            probe.duration.as_secs_f64(),
                            visible_indices.len(),
                            viewport.width.as_f32() as i32,
                            viewport.height.as_f32() as i32,
                            scale
                        );
                    }
                    probe.renders += 1;
                    // 每帧重新登记 next-frame 回调：gpui 只在窗口活动且持续有动画需求时
                    // 记录 present-to-present 间隔，否则直方图不累积。
                    window.request_animation_frame();
                    if Instant::now() >= probe.started_at + probe.duration {
                        finished = Some((
                            probe.renders,
                            probe.baseline_presents.unwrap_or_default(),
                            probe.started_at.elapsed(),
                        ));
                    }
                }
            }
            if let Some((renders, baseline, elapsed)) = finished {
                let (cached_images, cached_bytes) = {
                    let cache = self.thumb_cache.read(cx);
                    (cache.entries.len(), cache.cached_bytes())
                };
                #[cfg(feature = "frame-profiler")]
                {
                    let (handed_out, alive) = {
                        let cache = self.thumb_cache.read(cx);
                        cache.watch_stats()
                    };
                    log::info!("image watch: handed_out={handed_out} alive_at_probe_end={alive}");
                }
                report_frame_probe(
                    window,
                    renders,
                    baseline,
                    elapsed,
                    cached_images,
                    cached_bytes,
                );
                self.frame_probe = None;
            }
        }
        let columns = if self.view_mode.is_grid() {
            grid_columns(main_width.as_f32(), self.grid_min_width())
        } else {
            1
        };
        let row_count = if self.view_mode.is_grid() {
            visible_indices.len().div_ceil(columns)
        } else {
            visible_indices.len()
        };
        self.grid_rows = row_count;
        self.grid_columns = columns;
        if let Some(position) = self.pending_scroll_position.take() {
            if row_count > 0 {
                let row = if self.view_mode.is_grid() {
                    (position / columns.max(1)).min(row_count - 1)
                } else {
                    position.min(row_count - 1)
                };
                self.grid_scroll
                    .scroll_to_item(row, ScrollStrategy::Nearest);
            } else {
                self.grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
            }
        }
        let selected_asset = {
            let assets = assets.read().unwrap();
            selected.as_ref().and_then(|path| {
                visible_indices
                    .iter()
                    .find(|&&index| &assets[index].path == path)
                    .map(|&index| assets[index].clone())
            })
        };

        let filter_title = match &filter {
            Filter::Source(root) => source_label(root, &source_aliases),
            _ => crate::localization::filter_label(cx, &filter),
        };
        let dedup_pending_total = dedup_exact_summary.pending
            + if similar_scanned {
                dedup_similar_summary.pending
            } else {
                0
            };
        let dedup_similar_count = dedup_similar_groups.len();
        let tag_search = window.use_keyed_state("kanalib-sidebar-tag-search", cx, |window, cx| {
            TextInput::new(window, cx).placeholder_key("sidebar.tags.search_placeholder")
        });
        let tag_query = tag_search.read(cx).text().to_string();
        // F-070 方案 A：标签管理搜索只创建一份，侧栏导航与标签页共用，避免两套状态。
        let tag_manager_search = window.use_keyed_state("tag-manager-search", cx, |window, cx| {
            TextInput::new(window, cx).placeholder_key("app.tags.manager_search_placeholder")
        });
        let sidebar: AnyElement = if self.show_sidebar {
            self.render_sidebar(
                &this,
                &roots,
                &source_aliases,
                scanning,
                &filter,
                &counts,
                self.screen,
                dedup_pending_total,
                &saved_searches,
                &blocked_tags,
                &self.tag_vocab,
                &tag_search,
                &tag_query,
                &tag_manager_search,
                &search,
                panel_width.as_f32(),
                colors,
                cx,
            )
            .into_any_element()
        } else {
            div().flex_none().into_any_element()
        };
        let (cache_hits, cache_misses) = self.thumb_cache.read(cx).access_stats();
        let viewer_content = (self.screen == Screen::Library || self.screen == Screen::Similar)
            .then(|| {
                self.viewer_at
                    .and_then(|at| self.render_viewer(&this, at, colors, &blocked_tags))
            })
            .flatten();
        // F-045：设置页/去重页进入或切换阈值时，后台计算一次预览（同步调用可能 1.8–2.6s）。
        if matches!(self.screen, Screen::Settings | Screen::Duplicates) {
            self.maybe_schedule_threshold_preview(cx);
        }
        let content: AnyElement = if let Some(viewer) = viewer_content {
            viewer
        } else if self.screen == Screen::Tags {
            let tags_width = (window_width - sidebar_width).max(px(640.));
            self.render_tags(
                &this,
                cx,
                tags_width,
                tag_manager_search.clone(),
                &blocked_tags,
                colors,
            )
            .into_any_element()
        } else if self.screen == Screen::Tagging {
            let tagging_width = (window_width - sidebar_width).max(px(640.));
            self.render_tagging_page(&this, window, cx, tagging_width, colors)
                .into_any_element()
        } else if self.screen == Screen::Settings {
            if !self.remote_sources.loaded {
                self.refresh_remote_sources(cx);
            }
            let settings_width = (window_width - sidebar_width).max(px(640.));
            self.render_settings(
                &this,
                window,
                cx,
                &roots,
                &source_aliases,
                &protected_paths,
                similar_threshold,
                queue_pending,
                queue_running,
                queue_error,
                &status,
                error.as_deref(),
                cache_hits,
                cache_misses,
                settings_width,
                colors,
            )
            .into_any_element()
        } else if self.screen == Screen::Duplicates {
            let dedup_width = (window_width - sidebar_width).max(px(640.));
            self.render_dedup(
                &this,
                window,
                cx,
                dedup_exact_groups,
                dedup_exact_summary,
                dedup_similar_groups,
                dedup_similar_summary,
                similar_scanned,
                similar_scanning,
                similar_threshold,
                &protected_paths,
                &status,
                error.as_deref(),
                scanning,
                dedup_width,
                colors,
            )
            .into_any_element()
        } else if self.screen == Screen::Similar {
            // F-004：临时结果视图，宽度与其它整页视图一致；不渲染检查器。
            let similar_width = (window_width - sidebar_width).max(px(640.));
            self.render_similar(
                cx,
                &this,
                assets,
                visible_indices,
                self.selection.clone(),
                &similar_filter,
                similar_width,
                colors,
            )
            .into_any_element()
        } else if self.screen == Screen::Compare {
            // F-003：只渲染当前 2–4 张；与其它整页视图同宽，不加载全库缩略图。
            let compare_width = (window_width - sidebar_width).max(px(640.));
            self.render_compare(&this, window, cx, compare_width, colors)
                .into_any_element()
        } else {
            self.render_main(
                &this,
                assets,
                visible_indices,
                self.selection.clone(),
                roots.is_empty(),
                error.as_deref(),
                &search_warnings,
                scanning,
                main_width,
                colors,
                cx,
            )
            .into_any_element()
        };
        let inspector = (self.screen == Screen::Library && self.pane_mode != PaneMode::Hidden)
            .then(|| match self.pane_mode {
                PaneMode::Preview => self
                    .render_preview_inspector(
                        &this,
                        selected_asset.as_ref(),
                        &source_aliases,
                        inspector_width,
                        colors,
                        cx,
                    )
                    .into_any_element(),
                PaneMode::Details | PaneMode::Hidden => self
                    .render_inspector(
                        &this,
                        selected_asset.as_ref(),
                        &source_aliases,
                        inspector_width,
                        colors,
                        cx,
                    )
                    .into_any_element(),
            });

        let palette = self.palette_open.then(|| {
            let close = this.clone();
            let run = this.clone();
            let dark = self.theme_dark;
            CommandPalette::new("kanalib-palette", move |_, cx| {
                let _ = close.update(cx, |app, cx| {
                    app.palette_open = false;
                    cx.notify();
                });
            })
            .group(
                crate::localization::t(cx, "app.palette.group.goto"),
                [
                    Command::new("goto:all", crate::localization::t(cx, "app.cmd.goto_all"))
                        .icon(IconName::Image),
                    Command::new(
                        "goto:untagged",
                        crate::localization::t(cx, "app.cmd.goto_untagged"),
                    )
                    .icon(IconName::Sparkles),
                    Command::new(
                        "goto:fav",
                        crate::localization::t(cx, "app.cmd.goto_favorites"),
                    )
                    .icon(IconName::Heart),
                    Command::new(
                        "goto:failed",
                        crate::localization::t(cx, "app.cmd.goto_failed"),
                    )
                    .icon(IconName::ImageOff),
                    Command::new(
                        "goto:damaged",
                        crate::localization::t(cx, "app.cmd.goto_damaged"),
                    )
                    .icon(IconName::ImageOff),
                    Command::new(
                        "goto:dup",
                        crate::localization::t(cx, "app.cmd.goto_duplicates_exact"),
                    )
                    .icon(IconName::Copy),
                    Command::new(
                        "goto:similar",
                        crate::localization::t(cx, "app.cmd.goto_duplicates_similar"),
                    )
                    .icon(IconName::LayoutGrid),
                    Command::new("goto:tags", crate::localization::t(cx, "app.cmd.goto_tags"))
                        .icon(IconName::Tag),
                    Command::new(
                        "goto:settings",
                        crate::localization::t(cx, "app.cmd.goto_settings"),
                    )
                    .icon(IconName::SlidersHorizontal),
                ],
            )
            .group(
                crate::localization::t(cx, "app.palette.group.view"),
                [
                    Command::new(
                        "view:quick",
                        crate::localization::t(cx, "app.cmd.view_quick"),
                    )
                    .icon(IconName::Maximize2)
                    .keys("enter"),
                    Command::new(
                        "view:select-all",
                        crate::localization::t(cx, "app.cmd.select_all_visible"),
                    )
                    .icon(IconName::SquareCheck)
                    .keys("ctrl-a"),
                    Command::new(
                        "view:clear",
                        crate::localization::t(cx, "app.cmd.clear_selection"),
                    )
                    .icon(IconName::X)
                    .keys("escape"),
                    Command::new(
                        "view:save",
                        crate::localization::t(cx, "app.cmd.save_view_as_collection"),
                    )
                    .icon(IconName::Plus),
                    Command::new(
                        "view:large",
                        crate::localization::t(cx, "app.cmd.view_icons_large"),
                    )
                    .icon(IconName::Image)
                    .keys("ctrl-shift-1"),
                    Command::new(
                        "view:medium",
                        crate::localization::t(cx, "app.cmd.view_icons_medium"),
                    )
                    .icon(IconName::LayoutGrid)
                    .keys("ctrl-shift-3"),
                    Command::new(
                        "view:small",
                        crate::localization::t(cx, "app.cmd.view_icons_small"),
                    )
                    .icon(IconName::Columns3)
                    .keys("ctrl-shift-4"),
                    Command::new("view:list", crate::localization::t(cx, "app.cmd.view_list"))
                        .icon(IconName::List)
                        .keys("ctrl-shift-5"),
                    Command::new(
                        "view:details",
                        crate::localization::t(cx, "app.cmd.view_details"),
                    )
                    .icon(IconName::Table)
                    .keys("ctrl-shift-6"),
                    Command::new(
                        "view:content",
                        crate::localization::t(cx, "app.cmd.view_content"),
                    )
                    .icon(IconName::AlignJustify)
                    .keys("ctrl-shift-8"),
                    Command::new(
                        "pane:details",
                        crate::localization::t(cx, "app.cmd.pane_details"),
                    )
                    .icon(IconName::PanelRight),
                    Command::new(
                        "pane:preview",
                        crate::localization::t(cx, "app.cmd.pane_preview"),
                    )
                    .icon(IconName::Image),
                    Command::new(
                        "pane:hidden",
                        crate::localization::t(cx, "app.cmd.pane_hidden"),
                    )
                    .icon(IconName::EyeOff),
                    Command::new(
                        "view:sidebar",
                        crate::localization::t(cx, "app.cmd.toggle_sidebar"),
                    )
                    .icon(IconName::PanelLeft)
                    .keys("ctrl-b"),
                    Command::new(
                        "view:extensions",
                        crate::localization::t(cx, "app.cmd.toggle_extensions"),
                    )
                    .icon(IconName::FileType),
                    Command::new(
                        "view:theme",
                        if dark {
                            crate::localization::t(cx, "app.cmd.theme_light")
                        } else {
                            crate::localization::t(cx, "app.cmd.theme_dark")
                        },
                    )
                    .icon(if dark { IconName::Sun } else { IconName::Moon }),
                ],
            )
            .group(
                crate::localization::t(cx, "app.palette.group.actions"),
                [
                    Command::new(
                        "act:toggle-fav",
                        crate::localization::t(cx, "app.cmd.toggle_favorite"),
                    )
                    .icon(IconName::Heart)
                    .keys("f"),
                    Command::new(
                        "act:star1",
                        crate::localization::t_args(cx, "app.cmd.set_stars", &[("n", "1")]),
                    )
                    .icon(IconName::Star)
                    .keys("1"),
                    Command::new(
                        "act:star2",
                        crate::localization::t_args(cx, "app.cmd.set_stars", &[("n", "2")]),
                    )
                    .icon(IconName::Star)
                    .keys("2"),
                    Command::new(
                        "act:star3",
                        crate::localization::t_args(cx, "app.cmd.set_stars", &[("n", "3")]),
                    )
                    .icon(IconName::Star)
                    .keys("3"),
                    Command::new(
                        "act:star4",
                        crate::localization::t_args(cx, "app.cmd.set_stars", &[("n", "4")]),
                    )
                    .icon(IconName::Star)
                    .keys("4"),
                    Command::new(
                        "act:star5",
                        crate::localization::t_args(cx, "app.cmd.set_stars", &[("n", "5")]),
                    )
                    .icon(IconName::Star)
                    .keys("5"),
                    Command::new(
                        "act:star0",
                        crate::localization::t(cx, "app.cmd.clear_stars"),
                    )
                    .icon(IconName::Star)
                    .keys("0"),
                    Command::new(
                        "act:copy-prompt",
                        crate::localization::t(cx, "app.cmd.copy_prompt"),
                    )
                    .icon(IconName::ClipboardCheck),
                    Command::new(
                        "act:copy-paths",
                        crate::localization::t(cx, "app.cmd.copy_paths"),
                    )
                    .icon(IconName::Copy),
                    Command::new("tag:add", crate::localization::t(cx, "app.cmd.add_tag"))
                        .icon(IconName::Tag),
                    Command::new(
                        "tag:remove",
                        crate::localization::t(cx, "app.cmd.remove_tag"),
                    )
                    .icon(IconName::X),
                    Command::new(
                        "similar:find",
                        crate::localization::t(cx, "app.cmd.find_similar"),
                    )
                    .icon(IconName::Search),
                    Command::new(
                        "compare:selected",
                        crate::localization::t(cx, "app.cmd.compare_selected"),
                    )
                    .icon(IconName::Columns2),
                    Command::new("act:undo", crate::localization::t(cx, "app.cmd.undo"))
                        .icon(IconName::Undo2)
                        .keys("ctrl-z"),
                ],
            )
            .group(
                crate::localization::t(cx, "app.palette.group.export"),
                [
                    Command::new(
                        "export:selected-csv",
                        crate::localization::t(cx, "app.cmd.export_selected_csv"),
                    )
                    .icon(IconName::Download),
                    Command::new(
                        "export:selected-json",
                        crate::localization::t(cx, "app.cmd.export_selected_json"),
                    )
                    .icon(IconName::Download),
                    Command::new(
                        "export:view-csv",
                        crate::localization::t(cx, "app.cmd.export_view_csv"),
                    )
                    .icon(IconName::Download),
                    Command::new(
                        "export:view-json",
                        crate::localization::t(cx, "app.cmd.export_view_json"),
                    )
                    .icon(IconName::Download),
                ],
            )
            .group(
                crate::localization::t(cx, "app.palette.group.sort"),
                [
                    Command::new("sort:name", crate::localization::t(cx, "app.cmd.sort_name"))
                        .icon(IconName::ArrowDownUp),
                    Command::new(
                        "sort:modified",
                        crate::localization::t(cx, "app.cmd.sort_modified"),
                    )
                    .icon(IconName::Clock),
                    Command::new(
                        "sort:captured",
                        crate::localization::t(cx, "app.cmd.sort_captured"),
                    )
                    .icon(IconName::Camera),
                    Command::new("sort:size", crate::localization::t(cx, "app.cmd.sort_size"))
                        .icon(IconName::FileImage),
                    Command::new(
                        "sort:resolution",
                        crate::localization::t(cx, "app.cmd.sort_resolution"),
                    )
                    .icon(IconName::Maximize2),
                    Command::new("sort:star", crate::localization::t(cx, "app.cmd.sort_star"))
                        .icon(IconName::Star),
                    Command::new(
                        "sort:fav",
                        crate::localization::t(cx, "app.cmd.sort_favorite"),
                    )
                    .icon(IconName::Heart),
                    Command::new(
                        "sort:rating",
                        crate::localization::t(cx, "app.cmd.sort_rating"),
                    )
                    .icon(IconName::Sparkles),
                    Command::new(
                        "sort:toggle",
                        crate::localization::t(cx, "app.cmd.sort_toggle"),
                    )
                    .icon(IconName::ArrowDownUp),
                ],
            )
            .group(
                crate::localization::t(cx, "app.palette.group.tagging"),
                [
                    Command::new(
                        "tag:retag-selected",
                        crate::localization::t(cx, "app.cmd.retag_selected"),
                    )
                    .icon(IconName::WandSparkles),
                    Command::new(
                        "tag:prioritize",
                        crate::localization::t(cx, "app.cmd.prioritize_tagging"),
                    )
                    .icon(IconName::ArrowUp),
                    Command::new(
                        "tag:queue-toggle",
                        crate::localization::t(cx, "app.cmd.toggle_tagging_queue"),
                    )
                    .icon(IconName::Pause),
                ],
            )
            .group(
                crate::localization::t(cx, "app.palette.group.library"),
                [
                    Command::new("scan:rescan", crate::localization::t(cx, "app.cmd.rescan"))
                        .icon(IconName::RefreshCw),
                    Command::new(
                        "scan:retry",
                        crate::localization::t(cx, "app.cmd.retry_tagging"),
                    )
                    .icon(IconName::WandSparkles),
                    Command::new(
                        "view:folder",
                        crate::localization::t(cx, "app.cmd.add_folder"),
                    )
                    .icon(IconName::FolderOpen),
                ],
            )
            .group(
                crate::localization::t(cx, "app.palette.group.maintenance"),
                [
                    Command::new(
                        "library:remove-selected",
                        crate::localization::t(cx, "app.cmd.remove_selected"),
                    )
                    .icon(IconName::Trash2),
                    Command::new(
                        "library:remove-selected-hash",
                        crate::localization::t(cx, "app.cmd.remove_selected_hash"),
                    )
                    .icon(IconName::Ban),
                    Command::new(
                        "library:open-ignores",
                        crate::localization::t(cx, "app.cmd.open_ignores"),
                    )
                    .icon(IconName::EyeOff),
                ],
            )
            .group(
                crate::localization::t(cx, "app.palette.group.backup"),
                [
                    Command::new(
                        "backup:now",
                        crate::localization::t(cx, "app.cmd.backup_now"),
                    )
                    .icon(IconName::Database),
                    Command::new(
                        "backup:restore",
                        crate::localization::t(cx, "app.cmd.backup_restore"),
                    )
                    .icon(IconName::History),
                    Command::new(
                        "backup:cancel-pending",
                        crate::localization::t(cx, "app.cmd.cancel_pending_restore"),
                    )
                    .icon(IconName::RotateCcw),
                    Command::new(
                        "backup:settings",
                        crate::localization::t(cx, "app.cmd.backup_settings"),
                    )
                    .icon(IconName::SlidersHorizontal),
                ],
            )
            .group(
                crate::localization::t(cx, "app.palette.group.organize"),
                [
                    Command::new(
                        "org:new-album",
                        crate::localization::t(cx, "app.cmd.new_album"),
                    )
                    .icon(IconName::FolderPlus),
                    Command::new(
                        "org:save-collection",
                        crate::localization::t(cx, "app.cmd.save_view_as_collection"),
                    )
                    .icon(IconName::Plus),
                ],
            )
            .group(
                crate::localization::t(cx, "app.palette.group.group"),
                [
                    Command::new(
                        "group:none",
                        crate::localization::t(cx, "app.cmd.group_none"),
                    )
                    .icon(IconName::LayoutGrid),
                    Command::new(
                        "group:modified",
                        crate::localization::t(cx, "app.cmd.group_modified"),
                    )
                    .icon(IconName::Clock),
                    Command::new(
                        "group:captured",
                        crate::localization::t(cx, "app.cmd.group_captured"),
                    )
                    .icon(IconName::Camera),
                    Command::new(
                        "group:source",
                        crate::localization::t(cx, "app.cmd.group_source"),
                    )
                    .icon(IconName::FolderOpen),
                    Command::new(
                        "group:rating",
                        crate::localization::t(cx, "app.cmd.group_rating"),
                    )
                    .icon(IconName::Star),
                ],
            )
            .on_run(move |value, _, cx| {
                let _ = run.update(cx, |app, cx| app.run_palette_command(value, cx));
            })
            .into_any_element()
        });
        let save_dialog = self.save_search_open.then(|| {
            let field = window.use_keyed_state("kanalib-save-search", cx, |window, cx| {
                TextInput::new(window, cx).placeholder_key("app.save_search.placeholder")
            });
            let close = this.clone();
            let submit = this.clone();
            let filter_label = crate::localization::filter_label(cx, &filter);
            let title = crate::localization::t(cx, "app.save_search.title");
            let label = crate::localization::t_args(
                cx,
                "app.save_search.label",
                &[("filter", &filter_label)],
            );
            let name_required = crate::localization::t(cx, "app.save_search.name_required");
            PromptDialog::new("kanalib-save-search", title, &field, move |_, cx| {
                let _ = close.update(cx, |app, cx| {
                    app.save_search_open = false;
                    cx.notify();
                });
            })
            .label(label)
            .submit(crate::localization::t(cx, "app.common.save"))
            .check(move |text| {
                if text.trim().is_empty() {
                    Err(name_required.clone())
                } else {
                    Ok(())
                }
            })
            .on_submit(move |text, _, cx| {
                let _ = submit.update(cx, |app, cx| app.confirm_save_search(text, cx));
            })
            .into_any_element()
        });
        let tag_dialog = self.tag_dialog.map(|mode| {
            let epoch = self.tag_dialog_epoch;
            let field = window.use_keyed_state(
                SharedString::from(format!("kanalib-tag-field-{epoch}")),
                cx,
                |window, cx| {
                    TextInput::new(window, cx).placeholder_key("app.tag_dialog.placeholder")
                },
            );
            let close = this.clone();
            let submit = this.clone();
            let count = self.tag_dialog_paths.len();
            let adding = mode == TagDialogMode::Add;
            let count_text = count.to_string();
            let title = crate::localization::t(
                cx,
                if adding {
                    "app.tag_dialog.add_title"
                } else {
                    "app.tag_dialog.remove_title"
                },
            );
            let label = crate::localization::t_args(
                cx,
                if adding {
                    "app.tag_dialog.add_label"
                } else {
                    "app.tag_dialog.remove_label"
                },
                &[("n", &count_text)],
            );
            let submit_text = crate::localization::t(
                cx,
                if adding {
                    "app.common.add"
                } else {
                    "app.common.remove"
                },
            );
            let name_required = crate::localization::t(cx, "app.tag_dialog.name_required");
            PromptDialog::new(
                SharedString::from(format!("kanalib-tag-dialog-{epoch}")),
                title,
                &field,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.tag_dialog = None;
                        app.tag_dialog_paths.clear();
                        cx.notify();
                    });
                },
            )
            .label(label)
            .submit(submit_text)
            .check(move |text| {
                if normalize_tag_name(text).is_empty() {
                    Err(name_required.clone())
                } else {
                    Ok(())
                }
            })
            .on_submit(move |text, _, cx| {
                let _ = submit.update(cx, |app, cx| app.apply_tag_dialog(text, cx));
            })
            .into_any_element()
        });
        let tag_rename_dialog = self.tag_rename.clone().map(|name| {
            let epoch = self.tag_rename_epoch;
            let initial = name.clone();
            let field_holder = window.use_keyed_state(
                SharedString::from(format!("kanalib-tag-rename-{epoch}")),
                cx,
                move |window, cx| {
                    let input = cx.new(|cx| {
                        TextInput::new(window, cx).placeholder_key("app.tag_rename.placeholder")
                    });
                    let value = initial.clone();
                    input.update(cx, |input, cx| input.set_text(value, cx));
                    input
                },
            );
            let field = field_holder.read(cx).clone();
            let close = this.clone();
            let submit = this.clone();
            let count = self
                .tag_vocab
                .iter()
                .find(|tag| tag.name == name)
                .map(|tag| tag.count)
                .unwrap_or(0);
            let count_text = count.to_string();
            let label = crate::localization::t_args(
                cx,
                "app.tag_rename.label",
                &[("name", &name), ("n", &count_text)],
            );
            let name_required = crate::localization::t(cx, "app.tag_dialog.name_required");
            PromptDialog::new(
                SharedString::from(format!("kanalib-tag-rename-dialog-{epoch}")),
                crate::localization::t(cx, "app.tag_rename.title"),
                &field,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.tag_rename = None;
                        cx.notify();
                    });
                },
            )
            .label(label)
            .submit(crate::localization::t(cx, "app.tag_rename.submit"))
            .check(move |text| {
                if normalize_tag_name(text).is_empty() {
                    Err(name_required.clone())
                } else {
                    Ok(())
                }
            })
            .on_submit(move |text, _, cx| {
                let _ = submit.update(cx, |app, cx| app.apply_tag_rename(text, cx));
            })
            .into_any_element()
        });
        let tag_merge_dialog = self.tag_merge.clone().map(|source| {
            let epoch = self.tag_merge_epoch;
            let field = window.use_keyed_state(
                SharedString::from(format!("kanalib-tag-merge-{epoch}")),
                cx,
                |window, cx| {
                    TextInput::new(window, cx).placeholder_key("app.tag_merge.placeholder")
                },
            );
            let close = this.clone();
            let submit = this.clone();
            let count = self
                .tag_vocab
                .iter()
                .find(|tag| tag.name == source)
                .map(|tag| tag.count)
                .unwrap_or(0);
            let check_source = source.clone();
            let count_text = count.to_string();
            let label = crate::localization::t_args(
                cx,
                "app.tag_merge.label",
                &[("source", &source), ("n", &count_text)],
            );
            let target_required = crate::localization::t(cx, "app.tag_merge.target_required");
            let same_name = crate::localization::t(cx, "app.tag_merge.same_name");
            PromptDialog::new(
                SharedString::from(format!("kanalib-tag-merge-dialog-{epoch}")),
                crate::localization::t(cx, "app.tag_merge.title"),
                &field,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.tag_merge = None;
                        cx.notify();
                    });
                },
            )
            .label(label)
            .submit(crate::localization::t(cx, "app.tag_merge.submit"))
            .check(move |text| {
                let name = normalize_tag_name(text);
                if name.is_empty() {
                    Err(target_required.clone())
                } else if name == normalize_tag_name(&check_source) {
                    Err(same_name.clone())
                } else {
                    Ok(())
                }
            })
            .on_submit(move |text, _, cx| {
                let _ = submit.update(cx, |app, cx| app.apply_tag_merge(text, cx));
            })
            .into_any_element()
        });
        let remove_source_dialog = self.source_remove_confirm.clone().map(|root| {
            let close = this.clone();
            let confirm = this.clone();
            let body = crate::localization::t_args(
                cx,
                "app.source_remove.body",
                &[("path", &root.display().to_string())],
            );
            ConfirmDialog::new(
                "remove-source-dialog",
                crate::localization::t(cx, "app.source_remove.title"),
                body,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.source_remove_confirm = None;
                        cx.notify();
                    });
                },
            )
            .confirm(crate::localization::t(cx, "app.common.remove_source"))
            .destructive()
            .on_confirm(move |_, cx| {
                let _ = confirm.update(cx, |app, cx| app.remove_source(root.clone(), cx));
            })
            .into_any_element()
        });
        let source_rename_dialog = self.source_rename.clone().map(|root| {
            let epoch = self.source_rename_epoch;
            let alias = source_aliases.get(&root).cloned().unwrap_or_default();
            let placeholder = source_label(&root, &source_aliases);
            let field_holder = window.use_keyed_state(
                SharedString::from(format!("source-rename-field-{epoch}")),
                cx,
                move |window, cx| {
                    let input = cx.new(|cx| TextInput::new(window, cx).placeholder(placeholder));
                    input.update(cx, |input, cx| input.set_text(alias, cx));
                    input
                },
            );
            let field = field_holder.read(cx).clone();
            let close = this.clone();
            let submit = this.clone();
            PromptDialog::new(
                SharedString::from(format!("source-rename-dialog-{epoch}")),
                crate::localization::t(cx, "app.source_rename.title"),
                &field,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.source_rename = None;
                        cx.notify();
                    });
                },
            )
            .label(crate::localization::t(cx, "app.source_rename.label"))
            .submit(crate::localization::t(cx, "app.common.save"))
            .on_submit(move |text, _, cx| {
                let _ = submit.update(cx, |app, cx| app.apply_source_rename(text, cx));
            })
            .into_any_element()
        });
        // F-035：添加网络来源（名称可空 + base URL）；字段随 epoch 重建，关闭时清空。
        let remote_add_dialog = self.remote_sources.add_kind.map(|kind| {
            let epoch = self.remote_sources.add_epoch;
            let name_field = window.use_keyed_state(
                SharedString::from(format!("remote-add-name-{epoch}")),
                cx,
                |window, cx| {
                    TextInput::new(window, cx).placeholder_key("app.remote_add.name_placeholder")
                },
            );
            let url_field = window.use_keyed_state(
                SharedString::from(format!("remote-add-url-{epoch}")),
                cx,
                |window, cx| TextInput::new(window, cx).placeholder(kind.url_placeholder()),
            );
            let primed = window.use_keyed_state(
                SharedString::from(format!("remote-add-primed-{epoch}")),
                cx,
                |_, _| false,
            );
            if !*primed.read(cx) {
                primed.update(cx, |primed, _| *primed = true);
                let focus = url_field.read(cx).focus_handle(cx);
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
            }
            let url_text = url_field.read(cx).text().to_string();
            let live_error = match validate_remote_url(&url_text) {
                Ok(_) => None,
                Err(_) if url_text.trim().is_empty() => None,
                Err(message) => Some(message),
            };
            let url_invalid = live_error.is_some();
            let error = self.remote_sources.add_error.clone().or(live_error);
            let ready = validate_remote_url(&url_text).is_ok();
            let close_app = this.clone();
            let close_name = name_field.clone();
            let close_url = url_field.clone();
            let submit_app = this.clone();
            let submit_name = name_field.clone();
            let submit_url = url_field.clone();
            let cancel_text = crate::localization::t(cx, "app.common.cancel");
            let add_text = crate::localization::t(cx, "app.common.add");
            let title = match kind {
                RemoteAddKind::Immich => crate::localization::t(cx, "app.remote_add.title_immich"),
                RemoteAddKind::WebDav => crate::localization::t(cx, "app.remote_add.title_webdav"),
            };
            let dialog = Dialog::new(
                SharedString::from(format!("remote-add-dialog-{epoch}")),
                title,
                move |_, cx| {
                    close_name.update(cx, |input, cx| input.set_text(String::new(), cx));
                    close_url.update(cx, |input, cx| input.set_text(String::new(), cx));
                    let _ = close_app.update(cx, |app, cx| {
                        app.remote_sources.add_kind = None;
                        app.remote_sources.add_error = None;
                        cx.notify();
                    });
                },
            )
            .detail(crate::localization::t(cx, "app.remote_add.detail"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted)
                            .child(crate::localization::t(cx, "app.remote_add.name_label")),
                    )
                    .child(Input::new(&name_field).clearable()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted)
                            .child(crate::localization::t(cx, "app.remote_add.url_label")),
                    )
                    .child(Input::new(&url_field).clearable().invalid(url_invalid)),
            );
            let dialog = match error {
                Some(message) => {
                    dialog.child(div().text_xs().text_color(colors.danger).child(message))
                }
                None => dialog,
            };
            dialog
                .action(move |close| {
                    Button::new(
                        SharedString::from(format!("remote-add-cancel-{epoch}")),
                        cancel_text,
                    )
                    .variant(ButtonVariant::Ghost)
                    .on_click(move |_, window, cx| close(window, cx))
                })
                .action(move |close| {
                    let submit_app = submit_app.clone();
                    let submit_name = submit_name.clone();
                    let submit_url = submit_url.clone();
                    Button::new(
                        SharedString::from(format!("remote-add-submit-{epoch}")),
                        add_text,
                    )
                    .primary()
                    .disabled(!ready)
                    .on_click(move |_, window, cx| {
                        let name_text = submit_name.read(cx).text().to_string();
                        let url_text = submit_url.read(cx).text().to_string();
                        let ok = submit_app.update(cx, |app, cx| {
                            app.submit_remote_add(kind, &name_text, &url_text, cx)
                        });
                        if ok {
                            close(window, cx);
                        }
                    })
                })
                .into_any_element()
        });
        // F-035：设置/清除远端凭据；输入框不回显已保存值，关闭即清空。
        let remote_api_key_dialog = self.remote_sources.api_key_target.and_then(|id| {
            let info = self
                .remote_sources
                .infos
                .iter()
                .find(|info| info.id == Some(id))?
                .clone();
            let epoch = self.remote_sources.api_key_epoch;
            let hint = RemoteAddKind::from_kind(info.kind);
            let field = window.use_keyed_state(
                SharedString::from(format!("remote-api-key-{epoch}")),
                cx,
                move |window, cx| match hint {
                    Some(RemoteAddKind::Immich) => TextInput::new(window, cx)
                        .placeholder_key("app.remote_key.immich_placeholder"),
                    Some(RemoteAddKind::WebDav) => TextInput::new(window, cx)
                        .placeholder_key("app.remote_key.webdav_placeholder"),
                    None => {
                        TextInput::new(window, cx).placeholder_key("app.remote_key.placeholder")
                    }
                },
            );
            let close = this.clone();
            let close_field = field.clone();
            let submit = this.clone();
            let submit_id = id;
            let kind_label: String = match hint {
                Some(RemoteAddKind::Immich) => {
                    crate::localization::t(cx, "app.remote_key.immich_label")
                }
                Some(RemoteAddKind::WebDav) => {
                    crate::localization::t(cx, "app.remote_key.webdav_label")
                }
                None => crate::localization::t(cx, "app.remote_key.kind_fallback"),
            }
            .to_string();
            let label = crate::localization::t_args(
                cx,
                "app.remote_key.label",
                &[("kind", &kind_label), ("name", &info.name)],
            );
            Some(
                PromptDialog::new(
                    SharedString::from(format!("remote-api-key-dialog-{epoch}")),
                    crate::localization::t(cx, "app.remote_key.title"),
                    &field,
                    move |_, cx| {
                        close_field.update(cx, |input, cx| input.set_text(String::new(), cx));
                        let _ = close.update(cx, |app, cx| {
                            app.remote_sources.api_key_target = None;
                            cx.notify();
                        });
                    },
                )
                .label(label)
                .submit(crate::localization::t(cx, "app.remote_key.submit"))
                .on_submit(move |text, _, cx| {
                    let _ =
                        submit.update(cx, |app, cx| app.save_remote_api_key(submit_id, text, cx));
                })
                .into_any_element(),
            )
        });
        let remote_remove_dialog = self.remote_sources.remove_confirm.map(|id| {
            let name = self
                .remote_sources
                .infos
                .iter()
                .find(|info| info.id == Some(id))
                .map(|info| info.name.clone())
                .unwrap_or_else(|| {
                    crate::localization::t_args(
                        cx,
                        "app.remote_remove.fallback_name",
                        &[("id", &id.to_string())],
                    )
                    .to_string()
                });
            let close = this.clone();
            let confirm = this.clone();
            let body =
                crate::localization::t_args(cx, "app.remote_remove.body", &[("name", &name)]);
            ConfirmDialog::new(
                "remove-remote-source-dialog",
                crate::localization::t(cx, "app.remote_remove.title"),
                body,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.remote_sources.remove_confirm = None;
                        cx.notify();
                    });
                },
            )
            .confirm(crate::localization::t(cx, "app.common.remove_source"))
            .destructive()
            .on_confirm(move |_, cx| {
                let _ = confirm.update(cx, |app, cx| app.remove_remote_source(id, cx));
            })
            .into_any_element()
        });
        let rescan_dialog = self.rescan_confirm.map(|origin| {
            let close = this.clone();
            let confirm = this.clone();
            let body = crate::localization::t_args(
                cx,
                "app.rescan.body",
                &[("n", &dedup_similar_count.to_string())],
            );
            ConfirmDialog::new(
                "rescan-dialog",
                crate::localization::t(cx, "app.rescan.title"),
                body,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.rescan_confirm = None;
                        cx.notify();
                    });
                },
            )
            .confirm(crate::localization::t(cx, "app.rescan.confirm"))
            .destructive()
            .on_confirm(move |_, cx| {
                let _ = confirm.update(cx, |app, cx| app.perform_rescan(origin, cx));
            })
            .into_any_element()
        });
        // F-073：缓存清理与数据库恢复原来分别直接执行 / 走原生 rfd 弹窗，
        // 统一接入项目内建确认层（Esc、焦点陷阱、危险按钮与返回焦点一致）。
        let cache_cleanup_dialog = self.cache_cleanup_confirm.map(|count| {
            let close = this.clone();
            let confirm = this.clone();
            let body = crate::localization::t_args(
                cx,
                "app.cache_cleanup.body",
                &[("n", &count.to_string())],
            );
            ConfirmDialog::new(
                "cache-cleanup-dialog",
                crate::localization::t(cx, "app.cache_cleanup.title"),
                body,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.cache_cleanup_confirm = None;
                        cx.notify();
                    });
                },
            )
            .confirm(crate::localization::t(cx, "app.cache_cleanup.confirm"))
            .destructive()
            .on_confirm(move |_, cx| {
                let _ = confirm.update(cx, |app, cx| {
                    app.cache_cleanup_confirm = None;
                    app.cleanup_cache(cx);
                });
            })
            .into_any_element()
        });
        let restore_dialog = self.restore_confirm.clone().map(|candidate| {
            let close = this.clone();
            let confirm = this.clone();
            let body = crate::localization::t_args(
                cx,
                "app.restore.body",
                &[("path", &candidate.display().to_string())],
            );
            ConfirmDialog::new(
                "restore-backup-dialog",
                crate::localization::t(cx, "app.restore.title"),
                body,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.restore_confirm = None;
                        cx.notify();
                    });
                },
            )
            .confirm(crate::localization::t(cx, "app.restore.confirm"))
            .destructive()
            .on_confirm(move |_, cx| {
                let _ = confirm.update(cx, |app, cx| {
                    app.restore_confirm = None;
                    app.begin_restore(candidate.clone(), cx);
                });
            })
            .into_any_element()
        });
        let tag_retag_dialog = self.tag_retag_confirm.clone().map(|pending| {
            let close = this.clone();
            let confirm = this.clone();
            let count = pending.paths.len();
            let scope = pending.scope;
            let body = crate::localization::t_args(
                cx,
                "app.retag.body",
                &[("scope", scope), ("n", &count.to_string())],
            );
            ConfirmDialog::new(
                "tag-retag-dialog",
                crate::localization::t(cx, "app.retag.title"),
                body,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.tag_retag_confirm = None;
                        cx.notify();
                    });
                },
            )
            .confirm(crate::localization::t(cx, "app.retag.confirm"))
            .on_confirm(move |_, cx| {
                let _ = confirm.update(cx, |app, cx| {
                    if let Some(pending) = app.tag_retag_confirm.take() {
                        app.start_retag(pending.paths, pending.scope, cx);
                    }
                    cx.notify();
                });
            })
            .into_any_element()
        });
        let cleanup_dialog = pending_cleanup.as_ref().map(|pending| {
            let close = this.clone();
            let confirm = this.clone();
            let roots = pending
                .roots
                .iter()
                .map(|root| source_label(root, &source_aliases))
                .collect::<Vec<_>>()
                .join(crate::localization::t(cx, "app.common.list_separator").as_ref());
            let count = pending.paths.len();
            let body = crate::localization::t_args(
                cx,
                "app.cleanup_missing.body",
                &[("n", &count.to_string()), ("roots", &roots)],
            );
            ConfirmDialog::new(
                "cleanup-missing-dialog",
                crate::localization::t(cx, "app.cleanup_missing.title"),
                body,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.state.cancel_pending_cleanup();
                        cx.notify();
                    });
                },
            )
            .confirm(crate::localization::t(cx, "app.cleanup_missing.confirm"))
            .destructive()
            .on_confirm(move |_, cx| {
                let _ = confirm.update(cx, |app, cx| {
                    match app.state.confirm_pending_cleanup() {
                        Ok(_) => app.clear_multi_selection(),
                        Err(error) => {
                            let message = crate::localization::t_args(
                                cx,
                                "app.cleanup_missing.failed",
                                &[("error", &format!("{error:#}"))],
                            )
                            .to_string();
                            app.state.set_error(message);
                        }
                    }
                    cx.notify();
                });
            })
            .into_any_element()
        });
        let remove_assets_dialog = self.remove_assets_confirm.clone().map(|request| {
            let close = this.clone();
            let confirm = this.clone();
            let count = request.paths.len();
            let note = if request.remember_hash {
                crate::localization::t(cx, "app.remove_assets.hash_note")
            } else {
                crate::localization::t(cx, "app.remove_assets.path_note")
            };
            let body = crate::localization::t_args(
                cx,
                "app.remove_assets.body",
                &[("n", &count.to_string()), ("note", note.as_ref())],
            );
            ConfirmDialog::new(
                "remove-assets-dialog",
                crate::localization::t(cx, "app.remove_assets.title"),
                body,
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.remove_assets_confirm = None;
                        cx.notify();
                    });
                },
            )
            .confirm(crate::localization::t(cx, "app.remove_assets.confirm"))
            .destructive()
            .on_confirm(move |_, cx| {
                let _ = confirm.update(cx, |app, cx| app.confirm_remove_from_library(cx));
            })
            .into_any_element()
        });
        let drop_dialog = self.drop_prompt.clone().map(|prompt| {
            let DropPrompt::AddSources { dirs, parents } = prompt;
            let mut lines = Vec::new();
            if !dirs.is_empty() {
                lines.push(
                    crate::localization::t_args(
                        cx,
                        "app.drop.add_dirs",
                        &[("n", &dirs.len().to_string())],
                    )
                    .to_string(),
                );
                for dir in dirs.iter().take(4) {
                    lines.push(format!("· {}", dir.display()));
                }
                if dirs.len() > 4 {
                    lines.push(
                        crate::localization::t_args(
                            cx,
                            "app.drop.more",
                            &[("n", &(dirs.len() - 4).to_string())],
                        )
                        .to_string(),
                    );
                }
            }
            if !parents.is_empty() {
                if !lines.is_empty() {
                    lines.push(String::new());
                }
                lines.push(
                    crate::localization::t_args(
                        cx,
                        "app.drop.add_parents",
                        &[("n", &parents.len().to_string())],
                    )
                    .to_string(),
                );
                for path in parents.iter().take(4) {
                    lines.push(format!("· {}", path.display()));
                }
                if parents.len() > 4 {
                    lines.push(
                        crate::localization::t_args(
                            cx,
                            "app.drop.more",
                            &[("n", &(parents.len() - 4).to_string())],
                        )
                        .to_string(),
                    );
                }
            }
            lines.push(String::new());
            lines.push(crate::localization::t(cx, "app.drop.index_note").to_string());
            let close = this.clone();
            let confirm = this.clone();
            ConfirmDialog::new(
                "drop-import-dialog",
                crate::localization::t(cx, "app.drop.title"),
                lines.join("\n"),
                move |_, cx| {
                    let _ = close.update(cx, |app, cx| {
                        app.drop_prompt = None;
                        cx.notify();
                    });
                },
            )
            .confirm(crate::localization::t(cx, "app.drop.confirm"))
            .on_confirm(move |_, cx| {
                let _ = confirm.update(cx, |app, cx| app.confirm_drop_prompt(cx));
            })
            .into_any_element()
        });
        let drop_overlay = self.drop_highlight.then(|| {
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .bg(colors.accent.opacity(0.10))
                .border_2()
                .border_color(colors.accent)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .child(
                    Icon::new(IconName::FolderPlus)
                        .size(IconSize::Lg)
                        .color(colors.accent),
                )
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.fg)
                        .child(crate::localization::t(cx, "app.drop.overlay_title")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted)
                        .child(crate::localization::t(cx, "app.drop.overlay_hint")),
                )
                .into_any_element()
        });
        let source_context_menu = self.source_menu.as_ref().map(|state| {
            ContextMenu::new(
                "source-context-global",
                source_menu(&state.root, this.clone(), cx),
            )
            .manual(Some((state.request, state.position)))
            .child(div().size(px(0.)))
            .into_any_element()
        });
        // 组织弹窗（智能集合重命名 / 相册增删改）：与其它弹窗一样挂在根节点。
        let org_dialog = self.render_org_dialog(window, cx, &this);
        let import_lab = self
            .import_lab_open
            .then(|| self.render_import_lab(&this, colors, cx));
        let titlebar = self.render_titlebar(
            &this,
            window,
            cx,
            &filter_title,
            visible_count,
            &search,
            colors,
        );
        let search_chips = self.render_search_chips(&this, colors);
        // F-067：底栏只读撤销栈快照；条目上限与内容由核心维护。
        let undo_depth = self.state.undo_depth();
        let undo_label = self.state.peek_undo_label();
        let status_bar = self.render_status_bar(
            &this,
            &status,
            error.as_deref(),
            scanning,
            device.as_deref(),
            queue_pending,
            queue_running,
            queue_error,
            &counts,
            &filter,
            undo_depth,
            undo_label.as_deref(),
            window_width,
            colors,
            cx,
        );
        let search_blur = search.clone();
        let shell =
            div()
                .flex()
                .flex_col()
                .relative()
                .w_full()
                .h_full()
                .bg(colors.bg)
                .text_color(colors.fg)
                .font_family(cx.theme().font_family.clone())
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    let handle = search_blur.read(cx).focus_handle(cx);
                    if window.focused(cx) == Some(handle) {
                        window.blur(cx);
                    }
                })
                .child(titlebar)
                .children(search_chips)
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.))
                        .w_full()
                        .flex()
                        .flex_row()
                        .child(sidebar)
                        .child(content)
                        .children(inspector),
                )
                .child(status_bar)
                .children(palette)
                .children(save_dialog)
                .children(tag_dialog)
                .children(tag_rename_dialog)
                .children(tag_merge_dialog)
                .children(remove_source_dialog)
                .children(rescan_dialog)
                .children(cache_cleanup_dialog)
                .children(restore_dialog)
                .children(tag_retag_dialog)
                .children(source_rename_dialog)
                .children(remote_add_dialog)
                .children(remote_api_key_dialog)
                .children(remote_remove_dialog)
                .children(source_context_menu)
                .children(cleanup_dialog)
                .children(remove_assets_dialog)
                .children(drop_dialog)
                .children(drop_overlay)
                .children(org_dialog)
                .children(import_lab)
                .child(ToastViewport::new("kanalib-toasts", &self.toaster))
                .on_action(cx.listener(|this, _: &OpenPalette, _, cx| {
                    if !this.palette_open && this.viewer_at.is_some() {
                        this.close_viewer(cx);
                    }
                    this.palette_open = !this.palette_open;
                    cx.notify();
                }))
                .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                    this.set_show_sidebar(!this.show_sidebar, cx);
                }))
                .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                    this.focus_search(window, cx);
                }))
                .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.navigate(-1, cx)))
                .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.navigate(1, cx)))
                .on_action(cx.listener(|this, _: &SelectPrevRow, _, cx| {
                    this.navigate(-(this.grid_columns as isize), cx);
                }))
                .on_action(cx.listener(|this, _: &SelectNextRow, _, cx| {
                    this.navigate(this.grid_columns as isize, cx);
                }))
                .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.select_edge(false, cx)))
                .on_action(cx.listener(|this, _: &SelectLast, _, cx| this.select_edge(true, cx)))
                .on_action(cx.listener(|this, _: &SelectAllVisible, _, cx| {
                    this.select_all_visible(cx);
                }))
                .on_action(cx.listener(|this, _: &ClearSelection, _, cx| this.clear_selection(cx)))
                // F-004：结果视图里 Esc 先关快速查看，再回到图库；图库里仍是清除选择。
                // F-070：从标签页「查看图片」进入的图库视图，Esc 先返回标签管理。
                .on_action(cx.listener(|this, _: &CloseSimilar, _, cx| {
                    if this.tag_return_pending
                        && this.screen == Screen::Library
                        && this.viewer_at.is_none()
                    {
                        this.return_to_tag_manager(cx);
                    } else if this.screen == Screen::Similar && this.viewer_at.is_none() {
                        this.close_similar(cx);
                    } else {
                        this.clear_selection(cx);
                    }
                }))
                .on_action(cx.listener(|this, _: &OpenQuickView, _, cx| this.open_quick_view(cx)))
                .on_action(cx.listener(|this, _: &ToggleFavorite, _, cx| this.toggle_favorite(cx)))
                .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo_last(cx)))
                .on_action(cx.listener(|this, _: &Rate0, _, cx| this.apply_star(0, cx)))
                .on_action(cx.listener(|this, _: &Rate1, _, cx| this.apply_star(1, cx)))
                .on_action(cx.listener(|this, _: &Rate2, _, cx| this.apply_star(2, cx)))
                .on_action(cx.listener(|this, _: &Rate3, _, cx| this.apply_star(3, cx)))
                .on_action(cx.listener(|this, _: &Rate4, _, cx| this.apply_star(4, cx)))
                .on_action(cx.listener(|this, _: &Rate5, _, cx| this.apply_star(5, cx)))
                .on_action(cx.listener(|this, _: &ViewIconsLarge, _, cx| {
                    this.set_view_mode(ViewMode::IconsLarge, cx)
                }))
                .on_action(cx.listener(|this, _: &ViewIconsMedium, _, cx| {
                    this.set_view_mode(ViewMode::IconsMedium, cx)
                }))
                .on_action(cx.listener(|this, _: &ViewIconsSmall, _, cx| {
                    this.set_view_mode(ViewMode::IconsSmall, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &ViewList, _, cx| this.set_view_mode(ViewMode::List, cx)),
                )
                .on_action(cx.listener(|this, _: &ViewDetails, _, cx| {
                    this.set_view_mode(ViewMode::Details, cx)
                }))
                .on_action(cx.listener(|this, _: &ViewContent, _, cx| {
                    this.set_view_mode(ViewMode::Content, cx)
                }))
                // F-036：外部文件拖拽。进入时显示遮罩，释放时按路径类型分流；
                // 取消（Esc/离开窗口）只清除遮罩，不产生任何副作用。
                .on_drop::<ExternalPaths>({
                    let this_drop = this.clone();
                    move |paths: &ExternalPaths, _, cx| {
                        let paths = paths.paths().to_vec();
                        let _ = this_drop.update(cx, |app, cx| app.handle_external_drop(paths, cx));
                    }
                })
                .on_drag_move::<ExternalPaths>({
                    let this_enter = this.clone();
                    move |_event, _, cx| {
                        let _ = this_enter.update(cx, |app, cx| {
                            if !app.drop_highlight {
                                app.drop_highlight = true;
                                cx.notify();
                            }
                        });
                    }
                })
                .on_file_drop_exit({
                    let this_exit = this.clone();
                    move |_event, _, cx| {
                        let _ = this_exit.update(cx, |app, cx| {
                            if app.drop_highlight {
                                app.drop_highlight = false;
                                cx.notify();
                            }
                        });
                    }
                });
        if self.focus_viewer_pending && self.viewer_at.is_some() {
            window.focus(&self.viewer_focus, cx);
            self.focus_viewer_pending = false;
        }
        if self.focus_grid_pending
            && (self.screen == Screen::Library || self.screen == Screen::Similar)
            && !self.palette_open
            && self.viewer_at.is_none()
            && !self.save_search_open
            && self.tag_dialog.is_none()
            && self.tag_rename.is_none()
            && self.tag_merge.is_none()
            && self.source_remove_confirm.is_none()
            && self.source_rename.is_none()
            && self.rescan_confirm.is_none()
            && self.tag_retag_confirm.is_none()
            && self.remote_sources.add_kind.is_none()
            && self.remote_sources.api_key_target.is_none()
            && self.remote_sources.remove_confirm.is_none()
        {
            window.focus(&self.grid_focus, cx);
            self.focus_grid_pending = false;
        }
        if ui_metrics {
            log::info!(
                "ui render build: ms={:.2}",
                render_started.elapsed().as_secs_f64() * 1000.0
            );
        }
        if let Some(probe) = self.search_frame_probe.take() {
            window.on_next_frame(move |_, _| {
                log::info!(
                    "search timing: ui_input_to_frame_ms={:.1} visible_ms={:.1} \
                     run_search_ms={:.1} hits={}",
                    probe.input_at.elapsed().as_secs_f64() * 1000.0,
                    probe.visible_ms,
                    probe.run_ms,
                    probe.hits
                );
            });
        }
        // 整棵树共用一个有界图片缓存：子树里所有 img 都走它，不再进无上限的全局 asset cache。
        image_cache(self.thumb_cache.clone()).size_full().child(
            FocusScope::new(&self.root_focus)
                .root()
                .node("kanalib-root-focus", Role::Group, "Kanalib", None)
                .size_full()
                .child(shell),
        )
    }
}
