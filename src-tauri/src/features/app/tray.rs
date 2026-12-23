use std::sync::atomic::{AtomicBool, Ordering};

/// Shared runtime preference that decides whether closing the main window
/// hides it to the tray instead of quitting the app. Managed as Tauri state so
/// the window-event handler and `save_settings` can both reach it without
/// touching the database on the UI thread.
pub struct TrayPreferences {
    minimize_to_tray: AtomicBool,
}

impl TrayPreferences {
    pub fn new(minimize_to_tray: bool) -> Self {
        Self {
            minimize_to_tray: AtomicBool::new(minimize_to_tray),
        }
    }

    pub fn should_minimize(&self) -> bool {
        self.minimize_to_tray.load(Ordering::Relaxed)
    }

    pub fn set_minimize_to_tray(&self, value: bool) {
        self.minimize_to_tray.store(value, Ordering::Relaxed);
    }
}

#[cfg(not(mobile))]
mod desktop {
    use tauri::{
        menu::{Menu, MenuItem},
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
        App, AppHandle, Manager, Runtime, Window, WindowEvent,
    };

    use super::TrayPreferences;

    const TRAY_ID: &str = "open-crawler-tray";
    const MENU_SHOW: &str = "tray-show";
    const MENU_QUIT: &str = "tray-quit";

    /// Creates the system tray icon with a Show/Quit menu. Left-clicking the
    /// icon restores the main window.
    pub fn setup_tray<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
        let show = MenuItem::with_id(app, MENU_SHOW, "Show Open Crawler", true, None::<&str>)?;
        let quit = MenuItem::with_id(app, MENU_QUIT, "Quit", true, None::<&str>)?;
        let menu = Menu::with_items(app, &[&show, &quit])?;

        let mut builder = TrayIconBuilder::with_id(TRAY_ID)
            .tooltip("Open Crawler")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id.as_ref() {
                MENU_SHOW => show_main_window(app),
                MENU_QUIT => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    show_main_window(tray.app_handle());
                }
            });

        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }

        builder.build(app)?;
        Ok(())
    }

    /// Restores and focuses the main window (tray click, single-instance
    /// relaunch or macOS dock reopen).
    pub fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }

    /// Closing the main window hides it to the tray when the user enabled
    /// `minimize_to_tray`; project windows always close normally.
    pub fn handle_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
        if window.label() != "main" {
            return;
        }
        if let WindowEvent::CloseRequested { api, .. } = event {
            let should_minimize = window
                .app_handle()
                .try_state::<TrayPreferences>()
                .map(|prefs| prefs.should_minimize())
                .unwrap_or(false);
            if should_minimize {
                api.prevent_close();
                let _ = window.hide();
            }
        }
    }
}

#[cfg(not(mobile))]
pub use desktop::{handle_window_event, setup_tray, show_main_window};
