# Architecture

How the repository is organized and where changes go.

## Two branches

The repository has two branches with no history in common.

### `master`: the project

```text
.
├── atmosphere/              → submodule of this repository, branch "atmosphere"
├── src/                     our code, compiled in place by the fork's makefiles
│   ├── ams_mitm/
│   │   ├── usbl/            the module: USB storage, FatFs, NCA, XCI/NSP, registration,
│   │   │                    config, notifications, badge, and the ncm mitm (usbl/ncm/)
│   │   └── fs_mitm/         USB content in fsp-srv, and the hooks fs_mitm_service.cpp calls
│   └── loader/              usbl client inside loader
├── common/include/usbl/     usbl service wire format and the SD card paths, shared by the module and the Manager
├── usbl.mk                  adds src/ to the Atmosphère modules
├── manager/                 the Manager .nro (README.md: features, settings, files, code)
├── desktop-manager/         USB Loader NX Desktop Manager: Tauri 2 app for Windows, Linux and macOS (README.md)
│   ├── themes/              example theme and the theme format
│   └── lib/Plutonium/       → submodule (UI library)
├── config_templates/        usbloadernx.ini, shipped as usbloadernx/templates/config.ini
├── assets/                  project icon
├── tools/assets/            generators for the notification icons, the badge, the Manager icon, sounds and the example theme
├── docker/                  build image: Atmosphère's Dockerfile plus a newer libnx
├── packaging/               README.md and the games folder note inside the release zip
├── scripts/                 build-image.sh · build.sh · package.sh · release.sh · release-notes.sh · update-atmosphere.sh
├── cliff.toml               git-cliff: CHANGELOG.md and the release notes from the commit history
└── ATMOSPHERE_VERSION       upstream release the fork is based on
```

### `atmosphere`: the fork

Atmosphère's history up to `ATMOSPHERE_VERSION`, plus one commit per hook:

```text
1.12.2 ─┬─ libstratosphere(fs)   external code filesystem hook
        ├─ loader                mount the code of USB-served programs
        ├─ fs_mitm               route USB content, titlekeys and DLC to src/
        ├─ ams_mitm              run USB Loader NX as an ams.mitm module
        ├─ settings              usbloadernx system settings and config template
        └─ libstratosphere(fs)   compressed storage: fix a skipped entry when the pooled buffer is short
```

The hooks only hold the entry points: a few lines in each upstream file that call into `src/`. Everything else is in `master`.

The last commit fixes upstream code: when a compressed NCA section (LZ4, games from 20.0.0 on) is read and the pooled buffer only holds part of the blocks to read, `CompressedStorage` skipped one block at each new part, so the next blocks were decompressed from the wrong bytes (`2002-5326`). Nintendo's file system has buffers large enough never to split those reads; ams.mitm's 1 MB pool splits them as soon as a game reads its compressed RomFS from USB. Keep it when updating Atmosphère until upstream has the same fix.

## How the pieces talk

- **`ams.mitm`** hosts the module (`src/ams_mitm/usbl/`): it owns the USB drives, indexes the dumps, registers the games with `ncm` and `ns`, and serves their content through its `fsp-srv` mitm.
- **`ncm`** is intercepted by the module's own mitm (`src/ams_mitm/usbl/ncm/`): the SD card's content storage answers `Has`, `GetSizeFromContentId`, `ReadContentIdFile`, `GetRightsIdFromContentId`, `GetProgramId` and `Delete` for the games' contents on a drive (when the SD card has no file of its own for them) and passes everything else to `ncm`. It works with Atmosphère's `ncm` and Nintendo's alike.
- **`loader`** asks the module about USB-served programs through the `usbl` service (`src/loader/`).
- **The Manager** talks to the same `usbl` service. `common/include/usbl/protocol.hpp` is the single definition of its commands and structures.
- **The Desktop Manager** runs on the computer and never talks to the console: it reads the dumps with the user's `prod.keys`, and writes to the drive what the module and the Manager read (`usbloadernx/games/`, `usbloadernx/arts/`; FORMATS.md).

## Changing code

- **Our code:** edit `src/`, `common/`, `manager/` or `desktop-manager/` and commit on `master` (the Desktop Manager's commits take the `desktop` scope, so they go to its own part of the release notes).
- **A hook in an Atmosphère file:** edit it in `atmosphere/` and commit there, on the `atmosphere` branch, one commit per hook. Push that branch, then run `git add atmosphere` on `master` to record the new fork commit.
- **A new `usbl` command:** add it to `common/include/usbl/protocol.hpp` first. Commands with more than one input take a single struct, because libstratosphere lays separate arguments out sorted by alignment.
