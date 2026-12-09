//! Quitting without losing note edits.
//!
//! The note editors autosave shortly after typing stops, so edits typed just before quitting may
//! still be unsaved. Each editor reports whether it has unsaved edits (`notes_dirty`). When the
//! app is asked to quit while some do, the quit waits: the editors are told to save
//! (`app-will-quit`), and each answers with `quit_continue` (saved, or the user chose to lose the
//! edits) or `quit_cancel` (keep editing). Asking to quit again while waiting quits at once, so a
//! window that never answers can't keep the app running.
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, ExitRequestApi, Window};

/// Menu id of the app menu's Quit item (⌘Q), which goes through `app.exit` so it can be held.
pub const MENU_ID: &str = "app-quit";

/// Windows (labels) whose note editor has unsaved edits.
static DIRTY: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// While a quit waits: the windows that haven't answered yet.
static WAITING: Mutex<Option<BTreeSet<String>>> = Mutex::new(None);
/// Set once the quit may go ahead.
static GO: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Called for every quit request (tray Quit, ⌘Q). Holds it while note edits are unsaved.
pub fn on_exit_requested(app: &AppHandle, api: &ExitRequestApi) {
    if GO.load(Ordering::SeqCst) {
        return;
    }
    let dirty = lock(&DIRTY).clone();
    let mut waiting = lock(&WAITING);
    if dirty.is_empty() || waiting.is_some() {
        return; // nothing unsaved, or asked again while waiting: quit now
    }
    api.prevent_exit();
    *waiting = Some(dirty);
    drop(waiting);
    let _ = app.emit("app-will-quit", ());
}

/// A window no longer holds up a waiting quit; the quit goes ahead once no window does.
fn release(app: &AppHandle, label: &str) {
    let mut waiting = lock(&WAITING);
    let Some(w) = waiting.as_mut() else { return };
    w.remove(label);
    if w.is_empty() {
        *waiting = None;
        drop(waiting);
        GO.store(true, Ordering::SeqCst);
        app.exit(0);
    }
}

/// A window's note editor has (or no longer has) unsaved edits. Saved (e.g. by the autosave,
/// before the quit request reached the window) also releases a waiting quit.
#[tauri::command]
pub fn notes_dirty(app: AppHandle, window: Window, dirty: bool) {
    let label = window.label().to_string();
    if dirty {
        lock(&DIRTY).insert(label);
    } else {
        lock(&DIRTY).remove(&label);
        release(&app, &label);
    }
}

/// Answer to `app-will-quit`: the window's edits are saved, it had none, or the user chose to
/// lose them. Its unsaved state is left as reported, so if another window calls the quit off,
/// the next quit still waits for this one.
#[tauri::command]
pub fn quit_continue(app: AppHandle, window: Window) {
    release(&app, window.label());
}

/// The user wants to keep editing: the quit is called off.
#[tauri::command]
pub fn quit_cancel() {
    *lock(&WAITING) = None;
}

/// A closed window has nothing left to save, and no longer holds up a quit.
pub fn forget(app: &AppHandle, label: &str) {
    lock(&DIRTY).remove(label);
    release(app, label);
}
