use crate::{activate, error_event, AppHandle, Host};
use anyhow::{anyhow, Result};
use std::sync::OnceLock;
use tauri::Manager;
static APP: OnceLock<AppHandle> = OnceLock::new();

#[cfg(desktop)]
pub(crate) mod images;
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
    unsafe extern "C" fn stick_observed(
        ptr: *const u8,
        len: usize,
        source: *const std::ffi::c_char,
    ) {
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
            if let Err(e) = app.state::<Host>().publish_from(
                app,
                text.into(),
                &source_name(app, source),
                source_icon(source).as_deref(),
            ) {
                error_event(app, e);
            }
        }
    }
    unsafe fn source_icon(source: *const std::ffi::c_char) -> Option<String> {
        if source.is_null() {
            return None;
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            extern "C" {
                fn stick_source_icon(rgba: *mut u8) -> i32;
            }
            let mut rgba = [0; 32 * 32 * 4];
            if stick_source_icon(rgba.as_mut_ptr()) != 0 {
                return stick_history::encode_icon(&rgba).ok();
            }
        }
        None
    }
    unsafe fn source_name(app: &AppHandle, source: *const std::ffi::c_char) -> String {
        if !source.is_null() {
            if let Ok(name) = std::ffi::CStr::from_ptr(source).to_str() {
                if !name.is_empty() {
                    return name.chars().take(80).collect();
                }
            }
        }
        app.state::<Host>().name.clone()
    }
    extern "C" {
        pub(super) fn stick_revision() -> u64;
    }
    #[cfg(target_os = "linux")]
    extern "C" {
        fn stick_write_rgba(data: *const u8, width: u32, height: u32) -> i32;
    }

    #[no_mangle]
    unsafe extern "C" fn stick_observed_image(source: *const std::ffi::c_char, revision: u64) {
        use tauri_plugin_clipboard_manager::ClipboardExt;
        let Some(app) = APP.get() else {
            return;
        };
        if !app
            .state::<Host>()
            .db
            .lock()
            .capture_images()
            .unwrap_or(false)
        {
            return;
        }
        let name = source_name(app, source);
        let icon = source_icon(source);
        // Serialize large decodes off the event loop. Queued requests may no
        // longer refer to the current clipboard by the time they start.
        static READ: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        tauri::async_runtime::spawn(async move {
            let Ok(permit) = READ.acquire().await else {
                return;
            };
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let _permit = permit;
                if stick_revision() != revision {
                    return;
                }
                let Ok(image) = app.clipboard().read_image() else {
                    return;
                };
                if stick_revision() != revision {
                    return;
                }
                if let Err(e) = save_picture(app, &name, icon.as_deref(), image, true) {
                    error_event(app, e);
                }
            })
            .await;
        });
    }
    pub(super) fn write_picture_now(
        app: &AppHandle,
        picture: &stick_history::Picture,
    ) -> Result<()> {
        let pixels = picture.pixels()?;
        #[cfg(target_os = "linux")]
        {
            let _ = app;
            if unsafe { stick_write_rgba(pixels.as_ptr(), pixels.width(), pixels.height()) } == 0 {
                return Err(anyhow!("无法写入图片"));
            }
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            use tauri_plugin_clipboard_manager::ClipboardExt;
            let image = tauri::image::Image::new(pixels.as_raw(), pixels.width(), pixels.height());
            app.clipboard().write_image(&image)?;
            stick_baseline(unsafe { stick_revision() });
        }
        Ok(())
    }
}
#[cfg(desktop)]
pub(crate) fn save_picture(
    app: &AppHandle,
    source: &str,
    icon: Option<&str>,
    image: tauri::image::Image<'_>,
    automatic: bool,
) -> Result<()> {
    let picture = stick_history::Picture::encode(image.width(), image.height(), image.rgba())?;
    let host = app.state::<Host>();
    let mut db = host.db.lock();
    if automatic && !db.capture_images()? {
        return Ok(());
    }
    let entry = db.add_image(&picture, source, icon)?;
    let key = uuid::Uuid::new_v4().to_string();
    let share = db.settings()?.sync_images;
    if share {
        db.share(entry.id, &key)?;
    }
    drop(db);
    crate::emit_entry(app, &entry)?;
    if share {
        if let Ok(node) = host.node() {
            node.offer_image(&key, &picture.offer()?)?;
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) async fn import_revision(app: &AppHandle) -> Result<u64> {
    extern "C" {
        fn stick_import_revision() -> i64;
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(unsafe { stick_import_revision() });
    })?;
    u64::try_from(rx.await?).map_err(|_| anyhow!("剪贴板内容受保护或暂不可用，已跳过导入"))
}

pub async fn write_picture(app: &AppHandle, picture: stick_history::Picture) -> Result<()> {
    #[cfg(desktop)]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let handle = app.clone();
        app.run_on_main_thread(move || {
            let _ = tx.send(desktop::write_picture_now(&handle, &picture));
        })?;
        rx.await?
    }
    #[cfg(mobile)]
    {
        let _ = (app, picture);
        Err(anyhow!("此设备暂不支持写入图片"))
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
