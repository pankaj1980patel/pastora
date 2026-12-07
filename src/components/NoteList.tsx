import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText, Note, Settings } from "../lib/api";
import { showContextMenu } from "../lib/contextMenu";
import { useEvent } from "../lib/hooks";
import { isMod, keys } from "../lib/shortcut";
import { saveNote } from "../lib/notes";
import { useListNav } from "../lib/useListNav";
import { ClipRow, Empty, Preview, RowData } from "./ClipRow";
import { Icon } from "./Icon";
import { Button, IconButton, inputClass } from "./ui";

interface Props {
  query: string;
  settings: Settings;
  active: boolean;
  onToast: (m: string) => void;
  registerKeys: (h: (e: KeyboardEvent) => boolean) => void;
  setModal: (open: boolean) => void;
}

export const noteRow = (n: Note): RowData => ({
  kind: "text",
  content: n.body,
  label: n.title,
  imagePath: null,
  width: null,
  height: null,
  time: n.modifiedAt,
});

/** Notes tab of the popup: plain `.txt` files, pinned ones first. */
export function NoteList({ query, settings, active, onToast, registerKeys, setModal }: Props) {
  const [notes, setNotes] = useState<Note[]>([]);
  const [editing, setEditing] = useState<Note | "new" | null>(null);
  const { selected, setSelected, move, listRef, reset } = useListNav(notes.length, query);

  const req = useRef(0); // only the newest request may update the list
  const load = useCallback(async () => {
    const id = ++req.current;
    try {
      const rows = await api.listNotes(query);
      if (id === req.current) setNotes(rows);
    } catch (e) {
      if (id === req.current) onToast(errorText(e));
    }
  }, [query]);
  useEffect(() => {
    load();
  }, [load]);
  useEvent("notes-changed", load);
  useEvent("popup-shown", () => {
    reset();
    // Files may have been edited outside Pastora. A non-empty query reloads through `load` changing.
    if (!query) load();
  });
  useEffect(() => setModal(editing !== null), [editing]);

  const fail = (e: unknown) => onToast(errorText(e));
  const use = (n: Note, paste: boolean) => api.useNote(n.name, paste).catch(fail);
  const togglePin = (n: Note) =>
    api
      .setNotePinned(n.name, !n.pinned)
      .then(() => onToast(n.pinned ? "Unpinned" : "Pinned"))
      .catch(fail);
  const openWindow = (n?: Note) => api.openNotesWindow(n?.name).catch(fail);
  const remove = (n: Note) =>
    api
      .deleteNote(n.name)
      .then(() => onToast("Moved to Trash"))
      .catch(fail);

  useEffect(() => {
    if (!active || editing) return;
    registerKeys((e) => {
      const cur = notes[selected];
      if (e.key === "ArrowDown") return move(1), true;
      if (e.key === "ArrowUp") return move(-1), true;
      if (isMod(e) && e.key.toLowerCase() === "n") return setEditing("new"), true;
      if (isMod(e) && e.key.toLowerCase() === "o") return openWindow(cur), true;
      if (isMod(e) && /^[1-9]$/.test(e.key)) {
        const n = notes[Number(e.key) - 1];
        if (n) use(n, true);
        return true;
      }
      if (!cur) return false;
      if (e.key === "Enter") return use(cur, !isMod(e)), true;
      if (isMod(e) && e.key.toLowerCase() === "e") return setEditing(cur), true;
      if (isMod(e) && e.key.toLowerCase() === "p") return togglePin(cur), true;
      if (isMod(e) && (e.key === "Backspace" || e.key === "Delete")) return remove(cur), true;
      return false;
    });
  });

  return (
    <>
      {notes.length === 0 ? (
        query ? (
          <Empty icon="search" title="No matching notes" />
        ) : (
          <Empty
            icon="note"
            title="No notes yet"
            hint={
              <>
                <button className="text-indigo-500 hover:underline" onClick={() => setEditing("new")}>
                  Write a note
                </button>{" "}
                ({keys("⌘N")}) or{" "}
                <button className="text-indigo-500 hover:underline" onClick={() => openWindow()}>
                  open the Notes window
                </button>
                . Notes are plain text files you can paste anywhere.
              </>
            }
          />
        )
      ) : (
        <div ref={listRef} className="flex-1 overflow-y-auto overflow-x-hidden px-1.5 py-1">
          {notes.map((n, i) => (
            <ClipRow
              key={n.name}
              d={noteRow(n)}
              index={i}
              selected={i === selected}
              showSource={false}
              relative={settings.relativeTime}
              onClick={() => use(n, true)}
              onSelect={() => setSelected(i)}
              leading={
                n.pinned ? (
                  <Icon name="pin" size={12} className={i === selected ? "shrink-0 text-white/80" : "shrink-0 text-indigo-500"} />
                ) : undefined
              }
              actions={
                <>
                  <IconButton icon="pin" active={n.pinned} title={keys(n.pinned ? "Unpin (⌘P)" : "Pin to top (⌘P)")} onClick={() => togglePin(n)} />
                  <IconButton icon="edit" title={keys("Edit (⌘E)")} onClick={() => setEditing(n)} />
                  <IconButton icon="trash" title={keys("Move to Trash (⌘⌫)")} onClick={() => remove(n)} />
                </>
              }
              onContextMenu={() =>
                showContextMenu([
                  { text: "Paste", accelerator: "Enter", action: () => use(n, true) },
                  { text: "Copy", accelerator: "CmdOrCtrl+Enter", action: () => use(n, false) },
                  "-",
                  { text: n.pinned ? "Unpin" : "Pin to Top", accelerator: "CmdOrCtrl+P", action: () => togglePin(n) },
                  { text: "Edit…", accelerator: "CmdOrCtrl+E", action: () => setEditing(n) },
                  { text: "Open in Notes Window", accelerator: "CmdOrCtrl+O", action: () => openWindow(n) },
                  { text: "Show Notes Folder", action: () => api.openNotesFolder().catch(fail) },
                  "-",
                  { text: "New Note…", accelerator: "CmdOrCtrl+N", action: () => setEditing("new") },
                  { text: "Move to Trash", accelerator: "CmdOrCtrl+Backspace", action: () => remove(n) },
                ])
              }
            />
          ))}
          <div className="mt-1 flex gap-1">
            <button
              onClick={() => setEditing("new")}
              className="flex flex-1 items-center gap-2 rounded-lg px-2 py-1.5 text-[0.9rem] text-neutral-500 hover:bg-black/5 dark:hover:bg-white/5"
            >
              <Icon name="plus" size={14} /> New note <span className="ml-auto text-[0.75rem]">{keys("⌘N")}</span>
            </button>
            <button
              onClick={() => openWindow(notes[selected])}
              className="flex items-center gap-2 rounded-lg px-2 py-1.5 text-[0.9rem] text-neutral-500 hover:bg-black/5 dark:hover:bg-white/5"
            >
              Open window <span className="text-[0.75rem]">{keys("⌘O")}</span>
            </button>
          </div>
        </div>
      )}
      {settings.showPreview && notes[selected] && !editing && <Preview d={noteRow(notes[selected])} />}
      {editing && (
        <NoteEditor
          note={editing === "new" ? null : editing}
          onClose={() => setEditing(null)}
          onSaved={(notice) => {
            setEditing(null);
            onToast(notice ?? "Saved");
          }}
        />
      )}
    </>
  );
}

