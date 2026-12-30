mod platform;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod tray;

use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    path::PathBuf,
};
use stick_history::{Entry, History, Settings};
use stick_net::{Event, Node};
use tauri::{AppHandle, Emitter, Manager, State};

struct Session {
    node: Option<Node>,
    pending: VecDeque<Pending>,
    epoch: u64,
    group: Option<String>,
    known: BTreeMap<String, String>,
    failure: Option<String>,
}
struct Pending {
    key: String,
    id: i64,
    recency: i64,
    total: usize,
    waiting: HashSet<String>,
}
struct Host {
    db: Mutex<History>,
    session: Mutex<Session>,
    lifecycle: tokio::sync::Mutex<()>,
    startup_warnings: Mutex<Vec<String>>,
    identity: PathBuf,
    name: String,
}
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    device_name: String,
    group_id: Option<String>,
    peers: Vec<Device>,
    platform: &'static str,
    capture_images: bool,
    settings: Settings,
}
#[derive(Serialize, Clone)]
struct Device {
    id: String,
    name: String,
    online: bool,
}
#[derive(Serialize, Clone)]
struct Delivery {
    id: i64,
    recency: i64,
    total: usize,
    confirmed: usize,
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}
fn error_event(app: &AppHandle, error: impl std::fmt::Display) {
    let _ = app.emit("stick-error", message(error));
}
fn emit_entry(app: &AppHandle, entry: &Entry) -> Result<()> {
    if !entry.evicted_ids.is_empty() {
        app.emit("stick-evicted", &entry.evicted_ids)?;
    }
    if let Some(id) = entry.pruned_through {
        app.emit("stick-pruned", id)?;
    }
    app.emit("stick-entry", entry)?;
    Ok(())
}
impl Host {
    fn node(&self) -> Result<Node> {
        let s = self.session.lock();
        s.node.clone().ok_or_else(|| {
            anyhow!(
                "{}",
                s.failure.as_deref().unwrap_or("LAN session is inactive")
            )
        })
    }
    fn snapshot(&self) -> Snapshot {
        let s = self.session.lock();
        let mut devices: BTreeMap<_, _> = s
            .known
            .iter()
            .map(|(id, name)| {
                (
                    id.clone(),
                    Device {
                        id: id.clone(),
                        name: name.clone(),
                        online: false,
                    },
                )
            })
            .collect();
        for p in s.node.iter().flat_map(Node::peers) {
            devices.insert(
                p.id.clone(),
                Device {
                    id: p.id,
                    name: p.name,
                    online: true,
                },
            );
        }
        let peers = devices.into_values().collect();
        let db = self.db.lock();
        Snapshot {
            device_name: self.name.clone(),
            group_id: s
                .node
                .as_ref()
                .and_then(Node::group_id)
                .or_else(|| s.group.clone()),
            peers,
            platform: std::env::consts::OS,
            capture_images: db.capture_images().unwrap_or(false),
            settings: db.settings().unwrap_or_default(),
        }
    }
    fn publish(&self, app: &AppHandle, text: String) -> Result<()> {
        self.publish_from(app, text, &self.name, None)
    }
    fn publish_from(
        &self,
        app: &AppHandle,
        text: String,
        source: &str,
        icon: Option<&str>,
    ) -> Result<()> {
        let mut s = self.session.lock();
        let row = self.db.lock().local_text(&text, source, icon)?;
        emit_entry(app, &row)?;
        let key = uuid::Uuid::new_v4().to_string();
        let peers = match &s.node {
            Some(n) => n.send_text(key.clone(), text)?,
            None => {
                return Err(anyhow!(
                    "{}",
                    s.failure.as_deref().unwrap_or("LAN session is inactive")
                ))
            }
        };
        let total = peers.len();
        if total > 0 {
            if s.pending.len() == 1000 {
                s.pending.pop_front();
            }
            s.pending.push_back(Pending {
                key,
                id: row.id,
                recency: row.recency,
                total,
                waiting: peers.into_iter().collect(),
            });
        }
        app.emit(
            "stick-delivery",
            Delivery {
                id: row.id,
                recency: row.recency,
                total,
                confirmed: 0,
            },
        )?;
        Ok(())
    }
}
async fn activate(app: &AppHandle, active: bool) -> Result<()> {
    let host = app.state::<Host>();
    let _guard = host.lifecycle.lock().await;
    if !active {
        let mut s = host.session.lock();
        if let Some(node) = s.node.take() {
            s.group = node.group_id();
            node.shutdown();
        }
        s.epoch += 1;
        s.pending.clear();
        drop(s);
        app.emit("stick-state", host.snapshot())?;
        return Ok(());
    }
    if host.session.lock().node.is_some() {
        return Ok(());
    }
    let (node, mut events) = match Node::start(host.identity.clone(), host.name.clone()).await {
        Ok(result) => result,
        Err(e) => {
            host.session.lock().failure = Some(e.to_string());
            return Err(e);
        }
    };
    #[cfg(mobile)]
    if !platform::mobile::active() {
        node.shutdown();
        return Ok(());
    }
    let epoch = {
        let mut s = host.session.lock();
        s.epoch += 1;
        s.failure = None;
        s.node = Some(node);
        s.epoch
    };
    app.emit("stick-state", host.snapshot())?;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = events.recv().await {
            let host = app.state::<Host>();
            if host.session.lock().epoch != epoch {
                break;
            }
            if let Err(e) = handle_event(&app, &host, event).await {
                error_event(&app, e);
            }
        }
    });
    Ok(())
}
async fn handle_event(app: &AppHandle, host: &Host, event: Event) -> Result<()> {
    #[cfg(mobile)]
    if !platform::mobile::active() {
        return Ok(());
    }
    match event {
        Event::ImageOffered { peer, key, preview } => {
            #[cfg(desktop)]
            {
                let revision = platform::images::revision();
                let entry = {
                    let mut db = host.db.lock();
                    if !db.settings()?.sync_images || !db.capture_images()? {
                        return Ok(());
                    }
                    let picture = stick_history::Picture::from_offer(&preview)?;
                    db.remote_image(&picture, &peer.name, &peer.id, &key)?
                };
                if let Some(entry) = entry {
                    emit_entry(app, &entry)?;
                    platform::images::offer(app, entry.id, revision).await?;
                }
            }
            #[cfg(mobile)]
            let _ = (peer, key, preview);
        }
        Event::ImageRequested { key, reply } => {
            static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
            if let Ok(permit) = SLOTS.try_acquire() {
                let bytes = host.db.lock().shared_png(&key)?;
                tauri::async_runtime::spawn(async move {
                    let _permit = permit;
                    let _ = reply.send(bytes.as_deref()).await;
                });
            } else {
                reply.send(None).await?;
            }
        }
        Event::PeersChanged => {
            {
                let mut s = host.session.lock();
                let mut updated = false;
                for p in s.node.iter().flat_map(Node::peers) {
                    if s.known.get(&p.id) != Some(&p.name) {
                        host.db.lock().remember_peer(&p.id, &p.name)?;
                        updated = true;
                    }
                }
                if updated {
                    s.known = host.db.lock().known_peers()?.into_iter().collect();
                }
            }
            app.emit("stick-state", host.snapshot())?;
        }
        Event::Received {
            peer,
            event_id,
            text,
            receipt,
        } => {
            let entry = host
                .db
                .lock()
                .append(&text, &peer.name, Some((&peer.id, &event_id)))?;
            receipt.ack();
            if let Some(entry) = entry {
                emit_entry(app, &entry)?;
                #[cfg(desktop)]
                platform::write(app, text).await?;
            }
        }
        Event::Delivered { peer_id, event_id } => {
            let mut s = host.session.lock();
            if let Some(index) = s.pending.iter().position(|p| p.key == event_id) {
                let record = &mut s.pending[index];
                if record.waiting.remove(&peer_id) {
                    app.emit(
                        "stick-delivery",
                        Delivery {
                            id: record.id,
                            recency: record.recency,
                            total: record.total,
                            confirmed: record.total - record.waiting.len(),
                        },
                    )?;
                    if record.waiting.is_empty() {
                        s.pending.remove(index);
                    }
                }
            }
        }
    }
    Ok(())
}
#[tauri::command]
fn autostart(app: AppHandle, enabled: Option<bool>) -> Result<bool, String> {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        use tauri_plugin_autostart::ManagerExt;
        let startup = app.autolaunch();
        if let Some(enable) = enabled {
            if enable {
                startup.enable()
            } else {
                startup.disable()
            }
            .map_err(|e| e.to_string())?;
        }
        startup.is_enabled().map_err(|e| e.to_string())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (app, enabled);
        Err("本平台暂不支持登录启动".into())
    }
}
#[tauri::command]
fn get_state(app: AppHandle, host: State<Host>) -> Snapshot {
    for warning in host.startup_warnings.lock().drain(..) {
        error_event(&app, warning);
    }
    // Keep local settings and history available even when LAN startup fails.
    if let Some(e) = &host.session.lock().failure {
        error_event(&app, e);
    }
    host.snapshot()
}
#[tauri::command]
async fn list_history(
    host: State<'_, Host>,
    query: String,
    before: Option<i64>,
    limit: u32,
    kind: Option<String>,
) -> Result<Vec<Entry>, String> {
    host.db
        .lock()
        .filtered(&query, kind.as_deref().unwrap_or("all"), before, limit)
        .map_err(message)
}
#[tauri::command]
async fn history_count(
    host: State<'_, Host>,
    query: String,
    kind: String,
) -> Result<usize, String> {
    host.db.lock().count(&query, &kind).map_err(message)
}
fn evicted(app: &AppHandle, ids: Vec<i64>) -> Result<()> {
    if !ids.is_empty() {
        app.emit("stick-evicted", ids)?;
    }
    Ok(())
}

