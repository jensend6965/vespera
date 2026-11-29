# AGENTS.md

## What this project is

Vespera is an unofficial, community-built settings GUI for the
[Umbriel](https://github.com/noctalia-dev/umbriel) Wayland compositor: Rust, Slint UI,
Noctalia v5 visual language. It is **not** part of the Noctalia project, and nothing here
may imply otherwise. `PLAN.md` owns architecture, milestones, licensing, and scope;
`README.md` is the user summary. Status: M0–M3 first pass (schema browser, safe editing,
rules/keybinds/raw, prerequisites, metadata); see `STATUS.md`.

## Agent orchestration and routing

Vespera is manager-only: `orchestrator` plans, sequences, and verifies but never edits or
writes files or runs implementation commands; work goes through `subagent`. `opencode.json`
sets `default_agent` to `orchestrator` (manager mode by default); others keep `build`.

| Work | Delegate to |
| --- | --- |
| Rust logic, config parsing/writing, validation, atomic writes, undo, CLI, build wiring | `@rust-dev` |
| Unit tests, Slint UI journeys, config-safety regressions, coverage gaps | `@tester` |
| Root-causing build, test, runtime, Slint, and config-corruption failures | `@debugger` |
| Slint layout, components, design tokens, accessibility, visual polish | `@ux-ui` |
| Read-only review of config safety, security, branding, licensing, scope, design, tests | `@reviewer` |
| README, PLAN, STATUS, CREDITS, AGENTS.md, CONTRIBUTING.md, SECURITY.md, .github/, and docs/ updates | `@docs` |

- Use the smallest specialist set; parallelize independent lanes and sequence `@debugger`
  → implementers → `@reviewer` → `@docs`.
- Give each subagent paths, constraints, and acceptance checks; never send secrets, real
  user configs, or unrelated material.
- Delegation is automatic; do not ask the person to invoke subagents by name or arrange
  panes/tabs. Subagents record milestones in `STATUS.md` on completion; if a subagent
  cannot edit `STATUS.md`, hand the exact status delta to `@docs` before the milestone is
  called complete.
- Done only when the specialist reports, `@reviewer` reviews, and fmt/clippy/test pass.

## Non-negotiable rules

### Independence and branding

- Keep the README disclaimer intact: unofficial, not affiliated with or endorsed by the
  Noctalia or Umbriel projects. Mirror it in the About page.
- Never describe Vespera as official, endorsed, maintained by, or part of the family.
- Never add Noctalia or Umbriel logos, wordmarks, or app icons to the app, README,
  screenshots, packaging, or test fixtures; use an original Vespera mark, and never use
  third-party-branded screenshots as promotional assets.
- Nominative references ("Noctalia palette", "configures Umbriel") are fine; implying
  endorsement is not. If unclear, raise it in the
  [Noctalia Discord](https://discord.noctalia.dev) before shipping; MIT needs no permission,
  but a heads-up preserves goodwill.

### Licensing and provenance

- Vespera is GPL-3.0-or-later; dependencies must be GPL-compatible, no proprietary runtime
  dependencies, and no license change without maintainer approval.
- Reused MIT code, tokens, or snippets keep the original copyright and permission notice,
  name their source file/project beside the copy, and are recorded in `CREDITS.md`.
- Use assets (icons, artwork, fonts, screenshots) only when their license permits it.

### Config safety

- Vespera never corrupts a hand-written config: preserve comments, ordering, and formatting;
  never round-trip through `toml::Value`.
- Validate before saving; show diagnostics with file, line, and column.
- Write atomically, keep a backup, support undo.
- Live preview restores the previous state on cancel or failure.
- Never run privileged operations, invoke silent `sudo`, or restart the session
  automatically.

### Scope

- v1 targets Umbriel configuration; Noctalia shell editing is later work.
- The raw TOML editor is a fallback; do not build a general TOML editor or an
  arbitrary-compositor panel.
- No telemetry, accounts, or network services.

## Repository map

| Path | Purpose |
| --- | --- |
| `src/main.rs` | CLI |
| `src/lib.rs` | Test lib |
| `src/app.rs` | UI state |
| `src/edit.rs` | Writes |
| `src/dependencies.rs` | Prereqs |
| `src/config.rs` | Merge |
| `src/discovery.rs` | Discovery |
| `src/routing.rs` | Routes |
| `src/watch.rs` | Watcher |
| `src/instance.rs` | Lock |
| `src/export.rs` | Export |
| `src/file_picker.rs` | Pickers |
| `src/schema.rs` | Types |
| `src/umbriel.rs` | Adapter |
| `src/metadata.rs` | Metadata |
| `src/theme.rs` | Palette |
| `src/toml_syntax.rs` | Tokenizer |
| `src/test_support.rs` | Test env |
| `ui/*.slint` | UI, tokens |
| `ui/icons/` | Icons |
| `assets/metadata.generated.json` | Generated; do not edit |
| `tests/ui_journeys.rs` | Journeys |
| `tests/metadata_descriptions.rs` | Regressions |
| `examples/screenshot.rs` | README screenshots (dev only) |
| `tools/gen_metadata.py` | Generator |
| `tools/install-local.sh` | Installer |
| `tools/check-window-max-size.sh` | Size check |
| `data/` | Desktop, icon |
| `docs/` | Screenshots |
| `docs/DESIGN.md` | Design |
| `CONTRIBUTING.md` | Contribution policy |
| `SECURITY.md` | Vulnerability reporting |
| `.github/` | CI and issue templates |
| `PLAN.md` | Architecture |
| `STATUS.md` | State |
| `CREDITS.md` | Credits |
| `LICENSES/` | Third-party MIT notices |
| `opencode.json` | Orchestrator |
| `.opencode/agents/` | Subagents |

## Build, run, and check

```sh
cargo build
cargo run
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

```sh
cargo run -- --section appearance
cargo run -- --section window_rule --advanced
cargo run -- --query blur
cargo run -- --config ~/.config/umbriel/config.toml --umbriel /usr/bin/umbriel
```

Environment: `VESPERA_CONFIG`, `VESPERA_UMBRIEL`, `UMBRIEL_BIN`, `RUST_LOG`.

Regenerate descriptions from an Umbriel checkout:

```sh
tools/gen_metadata.py \
  --docs ../umbriel/docs/user \
  --out assets/metadata.generated.json
```

Needs Wayland or winit; `build.rs` compiles Slint (`ui/app.slint` errors).

## Conventions

- Rust 2024, `rustfmt`, no `unsafe` unless documented and unavoidable; `anyhow` at the
  boundary, `thiserror` for typed errors, `tracing` for logs (`println!` only for CLI output).
- UI text/layout live in `ui/*.slint`; behavior/state in `src/app.rs`. Prefer
  `ui/theme.slint` tokens and follow `docs/DESIGN.md`; literals in `ui/*.slint` are a defect.
  UI work owns `ui/`, logic work owns `src/`.
- Keep values schema-driven; add curated metadata in `src/metadata.rs`, never by editing
  generated assets.
- Stay compact and comment-light; preserve provenance comments on reused MIT material.

### Working style

- Report findings precisely and up front; no long explanations unless asked.
- When a documented behavior forces a UX decision, ask before shipping it.
- Verify Umbriel work against the local checkout and the running binary's revision.

### Upstream Umbriel docs

Umbriel's docs are authoritative for descriptions, labels, defaults, enums, and matchers;
a stale asset is a correctness bug.

- Before changing those or derived UI copy, compare `revision` from
  `umbriel config schema --json` with `umbriel_revision` in
  `assets/metadata.generated.json`; if they differ, inspect
  `git -C ../umbriel log --oneline <pinned-revision>..HEAD -- docs/user` and
  `git -C ../umbriel diff --stat <pinned-revision>..HEAD -- docs/user`.
- Regenerate with
  `tools/gen_metadata.py --docs ../umbriel/docs/user --out assets/metadata.generated.json`;
  never hand-edit the asset.
- Take text and semantics from the docs, delete stale text, and update contradicting
  overrides. A page split also needs `SECTION_FROM_FILE` and the pins in
  `tests/metadata_descriptions.rs`; re-running alone is not enough. Implement
  behavior changes or record them in `STATUS.md`.
- Keep revision and counts in `STATUS.md`, `PLAN.md`, and `README.md` in step.

## Documentation

- Update `README.md` for user-visible status, build steps, or screenshots; `PLAN.md` for
  architecture or milestones; `STATUS.md` for state; `CREDITS.md` for new third-party
  material.
- Do not duplicate the full plan into the README; keep the disclaimer in README and About.
- Contribution and security docs (`CONTRIBUTING.md`, `SECURITY.md`, `.github/`) follow the
  same policy: issues welcome, pull requests not accepted for now.

## Before finishing

1. Run formatting, clippy, and tests; confirm no third-party logos, icons, or unlicensed
   assets were added.
2. Confirm attribution in `CREDITS.md`, metadata matches the installed schema (regenerate if moved), and
   no implied affiliation.
3. Summarize changes and follow-up in the commit or issue summary.
