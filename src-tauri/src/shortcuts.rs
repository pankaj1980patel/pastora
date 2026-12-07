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
                window::toggle_popup(app, Some("history"));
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
