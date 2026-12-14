//! Performance measurement on the developer's machine and prediction for
//! other known machines.
//!
//! `benchmark` measures a scene: GPU time per pass at several resolutions,
//! CPU time of frame building, render encoding and each simulation phase,
//! and the host's hardware. The report is a versioned JSON document.
pub mod benchmark;
pub mod cli;
pub mod hardware;
pub mod host;
pub mod predict;

/// The latest results of this session, for the editor's panel.
#[derive(Default)]
pub struct Recent {
    /// Project-relative path of the last benchmark report written.
    pub report: Option<String>,
    /// The last prediction made.
    pub prediction: Option<serde_json::Value>,
}
