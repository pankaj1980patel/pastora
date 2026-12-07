import { api, errorText, NoteSaved } from "./api";

/** A note as an editor holds it. `name` is null until a new note is first saved. */
export interface NoteDraft {
  name: string | null;
  title: string;
  /** The title when loaded or last saved: the file is renamed only when `title` differs. */
  savedTitle: string;
  body: string;
  /** The file's modified time when loaded or last saved (null for a new note). */
  modifiedAt: number | null;
  /** Not UTF-8 text: shown, never saved. */
  readOnly?: boolean;
}

export const titleOf = (name: string) => name.replace(/\.txt$/, "");

export interface SaveResult extends NoteSaved {
  /** The title the note now has, when the save had to change it (a conflicted copy). */
  title?: string;
  /** The title the file name now matches, when it isn't the one typed (a failed rename). */
  savedTitle?: string;
  /** Something the user should know, e.g. their text went to a new file. */
  notice?: string;
}

/**
 * Saves a draft without ever overwriting someone else's changes:
 * - if the file changed in another app (or sync) since it was loaded, the user's version is
 *   saved as a "(conflicted copy)" next to it;
 * - if the file is gone (moved, deleted, or the notes folder changed), it's saved as a new note.
 */
export async function saveNote(d: NoteDraft): Promise<SaveResult> {
  if (!d.name) return api.addNote(d.title, d.body);
  const was = d.savedTitle || titleOf(d.name);
  try {
    const r = await api.updateNote(d.name, d.title !== d.savedTitle ? d.title : null, d.body, d.modifiedAt);
    if (r.renameError) {
      // The text is saved; the file kept its name, so the rename is tried again on the next save.
      return { ...r, savedTitle: r.name === d.name ? d.savedTitle : titleOf(r.name), notice: r.renameError };
    }
    return r;
  } catch (e) {
    const code = errorText(e);
    if (code === "NOTE_GONE") {
      const s = await api.addNote(d.title || was, d.body);
      return { ...s, title: titleOf(s.name), notice: `“${was}” was moved or deleted outside Pastora, so your text was saved as “${titleOf(s.name)}”.` };
    }
    if (code === "NOTE_CONFLICT") {
      const s = await api.addNote(`${d.title || was} (conflicted copy)`, d.body);
      return {
        ...s,
        title: titleOf(s.name),
        notice: `“${was}” was changed by another app while you were editing. Your version was saved as “${titleOf(s.name)}”.`,
      };
    }
    throw e;
  }
}
