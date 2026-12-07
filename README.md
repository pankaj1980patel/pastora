<div align="center">

<img src="docs/assets/icon-256.png" width="112" alt="Pastora clipboard manager icon" />

# Pastora: a clipboard manager for Mac with Touch ID secure clips

**Free, open-source clipboard manager for Mac, Windows and Linux: clipboard history, drag-to-reorder pins and an encrypted vault for passwords and API keys.**

[Website](https://pankaj1980patel.github.io/pastora/) · [Download](https://github.com/pankaj1980patel/pastora/releases/latest) · [Build from source](#build-from-source) · [Roadmap](#roadmap)

![macOS](https://img.shields.io/badge/macOS-11%2B-black?logo=apple)
![Rust](https://img.shields.io/badge/Rust-Tauri%202-orange?logo=rust)
![License](https://img.shields.io/badge/license-MIT-blue)
![Offline](https://img.shields.io/badge/data-100%25%20local-green)
[![Release](https://img.shields.io/github/v/release/pankaj1980patel/pastora)](https://github.com/pankaj1980patel/pastora/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/pankaj1980patel/pastora/total)](https://github.com/pankaj1980patel/pastora/releases)

</div>

<p align="center">
  <img src="docs/assets/video/pastora-tour.gif" width="460" alt="Pastora popup: browsing clipboard history, image preview, search, pins and Secure Clips" />
  <br /><sub><a href="docs/assets/video/pastora-tour.mp4">Watch in HD (MP4)</a></sub>
</p>

Pastora runs in your Mac's menu bar and remembers everything you copy. Press **⌘⇧V** to search your history, paste a pinned snippet, or unlock a password with **Touch ID**. It's built with Rust and Tauri, so the app is under 10 MB, starts at login, and keeps everything on your device.


## Screenshots

<p align="center"><img src="docs/assets/screenshots/menubar.webp" width="560" alt="Pastora lives in the menu bar: click the paw icon and the clipboard popup drops down" /><br /><sub>Lives in your menu bar: click the 🐾 icon (or press ⌘⇧V) and your clipboard drops down.</sub></p>

| History | Image preview | Pins |
|:---:|:---:|:---:|
| <img src="docs/assets/screenshots/history.webp" width="260" alt="Clipboard history with source app and time" /> | <img src="docs/assets/screenshots/image-preview.webp" width="260" alt="Image clip with preview and Save button" /> | <img src="docs/assets/screenshots/pins.webp" width="260" alt="Pinned snippets you can drag to reorder" /> |
| **Secure Clips** | **Secure entry** | **Live capture** |
| <img src="docs/assets/screenshots/secure.webp" width="260" alt="Encrypted Secure Clips list" /> | <img src="docs/assets/screenshots/secure-detail.webp" width="260" alt="Login entry with one-time code" /> | <img src="docs/assets/video/pastora-capture.gif" width="260" alt="New copies appear at the top of history as you copy" /> |

<p align="center"><img src="docs/assets/screenshots/settings.webp" width="640" alt="Pastora Settings window" /></p>

## Features

### 📋 Clipboard history
- Saves text, images, screenshots and copied files. Duplicates are merged and the copy moves to the top.
- Instant search, with keyboard navigation (`↑` `↓` `↩`) and quick paste (`⌘1`–`⌘9`).
- **Auto-paste** into the app you were using (needs Accessibility permission).
- Shows which app each item came from and when you copied it.
- History size limit (50 to unlimited) and age limit (1 day to forever).

### 📌 Pins
- Pin anything with `⌘P` and keep it forever.
- **Drag up or down to reorder**, or use `⌥↑` / `⌥↓`.
- Give pins a label, edit their text, or create one from scratch.

### 📝 Notes
- Plain-text notes in their own popup tab: search them, then `↩` to paste or `⌘↩` to copy.
- Each note is a `.txt` file in `~/Documents/Pastora Notes` (you can change the folder in Settings), so you can open, edit or sync your notes with any app.
- **Pin** a note with `⌘P` to keep it at the top.
- The tab and the resizable **Notes window** (`⌘O`) share one layout: the list beside an editor that saves as you type. Drag the divider to resize the list, or hide it with `⌘\`.
- Global shortcuts: `⌃⌥N` opens the popup on the Notes tab, `⌃⌥⇧N` opens the Notes window (macOS; change them in Settings → Shortcuts, which warns about keys macOS or common apps already use).
- Deleted notes go to the Trash.

### 🔐 Secure Clips: an encrypted vault for credentials
- **Templates** for Login, API Key, Card, Wi-Fi, Server/SSH, Secure Note, or Custom key/value fields.
- **Unlock with Touch ID** or a master password.
- One-key copy: `↩` pastes the password, `⌘U` the username, `⌘T` a live **2FA / TOTP code**.
- **Username, then password**: `⌘L` pastes the username. Press the hotkey again to paste the password.
- Copied secrets are **cleared from the clipboard** after 30 seconds. They're marked *concealed*, so other clipboard managers skip them, and *current-host-only*, so they stay off Universal Clipboard.
- Built-in **password generator**, for random characters or memorable passphrases.
- Locks itself after inactivity, on sleep, and on screen lock. You can also hide the popup from screenshots and screen sharing.
- Encrypted backup export and import.

### ⚙️ Settings you control
- Change every global shortcut: open the popup, jump to Pins or Secure Clips, lock the vault, pause recording.
- Ignore apps (password managers are ignored by default) and ignore regex patterns, such as OTP codes, card numbers, AWS keys or private keys.
- Pause recording for 15 minutes, 1 hour, or until you resume.
- Themes (system, light, dark), popup size, text size, preview pane, and where the popup opens.
- Start at login, menu-bar-only or Dock icon, and export/import of settings and pins.
- **Automatic updates:** new versions download in the background, and Pastora restarts only when you click **Restart to update**.

## Security

| What | How |
|---|---|
| Vault encryption | XChaCha20-Poly1305 with a random 256-bit vault key. Each entry is encrypted separately, and titles are encrypted too. |
| Master password | Argon2id (64 MiB, 3 passes) derives the key that wraps the vault key. |
| Touch ID | After biometric verification the vault key is read from the macOS Keychain. Your master password is still requested periodically. |
| Memory | The decrypted key stays in Rust memory and is zeroized when the vault locks. The UI only receives secret values when you copy or reveal one. |
| Updates | Update packages are signed, and Pastora checks the signature against the public key built into the app before installing. An update that isn't signed by this project is rejected. |
| App signature (macOS) | Every release is signed with the same Pastora certificate, so macOS keeps your Accessibility permission and Touch ID unlock across updates. The release build fails if the signing identity ever changes. |
| Network | One request a day to GitHub to check for a new version, and the update download when there is one (turn either off in Settings → General). Your clipboard is never sent anywhere, and there is no telemetry. |

Your data is stored in a SQLite database at `~/Library/Application Support/com.pastora.app/`, and it is kept across restarts.

## Install

1. Download **`Pastora_<version>_macOS_universal.dmg`** from the [latest release](https://github.com/pankaj1980patel/pastora/releases/latest). It's one download for both Apple Silicon and Intel Macs, macOS 11+.
2. Open the DMG and drag **Pastora** onto **Applications**.
3. Pastora isn't notarized by Apple yet, so macOS blocks it the first time. Either:
   - open **System Settings → Privacy & Security**, scroll down and click **Open Anyway** next to Pastora, or
   - run `xattr -dr com.apple.quarantine /Applications/Pastora.app` in Terminal.
4. Click the paw icon in the menu bar, or press **⌘⇧V**.

### Windows and Linux (early)

Download from the same release:

- **Windows:** `Pastora_<version>_Windows_x64-setup.exe` (or the `.msi`). Windows SmartScreen may warn because the installer isn't signed: click **More info → Run anyway**.
- **Linux:** `Pastora_<version>_Linux_x86_64.AppImage` (`chmod +x` it and run) or the `.deb`.

These builds have clipboard history, pins, image clips, paste with **Ctrl+V** and Secure Clips with your master password. Not there yet: Windows Hello / fingerprint unlock, the "Ignored apps" picker, and global shortcuts on Wayland (X11 works). Open the popup with **Ctrl+Shift+V**.

### Updating

From 0.1.3 on, Pastora updates itself. When a new version is out it downloads in the background, and the popup, the menu bar menu and **Settings → About** show **Restart to update**. Nothing restarts until you click it.

- To choose when to download, turn off **Settings → General → Download updates automatically**: the banner then shows an **Update** button instead.
- To stop checking altogether, turn off **Check for updates** in the same place.
- If an update can't be installed in place, Pastora links to the download instead. Older versions update by installing the new release over them.
- **macOS:** from 0.1.6 on, releases are signed with the same certificate every time, so the Accessibility permission (and Touch ID unlock) carries over to each update (confirmed with the 0.1.6 → 0.1.7 update). Updating to 0.1.6 itself asks for Accessibility one last time.

## Build from source

Requirements: macOS 11+, [Rust](https://rustup.rs) 1.77+, Node.js 20+, and the Xcode Command Line Tools.

```bash
git clone https://github.com/pankaj1980patel/pastora.git
cd pastora
npm install
npm run tauri dev          # run in development
npm run tauri build        # build Pastora.app and a .dmg
cd src-tauri && cargo test # run the Rust unit tests
```

### Releasing

1. Bump the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`.
2. Commit, then tag and push: `git tag v0.2.0 && git push origin v0.2.0`.
3. The **Release** workflow builds a universal DMG and creates a draft release. Review it and click **Publish**.
   It also signs the update packages and writes `latest.json`, which installed copies update from. Signing uses the
   `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` repository secrets; the matching public key is in
   `tauri.conf.json`. Keep a backup of the private key: without it, no update can reach installed copies.
4. The macOS app is signed with the project's self-signed certificate ("Pastora Code Signing"), from the
   `MACOS_CERTIFICATE` (base64 `.p12`) and `MACOS_CERTIFICATE_PASSWORD` secrets. macOS keeps an app's permissions only
   while its signing identity stays the same, so always sign with this certificate: the workflow fails if the app's
   identity changes. Local builds stay ad-hoc signed.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| `⌘⇧V` | Open clipboard history (can be changed) |
| `⌘⇧P` / `⌘⇧S` | Open Pins / Secure Clips |
| `⌘⇧L` | Lock Secure Clips |
| `↩` / `⌘↩` | Paste / copy the selected item |
| `⌘1`–`⌘9` | Paste item 1–9 |
| `⇥` | Next tab |
| `⌘P` · `⌘S` · `⌘⌫` | Pin · move to Secure Clips · delete |
| `⌥↑` `⌥↓` | Reorder pins |
| `⌘U` · `⌘T` · `⌘L` | Paste username · 2FA code · username then password |

## Roadmap

- [x] macOS: history, pins, Secure Clips, Touch ID, settings, start at login
- [x] Windows and Linux basics: history, pins, image clips, paste, Secure Clips with password
- [ ] Linux: Wayland shortcuts, Secret Service, fprintd fingerprint
- [ ] Windows: Windows Hello, Credential Manager, ignored-apps picker
- [x] Auto-update: signed updates download in the background, installed on "Restart to update"
- [x] Same signing certificate for every macOS release, so permissions survive updates
- [ ] Notarized macOS releases (needs an Apple Developer ID; removes the "Open Anyway" step)

## Tech stack

[Tauri 2](https://tauri.app) · Rust · React 19 · TypeScript · Tailwind CSS 4 · SQLite · dnd-kit

## License

[MIT](LICENSE)

---

<sub>Keywords: clipboard manager for Mac, macOS clipboard history, menu bar clipboard app, copy paste history, Touch ID password vault, secure clipboard, open-source Paste / Maccy / Raycast clipboard alternative, snippet manager, TOTP authenticator, Rust Tauri app.</sub>
