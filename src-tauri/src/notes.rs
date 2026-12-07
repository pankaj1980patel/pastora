//! Notes: plain `.txt` files in a folder the user can see (default `~/Documents/Pastora Notes`).
//!
//! One note = one file. The file name (without `.txt`) is the title and the id, the content is
//! the body, and the file's modified time is "last edited". Pinned notes are listed, in order,
//! in a hidden `.pastora.json` in the same folder.
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const EXT: &str = ".txt";
const META: &str = ".pastora.json";
/// Larger files are skipped: notes are short text, not documents.
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_TITLE: usize = 100;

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
fn write_atomic(path: &Path, data: &[u8]) -> Res<()> {
    let file = path.file_name().and_then(|n| n.to_str()).ok_or("Invalid path")?;
    let tmp = path.with_file_name(format!(".{file}.tmp"));
    fs::write(&tmp, data).map_err(io)?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io(e)
    })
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

const BAD_META: &str =
    "The pin list (.pastora.json) in the notes folder can't be read, so pins weren't changed. Fix or delete that file.";

fn save_meta(dir: &Path, m: &Meta) -> Res<()> {
    write_atomic(&dir.join(META), &serde_json::to_vec_pretty(m).map_err(io)?)
}

/// Turns a title into a safe file stem: no path or reserved characters, trimmed, capped.
fn clean_title(title: &str, body: &str) -> String {
    let pick = |s: &str| -> String {
        let s: String = s
            .chars()
            .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { ' ' } else { c })
            .collect();
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        let s = s.trim_start_matches('.').trim().to_string();
        s.chars().take(MAX_TITLE).collect::<String>().trim().to_string()
    };
    let t = pick(title);
    if !t.is_empty() {
        return t;
    }
    let first = pick(body.lines().find(|l| !l.trim().is_empty()).unwrap_or(""));
    if first.is_empty() {
        "Untitled".into()
    } else {
        first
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
        if cand.eq_ignore_ascii_case(old_name) {
            // Same file (only the case differs, on a case-insensitive disk): a plain rename.
            fs::rename(&old, &new).map_err(io)?;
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

fn read_note(dir: &Path, name: &str, pinned: bool) -> Option<Note> {
    let path = dir.join(name);
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let body = String::from_utf8_lossy(&fs::read(&path).ok()?).into_owned();
    Some(Note {
        name: name.to_string(),
        title: name[..name.len() - EXT.len()].to_string(),
        body,
        modified_at: modified_ms(&meta),
        pinned,
    })
}

/// Pinned notes first (in pinned order), then the rest, newest first.
pub fn list(dir: &Path, query: &str) -> Res<Vec<Note>> {
    let Ok(entries) = fs::read_dir(dir) else { return Ok(vec![]) };
    let meta = load_meta(dir).unwrap_or_default();
    let q = query.trim().to_lowercase();
    let mut notes: Vec<Note> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| check_name(n).is_ok())
        .filter_map(|n| {
            let pinned = meta.pinned.contains(&n);
            read_note(dir, &n, pinned)
        })
        .filter(|n| q.is_empty() || n.title.to_lowercase().contains(&q) || n.body.to_lowercase().contains(&q))
        .collect();
    let rank = |n: &Note| meta.pinned.iter().position(|p| p == &n.name).unwrap_or(usize::MAX);
    notes.sort_by(|a, b| rank(a).cmp(&rank(b)).then(b.modified_at.cmp(&a.modified_at)).then(a.name.cmp(&b.name)));
    Ok(notes)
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
}

/// The note's file is gone (moved, renamed or deleted outside Pastora, or the folder changed).
pub const GONE: &str = "NOTE_GONE";
/// The file changed since it was loaded (another app, or sync).
pub const CONFLICT: &str = "NOTE_CONFLICT";

fn saved(dir: &Path, name: String) -> Res<Saved> {
    let meta = fs::metadata(dir.join(&name)).map_err(io)?;
    Ok(Saved { name, modified_at: modified_ms(&meta) })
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
/// The text is written first and the rename comes last, so a failure never leaves the file
/// under a name the caller doesn't know.
pub fn update(dir: &Path, name: &str, title: Option<&str>, body: &str, expected_modified: Option<i64>) -> Res<Saved> {
    let path = path_of(dir, name)?;
    let meta = fs::metadata(&path).map_err(|_| GONE.to_string())?;
    if !meta.is_file() {
        return Err(GONE.into());
    }
    if expected_modified.is_some_and(|t| t != modified_ms(&meta)) {
        return Err(CONFLICT.into());
    }
    write_atomic(&path, body.as_bytes())?;

    let stem = title.map(|t| clean_title(t, body));
    let Some(stem) = stem.filter(|s| s != title_of(name)) else { return saved(dir, name.to_string()) };
    let new_name = rename_no_clobber(dir, name, &stem)?;
    if new_name != name {
        // Carry the pin over (and drop a stale pin for the new name). An unreadable pin list
        // is left alone: there is nothing safe to update.
        if let Ok(mut m) = load_meta(dir) {
            let was_pinned = m.pinned.iter().any(|p| p == name);
            let stale = m.pinned.iter().any(|p| *p == new_name);
            if was_pinned || stale {
                m.pinned.retain(|p| *p != new_name);
                for p in m.pinned.iter_mut().filter(|p| *p == name) {
                    *p = new_name.clone();
                }
                if let Err(e) = save_meta(dir, &m) {
                    // Undo, so the note keeps the name the caller knows.
                    let _ = fs::rename(dir.join(&new_name), &path);
                    return Err(e);
                }
            }
        }
    }
    saved(dir, new_name)
}

/// Moves the note to the Trash (not a permanent delete: it is the user's file).
pub fn delete(dir: &Path, name: &str) -> Res<()> {
    let path = path_of(dir, name)?;
    if path.exists() {
        trash::delete(&path).map_err(|e| format!("Couldn't move the note to the Trash: {e}"))?;
    }
    forget_stale_pin(dir, name);
    Ok(())
}

/// Pins or unpins a note. Pins of files that are briefly missing (e.g. mid-sync) are kept.
pub fn set_pinned(dir: &Path, name: &str, pinned: bool) -> Res<()> {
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
        // Renames still work but leave the pin file alone.
        update(&d, &a, Some("B"), "a", None).unwrap();
        assert_eq!(fs::read_to_string(d.join(META)).unwrap(), "{ half-synced");
        assert_eq!(names(&d, ""), vec!["B.txt".to_string()]);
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
}
