//! 智能集合（SavedSearch）CRUD。

use std::path::PathBuf;

use anyhow::{Result, bail};
use kanalib_core::model::{Filter, SavedSearch, SavedSearchView};

use super::library::runtime;
use super::types::{SavedSearchDto, SavedSearchViewDto};

fn filter_parts(filter: &Filter) -> (String, Option<String>) {
    match filter {
        Filter::All => ("all".to_string(), None),
        Filter::Untagged => ("untagged".to_string(), None),
        Filter::Failed => ("failed".to_string(), None),
        Filter::Damaged => ("damaged".to_string(), None),
        Filter::Favorites => ("favorites".to_string(), None),
        Filter::Rating(value) => ("rating".to_string(), Some(value.clone())),
        Filter::Group(value) => ("group".to_string(), Some(value.clone())),
        Filter::Tag(value) => ("tag".to_string(), Some(value.clone())),
        Filter::Source(path) => (
            "source".to_string(),
            Some(path.to_string_lossy().to_string()),
        ),
    }
}

fn filter_from_parts(kind: &str, value: Option<String>) -> Result<Filter> {
    let kind = kind.trim().to_ascii_lowercase();
    let need_value = |value: Option<String>| -> Result<String> {
        value
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow::anyhow!("筛选条件 {kind} 缺少值"))
    };
    Ok(match kind.as_str() {
        "" | "all" => Filter::All,
        "untagged" => Filter::Untagged,
        "failed" => Filter::Failed,
        "damaged" => Filter::Damaged,
        "favorites" | "favorite" | "favs" => Filter::Favorites,
        "rating" => Filter::Rating(need_value(value)?),
        "group" => Filter::Group(need_value(value)?),
        "tag" => Filter::Tag(need_value(value)?),
        "source" => Filter::Source(PathBuf::from(need_value(value)?)),
        other => bail!("未知筛选条件：{other}"),
    })
}

fn view_from_dto(view: Option<SavedSearchViewDto>) -> SavedSearchView {
    match view {
        Some(view) => SavedSearchView {
            sort_key: view.sort_key,
            sort_ascending: view.sort_ascending,
            view_mode: view.view_mode,
            pane_mode: view.pane_mode,
            show_sidebar: view.show_sidebar,
            show_extensions: view.show_extensions,
        },
        None => SavedSearchView::default(),
    }
}

fn view_to_dto(view: &SavedSearchView) -> SavedSearchViewDto {
    SavedSearchViewDto {
        sort_key: view.sort_key.clone(),
        sort_ascending: view.sort_ascending,
        view_mode: view.view_mode.clone(),
        pane_mode: view.pane_mode.clone(),
        show_sidebar: view.show_sidebar,
        show_extensions: view.show_extensions,
    }
}

fn saved_search_to_dto(saved: &SavedSearch) -> SavedSearchDto {
    let (filter_kind, filter_value) = filter_parts(&saved.filter);
    SavedSearchDto {
        id: saved.id,
        name: saved.name.clone(),
        filter_kind,
        filter_value,
        query: saved.query.clone(),
        view: view_to_dto(&saved.view),
        pinned: saved.pinned,
        position: saved.position,
        updated_at: saved.updated_at,
    }
}

pub fn list_saved_searches() -> Result<Vec<SavedSearchDto>> {
    let rt = runtime()?;
    let shared = rt
        .state
        .shared
        .lock()
        .map_err(|_| anyhow::anyhow!("library state lock poisoned"))?;
    Ok(shared
        .saved_searches
        .iter()
        .map(saved_search_to_dto)
        .collect())
}

pub fn save_saved_search(
    name: String,
    filter_kind: String,
    filter_value: Option<String>,
    query: String,
    view: Option<SavedSearchViewDto>,
) -> Result<SavedSearchDto> {
    let rt = runtime()?;
    let filter = filter_from_parts(&filter_kind, filter_value)?;
    let saved =
        rt.state
            .save_saved_search_with_view(&name, &filter, &query, &view_from_dto(view))?;
    rt.bump_revision();
    Ok(saved_search_to_dto(&saved))
}

pub fn update_saved_search(
    id: i64,
    filter_kind: String,
    filter_value: Option<String>,
    query: String,
    view: Option<SavedSearchViewDto>,
) -> Result<SavedSearchDto> {
    let rt = runtime()?;
    let filter = filter_from_parts(&filter_kind, filter_value)?;
    let saved = rt
        .state
        .update_saved_search(id, &filter, &query, &view_from_dto(view))?;
    rt.bump_revision();
    Ok(saved_search_to_dto(&saved))
}

pub fn rename_saved_search(id: i64, name: String) -> Result<SavedSearchDto> {
    let rt = runtime()?;
    let saved = rt.state.rename_saved_search(id, &name)?;
    rt.bump_revision();
    Ok(saved_search_to_dto(&saved))
}

pub fn set_saved_search_pinned(id: i64, pinned: bool) -> Result<SavedSearchDto> {
    let rt = runtime()?;
    let saved = rt.state.set_saved_search_pinned(id, pinned)?;
    rt.bump_revision();
    Ok(saved_search_to_dto(&saved))
}

pub fn reorder_saved_searches(ordered_ids: Vec<i64>) -> Result<()> {
    let rt = runtime()?;
    rt.state.reorder_saved_searches(&ordered_ids)?;
    rt.bump_revision();
    Ok(())
}

pub fn delete_saved_search(id: i64) -> Result<()> {
    let rt = runtime()?;
    rt.state.delete_saved_search(id)?;
    rt.bump_revision();
    Ok(())
}
