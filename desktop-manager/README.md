# USB Loader NX Desktop Manager

The computer side of [USB Loader NX](../README.md), for Windows, Linux and macOS: your dumps' library on the PC, the console's drives side by side, transfers between them and conversions, in the spirit of Wii Backup Manager. Tauri 2, with the reading and writing in Rust and the window in TypeScript (React).

## What it does

| | |
|---|---|
| **PC library** | The folders you add (and the output folder), read from the dumps themselves: name and icon in the app's language, version, update and DLC (also in separate files), format, size, GameTDB covers and details; a game with several copies shows the best one. Warns about what the console cannot open (an NSZ or XCZ in solid mode), an update or DLC without its game and files that could not be read |
| **Drives** | Only external ones (USB, card readers), one tab each: letter or name, file system, partition style, space; the games in `usbloadernx/games/` with the same details; **On drives** column in the library |
| **Transfer** | Checked games to any drive, each to a folder with its name, `usbloadernx/games/<game name>/` (base, update and DLC together, no other subfolders), after checking the file system, space and FAT32's 4 GB limit. Their covers go first, to `usbloadernx/arts/` (FORMATS.md), downloaded from GameTDB if missing. A solid NSZ/XCZ is made ready for the console on the way; with **Compress while transferring**, NSP and XCI go as NSZ and XCZ (Fast or Maximum). Conversions are made on the PC first, then copied, and everything is written contiguous and checked |
| **Convert on the PC** | Into an output folder: compress (NSP → NSZ, XCI → XCZ, block mode), decompress (NSZ → NSP, XCZ → XCI, byte for byte the original) or make a solid file ready for the console; each result is read back and checked. Compressing needs the keys; the rest does not |
| **Queue** | One job at a time, with a bar per step (covers, converting, checking, writing to the drive), the step's speed and time left, a stopwatch, and what each step took at the end; Cancel deletes the half-written file |
| **Drive tools** | Delete games (with their art) and write the missing art to a drive |
| **About** | Version, links, credits and license |

Only headers, the content meta and the control data are read to list games, a few KB to a few MB each. Texts are in English and Brazilian Portuguese.

## Keys

The dumps are encrypted with the console's keys, so the app needs your `prod.keys`, dumped from your own console with Lockpick_RCM. It uses the file you choose; else a `prod.keys` next to the program (handy for the Windows portable copy); else `~/.switch/prod.keys` (`%USERPROFILE%\.switch\prod.keys` on Windows, where nsz and other tools look too). The keys are read on this computer only: they are not bundled with the app, sent anywhere or written to a log. The app needs `header_key`, `key_area_key_application_XX` and `titlekek_XX`.

## Running and building

Requires Node.js 22 with Corepack (Yarn 4) and Rust; on Linux, the WebKitGTK 4.1 development packages ([Tauri's prerequisites](https://v2.tauri.app/start/prerequisites/)).

```sh
cd desktop-manager
yarn install
yarn tauri dev       # the app, reloading as the code changes
yarn tauri build     # installers in target/release/bundle/
yarn check           # Biome and TypeScript
cargo test --workspace
```

Tests with real dumps (never committed): `USBL_TEST_DUMPS=<folder> cargo test -p switch-content -- --ignored --nocapture`.

### Windows from Linux or WSL

A single `.exe` with nothing beside it (WebView2's loader and the C runtime inside), built with the MSVC target through [cargo-xwin](https://github.com/rust-cross/cargo-xwin), which downloads Microsoft's CRT and SDK libraries into its own cache:

```sh
sudo apt-get install clang lld llvm
ln -s "$(command -v clang)" ~/.local/bin/clang-cl   # cargo-xwin calls clang-cl
rustup target add x86_64-pc-windows-msvc
cargo install cargo-xwin --locked
yarn tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --no-bundle
# target/x86_64-pc-windows-msvc/release/usb-loader-nx-desktop-manager.exe
```

The portable copy keeps the files it prepares before a transfer in `usbloadernx-temp\` next to it.

## Releases

The Desktop Manager ships in the same release as the console package, with the same version: `scripts/release.sh <version>` (see the main README) tags `v<version>`, and the *Release* workflow builds the Desktop Manager with that version (whatever `Cargo.toml` and `package.json` say) on Windows, Linux (Ubuntu 22.04, so the packages also run on older distributions) and macOS, and adds to the release:

| System | File |
|---|---|
| Windows | `usb-loader-nx-desktop-manager-<version>-windows-x64-portable.exe`, `…-windows-x64-setup.exe` (NSIS), `…-windows-x64.msi` |
| Linux | `…-linux-amd64.deb`, `…-linux-amd64.AppImage` |
| macOS | `…-macos-universal.dmg` (Intel and Apple silicon) |

The release notes link each file and have a section for each component: commits with the `desktop` scope (`feat(desktop): …`) go under *Desktop Manager*, the rest under *Console*. The apps are not signed yet.

## Layout

| Path | What it is |
|---|---|
| `crates/switch-content/` | Reads and writes the dumps, no Tauri in it: keys, PFS0/HFS0/XCI, NCA, NCZ (block and solid), CNMT, RomFS, NACP, the GameTDB index; `scan` groups games, updates and DLC; `convert` compresses, decompresses and makes solid files block, checking each result |
| `src-tauri/` | The app: drives (`drives.rs`, external ones per system), transfer plans (`transfer.rs`), the job queue (`jobs.rs`), GameTDB art (`art.rs`), settings and the commands the window calls (`commands.rs`) |
| `src/` | The window (React): library and drive tabs, dialogs, the queue bar; texts in `src/i18n/*.json` |

Settings (`settings.json`: the `prod.keys` path, the language, the library's folders and the output folder) are in the app's config folder; icons and downloaded art in its cache folder, which can be deleted at any time. Files prepared for a transfer go to a temporary folder (next to the program for the Windows portable copy), emptied when the app opens.
