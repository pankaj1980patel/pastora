//! Notes: plain `.txt` files in a folder the user can see (default `~/Documents/Pastora Notes`).
//!
//! One note = one file. The file name (without `.txt`) is the title and the id, the content is
//! the body, and the file's modified time is "last edited". Pinned notes are listed, in order,
//! in a hidden `.pastora.json` in the same folder.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const EXT: &str = ".txt";
const META: &str = ".pastora.json";
/// Larger files are skipped: notes are short text, not documents.
const MAX_BYTES: u64 = 1024 * 1024;
/// Saving more would make the note disappear from the list (see `MAX_BYTES`).
pub const TOO_LARGE: &str =
    "Notes can be up to 1 MB, and this one is larger. Shorten it, or keep long text in a document.";
const MAX_TITLE: usize = 100;
/// File names are limited to 255 bytes; leave room for " 9999.txt". Non-English titles take
/// 2–4 bytes a character, so characters alone aren't a safe limit.
const MAX_TITLE_BYTES: usize = 200;

type Res<T> = Result<T, String>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    /// File name, e.g. `Groceries.txt`. Used as the id.
    pub name: String,
    pub title: String,
    pub body: String,
    pub modified_at: i64,
    pub pinned: bool,
    /// The file isn't UTF-8 text (e.g. Latin-1 or UTF-16 from another editor). It is shown with
    /// unreadable bytes replaced, and can't be saved, since that would damage it.
    pub read_only: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Meta {
    #[serde(default)]
    pinned: Vec<String>,
}

fn io<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Accepts only a plain `*.txt` file name, so a name from the UI can't reach outside `dir`.
fn check_name(name: &str) -> Res<()> {
    let ok = name.ends_with(EXT)
        && name.len() > EXT.len()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0']);
    if ok {
        Ok(())
    } else {
        Err("Invalid note name".into())
    }
}

fn path_of(dir: &Path, name: &str) -> Res<PathBuf> {
    check_name(name)?;
    Ok(dir.join(name))
}

/// Writes through a temp file and a rename, so a crash never leaves a half-written file.
///
/// A symlinked note is written where the link points, so the link stays a link. The temp file
/// starts as a copy of the old file, so the saved file keeps its permissions and (on macOS) its
/// extended attributes, such as Finder tags.
///
/// `unchanged_since`: the modified time the caller checked. It is checked again just before the
/// rename, so a change made meanwhile (sync, another app) gives `CONFLICT` instead of being lost.
/// This is best effort: a write landing between that last check and the rename itself (a window
/// of microseconds) is still replaced. Ordinary file systems offer no compare-and-swap rename.
fn write_atomic(path: &Path, data: &[u8], unchanged_since: Option<i64>) -> Res<()> {
    use std::io::Write;
    let target = match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => fs::canonicalize(path).map_err(io)?,
        _ => path.to_path_buf(),
    };
    // A short, fixed-length name: a note's own name may already be near the 255-byte limit.
    let id = uuid::Uuid::new_v4().simple().to_string();
    let tmp = target.with_file_name(format!(".pastora-{}.tmp", &id[..12]));
    let write = || -> std::io::Result<()> {
        // A read-only note (its permissions, not a Finder lock) is still saved, as before, and
        // stays read-only: the copy is made writable for the write, then given them back.
        let mut keep = None;
        if target.exists() {
            fs::copy(&target, &tmp)?;
            let perms = fs::metadata(&tmp)?.permissions();
            if perms.readonly() {
                fs::set_permissions(&tmp, writable(&perms))?;
                keep = Some(perms);
            }
        }
        let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        if let Some(perms) = keep {
            fs::set_permissions(&tmp, perms)?;
        }
        if let Some(t) = unchanged_since {
            if fs::metadata(&target).map(|m| modified_ms(&m)).ok() != Some(t) {
                return Err(std::io::Error::other(CONFLICT));
            }
        }
        fs::rename(&tmp, &target)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io(e)
    })
}

/// `perms` with write access for the owner only (not for everyone).
fn writable(perms: &fs::Permissions) -> fs::Permissions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::Permissions::from_mode(perms.mode() | 0o200)
    }
    #[cfg(not(unix))]
    {
        let mut p = perms.clone();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        p
    }
}

/// Changes to notes and pins run one at a time, so two windows saving at once (the popup and the
/// Notes window) can't slip between each other's conflict check and write.
fn write_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The pin list. A missing file means no pins; a file that can't be read or parsed (e.g. a
/// half-synced copy) is an error, so changes never overwrite pins that are still in it.
fn load_meta(dir: &Path) -> Res<Meta> {
    match fs::read(dir.join(META)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Meta::default()),
        Err(_) => Err(BAD_META.into()),
        Ok(b) => serde_json::from_slice(&b).map_err(|_| BAD_META.into()),
    }
}

const BAD_META_LIST: &str =
    "The pin list (.pastora.json) in the notes folder can't be read, so pinned notes are shown unpinned. Fix or delete that file.";

