#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
//! Efficient Timer: a tactical desktop clock, alarm, timer, stopwatch and world
//! clock suite built as a single native Rust binary on `eframe`/`egui`.
//!
//! Architecture:
//! - [`daemon`] owns all timing state on a background thread and never pauses
//!   when the window is hidden.
//! - [`ntp`] implements RFC 4330 SNTP with strict validation.
//! - [`timing`] holds the monotonic timer/alarm/stopwatch state machines.
//! - [`ui`] renders the tactical 2000s-classic interface.

pub mod app;
pub mod audio;
pub mod cities;
pub mod clock;
pub mod config;
pub mod daemon;
pub mod format;
pub mod icon;
pub mod logging;
pub mod mem;
pub mod ntp;
pub mod parser;
pub mod single_instance;
pub mod timing;
pub mod tray;
pub mod ui;
