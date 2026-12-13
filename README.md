# Geforce Now Windower

A lightweight utility for Windows 10/11 that lets you run NVIDIA GeForce NOW games in windowed mode. Written in Rust (Win32 + egui).

It runs in the background and can _automatically_ make GFN windowed as soon as your game launches. 

It’s fast, using almost no CPU and only minimal RAM—no polling; window changes are detected with `SetWinEventHook` and the hotkey is registered via `RegisterHotKey`. Idle CPU usage is effectively 0%.

This project is based on [**GeForceNowWindowMover**](https://github.com/Th3C0D3R/GeForceNowWindowMover), created by **[Th3C0D3R](https://github.com/Th3C0D3R)**. GFN Windower builds on the original project's concepts and functionality.

## Screenshots

### Main window

![GFN Windower main window](assets/screenshots/gfn-windower-main-window.jpg)

### GeForce NOW in a window

![A GeForce NOW game window next to GFN Windower](assets/screenshots/gfn-windower-windowed-game.jpg)

### System tray

![GFN Windower tray menu](assets/screenshots/gfn-windower-tray-icon.jpg)

## Download and install

### Recommended: pre-built Windows app

1. Download `gfn-windower.exe` from the **Assets** section of the [latest release](releases/latest).
2. Move the EXE to a writable folder (e.g., `C:\Tools\GFNWindower`) and launch it.

On first start, GFN Windower creates a `settings.toml` file beside the EXE. You can change settings through the app, or edit that file directly. If the EXE folder cannot be written to, Windows user settings are stored in `%LOCALAPPDATA%\GFNWindower`.

Windows 10 or Windows 11 is required.

## Features

- Resize GeForce NOW to a preset such as 720p, 1080p, or 1440p
- Choose a custom window size and position
- Toggle between windowed and fullscreen mode with a keyboard shortcut
- Automatically window GeForce NOW when it enters fullscreen when a game launches
- Run minimized in the Windows tray
- Start automatically with Windows
- Remember a movable window's last size and position
- Keep GeForce NOW on a chosen monitor

## Quick start

Start GFN Windower. In Settings, choose your window size. Then window GeForce NOW using any of these three methods:

1. **GUI button:** Click **Make Windowed** in the main window.
2. **Hotkey:** Press **Ctrl+Shift+G** to toggle between windowed and fullscreen modes. You can change this shortcut in Settings.
3. **Automatically:** Turn on **Auto** in Settings. GFN Windower will window GeForce NOW when it enters fullscreen upon game launch.

**Recommended:** Use Auto, and enable **Start with Windows** and **Start minimized to tray** in Settings. The app will be ready in the background after you sign in, without needing to open it manually each time.

## Settings

The app is designed to cover the most useful cases without extra setup.

| Setting       | What it does                                                                       |
| ------------- | ---------------------------------------------------------------------------------- |
| Fixed         | Keeps GeForce NOW at the selected size and position.                               |
| Moveable      | Adds a normal title bar and borders so you can drag and resize it.                 |
| Preset size   | Uses 720p, 1080p, 1440p, or a custom size.                                         |
| Monitor       | Uses the GeForce NOW monitor, the primary monitor, or a monitor number you choose. |
| Always on top | Keeps the windowed game above other windows.                                       |
| Auto          | Automatically windows GeForce NOW after it enters fullscreen.                      |
| Hotkey        | Changes the keyboard shortcut used to switch modes.                                |

**Recommended:** Use **Fixed** mode for the most reliable experience. **Moveable** mode can be a bit buggy. If you need to reposition the window in Fixed mode, adjust its **X** and **Y** coordinates in the GUI.

Changes made in the app are saved automatically. Settings changes may also be made in `settings.toml` while the app is running.

## If Windows or GeForce NOW shows an elevated-window warning

Some GeForce NOW processes may run with administrator privileges. Windows may prevent a normal app from moving or resizing another app running at a higher privilege level.

If GFN Windower says access is denied:

1. Close GFN Windower.
2. Start GFN Windower again as administrator.
3. Try the window controls again.

Only use administrator mode when needed.

## Troubleshooting

- **The hotkey does not work:** Another app may already use the same shortcut. Choose a different one in Settings.
- **The window is not found:** Open GeForce NOW and wait until the game window is visible, then try again.
- **The window keeps snapping back:** Try Moveable mode or turn off Always on top. A warning appears if GeForce NOW repeatedly rejects a size or position.
- **The window is too large or too small:** Check the selected preset and monitor. Moveable mode includes the title bar and border in the window layout.
- **Nothing appears after starting:** GFN Windower may be running in the tray. Click its tray icon.
- **A hard crash or power loss occurs:** GFN Windower cannot guarantee that it can restore the window during an unexpected shutdown. Relaunch GeForce NOW if needed.

## Build from source

Building is optional if you downloaded the pre-built release.

### Requirements

- Windows 10 or Windows 11
- [Rust](https://rust-lang.org/tools/install/) 1.88 or newer with the MSVC toolchain
- Visual Studio 2022 Build Tools with **Desktop development with C++**
- A Windows 10 or Windows 11 SDK

### Build the release app

1. Open **x64 Native Tools Command Prompt for VS 2022**.
2. Clone or download this repository and open a terminal in the project folder.
3. Run:

    ```powershell
    cargo build --release
    ```

4. The completed app will be at:

    ```text
    target\release\gfn-windower.exe
    ```

The release build is a standalone Windows executable. Copy it to a folder where you have write permission, then run it.

To run a debugging build with console output:

```powershell
cargo run -- --console
```

To run the available tests:

```powershell
cargo test
```

## Privacy

GFN Windower runs locally on your PC. It does not send window or settings data to a remote service.

## Acknowledgments and licensing

GFN Windower is a derivative work based on [GeForceNowWindowMover](https://github.com/Th3C0D3R/GeForceNowWindowMover) by [Th3C0D3R](https://github.com/Th3C0D3R). The original project provided the concepts and functionality for resizing and moving the GeForce NOW window that this project extends.

The original repository is licensed under the GNU General Public License v3.0. GFN Windower therefore is also licensed under **GPL-3.0-only**. See [LICENSE](LICENSE) for the complete terms.

Source code for GFN Windower is provided in this repository. Third-party notices are listed in [NOTICE](NOTICE).

This software is not affiliated with, endorsed by, or sponsored by NVIDIA or GeForce NOW.

## Contributing

Bug reports, feature requests, and pull requests are welcome. Before submitting a change:

1. Fork the repository and create a topic branch off `main`.
2. Keep changes focused and include tests or notes when behavior changes.
3. Run `cargo test` and `cargo clippy` locally.
4. Open a pull request describing what changed and why.

Issues and pull requests are handled on this repository's Issues and Pull Requests pages.
