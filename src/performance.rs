//! Performance measurement on the developer's machine and prediction for
//! other known machines.
//!
//! `benchmark` measures a scene: GPU time per pass at several resolutions,
//! CPU time of frame building, render encoding and each simulation phase,
//! and the host's hardware. The report is a versioned JSON document.
pub mod benchmark;
pub mod cli;
pub mod host;
