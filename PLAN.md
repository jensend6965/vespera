# Vespera — a native settings app for Umbriel

Status: M0–M3 first pass implemented; M4 packaging (prebuilt AppImage, Debian `.deb`,
RPM `.rpm`) landed; M5 desktop integration has the Default Apps page landed and committed
as `ff8073c`, with remaining polish open. This file owns architecture, decisions,
milestones, and the implementation summary.

Vespera is a Rust GUI for configuring [Umbriel](https://github.com/noctalia-dev/umbriel)
without hand-editing TOML. It borrows the visual language of Noctalia v5's settings
window but is an independent application with its own branding and code.

> Vespera is an unofficial, community-built project. It is not part of, affiliated
> with, or endorsed by the Noctalia or Umbriel projects.

The name follows the same celestial theme — Umbriel is a moon, Noctalia is the night,
Vespera is the evening star — but Vespera is an independent project with its own code
and maintainers, not a member of the Noctalia or Umbriel projects. Noctalia and Umbriel
logos, wordmarks, and app icons are never used.

## Implementation summary

M0–M3 first pass landed: schema browser and merge, safe editing with
preview/backup/rollback and published-byte crash recovery, rules with live match evaluation
(exact layout, scrolling-column alone, pinned-aware only-window with minimized peers,
descriptor-aware output selectors, fullscreen state; cast-target/startup flagged as not
evaluated), layer-scoped keybind conflict details, routing and discovery, raw TOML with
display-only syntax highlighting, option prerequisites, first-run creation of a missing
user config, and generated metadata for Umbriel 0.1.0 revision `b111b9e3ff63` (commit
`2026-12-03`; 307 descriptions of 490 leaves, 63%, on the 586-entry / 490-leaf schema). M4
is in progress: tag-triggered stable releases publish prebuilt x86_64
AppImage, Debian `.deb`, and RPM `.rpm` artifacts with SHA-256 checksums, and a rolling
`continuous` prerelease is refreshed from successful `main` builds, while the theme
preview canvas, accessibility pass, AUR/Nix, and Flatpak remain open. Distribution is a
public GitHub repository with downloadable releases and a source installer; issues are
welcome, but pull requests are not accepted for now. The native autostart picker now
stages the bare `umbriel windows` app ID, with `flatpak run` for Flatpak windows. M5
desktop integration landed the Default Apps page: ten curated categories over the XDG
`mimeapps.list`, an installed-application chooser with search and a current badge,
immediate atomic saves with private backup and page-local undo, and desktop-entry
discovery through `freedesktop-desktop-entry` 0.8.4 (MPL-2.0). Remaining M5 polish is the
modal-background screen-reader pass and a live watcher for external `mimeapps.list`
changes.

## 1. What Umbriel exposes

| Capability | Interface | Use in Vespera |
| --- | --- | --- |
| Option schema | `umbriel config schema --json` | Controls, ranges, enums, defaults (586 entries, 490 leaves, 23 sections) |
| Validation | `umbriel config validate --json` | Inline diagnostics with file/line/column; block bad saves |
| Read effective value | `umbriel config get <key> --json` | Verify merged config and capture preview overrides |
| Runtime override | `umbriel config set <key> <toml>` | Live preview without saving |
| Drop override | `umbriel config unset <key\|--all>` | Cancel preview or reveal the saved value |
| Event stream (planned) | `umbriel subscribe outputs,workspaces,windows,layers,theme,…` | Push updates; current panels poll one-shot CLI JSON |
| Actions | `umbriel msg <action>` / `docs/user/actions.md` | Keybind action catalog and argument presets |
| Outputs | `umbriel outputs --json` | Monitor cards, modes, scale, VRR, HDR |

Runtime calls: Umbriel is a runtime dependency. The schema and validation come from the
installed binary; without it, Vespera reports a schema error and editing is unavailable.
Live panels poll one-shot JSON queries instead of holding an IPC connection.

## 2. Design language

Noctalia v5 is MIT licensed and rendered by a custom native UI, not Qt/GTK. Its design
tokens live in [style.h](https://github.com/noctalia-dev/noctalia/blob/main/lib/ui/style.h)
and color roles in [palette.h](https://github.com/noctalia-dev/noctalia/blob/main/lib/ui/palette.h);
they are Noctalia's values, not Vespera's. Vespera's tokens live only in `ui/theme.slint`
and `docs/DESIGN.md`; do not restate the numbers here, they drift.

Visual grammar and component rules live in `docs/DESIGN.md`: grouped cards, flat rows,
sidebar sections, segmented short enums, searchable long enums, and status badges.
Vespera ships original icons rather than Noctalia assets.

### Theming source

Follow the user's current Noctalia palette; never ship a hardcoded skin. Implemented
order: parse `~/.config/gtk-4.0/noctalia.css` (then gtk-3.0), else
`~/.config/qt6ct/colors/noctalia.conf` (then qt5ct), else bundled dark/light fallbacks.
Planned: read `~/.config/noctalia/palettes/<name>.json` for
`[theme].source = "custom"` and KDE's `noctalia.colors`; an upstream `palette-json` IPC
addition would make built-in and wallpaper palettes exact. Vespera never requires
Noctalia to be running.

The UI font always follows the system font: `gsettings
org.gnome.desktop.interface font-name`, else GTK `settings.ini` `gtk-font-name=`, else
`Sans`. Vespera never ships, forces, or falls back to a separate UI font. The monospace
family comes separately from `monospace-font-name` for paths, raw TOML, and code.

## 3. License and framework decision

| Component | License | Consequence |
| --- | --- | --- |
| Umbriel | MIT | Schema/docs reuse is fine |
| Noctalia v5 | MIT | Design tokens and small excerpts reusable with attribution |
| Slint | GPLv3 for open source; paid otherwise | Vespera must be GPLv3 to use it free |
| iced | MIT | Permissive alternative |
| GTK4 + libadwaita | LGPL-2.1+ | Permissive; dynamic linking |
| egui | MIT/Apache-2.0 | Permissive alternative |
| toml_edit, serde, ashpd, etc. | MIT/Apache-2.0 | No issue |
| freedesktop-desktop-entry 0.8.4 | MPL-2.0 | GPL-3.0-or-later compatible; ship the upstream notice |
| Tabler Icons | MIT | Icon-language reference; shipped icons are original |
| Fonts | system / OFL if bundled | Never bundle proprietary fonts |

**Decision: Slint 1.19 + GPL-3.0-or-later.** Slint best matches Noctalia's rounded,
Material-3-like UI, ships Material components whose tokens Vespera overrides, is
Rust-native, GPU accelerated, and has a small runtime. Custom controls (keybind
recorder, color picker, toggle, segmented control) are straightforward, and there is no
Qt/GTK dependency. Trade-offs: weaker accessibility than GTK, GPLv3 copyleft, and some
window-management/IME edge cases. If the project must be MIT/Apache, use iced or GTK4
instead. Noctalia's `lib/ui` could be compiled behind a C++ shim for pixel fidelity, but
that is not worth maintaining for v1.

The license language itself is not a problem: MIT permits reuse. Noctalia's logo,
wordmark, and app icon are not copied; Vespera uses an original mark and credits the
design inspiration in the About page and `CREDITS.md`. Do not change the project license
without explicit maintainer approval.

## 4. Product scope

### v1 — the config app Umbriel deserves

- Schema browser with search, advanced mode, and docs links.
- Curated pages: General, Appearance, Colors, Animation, Layout, Input, Outputs,
  Keybinds, Window Rules, Layer Rules, Workspaces, Effects, Overview/Hot Corners,
  Scratchpads, Session/Environment, Security, Include/DRM, Diagnostics, Raw TOML.
- Default Apps page for the XDG `mimeapps.list` (landed): ten curated
  categories (Web browser, Mail, File manager, Terminal, Text editor, Image viewer, Video
  player, Music player, Calendar, PDF viewer), an installed-application chooser with
  search and a current badge, immediate atomic save with private backup and page-local
  undo, and `freedesktop-desktop-entry` discovery. A category choice writes every MIME in that
  category. The page has no global Save or preview; external edits are detected and never
  overwritten. Values are read as the desktop environment reads them, so `#` is part of a
  value rather than an inline comment, and choosing the current default writes nothing.
- Read, edit, reset, undo/redo, comment-preserving writes.
- Live preview through `umbriel config set`, with safe cancel/restore.
- Validate before save with inline diagnostics (file, line, column).
- Include/provenance support: show the owning file and edit it.
- Output cards from live output queries; window/layer match testers against live lists.
- Effects preset/pool browser; keybind recorder, action catalog, conflict detection.
- Noctalia palette import; own visual identity, desktop file, icon, About page.
- Prebuilt x86_64 AppImage, `.deb`, and `.rpm` artifacts from tag-triggered stable
  releases, with SHA-256 checksums. A rolling `continuous` prerelease is refreshed from
  `main` builds with `SHA256SUMS`; it is unsigned and never GitHub Latest.

### Later

- Noctalia shell config editing (needs a schema sidecar; Noctalia has no schema CLI).
- Profiles/presets, diff view, config snapshots.
- Visual preview canvas for layout/blur/shadow/animation curves.
- Import/export from dotfiles, migration helpers.
- AUR and Nix packages.
- Flatpak: the sandbox cannot execute the host `umbriel` binary without
  `flatpak-spawn --host`, and full config editing needs broad home filesystem access
  (`--filesystem=home`); deferred to a separate milestone. Translation/localization are
  also later.

### Explicit non-goals

- Not a control panel for arbitrary Wayland compositors.
- Not a general TOML editor; the raw editor is a fallback, not the product.
- Not a replacement for Noctalia's own settings window.
- Not a session-wide XDG desktop portal configuration tool. A Portals page was designed
  and parked without a milestone; see the Parked work section in `.opencode/STATUS.md`.
- No privileged operations, silent sudo, or automatic session restart.
- No telemetry, accounts, or network services, beyond one recorded exception: a
  read-only `GET` to this repository's public GitHub Releases API to learn the latest
  published version. It is notify-only, user-disableable (off means no outbound request
  at all, including the manual check), quiet on failure, and never acts on the system
  without an explicit user action; it never downloads or executes an artifact, never
  installs or self-replaces (`.deb`/`.rpm` installs stay with the package manager, and the
  UI says so), and sends no identifiers, accounts, or usage data. It uses `ureq` 2.12.1
  with rustls (no OpenSSL or native-tls), one 5 s budget for the request, and HTTPS only.
  Trust model and the reason it may never become an installer: §13.

**v1 acceptance:** a user can open Vespera in a fresh Umbriel session, change corner
radius, blur, gaps, a keybind, and a window rule, preview scalar changes, stage rule and
keybind changes, then save, and see the compositor apply it without touching a text
editor.

## 5. Architecture

```
┌─────────────────────────────────────────────────────────────┐
│ Slint UI                                                    │
│  pages / rows / custom controls / theme global              │
└───────────────▲───────────────────────────┬─────────────────┘
                │ UiModel (read)            │ commands
┌───────────────┴───────────────────────────▼─────────────────┐
│ App model                                                   │
│  search · selection · edit queue · undo · preview session   │
└───────▲──────────────────▲──────────────────▲───────────────┘
        │                  │                  │
┌───────┴────────┐ ┌───────┴────────┐ ┌───────┴──────────────┐
│ Schema + meta  │ │ Config engine  │ │ Umbriel adapter      │
│ schema.json    │ │ toml_edit      │ │ CLI + JSON           │
│ metadata.rs    │ │ merge/provenance│ │ effects/outputs/…   │
└────────────────┘ └───────┬────────┘ └──────────────────────┘
                           │
                  ┌────────▼─────────┐
                  │ Config files     │
                  │ main + includes  │
                  └──────────────────┘
```

Start as one crate; split `vespera-core` out once the config engine and schema model
are stable.

```
src/
  main.rs          CLI, logging, instance entry, Slint start
  app.rs           UI state, callbacks, search, raw/rules/keybind models
  edit.rs          preview, save, raw save, journal, rollback, doc edits
  config.rs        discovery, include merge, provenance
  dependencies.rs  option prerequisite table and gating
  desktop_entries.rs .desktop discovery and curated default-app categories
  discovery.rs     unloaded-file discovery and ignore manifest
  export.rs        Dashboard export and folder opening
  file_picker.rs   XDG portal pickers
  instance.rs      single-instance advisory lock
  metadata.rs      curated labels/descriptions, keybind metadata
  mimeapps.rs      XDG mimeapps.list reader/writer, atomic save, backup, undo
  ini.rs           shared byte-preserving INI writer for `mimeapps.list`
  routing.rs       route sidecar and validation
  schema.rs        Umbriel schema types
  theme.rs         Noctalia palette import, M3 roles
  toml_syntax.rs   display-only raw TOML tokenizer
  umbriel.rs       CLI, JSON queries, action catalog, literals
  test_support.rs  test-only env lock and TempHome
  watch.rs         one-second content watcher
ui/
  app.slint  theme.slint  components.slint  icons/
tests/  ui_journeys.rs  metadata_descriptions.rs  packaging.rs  support/
assets/ metadata.generated.json
tools/  gen_metadata.py  install-local.sh  check-window-max-size.sh
        package-appimage.sh  package-local.sh  verify-packages.sh
Cargo.toml       package metadata for the .deb and .rpm
.github/workflows/  ci.yml  release.yml
```

Indicative dependencies: `slint` 1.19 (winit/femtovg/accessibility), `serde`/`serde_json`,
`toml_edit`, `ashpd`, `freedesktop-desktop-entry` 0.8.4 (`default-features = false`,
MPL-2.0), `thiserror`, `anyhow`, `tracing`. The actual manifest is authoritative.

## 6. Schema-driven UI

The schema entry is the source of truth for type, range, enum values, and default.
Curated metadata adds label, description, group, order, units, docs link, restart flag,
danger flag, and widget override.

| Schema type / format | Control |
| --- | --- |
| `bool` | Toggle |
| `int` | Stepper or slider (range/step aware) |
| `float` | Slider with numeric entry |
| `string` | Text field |
| `string` + `path` | Text + file/folder picker |
| `string` + `regex` | Text + validity preview |
| `string` + `curve` | Curve picker (preset, spring, bezier) + graph |
| `string` + `action` | Action picker with argument fields |
| `string` + `effect` | Effect preset/pool picker |
| `string` + `output_mode` | Mode picker from live outputs |
| `enum` | Segmented if short, select/search if long |
| `color` | Hex + alpha field with swatch |
| `string_array` | Reorderable list/chips |
| `int_array`, `float_array` | Array editor; `bezier` gets a graph |
| `map` | Key/value editor with suggestions |
| `array_of_tables` | Rule table/card editor |
| `string_or_string_array` | Single/multiple switch |
| `enum_or_array` | Toggle group |
| `int_or_string`, `float_or_table`, `string_or_table` | Custom editor |
| `table` | Group container, not a row |

Metadata additions go in `src/metadata.rs`, never into the generated asset.

## 7. Option prerequisites

Requirements are a static table in `src/dependencies.rs`, not schema or metadata. Scope
templates (`animation.<event>`, `window_rule[<n>]`, `layer_rule[<n>]`,
`workspace[<n>]`, `scratchpad[<n>]`, `output.<name>`, `effects.preset.<name>`,
`effects.pool.<name>`, `hot_corners.<corner>`, `security_context_rule[<n>]`, and global
paths) are matched per row, with the dependent suffix relative to the scope. Evaluation
reads effective values, built-in defaults, and pending edits only, never the filesystem.

- A row's own same-page switch hides its dependents when off. A cross-file or runtime
  prerequisite, or one supplied by another matching rule, leaves the row visible with a
  `Needs …` badge plus a separate wrapped notice; informational notices have no badge.
- A configured or pending row is never hidden, so handwritten configs stay inspectable.
  Notices follow pending edits live.
- A group whose rows are all hidden is dropped. Raw TOML, Diagnostics, and the keybind
  list are not gated. Rule drafts are never hidden but Notice-mode prerequisites still
  annotate them.
- Covered: blur, shadow, and title-bar sub-options; per-event animation timing and
  style/scale; drag physics; unfocused dimming; scratchpad blur; overview blur and
  shortcut keys; focus and edge scrolling; hot corners; window/layer rule blur
  sub-rows; rule title-bar buttons and scrolling-column order; effects preset kind
  fields; workspace/scratchpad/output layout modes.
- Notices cover floating placement, scrolling extent, rule opacity and blur,
  `border_effect_unfocused` (including a rule-level `off`), scratchpad focus, HDR
  `sdr_white`/`sdr_transfer`, color-profile `sdr_gamut`, Xwayland extras, workspace
  reveal, preset shaders, pool members, and empty `allow_globals`.
- Deferred because they need live state: tab-group existence, HDR/VRR/tearing and
  output capability, global `layout.*` mode groups, tablet map precedence, keyboard
  localectl fallback, and scroll-button keybind conflicts. Cross-rule precedence is not
  modeled, so a configured row stays visible.

## 8. Metadata pipeline

`umbriel config schema --json` has no descriptions. `tools/gen_metadata.py` fills them
from Umbriel's Markdown option tables; curated overrides in `src/metadata.rs` win.

1. Parse `docs/user/*.md` option tables into `path -> description`, mapping each page
   to a schema section through `SECTION_FROM_FILE`.
2. Match rows in two phases: exact/prefix candidates first, then a section-scoped
   suffix fallback. Only `configuration.md` may fill across sections.
3. Share a parent leaf's description with child leaves such as
   `input.touchpad.scroll_factor`.
4. Emit `assets/metadata.generated.json` with `umbriel_version`, `umbriel_revision`, and
   sorted descriptions. Never hand-edit it.

The asset records the Umbriel build it came from. Current: version `0.1.0`, revision
`b111b9e3ff63` (commit `2026-12-03`), 307 of 490 leaves (63%) on the 586-entry / 490-leaf,
23-section schema. Curated overrides cover the most important pages; the largest remaining
holes are per-event `animation.*` and the `scratchpad`, `workspace`, and `input` families.
The refresh renamed `input.mouse.scroll_wheel_step` to
`layout.scrolling.scroll_step` and added descriptions for
`window_rule[].match.is_fullscreen`, `appearance.blur.client_requests`,
`input.focus.refocus_raises`, and the `input.mouse.scroll_factor` family.

**Upstream check (mandatory before changing descriptions):**

1. Compare `revision` from `umbriel config schema --json` with `umbriel_revision` in
   `assets/metadata.generated.json`.
2. Inspect `git -C ../umbriel log --oneline <rev>..HEAD -- docs/user` and
   `git -C ../umbriel diff --stat <rev>..HEAD -- docs/user` before writing.
3. Update `SECTION_FROM_FILE` and the pins in `tests/metadata_descriptions.rs` when a
   page splits or a section moves.
4. Regenerate with
   `tools/gen_metadata.py --docs ../umbriel/docs/user --out assets/metadata.generated.json`.
5. Implement new matchers/enums/defaults/removals, or document them in this file, before
   calling the update done. Keep revision and counts in step across docs.

A non-blocking "metadata is older than this Umbriel build" banner, humanized labels for
unknown paths, and a CI metadata-coverage gate remain planned. A worthwhile upstream
contribution is adding `label`/`description`/`group` to Umbriel's `KeyDescription`; do
not block v1 on it.

## 9. Config engine

The rules below are the design contract.

### Load and merge

Reproduce Umbriel's semantics (its `src/config/config_merge.cpp`):

- Expand `~`, `$VAR`, `${VAR}`; resolve relative includes against the including file.
- Required `include.files` first, then `include.optional.files`, then the current file.
- Tables merge recursively.
- Arrays of tables (`[[window_rule]]`, `[[workspace]]`, …) concatenate in merge order.
- Other arrays and scalars: last wins; an empty array clears.
- Detect include cycles and duplicate canonical paths.
- Keep the owner file and span per leaf; keep source file and entry index per rule.

Parse with `toml_edit` to preserve comments/formatting; build a separate semantic view
for display.

### Edit and save

1. Resolve the owner file. If a key exists in one file, edit there; if several files
   contribute a table, use the last file defining the leaf. New keys go to the
   user-selected destination (main file by default).
2. Apply with `toml_edit`, preserving untouched decor and comments. Keybind rewrites take
   the same path: regular tables, inline tables, and scalar bindings are updated in place,
   and a scalar promoted to a table keeps its original value decor.
3. Write each candidate next to its target so relative includes resolve.
4. Validate the staged candidate when the main config is the only changed file (field
   saves and main-config raw saves) and block on blocking diagnostics. Include-only,
   multi-file, routed, and new-include saves cannot be checked until every candidate is in
   place; they rely on the transaction marker and the post-publish check.
5. With backups enabled, write every target's original bytes to a private `0600` file
   under `$XDG_STATE_HOME/vespera/backups/<timestamp>/`, fsync it, and read it back before
   the first rename. A backup failure aborts the save with every target untouched. The
   UI always enables backups; the internal `backups: false` path (tests) writes none.
6. Record a `save-transaction.json` marker before the first rename, holding each target's
   exact original and published bytes, mode, and whether it existed.
7. Publish by atomic rename, preserving mode. If a target is a symlink, resolve and write
   the target, keeping the symlink.
8. Validate the merged configuration under the one policy shared by every write gate:
   block when any diagnostic severity is not exactly `warning`, or when `valid` is false
   with no diagnostics; report warnings after a successful save. On a blocking report, or
   a post-publish validation that cannot run, restore every published target from the
   recorded originals through a same-directory temp file and rename, never a plain
   overwrite.
9. On success, remove the marker and clear the preview override so the file value takes
   effect.

Startup reconciles an interrupted save before the configuration is read. The marker records
each target's original and published bytes and mode. If the merged config has no blocking
diagnostics, the save is kept and the marker dropped. Otherwise a target still holding its
original is left alone, one still matching what Vespera published is restored to its
original bytes (or removed when the save created it), and anything else is a conflict: left
untouched, the marker kept, and the paths reported. When validation cannot run, the marker
is kept and recovery retries on the next start. An unreadable marker moves to
`save-transaction.corrupt.json` so saving continues; a readable marker blocks a new save
until recovery runs. Recovery judges the merged report only, not each target: a crash
between publishing an include and the root rename can keep already-published include bytes
when the merged config is warning-only. Nothing is corrupt, because the merged config is
non-blocking. The policy trusts Umbriel's severity label; an unrecognised severity blocks,
but an upstream downgrade of a real error to `warning` would loosen every gate.

Undo/redo replays a history of the pending-edit map: every change pushes a snapshot of
the staged values, and undo or redo restores one. Nothing reaches disk until Save, so
history entries are edits, not file snapshots; after a save the history starts clean.

### Rule arrays across includes

The merged rule list is a concatenation. Each entry tracks its source file:

- Edit/delete writes to the source file.
- Add appends to the chosen target.
- A new rule routed to a file that loads before a later rule file saves there with a
  precedence note in the status line: later rules in that file can override the new rule
  for the same keys. The route sidecar is unchanged, no existing include is reordered, and
  the later file is never written. Hard refusals remain for a later empty list such as
  `window_rule = []` that would erase the rule, a packaged or read-only target, and a target
  missing from the merged entries after save.
- Include reordering is not the fix. Noctalia's Umbriel apply script removes its entry and
  appends `noctalia.toml` last in `[include.optional]` on every theme apply, explicitly so
  it overrides earlier includes, and Umbriel loads required includes, then optional
  includes, then the main config. Only the main config is always after Noctalia, so
  **Use main config** stays the way to get last precedence. Existing rules in a routed file
  keep their old precedence.
- Reordering across files is ambiguous. v1 refuses it with an explanation; the planned
  follow-up is "consolidate into one file" with a diff preview.

### Preview

`config set` is an in-memory override that survives reloads.

- Preview syncs synchronously: each change diffs the pending map against the current
  overrides and runs `config set`/`config unset` immediately, with no debounce.
- Capture prior state with `config get --json` (`value`, `override`).
- On cancel/exit/save, restore the previous override or `config unset` the key.
- Persist preview keys in a recovery journal; the next start clears only Vespera's
  overrides after a crash or forced kill.
- A failed restore is never treated as success: that backup stays in the session and in
  the journal, the error is shown on discard and save and logged on clean close, and the
  next start retries it. Close is never blocked on a failed restore, and journal recovery
  keeps entries whose restore fails.
- Restart-required keys (`general.autostart`, `general.xwayland`,
  `general.xwayland_native_resolution`, `general.xwayland_xsettings`, and `drm.*`) get no
  live override, including in the pre-save revalidation. They stay pending until Save, and
  the restart badge is the message; a per-row "Apply to see" affordance is planned, not
  shipped.
- Never preview `output.<name>.workspaces` or `output.<name>.min_workspaces`: a runtime
  override creates or prunes live workspaces and moves windows, which restoring cannot
  undo. They stay pending and apply on Save; the pre-save revalidation loop skips them,
  so the staged save and its post-write validation are their only gate.

### External changes

A one-second content timer on the UI thread compares the main config, loaded includes,
missing/optional includes, the preferred user config, and the routing sidecar. It detects
atomic replacements without a runtime dependency or background thread.

- Clean editor: offer explicit Refresh (no silent reload).
- Dirty editor: show "Config changed on disk" with Refresh / Keep mine; saves and route
  updates are blocked while stale.
- Refresh (and Rescan, which shares it) re-resolves the main config and promotes a user
  config that has appeared, upgrading only: a writable user root is never replaced, and
  the selection never downgrades — a user root that disappears keeps its path so the
  first-run card returns, deliberately unlike Umbriel's reload. `--config` and
  `$VESPERA_CONFIG` are pinned.
  Selection is classified as explicit, environment, user, packaged, or missing-user; the
  chosen root is logged and a status line names it on switch.
- While a packaged root is selected, the watcher baselines the missing preferred user
  config, so creating that file raises the external-change banner. Reload still needs an
  explicit Refresh.
- Ignore events from Vespera's own writes by updating only the written files' baselines.
- Refuse to write a packaged configuration under `/usr` and say why; a read-only-file
  warning is planned, not shipped.

### Diagnostics

Use `umbriel config validate --json` for file/line/column. A diagnostics banner sits in
the content header, and a diagnostics page lists issues with jump-to-editor; per-row
badges for affected keys are planned.

## 10. Live system integration

Current live data comes from one-shot CLI queries: outputs, windows, layers, workspaces
(layout included), effects, and `msg --help` for the action catalog. Counts refresh on
reload or Refresh, not on a push stream. No IPC socket is required.

Window rules are evaluated against the last live window and workspace lists: app ID,
title, XDG tag, output, content type, floating/focused/pinned/fullscreen/dialog/scratchpad
state, maximized and maximized-to-edges flags, `match.layout`, `match.is_alone`, and
`match.is_only_window`. `match.layout` is an exact enum (`scrolling`, `dwindle`, `master`,
`stacking`) as a string or array. `match.is_alone` mirrors Umbriel's scrolling-column rule:
only tiled windows count, a scrolling workspace matches every window of its only occupied
column together, and any other layout needs exactly one tiled window.
`match.is_only_window` counts every window that shares the workspace: floating and
minimized peers count, pinned and scratchpad ones do not, and a pinned or scratchpad window
itself never matches, so a lone minimized float does. `match.output` matches the window's
connector or its monitor descriptor (`make model serial`, preferring Umbriel's
`config_name`) by regex or substring, any one array element sufficing. Umbriel uses the
descriptor whenever any EDID identity field is present and renders missing fields as
`Unknown`, so a partial identity such as `AU Optronics 0x6693 Unknown` still matches; only
a display with no EDID field at all answers to its connector alone. Empty arrays are
unconstrained for `app_id`, `title`, `xdg_tag`, and `output` as well. A window with no
workspace never matches `layout`, `is_alone`, or `is_only_window`; when the live workspace
list does not know the workspace, `layout` and `is_alone` cannot be judged, while
`is_only_window` still counts by workspace id. Scratchpad windows report an empty workspace
in `umbriel windows`, so Vespera cannot evaluate those selectors for them even though
Umbriel judges the rule against the scratchpad workspace. A window with no output never
matches a configured `output`.
`match.is_cast_target` (window rules) and `match.at_startup` (window and layer rules) have
no data source in Umbriel 0.1.0, so a rule using them appends `cast-target selector is not
evaluated`, `startup selector is not evaluated`, or both to its match text. Layer rules
match namespace and layer only, plus that startup note.

Keybind conflicts are computed from the config alone. A key's layer is the strict
`submap[name]` chord prefix: the key must start with `submap[`, the name runs to the first
`]`, and one comma may follow, so leading whitespace, an empty name, or a missing `]` is
part of the chord rather than a layer. The table's `submap = "…"` field is a transition
applied after the action, never layer membership. Peers are grouped by layer plus
normalized chord; normalization folds modifier names, order, and keysym case, so `Super+K`
and `Super+k` are the same chord, while a bare `K` and a `submap[resize],K` never conflict.
`super`, `logo`, and `win` all normalize to Super; `meta` is not an alias and stays part of
the key. Umbriel splits on `+` without trimming, so a spaced chord such as `Super + K` is
invalid and never normalizes equal to a valid one. The detail page lists peers as the full
TOML chord, layer, source file, and action. That list scrolls inside
`keybind-conflict-max-height` (72 px) under a fixed `1 conflict`/`N conflicts` header,
inside a panel bound to `content-inner-width - panel-padding * 2` (591 px at the 920 px
minimum), so Change action, Change chord, and Delete stay reachable at the minimum window.
Keybind writes stay in `toml_edit`: regular tables, inline tables, and scalar bindings are
updated in place, and a scalar promoted to a table keeps the original decor, so comments
and formatting survive an edit, rename, or delete.

The live window list also feeds the General → Autostart app picker. A Flatpak window is
staged as `flatpak run <flatpak-id>` from `/proc/<pid>/root/.flatpak-info`; a native window
is staged as its bare `umbriel windows` app ID (for example `dev.noctalia.luciole`,
`dev.vespera.Vespera`, or `steam`), not a resolved `/proc/<pid>/exe`. Native app IDs are
identifiers, not guaranteed shell commands. Both are shell-quoted, and an empty app ID
keeps the `That window has no app ID.` error.

Planned push integration: `$UMBRIEL_SOCKET` (fallback
`$XDG_RUNTIME_DIR/umbriel-$WAYLAND_DISPLAY.sock`, JSONL) for updates instead of
re-querying. Targets: Dashboard revision/outputs/workspaces/effects; output cards with
mode/scale/VRR/HDR and confirm-before-blank; refreshed rule counts and keybind conflicts
without a manual reload; effects states (`compiled`, `failed`, `inert`) and apply; a
theme-driven preview canvas.

## 11. UX requirements

Target behavior, not a description of current state.

- **Search first**: Ctrl+K focuses search; matches show section and group; Enter jumps.
  Fuzzy match label, path, description, and enum values.
- **Provenance**: "appearance.toml:12" or "built-in default" on hover/detail.
- **Reset semantics**: per-row reset drops that row's pending edit, revealing the file
  value or default (shipped). Removing the value from its owner file, and section/all
  reset with confirmation and backup, are planned.
- **Restart badges**: a single badge marks pending changes that need a restart, and the
  session is never restarted automatically; listing the exact keys behind the badge is
  planned.
- **Danger flags**: output mode changes, session actions, removing includes.
- **Empty/absent states**: no user config → the Dashboard creates a comment-only starter
  file after validation (shipped). When a packaged config is selected instead, the same
  card offers **Copy configuration** as the primary action, which copies the packaged
  bytes exactly, validates them, and turns editing on, with **Create blank configuration**
  as the secondary action (shipped); no offer is made over an explicit, environment-pinned,
  or existing user selection. No `umbriel` binary → locate it; no Noctalia → fallback
  palette.
- **Raw editor**: syntax-highlighted TOML with exact-text writes, validation, and a
  format/preserve choice; never the primary path.
- **Keyboard**: tab order, arrow keys in segmented controls, Esc cancels preview, Ctrl+S
  saves, Ctrl+Z/Y undo/redo.
- **Scale**: honor system font scale and fractional output scale; test 1.0, 1.25, 1.5,
  and 2.0.
- **Adaptive column**: fixed `sidebar-width`; the page fills the window, with the reading
  column capped at `content-max-width` (1100 px) and centered on wide outputs.

## 12. Milestones

- **M0 — Skeleton (done).** Repo, license, Slint window with design tokens; schema
  loader and a read-only page; validation diagnostics. CI landed later.
- **M1 — Read-only explorer (done).** Metadata pipeline, grouped cards, search, advanced
  toggle, raw view, provenance, About page. No writes.
- **M2 — Safe editing (done).** `toml_edit` operations, atomic save, backup, validation
  gate, undo/redo, live preview with restore.
- **M3 — Real-world pages (done, first pass).** Input, Outputs, Keybinds, Window/Layer
  Rules, Workspaces, Effects, routing, discovery, raw editor, prerequisites.
- **M4 — Polish and distribution (in progress).** Prebuilt x86_64 AppImage, `.deb`, and
  `.rpm` artifacts from tag-triggered stable releases landed, plus a rolling `continuous`
  prerelease refreshed from successful `main` builds, each shipping the project licence,
  `CREDITS.md`, and the third-party MIT and MPL notices. Packaged artifacts build from a
  separate `dist` profile (thin LTO, one codegen unit) into `target/dist/vespera`, leaving
  `cargo build --release` and `tools/install-local.sh` on the fast `release` profile. Theme
  preview canvas, conflict handling, accessibility pass, AUR/Nix, and Flatpak remain open.
- **M5 — Desktop integration (landed; polish remains).** Default Apps page for the XDG
  `mimeapps.list`: ten flat curated rows (Web browser, Mail, File manager, Terminal, Text
  editor, Image viewer, Video player, Music player, Calendar, PDF viewer), an
  installed-application chooser with search and a current badge, immediate atomic save
  with private backup and page-local undo, and `.desktop`/MIME discovery through
  `freedesktop-desktop-entry` 0.8.4 (`default-features = false`, MPL-2.0). A category
  choice writes every MIME in that category; the page has no global Save or preview. The
  page is approved and committed as `ff8073c`. Remaining M5 polish: the chooser traps
  keyboard focus but the dimmed page remains in the screen-reader tree, and there is no
  live watcher for external `mimeapps.list` changes after a save.

The v1 acceptance sentence is in [Product scope](#4-product-scope).

## 13. Risks and mitigations

| Risk | Mitigation |
| --- | --- |
| Schema drift between Umbriel releases | Version metadata, unknown-key display, manual revision check, CI check planned |
| TOML edits corrupt user config | `toml_edit`, candidate validation, backups, atomic writes, undo |
| Includes make writes ambiguous | Provenance per leaf/rule; cross-file reorder refused; consolidation planned |
| Shared `mimeapps.list` | Freshness check before save, private backup, atomic rename, and undo; another desktop tool can still change the file after a save and there is no live watcher, so reopen or reload the page before editing |
| Category-wide MIME writes | Accepted: a category choice writes every MIME in that category, so one app becomes the default for the whole curated family; partial-category selection is not offered |
| Modal chooser background | Keyboard focus is trapped and returned, but the dimmed page remains in the screen-reader tree; a modal-background accessibility pass is pending |
| Conservative desktop-ID filter | Discovery and the writer reject IDs with whitespace, `#`, or `..` (and other unsafe characters), so a valid app such as `My App.desktop` is not offered. First-pass choice; a future relaxation could allow internal ASCII spaces while still rejecting leading/trailing whitespace and `#` |
| Native app IDs are not launch commands | Picker copy names the app ID and the changelog says it is not a guaranteed command; Flatpak uses `flatpak run`; saved entries are not migrated |
| Slint license forces GPLv3 | Decided up front; iced/GTK4 are permissive fallbacks |
| Slint a11y gaps | Keyboard-first UI; GTK4 fallback if accessibility becomes required |
| Noctalia palette not exactly exportable | Custom palettes exact; others approximated; propose upstream IPC |
| AppImage needs FUSE at runtime | Document `libfuse2` and the `--appimage-extract-and-run` fallback; `.deb` and `.rpm` avoid FUSE |
| Unsigned artifacts, no repository | Publish `SHA256SUMS` with every release; package signing and a repository remain planned. Automatic update is rejected: unsigned artifacts with checksums served from the same origin give no trust anchor, so an in-app self-update would be unsafe |
| Notify-only release check growing into an installer | The check is a read-only API `GET` with no download, execution, or self-replacement (§4); trust is TLS to GitHub plus the public API response, which is also why no automatic update path may exist; implemented with `ureq` 2.12.1 and rustls, HTTPS only, one 5 s request budget, no retries or fallback host |
| Flatpak cannot run host `umbriel` | Deferred: needs a `flatpak-spawn --host` bridge and broad home access (`--filesystem=home`) (§4) |
| Restart-required changes confuse users | Metadata flag, explicit banner, never auto-restart |
| Regex/keybind semantics drift | Validate through Umbriel; test against live IPC data |
| Stale generated metadata | Pinned revision/counts, regression tests, manual upstream check |

## 14. Decided

All five questions raised before M0 are settled; the sections above are authoritative.

1. **License**: GPL-3.0-or-later with Slint 1.19. Slint's GPLv3 option requires it, and
   the copyleft was accepted up front (§3). iced or GTK4 remain the permissive fallback
   only if the license must change, which needs maintainer approval.
2. **Scope**: Umbriel configuration only for v1. Noctalia shell editing is later work
   behind a schema sidecar (§4).
3. **Storage default**: edit the user's files in place, preserving comments and
   formatting, with backups and rollback. No managed override file (§9).
4. **Distribution**: tag-triggered GitHub Releases with prebuilt x86_64 AppImage, `.deb`,
   and `.rpm` artifacts plus SHA-256 checksums are the primary install; the user-local
   installer remains the source option. AUR/Nix are later work, and Flatpak waits on a
   `flatpak-spawn --host` bridge and broad home access (§4, §13).
5. **Branding**: keep the name Vespera and the original star mark, with no Noctalia or
   Umbriel logos, wordmarks, or icons (§3).
