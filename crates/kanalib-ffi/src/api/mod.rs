pub mod actions;
pub mod backup;
pub mod collections;
pub mod dedup;
pub mod library;
pub mod saved_searches;
pub mod settings;
pub mod sources;
pub mod types;

pub use actions::*;
pub use backup::*;
pub use collections::*;
pub use dedup::*;
pub use library::*;
pub use saved_searches::*;
pub use settings::*;
pub use sources::*;
pub use types::*;

#[cfg(test)]
mod tests;
