import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { NotesWindow } from "./components/NotesWindow";
import { Popup } from "./components/Popup";
import { SettingsWindow } from "./components/Settings";
import { useAppearance, useSettings } from "./lib/hooks";

const label = getCurrentWebviewWindow().label;

export default function App() {
  const [settings] = useSettings();
  useAppearance(settings, label === "popup");
  if (!settings) return null;
  if (label === "popup") return <Popup settings={settings} />;
  if (label === "notes") return <NotesWindow settings={settings} />;
  return <SettingsWindow settings={settings} />;
}
