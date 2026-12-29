# abora-installer

The installer for [Abora OS](https://github.com/AboraOS/Abora-OS), in Rust.

It has its own repo because it runs on the install media, not on an installed
system, and because it should be fixable **without a new ISO**: in Abora 5 the
live ISO checks for a signed installer update for its release when it starts,
and falls back to the installer built into the ISO.

## Today

This is the Rust installer engine from the main repo's `tools/abora-installer`:
the launcher, and the disk, flake and config steps (`abora-installer disk
erase/existing/mount`). The screens are still the bash TUI in the main repo.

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
cargo build        # or: nix build
cargo test
```

Built and tested on **x86_64 and aarch64** (see `.github/workflows/ci.yml`).
