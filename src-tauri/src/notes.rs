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

fn load_meta(dir: &Path) -> Meta {
    fs::read(dir.join(META)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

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

/// A file name for `stem` that isn't taken (`keep` may be reused: it's the note being renamed).
fn free_name(dir: &Path, stem: &str, keep: Option<&str>) -> String {
    let taken = |n: &str| keep.map_or(true, |k| !k.eq_ignore_ascii_case(n)) && dir.join(n).exists();
    let first = format!("{stem}{EXT}");
    if !taken(&first) {
        return first;
    }
    (2..)
        .map(|i| format!("{stem} {i}{EXT}"))
        .find(|n| !taken(n))
        .expect("some name is free")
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
    let meta = load_meta(dir);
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
    let pinned = load_meta(dir).pinned.iter().any(|p| p == name);
    read_note(dir, name, pinned).ok_or_else(|| "Note is too large or unreadable".into())
}

pub fn create(dir: &Path, title: &str, body: &str) -> Res<String> {
    ensure_dir(dir)?;
    let name = free_name(dir, &clean_title(title, body), None);
    write_atomic(&dir.join(&name), body.as_bytes())?;
    Ok(name)
}

/// Saves the body, and renames the file if the title changed. Returns the (new) file name.
pub fn update(dir: &Path, name: &str, title: &str, body: &str) -> Res<String> {
    let old = path_of(dir, name)?;
    if !old.is_file() {
        return Err("Note not found (it may have been moved or deleted)".into());
    }
    let stem = clean_title(title, body);
    let current = &name[..name.len() - EXT.len()];
    let new_name = if stem == current { name.to_string() } else { free_name(dir, &stem, Some(name)) };
    if new_name != name {
        fs::rename(&old, dir.join(&new_name)).map_err(io)?;
        let mut m = load_meta(dir);
        if let Some(p) = m.pinned.iter_mut().find(|p| *p == name) {
            *p = new_name.clone();
            save_meta(dir, &m)?;
        }
    }
    write_atomic(&dir.join(&new_name), body.as_bytes())?;
    Ok(new_name)
}

/// Moves the note to the Trash (not a permanent delete: it is the user's file).
pub fn delete(dir: &Path, name: &str) -> Res<()> {
    let path = path_of(dir, name)?;
    if path.exists() {
        trash::delete(&path).map_err(|e| format!("Couldn't move the note to the Trash: {e}"))?;
    }
    set_pinned(dir, name, false)
}

pub fn set_pinned(dir: &Path, name: &str, pinned: bool) -> Res<()> {
    check_name(name)?;
    let mut m = load_meta(dir);
    // Drop pins whose files are gone.
    m.pinned.retain(|p| dir.join(p).is_file() && p != name);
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

    #[test]
    fn create_list_search_and_pin_order() {
        let d = temp_dir();
        let a = create(&d, "Alpha", "first body").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let b = create(&d, "", "Beta line\nmore").unwrap();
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
        let a = create(&d, "Note", "x").unwrap();
        let b = create(&d, "Note", "y").unwrap();
        assert_eq!(b, "Note 2.txt");
        set_pinned(&d, &a, true).unwrap();
        let renamed = update(&d, &a, "Renamed: here", "x2").unwrap();
        assert_eq!(renamed, "Renamed here.txt");
        let n = read(&d, &renamed).unwrap();
        assert!(n.pinned);
        assert_eq!(n.body, "x2");
        assert!(!d.join(&a).exists());
        // Same title keeps the name; renaming onto a taken name gets a suffix.
        assert_eq!(update(&d, &renamed, "Renamed here", "x3").unwrap(), renamed);
        assert_eq!(update(&d, &b, "Renamed here", "y").unwrap(), "Renamed here 2.txt");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn rejects_unsafe_names_and_drops_missing_pins() {
        let d = temp_dir();
        assert!(read(&d, "../x.txt").is_err());
        assert!(update(&d, "a/b.txt", "t", "b").is_err());
        assert!(set_pinned(&d, ".pastora.json", true).is_err());
        assert!(read(&d, "notes.md").is_err());
        assert!(check_name("Wait... what.txt").is_ok());
        assert_eq!(clean_title("  ..hidden  ", ""), "hidden");
        assert_eq!(clean_title("", "\n\n"), "Untitled");
        let a = create(&d, "Keep", "k").unwrap();
        set_pinned(&d, &a, true).unwrap();
        fs::write(d.join(META), r#"{"pinned":["Gone.txt","Keep.txt"]}"#).unwrap();
        assert_eq!(names(&d, ""), vec![a.clone()]);
        let b = create(&d, "Other", "o").unwrap();
        set_pinned(&d, &b, true).unwrap();
        assert_eq!(load_meta(&d).pinned, vec![a, b]);
        fs::remove_dir_all(d).unwrap();
    }
}
