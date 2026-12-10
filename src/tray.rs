//! System tray integration.
//!
//! Windows/macOS use `tray-icon` (the native context menu is muda, re-exported
//! through tray-icon so the versions always match). Linux uses `ksni`
//! (StatusNotifierItem over D-Bus) on a dedicated thread, which never conflicts
//! with winit or GTK.

use crossbeam_channel::Receiver;

/// Actions the tray can request from the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    /// Toggle the main window.
    ShowHide,
    /// Start a 5-minute quick timer.
    QuickTimer,
    /// Dismiss the active alert.
    DismissAlert,
    /// Snooze the active alert by 5 minutes.
    SnoozeAlert,
    /// Exit the application.
    Quit,
}

/// Owns the platform tray resources and exposes queued actions.
pub struct TrayHandle {
    actions: Receiver<TrayAction>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    _tray: Option<tray_icon::TrayIcon>,
}

impl TrayHandle {
    /// Drain pending tray actions.
    pub fn poll(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(action) = self.actions.try_recv() {
            actions.push(action);
        }
        actions
    }
}

/// Create the system tray.
///
/// On Windows/macOS this must be called from the main thread, after the event
/// loop exists (i.e. from the eframe creation closure or a UI callback).
pub fn spawn_tray(ctx: egui::Context) -> TrayHandle {
    let (tx, actions) = crossbeam_channel::bounded(16);

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let tray = native::spawn(tx, ctx);
        TrayHandle {
            actions,
            _tray: tray,
        }
    }

    #[cfg(target_os = "linux")]
    {
        linux::spawn(tx, ctx);
        TrayHandle { actions }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (tx, ctx);
        TrayHandle { actions }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod native {
    use std::sync::Arc;

    use crossbeam_channel::Sender;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    use super::TrayAction;

    pub fn spawn(tx: Sender<TrayAction>, ctx: egui::Context) -> Option<TrayIcon> {
        let menu = Menu::new();
        let open = MenuItem::with_id("open", "Open / Hide", true, None);
        let quick = MenuItem::with_id("quick", "Quick Timer (5 min)", true, None);
        let dismiss = MenuItem::with_id("dismiss", "Dismiss Alert", true, None);
        let snooze = MenuItem::with_id("snooze", "Snooze 5 min", true, None);
        let quit = MenuItem::with_id("quit", "Quit", true, None);
        let separator = PredefinedMenuItem::separator();
        let results = [
            menu.append(&open),
            menu.append(&quick),
            menu.append(&dismiss),
            menu.append(&snooze),
            menu.append(&separator),
            menu.append(&quit),
        ];
        if results.iter().any(Result::is_err) {
            tracing::warn!("could not assemble the tray menu");
            return None;
        }

        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Efficient Timer");
        let size = 32;
        match Icon::from_rgba(crate::icon::clock_icon_rgba(size), size, size) {
            Ok(icon) => builder = builder.with_icon(icon),
            Err(err) => tracing::warn!("invalid tray icon: {err}"),
        }
        let tray = match builder.build() {
            Ok(tray) => tray,
            Err(err) => {
                tracing::warn!("could not create the tray icon: {err}");
                return None;
            }
        };

        let _ = MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let action = match event.id.0.as_str() {
                "open" => Some(TrayAction::ShowHide),
                "quick" => Some(TrayAction::QuickTimer),
                "dismiss" => Some(TrayAction::DismissAlert),
                "snooze" => Some(TrayAction::SnoozeAlert),
                "quit" => Some(TrayAction::Quit),
                _ => None,
            };
            if let Some(action) = action {
                let _ = tx.try_send(action);
                ctx.request_repaint();
            }
        })));
        Some(tray)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use crossbeam_channel::Sender;
    use ksni::blocking::TrayMethods;
    use ksni::menu::StandardItem;
    use ksni::{Icon, MenuItem, Tray};

    use super::TrayAction;

    struct EfficientTray {
        tx: Sender<TrayAction>,
        ctx: egui::Context,
    }

    impl EfficientTray {
        fn item(&self, label: &str, action: TrayAction) -> MenuItem<Self> {
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            MenuItem::Standard(StandardItem {
                label: label.to_string(),
                activate: Box::new(move |_this: &mut Self| {
                    let _ = tx.try_send(action);
                    ctx.request_repaint();
                }),
                ..Default::default()
            })
        }
    }

    impl Tray for EfficientTray {
        fn id(&self) -> String {
            "efficient-timer".to_string()
        }

        fn title(&self) -> String {
            "Efficient Timer".to_string()
        }

        fn icon_name(&self) -> String {
            "alarm".to_string()
        }

        fn icon_pixmap(&self) -> Vec<Icon> {
            let size = 32_u32;
            let rgba = crate::icon::clock_icon_rgba(size);
            vec![Icon {
                width: size as i32,
                height: size as i32,
                data: crate::icon::rgba_to_argb32_network(&rgba),
            }]
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            vec![
                self.item("Open / Hide", TrayAction::ShowHide),
                self.item("Quick Timer (5 min)", TrayAction::QuickTimer),
                self.item("Dismiss Alert", TrayAction::DismissAlert),
                self.item("Snooze 5 min", TrayAction::SnoozeAlert),
                MenuItem::Separator,
                self.item("Quit", TrayAction::Quit),
            ]
        }
    }

    pub fn spawn(tx: Sender<TrayAction>, ctx: egui::Context) {
        let spawn = std::thread::Builder::new()
            .name("tray-ksni".into())
            .spawn(move || {
                let tray = EfficientTray { tx, ctx };
                match tray.spawn() {
                    Ok(handle) => {
                        // Hold the handle so the tray service stays alive for the
                        // process lifetime; ksni runs it on its own runtime thread.
                        while !handle.is_closed() {
                            std::thread::park_timeout(std::time::Duration::from_secs(60));
                        }
                    }
                    Err(err) => tracing::warn!("ksni tray unavailable: {err}"),
                }
            });
        if let Err(err) = spawn {
            tracing::warn!("could not start the tray thread: {err}");
        }
    }
}
