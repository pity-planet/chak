<p><img src="docs/yhk-wild.svg" alt="yhk.wild" width="260"></p>

# .wildchak

**Slide Over, trackpad gestures and everyday desktop tools in one small app.**

*Chak* (착, say "chahk") is the Korean sound of something snapping right into place. That is how windows and panels here are meant to feel: they come in from the edge, and they go back the same way.

[한국어](README.ko.md)

> **Status: early.** Chak runs on macOS (Apple Silicon, macOS 13 or later, not notarized) and on Windows 11 (test version, not signed). **[Download for Windows](https://github.com/pity-planet/chak/releases/tag/v0.6.0-windows.1)**. On Windows it is used every day on one PC so far. See [Platform support](#platform-support).

<!-- TODO: a 10-second recording of the real app: a window sliding in, then out. -->

## What it does

**Slide Over for real windows**
- Put any app window beside your work, call it in from the edge, and push it back out.
- It follows you across desktops. Over a full-screen app, macOS blocks other apps' windows, so Chak shows a live view of the window and passes your clicks and keys on to it.
- With only a mouse, use the handle on the card: put away, next app, wider, back to a normal window.

**Trackpad and mouse**
- Swipe in from the side of the trackpad to open Slide Over. Swipe the other way to put it back.
- Double-tap or hold a corner of the pad, or slide along its edge for volume and brightness. (Off by default.)
- Push the pointer against a screen edge to open a panel. A second push is needed, so it does not open by accident.
- Hold the right button for a ring of actions. Files, selected text and empty space each get their own.

**Panel, dial and Dock**
- *Today*: timer, tasks, calendar, notes, habits and music as cards you use in place. Type "tomorrow 3pm meeting" in Korean on one line and it becomes an event.
- A dial for volume, brightness, timer, tracks and desktops.
- An optional Dock with widgets, and tools for tidying the macOS menu bar.

**Tools**
- Search for apps, windows and files. Window layouts by shortcut.
- Screenshots with markup and text extraction.
- Convert images, video, audio and PDFs. The original file is never changed.
- Clipboard history, projects, folder rules, and a usage meter for Claude Code and Codex.
- A desktop background that follows the music you play, and a day-by-day archive of what you heard.

Each function has its own switch. What you turn off does not run.

## Only on Windows

- **Your iPhone on the PC** (iOS 27): its screen in Slide Over, used with mouse, trackpad and keyboard. Copy and paste both ways, drag files in and out. Paired once by cable, wireless after that. Nothing to install on the iPhone.
- **AirDrop** (experimental): send to and receive from an iPhone while the internet goes on. For now only with an Intel BE201 Wi-Fi card. Switching it on interrupts the internet for 10 to 20 seconds.

## Platform support

| | macOS (Apple Silicon) | Windows 11 | Linux |
|---|---|---|---|
| State | Works, in daily use | Test version, in daily use on one PC | Not started |
| Installer | `.dmg`, not notarized | [`.exe`, not signed](https://github.com/pity-planet/chak/releases/tag/v0.6.0-windows.1) | None |
| Missing | iPhone and AirDrop below are part of macOS already | Tested on one PC only; AirDrop needs an Intel BE201 card | Everything |

Also untested on macOS: more than one display, a full pass with VoiceOver, and some of the trackpad gestures with real fingers. Item by item: [IMPLEMENTATION_STATUS.md](IMPLEMENTATION_STATUS.md) (Korean).

The interface is in Korean only for now. Help with translation is welcome.

## Install (Windows)

1. Download `Chak-0.6.0-setup.exe` from [Releases](https://github.com/pity-planet/chak/releases/tag/v0.6.0-windows.1).
2. Windows warns because the app is not signed: choose **More info > Run anyway**.
3. For the iPhone or AirDrop, open **Settings > iPhone** (아이폰) in Chak and follow the steps there.

## Install (macOS)

1. Download the `.dmg` from Releases and drag Chak to Applications.
2. macOS blocks the first launch because the app is not notarized. Open **System Settings > Privacy & Security** and choose **Open Anyway**.
3. Turn on the functions you want, then grant only the permissions they need.

| Permission | Needed for |
|---|---|
| Accessibility | Moving windows, trackpad gestures, volume and brightness keys |
| Screen Recording | Screenshots, Slide Over above full-screen apps, menu bar colors |
| Automation | Music controls |

Quit Chak **before** you take its Accessibility permission away. Removing it while the app is running can freeze mouse and keyboard input.

## Shortcuts

| Keys | |
|---|---|
| `⌃⇧Space` | Search |
| `⌥⇧O` / `⌥⇧A` | Show or hide Slide Over / put the current app in it |
| `⌥⇧P` / `⌥⇧T` | Side panel / Today |
| `⌥⇧S` | Screenshot |
| `⌥⇧K` / `⌥⇧W` | Dial / ring |
| `F1` (`fn F1` on a MacBook) | Actions for what is selected, or search |

All of them can be changed or removed in Settings.

## Privacy

There is no account, no server of ours and no analytics. Settings and history stay in a SQLite file on your computer. Functions that use the network (weather, Claude document reading, the phone remote) start switched off. Details: [docs/PRIVACY.md](docs/PRIVACY.md) (Korean).

## Build from source

You need Rust 1.100 and Node.js 26. macOS also needs the Xcode command line tools, Windows the Visual Studio C++ Build Tools.

```sh
cd apps/desktop-ui && npm ci
cd ../desktop-host && ../desktop-ui/node_modules/.bin/tauri build
```

Chak is written in Rust with Tauri 2, native code for each OS, and Svelte 5 for the interface. The app is about 15 MB. On an M1 with macOS 15.7, version 0.2 used 11 MB of memory while idle and 64 MB after its panel had been opened. There is no bundled browser.

On macOS some functions rely on private system frameworks, such as raw trackpad input. A macOS update can break them, and the app cannot go on the Mac App Store.

## Contributing

The most useful thing right now is someone with a Windows 11 PC: build it, run it, and open an issue with what happens. Start with [docs/WINDOWS.md](docs/WINDOWS.md) (Korean). Layout:

| Path | |
|---|---|
| `crates/core` | Commands and types shared by every OS |
| `crates/platform-macos`, `crates/platform-windows` | Native code |
| `crates/modules` | Functions that do not depend on the OS |
| `apps/desktop-host`, `apps/desktop-ui` | The Tauri app and its interface |

## License

[GPL-3.0-or-later](LICENSE). You may use, change and share Chak. If you distribute a changed version, you must share its source under the same license.

Windows 설치 파일은 `./scripts/release-win.ps1 -Parts DIR -Target BUILD_DIR`로 만들며, 설치 안내는 `dist-win/RELEASE.md`에 있습니다.
