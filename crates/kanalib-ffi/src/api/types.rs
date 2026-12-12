use serde::{Deserialize, Serialize};

/// One tag hit shown on a wall tile or in the inspector.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagItemDto {
    pub name: String,
    pub category: String,
    pub score: f32,
    pub manual: bool,
}

/// A wall item flattened for Flutter; paths are UTF-8 strings on purpose.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WallItemDto {
    pub id: String,
    pub path: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub group: String,
    pub rating: String,
    pub star: u8,
    pub favorite: bool,
    pub bytes: u64,
    pub mtime: u64,
    pub captured_at: Option<u64>,
    pub thumb_256: Option<String>,
    pub thumb_512: Option<String>,
    pub tags: Vec<TagItemDto>,
    pub metadata_json: String,
    pub phash: Option<String>,
    pub library_root: String,
}

/// Sidebar tag facet with a representative cover image.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TagFacetDto {
    pub name: String,
    pub category: String,
    pub count: u32,
    pub cover_path: Option<String>,
    pub cover_thumb: Option<String>,
}

/// Rating or group bucket facet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BucketFacetDto {
    pub key: String,
    pub label: String,
    pub count: u32,
    pub cover_thumb: Option<String>,
}

/// Library-wide counters and undo affordance used by the Flutter shell.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LibrarySummaryDto {
    pub total_items: u32,
    pub favorite_count: u32,
    pub roots: Vec<String>,
    pub rating_counts: Vec<BucketFacetDto>,
    pub group_facets: Vec<BucketFacetDto>,
    pub tag_facets: Vec<TagFacetDto>,
    pub can_undo: bool,
    pub undo_label: Option<String>,
    pub scanning: bool,
    pub status_text: String,
    pub revision: u64,
}

/// Wall query parameters; every field is directly representable in Dart.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WallQueryDto {
    pub q: Option<String>,
    pub tag: Option<String>,
    pub group: Option<String>,
    pub rating: Option<String>,
    pub favorite_only: bool,
    pub sort: String,
    pub ascending: bool,
    pub seed: i64,
    pub offset: u32,
    pub limit: u32,
}

/// One page of wall items plus enough metadata for infinite scrolling.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WallPageDto {
    pub items: Vec<WallItemDto>,
    pub total: u32,
    pub has_more: bool,
    pub revision: u64,
}

/// Scan progress snapshot; also bumped by watcher-driven library changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScanStatusDto {
    pub scanning: bool,
    pub phase: String,
    pub discovered: u64,
    pub processed: u64,
    pub total: u64,
    pub status_text: String,
    pub revision: u64,
}

/// Result of a mutating library action.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ActionResultDto {
    pub affected: u32,
    pub can_undo: bool,
    pub undo_label: Option<String>,
    pub message: String,
    pub revision: u64,
}
