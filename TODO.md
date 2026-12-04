# TODO

What is planned for USB Loader NX, roughly in the order it will be worked on. Done items move to the release notes.

## Manager

- [ ] Reset the launch required version of a game whose update is gone (as DBI's "Reset required version" does): first only copy the candidate system saves (0x8000000000000180, 0x8000000000000045) to the SD before and after DBI's reset to learn what changes; then a risky, emuMMC-only option with backup, double confirmation and reboot

## Desktop Manager

USB Loader NX Desktop Manager, in [`desktop-manager/`](desktop-manager/README.md) (Tauri 2: Rust and TypeScript). It already keeps a library of the dumps on the PC with GameTDB covers, transfers them to one or more drives (with their covers, which the Manager shows from the drive, compressing on the way if wanted, solid NSZ/XCZ made ready for the console), converts them on the PC (compress, decompress, solid to block) and deletes games from a drive; it ships in each release for Windows (portable and installers), Linux and macOS.

- [ ] Prepare an external drive: say whether the console can use it (exFAT or FAT32, a partition the module reads, free space) and why not, offer to format it as exFAT when it cannot, and create `usbloadernx/games` and `usbloadernx/usb`
- [ ] Find and fix fragmented files (copy them back contiguous)
- [ ] Install to the drive (the format the console reads with "Install to USB")
- [ ] Log analyzer: open `usbloadernx/logs/usbloadernx.log` and `manager.log` (from the SD card or a file a player sent) and explain them in plain words: each drive and its games, files left out and why (solid NSZ/XCZ, folders too deep, a copy installed on the SD card or the console), registration failures, read errors and drives that stop answering (with what to try, such as a drive going into standby), how long indexing, registration and the Manager's loads took, and the crashes in `atmosphere/fatal_errors/`; with a button to fix what the Desktop Manager can (convert solid files, move files up) and a summary to paste in an issue
- [ ] Verify a dump: check every NCA's hashes (header signature, hash layers) and, for compressed data, that each block decompresses (NSZ/XCZ blocks and the LZ4 blocks of newer games), so a damaged dump is told apart from a problem on the console
- [ ] Sign the Windows builds (portable, installer and MSI), for example with SignPath's free plan for open source, so SmartScreen stops warning on the first run
- [ ] Theme editor: build a Manager theme on the PC (colors, layout by dragging, images, sounds) with a live preview of the Manager's screens, and export it to the drive or SD card

## Storage

- [ ] Install to USB: copy NSP/XCI content to the drive (needs write support in FatFs)
- [ ] Homebrew writing to the drive's `usbloadernx/usb/`: creating folders first (some homebrew create their own folders inside the one they are pointed at), then files; needs write support in FatFs and a safe way to unplug
- [ ] Move installed games, with their update and DLC, between the USB drive, the SD card and the console's storage (the emuMMC's when one is active), from the Manager, like the console's own "Move data"
- [ ] Play from the SD card without installing, with an SD badge on the icon

## Network

Play games from a PC or NAS on the local network, like Open PS2 Loader does over SMB on the PS2.

- [ ] Read dumps from an SMB share (`usbloadernx/games` on a PC or NAS), read-only, listed alongside the USB drives
- [ ] Network sources in `config.ini` (host, share, user), set up from the Manager
- [ ] A share behaves like one more drive: a game's update and DLC must be on the same share, and its games are hidden or shown like an unplugged drive's
- [ ] Read-ahead cache tuned for the dock's Ethernet port and for Wi-Fi, with a warning when the link is too slow for a game
- [ ] Desktop Manager as a ready-made server: share a folder with one click instead of setting up SMB

## Performance

Measured before and after each change: the same game from USB and installed on the SD card (time to the title screen, loading a level).

- [ ] One lock per drive (and one for the index) instead of a single lock for everything; measured at 0 ms of waiting with one drive, so only worth it once two drives are read at the same time
- [ ] Read-ahead cache for sequential reads; not needed while the drive is the limit, to measure again with a faster drive (a flash drive answers 27 KB per USB command in about 2 ms, so fewer and larger reads may help even there)

## Testing

- [ ] Hard drives with their own supply or on a powered hub (a 2.5" drive powered by the console works): spinning up again after sleep, and a large library in the Manager
- [ ] Open a drive plugged in while another is still being registered on HOME, instead of waiting for it
- [ ] DLC larger than cosmetics (new levels or modes)

## Repository

- [ ] Compiler cache (ccache) for the Atmosphère build, the 18 of the 23 minutes
- [ ] Workflow that opens a pull request when a new Atmosphère release rebases cleanly, and an issue when it does not
