import { useEffect, useRef, useState } from "react";
import { api, Clip, Settings } from "../lib/api";
import { useEvent } from "../lib/hooks";
import { isMac, isMod, keys as keyText } from "../lib/shortcut";
import { Banners } from "./Banners";
import { HistoryList } from "./HistoryList";
import { Icon } from "./Icon";
import { NotesView } from "./NotesWindow";
import { Onboarding } from "./Onboarding";
import { PinList } from "./PinList";
import { IconButton, Kbd, ToastMsg, Toasts } from "./ui";
import { SecurePanel } from "./vault/SecurePanel";

type Tab = "history" | "pins" | "notes" | "secure";
const TABS: { id: Tab; label: string; icon: string }[] = [
  { id: "history", label: "History", icon: "clock" },
  { id: "pins", label: "Pins", icon: "pin" },
  { id: "notes", label: "Notes", icon: "note" },
  { id: "secure", label: "Secure", icon: "shield" },
];

export function Popup({ settings }: { settings: Settings }) {
  const [tab, setTab] = useState<Tab>("history");
  const [query, setQuery] = useState("");
  const [toasts, setToasts] = useState<ToastMsg[]>([]);
  const [shownAt, setShownAt] = useState(Date.now());
  // Assume visible until told otherwise: the first show can happen before this page loads.
  const [visible, setVisible] = useState(true);
  const [pending, setPending] = useState<Clip | null>(null);
  const [vaultLocked, setVaultLocked] = useState(true);
  const modal = useRef(false);
  const keys = useRef<((e: KeyboardEvent) => boolean) | null>(null);
  const search = useRef<HTMLInputElement>(null);
  const paused = settings.pausedUntil != null && settings.pausedUntil > Date.now();
  const searchHidden = tab === "secure" && vaultLocked;

  const toastTimers = useRef(new Set<number>());
  useEffect(() => {
    const timers = toastTimers.current;
    return () => timers.forEach((t) => window.clearTimeout(t));
  }, []);
  const toast = (message: string, seconds?: number) => {
    const id = Date.now() + Math.random();
    setToasts((t) => [...t.slice(-2), { id, message, seconds }]);
    const timer = window.setTimeout(
      () => {
        toastTimers.current.delete(timer);
        setToasts((t) => t.filter((x) => x.id !== id));
      },
      seconds ? Math.min(seconds, 4) * 1000 : 1800,
    );
    toastTimers.current.add(timer);
  };

  useEvent<{ message: string }>("toast", (p) => toast(p.message));
  useEvent("clipboard-cleared", () => toast("Clipboard cleared"));
  useEvent<{ tab: Tab | null }>("popup-shown", (p) => {
    if (p.tab) setTab(p.tab);
    setQuery("");
    setPending(null);
    setShownAt(Date.now());
    setVisible(true);
    requestAnimationFrame(() => search.current?.focus());
  });
  // Open-clipboard shortcut pressed while the popup is open: History, or hide if already there.
  useEvent("popup-history-shortcut", () => {
    if (tab === "history") api.hidePopup();
    else switchTab("history");
  });
  // Hidden: drop Secure Clips state (revealed values, editors, typed passwords) and stop its timers.
  useEvent("popup-hidden", () => setVisible(false));

  const switchTab = (t: Tab) => {
    if (t !== "secure") setPending(null); // a "Move to Secure" that wasn't finished
    setTab(t);
    setQuery("");
    keys.current = null;
    requestAnimationFrame(() => search.current?.focus());
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (modal.current) return; // editors handle their own keys
      // Keys that confirm or navigate an IME composition (Chinese, Japanese, Korean…) belong to it.
      if (e.isComposing || e.keyCode === 229) return;
      const inTextarea = document.activeElement?.tagName === "TEXTAREA"; // the Notes editor: Enter and Tab type there
      // Holding Enter / ⌘⌫ must not paste or delete over and over.
      if (e.repeat && !inTextarea && (e.key === "Enter" || (isMod(e) && (e.key === "Backspace" || e.key === "Delete")))) {
        e.preventDefault();
        return;
      }
      const input = document.activeElement as HTMLInputElement | null;
      if (e.key === "Escape") {
        e.preventDefault();
        if (keys.current?.(e)) return; // e.g. close a detail view
        if (query) setQuery("");
        else api.hidePopup();
        return;
      }
      // In the Notes editor's title field, Tab moves to the note text (the browser's own Tab).
      const inEditorField =
        inTextarea || (tab === "notes" && document.activeElement?.tagName === "INPUT" && document.activeElement !== search.current);
      if (e.key === "Tab" && !inEditorField) {
        e.preventDefault();
        const i = TABS.findIndex((t) => t.id === tab);
        switchTab(TABS[(i + (e.shiftKey ? TABS.length - 1 : 1)) % TABS.length].id);
        return;
      }
      if (isMod(e) && e.key === ",") {
        e.preventDefault();
        api.openSettings();
        return;
      }
      // Leave copy/select-all to the search box when it has a text selection.
      if (isMod(e) && ["c", "a", "x", "v"].includes(e.key.toLowerCase()) && input?.tagName === "INPUT" && input.selectionStart !== input.selectionEnd) return;
      if (input?.type === "password") return;
      if (keys.current?.(e)) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [tab, query]);

  const registerKeys = (h: (e: KeyboardEvent) => boolean) => {
    keys.current = h;
  };
  const setModal = (open: boolean) => {
    modal.current = open;
  };

  return (
    <div
      className={`relative flex h-screen flex-col overflow-hidden rounded-[14px] border border-black/10 text-neutral-900 dark:border-white/10 dark:text-neutral-100 ${
        // Only macOS draws the frosted blur behind the window; elsewhere use a solid background.
        isMac ? "bg-white/75 dark:bg-neutral-900/70" : "bg-white dark:bg-neutral-900"
      }`}
    >
      {/* Search + tabs */}
      <div data-tauri-drag-region className="shrink-0 px-2.5 pb-1.5 pt-2.5">
        {!searchHidden && (
          <div className="flex items-center gap-2 rounded-lg bg-black/5 px-2.5 py-1.5 dark:bg-white/10">
            <Icon name="search" size={15} className="text-neutral-400" />
            <input
              ref={search}
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={
                tab === "history" ? "Search history…" : tab === "pins" ? "Search pins…" : tab === "notes" ? "Search notes…" : "Search secure clips…"
              }
              className="min-w-0 flex-1 bg-transparent text-[1.05rem] outline-none placeholder:text-neutral-400"
              spellCheck={false}
            />
            {paused && (
              <button
                title="Recording is paused. Click to resume."
                onClick={() => api.pauseRecording(0)}
                className="flex items-center gap-1 rounded bg-amber-400/20 px-1.5 py-0.5 text-[0.75rem] text-amber-700 dark:text-amber-300"
              >
                <Icon name="pause" size={11} /> Paused
              </button>
            )}
            <IconButton icon="gear" title={keyText("Settings (⌘,)")} onClick={() => api.openSettings()} />
          </div>
        )}
        <div className="mt-1.5 flex gap-1">
          {TABS.map((t) => (
            <button
              key={t.id}
              onClick={() => switchTab(t.id)}
              className={`flex flex-1 items-center justify-center gap-1.5 rounded-md py-1 text-[0.9rem] font-medium transition-colors ${
                tab === t.id
                  ? "bg-white text-neutral-900 shadow-sm dark:bg-white/15 dark:text-white"
                  : "text-neutral-500 hover:bg-black/5 dark:text-neutral-400 dark:hover:bg-white/5"
              }`}
            >
              <Icon name={t.icon} size={13} />
              {t.label}
            </button>
          ))}
        </div>
      </div>

      <Banners settings={settings} />

      <div className="relative flex min-h-0 flex-1 flex-col border-t border-black/5 dark:border-white/10">
        {tab === "history" && (
          <HistoryList
            query={query}
            settings={settings}
            active
            visible={visible}
            onToast={toast}
            registerKeys={registerKeys}
            setModal={setModal}
            onMoveToSecure={(c) => {
              if (c.kind !== "text") return;
              setPending(c);
              switchTab("secure");
            }}
          />
        )}
        {tab === "pins" && (
          <PinList query={query} settings={settings} active onToast={toast} registerKeys={registerKeys} setModal={setModal} />
        )}
        {tab === "notes" && (
          <NotesView settings={settings} popup={{ query, onToast: toast, registerKeys }} />
        )}
        {tab === "secure" && visible && (
          <SecurePanel
            key={shownAt} // fresh state each time the popup opens
            query={query}
            active
            shownAt={shownAt}
            pending={pending}
            clearPending={() => setPending(null)}
            onToast={toast}
            registerKeys={registerKeys}
            setModal={setModal}
            onLockedChange={setVaultLocked}
          />
        )}
      </div>

      {tab !== "secure" && (
        <div className="flex shrink-0 items-center gap-3 border-t border-black/5 px-3 py-1 text-[0.72rem] text-neutral-500 dark:border-white/10">
          <span>
            <Kbd>↩</Kbd> paste
          </span>
          <span>
            <Kbd>{keyText("⌘↩")}</Kbd> copy
          </span>
          {tab === "history" ? (
            <span>
              <Kbd>{keyText("⌘P")}</Kbd> pin
            </span>
          ) : tab === "notes" ? (
            <>
              <span>
                <Kbd>{keyText("⌘P")}</Kbd> pin
              </span>
              <span>
                <Kbd>{keyText("⌘O")}</Kbd> window
              </span>
            </>
          ) : (
            <span>
              <Kbd>{keyText("⌥↑↓")}</Kbd> reorder
            </span>
          )}
          <span className="ml-auto">
            <Kbd>⇥</Kbd> switch tab
          </span>
        </div>
      )}

      <Toasts toasts={toasts} />
      {!settings.onboarded && <Onboarding settings={settings} />}
    </div>
  );
}