const BAD_META: &str =
    "The pin list (.pastora.json) in the notes folder can't be read, so pins weren't changed. Fix or delete that file.";

fn save_meta(dir: &Path, m: &Meta) -> Res<()> {
    write_atomic(&dir.join(META), &serde_json::to_vec_pretty(m).map_err(io)?, None)
}

/// Added to the title of a copy saved because the note changed elsewhere (see the frontend's
/// `saveNote`). Kept when a long title is shortened, so the copy still says what it is.
pub const CONFLICT_SUFFIX: &str = " (conflicted copy)";

/// Turns a title into a safe file stem: no path or reserved characters, trimmed, capped.
fn clean_title(title: &str, body: &str) -> String {
    if let Some(base) = title.strip_suffix(CONFLICT_SUFFIX) {
        let room = (MAX_TITLE - CONFLICT_SUFFIX.chars().count(), MAX_TITLE_BYTES - CONFLICT_SUFFIX.len());
        let base = shorten(base, room).or_else(|| shorten(first_line(body), room)).unwrap_or_else(|| "Untitled".into());
        return format!("{base}{CONFLICT_SUFFIX}");
    }
    let room = (MAX_TITLE, MAX_TITLE_BYTES);
    shorten(title, room).or_else(|| shorten(first_line(body), room)).unwrap_or_else(|| "Untitled".into())
}

fn first_line(body: &str) -> &str {
    body.lines().find(|l| !l.trim().is_empty()).unwrap_or("")
}

/// A safe file stem from `s`, at most `max_chars` characters and `max_bytes` bytes; `None` if
/// nothing is left.
fn shorten(s: &str, (max_chars, max_bytes): (usize, usize)) -> Option<String> {
    let pick = |s: &str| -> String {
        let s: String = s
            .chars()
            .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { ' ' } else { c })
            .collect();
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        let s = s.trim_start_matches('.').trim().to_string();
        let mut out = String::new();
        for c in s.chars().take(max_chars) {
            if out.len() + c.len_utf8() > max_bytes {
                break; // only between characters
            }
            out.push(c);
        }
        // Windows (and Windows-formatted drives or sync) drops trailing dots and spaces.
        let out = out.trim_end_matches(['.', ' ']).to_string();
        avoid_reserved(out)
    };
    Some(pick(s)).filter(|t| !t.is_empty())
}

/// Windows can't create files named CON, NUL, COM1… (with any extension), so notes synced or
/// opened there would break. Such titles get a trailing "_".
fn avoid_reserved(stem: String) -> String {
    let base = stem.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit()
            && base.as_bytes()[3] != b'0');
    if reserved {
        format!("{stem}_")
    } else {
        stem
    }
}

/// File names to try for `stem`: `stem.txt`, then `stem 2.txt`, `stem 3.txt`…
fn candidates(stem: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(format!("{stem}{EXT}")).chain((2..10_000).map(move |i| format!("{stem} {i}{EXT}")))
}

fn title_of(name: &str) -> &str {
    &name[..name.len() - EXT.len()]
}

/// Renames `old_name` to the first free name for `stem`, never replacing another file.
/// Returns the new name.
fn rename_no_clobber(dir: &Path, old_name: &str, stem: &str) -> Res<String> {
    let old = dir.join(old_name);
    for cand in candidates(stem) {
        let new = dir.join(&cand);
        // Same file *and* the same name ignoring case: a hard link under another name is a
        // different note as far as the user can tell, so its name counts as taken. (Renaming
        // onto a hard link of the same file does nothing and reports success.)
        if same_file(&old, &new) && cand.to_lowercase() == old_name.to_lowercase() {
            // The name already points at this very file: it is the old name, or differs from it
            // only in case on a case-insensitive disk. A plain rename (or nothing) is safe.
            if cand != old_name {
                fs::rename(&old, &new).map_err(io)?;
            }
            return Ok(cand);
        }
        // A hard link fails if the name is taken, so nothing is ever overwritten.
        match fs::hard_link(&old, &new) {
            Ok(()) => {
                if let Err(e) = fs::remove_file(&old) {
                    let _ = fs::remove_file(&new);
                    return Err(io(e));
                }
                return Ok(cand);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            // Disks without hard links: check, then rename.
            Err(_) => {
                if new.exists() {
                    continue;
                }
                fs::rename(&old, &new).map_err(io)?;
                return Ok(cand);
            }
        }
    }
    Err("Too many notes with this title".into())
}

/// Whether both paths name the same file on disk (compared by identity, not by name, so a
/// different file whose name differs only in case is never mistaken for this one).
fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ma.dev() == mb.dev() && ma.ino() == mb.ino()
    }
    #[cfg(not(unix))]
    {
        // Windows disks are case-insensitive: two names that exist and match ignoring case are
        // the same file.
        let _ = (ma, mb);
        a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
    }
}

fn ensure_dir(dir: &Path) -> Res<()> {
    fs::create_dir_all(dir).map_err(|e| format!("Couldn't create the notes folder: {e}"))
}

