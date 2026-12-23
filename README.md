# RustKey

Press a key in one window and have it pressed in the others too. RustKey is a small keyboard
broadcaster for Windows and Linux that stays on top of your games.

![The RustKey bar above its setup panel](docs/screenshot.png)

- Tick the running windows that should share your key presses.
- Pick exactly which keys are copied on an on-screen keyboard.
- Start and stop with your own hotkeys, or with the bar that floats above the game.
- Keep several profiles, each with its own keys and hotkey.
- About 1 MB, no runtime to install, and no work done while you are not typing.

RustKey is a from-scratch Rust version of [TopKey](https://github.com/alice-cash/TopKey) by Alice Cash.

## Install

Download from the [latest release](https://github.com/UNN-Devotek/RustKey/releases/latest).

**Windows 10 and 11 (64-bit):** run `RustKey-<version>-windows-x64-setup.exe`. It installs for your user
only and needs no administrator rights. The installer is not code-signed, so SmartScreen may warn you:
choose *More info*, then *Run anyway*.

**Linux (x86-64):** make the AppImage executable and run it.

```sh
chmod +x RustKey-*-x86_64.AppImage
./RustKey-*-x86_64.AppImage
```

`SHA256SUMS` on the release page lists the checksums.

## Use

1. Start your games, then RustKey. Tick two or more windows in the list on the left.
2. Under **Copied keys**, click the keys that should be copied. Orange keys are on.
3. Press **Start copying**, or `Left Ctrl`+`F9`. Keys you press in one ticked window now also go to the
   other ticked windows. Keys pressed anywhere else are left alone.
4. Press `Left Ctrl`+`F10` to stop.

To change a hotkey, open the **Start**, **Stop** or **Profile** tab and press the keys you want. Give Start
and Stop the same keys to make one toggle. A profile's hotkey switches to that profile.

**Setup** on the bar shows or hides the panel. Drag the bar to move it. Clicking it does not take focus
away from the game.

Settings are saved in `%APPDATA%\RustKey\config.json` on Windows and `~/.config/rustkey/config.json` on
Linux.

## Before you use it in a game

Many online games forbid copying input to several clients and ban accounts for it. World of Warcraft is one.
Check the rules of your game first. RustKey does not hide itself.

## Limits

- Only the keyboard is copied, not the mouse.
- Copies are sent as window messages. Games that read the keyboard only through Raw Input or DirectInput
  ignore them.
- The bar shows above borderless and windowed games. Exclusive full screen hides it; hotkeys still work.
- A game that locks the mouse pointer also locks it away from the bar. Use the hotkeys there.
- Windows: if a game runs as administrator, RustKey has to as well.
- Linux: RustKey works with X11 windows, including those on a Wayland desktop through XWayland. That covers
  Wine and Proton games by default. Native Wayland windows cannot be listed or controlled, and hotkeys do
  not work while one has focus.

## How it works

On Windows, a low-level keyboard hook sees each key press and `PostMessage` delivers it to the other windows.

On Linux, XInput2 raw events report the keys. Native X11 windows get synthetic key events. Wine and Proton
ignore those unless the window has focus, so RustKey starts a 2.5 KB helper inside the game's own Wine prefix,
which posts the same messages as on Windows. It exits when RustKey does.

## Build

You need [Rust](https://rustup.rs). The toolchain and targets are picked up from `rust-toolchain.toml`.

```sh
cargo build --release
cargo test
```

`tests/` holds end-to-end tests that drive the real program, and `packaging/` builds the AppImage and the
installer. Pushing a tag like `v1.2.3` publishes a release.

## Licence

[MIT](LICENSE). The bundled [Inter](https://rsms.me/inter/) font is under the
[SIL Open Font License](assets/Inter-LICENSE.txt).
