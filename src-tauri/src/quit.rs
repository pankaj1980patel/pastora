//! Quitting without losing note edits.
//!
//! The note editors autosave shortly after typing stops, so edits typed just before quitting may
//! still be unsaved. Each editor reports whether it has unsaved edits (`notes_dirty`). When the
//! app is asked to quit while some do, the quit waits: the editors are told to save
//! (`app-will-quit`), and each answers with `quit_continue` (saved, or the user chose to lose the
//! edits) or `quit_cancel` (keep editing). Asking to quit again while waiting is ignored while a
//! window asks "lose your edits?" and for a few seconds after (people double-press ⌘Q); after
//! that it quits at once, so a window that never answers can't keep the app running.
//!
//! A restart (update, reset) can't be held once asked for, so it calls `save_open_notes` first
//! and waits for the same answers.
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, ExitRequestApi, Window};

/// Menu id of the app menu's Quit item (⌘Q), which goes through `app.exit` so it can be held.
pub const MENU_ID: &str = "app-quit";

/// Windows (labels) whose note editor has unsaved edits.
static DIRTY: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// What to do once every window has answered.
enum Then {
    Quit,
    /// Tell the caller of `save_open_notes`: true to go ahead, false if called off.
    Tell(Sender<bool>),
}

/// While a quit waits: the windows that haven't answered yet, and what follows.
static WAITING: Mutex<Option<(BTreeSet<String>, Then)>> = Mutex::new(None);
/// When the current wait started.
static SINCE: Mutex<Option<Instant>> = Mutex::new(None);
/// Windows showing the "lose your edits?" question: a waiting quit or restart waits for it.
static ASKING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// A repeated quit request within this time of the first is a double-press, not "quit anyway".
const REPEAT_GRACE: Duration = Duration::from_secs(5);
/// How long an update or reset waits for open notes to save (longer while a window asks).
const RESTART_WAIT: Duration = Duration::from_secs(15);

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
    if dirty.is_empty() {
        return;
    }
    if waiting.is_some() {
        // Asked again while waiting. Ignore it while a window asks about the edits or right
        // after the first request; later, a window must be stuck: quit now.
        let recent = lock(&SINCE).is_some_and(|t| t.elapsed() < REPEAT_GRACE);
        if recent || !lock(&ASKING).is_empty() {
            api.prevent_exit();
        }
        return;
    }
    api.prevent_exit();
    *lock(&SINCE) = Some(Instant::now());
    *waiting = Some((dirty, Then::Quit));
    drop(waiting);
    let _ = app.emit("app-will-quit", "quit");
}

/// Before a restart: saves open note edits. The receiver says whether to go ahead (false: the
/// user chose to keep editing). `None`: a quit is already waiting for answers.
fn save_open_notes(app: &AppHandle) -> Option<Receiver<bool>> {
    let (tx, rx) = channel();
    let dirty = lock(&DIRTY).clone();
    let mut waiting = lock(&WAITING);
    if dirty.is_empty() {
        let _ = tx.send(true);
    } else if waiting.is_some() {
        return None;
    } else {
        *lock(&SINCE) = Some(Instant::now());
        *waiting = Some((dirty, Then::Tell(tx)));
        drop(waiting);
        let _ = app.emit("app-will-quit", "restart");
    }
    Some(rx)
}

/// Why a restart didn't go ahead.
#[derive(Debug, PartialEq)]
pub enum NotNow {
    /// The user chose "Keep Editing": nothing failed.
    Cancelled,
    /// A quit is already waiting for the editors.
    Busy,
    /// The editors didn't answer in time.
    NotSaved,
}

impl NotNow {
    pub fn why(&self) -> &'static str {
        match self {
            NotNow::Cancelled => "you chose to keep editing.",
            NotNow::Busy => "Pastora is already asking about quitting. Answer that first, then try again.",
            NotNow::NotSaved => "open notes couldn't be saved first. Try again when they're saved.",
        }
    }
}

/// Whether any note editor has unsaved edits (a restart will wait for them).
pub fn has_unsaved() -> bool {
    !lock(&DIRTY).is_empty()
}

/// Before a restart: saves open note edits, waiting at most a little while, so an editor that
/// never answers can't hold up an update or reset for good. Err: don't restart, and why.
pub fn wait_for_saves(app: &AppHandle) -> Result<(), NotNow> {
    let Some(rx) = save_open_notes(app) else {
        return Err(NotNow::Busy);
    };
    // Time out only while no window is asking the user: their answer may take a while.
    let mut deadline = Instant::now() + RESTART_WAIT;
    let answer = loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(go) => break Some(go),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break None,
            Err(_) if !lock(&ASKING).is_empty() => deadline = Instant::now() + RESTART_WAIT,
            Err(_) if Instant::now() >= deadline => break None,
            Err(_) => {}
        }
    };
    match answer {
        Some(true) => Ok(()),
        Some(false) => Err(NotNow::Cancelled),
        None => {
            // Stop waiting, so a later quit isn't taken for "asked again while waiting".
            let mut waiting = lock(&WAITING);
            if matches!(*waiting, Some((_, Then::Tell(_)))) {
                *waiting = None;
            }
            Err(NotNow::NotSaved)
        }
    }
}

/// A window no longer holds up a waiting quit; the quit goes ahead once no window does.
fn release(app: &AppHandle, label: &str) {
    let mut waiting = lock(&WAITING);
    let Some((w, _)) = waiting.as_mut() else { return };
    w.remove(label);
    if w.is_empty() {
        let then = waiting.take().map(|(_, t)| t);
        drop(waiting);
        match then {
            Some(Then::Tell(tx)) => {
                let _ = tx.send(true);
            }
            _ => {
                GO.store(true, Ordering::SeqCst);
                app.exit(0);
            }
        }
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
    if let Some((_, Then::Tell(tx))) = lock(&WAITING).take() {
        let _ = tx.send(false);
    }
}

/// The window shows (or no longer shows) the "lose your edits?" question.
#[tauri::command]
pub fn quit_asking(window: Window, asking: bool) {
    let label = window.label().to_string();
    if asking {
        lock(&ASKING).insert(label);
    } else {
        lock(&ASKING).remove(&label);
    }
}

/// A closed window has nothing left to save, and no longer holds up a quit.
pub fn forget(app: &AppHandle, label: &str) {
    lock(&DIRTY).remove(label);
    lock(&ASKING).remove(label);
    release(app, label);
}
