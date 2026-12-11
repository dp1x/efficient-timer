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

    /// Map a tray icon mouse event to an app action.
    ///
    /// Only a left-button press is mapped: Windows replaces the second press of a
    /// double click with `DoubleClick`, so a double click still toggles exactly
    /// once, and the separate `DoubleClick` event is deliberately ignored to
    /// avoid toggling twice. Right/middle clicks open the context menu instead.
    pub(super) fn tray_event_action(event: &tray_icon::TrayIconEvent) -> Option<TrayAction> {
        use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

        match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Down,
                ..
            } => Some(TrayAction::ShowHide),
            _ => None,
        }
    }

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

        let menu_tx = tx.clone();
        let menu_ctx = ctx.clone();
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
                let _ = menu_tx.try_send(action);
                menu_ctx.request_repaint();
            }
        })));

        tray_icon::TrayIconEvent::set_event_handler(Some(
            move |event: tray_icon::TrayIconEvent| {
                if let Some(action) = tray_event_action(&event) {
                    let _ = tx.try_send(action);
                    ctx.request_repaint();
                }
            },
        ));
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

#[cfg(all(test, any(target_os = "windows", target_os = "macos")))]
mod tests {
    use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

    use super::native::tray_event_action;
    use super::TrayAction;

    fn click(button: MouseButton, button_state: MouseButtonState) -> TrayIconEvent {
        TrayIconEvent::Click {
            id: tray_icon::TrayIconId::default(),
            position: tray_icon::dpi::PhysicalPosition::new(0.0, 0.0),
            rect: tray_icon::Rect::default(),
            button,
            button_state,
        }
    }

    #[test]
    fn left_press_toggles_the_window() {
        assert_eq!(
            tray_event_action(&click(MouseButton::Left, MouseButtonState::Down)),
            Some(TrayAction::ShowHide)
        );
    }

    #[test]
    fn other_buttons_and_releases_are_ignored() {
        assert_eq!(
            tray_event_action(&click(MouseButton::Right, MouseButtonState::Down)),
            None
        );
        assert_eq!(
            tray_event_action(&click(MouseButton::Left, MouseButtonState::Up)),
            None
        );
    }

    #[test]
    fn double_click_is_ignored_because_its_press_already_toggled() {
        let event = TrayIconEvent::DoubleClick {
            id: tray_icon::TrayIconId::default(),
            position: tray_icon::dpi::PhysicalPosition::new(0.0, 0.0),
            rect: tray_icon::Rect::default(),
            button: MouseButton::Left,
        };
        assert_eq!(tray_event_action(&event), None);
    }
}
