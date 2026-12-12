//! Internal aggregation helpers for the read-side FFI DTOs.

#[derive(Default)]
pub(crate) struct BucketAccumulator {
    pub(crate) count: u32,
    pub(crate) cover_thumb: Option<String>,
}

#[derive(Default)]
pub(crate) struct TagAccumulator {
    pub(crate) count: u32,
    pub(crate) cover_path: Option<String>,
    pub(crate) cover_thumb: Option<String>,
}
