import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText, Note, Settings } from "../lib/api";
import { showContextMenu } from "../lib/contextMenu";
import { firstLine, relativeTime, absoluteTime } from "../lib/format";
import { useEvent } from "../lib/hooks";
import { isMod, keys } from "../lib/shortcut";
import { Icon } from "./Icon";
import { Button, IconButton } from "./ui";

/** The note being edited. `name` is null until a new note is first saved. */
interface Draft {
  name: string | null;
  title: string;
  body: string;
}

type Status = "saved" | "saving" | "error";

const AUTOSAVE_MS = 700;

/** The resizable Notes window: list on the left, an autosaving editor on the right. */
export function NotesWindow({ settings }: { settings: Settings }) {
  const [notes, setNotes] = useState<Note[]>([]);
  const [query, setQuery] = useState("");
  const [draft, setDraftState] = useState<Draft | null>(null);
  const [dirty, setDirty] = useState(false);
  const [status, setStatus] = useState<Status>("saved");
  const [error, setError] = useState("");

  const draftRef = useRef<Draft | null>(null);
  const dirtyRef = useRef(false);
  const version = useRef(0); // bumped on every edit, so a finished save knows if more typing happened
  const chain = useRef<Promise<void>>(Promise.resolve()); // saves run one after another
  const timer = useRef<number | undefined>(undefined);
  const search = useRef<HTMLInputElement>(null);
  const titleInput = useRef<HTMLInputElement>(null);
  const bodyInput = useRef<HTMLTextAreaElement>(null);
  const wanted = useRef<string | null>(new URLSearchParams(location.search).get("note"));

  const setDraft = (d: Draft | null) => {
    draftRef.current = d;
    setDraftState(d);
  };
  const markDirty = (v: boolean) => {
    dirtyRef.current = v;
    setDirty(v);
  };

  // ---------- loading ----------

  const req = useRef(0);
  const load = useCallback(async () => {
    const id = ++req.current;
    try {
      const rows = await api.listNotes(query);
      if (id !== req.current) return;
      setNotes(rows);
      const d = draftRef.current;
      if (wanted.current) {
        const n = rows.find((r) => r.name === wanted.current);
        wanted.current = null;
        if (n) return openNote(n, false);
      }
      if (d?.name && !dirtyRef.current) {
        // Pick up edits made outside Pastora, unless the user is typing.
        const n = rows.find((r) => r.name === d.name);
        if (n && (n.body !== d.body || n.title !== d.title)) setDraft({ name: n.name, title: n.title, body: n.body });
      }
      if (!d && rows.length > 0 && !query) setDraft({ name: rows[0].name, title: rows[0].title, body: rows[0].body });
    } catch (e) {
      if (id === req.current) setError(errorText(e));
    }
  }, [query]);

  useEffect(() => {
    load();
  }, [load]);
  useEvent("notes-changed", load);
  useEvent<string>("notes-select", (name) => {
    wanted.current = name;
    load();
  });

  // ---------- saving ----------

  /** Saves the current draft now (queued behind any save already running). */
  const flush = useCallback(() => {
    window.clearTimeout(timer.current);
    chain.current = chain.current.then(async () => {
      const d = draftRef.current;
      if (!d || !dirtyRef.current) return;
      const v = version.current;
      setStatus("saving");
      try {
        let name: string | null = d.name;
        if (name) name = await api.updateNote(name, d.title, d.body);
        else if (d.title.trim() || d.body.trim()) name = await api.addNote(d.title, d.body);
        // Keep the (possibly renamed) file name, without losing anything typed meanwhile.
        if (draftRef.current === d || draftRef.current?.name === d.name) {
          const cur = draftRef.current!;
          draftRef.current = { ...cur, name };
          setDraftState(draftRef.current);
        }
        if (v === version.current) markDirty(false);
        setStatus("saved");
        setError("");
      } catch (e) {
        setStatus("error");
        setError(errorText(e));
      }
    });
    return chain.current;
  }, []);

  useEffect(() => {
    if (!dirty) return;
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(flush, AUTOSAVE_MS);
    return () => window.clearTimeout(timer.current);
  }, [draft, dirty]);

  // Save before the window closes, and re-read the folder when it comes back to the front.
  useEffect(() => {
    const w = getCurrentWindow();
    const unClose = w.onCloseRequested(async () => {
      await flush();
    });
    const onFocus = () => load();
    window.addEventListener("focus", onFocus);
    return () => {
      unClose.then((f) => f());
      window.removeEventListener("focus", onFocus);
    };
  }, [load]);

  const edit = (patch: Partial<Draft>) => {
    if (!draftRef.current) return;
    version.current++;
    setDraft({ ...draftRef.current, ...patch });
    markDirty(true);
  };

  // ---------- actions ----------

  const openNote = async (n: Note, save = true) => {
    if (save) await flush();
    if (draftRef.current?.name === n.name && dirtyRef.current) return;
    setDraft({ name: n.name, title: n.title, body: n.body });
    markDirty(false);
  };

  const newNote = async () => {
    await flush();
    setQuery("");
    setDraft({ name: null, title: "", body: "" });
    markDirty(false);
    requestAnimationFrame(() => titleInput.current?.focus());
  };

  const fail = (e: unknown) => setError(errorText(e));

  const togglePin = async (n: { name: string | null; pinned?: boolean }) => {
    await flush();
    const name = n.name === draft?.name ? draftRef.current?.name : n.name;
    if (!name) return;
    const pinned = notes.find((x) => x.name === name)?.pinned ?? false;
    api.setNotePinned(name, !pinned).catch(fail);
  };

  const remove = async (name: string | null) => {
    if (!name) {
      setDraft(null);
      markDirty(false);
      return;
    }
    await flush();
    const target = name === draft?.name ? draftRef.current?.name ?? name : name;
    const i = notes.findIndex((x) => x.name === target);
    try {
      await api.deleteNote(target);
      if (draftRef.current?.name === target) {
        const next = notes[i + 1] ?? notes[i - 1];
        setDraft(next ? { name: next.name, title: next.title, body: next.body } : null);
        markDirty(false);
      }
    } catch (e) {
      fail(e);
    }
  };

  const copy = async () => {
    await flush();
    const name = draftRef.current?.name;
    if (!name) return;
    api
      .useNote(name, false)
      .then(() => setError(""))
      .catch(fail);
  };

  // ---------- keys ----------

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229) return;
      const typing = ["INPUT", "TEXTAREA"].includes((document.activeElement as HTMLElement | null)?.tagName ?? "");
      const k = e.key.toLowerCase();
      if (isMod(e) && k === "n") return e.preventDefault(), void newNote();
      if (isMod(e) && k === "f") return e.preventDefault(), search.current?.focus();
      if (isMod(e) && k === "s") return e.preventDefault(), void flush();
      if (isMod(e) && e.shiftKey && k === "c") return e.preventDefault(), void copy();
      if (isMod(e) && k === "p" && draftRef.current) return e.preventDefault(), void togglePin(draftRef.current);
      if (isMod(e) && k === "w") return e.preventDefault(), void flush().then(() => getCurrentWindow().close());
      if (!typing && isMod(e) && (e.key === "Backspace" || e.key === "Delete") && draftRef.current) {
        e.preventDefault();
        void remove(draftRef.current.name);
        return;
      }
      if (!typing && (e.key === "ArrowDown" || e.key === "ArrowUp") && notes.length) {
        e.preventDefault();
        const i = notes.findIndex((n) => n.name === draftRef.current?.name);
        const next = notes[Math.max(0, Math.min(notes.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))];
        if (next) void openNote(next);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  // ---------- view ----------

  const pinned = notes.filter((n) => n.pinned);
  const rest = notes.filter((n) => !n.pinned);
  const current = notes.find((n) => n.name === draft?.name);
  const when = (ms: number) => (settings.relativeTime ? relativeTime(ms) : absoluteTime(ms));

  const row = (n: Note) => {
    const active = n.name === draft?.name;
    return (
      <div
        key={n.name}
        onClick={() => openNote(n)}
        onContextMenu={(e) => {
          e.preventDefault();
          showContextMenu([
            { text: n.pinned ? "Unpin" : "Pin to Top", action: () => togglePin(n) },
            { text: "Copy Text", action: () => openNote(n).then(copy) },
            { text: "Show Notes Folder", action: () => api.openNotesFolder().catch(fail) },
            "-",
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
          <span className="min-w-0 truncate">{firstLine(n.body.split("\n").slice(1).join(" ") || n.body, 80)}</span>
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
    <div className="flex h-screen text-[13px] text-neutral-900 dark:text-neutral-100">
      <aside className="flex w-64 shrink-0 flex-col border-r border-black/5 bg-black/[0.02] dark:border-white/10 dark:bg-white/[0.03]">
        <div className="flex items-center gap-1.5 p-2.5">
          <div className="flex min-w-0 flex-1 items-center gap-2 rounded-md bg-black/5 px-2 py-1 dark:bg-white/10">
            <Icon name="search" size={13} className="text-neutral-400" />
            <input
              ref={search}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") setQuery("");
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
          <IconButton icon="plus" title={keys("New note (⌘N)")} onClick={newNote} />
        </div>
        <div className="flex-1 overflow-y-auto px-1.5 pb-2">
          {notes.length === 0 ? (
            <div className="px-3 py-6 text-center text-neutral-500">{query ? "No matching notes" : "No notes yet"}</div>
          ) : (
            <>
              {group("Pinned", pinned)}
              {group(pinned.length ? "Notes" : "All notes", rest)}
            </>
          )}
        </div>
        <button
          onClick={() => api.openNotesFolder().catch(fail)}
          className="flex items-center gap-2 border-t border-black/5 px-3 py-2 text-left text-[12px] text-neutral-500 hover:bg-black/5 dark:border-white/10 dark:hover:bg-white/5"
        >
          <Icon name="file" size={13} /> Show notes folder
        </button>
      </aside>

      <main className="flex min-w-0 flex-1 flex-col">
        {draft ? (
          <>
            <div className="flex items-center gap-2 border-b border-black/5 px-4 py-2 dark:border-white/10">
              <input
                ref={titleInput}
                value={draft.title}
                onChange={(e) => edit({ title: e.target.value })}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    bodyInput.current?.focus();
                  }
                }}
                placeholder="Title (defaults to the first line)"
                spellCheck={false}
                className="min-w-0 flex-1 bg-transparent text-[17px] font-semibold outline-none placeholder:font-normal placeholder:text-neutral-400"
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
              <IconButton icon="copy" title={keys("Copy text (⌘⇧C)")} onClick={copy} />
              <IconButton icon="trash" title="Move to Trash" onClick={() => remove(draft.name)} />
            </div>
            {error && (
              <div className="flex items-center gap-2 bg-red-500/10 px-4 py-1.5 text-red-600 dark:text-red-400">
                <Icon name="x" size={13} /> {error}
              </div>
            )}
            <textarea
              ref={bodyInput}
              value={draft.body}
              onChange={(e) => edit({ body: e.target.value })}
              onBlur={() => void flush()}
              placeholder="Start writing…"
              className="min-h-0 flex-1 resize-none bg-transparent px-4 py-3 font-mono text-[13.5px] leading-relaxed outline-none placeholder:text-neutral-400"
            />
            <div className="flex items-center gap-3 border-t border-black/5 px-4 py-1 text-[11px] text-neutral-500 dark:border-white/10">
              <span className="min-w-0 truncate">{draft.name ?? "Not saved yet"}</span>
              <span className="ml-auto shrink-0">
                {draft.body.length} characters · {draft.body.trim() ? draft.body.trim().split(/\s+/).length : 0} words
              </span>
            </div>
          </>
        ) : (
          <div className="flex flex-1 flex-col items-center justify-center gap-3 text-neutral-500">
            <Icon name="note" size={32} />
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
