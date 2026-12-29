# abora-installer

The installer for [Abora OS](https://github.com/AboraOS/Abora-OS), in Rust.

It has its own repo because it runs on the install media, not on an installed
system, and because it should be fixable **without a new ISO**: in Abora 5 the
live ISO checks for a signed installer update for its release when it starts,
and falls back to the installer built into the ISO.

## Today

- **`abora-installer`**: the Rust installer engine from the main repo's
  `tools/abora-installer`: the launcher, and the disk, flake and config steps
  (`abora-installer disk erase/existing/mount`).
- **`abora-installer-gui`**: the graphical installer (GTK4 + libadwaita), one
  page per question: network, disk (erase it, or reuse one partition next to
  another system), user, region, install style and NixOS release, desktop,
  graphics driver, gaming, and a review that says exactly what gets erased
  before anything does. A terminal button is on every page. If the install
  fails, the log is on screen and the answers are kept: try again, change
  something, or open the log.

The graphical installer collects the answers; the install itself is still
done by the main repo's Shell engine (`abora-installer.sh --batch FILE`), the
same one the TUI uses, whose disk steps already run through the Rust engine.
Those steps move into Rust one at a time, as `anix` did. The batch file is
written with every value single-quoted, and only after the same checks as the
TUI's.

Trying it without touching a disk:

```sh
cargo run --features gui --bin abora-installer-gui   # with these set:
ABORA_SETUP_FAKE_LSBLK=tests/fixtures/lsblk-dual-boot.json   # pretend disks (always a dry run)
ABORA_SETUP_DRY_RUN=1        # a pretend engine; =fail for one that fails
ABORA_SETUP_PAGE=review      # in a dry run, start on a page with sample answers
```

`tests/engine_reads_batch.rs` has the real Shell engine read the batch file
(loaded without running, so nothing is installed) and checks its own summary
of it. It needs an Abora-OS checkout: `ABORA_OS_DIR`, or `../Abora-OS`.

## Abora 5 plan

- **A graphical installer** (GTK4 + libadwaita) replaces the TUI.
- **Fails in pieces:** optional steps (apps, extras, dotfiles) warn and continue;
  a failed full build can fall back to a minimal system; a failed step can be
  retried without wiping the disk again; answers are kept.
- **Easy to report:** Terminal, Log and Report buttons on every screen; a report
  becomes a short code (or a QR code offline).
- **Self-updating:** signed installer fixes for each ISO release, with the
  built-in installer as the fallback.
- **Repair mode** for an installed Abora that won't boot.

The requirements for the rewrite are in [REMAKE.md](REMAKE.md).

## Building

```sh
cargo build                       # the engine; or: nix build
cargo build --features gui        # and the graphical installer (needs GTK4 and libadwaita)
cargo test --features gui         # or: nix build .#abora-installer-gui
```

Built and tested on **x86_64 and aarch64** (see `.github/workflows/ci.yml`).
