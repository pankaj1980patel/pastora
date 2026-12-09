import { invoke } from "@tauri-apps/api/core";

export type Kind = "text" | "image" | "files";

export interface Clip {
  id: number;
  kind: Kind;
  content: string;
  imagePath: string | null;
  sourceApp: string | null;
  width: number | null;
  height: number | null;
  createdAt: number;
  lastUsedAt: number;
  useCount: number;
  pinned: boolean;
  /** `content` is only a preview; `getClip` returns all of it. */
  truncated: boolean;
}

export interface Pin {
  id: number;
  label: string | null;
  kind: Kind;
  content: string;
  imagePath: string | null;
  width: number | null;
  height: number | null;
  position: number;
  createdAt: number;
}

export interface Note {
  /** File name, e.g. `Groceries.txt`; also the note's id. */
  name: string;
  title: string;
  body: string;
  modifiedAt: number;
  pinned: boolean;
  /** Not UTF-8 text: shown, but saving would damage it. */
  readOnly: boolean;
}

export interface NoteSaved {
  name: string;
  modifiedAt: number;
  /** The text was saved, but the file couldn't be renamed to the new title. */
  renameError?: string;
}

export type FieldKind = "text" | "email" | "url" | "secret" | "totp" | "note";

export interface Field {
  id: string;
  label: string;
  value: string;
  kind: FieldKind;
}

export interface Entry {
  id: string;
  template: string;
  favorite: boolean;
  updatedAt: number;
  title: string;
  fields: Field[];
  notes: string;
}

export interface FieldSummary {
  id: string;
  label: string;
  kind: FieldKind;
  hasValue: boolean;
  preview: string | null;
}

export interface EntrySummary {
  id: string;
  template: string;
  title: string;
  subtitle: string;
  favorite: boolean;
  updatedAt: number;
  fields: FieldSummary[];
  hasNotes: boolean;
}

export interface VaultStatus {
  initialized: boolean;
  unlocked: boolean;
  biometricAvailable: boolean;
  biometricName: string;
  biometricEnabled: boolean;
  passwordRequired: boolean;
}

export interface Shortcuts {
  openPopup: string;
  openPins: string;
  openSecure: string;
  lockVault: string;
  togglePause: string;
  openNotes: string;
  openNotesWindow: string;
}

export interface IgnoredApp {
  bundleId: string;
  name: string;
}

export interface Settings {
  launchAtLogin: boolean;
  showDockIcon: boolean;
  theme: "system" | "light" | "dark";
  popupPosition: "menubar" | "cursor" | "center";
  historyLimit: number;
  historyDays: number;
  storeImages: boolean;
  maxImageMb: number;
  ignorePasswordManagers: boolean;
  ignoredApps: IgnoredApp[];
  ignorePatterns: string[];
  pausedUntil: number | null;
  shortcuts: Shortcuts;
  autoPaste: boolean;
  moveToTopOnUse: boolean;
  autoLockMinutes: number;
  lockOnSleep: boolean;
  clearClipboardSeconds: number;
  touchIdEnabled: boolean;
  requirePasswordDays: number;
  hideFromScreenCapture: boolean;
  popupWidth: number;
  popupHeight: number;
  fontSize: number;
  showPreview: boolean;
  showSourceApp: boolean;
  relativeTime: boolean;
  notesDir: string;
  onboarded: boolean;
  checkUpdates: boolean;
  autoDownloadUpdates: boolean;
}

export type UpdateStage = "available" | "downloading" | "ready" | "savingNotes" | "installing" | "failed";

export interface UpdateInfo {
  version: string;
  /** Manual download, for when the update can't be installed in place. */
  url: string;
  notesUrl: string;
  stage: UpdateStage;
  error: string | null;
}

export interface UpdateStatus {
  current: string;
  update: UpdateInfo | null;
  dismissed: boolean;
}

export interface AppInfo {
  version: string;
  dataDir: string;
  platform: string;
}

