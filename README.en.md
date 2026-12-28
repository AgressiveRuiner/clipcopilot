<div align="center">

# ClipCopilot

[Русский](README.md) · **English** · [Română](README.ro.md)

**Clipboard history on Win+V: search, images, translation through TextCopilot and a phone tab**

![Windows 11](https://img.shields.io/badge/Windows-11-0078D4)
[![Build and tests](https://github.com/AgressiveRuiner/clipcopilot/actions/workflows/ci.yml/badge.svg)](https://github.com/AgressiveRuiner/clipcopilot/actions/workflows/ci.yml)
![Rust 1.95+](https://img.shields.io/badge/Rust-1.95%2B-B7410E)
[![MIT license](https://img.shields.io/badge/License-MIT-green)](LICENSE)

**[Download clipcopilot.exe](https://github.com/AgressiveRuiner/clipcopilot/releases/latest)**

<img src="docs/en/journal.png" width="270" alt="History: texts, a link and an image, with the Layout and Translate buttons at the bottom">
<img src="docs/en/translate.png" width="270" alt="An English text translated into Russian and Romanian">
<img src="docs/en/phone.png" width="270" alt="The Phone tab with received texts">

</div>

Press `Win+V`, start typing, press `Enter`: the item is pasted where the cursor was.

- **Remembers more.** 200 items instead of 25: formatted text, images, files. You can see where each was copied from.
- **Searches right away.** Just type, no need to click the search box.
- **Fixes the keyboard layout.** “Ghbdtn” becomes “Привет” without the internet.
- **Corrects and translates.** [TextCopilot](https://github.com/AgressiveRuiner/textcopilot/blob/main/README.en.md) buttons: Russian and Romanian are corrected, English is translated into both.
- **Shared clipboard with iPhone and Android.** A separate tab, over your home Wi-Fi and without the cloud.
- **Protects private things.** Passwords from password managers are not remembered, pinned items are stored encrypted.

**Contents:** [Installation](#installation) · [Language](#language) · [Keys](#keys) · [TextCopilot](#textcopilot) · [Phone](#phone) · [WinRust](#winrust) · [Privacy](#privacy) · [Limitations](#limitations)

## Installation

1. Download `clipcopilot.exe` from the [latest release](https://github.com/AgressiveRuiner/clipcopilot/releases/latest) and put it in a permanent folder, for example `%LOCALAPPDATA%\Programs\ClipCopilot`.
2. Run it. The program is not signed, so SmartScreen will warn you: “More info” → “Run anyway”.
3. Right-click the icon near the clock and turn on autostart.

Administrator rights are not needed. The built-in Windows history is not removed: exit ClipCopilot and `Win+V` opens it again.

<details>
<summary>Build it yourself</summary>

You need [Rust](https://rustup.rs) 1.95 or newer and the C++ build tools from Visual Studio Build Tools.

```powershell
git clone https://github.com/AgressiveRuiner/clipcopilot
cd clipcopilot
cargo test
cargo build --release   # target\release\clipcopilot.exe
```

`cargo test --test e2e -- --ignored` checks the whole program: it presses `Win+V` and pastes text by itself. Do not touch the mouse and keyboard meanwhile.

</details>

## Language

The window, menu and messages are in English, Russian or Romanian. By default the program follows the language of Windows; for any other language it uses English. To choose one yourself, set `language = "en"` (or `"ru"`, `"ro"`) in `config.toml`: the window changes within a couple of seconds.

The phone setup page opens in the language of the phone, so that the action names match what you see. Translation still works only from English into Russian and Romanian.

## Look

The colours come from the [“Clay” theme](https://github.com/AgressiveRuiner/winrust-clay): a dark grey background and a terracotta accent. When Windows apps are set to light, the window is light too.

## Keys

| Key | Action |
|---|---|
| `Win+V` | open or close the history |
| `Enter` or click | paste |
| `Shift+Enter` | paste without formatting |
| `Ctrl+1` … `Ctrl+9` | paste an item by number |
| letters | search by text, file names and programs |
| `Ctrl+P` | pin or unpin |
| `Ctrl+Shift+P` | show pinned items only |
| `Delete` | delete the item |
| `Ctrl+L` | the text in the other keyboard layout (English and Russian) |
| `Ctrl+T` | correct or translate through TextCopilot |
| `Tab` | the Computer or Phone tab |
| `Esc` | back, clear the search, close |

Settings are in `%APPDATA%\ClipCopilot\config.toml`; you can open them from the menu near the clock. All fields are described in the [example](config.example.en.toml).

## TextCopilot

ClipCopilot uses the [TextCopilot](https://github.com/AgressiveRuiner/textcopilot/blob/main/README.en.md) engine: the same style profile, model and two-language rule. TextCopilot itself does not have to be running.

- `Ctrl+T` shows the result but pastes nothing until you press `Enter`.
- Correction and translation need [access to the Claude API](https://github.com/AgressiveRuiner/textcopilot/blob/main/README.en.md#api-access). Changing the layout works without it.
- If TextCopilot is running, the temporary copies it makes on `Ctrl+Shift+Y` do not get into the history.

## Phone

Phones do not let programs watch the clipboard in the background, so sharing is started by a shortcut: one sends text to the computer, the other takes text from it.

1. Open the history, go to the Phone tab and press “Turn on phone sharing”. If Windows asks about network access, allow it for private networks.
2. Point the phone’s camera at the QR code. A page opens with the steps for your phone.

**iPhone.** You create two shortcuts by hand in the Shortcuts app; the page shows every step. A double and a triple tap on the back of the phone are a handy way to run them.

**Android.** You need [HTTP Shortcuts](https://github.com/Waboodoo/HTTP-Shortcuts), a free open-source app. There is nothing to create: a button on the page adds the shortcuts. Run them from the home screen or quick settings; text can also be sent through Share.

The page does not load? Check that the phone is on the same Wi-Fi and not on a guest network, that its VPN is off and that Windows allows ClipCopilot on private networks.

What comes from the phone appears only in its own tab. The phone gets the latest text copied on the computer. Only text is supported for now, up to 1 MB. You can connect several phones; they share one tab.

## WinRust

ClipCopilot works together with [WinRust](https://github.com/HuhDept/WinRust). WinRust has its own clipboard panel, which can take `Win+V` when Windows Explorer is turned off. If it opens instead of ClipCopilot, turn off the clipboard history shortcut in the WinRust hotkey settings.

## Privacy

- The history is kept in memory. Only pinned items are written to disk, or the whole history with `keep_after_restart = true`. The file is encrypted for your Windows account (DPAPI).
- What programs mark as private is not remembered, nor is anything from `excluded_processes`.
- Text goes to the internet only when you press `Ctrl+T`: to the Claude API, together with your style rules.
- Phone sharing is off until you turn it on. Access is protected by a random key, and requests from outside the local network are rejected. The connection is not encrypted (HTTP), so turn sharing off on someone else’s Wi-Fi: the button under the QR code does it, and the old key stops working.
- The keyboard hook is needed for `Win+V`: Windows does not give this shortcut away otherwise. It only compares the key code and records nothing. All of its code is in [`src/hook.rs`](src/hook.rs).

## Limitations

Automated tests pass on Windows, but the shortcuts have not yet been checked on a real iPhone or Android phone, and correction and translation were checked with an imitation of the Claude API.

- In windows run as administrator, `Win+V` opens the built-in history: Windows does not show key presses in such windows to ordinary programs.
- In browsers and Electron apps the history opens at the mouse, not at the text cursor.
- The program draws its window itself, so a screen reader cannot read it.
- The computer’s address in the phone’s shortcuts may become outdated if the router gives out another IP. The setup page uses a permanent name by itself if that works in your network.

## License

[MIT](LICENSE)
