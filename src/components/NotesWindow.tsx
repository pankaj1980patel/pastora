import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText, Note, Settings } from "../lib/api";
import { showContextMenu } from "../lib/contextMenu";
import { firstLine, relativeTime, absoluteTime } from "../lib/format";
import { useEvent } from "../lib/hooks";
import { NoteDraft, saveNote } from "../lib/notes";
import { isCmd, keys } from "../lib/shortcut";
import { Icon } from "./Icon";
import { Button, IconButton } from "./ui";

type Status = "saved" | "saving" | "error";

const AUTOSAVE_MS = 700;

/**
 * A row's one-line preview: the text after the first line (or the first line, if that's all).
 * Looks at the start of the note only: rows render on every keystroke in the editor, and a
 * note can be up to 1 MB.
 */
function preview(body: string): string {
  const head = body.slice(0, 400);
  const i = head.indexOf("\n");
  const rest = i < 0 ? "" : head.slice(i + 1).replace(/\s+/g, " ").trim();
  return firstLine(rest || head, 80);
}

const fromNote = (n: Note): NoteDraft => ({
  name: n.name,
  title: n.title,
  savedTitle: n.title,
  body: n.body,
  modifiedAt: n.modifiedAt,
  readOnly: n.readOnly,
});

/**
 * Popup only: edits that couldn't be saved when the Notes tab closed (folder offline, disk
 * full…). The tab can't refuse to close, so they're kept here and come back when it reopens.
 */
let unsavedFromPopup: { draft: NoteDraft; error: string } | null = null;
/** Popup Notes tabs currently open (they answer quits themselves). */
let openPopupViews = 0;
/** The save started when the popup's Notes tab last closed, while it runs. */
let closingSave: Promise<boolean> | null = null;

/** Quitting (or restarting for an update or reset) while edits couldn't be saved: lose them? */
async function askToLoseEdits(error: string, why: "quit" | "restart"): Promise<boolean> {
  const verb = why === "restart" ? "Restart" : "Quit";
  await api.quitAsking(true).catch(() => {});
  try {
    return await ask(`Your changes couldn't be saved (${error}). ${verb} and lose them?`, {
      title: "Changes not saved",
      kind: "warning",
      okLabel: `${verb} Without Saving`,
      cancelLabel: "Keep Editing",
    });
  } finally {
    void api.quitAsking(false).catch(() => {});
  }
}

// The popup's Notes tab is closed but kept edits it couldn't save: the app still waits for them
// on quit, so try once more, and ask before losing them.
void listen<"quit" | "restart">("app-will-quit", async (e) => {
  if (getCurrentWindow().label !== "popup" || openPopupViews > 0) return;
  if (closingSave) await closingSave; // the tab just closed: its save decides what's left
  const kept = unsavedFromPopup;
  if (!kept) return void api.quitContinue();
  try {
    await saveNote(kept.draft);
    if (unsavedFromPopup === kept) unsavedFromPopup = null;
    await api.notesDirty(false); // also lets the quit go ahead
  } catch (err) {
    const discard = await askToLoseEdits(errorText(err), e.payload);
    void (discard ? api.quitContinue() : api.quitCancel());
  }
});

/** What the popup's Notes tab passes in: its search box and its key routing. */
export interface PopupHost {
  query: string;
  onToast: (m: string) => void;
  registerKeys: (h: (e: KeyboardEvent) => boolean) => void;
}

/** The resizable Notes window. */
export function NotesWindow({ settings }: { settings: Settings }) {
  return <NotesView settings={settings} />;
}

/** A value kept in localStorage, per place (window or popup). */
function useStored<T>(key: string, initial: T) {
  const [value, setValue] = useState<T>(() => {
    try {
      const v = localStorage.getItem(key);
      return v === null ? initial : (JSON.parse(v) as T);
    } catch {
      return initial;
    }
  });
  useEffect(() => localStorage.setItem(key, JSON.stringify(value)), [key, value]);
  return [value, setValue] as const;
}

