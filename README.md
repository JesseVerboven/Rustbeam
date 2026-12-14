# Rustbeam

**Forged for speed.** A keyboard launcher for Windows 11, written in Rust.

Press **Alt+Space** anywhere, type a few letters, hit Enter.

## Features

- **Frosted glass window** using Windows 11's acrylic blur, with rounded corners and dark mode.
- **Fuzzy search** over every app in your Start Menu: `vsc` finds Visual Studio Code, `disco` finds Discord.
- **Real app icons**, loaded in the background so the window opens instantly.
- **Favorites** (`Ctrl+F` on any app) and **Recent** apps, kept between runs in `%APPDATA%\Rustbeam`.
- **Switches instead of relaunching**: if the app already has a window open, Enter brings it to the front.
- **Web search fallback**: "Search Google for …" at the bottom of every search.
- Keyboard first: `↑` `↓` to move, `Enter` to open, `Esc` to close.

## Build and run

You need [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```powershell
cargo run --release
```

Nothing shows at first: press **Alt+Space**. To stop it:

```powershell
Stop-Process -Name rustbeam
```

If another app already owns Alt+Space (PowerToys Run does by default), Rustbeam tells you and exits.
To use a different shortcut, change `HOTKEY` at the top of `src/main.rs`.

## Brand

Name, logo and colours are described in [brand/BRAND.md](brand/BRAND.md).
