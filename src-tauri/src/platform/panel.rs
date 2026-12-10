use super::{desktop, APP};
use crate::{error_event, AppHandle, Host};
use std::ffi::{c_char, c_void, CStr};
use tauri::Manager;

extern "C" {
    fn stick_panel_toggle() -> i32;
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

type Row = extern "C" fn(*mut c_void, i64, *const c_char, usize);

#[no_mangle]
unsafe extern "C" fn stick_panel_query(
    query: *const u8,
    len: usize,
    context: *mut c_void,
    row: Option<Row>,
) -> i32 {
    let (Some(app), Some(row)) = (APP.get(), row) else {
        return 0;
    };
    let query = if len == 0 {
        ""
    } else {
        if query.is_null() || len > isize::MAX as usize {
            return 0;
        }
        let Ok(query) = std::str::from_utf8(std::slice::from_raw_parts(query, len)) else {
            return 0;
        };
        query
    };
    let previews = app.state::<Host>().db.lock().previews(query);
    let Ok(previews) = previews else {
        error_event(
            app,
            "Cannot read Quick Paste history. Reopen Stick and try again.",
        );
        return 0;
    };
    for (id, preview) in previews {
        row(context, id, preview.as_ptr().cast(), preview.len());
    }
    1
}

#[no_mangle]
extern "C" fn stick_panel_copy(id: i64) -> i32 {
    let Some(app) = APP.get() else { return 0 };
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
