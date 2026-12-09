use crate::settings::Shortcuts;
use crate::state::{state, Action};
use crate::{actions, window};
use std::collections::HashMap;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

pub fn handle(app: &AppHandle, shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state != ShortcutState::Pressed {
        return;
    }
    let action = state(app).shortcut_map.lock().unwrap_or_else(|e| e.into_inner()).get(&shortcut.id()).copied();
    match action {
        Some(Action::OpenPopup) => {
            if !actions::continue_sequence(app) {
                window::toggle_history(app);
            }
        }
        Some(Action::OpenPins) => window::show_popup(app, Some("pins")),
        Some(Action::OpenSecure) => window::show_popup(app, Some("secure")),
        Some(Action::OpenNotes) => window::show_popup(app, Some("notes")),
        Some(Action::OpenNotesWindow) => window::open_notes(app, None),
        Some(Action::LockVault) => actions::lock_vault(app),
        Some(Action::TogglePause) => actions::toggle_pause(app),
        None => {}
    }
}

/// Registers all global shortcuts. A bad or duplicate shortcut is an error and changes nothing.
/// A shortcut another app already holds is skipped, so it can't take the others down with it
/// (or leave none registered): it is returned, and remembered for Settings to show.
pub fn apply(app: &AppHandle, sc: &Shortcuts) -> Result<Vec<String>, String> {
    let pairs = [
        (&sc.open_popup, Action::OpenPopup),
        (&sc.open_pins, Action::OpenPins),
        (&sc.open_secure, Action::OpenSecure),
        (&sc.lock_vault, Action::LockVault),
        (&sc.toggle_pause, Action::TogglePause),
        (&sc.open_notes, Action::OpenNotes),
        (&sc.open_notes_window, Action::OpenNotesWindow),
    ];
    let mut parsed = vec![];
    for (accel, action) in pairs {
        if accel.trim().is_empty() {
            continue;
        }
        let s: Shortcut = accel.parse().map_err(|e| format!("“{accel}” is not a valid shortcut: {e}"))?;
        if parsed.iter().any(|(p, _, _): &(Shortcut, Action, &String)| p.id() == s.id()) {
            return Err(format!("“{accel}” is used for two actions"));
        }
        parsed.push((s, action, accel));
    }

    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut map = HashMap::new();
    let mut failed = vec![];
    for (s, action, accel) in &parsed {
        match gs.register(*s) {
            Ok(()) => {
                map.insert(s.id(), *action);
            }
            Err(e) => {
                log::warn!("shortcuts: could not register {accel}: {e}");
                failed.push(accel.to_string());
            }
        }
    }
    *state(app).shortcut_map.lock().unwrap_or_else(|e| e.into_inner()) = map;
    *state(app).shortcut_failed.lock().unwrap_or_else(|e| e.into_inner()) = failed.clone();
    Ok(failed)
}

/// At startup: tells the user that shortcuts another app already uses won't work, instead of
/// them silently doing nothing. Once answered, the same set isn't warned about again; a new
/// taken shortcut warns again.
pub fn warn_taken(app: &AppHandle, mut failed: Vec<String>) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    failed.sort();
    let record = state(app).data_dir.join("warned-taken-shortcuts.json");
    if failed.is_empty() {
        let _ = std::fs::remove_file(&record);
        return;
    }
    let warned: Vec<String> = std::fs::read(&record).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if warned == failed {
        return;
    }
    let keys = failed.iter().map(|k| format!("“{k}”")).collect::<Vec<_>>().join(", ");
    let (what, it) = if failed.len() == 1 { ("shortcut", "it") } else { ("shortcuts", "them") };
    let text = format!(
        "Another app already uses the {what} {keys}, so Pastora's {what} won't work. Change or clear {it} in Settings → Shortcuts."
    );
    let app = app.clone();
    // After startup, so the dialog doesn't hold up the app coming up.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let opener = app.clone();
        app.dialog()
            .message(text)
            .title("Shortcut not available")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom("Open Settings".into(), "Not Now".into()))
            .show(move |open| {
                if let Ok(b) = serde_json::to_vec(&failed) {
                    let _ = std::fs::write(&record, b);
                }
                if open {
                    window::open_settings(&opener, Some("shortcuts"));
                }
            });
    });
}
