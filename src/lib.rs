//! dupehunt — duplicate file finder library.
//!
//! The binary in `main.rs` is a thin CLI over these modules so that the core
//! logic can be unit-tested.

pub mod actions;
pub mod cache;
pub mod dupes;
pub mod hashing;
pub mod imghash;
pub mod report;
pub mod scan;
pub mod similar;
pub mod util;
