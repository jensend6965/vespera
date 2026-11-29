# Vespera

A native settings app for the [Umbriel](https://github.com/noctalia-dev/umbriel) Wayland
compositor, written in Rust with a [Slint](https://slint.dev) UI.

[![CI](https://github.com/jensend6965/vespera/actions/workflows/ci.yml/badge.svg)](https://github.com/jensend6965/vespera/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)
[![Rust 2024](https://img.shields.io/badge/rust-2024-dea584.svg)](#requirements)
[![Slint 1.19](https://img.shields.io/badge/slint-1.19-2379f4.svg)](#requirements)

> Vespera is an unofficial, community-built project. It is not part of, affiliated with, or endorsed by the Noctalia or Umbriel projects.

![Vespera dashboard](docs/screenshot-dashboard.png)

| | |
| --- | --- |
| ![Appearance](docs/screenshot-appearance.png) | ![Colors](docs/screenshot-colors.png) |
| ![Window rules](docs/screenshot-rules.png) | ![Keybinds](docs/screenshot-keybinds.png) |

![Raw TOML](docs/screenshot-raw.png)

Screenshots are captured from a synthetic demo configuration, not a real user config.

## Features

**Browse**

- Live schema read from the installed `umbriel` binary, grouped by section.
- Fuzzy search over labels, paths, descriptions, groups, and sections.
- Advanced mode gates internal options and the raw editor.

**Edit safely**

- Live preview for scalar values through `umbriel config set`, restored on discard, undo,
  or failure.
- Comment- and format-preserving `toml_edit` writes to the owning file.
- Validation before and after save, timestamped backups, and automatic rollback.
- Undo/redo, per-row revert, restart badges, and crash recovery through a preview journal.
- One-second watcher for external file changes, with an explicit refresh.

**Organize**

- Main config plus required and optional includes, with per-leaf provenance.
- Per-section file routing and discovery of unloaded `.toml` files.
- Window, layer, workspace, scratchpad, and security-context rules; window and layer rules
  show live match counts.
- Keybind list, chord recorder, action catalog, argument composer, and duplicate detection.
- Output and workspace editors, including dynamic, fixed-count, and named workspace models.
- Raw TOML fallback with exact-text saves and display-only syntax highlighting.
- Palette import from the system theme files, plus an About page with license and credits.

## Requirements

- Linux with a Wayland session.
- [`umbriel`](https://github.com/noctalia-dev/umbriel) on `PATH`. The schema and validation
  come from the installed binary; without it, editing is unavailable.
- Rust stable with edition 2024 support ([`rust-toolchain.toml`](rust-toolchain.toml)).
- Build packages: `pkg-config`, `libfontconfig1-dev`, and `libfreetype-dev` on
  Debian/Ubuntu; `pkgconf`, `fontconfig`, and `freetype2` on Arch.

## Build and run

```sh
cargo build
cargo run
```

```sh
cargo run -- --section appearance
cargo run -- --section window_rule --advanced
cargo run -- --query blur
cargo run -- --config ~/.config/umbriel/config.toml --umbriel /usr/bin/umbriel
```

`--help` lists all options. `VESPERA_CONFIG` and `VESPERA_UMBRIEL` are used when
`--config`/`--umbriel` are omitted; `UMBRIEL_BIN` is a further fallback for the `umbriel`
binary; `RUST_LOG` sets the log filter.

## Install

```sh
tools/install-local.sh
```

Builds a release binary and installs it under `$XDG_BIN_HOME` (default `~/.local/bin`),
with a desktop entry and icon under `$XDG_DATA_HOME` (default `~/.local/share`). There is
**no distro packaging yet**: no AUR, Nix, or Flatpak package and no prebuilt binaries.

## Testing

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

549 tests: 284 unit, 3 metadata-description integration, and 262 headless UI journeys.
The journeys need no display. CI runs formatting, clippy, build, and tests on pushes to
`main` and on pull requests.

## Project status

Early preview. The M0–M3 first pass is implemented; packaging and polish (M4) are open.
Known gaps include:

- No config creation when `~/.config/umbriel/config.toml` is missing; map and numeric-array
  options are read-only.
- Cross-file rule reordering is refused, and rule matching is a live-count check, not a
  full selector evaluator.
- Raw highlighting stops above 400 lines and treats tab or non-ASCII lines as plain text.
- Accessibility is basic: keyboard navigation and screen-reader coverage are partial.

See [STATUS.md](STATUS.md) for the current state and [PLAN.md](PLAN.md) for architecture
and milestones.

## AI-assisted development

Vespera is developed with AI coding agents under human direction: an orchestrator plans and
verifies, and specialized agents handle implementation, tests, review, and documentation.
Every change is gated by `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
and the test suite.

## Contributing

Bug reports and feature requests are welcome through the issue templates. **Pull requests
are not being accepted for now**; the project is clone-and-install only during the early
preview. See [CONTRIBUTING.md](CONTRIBUTING.md) for details, and
[SECURITY.md](SECURITY.md) to report a vulnerability privately.

## Credits

See [CREDITS.md](CREDITS.md). Umbriel provides the schema, documentation, and runtime
interface (MIT). The design takes inspiration from [Noctalia v5](https://github.com/noctalia-dev/noctalia)
(MIT). All Vespera artwork and icons are original.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE) and [CREDITS.md](CREDITS.md).
