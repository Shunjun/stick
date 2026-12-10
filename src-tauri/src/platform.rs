use crate::{activate, error_event, AppHandle, Host};
use anyhow::{anyhow, Result};
use std::sync::OnceLock;
use tauri::Manager;
static APP: OnceLock<AppHandle> = OnceLock::new();

#[cfg(desktop)]
mod desktop {
    use super::*;
    use parking_lot::Mutex;
    use stick_history::Revision;
    static REVISION: OnceLock<Mutex<Revision>> = OnceLock::new();
    extern "C" {
        pub fn stick_watch() -> i32;
        pub fn stick_write(text: *const u8, len: usize) -> i32;
    }
    #[no_mangle]
    extern "C" fn stick_baseline(rev: u64) {
        REVISION.get_or_init(Default::default).lock().baseline(rev);
    }
    #[no_mangle]
    extern "C" fn stick_changed(rev: u64) -> i32 {
        REVISION.get_or_init(Default::default).lock().changed(rev) as i32
    }
    #[no_mangle]
    extern "C" fn stick_clip_error() {
        if let Some(app) = APP.get() {
            error_event(app, "Clipboard text is unavailable or exceeds 256 KiB");
        }
    }
    #[no_mangle]
    unsafe extern "C" fn stick_observed(ptr: *const u8, len: usize) {
        if ptr.is_null() || len == 0 || len > stick_history::MAX_TEXT {
            return;
        }
        if let (Some(app), Ok(text)) = (
            APP.get(),
            std::str::from_utf8(std::slice::from_raw_parts(ptr, len)),
        ) {
            if stick_history::is_invite(text) {
                return;
            }
            if let Err(e) = app.state::<Host>().publish(app, text.into()) {
                error_event(app, e);
            }
        }
    }
}
pub fn install(app: &AppHandle) -> Result<()> {
    APP.set(app.clone())
        .map_err(|_| anyhow!("Host already initialized"))?;
    #[cfg(desktop)]
    {
        if let Err(e) = tauri::async_runtime::block_on(activate(app, true)) {
            error_event(app, e);
        }
        if unsafe { desktop::stick_watch() } == 0 {
            return Err(anyhow!("Cannot monitor the clipboard"));
        }
    }
    #[cfg(mobile)]
    mobile::install(app);
    Ok(())
}
pub async fn write(app: &AppHandle, text: String) -> Result<()> {
    #[cfg(desktop)]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            let _ = tx.send(unsafe { desktop::stick_write(text.as_ptr(), text.len()) });
        })?;
        if rx.await? == 0 {
            return Err(anyhow!("Cannot write system clipboard"));
        }
    }
    #[cfg(mobile)]
    {
        use tauri_plugin_clipboard_manager::ClipboardExt;
        app.clipboard().write_text(text)?;
    }
    Ok(())
}
#[cfg(mobile)]
pub(crate) mod mobile;
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(crate) mod panel;