fn modified_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Text of files already read, keyed by path, so listing (on every search keystroke, focus and
/// popup show) only reads files that changed. Only the current folder's files are kept.
struct Cached {
    stamp: Stamp,
    body: String,
    read_only: bool,
}

/// What tells a file changed. Besides modified time and size, the inode (changed by an atomic
/// save) and the change time (by any write) catch an edit that keeps the size within one tick.
#[derive(PartialEq, Clone, Copy)]
struct Stamp {
    modified: SystemTime,
    len: u64,
    ino: u64,
    changed: i128,
}

/// `None`: don't trust a cached copy. Files modified in the last few seconds are always read
/// again, since coarse timestamps (FAT, network drives) can't tell two quick edits apart.
fn stamp(meta: &fs::Metadata) -> Option<Stamp> {
    let modified = meta.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).unwrap_or_default();
    if age < Duration::from_secs(3) {
        return None;
    }
    #[cfg(unix)]
    let (ino, changed) = {
        use std::os::unix::fs::MetadataExt;
        (meta.ino(), meta.ctime() as i128 * 1_000_000_000 + meta.ctime_nsec() as i128)
    };
    #[cfg(not(unix))]
    let (ino, changed) = (0, 0);
    Some(Stamp { modified, len: meta.len(), ino, changed })
}

fn cache() -> &'static Mutex<HashMap<PathBuf, Cached>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Cached>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Decodes a note file. Not UTF-8: shown with replacement characters, and read-only.
fn decode(bytes: Vec<u8>) -> (String, bool) {
    match String::from_utf8(bytes) {
        Ok(s) => (s, false),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
    }
}

fn read_note(dir: &Path, name: &str, pinned: bool) -> Option<Note> {
    let path = dir.join(name);
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let stamp = stamp(&meta);
    let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
    let hit = c.get(&path).filter(|e| Some(e.stamp) == stamp);
    let (body, read_only) = match hit {
        Some(e) => (e.body.clone(), e.read_only),
        None => {
            let (body, read_only) = decode(fs::read(&path).ok()?);
            match stamp {
                Some(stamp) => c.insert(path, Cached { stamp, body: body.clone(), read_only }),
                None => c.remove(&path),
            };
            (body, read_only)
        }
    };
    Some(Note {
        name: name.to_string(),
        title: name[..name.len() - EXT.len()].to_string(),
        body,
        modified_at: modified_ms(&meta),
        pinned,
        read_only,
    })
}

/// The notes, and a problem worth showing alongside them (the pin list can't be read).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub notes: Vec<Note>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[cfg(test)]
pub fn list(dir: &Path, query: &str) -> Res<Vec<Note>> {
    listing(dir, query).map(|l| l.notes)
}

/// Pinned notes first (in pinned order), then the rest, newest first.
///
/// A folder that can't be read is an error, not an empty list: an unmounted drive must not look
/// as if every note was deleted. Only a folder that isn't made yet (it's created with the first
/// note), inside a folder that is there, counts as empty.
pub fn listing(dir: &Path, query: &str) -> Res<Listing> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && dir.parent().is_some_and(|p| p.is_dir()) => {
            return Ok(Listing { notes: vec![], warning: None })
        }
        Err(e) => return Err(format!("Couldn't open the notes folder {}: {e}", dir.display())),
    };
    // A damaged pin list shows the notes unpinned, with a warning (and pins aren't changed).
    let (meta, warning) = match load_meta(dir) {
        Ok(m) => (m, None),
        Err(_) => (Meta::default(), Some(BAD_META_LIST.to_string())),
    };
    let rank: HashMap<&str, usize> = meta.pinned.iter().enumerate().map(|(i, p)| (p.as_str(), i)).rev().collect();
    let q = query.trim().to_lowercase();
    let mut seen = HashSet::new();
    let mut notes: Vec<Note> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| check_name(n).is_ok())
        .inspect(|n| {
            seen.insert(dir.join(n));
        })
        .filter_map(|n| {
            let pinned = rank.contains_key(n.as_str());
            read_note(dir, &n, pinned)
        })
        .filter(|n| q.is_empty() || n.title.to_lowercase().contains(&q) || n.body.to_lowercase().contains(&q))
        .collect();
    // Keep only this folder's files that are still there (not those of earlier folders).
    cache().lock().unwrap_or_else(|e| e.into_inner()).retain(|p, _| seen.contains(p));
    let rank = |n: &Note| rank.get(n.name.as_str()).copied().unwrap_or(usize::MAX);
    notes.sort_by(|a, b| rank(a).cmp(&rank(b)).then(b.modified_at.cmp(&a.modified_at)).then(a.name.cmp(&b.name)));
    Ok(Listing { notes, warning })
}

pub fn read(dir: &Path, name: &str) -> Res<Note> {
    let path = path_of(dir, name)?;
    if !path.is_file() {
        return Err("Note not found".into());
    }
    let pinned = load_meta(dir).unwrap_or_default().pinned.iter().any(|p| p == name);
    read_note(dir, name, pinned).ok_or_else(|| "Note is too large or unreadable".into())
}

