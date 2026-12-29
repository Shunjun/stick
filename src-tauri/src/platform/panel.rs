use super::{desktop, APP};
use crate::{error_event, AppHandle, Host};
use std::ffi::{c_char, c_void, CStr, CString};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager};

extern "C" {
    fn stick_panel_toggle() -> i32;
    #[cfg(target_os = "macos")]
    fn stick_paste_access() -> i32;
    #[cfg(target_os = "macos")]
    fn stick_open_paste_settings() -> i32;
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub(crate) fn paste_access() -> &'static str {
    match unsafe { stick_paste_access() } {
        2 => "ready",
        1 => "pending",
        _ => "missing",
    }
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub(crate) fn open_paste_settings() -> Result<(), &'static str> {
    if unsafe { stick_open_paste_settings() } == 0 {
        return Err("无法打开辅助功能设置");
    }
    Ok(())
}

// The menu bar app normally starts with a hidden window. Only hide it again
// when the introduction itself brought it up.
#[cfg(target_os = "macos")]
#[tauri::command]
pub(crate) fn paste_guide_window(
    window: tauri::WebviewWindow,
    visible: bool,
) -> Result<bool, String> {
    if !visible {
        window.hide().map_err(crate::message)?;
        return Ok(false);
    }
    if window.is_visible().map_err(crate::message)? {
        return Ok(false);
    }
    window.show().map_err(crate::message)?;
    window.set_focus().map_err(crate::message)?;
    Ok(true)
}

pub(crate) fn toggle(app: &AppHandle) {
    if app
        .run_on_main_thread(|| unsafe {
            stick_panel_toggle();
        })
        .is_err()
    {
        error_event(app, "Cannot open Quick Paste. Restart Stick and try again.");
    }
}

#[repr(C)]
struct Card {
    id: i64,
    kind: i32,
    text: *const c_char,
    source: *const c_char,
    detail: *const c_char,
    age: *const c_char,
    pixels: *const u8,
    width: i32,
    height: i32,
    icon: *const u8,
}
type Row = extern "C" fn(*mut c_void, *const Card);
const TYPES: [&str; 5] = ["all", "text", "link", "image", "color"];

fn age_label(created: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    match now.saturating_sub(created) / 60000 {
        t if t <= 0 => "刚刚".into(),
        t if t < 60 => format!("{t} 分钟前"),
        t if t < 1440 => format!("{} 小时前", t / 60),
        t => format!("{} 天前", t / 1440),
    }
}
fn string(value: &str) -> CString {
    CString::new(value.replace('\0', " ")).unwrap_or_default()
}
#[no_mangle]
unsafe extern "C" fn stick_panel_query(
    query: *const u8,
    len: usize,
    kind: i32,
    offset: i32,
    context: *mut c_void,
    row: Option<Row>,
    total: *mut i32,
) -> i32 {
    let (Some(app), Some(row), Some(kind)) = (APP.get(), row, TYPES.get(kind as usize)) else {
        return 0;
    };
    if offset < 0 || query.is_null() || len > 4096 || total.is_null() {
        return 0;
    }
    let Ok(query) = std::str::from_utf8(std::slice::from_raw_parts(query, len)) else {
        return 0;
    };
    let host = app.state::<Host>();
    let query = query.trim();
    let db = host.db.lock();
    let (Ok(results), Ok(count)) = (
        db.card_page(query, kind, offset as u32),
        db.count(query, kind),
    ) else {
        return 0;
    };
    drop(db);
    *total = count as i32;
    for e in results {
        let image = e
            .thumbnail
            .as_deref()
            .and_then(|b| stick_history::thumbnail_rgba(b).ok());
        let icon = e
            .icon
            .as_deref()
            .and_then(|b| stick_history::thumbnail_rgba(b).ok())
            .filter(|p| p.dimensions() == (32, 32));
        let text = string(&e.text);
        let detail = string(&e.detail);
        let source = if let Some(peer) = e.remote.as_deref() {
            let online = host
                .node()
                .is_ok_and(|node| node.peers().iter().any(|p| p.id == peer));
            string(&format!(
                "{} · {}",
                if online { "待下载" } else { "离线" },
                e.source
            ))
        } else {
            string(&e.source)
        };
        let age = string(&age_label(e.created_at));
        let card = Card {
            id: e.id,
            kind: TYPES.iter().position(|t| *t == e.kind).unwrap_or(1) as i32,
            text: text.as_ptr(),
            source: source.as_ptr(),
            detail: detail.as_ptr(),
            age: age.as_ptr(),
            icon: icon.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            pixels: image.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            width: image.as_ref().map_or(0, |p| p.width() as i32),
            height: image.as_ref().map_or(0, |p| p.height() as i32),
        };
        row(context, &card);
    }
    1
}
#[no_mangle]
extern "C" fn stick_panel_edge() -> i32 {
    APP.get()
        .and_then(|a| a.state::<Host>().db.lock().settings().ok())
        .unwrap_or_default()
        .edge as i32
}
#[no_mangle]
extern "C" fn stick_panel_settings() {
    if let Some(app) = APP.get() {
        crate::tray::show(app);
        let _ = app.emit("stick-settings", ());
    }
}
#[no_mangle]
extern "C" fn stick_panel_delete(id: i64) -> i32 {
    let Some(app) = APP.get() else { return 0 };
    if app.state::<Host>().db.lock().delete(id).is_err() {
        return 0;
    }
    let _ = app.emit("stick-deleted", id);
    1
}

#[no_mangle]
extern "C" fn stick_panel_copy(id: i64) -> i32 {
    let Some(app) = APP.get() else { return 0 };
    // Hand the format to the original editor immediately. It owns this one
    // paste request. Download completion never injects a second keystroke.
    let remote = app.state::<Host>().db.lock().image_source(id);
    if let Ok(Some(_)) = remote {
        return super::images::offer_now(id) as i32;
    }
    let picture = app.state::<Host>().db.lock().picture(id);
    match picture {
        Ok(Some(pic)) => return desktop::write_picture_now(app, &pic).is_ok() as i32,
        Err(_) => return 0,
        Ok(None) => (),
    }
    let text = app.state::<Host>().db.lock().get(id);
    let Ok(text) = text else {
        error_event(
            app,
            "History entry unavailable. Reopen Quick Paste to refresh.",
        );
        return 0;
    };
    if unsafe { desktop::stick_write(text.as_ptr(), text.len()) } == 0 {
        error_event(
            app,
            "Cannot write the clipboard. Close any clipboard lock and try again.",
        );
        return 0;
    }
    1
}

#[no_mangle]
unsafe extern "C" fn stick_panel_error(utf8_message: *const c_char) {
    if let Some(app) = APP.get() {
        if !utf8_message.is_null() {
            error_event(app, CStr::from_ptr(utf8_message).to_string_lossy());
        }
    }
}
