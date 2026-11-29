# Credits and third-party notices

Vespera's code is GPL-3.0-or-later. The projects below are used or referenced under
their own licenses.

## Design language

Vespera's visual language is inspired by **Noctalia v5**, a native Wayland desktop
shell by the Noctalia contributors.

- Project: https://github.com/noctalia-dev/noctalia
- License: MIT
- Inspiration: design language only (radii, spacing, type scale, Material 3 color roles,
  grouped settings rows). No Noctalia C++ code or assets are copied, and no Noctalia
  logo or application artwork is used.
- The upstream MIT notice for the referenced material is in
  `LICENSES/Noctalia-MIT.txt`.
- Attribution: see the "Design language" section of `PLAN.md`.

## Configuration schema and descriptions

The option schema is read at runtime from the installed **Umbriel** binary.

- Project: https://github.com/noctalia-dev/umbriel
- License: MIT; the upstream notice is in `LICENSES/Umbriel-MIT.txt`.
- `assets/metadata.generated.json` contains descriptions derived from Umbriel's user
  documentation, with the source project and revision recorded in the file.
- Regenerate with `tools/gen_metadata.py`.

## Icons

The line icons in `ui/icons/` are original Vespera artwork: 24 × 24 view box,
1.8 px stroke, tinted at runtime through `Image.colorize`. They are licensed
GPL-3.0-or-later with the project and are not copied from Noctalia, Umbriel, Tabler,
or any other icon set.

## GUI toolkit

Slint is used under its GPLv3 option.

- Project: https://github.com/slint-ui/slint
- License: GPL-3.0-only, or commercial/royalty-free alternatives
- `i-slint-backend-testing` is a dev-only dependency for the headless UI journeys. It is
  pinned to the Slint version and used under the GPL-3.0 option.

## Rust crates

`serde`, `serde_json`, `toml`, `toml_edit`, `fuzzy-matcher`, `regex`, `thiserror`,
`anyhow`, `tracing`, `futures`, and `url` are used under their respective
MIT/Apache-2.0 licenses. `ashpd` (MIT; https://github.com/bilelmoussaoui/ashpd)
opens the XDG desktop file chooser portal. See `Cargo.lock` for the exact
dependency set.

`png` 0.18 (MIT OR Apache-2.0) is a **dev-only** dependency: `examples/screenshot.rs`
uses it to encode the README screenshots. It is not linked into the application.

Screenshots in `docs/` show only Vespera's own window and contain no Noctalia or
Umbriel logos or application artwork.