/**
 * Notes: the list on the left and an autosaving editor on the right, split by a draggable divider.
 * The list can be collapsed. Used by the Notes window and (with `popup`) by the popup's Notes tab.
 */
export function NotesView({ settings, popup }: { settings: Settings; popup?: PopupHost }) {
  const inPopup = !!popup;
  const [notes, setNotes] = useState<Note[]>([]);
  const [ownQuery, setOwnQuery] = useState("");
  const query = popup ? popup.query : ownQuery;
  const [restored] = useState(() => {
    const r = inPopup ? unsavedFromPopup : null;
    unsavedFromPopup = null;
    return r;
  });
  const [draft, setDraftState] = useState<NoteDraft | null>(restored?.draft ?? null);
  const [dirty, setDirty] = useState(!!restored);
  const [status, setStatus] = useState<Status>(restored ? "error" : "saved");
  const [error, setError] = useState(restored?.error ?? "");
  const [notice, setNotice] = useState("");
  const [listError, setListError] = useState(""); // the folder couldn't be read (offline drive…)
  const [listWarning, setListWarning] = useState(""); // e.g. the pin list can't be read

  const place = inPopup ? "popup" : "window";
  const defaultWidth = inPopup ? 170 : 256;
  const [sidebar, setSidebar] = useStored(`notes.sidebar.${place}`, defaultWidth);
  const [collapsed, setCollapsed] = useStored(`notes.collapsed.${place}`, false);

  const draftRef = useRef<NoteDraft | null>(restored?.draft ?? null);
  const draftKey = useRef(0); // bumped when another note is opened, so a late save result is ignored
  const dirtyRef = useRef(!!restored);
  const lastError = useRef("");
  const version = useRef(0); // bumped on every edit, so a finished save knows if more typing happened
  const chain = useRef<Promise<boolean>>(Promise.resolve(true)); // saves run one after another
  const timer = useRef<number | undefined>(undefined);
  const search = useRef<HTMLInputElement>(null);
  const titleInput = useRef<HTMLInputElement>(null);
  const bodyInput = useRef<HTMLTextAreaElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const wanted = useRef<string | null>(inPopup ? null : new URLSearchParams(location.search).get("note"));

  const setDraft = (d: NoteDraft | null) => {
    draftRef.current = d;
    setDraftState(d);
  };
  const markDirty = (v: boolean) => {
    dirtyRef.current = v;
    setDirty(v);
  };
  /** Shows another note (or none) in the editor. */
  const show = (d: NoteDraft | null) => {
    draftKey.current++;
    setDraft(d);
    markDirty(false);
    setNotice("");
    setError("");
  };

  // ---------- saving ----------

  /**
   * Saves the current draft now (queued behind any save already running). Resolves to false if
   * the edits couldn't be saved: callers must then not replace them (open another note, close…).
   */
  const flush = useCallback((): Promise<boolean> => {
    window.clearTimeout(timer.current);
    chain.current = chain.current.then(async () => {
      const d = draftRef.current;
      if (!d || !dirtyRef.current || d.readOnly) return true;
      if (!d.name && !d.title.trim() && !d.body.trim()) {
        markDirty(false); // empty new note: nothing to keep
        return true;
      }
      const v = version.current;
      const key = draftKey.current;
      setStatus("saving");
      try {
        const r = await saveNote(d);
        if (key === draftKey.current && draftRef.current) {
          // Keep the file name and modified time for the next save, without losing anything typed meanwhile.
          const cur = draftRef.current;
          // A title typed while this save ran wins (the next save renames to it).
          const title = cur.title !== d.title ? cur.title : (r.title ?? d.title);
          setDraft({ ...cur, name: r.name, modifiedAt: r.modifiedAt, savedTitle: r.savedTitle ?? r.title ?? d.title, title });
          if (v === version.current) markDirty(false);
        }
        if (r.notice) setNotice(r.notice);
        setStatus("saved");
        setError("");
        lastError.current = "";
        return true;
      } catch (e) {
        lastError.current = errorText(e);
        setStatus("error");
        setError(`Not saved: ${lastError.current}. Your text is still here; copy it somewhere safe if this keeps failing.`);
        return false;
      }
    });
    return chain.current;
  }, []);

  /** Opens `n`, after saving the open note. Returns false (and stays put) if that save failed. */
  const openNote = async (n: Note): Promise<boolean> => {
    if (!(await flush())) return false;
    if (draftRef.current?.name === n.name && dirtyRef.current) return true; // still typing in it
    show(fromNote(n));
    return true;
  };

  // ---------- loading ----------

  const req = useRef(0);
  const load = useCallback(async () => {
    const id = ++req.current;
    try {
      const { notes: rows, warning } = await api.listNotes(query);
      if (id !== req.current) return;
      setListError("");
      setListWarning(warning ?? "");
      setNotes(rows);
      if (wanted.current) {
        const n = rows.find((r) => r.name === wanted.current);
        if (!n && query && !inPopup) return setOwnQuery(""); // hidden by the search: clear it (reloads)
        wanted.current = null;
        if (n) return openNote(n);
      }
      const d = draftRef.current;
      if (d?.name && !dirtyRef.current) {
        const n = rows.find((r) => r.name === d.name);
        if (n) {
          // Changed in another app or by sync: show the new text (only while nothing is unsaved).
          if (n.modifiedAt !== d.modifiedAt) show(fromNote(n));
        } else if (query) {
          // Filtered out by the search: open the best match instead.
          if (rows[0]) show(fromNote(rows[0]));
        } else {
          // Its file is gone (deleted or moved outside Pastora, or the notes folder changed).
          show(rows[0] ? fromNote(rows[0]) : null);
        }
        // Unsaved edits are kept: the save puts them in a new file (see saveNote).
      }
      if (!draftRef.current && rows.length > 0) show(fromNote(rows[0]));
    } catch (e) {
      // Keep the list and the open note: the folder may only be offline for now.
      if (id === req.current) setListError(errorText(e));
    }
  }, [query]);

  useEffect(() => {
    load();
  }, [load]);
  useEvent("notes-changed", load);
  useEvent<string>("notes-select", (name) => {
    if (inPopup) return;
    wanted.current = name;
    load();
  });
  // Popup: save when it hides, re-read the folder when it shows (files may have changed elsewhere).
  useEvent("popup-hidden", () => {
    if (inPopup) void flush();
  });
  useEvent("popup-shown", () => {
    if (inPopup && !query) load();
  });

  // Another notes folder: start from its list (unsaved edits are still saved, as a new note there).
  const folder = useRef(settings.notesDir);
  useEffect(() => {
    if (folder.current === settings.notesDir) return;
    folder.current = settings.notesDir;
    if (!dirtyRef.current) show(null);
    setOwnQuery("");
    load();
  }, [settings.notesDir]);

  // Autosave shortly after typing stops. Not while the title is being typed: each save renames
  // the file, so a slow "Groceries" would make Gro.txt, then Groceries.txt. The title is saved
  // when its field loses focus (Enter, a click elsewhere, Escape), or on close, switch or quit.
  useEffect(() => {
    if (!dirty) return;
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      if (document.activeElement !== titleInput.current) void flush();
    }, AUTOSAVE_MS);
    return () => window.clearTimeout(timer.current);
  }, [draft, dirty]);

  // Tell the app about unsaved edits, so quitting waits for them to be saved.
  useEffect(() => {
    void api.notesDirty(dirty).catch(() => {});
  }, [dirty]);
  // Always answer, even with nothing to save (an autosave may have just finished): the quit waits.
  useEvent<"quit" | "restart">("app-will-quit", async (why) => {
    if (await flush()) return void api.quitContinue();
    const discard = await askToLoseEdits(lastError.current, why);
    void (discard ? api.quitContinue() : api.quitCancel());
  });

  // Popup: save when leaving the Notes tab (once, on unmount: not on every search keystroke).
  // If that fails, keep the edits for when the tab opens again, and keep telling the app they're
  // unsaved, so quitting still asks. (A closed Notes window is forgotten by the app itself.)
  useEffect(() => {
    if (!inPopup) return;
    openPopupViews++;
    return () => {
      openPopupViews--;
      const save = flush().then((ok) => {
        if (ok) void api.notesDirty(false).catch(() => {});
        else if (draftRef.current) unsavedFromPopup = { draft: draftRef.current, error: lastError.current };
        if (closingSave === save) closingSave = null;
        return ok;
      });
      closingSave = save;
    };
  }, []);

  // Window: save before closing, and re-read the folder when it comes back to the front.
  useEffect(() => {
    if (inPopup) return;
    const w = getCurrentWindow();
    const unClose = w.onCloseRequested(async (event) => {
      if (await flush()) return;
      const discard = await ask(`Your changes couldn't be saved (${lastError.current}). Close the window and lose them?`, {
        title: "Changes not saved",
        kind: "warning",
        okLabel: "Close Without Saving",
        cancelLabel: "Keep Editing",
      });
      if (!discard) event.preventDefault();
    });
    const onFocus = () => load();
    window.addEventListener("focus", onFocus);
    return () => {
      unClose.then((f) => f());
      window.removeEventListener("focus", onFocus);
    };
  }, [load]);

  const edit = (patch: Partial<NoteDraft>) => {
    if (!draftRef.current || draftRef.current.readOnly) return;
    version.current++;
    setDraft({ ...draftRef.current, ...patch });
    markDirty(true);
  };

  // ---------- actions ----------

  const newNote = async () => {
    if (!(await flush())) return;
    setOwnQuery("");
    show({ name: null, title: "", savedTitle: "", body: "", modifiedAt: null });
    requestAnimationFrame(() => titleInput.current?.focus());
  };

  const fail = (e: unknown) => setError(errorText(e));

  /** `name` may be outdated if a save just renamed the open note. */
  const currentName = (name: string | null) => (name !== null && name === draft?.name ? draftRef.current?.name ?? name : name);

  const togglePin = async (n: { name: string | null }) => {
    const wasOpen = n.name === draftRef.current?.name;
    await flush();
    const name = wasOpen ? draftRef.current?.name : n.name;
    if (!name) return;
    // Judged by the pin list on disk, not the list on screen: a save just now may have renamed
    // the file, and reading one small file is quicker than listing every note.
    api
      .toggleNotePinned(name)
      .then((pinned) => popup?.onToast(pinned ? "Pinned" : "Unpinned"))
      .catch(fail);
  };

  const remove = async (name: string | null) => {
    const ok = await flush();
    // The open note's newest text isn't saved: trashing the file would keep only an older version.
    if (!ok && (!name || currentName(name) === draftRef.current?.name)) return;
    if (!name) {
      // A new note: once saved it has a file, which goes to the Trash like any other, so
      // nothing typed is lost for good. Not saved (and not empty): keep it on screen.
      name = draftRef.current?.name ?? null;
      if (!name) return ok ? show(null) : undefined;
    }
    const target = currentName(name)!;
    const i = notes.findIndex((x) => x.name === target);
    try {
      await api.deleteNote(target);
      popup?.onToast("Moved to Trash");
      if (draftRef.current?.name === target) {
        const next = notes[i + 1] ?? notes[i - 1];
        show(next ? fromNote(next) : null);
      }
    } catch (e) {
      fail(e);
    }
  };

  /** Copies (or, in the popup, pastes into the previous app) the open note, after saving it. */
  const use = async (paste: boolean) => {
    if (!(await flush())) return; // don't copy the file's older text
    const name = draftRef.current?.name;
    if (!name) return;
    api
      .useNote(name, paste)
      .then(() => {
        setError("");
        if (!paste) popup?.onToast("Copied");
      })
      .catch(fail);
  };
  const copy = () => use(false);

  const pasteNote = async (n: Note) => {
    if (await openNote(n)) await use(true);
  };

  // Not if the save failed: the window would show the older text from the file.
  const openInWindow = () =>
    void flush().then((ok) => {
      if (ok) api.openNotesWindow(draftRef.current?.name ?? undefined).catch(fail);
    });

  const step = (delta: number) => {
    if (!notes.length) return;
    const i = notes.findIndex((n) => n.name === draftRef.current?.name);
    const next = notes[Math.max(0, Math.min(notes.length - 1, i + delta))];
    if (next) void openNote(next);
  };

  // Keep the open note's row in view while stepping through the list.
  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-active="true"]`)?.scrollIntoView({ block: "nearest" });
  }, [draft?.name, collapsed]);

  // ---------- keys ----------

  /**
   * Keys shared by both places. Returns true when handled. `typing`: focus is in a text field,
   * so arrows and ⌘⌫ belong to it. `canDelete`: ⌘⌫ may move the open note to the Trash.
   */
  const commonKey = (e: KeyboardEvent, typing: boolean, canDelete = !typing): boolean => {
    const k = e.key.toLowerCase();
    if (isCmd(e) && k === "n") return void newNote(), true;
    if (isCmd(e) && k === "s") return void flush(), true;
    if (isCmd(e) && e.key === "\\") return setCollapsed((c) => !c), true;
    if (isCmd(e) && e.shiftKey && k === "c") return void copy(), true;
    if (isCmd(e) && k === "p" && draftRef.current) return void togglePin(draftRef.current), true;
    if (canDelete && isCmd(e) && (e.key === "Backspace" || e.key === "Delete") && draftRef.current) {
      return void remove(draftRef.current.name), true;
    }
    if (!typing && (e.key === "ArrowDown" || e.key === "ArrowUp")) return step(e.key === "ArrowDown" ? 1 : -1), true;
    return false;
  };

  // Notes window: its own keys.
  useEffect(() => {
    if (inPopup) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229) return;
      const typing = ["INPUT", "TEXTAREA"].includes((document.activeElement as HTMLElement | null)?.tagName ?? "");
      const k = e.key.toLowerCase();
      if (isCmd(e) && k === "f") {
        e.preventDefault();
        setCollapsed(false);
        requestAnimationFrame(() => search.current?.focus());
        return;
      }
      if (isCmd(e) && k === "w") return e.preventDefault(), void getCurrentWindow().close(); // saves first (onCloseRequested)
      if (commonKey(e, typing)) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  // Popup: keys go through the popup (its search box keeps focus while browsing the list).
  useEffect(() => {
    if (!popup) return;
    popup.registerKeys((e) => {
      const el = document.activeElement;
      const editing = el === titleInput.current || el === bodyInput.current;
      const k = e.key.toLowerCase();
      if (e.key === "Escape") {
        if (!editing) return false; // the popup clears its search or hides
        (el as HTMLElement).blur();
        void flush();
        return true;
      }
      if (isCmd(e) && e.key === "Enter") return void use(false), true;
      if (isCmd(e) && k === "o") return openInWindow(), true;
      // The popup's search box keeps focus while browsing. With text in it, ⌘⌫ clears the line
      // (macOS): it must never trash the open note, which usually has nothing to do with it.
      if (commonKey(e, editing, !editing && !popup.query)) return true;
      if (editing) return false;
      if (e.key === "Enter") return void use(true), true;
      if (isCmd(e) && k === "e") return bodyInput.current?.focus(), true;
      if (isCmd(e) && /^[1-9]$/.test(e.key)) {
        const n = notes[Number(e.key) - 1];
        if (n) void pasteNote(n);
        return true;
      }
      return false;
    });
  });

  // ---------- divider ----------

  const minList = inPopup ? 110 : 160;
  const minEditor = inPopup ? 160 : 280;

  const startDrag = (e: React.PointerEvent) => {
    e.preventDefault();
    const root = rootRef.current;
    if (!root) return;
    const box = root.getBoundingClientRect();
    const onMove = (ev: PointerEvent) => setSidebar(Math.round(Math.max(minList, Math.min(box.width - minEditor, ev.clientX - box.left))));
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
    };
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  // ---------- view ----------

  const pinned = notes.filter((n) => n.pinned);
  const rest = notes.filter((n) => !n.pinned);
  const current = notes.find((n) => n.name === draft?.name);
  const when = (ms: number) => (settings.relativeTime ? relativeTime(ms) : absoluteTime(ms));
  const listToggle = (
    <IconButton
      icon="sidebar"
      active={!collapsed}
      title={keys(collapsed ? "Show list (⌘\\)" : "Hide list (⌘\\)")}
      onClick={() => setCollapsed((c) => !c)}
    />
  );

  const row = (n: Note) => {
    const active = n.name === draft?.name;
    return (
      <div
        key={n.name}
        data-active={active}
        onClick={() => openNote(n)}
        onDoubleClick={() => inPopup && void pasteNote(n)}
        onContextMenu={(e) => {
          e.preventDefault();
          showContextMenu([
            ...(inPopup ? [{ text: "Paste", action: () => pasteNote(n) }] : []),
            { text: "Copy Text", action: async () => {
                if (await openNote(n)) await copy();
              } },
            { text: n.pinned ? "Unpin" : "Pin to Top", action: () => togglePin(n) },
            ...(inPopup ? [{ text: "Open in Notes Window", action: () => api.openNotesWindow(n.name).catch(fail) }] : []),
            { text: "Show Notes Folder", action: () => api.openNotesFolder().catch(fail) },
            "-" as const,
            { text: "Move to Trash", action: () => remove(n.name) },
          ]);
        }}
        className={`group mb-0.5 cursor-default select-none rounded-md px-2.5 py-1.5 ${
          active ? "bg-indigo-500 text-white" : "hover:bg-black/5 dark:hover:bg-white/10"
        }`}
      >
        <div className="flex items-center gap-1.5">
          <div className="min-w-0 flex-1 truncate font-medium">{n.title}</div>
          <button
            type="button"
            title={n.pinned ? "Unpin" : "Pin to top"}
            onClick={(e) => {
              e.stopPropagation();
              togglePin(n);
            }}
            className={`shrink-0 rounded p-0.5 ${n.pinned ? "" : "hidden group-hover:block"} ${
              active ? "text-white/90 hover:bg-white/20" : n.pinned ? "text-indigo-500 hover:bg-black/10" : "text-neutral-400 hover:bg-black/10 dark:hover:bg-white/10"
            }`}
          >
            <Icon name="pin" size={12} />
          </button>
        </div>
        <div className={`flex gap-2 text-[11px] ${active ? "text-white/75" : "text-neutral-500"}`}>
          <span className="shrink-0">{when(n.modifiedAt)}</span>
          <span className="min-w-0 truncate">{preview(n.body)}</span>
        </div>
      </div>
    );
  };

  const group = (label: string, list: Note[]) =>
    list.length > 0 && (
      <div className="mb-2">
        <div className="mb-1 px-2.5 text-[11px] font-semibold uppercase tracking-wide text-neutral-500">{label}</div>
        {list.map(row)}
      </div>
    );

  return (
    <div ref={rootRef} className={`flex text-[13px] text-neutral-900 dark:text-neutral-100 ${inPopup ? "min-h-0 flex-1" : "h-screen"}`}>
      {!collapsed && (
        <>
          <aside style={{ width: sidebar }} className="flex min-w-0 shrink-0 flex-col bg-black/[0.02] dark:bg-white/[0.03]">
            <div className={`flex items-center gap-1 ${inPopup ? "px-1.5 pb-1 pt-1.5" : "p-2.5"}`}>
              {inPopup ? (
                <div className="min-w-0 flex-1 truncate px-1 text-[11px] font-semibold uppercase tracking-wide text-neutral-500">
                  {notes.length} {notes.length === 1 ? "note" : "notes"}
                </div>
              ) : (
                <div className="flex min-w-0 flex-1 items-center gap-2 rounded-md bg-black/5 px-2 py-1 dark:bg-white/10">
                  <Icon name="search" size={13} className="text-neutral-400" />
                  <input
                    ref={search}
                    value={ownQuery}
                    onChange={(e) => setOwnQuery(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Escape") setOwnQuery("");
                      if (e.key === "Enter" && notes[0]) {
                        openNote(notes[0]);
                        bodyInput.current?.focus();
                      }
                    }}
                    placeholder="Search notes"
                    spellCheck={false}
                    className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-neutral-400"
                  />
                </div>
              )}
              <IconButton icon="plus" title={keys("New note (⌘N)")} onClick={newNote} />
              {listToggle}
            </div>
            {listError && (
              <div className="mx-2 mb-1 rounded bg-red-500/10 px-2 py-1 text-[11px] text-red-600 dark:text-red-400">{listError}</div>
            )}
            {!listError && listWarning && (
              <div className="mx-2 mb-1 rounded bg-amber-400/15 px-2 py-1 text-[11px] text-amber-800 dark:text-amber-300">{listWarning}</div>
            )}
            <div ref={listRef} className="flex-1 overflow-y-auto overflow-x-hidden px-1.5 pb-2">
              {notes.length === 0 && listError ? null : notes.length === 0 ? (
                <div className="px-3 py-6 text-center text-neutral-500">{query ? "No matching notes" : "No notes yet"}</div>
              ) : (
                <>
                  {group("Pinned", pinned)}
                  {group(pinned.length ? "Notes" : "All notes", rest)}
                </>
              )}
            </div>
            <button
              onClick={() => (inPopup ? openInWindow() : api.openNotesFolder().catch(fail))}
              className="flex items-center gap-2 border-t border-black/5 px-3 py-2 text-left text-[12px] text-neutral-500 hover:bg-black/5 dark:border-white/10 dark:hover:bg-white/5"
            >
              {inPopup ? (
                <>
                  <Icon name="note" size={13} /> <span className="truncate">Open window</span>
                  <span className="ml-auto shrink-0 text-[11px]">{keys("⌘O")}</span>
                </>
              ) : (
                <>
                  <Icon name="file" size={13} /> Show notes folder
                </>
              )}
            </button>
          </aside>

          {/* Drag to resize the list; double-click for the default width. */}
          <div
            onPointerDown={startDrag}
            onDoubleClick={() => setSidebar(defaultWidth)}
            title="Drag to resize · double-click to reset"
            className="group relative w-px shrink-0 cursor-col-resize bg-black/10 dark:bg-white/10"
          >
            <div className="absolute inset-y-0 -left-1.5 -right-1.5 z-10 group-hover:bg-indigo-500/25 group-active:bg-indigo-500/40" />
          </div>
        </>
      )}

      <main className="flex min-w-0 flex-1 flex-col">
        {draft ? (
          <>
            <div className={`flex items-center gap-1.5 border-b border-black/5 dark:border-white/10 ${inPopup ? "px-2.5 py-1.5" : "px-4 py-2"}`}>
              {collapsed && listToggle}
              <input
                ref={titleInput}
                value={draft.title}
                readOnly={draft.readOnly}
                onChange={(e) => edit({ title: e.target.value })}
                onBlur={() => void flush()}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    bodyInput.current?.focus();
                  }
                }}
                placeholder={inPopup ? "Title" : "Title (defaults to the first line)"}
                spellCheck={false}
                className={`min-w-0 flex-1 bg-transparent font-semibold outline-none placeholder:font-normal placeholder:text-neutral-400 ${
                  inPopup ? "text-[15px]" : "text-[17px]"
                }`}
              />
              <span className={`shrink-0 text-[11px] ${status === "error" ? "text-red-500" : "text-neutral-400"}`}>
                {status === "saving" ? "Saving…" : status === "error" ? "Not saved" : dirty ? "Edited" : draft.name ? "Saved" : ""}
              </span>
              <IconButton
                icon="pin"
                active={current?.pinned}
                title={keys(current?.pinned ? "Unpin (⌘P)" : "Pin to top (⌘P)")}
                onClick={() => togglePin(draft)}
              />
              <IconButton icon="copy" title={keys(inPopup ? "Copy text (⌘↩)" : "Copy text (⌘⇧C)")} onClick={copy} />
              {inPopup && collapsed && <IconButton icon="plus" title={keys("New note (⌘N)")} onClick={newNote} />}
              <IconButton icon="trash" title={keys("Move to Trash (⌘⌫)")} onClick={() => remove(draft.name)} />
            </div>
            {error && (
              <div className="flex items-center gap-2 bg-red-500/10 px-4 py-1.5 text-red-600 dark:text-red-400">
                <Icon name="x" size={13} /> <span className="min-w-0 flex-1">{error}</span>
                <IconButton icon="x" title="Dismiss" onClick={() => setError("")} />
              </div>
            )}
            {draft.readOnly && (
              <div className="flex items-center gap-2 bg-amber-400/15 px-4 py-1.5 text-amber-800 dark:text-amber-300">
                <Icon name="lock" size={13} />
                <span className="min-w-0 flex-1">Read-only: this file isn't UTF-8 text, so saving it here would damage it. Open it in the app that made it.</span>
              </div>
            )}
            {notice && (
              <div className="flex items-center gap-2 bg-amber-400/15 px-4 py-1.5 text-amber-800 dark:text-amber-300">
                <span className="min-w-0 flex-1">{notice}</span>
                <IconButton icon="x" title="Dismiss" onClick={() => setNotice("")} />
              </div>
            )}
            <textarea
              ref={bodyInput}
              value={draft.body}
              readOnly={draft.readOnly}
              onChange={(e) => edit({ body: e.target.value })}
              onKeyDown={(e) => {
                // Tab types a tab (with undo), instead of leaving the text.
                if (e.key === "Tab" && !e.shiftKey && !e.metaKey && !e.ctrlKey && !e.altKey && !draft.readOnly) {
                  e.preventDefault();
                  document.execCommand("insertText", false, "\t");
                }
              }}
              onBlur={() => void flush()}
              placeholder="Start writing…"
              spellCheck={false}
              className={`min-h-0 flex-1 resize-none bg-transparent font-mono leading-relaxed outline-none placeholder:text-neutral-400 ${
                inPopup ? "px-3 py-2 text-[12.5px]" : "px-4 py-3 text-[13.5px]"
              }`}
            />
            {!inPopup && (
              <div className="flex items-center gap-3 border-t border-black/5 px-4 py-1 text-[11px] text-neutral-500 dark:border-white/10">
                <span className="min-w-0 truncate">{draft.name ?? "Not saved yet"}</span>
                <span className="ml-auto shrink-0">
                  {draft.body.length} characters · {draft.body.trim() ? draft.body.trim().split(/\s+/).length : 0} words
                </span>
              </div>
            )}
          </>
        ) : (
          <div className="relative flex flex-1 flex-col items-center justify-center gap-3 p-3 text-center text-neutral-500">
            {collapsed && <div className="absolute left-2 top-2">{listToggle}</div>}
            <Icon name="note" size={inPopup ? 24 : 32} />
            <div>Plain-text notes, saved as files you own.</div>
            <Button variant="primary" onClick={newNote}>
              <Icon name="plus" size={14} /> New note <span className="opacity-70">{keys("⌘N")}</span>
            </Button>
          </div>
        )}
      </main>
    </div>
  );
}
