//! Flutter Rust Bridge adapter for the Kanalib desktop client.
//!
//! Every function exported to Dart lives under [`api`] and uses only
//! FRB-friendly primitives. The GPUI UI in `kanalib-ui` stays untouched while
//! the Flutter desktop client is migrated in.

pub mod api;

mod aggregate;

#[allow(
    clippy::all,
    clippy::undocumented_unsafe_blocks,
    unreachable_pub,
    rustdoc::all
)]
mod frb_generated; /* AUTO INJECTED BY flutter_rust_bridge. This line may not be accurate, and you can change it according to your needs. */
