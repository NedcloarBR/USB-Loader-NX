## What this changes

<!-- What the change does and why. Link the issue it closes: "Closes #123". -->

## How it was tested

<!-- Console, firmware, emuMMC or sysMMC, the games and drives used. Code that runs on the console has to be tested on one.
For the Desktop Manager: the system (Windows, Linux, macOS), the drives and the dumps used. -->

- Console / system:
- Firmware:
- Tested:

## Checklist

- [ ] Commits follow [Conventional Commits](https://www.conventionalcommits.org) (`feat(manager): ...`, `fix(usbl): ...`; the Desktop Manager uses `desktop`: `feat(desktop): ...`)
- [ ] Builds with `scripts/build.sh` (`atmosphere`, `manager`, or both)
- [ ] Desktop Manager (`desktop-manager/`): `yarn biome ci`, `yarn tsc --noEmit`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass
- [ ] Changes to Atmosphère itself (`atmosphere/`) are separate commits for the `atmosphere` branch
- [ ] Code is my own or GPLv2-compatible, and nothing is copied from closed-source projects
- [ ] README, `manager/README.md`, `desktop-manager/README.md` or `TODO.md` updated when the behaviour or an option changed
- [ ] No `prod.keys`, title keys or game files in the change, its tests or its screenshots
- [ ] Anything that writes to the system (ncm, ns, es, saves, settings) or adds a service is described above
