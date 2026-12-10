use super::*;
use tokio::sync::watch;

static LIFE: OnceLock<watch::Sender<(u64, bool)>> = OnceLock::new();

fn life() -> &'static watch::Sender<(u64, bool)> {
    LIFE.get_or_init(|| watch::channel((0, false)).0)
}
pub(crate) fn active() -> bool {
    life().borrow().1
}
fn lifecycle(active: bool) {
    life().send_modify(|(pauses, state)| {
        if !active {
            *pauses = pauses.wrapping_add(1);
        }
        *state = active;
    });
}
fn shared(text: String) -> bool {
    if !active() {
        return false;
    }
    let Some(app) = APP.get() else {
        return false;
    };
    let host = app.state::<Host>();
    if host.node().is_err() {
        return false;
    }
    match host.publish(app, text) {
        Ok(()) => true,
        Err(e) => {
            error_event(app, e);
            false
        }
    }
}
pub(super) fn install(app: &AppHandle) {
    let mut rx = life().subscribe();
    #[cfg(target_os = "ios")]
    unsafe {
        extern "C" {
            fn stick_mobile_install();
        }
        stick_mobile_install();
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut previous = 0;
        loop {
            let (pauses, active) = *rx.borrow_and_update();
            if pauses != previous || !active {
                let _ = activate(&app, false).await;
                previous = pauses;
            }
            if active {
                if let Err(e) = activate(&app, true).await {
                    error_event(&app, e);
                }
            }
            if rx.changed().await.is_err() {
                break;
            }
        }
    });
}

#[cfg(target_os = "ios")]
#[no_mangle]
extern "C" fn stick_lifecycle(active: i32) {
    lifecycle(active != 0);
}
#[cfg(target_os = "ios")]
#[no_mangle]
unsafe extern "C" fn stick_share(text: *const u8, len: usize) -> i32 {
    if text.is_null() || len > stick_history::MAX_TEXT {
        return 0;
    }
    std::str::from_utf8(std::slice::from_raw_parts(text, len)).is_ok_and(|s| shared(s.into()))
        as i32
}
#[cfg(target_os = "android")]
#[no_mangle]
extern "system" fn Java_io_stickclip_app_MainActivity_foreground(
    _: jni::JNIEnv,
    _: jni::objects::JObject,
    active: jni::sys::jboolean,
) {
    lifecycle(active != 0);
}
#[cfg(target_os = "android")]
#[no_mangle]
extern "system" fn Java_io_stickclip_app_MainActivity_submitShared(
    mut env: jni::JNIEnv,
    _: jni::objects::JObject,
    text: jni::objects::JString,
) -> jni::sys::jboolean {
    env.get_string(&text)
        .ok()
        .is_some_and(|value| shared(value.into())) as u8
}
