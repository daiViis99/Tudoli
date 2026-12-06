//! Tudoli desktop shell. The UI talks to `tudoli-core` through a single `call` command that
//! uses the same dispatcher as the CLI and the MCP server. Background threads watch the
//! database for changes made by agents (to refresh the UI live) and deliver reminders.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use tudoli_core::{api, db, Actor, ErrorBody, Tudoli};
use tudoli_proofroom::{ProofroomConfig, ProofroomService};
use tudoli_voice::{KeyringStore, VoiceConfig, VoiceService};

struct AppState {
    tudoli: Mutex<Tudoli>,
    db_path: PathBuf,
    voice: VoiceService,
    proofroom: Arc<ProofroomService>,
    /// The registered push-to-talk shortcut (None while voice is off).
    voice_shortcut: Mutex<Option<Shortcut>>,
}

/// Every UI request. Runs on a worker thread: voice calls wait for the network.
#[tauri::command]
async fn call(app: AppHandle, method: String, params: Value) -> Result<Value, ErrorBody> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let run = |m: &str, p: Value| {
            let t = state.tudoli.lock().expect("db lock poisoned");
            api::dispatch(&t, &Actor::User, m, p)
        };
        if tudoli_proofroom::handles(&method) {
            // Own connection: the network call must not hold the UI's database lock.
            let t = Tudoli::open(&state.db_path).map_err(|e| e.to_json())?;
            state.proofroom.call_with(&t, &method, params)
        } else if tudoli_voice::handles(&method) {
            let cfg = {
                let t = state.tudoli.lock().expect("db lock poisoned");
                VoiceConfig::load(&t)
            }
            .map_err(|e| e.to_json())?;
            let mut exec = |m: &str, p: Value| run(m, p);
            state.voice.call(&method, params, &cfg, &mut exec)
        } else {
            run(&method, params)
        }
        .map_err(|e| e.to_json())
    })
    .await
    .map_err(|e| ErrorBody {
        code: "internal",
        message: e.to_string(),
    })?
}

/// (Un)register the global push-to-talk shortcut according to the voice settings.
#[tauri::command]
fn voice_apply(app: AppHandle, state: State<'_, AppState>) -> Result<Value, ErrorBody> {
    let cfg = {
        let t = state.tudoli.lock().expect("db lock poisoned");
        VoiceConfig::load(&t).map_err(|e| e.to_json())?
    };
    apply_voice_shortcut(&app, &cfg).map_err(|message| ErrorBody {
        code: "invalid_input",
        message,
    })?;
    Ok(json!({ "enabled": cfg.enabled }))
}

fn apply_voice_shortcut(app: &AppHandle, cfg: &VoiceConfig) -> Result<(), String> {
    let state = app.state::<AppState>();
    let gs = app.global_shortcut();
    let mut current = state.voice_shortcut.lock().expect("poisoned");
    if let Some(old) = current.take() {
        let _ = gs.unregister(old);
    }
    if !cfg.enabled || cfg.global_shortcut.trim().is_empty() {
        return Ok(());
    }
    let sc: Shortcut = cfg.global_shortcut.parse().map_err(|e| {
        format!(
            "invalid push-to-talk shortcut '{}': {e}",
            cfg.global_shortcut
        )
    })?;
    gs.register(sc)
        .map_err(|e| format!("could not register '{}': {e}", cfg.global_shortcut))?;
    *current = Some(sc);
    Ok(())
}

/// Location of the bundled `tudoli` CLI (shipped as a sidecar next to the app binary).
fn sidecar_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let name = if cfg!(windows) {
        "tudoli.exe"
    } else {
        "tudoli"
    };
    let p = dir.join(name);
    p.exists().then_some(p)
}

#[tauri::command]
fn cli_status(state: State<'_, AppState>) -> Value {
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|p| {
                p.join(if cfg!(windows) {
                    "tudoli.exe"
                } else {
                    "tudoli"
                })
            })
            .find(|p| p.exists())
    });
    json!({
        "bundled": sidecar_path().map(|p| p.display().to_string()),
        "installed": on_path.map(|p| p.display().to_string()),
        "db_path": state.db_path.display().to_string(),
    })
}

/// Make the bundled CLI available on PATH (`~/.local/bin/tudoli` symlink on Unix).
#[tauri::command]
fn install_cli() -> Result<String, String> {
    let src = sidecar_path().ok_or("the bundled CLI was not found next to the app")?;
    #[cfg(unix)]
    {
        let bin = dirs::home_dir()
            .ok_or("no home directory")?
            .join(".local/bin");
        std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
        let dest = bin.join("tudoli");
        if dest.exists() || dest.symlink_metadata().is_ok() {
            std::fs::remove_file(&dest).map_err(|e| e.to_string())?;
        }
        std::os::unix::fs::symlink(&src, &dest).map_err(|e| e.to_string())?;
        Ok(dest.display().to_string())
    }
    #[cfg(windows)]
    {
        let dir = dirs::data_local_dir()
            .ok_or("no local data directory")?
            .join("Programs")
            .join("Tudoli");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let dest = dir.join("tudoli.exe");
        std::fs::copy(&src, &dest).map_err(|e| e.to_string())?;
        Ok(format!("{} (add this folder to PATH)", dest.display()))
    }
}

