// Converts between keyboard events, accelerator strings understood by the
// global-shortcut plugin (e.g. "CommandOrControl+Shift+KeyV") and display text (⌘⇧V).

export const isMac = navigator.userAgent.includes("Mac");

/** Turns macOS key symbols in UI text into Windows/Linux names (⌘P → Ctrl+P). */
export function keys(s: string): string {
  if (isMac) return s;
  return s.replace(/[⌘⌃]/g, "Ctrl+").replace(/⌥/g, "Alt+").replace(/⇧/g, "Shift+").replace(/⌫/g, "Backspace");
}

const MOD_ORDER = ["Control", "Alt", "Shift", "CommandOrControl", "Super"] as const;
const MOD_SYMBOL: Record<string, string> = {
  Control: "⌃",
  Ctrl: "⌃",
  Alt: "⌥",
  Option: "⌥",
  Shift: "⇧",
  CommandOrControl: "⌘",
  CmdOrCtrl: "⌘",
  Command: "⌘",
  Cmd: "⌘",
  Super: "⌘",
};

const KEY_LABEL: Record<string, string> = {
  Space: "Space",
  Enter: "↩",
  Backspace: "⌫",
  Delete: "⌦",
  Escape: "⎋",
  Tab: "⇥",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
};

function keyLabel(code: string): string {
  if (code.startsWith("Key")) return code.slice(3);
  if (code.startsWith("Digit")) return code.slice(5);
  return KEY_LABEL[code] ?? code;
}

export function displayAccelerator(accel: string): string {
  if (!accel) return "";
  const parts = accel.split("+");
  const key = parts.pop()!;
  const label = keyLabel(key.length === 1 ? key.toUpperCase() : key);
  if (!isMac) {
    const names: Record<string, string> = { CommandOrControl: "Ctrl", CmdOrCtrl: "Ctrl", Control: "Ctrl", Super: "Win" };
    return [...parts.map((p) => names[p] ?? p), label].join("+");
  }
  const mods = parts.map((p) => MOD_SYMBOL[p] ?? p);
  return mods.join("") + label;
}

const MODIFIER_CODES = new Set([
  "ShiftLeft", "ShiftRight", "ControlLeft", "ControlRight", "AltLeft", "AltRight", "MetaLeft", "MetaRight",
]);

