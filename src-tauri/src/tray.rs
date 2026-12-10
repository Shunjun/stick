use anyhow::Result;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Manager, WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub(crate) fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}
pub fn install(app: &AppHandle) -> Result<()> {
    let open = MenuItem::with_id(app, "show", "Open Stick", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Stick", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let tray = TrayIconBuilder::with_id("stick")
        .menu(&menu)
        .tooltip("Stick")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show(app),
            "quit" => app.exit(0),
            _ => (),
        });
    let tray = if let Some(icon) = app.default_window_icon() {
        tray.icon(icon.clone())
    } else {
        tray
    };
    tray.build(app)?;
    if let Some(window) = app.get_webview_window("main") {
        let hide = window.clone();
        window.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if hide.hide().is_ok() {
                    api.prevent_close();
                }
            }
        });
    }
    app.global_shortcut()
        .on_shortcut("CommandOrControl+Alt+Shift+V", |app, _, event| {
            if event.state() == ShortcutState::Pressed {
                show(app);
            }
        })?;
    Ok(())
}
