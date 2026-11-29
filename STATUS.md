# Vespera — project status and handoff

Last updated: 2026-11-30

**State:** M0–M3 first pass implemented, including raw TOML syntax highlighting.
549 tests: 284 unit, 3 metadata-description integration, 262 headless UI journeys.
One `AppWindow`; no packaging. `PLAN.md` owns architecture and decisions.

## Where it lives

- Project: this repository root (git).
- `PLAN.md` architecture/milestones; `README.md` user summary; `CREDITS.md` credits;
  `docs/` screenshots; `docs/DESIGN.md` design truth.
- Build/run: `cargo build`, `cargo run`; install with `tools/install-local.sh`.

## Distribution and contribution

Public GitHub repository, user-local install only: no distro packaging, Flatpak, or
release build yet. Issue reports and feature requests are welcome; pull requests are
not accepted for now.

## Landed

Newest first; details in git. Constraints: [Invariants](#invariants).

| Date | Item |
| --- | --- |
| 2026-11-30 | README screenshots regenerated from a synthetic demo config via the dev-only `examples/screenshot.rs` (current schema/revision); `png` is a dev-dependency only. |
| 2026-11-29 | Raw TOML highlighting: `src/toml_syntax.rs`, `RawTokenRun` overlay, steady caret, exact-text saves. |
| 2026-11-29 | Raw editor on `TextInput` + `FlatScrollView`: gutter, caret band, follow scrolling, PageUp/PageDown, deferred jump, horizontal scrollbar. |
| 2026-11-29 | About page after Diagnostics: version/license, exact README disclaimer, credits, no third-party artwork. |
| 2026-11-29 | Sidebar reveals the active section; re-applies on `max-scroll`/height. |
| 2026-11-29 | Metadata refreshed for Umbriel 0.1.0 revision `360edb827c2d`; generator page map and comma-grouped keys. |
| 2026-11-29 | File Routing rows disable while blocked; `route_dirty` excluded. |
| 2026-11-27 | Slider value box and range badges; corrected-bounds clamping. |
| 2026-11-27 | Prerequisites hide same-page dependents; cross-file/runtime ones show `Needs …` + notice. |
| 2026-11-25 | Adaptive page column; workspace Dynamic/Fixed/Named model; inventory never previews. |
| 2026-11-25 | Paged keybind list/detail; `window-max-width`, shell/panel/header width fixes; test isolation. |
| 2026-11-24 | Focused New keybind / Change action / Change chord editors. |
| 2026-11-23 | Watcher; discovery/ignore/inventory/export; routing picker and main-config routing; action presets. |
| 2026-11-21 | Single-instance lock; headless Slint journeys (M3.1). |
| 2026-11-19 | M0–M3 first pass: schema browser, safe editing, rules, keybinds, raw editor. |

## What works

| Area | State |
| --- | --- |
| Foundation | Rust 2024, Slint 1.19 (GPLv3 option), GPL-3.0-or-later; live schema (`umbriel config schema --json`): 580 entries / 484 leaves / 23 sections; merge of main, `include.files`, and `include.optional.files` with Umbriel rules and per-leaf/rule provenance. |
| Theming and shell | Noctalia palette from generated GTK CSS with Qt fallback; token-only `ui/theme.slint` (`docs/DESIGN.md` is design truth); radii follow `appearance.corner_radius`; original `ui/icons/`; flat rows in bordered group panels, accordion tabs, search, Advanced gating, wrapping header, 1180×780 preferred / 920×600 minimum, `dev.vespera.Vespera` app id, single-instance lock. |
| Pages | Dashboard, Diagnostics, About (`--section about`), per-output tabs, inline string arrays; descriptions from Umbriel's MIT docs plus `src/metadata.rs`. |
| Editing | Toggle, enum stepper, slider, number/text, color + swatch, string array; slider value box and range badge (not on read-only, table, or workspace-count rows); `config set` preview with per-key restore; `toml_edit` comment-preserving writes to the owner file with idempotent markers; raw saves exact text. |
| Save safety | Revalidate eligible pending values, atomic replace, backup, post-write `config validate` with rollback, undo/redo, per-row revert, restart badge, close guard, crash-recovering preview journal; no privileged operations, auto-restart, telemetry, or network. |
| External changes | 1 s watcher over main/includes/missing includes/sidecar; conflict banner; explicit Refresh and Discard changes & Refresh; pre-write check. |
| Routing | Sidecar destinations beside the main config; portal Browse; include added on save or first routed write; main-config route with badge/ordering notice; rows disable while blocked. |
| Prerequisites | Static table in `src/dependencies.rs`; same-page off switch hides dependents, cross-file/runtime prerequisites keep the row with `Needs …` + notice, configured/pending rows never hide, informational notices have no badge, all-hidden groups drop; Raw, Diagnostics, and keybinds are not gated. |
| Workspace inventory | `output.<name>.workspaces` is Dynamic (`"dynamic"`/omitted), Fixed count (1–64), or Named list (1–64 unique non-empty); non-inventory values show `Invalid value`; `min_workspaces` requires dynamic; model switches are pending edits and inventory keys never preview. |
| Config files | Discovery of unloaded `.toml` files with whole-file **Load** or **Ignore**; ignore manifest `$XDG_STATE_HOME/vespera/discovered.json`; Dashboard status list, **Rescan**, **Open folder**, **Export copy**. |
| Rules | Window, layer, workspace, scratchpad, security-context; draft adds, delete, same-file reorder (cross-file refused); window and layer rules show live match counts; apply-only. |
| Keybinds | Paged list/detail with search; focused New/Change action/Change chord editors; recorder; catalog from `umbriel msg --help` with a live/curated argument composer; exact duplicates block and normalized duplicates warn; no preview. |
| Raw TOML | Exact-text editor with gutter, caret band, horizontal scrollbar; display-only highlighting for headers, keys, operators, strings, numbers, booleans, dates, comments, plain; syntax check before write, validation with rollback, diagnostics jump. |

## Verification

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build
```

CI runs all four (`.github/workflows/ci.yml`). 549 tests pass (284 unit, 3
metadata-description integration, 262 headless journeys), none failing or ignored;
journeys use the compiled Slint accessibility tree and need no display.

| Suite | Covers |
| --- | --- |
| Unit (`src/*.rs`) | Merge, comment preservation, rollback, includes, history, validation, routing, discovery/ignore, export, theme, tokenizer, prerequisites, chord normalization, action parsing. |
| `tests/metadata_descriptions.rs` | Generated descriptions, page map, parent-leaf sharing, removed options, pinned `0.1.0` / `360edb827c2d` and 301-description count. |
| `tests/ui_journeys.rs` | Navigation/search, control edits, undo/redo/reset/discard/save, accordion, Advanced, rule drafts/matches, keybind pages/composer, raw gutter/highlighting/jumps, diagnostics, close guard, routing, discovery/inventory/export, conflicts, layout stability, About, workspace models. |

Journey names are in the suite; limits: [Known gaps](#known-gaps-and-issues).

## Known gaps and issues

### High priority

- **No distro packaging.** `tools/install-local.sh` installs the binary, desktop entry,
  and icon under `$XDG_BIN_HOME`/`$XDG_DATA_HOME` (default `$HOME/.local`); no AUR/Nix
  package, Flatpak, or release build.

### Functional gaps

- Maps, float/int arrays, and other complex list-valued settings are read-only; string
  arrays are editable. No Noctalia shell config editing.
- No config creation when `~/.config/umbriel/config.toml` is missing; editing is
  disabled.
- No cross-file rule reordering; it needs a consolidation flow. Match testers do not
  evaluate layout / alone / only-window / cast-target / at-startup selectors.
- An existing binding whose action form the composer cannot represent must be edited in
  Raw TOML; the keybind pages have no inline action field.
- Catalog presets are live/curated, not saved named presets. The workspace **Name**
  toggle lives only in the composed action. Effect `<name>` does not filter by
  `compiled`/`failed`; typed values in a curated domain are checked by Umbriel at
  save/apply, not inline.
- Raw highlighting stops above 400 lines and renders a tab or non-ASCII line as plain
  text. The caret does not blink, the seven syntax hues stay fixed apart from `raw-ink`,
  and a comma-less single array-element line such as `[1]` inside a multi-line array
  can highlight as a table header. Display-only; no write impact.
- A single `AppWindow`; no multi-window support. No profiles, preset import/export,
  bulk rule editors, or diff view.
- Accessibility is basic: core controls expose roles, labels, and default actions, but
  keyboard navigation and screen-reader coverage remain partial. No localization.
- Workspace inventory keys have no live preview by design. Named → Fixed → Named
  re-seeds numeric names; Undo/Reset restores the previous names, but the seed is not
  preserved.
- Metadata coverage is 301 of 484 leaves (62%); the rest use heuristics, with the
  largest holes in per-event `animation.*` and the `scratchpad`, `workspace`, and
  `input` families. Tests never compare the asset with the installed schema; CI has no
  Umbriel, so the manual revision check in `AGENTS.md` catches staleness.

### Option prerequisites

- Cross-rule precedence is not modeled for per-rule title-bar buttons, scrolling-column
  order, rule blur sub-rows, or the output scrolling extent; configured rows stay
  visible.
- Gating is static: HDR, VRR, tearing, and output capability are not checked against
  live state, so related rows keep their notice. `default_scrolling_extent` can warn
  when only some workspaces use the scrolling layout, and an inherited workspace layout
  mode always carries a notice, even when it matches.
- Dropping a group's last row rebuilds the model and resets focus/scroll.
  `any_window_rule_sets` rescans every window rule per global row (linear; fine for
  typical configs). The narrow rule pane wraps to a two-line title block when a notice
  or range badge is present; a journey verifies this rather than a fixed height.
- Informational notices intentionally have no badge and use the accent family, not
  `error`.

### Config files

- No content preview or diff in the inventory; summaries only. Only `.toml` files are
  considered, and the inventory does not validate until Load. Exports are copies, not
  archives.
- The ignore manifest is local state and does not travel with hand-copied dotfiles
  (the Dashboard export copies the current manifest).
- The portal may be unavailable: Open folder falls back to `xdg-open` then `gio`;
  export falls back to the state directory.
- A missing non-main destination defers its include to the first routed write; in the
  Noctalia layout that write is refused rather than pre-warned. File Routing disables
  Browse and the path field together while pending edits or a dirty raw buffer block
  routing, although the callbacks would accept a draft.
- Noctalia rewrites `[include.optional]` order on each theme apply, so only the main
  config is durable for its window rules. The optional-include fallback misses a file
  first loaded as required then listed optional, and a required include nested inside
  an optional one.

### UX polish

- No confirmation when reloading raw content and discarding edits (the button is
  explicit); no "remove key from file" reset (per-row revert removes pending edits
  only); no hover tooltips for paths or reset buttons; no Save/Discard/Cancel close
  prompt (close is refused).

### Test harness limits

- The testing backend does not materialize clipped items, so fully scrolled-out
  sidebar rows are absent; reveal is asserted via `absolute_position()` after
  `invoke_select_section`.
- `TempHome` and `TestApp` own `XDG_STATE_HOME` under one process-wide `ENV_LOCK`;
  roots are name-keyed and retained, and reserved roots hide crash-journal recovery.
  The `ExecutableFileBusy` retry is `#[cfg(test)]` for lib tests only; journeys use a
  serial mutex. The headless backend reports 1180×780 while laying out at 800×600, so
  geometry tests call `set_size`.
- Journeys render no pixels: highlighting asserts kinds/columns, geometry, saved bytes,
  and accessibility, never rendered ink. IME preedit and context-menu enablement are
  unasserted; `RawTokenRun` labels can still match text queries.
- `tools/check-window-max-size.sh` is manual and Wayland-only, asserts width only, and
  skips when `WAYLAND_DISPLAY`, `umbriel`, or `timeout` is missing.

## Recommended next steps

1. **Packaging and robustness** — keyboard navigation and focus order; release profile,
   desktop/icon install, AUR/Nix; keep headless journeys in CI and add a separate
   screenshot job for layout/palette regressions.
2. **Raw editor polish** — highlight opt-out or per-theme hue tuning if fixed hues
   prove limiting.
3. **Keybind polish** — conflict details (binding, submap, source file); saved named
   presets if live/curated ones prove insufficient.
4. **Rule completeness** — cross-file consolidation, full match evaluator, bulk
   add/import.
5. **Longer term** — maps/array editors, Noctalia config schema sidecar,
   profiles/export/diff, accessibility and i18n.

## Developer notes

### Key files

| Path | Purpose |
| --- | --- |
| `src/main.rs`, `src/lib.rs` | CLI/logging/instance entry; library target for tests. |
| `src/app.rs` | UI state, callbacks, search, raw editor, rule/keybind models. |
| `src/edit.rs`, `src/config.rs` | Preview/save/journal/rollback/doc edits; merge and provenance. |
| `src/dependencies.rs`, `src/toml_syntax.rs` | Prerequisite table/gating; display-only tokenizer. |
| `src/routing.rs`, `src/discovery.rs`, `src/export.rs` | Route sidecar; discovery/ignores; export. |
| `src/file_picker.rs`, `src/watch.rs`, `src/instance.rs` | Portal pickers; watcher; instance lock. |
| `src/schema.rs`, `src/metadata.rs`, `src/umbriel.rs` | Schema; metadata; Umbriel CLI/JSON/catalog. |
| `src/theme.rs`, `src/test_support.rs`, `tests/support/mod.rs` | Palette; test env; journey harness. |
| `ui/app.slint`, `ui/components.slint`, `ui/theme.slint` | Pages; controls/editors/overlay; tokens. |
| `tools/gen_metadata.py`, `tools/install-local.sh`, `tools/check-window-max-size.sh` | Descriptions; install; max-size check. |
| `examples/screenshot.rs` | Dev-only README screenshot capture (not built into the app). |

### Invariants

- **Never write through `toml::Value`.** Field writes use `toml_edit`; raw saves write
  exact text after syntax checking.
- **Syntax tokens are display-only.** `src/toml_syntax.rs` never feeds a write path;
  its degradation (empty above 400 lines, plain tab/non-ASCII lines) must never change
  the buffer or a save.
- **`RawHighlightCache` is per-window.** `App::attach` clears it so a second window
  re-applies its own models.
- **Every write is validated and backed up.** Field writes revalidate eligible pending
  values, then post-write validation rolls back on failure.
- **Preview overrides must be restored** on discard, undo, failure, save, and clean
  close; the journal covers crashes.
- **Inventory keys never preview.** `output.<name>.workspaces` and `.min_workspaces`
  skip `config set` and pre-save revalidation; only the staged write and post-write
  validation gate them.
- **Row display path != edit key.** `RowItem.path` is display (`path · type`);
  `RowItem.key` is the edit path.
- **Group targets must be canonicalized** with `canonical_target`; mixing
  `config.root` with canonical includes creates two groups and silently overwrites
  edits.
- **Reorder applies after field edits and before deletes.** Deletes run in descending
  index order; cross-file reordering is refused.
- **Rule table positions matter in `toml_edit`.** After reordering, set each table's
  `doc_position` or serialization keeps the old order.
- **Keybind deletes run before other keybind edits per document.** A rename into a
  pending-deleted chord carries a same-document `replace_target`, set from the pending
  delete alone, so shadowed chords reconcile.
- **Every page branch and conditionally rebuilt shell binds `width: root.main_width`,
  never `width: 100%`.** A percentage re-resolves against a banner-constrained column
  and collapses the page.
- **The page column is capped and centered.** `page-gutter` is
  `max(page-padding, (main_width - content-max-width) / 2)`; content uses
  `content-inner-width`. Header body, tabs, and banners use `page-gutter`. Do not
  reintroduce `page-inner-width` or full-bleed content.
- **A panel wrapping a nested layout takes an explicit width from
  `root.content-inner-width`, never only a stretch.** Slint derives the cell maximum
  from content, so short content clamps the panel. Test panel widths by panel id.
- **The keybind detail summary comes from unfiltered rows**, and **Delete uses
  `keybind_detail_chord`**, never a chord parsed from the breadcrumb.
- **`window-max-width` must stay unbounded enough for any page shell.** A fixed-width
  shell's finite maximum otherwise becomes the winit maximum and pins the window when
  maximized or tiled.
- **Raw dirty and pending edits are mutually exclusive** in the UI.

### Regenerate metadata

```sh
tools/gen_metadata.py \
  --docs ../umbriel/docs/user \
  --out assets/metadata.generated.json
```

The generator reads `umbriel config schema --json` (or `--schema`) and records
`umbriel_version`/`umbriel_revision`. Never hand-edit the asset. Upstream procedure:
compare `revision` from `umbriel config schema --json` with `umbriel_revision`, inspect
`git -C ../umbriel log --oneline <rev>..HEAD -- docs/user` and
`git -C ../umbriel diff --stat <rev>..HEAD -- docs/user`, update `SECTION_FROM_FILE`
for page splits, regenerate, and update the pins in `tests/metadata_descriptions.rs`.

### Environment

- Runs as a Wayland client under Umbriel; `umbriel` is a runtime dependency.
- Live config: `~/.config/umbriel/config.toml` plus includes.
- Preview journal: `$XDG_STATE_HOME/vespera/preview-journal.json`.
- Backups: `$XDG_STATE_HOME/vespera/backups/`.
- Ignore manifest: `$XDG_STATE_HOME/vespera/discovered.json`.
- Instance lock: `$XDG_RUNTIME_DIR/vespera.lock`, falling back to
  `$XDG_CACHE_HOME/vespera/instance.lock`.
- Max-size check: `tools/check-window-max-size.sh` (Wayland only;
  `VESPERA_MAX_SIZE_SECONDS` timeout, default 5 s).

## Open decisions

- Keep GPLv3 (required for free Slint) or move to iced/GTK4 for a permissive license.
- Packaging order: source/AUR/Nix vs Flatpak.
- Whether the seven fixed syntax hues should follow the palette.
- Whether to add a Noctalia config schema sidecar and edit the shell config.