/// Result of a save: the note's file name (it changes when the title does) and its new
/// modified time, which the next save passes back to detect changes made by other apps.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub name: String,
    pub modified_at: i64,
    /// The text was saved but the file couldn't be renamed to the new title. It keeps `name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rename_error: Option<String>,
}

/// The note's file is gone (moved, renamed or deleted outside Pastora, or the folder changed).
pub const GONE: &str = "NOTE_GONE";
/// The file changed since it was loaded (another app, or sync).
pub const CONFLICT: &str = "NOTE_CONFLICT";

fn saved(dir: &Path, name: String) -> Res<Saved> {
    let meta = fs::metadata(dir.join(&name)).map_err(io)?;
    Ok(Saved { name, modified_at: modified_ms(&meta), rename_error: None })
}

/// Removes `name` from the pins: a pin left over from a file deleted outside Pastora must not
/// make a new note with the same name show up pinned. Best effort.
fn forget_stale_pin(dir: &Path, name: &str) {
    if let Ok(mut m) = load_meta(dir) {
        if m.pinned.iter().any(|p| p == name) {
            m.pinned.retain(|p| p != name);
            let _ = save_meta(dir, &m);
        }
    }
}

/// Creates a note under the first free name for its title. Never replaces a file.
pub fn create(dir: &Path, title: &str, body: &str) -> Res<Saved> {
    use std::io::Write;
    let _guard = write_lock();
    if body.len() as u64 > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    ensure_dir(dir)?;
    let stem = clean_title(title, body);
    for cand in candidates(&stem) {
        let path = dir.join(&cand);
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(body.as_bytes()).and_then(|_| f.sync_all()) {
                    let _ = fs::remove_file(&path);
                    return Err(io(e));
                }
                forget_stale_pin(dir, &cand);
                return saved(dir, cand);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io(e)),
        }
    }
    Err("Too many notes with this title".into())
}

/// Saves a note's text. `title` is given only when the user changed it, and then the file is
/// renamed to match; otherwise the file keeps its name, whatever it is. `expected_modified` is
/// the modified time from when the note was loaded or last saved: if the file changed since,
/// nothing is written and `CONFLICT` is returned.
///
/// The text is written first and the rename comes last. Once the text is written the save
/// succeeds: a failed rename is reported in `rename_error` (with the new modified time, so the
/// next save isn't mistaken for a conflict), and the file keeps the name the caller knows.
///
/// A file that isn't UTF-8 is refused (it would be damaged), and Windows line endings (CRLF)
/// are kept: the editor works with `\n` only.
pub fn update(dir: &Path, name: &str, title: Option<&str>, body: &str, expected_modified: Option<i64>) -> Res<Saved> {
    let _guard = write_lock();
    let path = path_of(dir, name)?;
    let meta = fs::metadata(&path).map_err(|_| GONE.to_string())?;
    if !meta.is_file() {
        return Err(GONE.into());
    }
    if expected_modified.is_some_and(|t| t != modified_ms(&meta)) {
        return Err(CONFLICT.into());
    }
    let old = fs::read(&path).map_err(io)?;
    if std::str::from_utf8(&old).is_err() {
        return Err(NOT_UTF8.into());
    }
    // Keep Windows line endings if the file used them (judged by its first line break).
    let crlf = old.iter().position(|&b| b == b'\n').is_some_and(|i| i > 0 && old[i - 1] == b'\r');
    let text = if crlf && !body.contains('\r') {
        body.replace('\n', "\r\n")
    } else {
        body.to_string()
    };
    if text.len() as u64 > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    write_atomic(&path, text.as_bytes(), Some(modified_ms(&meta)))?;

    let stem = title.map(|t| clean_title(t, body));
    let Some(stem) = stem.filter(|s| s != title_of(name)) else { return saved(dir, name.to_string()) };
    // Read the pins before renaming: if they can't be read, a renamed note would lose its pin
    // (the pin list would still name the old file), so don't rename.
    let Ok(mut m) = load_meta(dir) else {
        return renamed_failed(dir, name, format!("Saved, but the file wasn't renamed. {BAD_META_RENAME}"));
    };
    let new_name = match rename_no_clobber(dir, name, &stem) {
        Ok(n) => n,
        Err(e) => return renamed_failed(dir, name, format!("Saved, but the file couldn't be renamed: {e}")),
    };
    if new_name != name {
        // Carry the pin over (and drop a stale pin for the new name).
        {
            let was_pinned = m.pinned.iter().any(|p| p == name);
            let stale = m.pinned.contains(&new_name);
            if was_pinned || stale {
                m.pinned.retain(|p| *p != new_name);
                for p in m.pinned.iter_mut().filter(|p| *p == name) {
                    *p = new_name.clone();
                }
                if let Err(e) = save_meta(dir, &m) {
                    // Undo, so the note keeps its pin and the name the caller knows.
                    let msg = format!("Saved, but the file couldn't be renamed (the pin list couldn't be updated: {e})");
                    if fs::rename(dir.join(&new_name), &path).is_ok() {
                        return renamed_failed(dir, name, msg);
                    }
                    return renamed_failed(dir, &new_name, msg);
                }
            }
        }
    }
    saved(dir, new_name)
}

