#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

//! Efficient Timer entry point: resolves app directories, loads the config and
//! starts the eframe event loop.

use std::path::PathBuf;

use eframe::egui;

use efficient_timer::app::EfficientTimerApp;
use efficient_timer::config::Config;
use efficient_timer::logging;
use efficient_timer::single_instance::{self, InstanceOutcome};

fn main() -> eframe::Result {
    let dirs = directories::ProjectDirs::from("com", "EfficientTimer", "Efficient Timer");
    let (config_dir, log_dir) = match &dirs {
        Some(dirs) => (
            dirs.config_dir().to_path_buf(),
            dirs.data_local_dir().join("logs"),
        ),
        None => (PathBuf::from(".efficient-timer"), PathBuf::from("logs")),
    };
    let config_path = config_dir.join("config.toml");
    let _logging = logging::init(&log_dir);
    // A second launch focuses the running window (Windows) and exits quietly.
    let _instance_lock = match single_instance::acquire(&config_dir) {
        InstanceOutcome::Primary(lock) => lock,
        InstanceOutcome::AlreadyRunning => return Ok(()),
    };
    let (config, startup_warning) = Config::load(&config_path);

    let viewport = egui::ViewportBuilder::default()
        .with_title("Efficient Timer")
        .with_inner_size(config.window_size.unwrap_or([560.0, 540.0]))
        .with_min_inner_size([480.0, 440.0])
        .with_decorations(config.native_frame)
        .with_resizable(true)
        .with_icon(egui::IconData {
            rgba: efficient_timer::icon::clock_icon_rgba(64),
            width: 64,
            height: 64,
        });

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Efficient Timer",
        options,
        Box::new(move |cc| {
            Ok(Box::new(EfficientTimerApp::new(
                cc,
                config,
                config_path,
                startup_warning,
            )))
        }),
    )
}
