//! flat-console-core: platform-agnostic heart of the FlatMMO market browser.
//!
//! Shared between the native TUI (`flat-console`) and the wasm browser build
//! (`flat-console-web`). Contains models, state, market intelligence and all
//! ratatui rendering; no I/O.

pub mod app;
pub mod endpoints;
pub mod event;
pub mod keys;
pub mod market;
pub mod models;
pub mod search;
pub mod store;
pub mod ui;