/// Emit `db-changed` whenever the event log advances — including changes made by agents
/// through the CLI or MCP server in other processes.
fn spawn_change_watcher(app: AppHandle, path: PathBuf) {
    std::thread::spawn(move || {
        let watcher = match Tudoli::open(&path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("change watcher disabled: {e}");
                return;
            }
        };
        let mut last = watcher.last_seq().unwrap_or(0);
        loop {
            std::thread::sleep(Duration::from_millis(400));
            if let Ok(seq) = watcher.last_seq() {
                if seq != last {
                    last = seq;
                    let _ = app.emit("db-changed", json!({ "seq": seq }));
                }
            }
        }
    });
}

fn spawn_reminder_loop(app: AppHandle) {
    std::thread::spawn(move || loop {
        let due = {
            let state = app.state::<AppState>();
            let t = state.tudoli.lock().expect("db lock poisoned");
            let due = t.due_reminders(chrono::Utc::now()).unwrap_or_default();
            for d in &due {
                let _ = t.mark_reminder_fired(d.reminder.id);
            }
            due
        };
        for d in due {
            let _ = app
                .notification()
                .builder()
                .title(format!("⏰ {}", d.task.title))
                .body(format!("{} · {}", d.task.reference, d.task.status))
                .show();
            let _ = app.emit("reminder", &d);
        }
        std::thread::sleep(Duration::from_secs(20));
    });
}

/// Pull Proofroom review results in the background while the sync is enabled.
fn spawn_proofroom_loop(app: AppHandle, path: PathBuf, svc: Arc<ProofroomService>) {
    std::thread::spawn(move || {
        let mut last_run: Option<std::time::Instant> = None;
        let mut last_error: Option<String> = None;
        loop {
            std::thread::sleep(Duration::from_secs(15));
            let Ok(t) = Tudoli::open(&path) else { continue };
            let cfg = ProofroomConfig::load(&t).unwrap_or_default();
            if !cfg.enabled || cfg.url.trim().is_empty() {
                continue;
            }
            let every = Duration::from_secs(cfg.interval_min.max(1) * 60);
            if last_run.is_some_and(|at| at.elapsed() < every) {
                continue;
            }
            last_run = Some(std::time::Instant::now());
            match svc.sync(&t) {
                Ok(r) => {
                    last_error = None;
                    let n = r.changes.len() + r.reports.len();
                    if n > 0 {
                        let mut lines: Vec<String> = r.changes.clone();
                        lines.extend(r.reports.iter().cloned());
                        let _ = app
                            .notification()
                            .builder()
                            .title(format!("Proofroom: {n} update(s)"))
                            .body(lines.join("\n"))
                            .show();
                    }
                    let _ = app.emit("proofroom-synced", &r);
                }
                Err(e) => {
                    let msg = e.to_string();
                    if last_error.as_deref() != Some(msg.as_str()) {
                        eprintln!("proofroom sync: {msg}");
                        let _ = app.emit("proofroom-error", json!({ "message": msg }));
                    }
                    last_error = Some(msg);
                }
            }
        }
    });
}

fn global_shortcut(t: &Tudoli) -> String {
    t.get_setting("ui.global_shortcut")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "CommandOrControl+Shift+Space".to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db_path = db::default_db_path();
    let tudoli = Tudoli::open(&db_path).expect("failed to open the Tudoli database");
    // Agent runs that were left "running" by a previous session are marked interrupted.
    let _ = tudoli.reconcile_runs();
    let shortcut = global_shortcut(&tudoli);

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    let is_voice = app
                        .state::<AppState>()
                        .voice_shortcut
                        .lock()
                        .map(|s| s.as_ref() == Some(shortcut))
                        .unwrap_or(false);
                    if is_voice {
                        let pressed = event.state == ShortcutState::Pressed;
                        if pressed {
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.show();
                                let _ = w.unminimize();
                            }
                        }
                        let _ = app.emit("voice-ptt", json!({ "pressed": pressed }));
                        return;
                    }
                    if event.state == ShortcutState::Pressed {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                        let _ = app.emit("quick-add", ());
                    }
                })
                .build(),
        )
        .manage(AppState {
            tudoli: Mutex::new(tudoli),
            db_path: db_path.clone(),
            voice: VoiceService::new(Arc::new(KeyringStore::new())),
            proofroom: Arc::new(ProofroomService::new(Arc::new(
                tudoli_proofroom::KeyringStore,
            ))),
            voice_shortcut: Mutex::new(None),
        })
        .setup(move |app| {
            if let Err(e) = app.global_shortcut().register(shortcut.as_str()) {
                eprintln!("could not register global shortcut {shortcut}: {e}");
            }
            let voice_cfg = {
                let state = app.state::<AppState>();
                let t = state.tudoli.lock().expect("db lock poisoned");
                VoiceConfig::load(&t).unwrap_or_default()
            };
            if let Err(e) = apply_voice_shortcut(app.handle(), &voice_cfg) {
                eprintln!("voice shortcut disabled: {e}");
            }
            spawn_change_watcher(app.handle().clone(), db_path.clone());
            spawn_reminder_loop(app.handle().clone());
            let proofroom = app.state::<AppState>().proofroom.clone();
            spawn_proofroom_loop(app.handle().clone(), db_path.clone(), proofroom);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            call,
            cli_status,
            install_cli,
            voice_apply
        ])
        .run(tauri::generate_context!())
        .expect("error while running Tudoli");
}