/// The text is saved under `name`, but the rename didn't happen.
fn renamed_failed(dir: &Path, name: &str, msg: String) -> Res<Saved> {
    let mut s = saved(dir, name.to_string())?;
    s.rename_error = Some(msg);
    Ok(s)
}

const BAD_META_RENAME: &str =
    "The pin list (.pastora.json) in the notes folder can't be read, and renaming would lose this note's pin. Fix or delete that file.";

pub const NOT_UTF8_COPY: &str =
    "This file isn't UTF-8 text, so it can't be copied without damaging it. Open it in the app that made it, or save it as UTF-8.";

pub const NOT_UTF8: &str =
    "This file isn't UTF-8 text (it was probably made in another editor), so Pastora opens it read-only to avoid damaging it.";

/// Moves the note to the Trash (not a permanent delete: it is the user's file).
pub fn delete(dir: &Path, name: &str) -> Res<()> {
    let _guard = write_lock();
    let path = path_of(dir, name)?;
    if path.exists() {
        trash::delete(&path).map_err(|e| format!("Couldn't move the note to the Trash: {e}"))?;
    }
    forget_stale_pin(dir, name);
    Ok(())
}

/// Pins the note if it isn't pinned, otherwise unpins it, judged by the pin list on disk (not a
/// list on screen, which a save may have just made outdated). Returns whether it's now pinned.
pub fn toggle_pinned(dir: &Path, name: &str) -> Res<bool> {
    let _guard = write_lock();
    check_name(name)?;
    let mut m = load_meta(dir)?;
    let pinned = !m.pinned.iter().any(|p| p == name);
    m.pinned.retain(|p| p != name);
    if pinned {
        ensure_dir(dir)?;
        m.pinned.push(name.to_string());
    }
    save_meta(dir, &m)?;
    Ok(pinned)
}

