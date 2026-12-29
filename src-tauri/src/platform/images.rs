// Only the clipboard owner can publish pixels. Async tasks can fill the
// cache and notify, but can never send a keystroke to the foreground window.
use super::{desktop, APP};
use crate::{evicted, AppHandle, Host};
use anyhow::{anyhow, ensure, Result};
use std::{
    ffi::{c_char, c_void, CString},
    sync::mpsc,
    time::Duration,
};
use tauri::{Emitter, Manager};

const WAIT: Duration = Duration::from_millis(500);
extern "C" {
    fn stick_offer(id: i64) -> i32;
    fn stick_offer_current() -> i64;
    fn stick_notice(message: *const c_char);
    fn stick_retry(id: i64);
}
pub(crate) fn revision() -> u64 {
    unsafe { desktop::stick_revision() }
}
pub(super) fn offer_now(id: i64) -> bool {
    unsafe { stick_offer(id) != 0 }
}

pub(crate) async fn offer(app: &AppHandle, id: i64, expected: u64) -> Result<()> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let result = if expected != revision() {
            Err(anyhow!("剪贴板内容已变化，图片已保留在浮层中"))
        } else if !offer_now(id) {
            Err(anyhow!("无法在剪贴板登记图片"))
        } else {
            Ok(())
        };
        let _ = tx.send(result);
    })?;
    rx.await?
}

pub(crate) async fn fetch(app: &AppHandle, id: i64) -> Result<()> {
    // Multiple format requests from one consumer share one cache fill.
    static PULL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let host = app.state::<Host>();
    let _guard = PULL.lock().await;
    let (peer, key) = {
        let db = host.db.lock();
        let Some(source) = db.image_source(id)? else {
            ensure!(db.picture(id)?.is_some(), "图片已过期或已删除");
            return Ok(());
        };
        ensure!(db.settings()?.sync_images, "图片同步已关闭");
        source
    };
    let data = host.node()?.pull_image(&peer, &key).await?;
    let removed = host.db.lock().cache_image(id, &data)?;
    evicted(app, removed)?;
    app.emit("stick-cached", id)?;
    Ok(())
}

fn notice(app: &AppHandle, id: i64, success: bool, text: String) {
    let _ = app.run_on_main_thread(move || unsafe {
        if stick_offer_current() != id {
            return;
        }
        if success {
            stick_retry(id);
        }
        if let Ok(msg) = CString::new(text) {
            stick_notice(msg.as_ptr());
        }
    });
}

type Render = extern "C" fn(*mut c_void, *const u8, usize, u32, u32) -> i32;

async fn load(app: &AppHandle, id: i64, rgba: bool) -> Result<(Vec<u8>, u32, u32)> {
    let mut picture = app.state::<Host>().db.lock().picture(id)?;
    if picture.is_none() {
        fetch(app, id).await?;
        picture = app.state::<Host>().db.lock().picture(id)?;
    }
    let picture = picture.ok_or_else(|| anyhow!("图片已清理"))?;
    if rgba {
        let pixels = tauri::async_runtime::spawn_blocking(move || picture.pixels()).await??;
        let (w, h) = pixels.dimensions();
        Ok((pixels.into_raw(), w, h))
    } else {
        Ok((picture.bytes().to_vec(), 0, 0))
    }
}

// The native callback and its context are only valid on this stack frame.
// A zero-capacity channel makes the timeout handoff unambiguous.
#[no_mangle]
extern "C" fn stick_render(id: i64, rgba: i32, context: *mut c_void, render: Render) -> i32 {
    let Some(app) = APP.get() else { return 0 };
    let (tx, rx) = mpsc::sync_channel(0);
    tauri::async_runtime::spawn(async move {
        let result = load(app, id, rgba != 0).await;
        if let Err(mpsc::SendError(result)) = tx.send(result) {
            match result {
                Ok(_) => notice(app, id, true, "图片已就绪，请再次粘贴".into()),
                Err(e) => notice(app, id, false, format!("粘贴失败，{e}")),
            }
        }
    });
    match rx.recv_timeout(WAIT) {
        Ok(Ok((bytes, w, h))) => render(context, bytes.as_ptr(), bytes.len(), w, h),
        Ok(Err(e)) => {
            notice(app, id, false, format!("粘贴失败，{e}"));
            0
        }
        Err(_) => 0,
    }
}