export const api = {
  listHistory: (query: string, limit = 100, offset = 0) =>
    invoke<Clip[]>("list_history", { query, limit, offset }),
  getClip: (id: number) => invoke<Clip>("get_clip", { id }),
  /** This window's note editor has (or no longer has) unsaved edits; a quit waits for them. */
  notesDirty: (dirty: boolean) => invoke<void>("notes_dirty", { dirty }),
  /** Answer to "app-will-quit": edits saved (or given up), or keep editing. */
  quitContinue: () => invoke<void>("quit_continue"),
  quitCancel: () => invoke<void>("quit_cancel"),
  /** The "lose your edits?" question is (or is no longer) showing: a quit or restart waits for it. */
  quitAsking: (asking: boolean) => invoke<void>("quit_asking", { asking }),
  deleteClip: (id: number) => invoke<void>("delete_clip", { id }),
  clearHistory: () => invoke<void>("clear_history"),
  useItem: (source: "history" | "pin", id: number, paste: boolean, plain?: string) =>
    invoke<void>("use_item", { source, id, paste, plain: plain ?? null }),
  saveImage: (source: "history" | "pin", id: number, name: string) => invoke<boolean>("save_image", { source, id, name }),
  pinClip: (id: number) => invoke<number>("pin_clip", { id }),
  unpinClip: (id: number) => invoke<void>("unpin_clip", { id }),

  listPins: (query: string) => invoke<Pin[]>("list_pins", { query }),
  addPin: (label: string | null, content: string) => invoke<number>("add_pin", { label, content }),
  updatePin: (id: number, label: string | null, content: string | null) =>
    invoke<void>("update_pin", { id, label, content }),
  deletePin: (id: number) => invoke<void>("delete_pin", { id }),
  reorderPins: (ids: number[]) => invoke<void>("reorder_pins", { ids }),

  /** `warning`: shown above the list (e.g. the pin list can't be read, so nothing shows pinned). */
  listNotes: (query: string) => invoke<{ notes: Note[]; warning?: string }>("list_notes", { query }),
  useNote: (name: string, paste: boolean) => invoke<void>("use_note", { name, paste }),
  addNote: (title: string, body: string) => invoke<NoteSaved>("add_note", { title, body }),
  /** `title` only when the user changed it (renames the file). Use `saveNote` (lib/notes.ts) to also handle conflicts. */
  updateNote: (name: string, title: string | null, body: string, expectedModified: number | null) =>
    invoke<NoteSaved>("update_note", { name, title, body, expectedModified }),
  deleteNote: (name: string) => invoke<void>("delete_note", { name }),
  /** Pins or unpins by the pin list on disk. Resolves to whether the note is now pinned. */
  toggleNotePinned: (name: string) => invoke<boolean>("toggle_note_pinned", { name }),
  notesFolder: () => invoke<string>("notes_folder"),
  openNotesFolder: () => invoke<void>("open_notes_folder"),
  chooseNotesFolder: () => invoke<boolean>("choose_notes_folder"),
  openNotesWindow: (name?: string) => invoke<void>("open_notes_window", { name: name ?? null }),

  vaultStatus: () => invoke<VaultStatus>("vault_status"),
  vaultSetup: (password: string) => invoke<void>("vault_setup", { password }),
  vaultUnlock: (password: string) => invoke<void>("vault_unlock", { password }),
  vaultUnlockBiometric: () => invoke<void>("vault_unlock_biometric"),
  vaultLock: () => invoke<void>("vault_lock"),
  vaultSetBiometric: (enabled: boolean) => invoke<void>("vault_set_biometric", { enabled }),
  vaultChangePassword: (old: string, next: string) =>
    invoke<void>("vault_change_password", { old, new: next }),
  vaultList: () => invoke<EntrySummary[]>("vault_list"),
  vaultGet: (id: string) => invoke<Entry>("vault_get", { id }),
  vaultSave: (entry: Entry) => invoke<string>("vault_save", { entry }),
  vaultDelete: (id: string) => invoke<void>("vault_delete", { id }),
  vaultSetFavorite: (id: string, favorite: boolean) => invoke<void>("vault_set_favorite", { id, favorite }),
  vaultReorder: (ids: string[]) => invoke<void>("vault_reorder", { ids }),
  vaultCopyField: (id: string, fieldId: string, paste: boolean) =>
    invoke<{ clearSeconds: number }>("vault_copy_field", { id, fieldId, paste }),
  vaultRevealField: (id: string, fieldId: string) => invoke<string>("vault_reveal_field", { id, fieldId }),
  vaultTotp: (id: string, fieldId: string) =>
    invoke<{ code: string; remaining: number; period: number }>("vault_totp", { id, fieldId }),
  vaultPasteLogin: (id: string, userField: string, passField: string) =>
    invoke<void>("vault_paste_login", { id, userField, passField }),
  vaultExport: (path: string) => invoke<void>("vault_export", { path }),
  vaultImport: (path: string, password: string) => invoke<number>("vault_import", { path, password }),
  vaultReset: () => invoke<void>("vault_reset"),

  failedShortcuts: () => invoke<string[]>("failed_shortcuts"),
  defaultShortcuts: () => invoke<Shortcuts>("default_shortcuts"),
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (settings: Settings) => invoke<Settings>("set_settings", { settings }),
  resetShortcuts: () => invoke<Settings>("reset_shortcuts"),
  pauseRecording: (minutes: number) => invoke<void>("pause_recording", { minutes }),
  appInfo: () => invoke<AppInfo>("app_info"),
  runningApps: () => invoke<IgnoredApp[]>("running_apps"),
  accessibilityStatus: () => invoke<boolean>("accessibility_status"),
  requestAccessibility: () => invoke<boolean>("request_accessibility"),
  resetAccessibility: () => invoke<boolean>("reset_accessibility"),
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  checkUpdatesNow: () => invoke<UpdateStatus>("check_updates_now"),
  /** Installs the new version (downloading it first if needed) and restarts Pastora. */
  installUpdate: () => invoke<void>("install_update"),
  dismissUpdate: (version: string) => invoke<void>("dismiss_update", { version }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  openDataFolder: () => invoke<void>("open_data_folder"),
  openWebsite: () => invoke<void>("open_website"),
  openSettings: (section?: string) => invoke<void>("open_settings", { section: section ?? null }),
  hidePopup: () => invoke<void>("hide_popup"),
  exportData: (path: string) => invoke<void>("export_data", { path }),
  importData: (path: string) => invoke<number>("import_data", { path }),
  resetAll: () => invoke<void>("reset_all"),
  finishOnboarding: () => invoke<Settings>("finish_onboarding"),
};

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}
