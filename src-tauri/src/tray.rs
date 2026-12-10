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
    let paste = MenuItem::with_id(app, "paste", "Quick Paste", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Stick", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &paste, &quit])?;
    let tray = TrayIconBuilder::with_id("stick")
        .menu(&menu)
        .tooltip("Stick")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show(app),
            "paste" => crate::platform::panel::toggle(app),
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
    for (shortcut, label, action) in [
        (
            "CommandOrControl+Alt+Shift+V",
            "Open Stick",
            show as fn(&AppHandle),
        ),
        (
            "CommandOrControl+Shift+V",
            "Quick Paste",
            crate::platform::panel::toggle,
        ),
    ] {
        if app
            .global_shortcut()
            .on_shortcut(shortcut, move |app, _, event| {
                if event.state() == ShortcutState::Pressed {
                    action(app);
                }
            })
            .is_err()
        {
            app.state::<crate::Host>().startup_warnings.lock().push(format!(
                "Cannot register {shortcut}. Use {label} in the tray menu, or release the shortcut in the other app and restart Stick."
            ));
        }
    }
    Ok(())
}