/** Quick editor inside the popup. The Notes window is the roomy one. */
function NoteEditor({ note, onClose, onSaved }: { note: Note | null; onClose: () => void; onSaved: (notice?: string) => void }) {
  const [title, setTitle] = useState(note?.title ?? "");
  const [body, setBody] = useState(note?.body ?? "");
  const [error, setError] = useState("");

  const save = async () => {
    try {
      const r = await saveNote({
        name: note?.name ?? null,
        title,
        savedTitle: note?.title ?? "",
        body,
        modifiedAt: note?.modifiedAt ?? null,
      });
      onSaved(r.notice);
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <div
      className="absolute inset-0 z-40 flex items-start justify-center bg-black/20 p-4 pt-10"
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") onClose();
        if (e.key === "Enter" && isMod(e)) save();
      }}
    >
      <div className="w-full rounded-xl border border-black/10 bg-white p-3 shadow-xl dark:border-white/10 dark:bg-neutral-800">
        <div className="mb-2 text-[1rem] font-semibold">{note ? "Edit note" : "New note"}</div>
        <label className="mb-1 block text-[0.8rem] text-neutral-500">Title (optional, also the file name)</label>
        <input autoFocus={!note} className={inputClass} value={title} onChange={(e) => setTitle(e.target.value)} placeholder="Defaults to the first line" />
        <label className="mb-1 mt-2 block text-[0.8rem] text-neutral-500">Note</label>
        <textarea
          autoFocus={!!note}
          className={`${inputClass} h-48 resize-none font-mono text-[0.85rem]`}
          value={body}
          onChange={(e) => setBody(e.target.value)}
        />
        {error && <div className="mt-1 text-[0.8rem] text-red-500">{error}</div>}
        <div className="mt-3 flex justify-end gap-2">
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" onClick={save}>
            Save <span className="opacity-70">{keys("⌘↩")}</span>
          </Button>
        </div>
      </div>
    </div>
  );
}