/// Pins or unpins a note. Pins of files that are briefly missing (e.g. mid-sync) are kept.
#[cfg(test)]
pub fn set_pinned(dir: &Path, name: &str, pinned: bool) -> Res<()> {
    let _guard = write_lock();
    check_name(name)?;
    let mut m = load_meta(dir)?;
    m.pinned.retain(|p| p != name);
    if pinned {
        ensure_dir(dir)?;
        m.pinned.push(name.to_string());
    }
    save_meta(dir, &m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("pastora-notes-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(dir: &Path, q: &str) -> Vec<String> {
        list(dir, q).unwrap().into_iter().map(|n| n.name).collect()
    }

    fn mtime(dir: &Path, name: &str) -> i64 {
        read(dir, name).unwrap().modified_at
    }

    #[test]
    fn create_list_search_and_pin_order() {
        let d = temp_dir();
        let a = create(&d, "Alpha", "first body").unwrap().name;
        std::thread::sleep(std::time::Duration::from_millis(20));
        let b = create(&d, "", "Beta line\nmore").unwrap().name;
        assert_eq!(a, "Alpha.txt");
        assert_eq!(b, "Beta line.txt");
        assert_eq!(names(&d, ""), vec![b.clone(), a.clone()]);
        assert_eq!(names(&d, "FIRST"), vec![a.clone()]);
        set_pinned(&d, &a, true).unwrap();
        assert_eq!(names(&d, ""), vec![a.clone(), b.clone()]);
        assert!(read(&d, &a).unwrap().pinned);
        set_pinned(&d, &a, false).unwrap();
        assert_eq!(names(&d, ""), vec![b, a]);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn clash_suffix_and_rename_keeps_pin() {
        let d = temp_dir();
        let a = create(&d, "Note", "x").unwrap().name;
        let b = create(&d, "Note", "y").unwrap().name;
        assert_eq!(b, "Note 2.txt");
        set_pinned(&d, &a, true).unwrap();
        let r = update(&d, &a, Some("Renamed: here"), "x2", Some(mtime(&d, &a))).unwrap();
        assert_eq!(r.name, "Renamed here.txt");
        let n = read(&d, &r.name).unwrap();
        assert!(n.pinned);
        assert_eq!(n.body, "x2");
        assert_eq!(n.modified_at, r.modified_at);
        assert!(!d.join(&a).exists());
        // Renaming onto a taken name gets a suffix and never replaces the other note.
        assert_eq!(update(&d, &b, Some("Renamed here"), "y", None).unwrap().name, "Renamed here 2.txt");
        assert_eq!(read(&d, "Renamed here.txt").unwrap().body, "x2");
        // Case-only rename.
        assert_eq!(update(&d, "Renamed here.txt", Some("renamed here"), "x3", None).unwrap().name, "renamed here.txt");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn no_rename_unless_title_given() {
        let d = temp_dir();
        // A name the user chose in Finder, which clean_title would change.
        fs::write(d.join("my  odd   name.txt"), "first line").unwrap();
        let r = update(&d, "my  odd   name.txt", None, "a new first line", None).unwrap();
        assert_eq!(r.name, "my  odd   name.txt");
        assert_eq!(read(&d, &r.name).unwrap().body, "a new first line");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn conflict_and_gone_write_nothing() {
        let d = temp_dir();
        let s = create(&d, "Synced", "v1").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(d.join("Synced.txt"), "changed elsewhere").unwrap();
        assert_eq!(update(&d, &s.name, None, "my edit", Some(s.modified_at)).unwrap_err(), CONFLICT);
        assert_eq!(read(&d, &s.name).unwrap().body, "changed elsewhere");
        assert_eq!(update(&d, "Missing.txt", None, "x", None).unwrap_err(), GONE);
        assert!(!d.join("Missing.txt").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn damaged_pin_file_is_never_overwritten() {
        let d = temp_dir();
        let a = create(&d, "A", "a").unwrap().name;
        fs::write(d.join(META), "{ half-synced").unwrap();
        assert!(set_pinned(&d, &a, true).is_err());
        // The text is saved but the note isn't renamed (that would lose its pin), and says why.
        let s = update(&d, &a, Some("B"), "new", None).unwrap();
        assert_eq!(s.name, a);
        assert!(s.rename_error.is_some());
        assert_eq!(fs::read_to_string(d.join(&a)).unwrap(), "new");
        assert_eq!(fs::read_to_string(d.join(META)).unwrap(), "{ half-synced");
        assert_eq!(names(&d, ""), vec![a.clone()]);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn pins_survive_missing_files_but_not_reused_names() {
        let d = temp_dir();
        let a = create(&d, "Keep", "k").unwrap().name;
        let b = create(&d, "Other", "o").unwrap().name;
        set_pinned(&d, &a, true).unwrap();
        // "Keep" is briefly missing (mid-sync): pinning another note keeps its pin.
        fs::rename(d.join(&a), d.join(".away")).unwrap();
        set_pinned(&d, &b, true).unwrap();
        fs::rename(d.join(".away"), d.join(&a)).unwrap();
        assert_eq!(load_meta(&d).unwrap().pinned, vec![a.clone(), b.clone()]);
        assert_eq!(names(&d, ""), vec![a.clone(), b.clone()]);
        // Deleted outside Pastora, then a new note gets the name: it isn't pinned.
        fs::remove_file(d.join(&a)).unwrap();
        let n = create(&d, "Keep", "new").unwrap().name;
        assert_eq!(n, a);
        assert!(!read(&d, &n).unwrap().pinned);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn rejects_unsafe_names() {
        let d = temp_dir();
        assert!(read(&d, "../x.txt").is_err());
        assert!(update(&d, "a/b.txt", None, "b", None).is_err());
        assert!(set_pinned(&d, ".pastora.json", true).is_err());
        assert!(read(&d, "notes.md").is_err());
        assert!(check_name("Wait... what.txt").is_ok());
        assert_eq!(clean_title("  ..hidden  ", ""), "hidden");
        assert_eq!(clean_title("", "\n\n"), "Untitled");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn non_utf8_files_are_read_only_and_never_written() {
        let d = temp_dir();
        let latin1 = b"caf\xe9 au lait".to_vec();
        fs::write(d.join("Latin.txt"), &latin1).unwrap();
        let n = read(&d, "Latin.txt").unwrap();
        assert!(n.read_only);
        assert!(n.body.contains('\u{FFFD}'));
        assert_eq!(update(&d, "Latin.txt", None, &n.body, Some(n.modified_at)).unwrap_err(), NOT_UTF8);
        assert_eq!(fs::read(d.join("Latin.txt")).unwrap(), latin1);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn crlf_line_endings_are_kept() {
        let d = temp_dir();
        fs::write(d.join("Win.txt"), b"one\r\ntwo\r\n").unwrap();
        let n = read(&d, "Win.txt").unwrap();
        update(&d, "Win.txt", None, "one\ntwo\nthree\n", Some(n.modified_at)).unwrap();
        assert_eq!(fs::read(d.join("Win.txt")).unwrap(), b"one\r\ntwo\r\nthree\r\n");
        // Files with plain \n stay that way.
        let s = create(&d, "Unix", "a\nb").unwrap();
        update(&d, &s.name, None, "a\nb\nc", Some(s.modified_at)).unwrap();
        assert_eq!(fs::read(d.join(&s.name)).unwrap(), b"a\nb\nc");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn case_only_rename_never_replaces_another_file() {
        let d = temp_dir();
        fs::write(d.join("Todo.txt"), "mine").unwrap();
        let other = fs::OpenOptions::new().write(true).create_new(true).open(d.join("todo.txt"));
        let case_sensitive = other.is_ok();
        if let Ok(mut f) = other {
            use std::io::Write;
            f.write_all(b"other").unwrap();
        }
        let name = update(&d, "Todo.txt", Some("todo"), "mine", None).unwrap().name;
        if case_sensitive {
            // "todo.txt" is a different note: keep it and pick a free name.
            assert_eq!(name, "todo 2.txt");
            assert_eq!(fs::read_to_string(d.join("todo.txt")).unwrap(), "other");
        } else {
            assert_eq!(name, "todo.txt");
        }
        assert_eq!(fs::read_to_string(d.join(&name)).unwrap(), "mine");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn retitling_to_a_taken_name_keeps_its_own_suffixed_name() {
        let d = temp_dir();
        create(&d, "X", "first").unwrap();
        let second = create(&d, "X", "second").unwrap();
        assert_eq!(second.name, "X 2.txt");
        // Title "X" is taken by the other note: "X 2" is already the right name, not "X 3".
        let r = update(&d, "X 2.txt", Some("X"), "second", None).unwrap();
        assert_eq!(r.name, "X 2.txt");
        assert!(r.rename_error.is_none());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn list_sees_changes_made_outside() {
        let d = temp_dir();
        create(&d, "A", "old").unwrap();
        assert_eq!(list(&d, "").unwrap()[0].body, "old");
        fs::write(d.join("A.txt"), "new and longer").unwrap();
        assert_eq!(list(&d, "").unwrap()[0].body, "new and longer");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn long_non_english_titles_fit_a_file_name() {
        let d = temp_dir();
        let title = "日本語のタイトル".repeat(12); // 96 characters, 288 bytes
        let s = create(&d, &title, "body").unwrap();
        assert!(s.name.len() <= 255 - " 9999".len());
        assert!(title.starts_with(title_of(&s.name)));
        // Same title again still fits, with its suffix.
        let s2 = create(&d, &title, "body").unwrap();
        assert!(s2.name.ends_with(" 2.txt"));
        let r = update(&d, &s.name, Some(&"é".repeat(150)), "body", None).unwrap();
        assert!(r.name.len() <= 255);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn windows_reserved_names_are_avoided() {
        assert_eq!(clean_title("CON", ""), "CON_");
        assert_eq!(clean_title("nul", ""), "nul_");
        assert_eq!(clean_title("com1", ""), "com1_");
        assert_eq!(clean_title("LPT9.notes", ""), "LPT9.notes_");
        assert_eq!(clean_title("COM0", ""), "COM0");
        assert_eq!(clean_title("Console", ""), "Console");
        assert_eq!(clean_title("Notes...", ""), "Notes");
    }

    fn set_old_mtime(path: &Path) {
        let old = SystemTime::now() - Duration::from_secs(60);
        fs::File::options().write(true).open(path).unwrap().set_modified(old).unwrap();
    }

    // Unix only: it catches the edit through the inode and change time. Windows exposes neither
    // (std gives no change time), and this test sets the modified time back on purpose; in real
    // use NTFS times are precise to 100 ns, and files changed in the last few seconds are always
    // read again.
    #[cfg(unix)]
    #[test]
    fn same_size_edit_in_the_same_tick_is_seen() {
        let d = temp_dir();
        create(&d, "A", "aaaa").unwrap();
        let p = d.join("A.txt");
        set_old_mtime(&p);
        let when = fs::metadata(&p).unwrap().modified().unwrap();
        assert_eq!(list(&d, "").unwrap()[0].body, "aaaa"); // cached now
        fs::write(&p, "bbbb").unwrap();
        fs::File::options().write(true).open(&p).unwrap().set_modified(when).unwrap();
        assert_eq!(list(&d, "").unwrap()[0].body, "bbbb");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cache_keeps_only_the_current_folder() {
        let (d1, d2) = (temp_dir(), temp_dir());
        create(&d1, "A", "a").unwrap();
        create(&d2, "B", "b").unwrap();
        set_old_mtime(&d1.join("A.txt"));
        set_old_mtime(&d2.join("B.txt"));
        list(&d1, "").unwrap();
        list(&d2, "").unwrap();
        let c = cache().lock().unwrap();
        assert!(!c.keys().any(|p| p.parent() == Some(d1.as_path())));
        assert!(c.contains_key(&d2.join("B.txt")));
        drop(c);
        fs::remove_dir_all(d1).unwrap();
        fs::remove_dir_all(d2).unwrap();
    }

    #[test]
    fn missing_drive_is_an_error_but_a_new_folder_is_empty() {
        let d = temp_dir();
        assert!(list(&d.join("not made yet"), "").unwrap().is_empty());
        assert!(list(&d.join("gone drive").join("Notes"), "").is_err());
        fs::remove_dir_all(d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_folder_is_an_error() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp_dir();
        create(&d, "A", "a").unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o000)).unwrap();
        let r = list(&d, "");
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(r.is_err());
        fs::remove_dir_all(d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn saving_keeps_symlinks_and_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp_dir();
        let real = temp_dir().join("real.txt");
        fs::write(&real, "old").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&real, d.join("Link.txt")).unwrap();
        update(&d, "Link.txt", None, "new", None).unwrap();
        assert!(fs::symlink_metadata(d.join("Link.txt")).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "new");
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);
        fs::remove_dir_all(real.parent().unwrap()).unwrap();
        fs::remove_dir_all(d).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn saving_keeps_extended_attributes() {
        use std::process::Command;
        let d = temp_dir();
        let p = d.join(create(&d, "A", "old").unwrap().name);
        assert!(Command::new("xattr").args(["-w", "com.example.tag", "kept"]).arg(&p).status().unwrap().success());
        update(&d, "A.txt", None, "new", None).unwrap();
        let out = Command::new("xattr").args(["-p", "com.example.tag"]).arg(&p).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "kept");
        assert_eq!(fs::read_to_string(&p).unwrap(), "new");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn long_conflicted_copy_keeps_its_suffix() {
        let d = temp_dir();
        let long = "x".repeat(150);
        let n = create(&d, &format!("{long}{CONFLICT_SUFFIX}"), "b").unwrap().name;
        assert!(n.ends_with(&format!("{CONFLICT_SUFFIX}.txt")), "{n}");
        assert!(n.chars().count() <= MAX_TITLE + EXT.len());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn change_during_a_save_is_a_conflict() {
        let d = temp_dir();
        create(&d, "A", "old").unwrap();
        let p = d.join("A.txt");
        set_old_mtime(&p);
        let checked = modified_ms(&fs::metadata(&p).unwrap());
        fs::write(&p, "from sync").unwrap(); // lands after the check, before the rename
        assert_eq!(write_atomic(&p, b"mine", Some(checked)).unwrap_err(), CONFLICT);
        assert_eq!(fs::read_to_string(&p).unwrap(), "from sync");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "temp file left behind");
        fs::remove_dir_all(d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn read_only_notes_are_saved_and_stay_read_only() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp_dir();
        create(&d, "A", "old").unwrap();
        let p = d.join("A.txt");
        fs::set_permissions(&p, fs::Permissions::from_mode(0o444)).unwrap();
        update(&d, "A.txt", None, "new", None).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "new");
        assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o444);
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn names_at_the_length_limit_can_be_saved() {
        let d = temp_dir();
        let name = format!("{}.txt", "n".repeat(251)); // 255 bytes, e.g. made in Finder
        fs::write(d.join(&name), "old").unwrap();
        update(&d, &name, None, "new", None).unwrap();
        assert_eq!(fs::read_to_string(d.join(&name)).unwrap(), "new");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn notes_over_the_size_limit_are_refused() {
        let d = temp_dir();
        let big = "x".repeat(MAX_BYTES as usize + 1);
        assert_eq!(create(&d, "Big", &big).unwrap_err(), TOO_LARGE);
        create(&d, "A", "small").unwrap();
        assert_eq!(update(&d, "A.txt", None, &big, None).unwrap_err(), TOO_LARGE);
        assert_eq!(fs::read_to_string(d.join("A.txt")).unwrap(), "small");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn line_endings_follow_the_first_line_break() {
        let d = temp_dir();
        fs::write(d.join("A.txt"), "one\ntwo\r\nthree").unwrap();
        update(&d, "A.txt", None, "x\ny", None).unwrap();
        assert_eq!(fs::read_to_string(d.join("A.txt")).unwrap(), "x\ny");
        fs::write(d.join("B.txt"), "one\r\ntwo\nthree").unwrap();
        update(&d, "B.txt", None, "x\ny", None).unwrap();
        assert_eq!(fs::read_to_string(d.join("B.txt")).unwrap(), "x\r\ny");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn hard_linked_name_counts_as_taken() {
        let d = temp_dir();
        let a = create(&d, "Groceries", "milk").unwrap().name;
        fs::hard_link(d.join(&a), d.join("Other.txt")).unwrap();
        // Renaming Other to "Groceries" must not "succeed" while leaving Other.txt in place.
        let r = update(&d, "Other.txt", Some("Groceries"), "milk", None).unwrap();
        assert_eq!(r.name, "Groceries 2.txt");
        assert!(!d.join("Other.txt").exists());
        assert!(d.join("Groceries.txt").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn toggle_pin_follows_the_pin_list_on_disk() {
        let d = temp_dir();
        let a = create(&d, "A", "x").unwrap().name;
        assert!(toggle_pinned(&d, &a).unwrap());
        assert!(read(&d, &a).unwrap().pinned);
        assert!(!toggle_pinned(&d, &a).unwrap());
        assert!(!read(&d, &a).unwrap().pinned);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn damaged_pin_list_warns_instead_of_hiding_pins_silently() {
        let d = temp_dir();
        let a = create(&d, "A", "x").unwrap().name;
        assert!(listing(&d, "").unwrap().warning.is_none());
        fs::write(d.join(META), b"{ not json").unwrap();
        let l = listing(&d, "").unwrap();
        assert_eq!(l.notes.len(), 1);
        assert!(l.warning.is_some());
        // And the damaged file isn't overwritten by a pin change.
        assert!(toggle_pinned(&d, &a).is_err());
        assert_eq!(fs::read(d.join(META)).unwrap(), b"{ not json");
        fs::remove_dir_all(d).unwrap();
    }
}
