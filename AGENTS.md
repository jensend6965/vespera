# AGENTS.md

## What this project is

Vespera is an unofficial, community-built settings GUI for the
[Umbriel](https://github.com/noctalia-dev/umbriel) Wayland compositor: Rust, Slint UI,
Noctalia v5 visual language. It is **not** part of the Noctalia project, and nothing here
may imply otherwise. `PLAN.md` owns architecture, milestones, licensing, and scope;
`README.md` is the user summary. Status: M0–M3 first pass (schema browser, safe editing,
rules/keybinds/raw, prerequisites, metadata), M4 packaging (prebuilt x86_64
AppImage/.deb/.rpm), and M5 Default Apps (landed); 929 tests; 0.1.1 is the current release;
see `.opencode/STATUS.md`.

## Agent orchestration and routing

Vespera is manager-only: `vespera-orchestrator` plans, sequences, and verifies but never edits or
writes files or runs implementation commands; work goes through `subagent`. `opencode.json`
sets `default_agent` to `vespera-orchestrator` (manager mode by default); others keep `build`.

| Work | Delegate to |
| --- | --- |
| Rust logic, config parsing/writing, validation, atomic writes, undo, CLI, build wiring | `@vespera-dev` |
| Unit tests, Slint UI journeys, config-safety regressions, coverage gaps | `@vespera-tester` |
| Root-causing build, test, runtime, Slint, and config-corruption failures | `@vespera-debugger` |
| Slint layout, components, design tokens, accessibility, visual polish; uses the local `vespera-design-review` skill | `@vespera-ux` |
| Read-only review of config safety, security, branding, licensing, scope, design, tests | `@vespera-reviewer` |
| README, PLAN, STATUS, CREDITS, AGENTS.md, CONTRIBUTING.md, SECURITY.md, .github/, and docs/ updates | `@vespera-docs` |

- Use the smallest specialist set; parallelize independent lanes and sequence `@vespera-debugger`
  → implementers → `@vespera-reviewer` → `@vespera-docs`.
- When a change crosses both lanes, `@vespera-tester` writes the failing test first and
  `@vespera-dev` makes it pass.
- Give each subagent paths, constraints, and acceptance checks; never send secrets, real
  user configs, or unrelated material.
- Delegation is automatic; do not ask the person to invoke subagents by name or arrange
  panes/tabs. Subagents record milestones in `.opencode/STATUS.md` on completion; if a
  subagent cannot edit `.opencode/STATUS.md`, hand the exact status delta to `@vespera-docs`
  before the milestone is called complete.
- Done only when the specialist reports, `@vespera-reviewer` reviews, the new tests failed
  first and now pass, and `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  and `cargo test` pass.

### Process discipline

1. **Scope gate before code.** Anything not listed in `PLAN.md` §4 needs a one-page design
   note and an explicit maintainer decision before implementation. Unscoped features are
   parked, not built.
2. **Spec-first for external formats.** For any file Vespera does not own (`portals.conf`,
   `mimeapps.list`, TOML, `.portal`), read the implementing source and the man page and
   write ten lines of spec before writing a test.
3. **Right-size the lanes.** A small Rust change is `vespera-dev` plus one review. A UI
   change adds `vespera-ux` and journeys. A docs-only change is docs alone, no reviewer.
   Do not run the full six-lane pipeline for one page.
4. **Stop rule at two rejections.** A second rejection means re-scope with the maintainer,
   not a third rewrite. Record the findings either way.
5. **Hard cap per feature**, with escalation to the maintainer when it is reached instead
   of continuing silently.
6. **Never claim approval you were not given.** Report a proposal and wait; a change
   described as approved without an explicit instruction is a process failure.

### Agent configuration and resume

`opencode.json`, `AGENTS.md`, `.opencode/agents/`, `.opencode/skills/`, and
`.opencode/STATUS.md` are intentionally tracked in git. The local `.gitignore` keeps
matching patterns for them so stray local files stay out of the index; these paths were
force-added with `git add -f`. A fresh clone restores the orchestrator configuration, the
specialist roster, and the project skills. New skill files under `.opencode/` still need
`git add -f`.

To resume work after a machine reinstall:

1. Clone the repository.
2. Install Rust as pinned by `rust-toolchain.toml`, plus the build dependencies listed in
   `README.md`.
3. Run `cargo build` and `cargo test`.
4. Read the Checkpoint section of `.opencode/STATUS.md`.
5. Start OpenCode in the repository, so `opencode.json` selects `vespera-orchestrator`.

Any new file added under these ignored paths needs `git add -f` as well.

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
- Validate before publishing a single-file save, and validate after publishing (with
  rollback) when includes, multiple files, or routes are involved; show diagnostics with
  file, line, and column.
- Write atomically, keep a backup, support undo.
- Live preview restores the previous state on cancel or failure.
- Never run privileged operations, invoke silent `sudo`, or restart the session
  automatically.

### Scope

- v1 targets Umbriel configuration; Noctalia shell editing is later work.
- The raw TOML editor is a fallback; do not build a general TOML editor or an
  arbitrary-compositor panel.
- No telemetry, accounts, or network services, with one recorded exception: a read-only
  GitHub Releases API `GET` for this repository to learn the latest published version,
  implemented in `src/update.rs` with `ureq` 2.12.1 and rustls (no OpenSSL or native-tls).
  - Notify-only and user-disableable. With the check off, Vespera makes no outbound
    request at all, including the manual **Check now**.
  - Never download or execute a release artifact, never install or self-replace. The
    `.deb`/`.rpm` install belongs to the package manager, and the UI says so. Opening the
    release page in a browser is the only follow-up.
  - No identifiers, accounts, or usage reporting; the request carries nothing beyond what
    an HTTPS `GET` to the public API entails.
  - Inform and ask by default; nothing acts on the user's system without an explicit user
    action.
  - Failure is quiet: an unreachable API never blocks startup and never spams errors.
  - Trust is TLS to GitHub plus the public API response. Artifacts are unsigned and ship
    only `SHA256SUMS`, so no automatic update path may exist.

## Repository map

| Path | Purpose |
| --- | --- |
| `src/main.rs` | CLI |
| `src/lib.rs` | Test lib |
| `src/app.rs` | UI state |
| `src/edit.rs` | Writes |
| `src/dependencies.rs` | Prereqs |
| `src/mimeapps.rs` | XDG mimeapps reader/writer |
| `src/ini.rs` | Shared INI writer (`mimeapps.list`) |
| `src/desktop_entries.rs` | Desktop-entry/MIME discovery |
| `src/config.rs` | Merge |
| `src/discovery.rs` | Discovery |
| `src/routing.rs` | Routes |
| `src/watch.rs` | Watcher |
| `src/instance.rs` | Lock |
| `src/export.rs` | Export |
| `src/file_picker.rs` | Pickers |
| `src/schema.rs` | Types |
| `src/umbriel.rs` | Adapter |
| `src/update.rs` | Release check |
| `src/metadata.rs` | Metadata |
| `src/theme.rs` | Palette |
| `src/toml_syntax.rs` | Tokenizer |
| `src/test_support.rs` | Test env |
| `ui/*.slint` | UI, tokens |
| `ui/icons/` | Icons |
| `assets/metadata.generated.json` | Generated; do not edit |
| `tests/ui_journeys.rs` | Journeys |
| `tests/metadata_descriptions.rs` | Regressions |
| `tests/packaging.rs` | Packaging consistency |
| `examples/screenshot.rs` | README screenshots (dev only) |
| `tools/gen_metadata.py` | Generator |
| `tools/install-local.sh` | Source installer |
| `tools/package-appimage.sh` | AppImage builder |
| `tools/package-local.sh` | Local package build |
| `tools/verify-packages.sh` | Artifact checks |
| `tools/check-window-max-size.sh` | Size check |
| `Cargo.toml` | Manifest; `.deb`/`.rpm` metadata |
| `data/` | Desktop, icon |
| `docs/` | Screenshots |
| `docs/DESIGN.md` | Design |
| `CONTRIBUTING.md` | Contribution policy |
| `SECURITY.md` | Vulnerability reporting |
| `.github/workflows/release.yml` | Tag-triggered release build and publish |
| `.github/` | CI and issue templates |
| `PLAN.md` | Architecture |
| `.opencode/STATUS.md` | State |
| `CHANGELOG.md` | Release notes |
| `CREDITS.md` | Credits |
| `LICENSES/` | Third-party MIT/MPL notices |
| `opencode.json` | Manager agent |
| `.opencode/agents/` | Subagents |
| `.opencode/skills/` | Project skills (design review) |

The Default Apps backend (`src/mimeapps.rs`, `src/ini.rs`, `src/desktop_entries.rs`) is
committed as `2ddfc04`, and its page (`ui/app.slint`) as `ff8073c`; the page is
user-visible. `src/ini.rs` is the shared byte-preserving INI writer.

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

Packaged artifacts build the `dist` profile (`lto = "thin"`, `codegen-units = 1`) into
`target/dist/vespera`; `cargo build --release` and `tools/install-local.sh` stay on the
fast `release` profile, which pays no LTO.

Build local packages into `target/package/`:

```sh
tools/package-local.sh --verify
```

Cut a release by pushing a `v<version>` tag that matches the version in `Cargo.toml`;
`.github/workflows/release.yml` tests, builds, verifies, and attaches the x86_64
AppImage/.deb/.rpm artifacts with `SHA256SUMS`. `workflow_dispatch` builds without
publishing.

- Release notes and `CHANGELOG.md` entries state user-facing changes and required actions
  only; install steps, FUSE/glibc floors, package-manager caveats, and Flatpak status
  belong in `README.md`.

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

### Tests

- Test-Driven Development is required: every behavior change in `src/` or `ui/` starts
  with a test that fails for the right reason, then the change, then the green run;
  test-first, not test-after.
- Every bug fix lands with a regression test that fails before the fix and names the bug;
  a fix without one is incomplete.
- Config-safety behavior (pre-publish single-file validation, post-publish validation and
  rollback, atomic write, backup, crash recovery, preview restore) never changes without a
  test that would fail if the guarantee regressed.

### Working style

- Report findings precisely and up front; no long explanations unless asked.
- When a documented behavior forces a UX decision, ask before shipping it.
- Verify Umbriel work against the local checkout and the running binary's revision.
- Minimal-code and terseness tooling never outranks tests, config safety, or evidence:
  tests, validation, atomic writes, backups, rollback, crash recovery, and accessibility
  are never minimized away, and test/build output is quoted verbatim.
- Follow [Process discipline](#process-discipline) before starting work: the scope gate,
  spec-first for external formats, lane sizing, the two-rejection stop rule, and approval
  claims.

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
  behavior changes or record them in `.opencode/STATUS.md`.
- Keep revision and counts in `.opencode/STATUS.md`, `PLAN.md`, and `README.md` in step.

## Documentation

- Update `README.md` for user-visible status, build steps, or screenshots; `PLAN.md` for
  architecture or milestones; `.opencode/STATUS.md` for state; `CREDITS.md` for new
  third-party material.
- Do not duplicate the full plan into the README; keep the disclaimer in README and About.
- Contribution and security docs (`CONTRIBUTING.md`, `SECURITY.md`, `.github/`) follow the
  same policy: issues welcome, pull requests not accepted for now.

## Before finishing

1. Run formatting, clippy, and tests; confirm new tests failed first and passed after, and
   no third-party logos, icons, or unlicensed assets were added.
2. Confirm attribution in `CREDITS.md`, metadata matches the installed schema (regenerate if moved), and
   no implied affiliation.
3. For a UI or layout change, render and inspect the affected screen before calling it
   done: build the app or run `examples/screenshot.rs --section <id>` to capture it, then
   look at the image and confirm alignment, overlap, and clipping. A green test suite is
   not visual proof; journeys assert geometry, not pixels.
4. Summarize changes and follow-up in the commit or issue summary.