#[tauri::command]
fn preview_settings(host: State<Host>, settings: Settings) -> Result<usize, String> {
    host.db.lock().preview_retention(settings).map_err(message)
}
#[tauri::command]
fn save_settings(
    app: AppHandle,
    host: State<Host>,
    settings: Settings,
    confirmed: usize,
) -> Result<(), String> {
    let ids = host
        .db
        .lock()
        .save_settings(settings, confirmed)
        .map_err(message)?;
    evicted(&app, ids).map_err(message)?;
    app.emit("stick-state", host.snapshot()).map_err(message)
}

#[tauri::command]
fn set_capture_images(app: AppHandle, host: State<Host>, enabled: bool) -> Result<(), String> {
    host.db
        .lock()
        .set_capture_images(enabled)
        .map_err(message)?;
    app.emit("stick-state", host.snapshot()).map_err(message)
}
#[tauri::command]
async fn delete_entry(host: State<'_, Host>, id: i64) -> Result<(), String> {
    host.db.lock().delete(id).map_err(message)
}
#[tauri::command]
async fn send_text(app: AppHandle, host: State<'_, Host>, text: String) -> Result<(), String> {
    host.publish(&app, text).map_err(message)
}
#[tauri::command]
async fn copy_entry(app: AppHandle, host: State<'_, Host>, id: i64) -> Result<(), String> {
    #[cfg(desktop)]
    {
        let remote = host.db.lock().image_source(id).map_err(message)?;
        if remote.is_some() {
            let revision = platform::images::revision();
            platform::images::fetch(&app, id)
                .await
                .map_err(|e| format!("复制失败，{e}"))?;
            return platform::images::offer(&app, id, revision)
                .await
                .map_err(message);
        }
    }
    let picture = host.db.lock().picture(id).map_err(message)?;
    if let Some(picture) = picture {
        platform::write_picture(&app, picture)
            .await
            .map_err(message)?;
        return Ok(());
    }
    let text = host.db.lock().get(id).map_err(message)?;
    platform::write(&app, text.clone()).await.map_err(message)?;
    host.publish(&app, text).map_err(message)
}
#[tauri::command]
async fn import_clipboard(app: AppHandle, host: State<'_, Host>) -> Result<(), String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    #[cfg(target_os = "macos")]
    let revision = platform::import_revision(&app).await.map_err(message)?;
    let text = app.clipboard().read_text();
    #[cfg(target_os = "macos")]
    if platform::images::revision() != revision {
        return Err("剪贴板内容已变化，请重新导入".into());
    }
    match text {
        Ok(text) if !text.is_empty() => host.publish(&app, text).map_err(message),
        #[cfg(desktop)]
        _ => {
            let image = app
                .clipboard()
                .read_image()
                .map_err(|_| "剪贴板中没有可导入的文本或图片")?;
            #[cfg(target_os = "macos")]
            if platform::images::revision() != revision {
                return Err("剪贴板内容已变化，请重新导入".into());
            }
            platform::save_picture(&app, &host.name, None, image, false).map_err(message)
        }
        #[cfg(mobile)]
        other => host.publish(&app, other.map_err(message)?).map_err(message),
    }
}
#[tauri::command]
async fn create_invite(app: AppHandle, host: State<'_, Host>) -> Result<String, String> {
    let token = host
        .node()
        .map_err(message)?
        .create_invite()
        .await
        .map_err(message)?;
    app.emit("stick-state", host.snapshot()).map_err(message)?;
    Ok(token)
}
#[tauri::command]
async fn join_group(app: AppHandle, host: State<'_, Host>, invite: String) -> Result<(), String> {
    host.node()
        .map_err(message)?
        .join_group(&invite)
        .await
        .map_err(message)?;
    app.emit("stick-state", host.snapshot()).map_err(message)
}
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let builder = builder
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show(app)
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build());
    builder
        .plugin(tauri_plugin_clipboard_manager::init())
        .invoke_handler(tauri::generate_handler![
            get_state,
            autostart,
            #[cfg(target_os = "macos")]
            platform::panel::paste_access,
            #[cfg(target_os = "macos")]
            platform::panel::open_paste_settings,
            #[cfg(target_os = "macos")]
            platform::panel::paste_guide_window,
            list_history,
            history_count,
            set_capture_images,
            preview_settings,
            save_settings,
            delete_entry,
            send_text,
            copy_entry,
            import_clipboard,
            create_invite,
            join_group
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let dir = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
            }
            let name = hostname::get()
                .ok()
                .and_then(|n| n.into_string().ok())
                .filter(|n| {
                    !n.trim().is_empty() && n.len() <= 128 && !n.chars().any(char::is_control)
                })
                .unwrap_or_else(|| std::env::consts::OS.into());
            let db = History::open(dir.join("history.sqlite"))?;
            let known = db.known_peers()?.into_iter().collect();
            app.manage(Host {
                db: Mutex::new(db),
                identity: dir.join("identity.json"),
                name,
                lifecycle: Default::default(),
                startup_warnings: Default::default(),
                session: Mutex::new(Session {
                    node: None,
                    pending: VecDeque::new(),
                    epoch: 0,
                    group: None,
                    known,
                    failure: None,
                }),
            });
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    let expired = handle.state::<Host>().db.lock().expire();
                    if let Err(e) = expired.and_then(|ids| evicted(&handle, ids)) {
                        error_event(&handle, e);
                    }
                }
            });
            if let Err(e) = platform::install(app.handle()) {
                app.state::<Host>()
                    .startup_warnings
                    .lock()
                    .push(e.to_string());
            }
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            if let Err(e) = tray::install(app.handle()) {
                // Do not leave a background-only process without an entry point.
                #[cfg(target_os = "windows")]
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_skip_taskbar(false);
                }
                #[cfg(target_os = "macos")]
                app.set_activation_policy(tauri::ActivationPolicy::Regular);
                tray::show(app.handle());
                app.state::<Host>()
                    .startup_warnings
                    .lock()
                    .push(e.to_string());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Cannot initialize Stick")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(host) = app.try_state::<Host>() {
                    if let Some(node) = host.session.lock().node.take() {
                        node.shutdown();
                    }
                }
            }
        });
}
