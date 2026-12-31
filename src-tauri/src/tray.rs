use anyhow::Result;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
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
    let open = MenuItem::with_id(app, "show", "设置", true, None::<&str>)?;
    let paste = MenuItem::with_id(app, "paste", "快速粘贴", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出 Stick", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&paste, &open, &quit])?;
    let tray = TrayIconBuilder::with_id("stick")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::platform::panel::toggle(tray.app_handle());
            }
        })
        .tooltip("Stick")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show(app),
            "paste" => crate::platform::panel::toggle(app),
            "quit" => app.exit(0),
            _ => (),
        });
    // AppKit tints the glyph using its alpha channel. A full app icon would
    // appear as a solid tile in the menu bar.
    #[cfg(target_os = "macos")]
    let tray = tray.icon_templated(tauri::include_image!("icons/macos/StickTemplate.png"));
    #[cfg(target_os = "windows")]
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
                    #[cfg(target_os = "macos")]
                    let _ = tauri::Emitter::emit(&hide, "stick-preferences-hidden", ());
                }
            }
        });
    }
    for (shortcut, label, action) in [
        (
            "CommandOrControl+Alt+Shift+V",
            "设置",
            show as fn(&AppHandle),
        ),
        (
            "CommandOrControl+Shift+V",
            "快速粘贴",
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
            app.state::<crate::Host>()
                .startup_warnings
                .lock()
                .push(format!(
                "无法注册 {shortcut}，请在托盘菜单中选择「{label}」，或解除快捷键冲突后重启 Stick。"
            ));
        }
    }
    Ok(())
}