/** Returns an accelerator for a key event, or null if only modifiers are held / it's not allowed. */
export function acceleratorFromEvent(e: KeyboardEvent): string | null {
  if (MODIFIER_CODES.has(e.code)) return null;
  const mods: string[] = [];
  // On Windows/Linux, Ctrl is the "CommandOrControl" key and the Windows/Super key is separate.
  if (e.ctrlKey) mods.push(isMac ? "Control" : "CommandOrControl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push(isMac ? "CommandOrControl" : "Super");
  const isFn = /^F\d{1,2}$/.test(e.code);
  // Global shortcuts need a modifier other than Shift, except function keys.
  if (!isFn && !mods.some((m) => m !== "Shift")) return null;
  mods.sort((a, b) => MOD_ORDER.indexOf(a as never) - MOD_ORDER.indexOf(b as never));
  return [...mods, e.code].join("+");
}

/**
 * ⌘ on macOS, Ctrl elsewhere. For commands that also run while typing: on a Mac, Ctrl+P / Ctrl+N
 * / Ctrl+A… move the cursor in text fields and must keep doing that.
 */
export function isCmd(e: KeyboardEvent | React.KeyboardEvent) {
  return isMac ? e.metaKey : e.ctrlKey;
}

/** Whether the event matches "mod+key" for in-popup keys. */
export function isMod(e: KeyboardEvent | React.KeyboardEvent) {
  return e.metaKey || e.ctrlKey;
}

// Keys macOS, Windows or common apps already use. A global shortcut takes the keys from every
// app, so these would stop working elsewhere (or Pastora's shortcut would never fire).
const MAC_TAKEN: Record<string, string> = {
  "cmd+Space": "Spotlight",
  "ctrl+Space": "switching input source",
  "cmd+alt+Space": "Finder search",
  "ctrl+cmd+Space": "the emoji picker",
  "cmd+Tab": "the app switcher",
  "cmd+`": "switching windows",
  "cmd+shift+3": "screenshots",
  "cmd+shift+4": "screenshots",
  "cmd+shift+5": "screenshots",
  "cmd+shift+6": "screenshots",
  "ctrl+cmd+Q": "Lock Screen",
  "cmd+shift+Q": "Log Out",
  "cmd+alt+⎋": "Force Quit",
  "ctrl+cmd+F": "full screen",
  "cmd+shift+N": "New Folder in Finder and private windows in browsers",
  "cmd+shift+T": "reopening closed tabs",
  "cmd+shift+Z": "Redo",
  "cmd+shift+S": "Save As / Duplicate",
  "cmd+shift+P": "the command palette in code editors and private windows",
  "cmd+shift+F": "find in files",
  "cmd+shift+G": "Go to Folder",
  "cmd+shift+D": "Finder's Desktop folder",
  "cmd+shift+H": "Finder's Home folder",
  "cmd+shift+A": "Finder's Applications folder",
  "cmd+shift+O": "Finder's Documents folder",
  "cmd+shift+/": "the Help menu",
  "cmd+alt+I": "browser developer tools",
  "cmd+alt+J": "browser console",
  "cmd+alt+N": "New Smart Folder in Finder",
  "cmd+alt+D": "showing or hiding the Dock",
};
const OTHER_TAKEN: Record<string, string> = {
  "ctrl+shift+⎋": "Task Manager",
  "ctrl+alt+⌦": "the security screen",
  "ctrl+shift+N": "new folders and private windows",
  "ctrl+shift+T": "reopening closed tabs",
  "ctrl+shift+Z": "Redo",
  "ctrl+shift+S": "Save As",
  "ctrl+shift+P": "the command palette in code editors and private windows",
  "ctrl+shift+F": "find in files",
  "ctrl+shift+I": "browser developer tools",
  "ctrl+shift+J": "browser console",
  "alt+Tab": "the window switcher",
  "alt+F4": "closing windows",
};

/** Why `accel` may clash with keys macOS, Windows or common apps use, or null if it looks free. */
export function shortcutConflict(accel: string): string | null {
  if (!accel) return null;
  const parts = accel.split("+");
  const code = parts.pop()!;
  const has = new Set<string>();
  for (const p of parts) {
    if (["CommandOrControl", "CmdOrCtrl"].includes(p)) has.add(isMac ? "cmd" : "ctrl");
    else if (["Command", "Cmd", "Super", "Meta"].includes(p)) has.add(isMac ? "cmd" : "win");
    else if (["Control", "Ctrl"].includes(p)) has.add("ctrl");
    else if (["Alt", "Option"].includes(p)) has.add("alt");
    else if (p === "Shift") has.add("shift");
  }
  const key = keyLabel(code.length === 1 ? code.toUpperCase() : code);
  const id = ["ctrl", "cmd", "alt", "shift", "win"].filter((m) => has.has(m)).concat(key).join("+");
  const named = (isMac ? MAC_TAKEN : OTHER_TAKEN)[id];
  if (named) return `Already used for ${named}.`;
  const mods = [...has].filter((m) => m !== "shift");
  const isFn = /^F\d{1,2}$/.test(key);
  if (isMac && mods.length === 1 && mods[0] === "alt" && !isFn) return "⌥ with a key types a special character.";
  if (mods.length === 1 && mods[0] === (isMac ? "cmd" : "ctrl") && !has.has("shift") && !isFn) {
    return `Apps use ${isMac ? "⌘" : "Ctrl"} with a single key for their own commands.`;
  }
  if (!isMac && has.has("ctrl") && has.has("alt") && !has.has("win")) return "Ctrl+Alt is AltGr on many keyboards and types characters.";
  return null;
}
