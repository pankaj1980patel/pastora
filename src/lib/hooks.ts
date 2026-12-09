import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import { api, Settings, UpdateInfo, UpdateStatus } from "./api";

/** Runs `handler` whenever the backend emits `event`. */
export function useEvent<T = unknown>(event: string, handler: (payload: T) => void) {
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    const un = listen<T>(event, (e) => ref.current(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, [event]);
}

/** `value`, updated only after it has stopped changing for `ms` (or at once when `now(value)`). */
export function useDebounced<T>(value: T, ms: number, now?: (v: T) => boolean): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    if (now?.(value)) {
      setV(value);
      return;
    }
    const t = setTimeout(() => setV(value), ms);
    return () => clearTimeout(t);
  }, [value]);
  return v;
}

/** Update status, kept in sync with the backend's download / install progress. */
export function useUpdateStatus(): [UpdateStatus | null, (s: UpdateStatus) => void] {
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  const load = () => {
    api.updateStatus().then(setStatus);
  };
  useEffect(load, []);
  useEvent("update-changed", load);
  useEvent("popup-shown", load);
  return [status, setStatus];
}

/** What the update is doing, in a few words. */
export function updateText(u: UpdateInfo): string {
  switch (u.stage) {
    case "downloading":
      return `Downloading Pastora ${u.version}…`;
    case "ready":
      return `Pastora ${u.version} is ready.`;
    case "savingNotes":
      return `Saving open notes before installing Pastora ${u.version}…`;
    case "installing":
      return `Installing Pastora ${u.version}…`;
    case "failed":
      return `Pastora ${u.version} is available. It couldn't be installed automatically.`;
    default:
      return `Pastora ${u.version} is available.`;
  }
}

/** Current settings, kept in sync across windows. */
export function useSettings(): [Settings | null, (s: Settings) => void] {
  const [settings, setSettings] = useState<Settings | null>(null);
  useEffect(() => {
    api.getSettings().then(setSettings);
  }, []);
  useEvent<Settings>("settings-changed", setSettings);
  return [settings, setSettings];
}

/** Applies theme and font size to <html>. */
export function useAppearance(settings: Settings | null, scaleFont: boolean) {
  useEffect(() => {
    if (!settings) return;
    const root = document.documentElement;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const dark = settings.theme === "dark" || (settings.theme === "system" && mq.matches);
      root.classList.toggle("dark", dark);
    };
    apply();
    if (scaleFont) root.style.fontSize = `${settings.fontSize}px`;
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [settings?.theme, settings?.fontSize, scaleFont]);
}
