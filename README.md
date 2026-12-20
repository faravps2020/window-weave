# Window Weave

**English** | [فارسی (Persian)](./README.fa.md)

[![Release Build](https://github.com/faravps2020/window-weave/actions/workflows/release.yml/badge.svg)](https://github.com/faravps2020/window-weave/actions/workflows/release.yml)
[![Latest Release](https://img.shields.io/github/v/release/faravps2020/window-weave?label=Release)](https://github.com/faravps2020/window-weave/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011%20x64-0d9488)](#download)

An independent, lightweight **Windows window tab manager** written in **Rust** (`eframe/egui` + `windows-sys`).  
Organize desktop applications, browser profiles, File Explorer folders, Office documents, and AI agent apps into clean, customizable tabbed groups — with full **Persian / RTL** UI support, smart auto-update matching, and zero runtime dependencies.

---

## Screenshots

| Saved Groups & Member Management | Suggested Groups & Chrome Profile Detection |
| :---: | :---: |
| ![Saved groups](https://github.com/faravps2020/window-weave/releases/download/v0.1.11/saved-groups.jpg) | ![Suggested groups](https://github.com/faravps2020/window-weave/releases/download/v0.1.11/suggested-groups.jpg) |

---

## Key Features

- **Three Tab Bar Modes (`Full Screen Mode`)**
  - **Adaptive (TidyTabs-style cascade):** Minimal peek at the upper screen edge that reveals on hover.
  - **Always visible:** Overlay tab bar always available, including on maximized and fullscreen windows.
  - **Open row:** Reserves a dedicated row above the active window and keeps adjacent desktop space visible.
- **Smart Saved Groups & Update Resilience**
  - Group any combination of apps (`Saved selection`) or rule-based windows (`Automatic group`).
  - **Smart matching (`Smart (path or update)`, `App name`, `Exact path`):** Automatically keeps apps like ChatGPT Desktop or Electron tools inside their saved group with their custom tab names even after auto-updates move their `.exe` folder.
  - **Inline rename & `↑`/`↓` manual ordering:** Rename members directly with the current title pre-filled and reorder tabs with instant live sorting.
- **Tab Priority for Automatic Groups (Chrome Profiles & Office Files)**
  - Inside automatic groups (e.g., `chrome`, `Excel`, `File Explorer`), click **Load saved / open tabs** or pick an open window to manage saved names and reorder tab display priority using **`↑` / `↓`**.
- **Customizable Appearance & Compact Titles**
  - Per-app, neutral, Windows accent, or custom colors; active/inactive/hover opacity; optional icons, `+`, and `×` buttons.
  - Adjustable **Maximum tab width (`60–420 px`)** and **Maximum title length (`0–48 chars`)** with full-title hover tooltips.
  - Quick-access **`⋯` menu** with `Full Screen Mode`, `Tab bar alignment`, `Keep tabs visible beside adjacent windows`, `Tab appearance`, and `Tab buttons`.
- **Administrator / UIPI Detection**
  - Detects when apps run as Administrator (e.g., `v2rayN`, `Proxifier`, `Termifai`) while Window Weave is unelevated, highlights them with an **`Admin`** badge, and provides a one-click **`Restart as Administrator`** action.
- **Multilingual & Native Persian RTL Rendering**
  - Built-in **English, Persian (فارسی), German, French, and Spanish** with embedded **Vazirmatn** font and shaped Win32 GDI RTL text rendering for crisp connected Persian titles and menus.
- **Extras**
  - Global keyboard shortcuts (`Ctrl+Win+...`), live hover window previews, drag-to-reorder tabs, JSON backup/restore, local diagnostics logs, and optional portable mode (`--portable`).

---

## Download

Download the latest CI-built Windows x64 executable or portable ZIP directly from **[GitHub Releases](https://github.com/faravps2020/window-weave/releases/latest)**:

- **`window-weave.exe`** — Single standalone static-CRT executable (no installer or VC++ redistributable required).
- **`Window-Weave-0.1.12-x64-portable.zip`** — Portable package containing `window-weave.exe` and documentation.
- **`Window-Weave-0.1.12-x64-Setup.exe`** — Optional Windows installer (when attached to the release).

> **Tip for elevated apps (`v2rayN`, `Proxifier`, `Termifai`, etc.):**  
> Because of Windows **UIPI** security isolation, an unelevated tab manager cannot move, resize, or minimize Administrator windows. If any grouped app runs as Administrator, click **Restart as Administrator** inside **General → Startup and tray** (or from the banner inside **Edit members**).

---

## CLI Options

```text
window-weave.exe [--portable] [--config FILE] [--background] [--relaunch]
```

- `--portable` — Store `window-weave.json` next to `window-weave.exe`.
- `--config FILE` — Use a custom settings JSON path.
- `--background` — Start silently in the system tray.
- `--relaunch` — Wait briefly for a previous instance to exit before acquiring the single-instance lock.

---

## Building from Source

Requires **Rust 1.88+** and **Windows SDK** (`rc.exe` for embedding resources/icons).

```powershell
# Run unit tests
cargo test --manifest-path app\Cargo.toml --locked

# Build static Release executable
cargo build --manifest-path app\Cargo.toml --release --locked --target x86_64-pc-windows-msvc
```

The compiled executable is created at:

```text
app\target\x86_64-pc-windows-msvc\release\window-weave.exe
```

GitHub Actions automatically tests, compiles, and attaches `window-weave.exe` and `Window-Weave-<version>-x64-portable.zip` whenever a `v*` tag is pushed.

---

## Tech Stack

- **Language:** Rust (2021 edition, static CRT)
- **UI:** `eframe` / `egui` `0.31.1` (`glow` backend)
- **Platform:** `windows-sys` `0.59` (Win32, DWM, GDI RTL shaping, UIA/WinEvent, Shell, Security)
- **Embedded Font:** Vazirmatn (`app/assets/Vazirmatn-OFL.txt`, SIL OFL 1.1)

---

*Allahoma Ajjel Levaliyek Alfaraj*
