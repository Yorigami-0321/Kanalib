//! Full tag vocabulary management.

use anyhow::{Result, anyhow};

use super::library::{Runtime, runtime};
use super::types::TagVocabularyItemDto;

fn touch_library(rt: &Runtime) -> Result<()> {
    rt.invalidate_summary_cache();
    rt.bump_revision();
    let snapshot = super::library::status_snapshot(&rt.state)?;
    rt.observe_revision(
        snapshot.shared_revision,
        snapshot.asset_count,
        snapshot.scanning,
        snapshot.scan_done,
    );
    Ok(())
}

pub fn list_tag_vocabulary() -> Result<Vec<TagVocabularyItemDto>> {
    let rt = runtime()?;
    let blocked = {
        let shared = rt
            .state
            .shared
            .lock()
            .map_err(|_| anyhow!("library state lock poisoned"))?;
        shared.blocked_tags.clone()
    };
    Ok(rt
        .state
        .tag_vocabulary()?
        .into_iter()
        .map(|tag| TagVocabularyItemDto {
            blocked: blocked.contains(&tag.name),
            name: tag.name,
            category: tag.category,
            count: u32::try_from(tag.count).unwrap_or(u32::MAX),
            manual_count: u32::try_from(tag.manual_count).unwrap_or(u32::MAX),
        })
        .collect())
}

pub fn set_tag_blocked(name: String, blocked: bool) -> Result<()> {
    let rt = runtime()?;
    rt.state.set_tag_blocked(&name, blocked)?;
    touch_library(&rt)
}

pub fn rename_tag(old_name: String, new_name: String) -> Result<u64> {
    let rt = runtime()?;
    let affected = rt.state.rename_tag(&old_name, &new_name)?;
    touch_library(&rt)?;
    Ok(u64::try_from(affected).unwrap_or(u64::MAX))
}

pub fn merge_tags(source: String, target: String) -> Result<u64> {
    let rt = runtime()?;
    let affected = rt.state.merge_tags(&source, &target)?;
    touch_library(&rt)?;
    Ok(u64::try_from(affected).unwrap_or(u64::MAX))
}
