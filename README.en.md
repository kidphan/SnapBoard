# SnapBoard

[Tiếng Việt](README.md) | **English**

A Windows app that takes screenshots, lets you annotate them, and remembers what you copy. It is written in Rust and talks to Win32 directly, so it is a single exe of about 4.5 MB that uses a few MB of RAM.

The app's interface is in Vietnamese only for now. The labels you need are given in brackets below.

## Install

1. Download `SnapBoard_…_win_x64.zip` from [Releases](https://github.com/kidphan/SnapBoard/releases/latest).
2. Unzip it into a permanent folder and open `snapboard.exe`. Nothing else to install.

The exe is not code-signed, so Windows may show "Windows protected your PC" the first time. To run it anyway, choose More info > Run anyway. A SHA-256 checksum for the download is next to the zip.

Tested on Windows 11, not on Windows 10.

### Build from source

1. Install [Rust](https://rustup.rs) and a MinGW-w64 toolchain with `gcc` and `windres` on your `PATH`, for example `winget install BrechtSanders.WinLibs.POSIX.UCRT`.
2. Get the source, then run `powershell -ExecutionPolicy Bypass -File scripts/dong_goi.ps1`.

The script puts the app in `dist\SnapBoard` and creates a `SnapBoard.lnk` shortcut in the project root.

## Use

Open `snapboard.exe` (or `SnapBoard.lnk` if you built it yourself). The app sits in the system tray next to the clock.

| Keys | Action |
| --- | --- |
| `PrtSc` | Drag to select an area. The screenshot is saved as soon as you release the mouse |
| `Ctrl + PrtSc` | Capture the whole screen |
| ``Ctrl + ` `` | Open the quick picker: Clipboard, Pinned snippets (Cụm ghim), Screenshots (Ảnh chụp) |

You can change all three in Settings (Cài đặt).

**The PrtSc key:** Windows 11 gives this key to Snipping Tool by default. Go to Settings > Accessibility > Keyboard and turn off "Use the Print screen key to open…". SnapBoard's Settings window has a button that takes you there.

**While annotating:** `A` arrow, `R` rectangle, `T` text, `N` step number, `B` blur, `V` select and move. `Ctrl+Z` / `Ctrl+Y` undo and redo. `Enter` copies the image and closes. `Esc` closes; the image stays saved.

**In the quick picker:** type to search (Vietnamese accents are optional), `Enter` pastes into the app you were using, `Shift+Enter` pastes as plain text, `Ctrl+1`…`9` pastes by number, `Tab` switches tabs, `Ctrl+P` pins an item as a snippet, `Ctrl+E` edits, `Delete` deletes.

## Where your data lives

| What | Stored in | Goes to Google Drive |
| --- | --- | --- |
| Screenshots | `Pictures\SnapBoard` (can be changed) | Yes |
| Pinned snippets, shortcut settings | `%LOCALAPPDATA%\SnapBoard` | Yes |
| Clipboard history | `%LOCALAPPDATA%\SnapBoard` | No |
| Originals from before blurring, editable annotations | `%LOCALAPPDATA%\SnapBoard\goc` and `kho.db` | No |

SnapBoard never signs in to Google. It writes to the folder that Google Drive for desktop already syncs, so it uses whichever account is signed in there. To share data with another PC, install Google Drive on it, sign in with the same account and open SnapBoard. If the same item was edited on two PCs, the latest edit wins. Deleting on one PC also deletes on the other, by way of the Recycle Bin.

Clipboard content that a password manager marks as private is skipped.

## Develop

You need the tools from "Build from source" (`rust-toolchain.toml` pins the GNU Rust toolchain and rustup downloads it for you), plus Python 3.11 or later for the end-to-end checks (no extra packages).

```powershell
cargo test --workspace                                   # core and app tests
powershell -ExecutionPolicy Bypass -File scripts/dong_goi.ps1   # build into dist\SnapBoard, create the shortcut
python scripts/kiem/luong_chinh.py target/release/snapboard.exe <temp_folder>
python scripts/kiem/man_phu.py target/release/snapboard.exe <temp_folder>
python scripts/kiem/do_bo_nho.py target/release/snapboard.exe <temp_folder>
python scripts/phat_hanh.py                              # create the release zip in dist\phat_hanh
```

The three in `scripts/kiem` open the real app and send fake key presses and mouse moves to your screen. Each takes 15 to 30 seconds. Run them one at a time and leave the PC alone while they run. Test data stays in the temporary folder. If your own SnapBoard is running, a few lines of test text will end up in its clipboard history, so exit it first.

| Path | Contents |
| --- | --- |
| `crates/snapboard_core` | SQLite store, compressed tile frames, PNG, sync, settings. Knows nothing about Win32 |
| `app/src/capture.rs`, `board.rs`, `settings_window.rs` | The three windows: capture and annotate, quick picker, settings |
| `app/src/shell.rs`, `win.rs` | Message loop, hotkeys and tray; capture, clipboard, paste and Google Drive lookup |
| `app/src/state.rs` | App logic, independent of windows |
| `app/src/ui.rs`, `canvas.rs`, `marks.rs` | Controls, drawing, annotations |

Two rules to keep when you change the code:

- **Memory:** about 1.5 MB of private RAM right after launch, 2.5 to 4 MB when idle after use. Never keep a full-screen image uncompressed; use `TileFrame`. Run `do_bo_nho.py` again after any large change.
- **Privacy:** clipboard history, unblurred originals and editable annotations must never reach Google Drive.

## Contribute

Everyone is welcome to use, change and build on SnapBoard. Open an issue for bugs and ideas, or send a pull request. English and Vietnamese are both fine. `CLAUDE.md` has more detail on the architecture and known pitfalls, and `plans/lo_trinh.md` lists open work; both are in Vietnamese.

## License

[MIT](LICENSE). The bundled Rust libraries keep their own licenses (MIT, Apache-2.0, BSD, Zlib, Unicode-3.0). The release zip includes their copyright notices (`THIRD_PARTY_LICENSES.txt`); include them too if you distribute your own build.
