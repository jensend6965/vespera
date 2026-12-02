# Vespera

![Vespera banner: gradient wordmark with slanted screenshots of the Dashboard, Colors, and Window Rules pages](docs/screenshot-hero.png)

A native settings app for the [Umbriel](https://github.com/noctalia-dev/umbriel) Wayland
compositor, written in Rust with a [Slint](https://slint.dev) UI.

[![CI](https://github.com/jensend6965/vespera-umbriel-gui-settings/actions/workflows/ci.yml/badge.svg)](https://github.com/jensend6965/vespera-umbriel-gui-settings/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)
[![Rust 2024](https://img.shields.io/badge/rust-2024-dea584.svg)](#build-and-install-from-source)
[![Slint 1.19](https://img.shields.io/badge/slint-1.19-2379f4.svg)](#requirements)

> Vespera is an unofficial, community-built project. It is not part of, affiliated with, or endorsed by the Noctalia or Umbriel projects.

![Vespera dashboard](docs/screenshot-dashboard.png)

| | |
| --- | --- |
| ![Appearance](docs/screenshot-appearance.png) | ![Colors](docs/screenshot-colors.png) |
| ![Window rules](docs/screenshot-rules.png) | ![Keybinds](docs/screenshot-keybinds.png) |
| ![Outputs page with workspace, HDR, layout, mode, position, and scale rows for one monitor](docs/screenshot-outputs.png) | ![Raw TOML editor with syntax highlighting and line numbers](docs/screenshot-raw.png) |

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
- Undo/redo, per-row revert, restart badges, and crash recovery for interrupted saves and
  preview overrides; a hand edit made after a crash is kept, not overwritten.
- One-second watcher for external file changes, with an explicit refresh.
- First-run setup: when the main config file is missing, the Dashboard shows its path with a
  **Create configuration** button that writes a comment-only starter file, validates it with
  Umbriel, and turns editing on.
- When a distribution ships a system config instead, the Dashboard offers **Copy
  configuration**, which copies those bytes exactly, validates them, and turns editing on;
  **Create blank configuration** writes the starter file.

**Organize**

- Main config plus required and optional includes, with per-leaf provenance.
- Per-section file routing and discovery of unloaded `.toml` files.
- Window, layer, workspace, scratchpad, and security-context rules; window and layer rules
  show live match counts. Window selectors are evaluated live except cast-target and
  startup, which are flagged as not evaluated, and the workspace selectors on scratchpad
  windows, which `umbriel windows` reports without a workspace: `match.layout` is an exact
  enum, `match.is_alone` follows Umbriel's scrolling columns, `match.is_only_window` counts
  floating and minimized peers but not pinned or scratchpad ones, never matches such a
  window itself, and `match.output` matches the connector or the monitor descriptor
  (`make model serial`; used when any EDID field exists, with missing fields rendered
  `Unknown`; connector-only when none do). Layer rules match namespace and layer, with the
  startup note.
- Keybind list, chord recorder, action catalog, argument composer, and duplicate detection.
  A layer is the strict `submap[name]` chord prefix, so whitespace before it or a malformed
  bracket is part of the chord; peers are compared after normalizing modifier names, order,
  and keysym case (`Super+K` and `Super+k` conflict). `super`, `logo`, and `win` all mean
  Super, `meta` is not an alias, and a spaced `Super + K` never matches. The detail page
  lists each peer's full chord, layer, and source file in a capped scrolling panel.
- Output and workspace editors, including dynamic, fixed-count, and named workspace models.
- Raw TOML fallback with exact-text saves and display-only syntax highlighting.
- Palette import from the system theme files, plus an About page with license and credits.
- Notify-only update check: one request to the public GitHub Releases API, disableable,
  and it never downloads or installs anything.

## Themes

Vespera follows the running Noctalia palette; the same Dashboard is shown below under four
palettes.

![Montage of the Vespera Dashboard under four palettes: green top-left, light top-right, violet bottom-left, blue bottom-right](docs/screenshot-palettes.png)

<details>
<summary>Animated palette preview</summary>

![Animated four-frame preview of the same Dashboard cycling through green, light, violet, and blue palettes](docs/screenshot-palettes.gif)

</details>

## Requirements

- Linux with a Wayland session.
- [`umbriel`](https://github.com/noctalia-dev/umbriel) on `PATH`. The schema and validation
  come from the installed binary; without it, editing is unavailable.
- Prebuilt artifacts: x86_64, glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36, or
  newer).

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
binary; `RUST_LOG` sets the log filter. Source build prerequisites are in
[Build and install from source](#build-and-install-from-source).

## Install

Prebuilt x86_64 packages are attached to
[GitHub Releases](https://github.com/jensend6965/vespera-umbriel-gui-settings/releases): an AppImage, a Debian
`.deb`, and an RPM `.rpm`. They do not bundle Umbriel, so `umbriel` must be on `PATH`, and
a Wayland session is required. The Vespera artifacts are unsigned and there is no package
repository or auto-update, so verify the download before installing or running it.

Each artifact carries the project licence, `CREDITS.md`, and the third-party MIT notices
for the Umbriel-derived descriptions and the Noctalia design language.

Download the artifacts and `SHA256SUMS` from the same release, then check them from that
directory:

```sh
sha256sum -c SHA256SUMS
```

If you downloaded only one artifact, add `--ignore-missing`.

**AppImage**

```sh
chmod +x vespera-<version>-x86_64.AppImage
./vespera-<version>-x86_64.AppImage
```

The AppImage needs FUSE 2. If `libfuse2` is missing (common on Ubuntu 22.04+ and Debian
12) or FUSE is otherwise unavailable, install `libfuse2` or run the file with
`--appimage-extract-and-run`.

**Debian and Ubuntu**

```sh
sudo apt install ./vespera_<version>_amd64.deb
```

**Fedora and RPM distributions**

```sh
sudo dnf install ./vespera-<version>-1.x86_64.rpm
```

RPMs built for release omit a payload-size header, so `rpm2cpio` 4.14–4.18 (Ubuntu
22.04/24.04, Debian 12, Fedora 36–38) can exit 1 with empty stderr after writing the
complete payload. This affects extraction only, not installation: unpack with
`rpm2archive` or `bsdtar`, or install with `rpm`/`dnf` as shown above.

Flatpak is planned for later: the sandbox cannot execute the host `umbriel` binary without
`flatpak-spawn --host`, and full config editing would require broad home filesystem access
(`--filesystem=home`). AUR and Nix packages are also later work.

### Build and install from source

Requires Rust 1.95 or newer (edition 2024; see
[`rust-toolchain.toml`](rust-toolchain.toml)), plus `pkg-config`, `libfontconfig1-dev`, and
`libfreetype-dev` on Debian/Ubuntu; `pkgconf`, `fontconfig`, and `freetype2` on Arch.

```sh
tools/install-local.sh
```

Builds a release binary and installs it under `$XDG_BIN_HOME` (default `~/.local/bin`),
with a desktop entry and icon under `$XDG_DATA_HOME` (default `~/.local/share`).

## Testing

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

758 tests: 401 unit, 3 metadata-description integration, 21 packaging consistency, and 333
headless UI journeys. The journeys need no display. CI runs formatting, clippy, build, and
tests on pushes to `main` and on pull requests; the release workflow re-runs the tests
before packaging.

## AI-assisted development

Vespera is developed with AI coding agents under human direction: an orchestrator plans and
verifies, and specialized agents handle implementation, tests, review, and documentation.
Every change is gated by `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
and the test suite.

## Contributing

Bug reports and feature requests are welcome through the issue templates. **Pull requests
are not being accepted for now**; the project is release-based and can be built from source
during the early preview. See [CONTRIBUTING.md](CONTRIBUTING.md) for details, and
[SECURITY.md](SECURITY.md) to report a vulnerability privately.

## Credits

See [CREDITS.md](CREDITS.md). Umbriel provides the schema, documentation, and runtime
interface (MIT). The design takes inspiration from [Noctalia v5](https://github.com/noctalia-dev/noctalia)
(MIT). All Vespera artwork and icons are original.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE) and [CREDITS.md](CREDITS.md).
