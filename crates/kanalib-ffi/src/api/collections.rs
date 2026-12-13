//! 手动相册（`collections` 表）CRUD 与资产关系。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use kanalib_core::model::{Asset, Collection};

use super::library::{Runtime, action_result, runtime};
use super::types::CollectionDto;

fn finish_mutation(rt: &Runtime, affected: usize) -> Result<u64> {
    rt.invalidate_summary_cache();
    rt.bump_revision();
    let result = action_result(rt, affected)?;
    Ok(u64::from(result.affected))
}

fn collection_dto(collection: &Collection, cover: Option<&Asset>) -> CollectionDto {
    let cover_path = cover.map(|asset| asset.path.to_string_lossy().to_string());
    let cover_thumb_256 = cover
        .and_then(|asset| asset.tile_thumb.as_ref().or(asset.thumb.as_ref()))
        .map(|path| path.to_string_lossy().to_string());
    let cover_thumb_512 = cover
        .and_then(|asset| asset.thumb.as_ref())
        .map(|path| path.to_string_lossy().to_string());
    CollectionDto {
        id: collection.id,
        name: collection.name.clone(),
        count: u64::try_from(collection.asset_count).unwrap_or(u64::MAX),
        cover_path,
        cover_thumb_256,
        cover_thumb_512,
    }
}

fn with_cover(rt: &Runtime, collection: Collection) -> Result<CollectionDto> {
    let first = rt.state.collection_paths(collection.id)?.into_iter().next();
    let Some(first) = first else {
        return Ok(collection_dto(&collection, None));
    };
    let assets = Arc::clone(
        &rt.state
            .shared
            .lock()
            .map_err(|_| anyhow::anyhow!("library state lock poisoned"))?
            .assets,
    );
    let assets = assets
        .read()
        .map_err(|_| anyhow::anyhow!("asset list lock poisoned"))?;
    Ok(collection_dto(
        &collection,
        assets.iter().find(|asset| asset.path == first),
    ))
}

pub fn list_collections() -> Result<Vec<CollectionDto>> {
    let rt = runtime()?;
    rt.state
        .collections()?
        .into_iter()
        .map(|collection| with_cover(&rt, collection))
        .collect()
}

pub fn create_collection(name: String) -> Result<CollectionDto> {
    let rt = runtime()?;
    let collection = rt.state.create_collection(&name)?;
    finish_mutation(&rt, 1)?;
    with_cover(&rt, collection)
}

pub fn rename_collection(id: i64, name: String) -> Result<()> {
    let rt = runtime()?;
    rt.state.rename_collection(id, &name)?;
    finish_mutation(&rt, 1)?;
    Ok(())
}

pub fn delete_collection(id: i64) -> Result<()> {
    let rt = runtime()?;
    rt.state.delete_collection(id)?;
    finish_mutation(&rt, 1)?;
    Ok(())
}

pub fn get_asset_collections(path: String) -> Result<Vec<i64>> {
    let rt = runtime()?;
    Ok(rt
        .state
        .asset_collections(Path::new(&path))?
        .into_iter()
        .map(|collection| collection.id)
        .collect())
}

pub fn add_assets_to_collection(id: i64, paths: Vec<String>) -> Result<u64> {
    let rt = runtime()?;
    if paths.is_empty() {
        return Ok(0);
    }
    let paths = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let added = rt.state.add_assets_to_collection(id, &paths)?;
    finish_mutation(&rt, added)
}

pub fn remove_assets_from_collection(id: i64, paths: Vec<String>) -> Result<u64> {
    let rt = runtime()?;
    if paths.is_empty() {
        return Ok(0);
    }
    let paths = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let removed = rt.state.remove_assets_from_collection(id, &paths)?;
    finish_mutation(&rt, removed)
}

pub fn export_collection_paths(id: i64, dest_path: String) -> Result<u64> {
    let rt = runtime()?;
    let written = rt
        .state
        .export_collection_paths(id, Path::new(&dest_path))?;
    Ok(u64::try_from(written).unwrap_or(u64::MAX))
}
