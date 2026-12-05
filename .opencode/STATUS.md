# Vespera — project status and handoff

Last updated: 2026-12-06

**State:** M0–M3 first pass implemented, including raw TOML syntax highlighting. M5
desktop integration: the Default Apps backend and page are landed and approved. 929 tests:
516 unit, 3 metadata-description integration, 37 packaging consistency, and 373 headless
UI journeys. One `AppWindow`; prebuilt x86_64 AppImage/.deb/.rpm releases. `PLAN.md` owns
architecture and decisions. 0.1.1 is released: release commit `3771fec` ("release: 0.1.1"),
annotated tag `v0.1.1` (`ca2a9ba`) is pushed, release run `47524093950` succeeded, and
`Vespera v0.1.1` is GitHub Latest with its four assets; `v0.1.0` remains present but is no
longer Latest. Current local HEAD and `origin/main` are `d4a954d` ("docs: record the 0.1.1
release"). The design-review skill change is the uncommitted docs/agent-config follow-up.
The Portals page was dropped and is parked with no milestone ([Parked work](#parked-work)).

## Checkpoint

Checkpoint: the 0.1.1 release commit is `3771fec` (2026-12-05, "release: 0.1.1");
annotated tag `v0.1.1` (`ca2a9ba9b0f1ae577c4582e7bf298d058e48fa8d`) dereferences to it
and is pushed. Current local HEAD and `origin/main` are `d4a954d` ("docs: record the
0.1.1 release"). The design-review skill change is uncommitted.

### 0.1.1 release checkpoint

GitHub release `Vespera v0.1.1` is published (`draft: false`, `prerelease: false`) at
2026-12-05T13:27:06Z and `/releases/latest` resolves to v0.1.1; `v0.1.0` remains present
but is no longer Latest. Release run `47524093950` (tag push `v0.1.1`) succeeded in 10m50s
(13:16:22Z–13:27:12Z): "Build and verify packages" 10m31s, "Publish GitHub Release" 12s
(checkout → download → curated notes → publish), and `Test (cargo test --locked)` passed.
Companion CI on the same SHA passed fmt, clippy, build, and test. The release is not
immutable (deferred hardening).

The release body is the curated `CHANGELOG.md` `[0.1.1]` section (134 lines), including the
wheel action-required note, with no generated notes or install sections; only the heading was
stripped and blank lines differ. Exactly four assets were published; each SHA-256 matches the
GitHub API digest, `SHA256SUMS`, and an independent download-and-check:

| Asset | Bytes | SHA-256 |
| --- | --- | --- |
| `vespera-0.1.1-x86_64.AppImage` | 14,326,264 | `789cf59df1b63e5e752b760a584272c68fee929e89160c6f5d632faa12243157` |
| `vespera_0.1.1_amd64.deb` | 10,524,460 | `13ebeddde624410dbd727ae864bdbd9ea6af72901352583094a5f2ae81086dd9` |
| `vespera-0.1.1-1.x86_64.rpm` | 11,362,916 | `905cdb31628f2b429125841cb632098a391e4f9234f17d7c802118fd85713075` |
| `SHA256SUMS` | 279 | `dc7494eb49c6b98876f3cedfe7eac37687baccc6a271a42043c667335c735e93` |

The same-commit CI refresh of the `continuous` prerelease carries 0.1.1 filenames; its
AppImage and `.deb` are byte-identical to the release assets, while its RPM is 7 bytes larger
(11,362,923 vs 11,362,916) per the documented runner nondeterminism, and each asset matches
its own `SHA256SUMS`.

### Release gate

The released 0.1.1 gate is 929 tests (516 unit, 3 metadata-description, 37 packaging
consistency, 373 headless journeys), 0 failed, 0 ignored; the release workflow's
`Test (cargo test --locked)` passed, and companion CI passed `cargo fmt --check`,
`cargo clippy --all-targets -- -D warnings`, build, and test.
Earlier gates: `f20746a` carried the seven packaging tests added by `30b6904`;
`2ddfc04` carried 875 tests (506 unit, 3 metadata-description, 29 for packaging
consistency, 337 headless journeys).
`f4df38d` carried 788 tests (424 unit, 3 metadata-description, 24 packaging consistency,
337 headless journeys). `2543c3c` carried the `af44093` gate: 765 tests (404 unit, 3
metadata-description, 24 packaging consistency, 334 headless journeys). Commit `3464ed8`
carried 763 tests (404 unit, 3 metadata-description, 22 packaging consistency, 334 headless
journeys).

### Historical 0.1.0 artifacts

CI run `46984264784` on `25b3f7b` passed: the `fmt, clippy, build, test` job took 7m16s,
then `Build packages` verified, uploaded, and published. Publish created the `continuous`
prerelease, a prerelease rather than Latest, with four assets: `SHA256SUMS` (279 B),
`vespera-0.1.0-x86_64.AppImage` (14,076,408 B), `vespera_0.1.0_amd64.deb` (9,811,048 B),
and `vespera-0.1.0-1.x86_64.rpm` (11,150,290 B). Its body reads "Automated unsigned build
of main at 25b3f7bd1358562012046f65079884fe057a36b3. Verify SHA256SUMS before use. Stable
releases use version tags." At the time, `v0.1.0` was Latest and untouched; `v0.1.1`
succeeded it on 2026-12-05, and `v0.1.0` remains present but is no longer Latest. The
v0.1.0 release object was recreated after publication, so `v0.1.1` is the stable anchor;
never move a published tag.

The earlier `72077e1` run (`46947805652`, 13m46s) passed both jobs and predates the
`continuous` prerelease.

| Artifact | SHA-256 | Bytes |
| --- | --- | --- |
| `vespera-0.1.0-x86_64.AppImage` | `139ac3b0fdaeea481d0a254baf559bb224055048d4a24487f9423b9cba9e3a86` | 14,060,024 |
| `vespera_0.1.0_amd64.deb` | `161fa19fc2f3bbaa04259a86edb35a7c6e3a1c4a5802bc3179205dbc96d442e8` | 9,791,876 |
| `vespera-0.1.0-1.x86_64.rpm` | `b597323c6822f46f6d160b140952b01092389f40f483f08688a5f0c6990f14dd` | 11,129,480 |

These hashes describe the 0.1.0 release and are historical; the 0.1.1 assets are recorded
above. Release notes state user-facing changes and required actions only; install steps and
platform requirements stay in `README.md` (`CONTRIBUTING.md`, `AGENTS.md`).

### Environment

Environment at 0.1.1: the project host is RakuOS 45 (Fedora 45 base, immutable bootc
image, packages layered with `rum`); the toolchain and build-dependency install is in the
Landed table. The installed `umbriel` is 0.1.0 at revision `b111b9e3ff63` (commit
`2026-12-03`). `umbriel config schema --json` reports 586 entries / 490 leaves / 23
sections, and all 307 generated descriptions resolve to installed paths. The pinned
metadata revision matches the installed schema, so the Dashboard **Metadata** pill reads
"matches".

## Where it lives

- Project: this repository root (git).
- Handoff note: this file, `.opencode/STATUS.md`, and the agent configuration
  (`opencode.json`, `AGENTS.md`, `.opencode/agents/`) are intentionally tracked in git.
  `.gitignore` keeps matching patterns so stray local files stay out of the index; new
  files under those paths need `git add -f`.
- `PLAN.md` architecture/milestones; `README.md` user summary; `CREDITS.md` credits;
  `docs/` screenshots; `docs/DESIGN.md` design truth.
- Build/run: `cargo build`, `cargo run`; install with `tools/install-local.sh` or a
  prebuilt release artifact.

## Distribution and contribution

Public GitHub repository with tag-triggered stable releases plus a rolling `continuous`
prerelease from successful `main` builds: prebuilt x86_64 AppImage, `.deb`, and `.rpm`
artifacts with `SHA256SUMS`, plus the source installer. There is no AUR, Nix,
or Flatpak package, and no package signing, repository, or auto-update. Flatpak is deferred
until a `flatpak-spawn --host` bridge and broad home filesystem access exist. Issue reports
and feature requests are welcome; pull requests are not accepted for now.

## Landed

Newest first; details in git. Constraints: [Invariants](#invariants).

| Date | Item |
| --- | --- |
| 2026-12-05 | Local `vespera-design-review` skill added for `@vespera-ux` (`.opencode/skills/vespera-design-review/SKILL.md`). Original Vespera content: no npm package, no vendored third-party skill text, no telemetry, and no runtime dependency; `opencode.json` is untouched. The workflow reads `docs/DESIGN.md` and `ui/theme.slint`, renders exact 920×600 and 1180×780 captures (private headless compositor when tiling clamps the window size), inspects page-triggered overlays, uses journeys for interaction states the screenshot example cannot seed, and reports P0–P3 evidence-ranked findings with token-level fixes before editing. The ux agent description, body, and least-privilege skill permission are wired to it; `AGENTS.md` records the skills path. Test counts and release state are unchanged: no tests or dependencies added, 929 tests still pass, and 0.1.1 remains the release. |
| 2026-12-05 | 0.1.1 released. Release commit `3771fec` ("release: 0.1.1"); annotated tag `v0.1.1` (`ca2a9ba9b0f1ae577c4582e7bf298d058e48fa8d`) dereferences to `3771fec`; local HEAD and `origin/main` are `3771fec`. Release run `47524093950` succeeded in 10m50s and published `Vespera v0.1.1` at 2026-12-05T13:27:06Z (draft false, prerelease false, Latest). Release body is the curated `CHANGELOG.md` `[0.1.1]` section (134 lines) with the wheel action-required note and no generated or install sections. Assets (bytes / SHA-256): AppImage 14,326,264 / `789cf59df1b63e5e752b760a584272c68fee929e89160c6f5d632faa12243157`; `.deb` 10,524,460 / `13ebeddde624410dbd727ae864bdbd9ea6af72901352583094a5f2ae81086dd9`; RPM 11,362,916 / `905cdb31628f2b429125841cb632098a391e4f9234f17d7c802118fd85713075`; `SHA256SUMS` 279 / `dc7494eb49c6b98876f3cedfe7eac37687baccc6a271a42043c667335c735e93`; each matches the API digest, `SHA256SUMS`, and an independent download-and-check. v0.1.0 remains present but is no longer Latest; the release is not immutable (deferred). |
| 2026-12-05 | Metadata regenerated for Umbriel 0.1.0 revision `b111b9e3ff63` (commit `2026-12-03`). The asset covers 307 of 490 leaves (63%) on the 586-entry / 490-leaf / 23-section schema, six more described leaves than the preceding metadata asset. `input.mouse.scroll_wheel_step` moved to `layout.scrolling.scroll_step`; new descriptions include `window_rule[].match.is_fullscreen`, `appearance.blur.client_requests`, `input.focus.refocus_raises`, and the `input.mouse.scroll_factor` family. `tests/metadata_descriptions.rs` pins the revision, 307 descriptions, the removed path, and the new text. |
| 2026-12-05 | Window-rule matching evaluates `match.is_fullscreen` from the live `fullscreen` flag deserialized in `src/umbriel.rs`. `match.is_cast_target` and `match.at_startup` lack a live data source, and the workspace selectors on scratchpad windows (`match.layout`, `match.is_alone`, `match.is_only_window`) remain unavailable because `umbriel windows` reports an empty workspace for them; every other selector is evaluated. Test: `window_rule_live_match_count_is_fullscreen` covers true/false selectors, app-ID combinations, and the non-matching case. |
| 2026-12-05 | About-page write-safety wording and Noctalia token provenance corrected. `ui/app.slint` now says single-file saves are validated before publishing, while multi-file and routed saves are validated immediately after and rolled back on failure. `ui/theme.slint` cites Noctalia v5 `lib/ui/style.h` (MIT; `LICENSES/Noctalia-MIT.txt`) for the radius scale; the wider spacing scale and the control sizes are Vespera's own adaptation, and palette roles and defaults are Vespera's own. |
| 2026-12-05 | Public-readiness documentation corrections. README qualifies preview and validation behavior, links `PLAN.md`, adds the C/C++ toolchain and Rust 1.95+ prerequisites, and records artifact/MPL/FUSE details. CREDITS adds `ureq` 2.12.1 and `tracing-subscriber` 0.3 and corrects Noctalia token provenance. AGENTS records M5, 929 tests, `src/update.rs`/`CHANGELOG.md`, the Default Apps commit split, and that the agent files are tracked. The bug-report template asks for install method and config layout; `.gitignore` states the tracked agent paths were force-added. |
| 2026-12-05 | Keybind wheel recorder direction corrected. The recorder maps a positive Slint/winit vertical scroll delta to `WheelUp` and a positive horizontal delta to `WheelLeft`; both axes were inverted, and a negative delta now maps to `WheelDown`/`WheelRight`. Verified against winit 0.30.13 X11 buttons 4/5/6/7 and its Wayland negation, and against Umbriel's `src/input/cursor.cpp` axis mapping. A wheel binding recorded by an earlier Vespera build now fires in the opposite scroll direction Umbriel receives and must be re-recorded or swapped in the TOML; `CHANGELOG.md` carries the action-required note. Tests: six new wheel journeys (four directions with Meta, Ctrl+Shift+Meta, dual-axis vertical precedence) plus the existing bare-wheel, consumption, and Escape journeys (9 wheel-related tests). |
| 2026-12-05 | Rule-entry memoization for sidebar search. `ConfigModel::rule_entries` re-read and re-parsed every loaded config file on every call: roughly 1,234 calls and 79 ms of parsing per keystroke. Entries are now memoized per loaded config snapshot and invalidated naturally on reload and save. Release measurements on the 586-entry real-schema fixture with 40 keybinds and 12 window rules: query `a` 111.4→22.3 ms, `bl` 52.2→10.6 ms, `blur` 35.0→7.3 ms, `window` 107.9→20.8 ms; the cache is a pure hit after the first render, and result-row digests are byte-identical to a cache-bypass run. The remaining 3–13 ms is the prerequisite gate scan, an optional follow-up. Test: `rule_entries_uses_the_loaded_snapshot_without_rereading_files`. |
| 2026-12-05 | Keybind Action field is the live catalog search. New and Change action share one Action and Chord row (Record only for New); the Action field is labelled "Action" with placeholder "Search action catalog", and the separate "Find an action" input and card are gone, with results rendered directly below the field. Filtering is fuzzy and case-insensitive over name, usage, and description, and ranked; the settings-page search is unchanged. In New keybind, text not picked from the list is used as the action exactly as typed; in Change action the field is search-only and the binding keeps its current action until a catalog pick. Picking an action that takes arguments opens the composer. Limitation, not a bug: a typed argument draft filters out the catalog row for that action, so pick the action first, then fill its arguments; the New hint says "Pick an action first if it takes arguments". |
| 2026-12-05 | README imagery restructured. The hero image is removed from the README; `docs/screenshot-hero.png` stays on disk but is now unreferenced. The palette montage, four Dashboard captures, and the collapsed animated preview move to the top, the `## Themes` section is removed, and a Features bullet says Vespera follows the running Noctalia palette with the same Dashboard shown in the green, light, violet, and blue palettes at the top. |
| 2026-12-05 | Default Apps `#`-value and no-op-save corrections (`3072831`). `src/ini.rs` is the shared byte-preserving INI line model and writer. GKeyFile has no inline comments, so `text/html=firefox.desktop # hand note` is one value: it now round-trips byte-identically and is replaced correctly (`text/html=chromium.desktop`), where the old reader took `firefox.desktop` and rewrote `chromium.desktop # hand note`, which is not a valid desktop ID. The page displays the raw value including ` # hand note`, because that is what the desktop environment reads. Choosing the app that is already the default renders identical bytes, so the save skips the backup, the atomic replace, and the mtime change while still returning a save record. Tests: `saving_a_mimeapps_value_with_a_hash_never_keeps_the_hash_in_the_new_token`, `set_default_treats_a_hash_as_part_of_the_value`, `saving_identical_mimeapps_bytes_writes_no_backup_and_keeps_the_file`, and `default_apps_rechoosing_the_current_default_reports_no_change_and_keeps_undo_disabled`. |
| 2026-12-05 | Journey harness reaches pages through `select-section` and starts at the documented minimum (`3072831`). `TestApp::show_section` invokes the same `select-section` callback a sidebar click runs, because the Slint testing backend cannot pointer-click a row clipped by the sidebar viewport; journeys that exercise pointer behaviour still click. The harness now sets 920×600, the documented minimum and `Theme.window-min-width`, instead of the testing backend's unreachable 800×600 fallback. Testing only; production behavior is unchanged. |
| 2026-12-04 | Build-speed profile split (`30b6904`). `cargo build` resolves 383 crates on Linux, 348 of them Slint (91%); dependency trimming was evaluated and rejected (the best safe trim is ~2%), so build time is the lever. `Cargo.lock` has 582 entries but 198 never compile here (150 other-platform, 35 unused optional such as `i-slint-backend-linuxkms`/`drm`/`gbm`/`tokio`), and `--target all` is 534. A new `[profile.dist]` (`inherits = "release"`, `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = "debuginfo"`) builds packaged artifacts; `[profile.release]` keeps only `strip = "debuginfo"`. Packaged artifacts now build with `--profile dist` into `target/dist/vespera` (was `target/release/vespera`), and the deb, rpm, and `tools/package-local.sh`/`tools/package-appimage.sh` sources are repointed. `tools/install-local.sh` is deliberately unchanged and stays on the now-fast `release` profile. CI and release workflows build `--profile dist`, add sccache (`mozilla-actions/sccache-action@v0.0.9`) to both compiling jobs, install `lld` in every compiling job, and set `CARGO_INCREMENTAL: "0"` and `RUSTFLAGS: "-C link-arg=-fuse-ld=lld"` byte-identically in both files. Measured cold on isolated target dirs: fast release 100.5 s vs dist 147.6 s, the 47 s that `--release` and `install-local.sh` no longer pay. Packaged artifact size is unchanged (dist 38,424,712 B vs the previous release 38,424,728 B); a source install now produces the larger non-LTO binary (~46 MB). Reviewer built the `.deb` and `.rpm` and confirmed both payload binaries are byte-identical to `target/dist/vespera`. Tests: `dist_profile_owns_the_expensive_codegen_settings`, `release_profile_keeps_compiled_in_defaults_and_dist_pins_optimization`, `packaging_metadata_reads_the_dist_binary`, `packaging_scripts_build_the_dist_profile`, `install_local_uses_the_fast_release_profile`, `ci_builds_the_dist_profile_and_uses_sccache`, `every_compiling_job_installs_lld`. |
| 2026-12-04 | Default Apps page (committed as `ff8073c`; approved). A new sidebar page lists ten curated flat rows (Web browser, Mail, File manager, Terminal, Text editor, Image viewer, Video player, Music player, Calendar, PDF viewer) with the current default or `Not set`; **Choose app…** opens a searchable installed-application chooser with a `Current` badge. A choice writes every MIME in that category and saves the XDG `mimeapps.list` immediately with a private backup; page-local **Undo last change** restores the previous bytes. External edits are detected and reloaded rather than overwritten; the page has no global Save, discard, or preview. The chooser focuses search, traps Tab/Escape, and returns focus to the invoking row; loading, no-apps, no-match, and the 920×600 layout are covered. Tests: 29 `default_apps_*` journeys at `ff8073c` and the `mimeapps` unit tests (72 at the current gate). Reviewer approved. |
| 2026-12-04 | Native autostart app-ID correction (in `2ddfc04`). General → Autostart now stages the bare `umbriel windows` app ID for a native window (`dev.noctalia.luciole`, `dev.vespera.Vespera`, `steam`) instead of a resolved `/proc/<pid>/exe`; Flatpak windows still stage `flatpak run <flatpak-id>` from `/proc/<pid>/root/.flatpak-info`. Native app IDs are identifiers, not guaranteed shell commands. The picker copy says it adds the app ID and that Flatpak entries are `flatpak run <app-id>`. An empty identity keeps `That window has no app ID.`; `general.autostart` stays restart-required and never previews, and write/backup/validation/undo paths are unchanged. Saved entries are not migrated: remove an old host executable, `/app/...` path, or wrong `flatpak run ...` value and re-add through **Pick app…**. Tests: `autostart_command_for_uses_the_window_app_id_for_native_apps`, `autostart_command_for_prefers_the_flatpak_id_over_the_window_app_id`, `autostart_picker_pid_branch_uses_the_window_app_id`, and the Flatpak parser/validation tests. Reviewer approved. Supersedes the native host-executable behavior in the f4df38d row below. |
| 2026-12-04 | Default Apps backend foundation (in `2ddfc04`; page row above). `src/mimeapps.rs` reads and writes the XDG `mimeapps.list` byte-preservingly: comments, blank lines, group order, unknown groups, CRLF, and a missing trailing newline survive, and only `[Default Applications]` and `[Removed Associations]` entries change. Save takes a private backup, refuses a file changed since load, publishes by same-directory atomic rename (following symlinks), and returns an undo handle; a missing list is created with the default section. Hardening rejects stale bytes, read-only targets, dangling or looping symlinks, duplicate groups, and non-UTF-8 input. `src/desktop_entries.rs` discovers visible `Application` entries across the XDG data directories in precedence order, filters malformed/hidden/no-display entries, and maps the curated categories Web, Mail, Files, Terminal, Text Editor, Images, Video, Music, Calendar, and PDF to MIME types. `freedesktop-desktop-entry` 0.8.4 (`default-features = false`, MPL-2.0) is recorded in `CREDITS.md`/`PLAN.md`; `.deb`, AppImage, and RPM packaging and `verify-packages.sh` ship `freedesktop-desktop-entry-MPL-2.0.txt`. Unit tests cover preservation, freshness, backups, undo, symlinks, read-only and non-UTF-8 refusal, duplicate groups, discovery, and the conservative desktop-ID filter. **Backend foundation approved.** |
| 2026-12-04 | Flatpak autostart launch command. The General → Autostart app picker read `/proc/<pid>/exe` first, so a Flatpak window staged its sandbox path (`/app/discord/Discord`), which the host cannot launch. It now reads `/proc/<pid>/root/.flatpak-info` `[Application] name=` and stages `flatpak run <app-id>` (for example `flatpak run com.discordapp.Discord`) before the then-preferred host executable. The Flatpak ID can differ from the window app ID (Spotify); native apps used the host executable at that point, superseded by the native app-ID correction above. Only a strict Flatpak ID is accepted (ASCII alphanumeric plus `.`/`_`/`-`, first character alphanumeric or `_`, at least one dot, no empty component, at most 255 bytes), and `.flatpak-info` must be a regular non-symlink file of at most 64 KiB. Fallbacks stay shell-quoted; an empty identity then kept `That window has no launch command.`. `general.autostart` stays restart-required and never previews; write, backup, validate, and undo paths are unchanged. Saved entries are not migrated: remove a `/app/...` path or wrong `flatpak run ...` value and re-add the app through **Pick app…**. Tests: 9 parser/decision unit tests, 6 fixture proc-root tests, and the real `/proc` PID journey (renamed since for the native app-ID branch). Reviewer approved. |
| 2026-12-04 | Routed Window Rules before a later rule file save with a precedence warning. Adding a rule to a routed file that loads before a later rule file (reported: required `window-rules.toml` before optional, Noctalia-managed `noctalia.toml`) no longer refuses with "A later window_rule rule lives in …". The rule is written to the routed file, the route sidecar is unchanged and no existing include is reordered, `noctalia.toml` is never written, and `SaveOutcome.notes` appends "Added the new window_rule rule to <target>; later rules in <later> can override it for the same keys." to the `Saved` status line after any validation-warning count. The File Routing `route_notice` now says new rules "will be ordered before" the later file and "later rules there win for the same keys", also for an unloaded destination added as a required include; the **Use main config** button remains for last precedence. Hard refusals remain: a later `window_rule = []` that would erase the rule, a packaged/read-only target, and a target missing from the merged entries after save. Include reordering is not the fix: Noctalia's Umbriel apply script removes its entry and appends `noctalia.toml` last in `[include.optional]` on every theme apply, and Umbriel loads required includes, then optional includes, then the main config, so only the main config is always last. Existing rules already in the routed file keep their old precedence. Tests: loaded, unloaded, main, and optional backend cases; empty-list refusals; route-notice wording and unloaded destination; journey coverage for the warning, validation-warning, no-error-banner, notice-wording, and minimum-window-fit paths. Reviewer approved. |
| 2026-12-03 | Project host moved to RakuOS 45. RakuOS 45 is a Fedora 45 base delivered as an immutable bootc image, with packages layered with `rum`. Rust 1.100.1 stable with rustfmt 1.11.0 and clippy 0.1.100 was installed through the Fedora `rustup` package's `/usr/bin/rustup-init`, because that package ships no `rustup` binary; `fontconfig-devel` 2.18.3 and `freetype-devel` 2.14.3 are layered with `rum`, and `pkgconf-pkg-config` is present. The README source-build dependencies now name those Fedora/RakuOS packages. The gate was re-verified at `af44093`: `cargo fmt --check` clean, `cargo clippy --all-targets -- -D warnings` clean, `cargo test` 765 passed (404 unit, 3 metadata-description integration, 24 packaging consistency, 334 headless UI journeys), 0 failed, 0 ignored. |
| 2026-12-03 | Rolling `continuous` prerelease from `main`. The `package` job gains job-level `permissions: contents: write` while the workflow default stays `contents: read`; a new publish step gated on `github.ref == 'refs/heads/main'` writes `SHA256SUMS` from the AppImage, `.deb`, and `.rpm` globs and creates the `continuous` prerelease when missing (`--prerelease`, title `Continuous build`, target `$GITHUB_SHA`) or refreshes its assets with `gh release upload ... --clobber`. Publishing is main-only because branch pushes and pull requests must never write a release, and the `continuous` tag is a rolling prerelease that is never GitHub Latest and never mutates a version release. Branch pushes still build, verify, and upload the `vespera-x86_64` workflow artifact, and `v<version>` tags still publish stable releases. `ci_package_job_publishes_the_continuous_prerelease_only_from_main` and `ci_continuous_prerelease_refreshes_the_same_assets_with_checksums` pin the gates, token, probe-before-create order, globs, and checksums. Hardening: the job's checkout sets `persist-credentials: false` so the write-scoped token is never stored in the workspace before the build, publishing runs only after `Verify packages`, `SHA256SUMS` uploads last so a canceled upload never leaves a fresh manifest beside stale assets, assets from earlier builds are deleted through an exact-basename keep list rather than a glob, and the notes refresh on every run; the tests pin the credentials, publish-after-verify ordering, manifest-last upload, asset probe, deletion, and notes refresh. |
| 2026-12-03 | README screenshots and CI wording. The middle screenshot gallery is removed: the standalone Dashboard image and the 2x3 table of Appearance, Colors, Window Rules, Keybinds, Outputs, and Raw captures are gone. The hero banner stays, and the Themes section keeps `docs/screenshot-palettes.png` above four new full-resolution 1180x780 Dashboard captures, one per palette: `docs/screenshot-dashboard-green.png`, `-light.png`, `-violet.png`, and `-blue.png`, copied byte-for-byte from the verified palette renders with matching SHA-256 sums, followed by the existing collapsed `docs/screenshot-palettes.gif` disclosure. The seven unused gallery screenshots are deleted from `docs/`. The Testing section now describes the real CI: every push runs the `check` job, then a `package` job builds and verifies the AppImage, `.deb`, and `.rpm` and keeps `vespera-x86_64` as a three-day workflow artifact; pull requests run checks only, and a GitHub Release is published only from a `v<version>` tag matching `Cargo.toml`. Push run `46956240377` on `main` passed both jobs. Test counts refreshed to 763 (404 unit, 3 metadata-description integration, 22 packaging consistency, 334 headless UI journeys). |
| 2026-12-03 | README hero and palette gallery. The page opens with `docs/screenshot-hero.png`, a gradient wordmark banner carrying slanted Dashboard, Colors, and Window Rules panels; the feature gallery gains `docs/screenshot-outputs.png` beside Raw TOML and gives every image descriptive alt text. A new Themes section shows the same Dashboard under four palettes as `docs/screenshot-palettes.png`, with the animated `docs/screenshot-palettes.gif` inside a collapsed disclosure block so motion is opt-in. 763 tests (404 unit, 3 metadata-description integration, 22 packaging consistency, 334 headless journeys), 0 failed, 0 ignored. |
| 2026-12-03 | Outputs row labels disambiguated. `output.<name>.layout.mode` reads "Layout mode" so one output card no longer shows two rows called Mode; the display `output.<name>.mode` keeps "Mode". `output.<name>.screen_cast_effect` reads "Screen cast effect" instead of sharing "Screen effect" with `screen_effect`. `workspace[<n>].layout.mode` deliberately stays "Mode" because journeys locate that row by the label. Pinned by `output_output_mode_labels_are_distinct`, `screen_and_screencast_effects_have_distinct_labels`, and `workspace_layout_mode_label_stays_mode`. |
| 2026-12-03 | CI runs on every branch push and builds packages. The `push` branch filter (`main` only) is gone, so fmt, clippy, build, and the full test suite run for any branch. A new `package` job on `ubuntu-22.04` runs only for pushes, depends on `check`, installs the same system packages and pinned tooling as the release workflow, builds through `tools/package-local.sh --no-build`, verifies through `tools/verify-packages.sh`, and uploads `vespera-x86_64` with `retention-days: 3`; pull requests test only, and tags still publish. `ci_workflow_tests_every_branch_and_builds_packages_on_push` cross-checks the CI pins against `release.yml`, so the two workflows cannot drift. |
| 2026-12-03 | System UI font restored and `DetailRow` dividers fixed. The proportional-font guard added in the previous commit is reverted: `src/theme.rs` no longer probes fontconfig spacing and no longer falls back to a separate family, so the UI font always follows `gsettings org.gnome.desktop.interface font-name`, then GTK `settings.ini` `gtk-font-name=`, then `Sans`, exactly as `PLAN.md` §2 and `docs/DESIGN.md` now state. A desktop that uses a coding font gets that font, and `mono_font` still comes separately from `monospace-font-name` for paths, raw TOML, and code. The Dashboard's `DetailRow` divider had no `y`, so Slint centred it at (row height − stroke) / 2, measured at 15.5 px on the 32 px row, and the line cut through the row text for every font, monospaced or not; it is now anchored at `y: 0`. The journey `dashboard_detail_rows_do_not_overlap_their_dividers` asserts the divider and text bands never intersect at two window sizes. The Dashboard was rendered with a monospaced desktop font and with the default font and both images inspected, and `docs/screenshot-dashboard.png` was regenerated; 759 tests (401 unit, 3 metadata-description integration, 21 packaging consistency, 334 headless journeys), 0 failed, 0 ignored. |
| 2026-12-02 | Repository renamed to `vespera-umbriel-gui-settings`, and README screenshots regenerated. The product name, crate, binary, `dev.vespera.Vespera` app id, and every `$XDG_*` path stay `vespera`, so no user migration is needed; `Cargo.toml` repository/homepage, the release-check API endpoint and its fixtures, the packaging assertion, and the README, CONTRIBUTING, SECURITY, and issue-template links use the new slug. All six screenshots were recaptured at 1180×780 from a synthetic demo config under a nested headless compositor, showing the current Dashboard and the `Revert buffer` label. The screenshot example seeds the Updates card's initial rows, which only `main` normally sets, so the public image shows no blanks; it still never starts a network check. |
| 2026-12-02 | Hidden badges no longer reserve layout width. The raw editor's `Unsaved` badge and the keybind row's `Conflict` badge used `visible:`, which keeps an element in layout, so an absent badge stole 71 px and 77 px from the neighbouring eliding text; both render with `if` now. Measured journeys pin the reclaimed width in both states, so the guard fails if a badge becomes unconditional or the conditional regresses. |
| 2026-12-02 | Toolbar keyboard reachability. `ToolButton` inherited `Rectangle`, so its `TouchArea` was pointer-only and none of the 61 secondary actions joined the tab order or answered Return or Space. It now inherits `FocusScope` like `PrimaryButton` with the same public properties, activates with Return or Space when enabled, focuses on click, and draws a `Theme.outline` focus ring that reads on both the resting surface and the active primary fill; a disabled button refuses focus and its tab stop. Visuals, size, hover, active state, and elision are unchanged. A journey tabs from the search field to the Advanced button and activates it with Return. |
| 2026-12-02 | Outputs live mode choices and a two-field `position` editor. `umbriel outputs --json` advertised `modes` are deserialized; when a live output advertises modes, the Mode row becomes a dropdown of `WxH@Hz` values plus `highest_refresh` and `highest_resolution`, and `step_enum` walks those choices; with no advertised modes it stays a text field, so the setting is editable without a compositor. `output.<name>.position` replaces the generic list editor with two integer fields, X then Y: a partial pair is rejected and stages nothing, clearing both never writes `[]`, and a configured pair keeps its key with a Raw TOML pointer for automatic placement. Typed values survive a rejected commit while still refreshing on undo, revert, or refresh. |
| 2026-12-02 | Notify-only release check. `src/update.rs` makes one read-only `GET` to `https://api.github.com/repos/jensend6965/vespera-umbriel-gui-settings/releases/latest` through `ureq` 2.12.1 with rustls TLS (no OpenSSL or native-tls), sending a `vespera/<version>` `User-Agent` and `Accept: application/vnd.github+json` under one 5 s budget covering connect, read, write, and the whole request, with `https_only(true)`, no retries, and no fallback host. It runs at startup only when `check_for_updates` is true (default true) on a background thread named `vespera-update-check` and marshals the result back with `slint::invoke_from_event_loop`; **Check now** is disabled while the check is off, and the Rust callback returns early without a request, so off means no outbound request at all, manual included. The toggle saves first to Vespera's own `$XDG_CONFIG_HOME/vespera/settings.toml` (fallback `$HOME/.config/vespera/settings.toml`, and an empty `XDG_CONFIG_HOME` counts as unset) with an atomic temp-plus-rename write, mode `0644`, never to Umbriel's configuration; a save failure keeps the old value and shows an error banner. An unreachable or failed request is silent: no banner, no retry, and the card keeps its previous state ("Not checked yet" initially). On success the new Dashboard **Updates** card shows the latest tag with a leading `v`/`V` stripped and an "update available" word pill only when the published version is strictly newer (missing and non-numeric components count as 0; a final release beats its own prerelease, and prerelease identifiers compare numerically so `rc10` beats `rc2`). The stored release URL is not displayed; it only enables **Release page**, which refuses any scheme other than `https`. The card offers only **Check now** and **Release page**; it never downloads, executes, installs, or replaces anything, and `.deb`/`.rpm` installs stay with the package manager. Unit tests cover release parsing, dotted and prerelease comparison, and settings defaults/round-trip/missing/corrupt/truncated; journeys mirror the card wiring offline (initial lines, toggle persistence, Check now disabled when the check is off, no install/download control, Release page disabled until a URL arrives). 758 tests (401 unit, 3 metadata-description integration, 21 packaging consistency, 333 headless journeys), 0 failed, 0 ignored. |
| 2026-12-02 | Dashboard revamp, wheel-chord recording, and a journey-harness `HOME` leak fix. The Dashboard's 2×2 summary grid and the old preview/write-safety panel are gone, replaced by two section cards: **Configuration** (File, Source, Includes, Pending; Open folder and Export copy) and **Compositor** (Umbriel installed line, Metadata with the pinned revision, its commit date, and a "matches"/"differs" pill, Schema, live counts), above the kept **Config files** panel. A new `DetailRow` component renders the label/value rows; the summary component and its dedicated height token are deleted. Config-file rows now keep one right-aligned action cluster and show routing impact (`N sections`); `Load`/`Ignore` read **Include**/**Exclude** (callbacks unchanged, **Unignore** untouched), and absent actions no longer reserve width. The sidebar Diagnostics item carries a blocking-issue count pill and the accessible name `Diagnostics, N blocking issues` (`Diagnostics` at zero). About gained a **Schema** card with `schema_line`, the pinned metadata revision and commit date, and a preview/validation/atomic-write/undo explainer. The metadata asset gained `umbriel_commit_date` (`2026-11-29` for revision `2ccaa789a1fd`); the 301 descriptions are byte-identical. The chord recorder captures `WheelUp`/`WheelDown`/`WheelLeft`/`WheelRight` with modifiers through a scoped `scroll-event` overlay that consumes the wheel instead of scrolling the editor; a bare wheel is refused with `Hold a modifier and scroll.` because Umbriel requires a modifier, and Escape and focus loss still cancel. The journey harness now resolves fixture roots under `SERIAL` and caches the real `HOME`, so a plain app built on a second thread cannot land under a discovery app's temporary tree and leave a recreated tree behind; a second-thread regression test covers it. 758 tests (401 unit, 3 metadata-description integration, 21 packaging consistency, 333 headless journeys), 0 failed, 0 ignored. |
| 2026-12-02 | Config-root re-resolution, first-run copying of the packaged configuration, and one validation policy at every write gate. The main config path was resolved once at startup, so a user config created later stayed invisible: Rescan kept re-reading the packaged file and editing stayed off. Refresh (and Rescan, which shares it) now re-resolves the root and **promotes** a user config that has appeared; promotion upgrades only, a writable user config is never replaced, and a user root that disappears keeps its path so the first-run card returns (deliberately no downgrade, unlike Umbriel's reload). `--config`/`$VESPERA_CONFIG` stay pinned; a new `ConfigSource` classification (`Explicit`, `Environment`, `User`, `Packaged`, `MissingUser`) names the selection, the selected root is logged, and a status line names it on switch. The watcher also baselines the missing preferred user config, so creating it raises the existing external-change banner while reload stays explicit. When a packaged config is selected, no user config exists, and the target resolves inside the user roots, the Dashboard now offers **Copy configuration** (primary) with **Create blank configuration** (secondary): the copy writes the packaged bytes verbatim (no `toml_edit` in the write path, so comments, ordering, and include lines survive), validates a staged candidate in the destination directory, publishes atomically with a no-clobber hard link (a `create_new` copy fallback), mode `0644`, never modifies the packaged file, and refuses an existing file or dangling symlink; success promotes the root, enables editing, and clears the offer. One `blocking_diagnostics` helper now governs all seven write gates (raw pre-publish and post-publish, creation, routed pre-publish and post-publish, crash recovery, and include install): Umbriel reports `valid: false` whenever any diagnostic exists, warnings included, so a missing include made a config "invalid" and every gate but creation refused it. A gate now blocks only when a diagnostic severity is not exactly `warning`, or when `valid` is false with no diagnostics, and reports warnings after success. Recovery keeps a save whose report is non-blocking and drops the marker; blocking reports still restore published bytes, conflicts still keep the marker, and a validation that cannot run still keeps it for the next start. 758 tests (401 unit, 3 metadata-description integration, 21 packaging consistency, 333 headless journeys), 0 failed, 0 ignored. |
| 2026-12-02 | Test-driven development adopted as policy and the existing suite audited and repaired; production behavior unchanged. `CONTRIBUTING.md` gains a tracked **Development workflow** section: test-first for `src/`/`ui/` changes, a failing regression test for every bug fix, a test for every config-safety guarantee, the fmt/clippy/test/review gate, and a headless offline suite; `AGENTS.md` carries the same policy. Save/rollback tests now prove a rejected write never publishes: the target's inode and mtime stay put, the validator sees only the staged candidate, and no transaction marker is written. Five edit tests that silently returned when no `umbriel` binary was installed became fake-binary tests (four renamed so no test claims real-schema integration), and that module passes with `PATH=/nonexistent`; export collision tests claim a timestamp window and assert the exact `-0`/`-1` suffix, backed by a deterministic first-free-suffix test; the validator-retry test holds the script open, expects the busy error, proves the retry elapsed a lower bound, then succeeds; the single-instance test keeps a duplicated descriptor open, then waits to a deadline that reports elapsed time. A preview-journal test whose seeded journal the harness deleted before construction became a real crash-recovery journey, and the unused `StateMode::Reserved`/`with_reserved_state` harness mode was removed; the diagnostic-jump test seeds a real include diagnostic before construction instead of rewriting `validate.json` after it, and pins its file, line, and column; chord normalization pins exact normalized strings; restart-required revalidation and badges cover every restart-required key; diagnostic and backup-status messages pin exact text and paths; HOME/TMPDIR fixtures use a temp home, a cwd guard, and an outside-home probe with a `/var/tmp` fallback that panics rather than testing an editable config; shared state roots are swept after 24 hours instead of accumulating; and `tests/packaging.rs` pins the exact README independence disclaimer and rejects added official, endorsed, affiliated, maintained-by, and member-of claims. The suite finished green, 0 failed and 0 ignored. |
| 2026-12-01 | Prebuilt releases. A tag-triggered `.github/workflows/release.yml` on `ubuntu-22.04` (glibc 2.35 baseline) runs `cargo test --locked`, builds a release binary, and produces x86_64 AppImage, Debian `.deb`, and RPM `.rpm` artifacts through `tools/package-local.sh --no-build`; `tools/package-appimage.sh` builds the AppImage, and `tools/verify-packages.sh` checks every artifact's exact payload allowlist, package identity and version, the glibc 2.35 floor and RPM fontconfig/libgcc requirements, and `vespera --version`. `Cargo.toml` carries `.deb` and `.rpm` metadata: version 0.1.0, Vespera contributors, GPL-3.0-or-later, runtime dependencies (`libc6 (>= 2.35)`, `libfontconfig1`, `libgcc-s1`; `glibc >= 2.35`, `fontconfig`, `libgcc`), an empty Debian revision (`revision = ""`, keeping the artifact `vespera_<version>_amd64.deb`), and assets installing the binary, desktop file, SVG icon, README, CHANGELOG, and the licence and credits: the `.deb` puts LICENSE (as `copyright`), `README.md`, `CHANGELOG.md`, `CREDITS.md`, and both MIT notices (`LICENSES/Noctalia-MIT.txt`, `LICENSES/Umbriel-MIT.txt`) under `/usr/share/doc/vespera/`; the RPM puts the licence, `CREDITS.md`, and the notices under `/usr/share/licenses/vespera/` and `README.md`/`CHANGELOG.md` under `/usr/share/doc/vespera/`; the AppImage carries the licence at `usr/share/licenses/vespera/LICENSE` and `CREDITS.md` plus the notices under `usr/share/doc/vespera/`. The release job installs `rpm` and `rpm2cpio` (the jammy package provides `rpm2archive`) but not `cpio`; after the identity, version, and `Requires` checks, the verifier streams an RPM's payload with `rpm2archive -`, lists and extracts it with `tar`, enforces the exact allowlist, fails on an empty payload, and reports a non-zero exit status with the payload byte count and a no-stderr note. The workflow and packaging scripts read the version from a `[package]`-scoped `Cargo.toml` parse, and `tools/package-local.sh` and `tools/package-appimage.sh` refuse a non-x86_64 host. Releases attach the artifacts with `SHA256SUMS`: appimagetool 1.9.1 and the type-2 runtime 20251108 are pinned by URL and verified against workflow SHA-256 digests, while `cargo-deb` 3.8.0 and `cargo-generate-rpm` 0.21.1 are version-pinned installs from crates.io. `workflow_dispatch` builds without publishing; publishing requires a `v<Cargo version>` tag. Flatpak is deferred: the sandbox needs `flatpak-spawn --host` for the host `umbriel` binary and `--filesystem=home` for full config editing. `tools/install-local.sh` remains the source install. |
| 2026-11-30 | Release hardening. Crash recovery is published-byte aware: `save-transaction.json` records each target's original and published bytes and mode, so on the next start a file still matching `published` is restored to its original bytes (or removed when the save created it), a file still matching `original` is left alone, and anything else is a conflict left untouched with the marker kept and an error naming the paths; a merged config with no blocking diagnostics drops the marker, and a hand edit made after a crash is never overwritten. An unreadable marker moves to `save-transaction.corrupt.json` and saving continues, while a readable marker still blocks a new save. A validation that cannot run keeps the marker and retries on the next start. Startup recovery failures, conflicts, corrupt-marker notices, and journal failures appear in the UI. Private state writers refuse symlinked state paths (`$XDG_STATE_HOME/vespera`, journal, backups, marker); a raw save whose target cannot be read fails before writing; first-run creation falls back to a no-clobber `create_new` write when hard links are unsupported; backup names include a hash of the full target path; and the pending banner no longer says "Previewing" when only restart-required keys wait for Save. |
| 2026-11-30 | Config-safety hardening. A preview backup is dropped only after its restore succeeds: failures stay in the session and the journal, surface on discard and save (logged on close), and are retried on the next start; close is never blocked, and journal recovery keeps entries whose restore fails. Backups are written to `0600` files, fsynced, and read back before the first rename, so a backup failure aborts with every target untouched. Main-config-only saves pre-validate the staged same-directory candidate; every save records a `save-transaction.json` marker with each target's exact bytes and mode, multi-file and routed saves publish behind it, and failures roll back through a same-directory temp plus rename. An interrupted save is reconciled on the next start: kept when the merged config has no blocking diagnostics, otherwise restored from the marker. Restart-required keys (`general.autostart`, `general.xwayland`, `general.xwayland_native_resolution`, `general.xwayland_xsettings`, and `drm.*`) get no live override anywhere, including pre-save revalidation. Keybind rewrites stay in `toml_edit`. The state directory Vespera creates for its journals, backups, and markers is `0700`, and those files and the state temp files are `0600`; user config modes are untouched. |
| 2026-11-30 | Create-refusal reconciliation: when **Create configuration** finds a file that appeared, it reloads the config, clears the first-run card, enables editing for a user-owned path, and keeps the "already exists" error visible. |
| 2026-11-30 | First-run config creation: when the user main config is missing, the Dashboard shows a card with its shortened path and **Create configuration**; the button creates parent folders, writes a comment-only starter file (`0644`), validates it with `umbriel config validate` on a same-directory temp file, refuses an existing target, and publishes it by an atomic no-clobber hard link (with a `create_new` copy fallback where hard links are unsupported) so editing works immediately. |
| 2026-11-30 | Metadata regenerated for Umbriel 0.1.0 revision `2ccaa789a1fd`: 301 of 484 leaves (62%), no description text changed (upstream `docs/user` deltas were prose plus one default cell), only the revision moved. |
| 2026-11-30 | Rule live-match evaluation: exact `match.layout` enum, scrolling-column `match.is_alone`, pinned/scratchpad-aware `match.is_only_window` where floating and minimized peers count, and `match.output` matching the connector or the monitor descriptor (used when any EDID field exists, missing fields `Unknown`, connector-only when none); cast-target/startup flagged as not evaluated, layer startup noted. |
| 2026-11-30 | Keybind conflict details: peers grouped by layer + normalized chord (strict `submap[name]` prefix is the layer, transitions separate, keysym case folded, `super`/`logo`/`win` aliases, spaced chords invalid) as full `chord · layer · source · action` in a scrolling panel capped at 72 px and bound to the detail column; exact-duplicate messages name source and layer. |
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
| Foundation | Rust 2024, Slint 1.19 (GPLv3 option), GPL-3.0-or-later; live schema (`umbriel config schema --json`): 586 entries / 490 leaves / 23 sections; merge of main, `include.files`, and `include.optional.files` with Umbriel rules and per-leaf/rule provenance. |
| Packaging | Tag-triggered `.github/workflows/release.yml` on `ubuntu-22.04` (glibc 2.35 baseline) builds x86_64 AppImage, Debian `.deb`, and RPM `.rpm` artifacts after `cargo test --locked`, from a `--profile dist` binary at `target/dist/vespera` (thin LTO, one codegen unit) with `sccache` and `lld`; `tools/verify-packages.sh` checks each artifact, reading the `.rpm` payload with `rpm2archive` and `tar` (the release job installs `rpm` and `rpm2cpio`, not `cpio`), and `SHA256SUMS` is attached to the GitHub Release. `tools/package-local.sh [--no-build] [--verify]` builds the same set locally from the same profile. `Cargo.toml` declares `.deb`/`.rpm` runtime dependencies (`libc6 (>= 2.35)`/`libfontconfig1`/`libgcc-s1`; `glibc >= 2.35`/`fontconfig`/`libgcc`) and installs the binary, desktop file, SVG icon, LICENSE/copyright, README, CHANGELOG, `CREDITS.md`, the third-party MIT notices, and the `freedesktop-desktop-entry` MPL-2.0 notice. AppImage tooling is pinned (appimagetool 1.9.1, type-2 runtime 20251108) and checksum-verified. The packages do not bundle Umbriel, which remains a runtime dependency. Artifacts are unsigned with no package repository or auto-update; x86_64 only; AppImage needs FUSE (`libfuse2`) or `--appimage-extract-and-run`. Flatpak is deferred pending a `flatpak-spawn --host` bridge and `--filesystem=home`; source install remains via `tools/install-local.sh`. |
| Theming and shell | Noctalia palette from generated GTK CSS with Qt fallback; token-only `ui/theme.slint` (`docs/DESIGN.md` is design truth); radii follow `appearance.corner_radius`; original `ui/icons/`; flat rows in bordered group panels, accordion tabs, search, Advanced gating, wrapping header, 1180×780 preferred / 920×600 minimum, `dev.vespera.Vespera` app id, single-instance lock. |
| Pages | Dashboard with **Configuration**, **Compositor**, and **Updates** `DetailRow` cards plus the **Config files** inventory; Diagnostics with a blocking-count nav pill; About (`--section about`) with version/licence, the disclaimer, credits, and a **Schema** card (schema line, pinned metadata revision and commit date, write-safety explainer); per-output tabs whose Mode row is a live-mode dropdown of `WxH@Hz` values plus `highest_refresh`/`highest_resolution` when an output advertises modes (a text field otherwise), and whose `position` row is two integer fields, X then Y, that never write `[]`; inline string arrays; descriptions from Umbriel's MIT docs plus `src/metadata.rs`. |
| Accessibility | Every toolbar action is a focusable `ToolButton`: 61 secondary actions join the tab order, activate with Return or Space, focus on click, and draw the `Theme.outline` focus ring; a disabled button refuses focus. Core controls expose roles, labels, and default actions. Full keyboard traversal and screen-reader coverage remain partial; no localization. |
| Updates | Notify-only release check: one read-only `GET` to the public GitHub Releases API when `check_for_updates` is true (default), on the `vespera-update-check` background thread under one 5 s request budget and `https_only(true)`; failure is silent and the card keeps "Not checked yet"; success fills the Dashboard **Updates** card (Version, Latest) and shows "update available" only when the published version is strictly newer, with a leading `v`/`V` stripped and prereleases ordered numerically. The release URL is stored only to enable **Release page**, never displayed, and opening it refuses any scheme other than `https`. Off means no request at all: **Check now** is disabled and the callback returns early. The setting is written atomically (mode `0644`) to `$XDG_CONFIG_HOME/vespera/settings.toml`, and no download, install, or self-replace path exists; `.deb`/`.rpm` installs stay with the package manager. |
| Editing | Toggle, enum stepper, slider, number/text, color + swatch, string array; slider value box and range badge (not on read-only, table, or workspace-count rows); `config set` preview with per-key restore, except restart-required keys, which never preview and wait for Save; `toml_edit` comment-preserving writes to the owner file with idempotent markers; raw saves exact text; a missing user main config is created from the Dashboard as a comment-only starter file validated, then published by an atomic no-clobber hard link (with a `create_new` copy fallback), so a file that appears meanwhile is never overwritten; when a packaged config is selected and no user config exists, **Copy configuration** copies the packaged bytes verbatim, validates a staged candidate, then publishes them the same way, with **Create blank configuration** as the secondary action; the General → Autostart picker stages the bare app ID for a native window and `flatpak run <flatpak-id>` for a Flatpak window, with native IDs treated as identifiers rather than guaranteed commands. |
| Default Apps | Page and backend landed (`2ddfc04`, page `ff8073c`); user-visible. Ten curated flat rows with the current default or `Not set`, a searchable installed-app chooser with a `Current` badge, immediate XDG `mimeapps.list` saves with private backups and page-local **Undo last change**, external-edit detection, no global Save/preview, keyboard focus trapped and returned, and a 920×600 layout. `src/ini.rs` is the shared byte-preserving INI writer; `src/mimeapps.rs` keeps comments, line endings, and unknown groups, treats `#` as value data because GKeyFile has no inline comments, and skips the backup, replace, and mtime change when a choice would render identical bytes; `src/desktop_entries.rs` maps the curated categories to installed `.desktop` entries. Remaining: dead `empty`/`unset` presentation state, modal-background screen-reader modality, and no live watcher for external changes after a save. |
| Save safety | Revalidate eligible pending values; write and verify `0600` backups whose names include a hash of the full target path before the first rename; pre-validate a main-config-only staged candidate; record a `save-transaction.json` marker holding each target's original and published bytes and mode, then post-write `config validate` under one severity policy (block only when a diagnostic severity is not exactly `warning`, or when `valid` is false with no diagnostics; report warnings after success); roll back atomically through a same-directory temp plus rename. Reconcile an interrupted save from published bytes on the next start: restore a target still matching what Vespera published to its original bytes (or remove it when the save created it), leave an original alone, and keep the marker with named conflicts when a hand edit changed it; a merged config with no blocking diagnostics drops the marker, a validation that cannot run retries next start, and an unreadable marker moves to `save-transaction.corrupt.json` while a readable one blocks a new save. Undo/redo, per-row revert, restart badge, close guard, `0600` preview journal whose failed restores persist and retry on the next start; `0700` state directory with symlinked state paths refused; raw saves refuse an unreadable target; startup recovery failures surface in the UI; no privileged operations, auto-restart, or telemetry, and the only network request is the opt-out notify-only release check. |
| External changes | 1 s watcher over main/includes/missing includes/preferred user config/sidecar; conflict banner; explicit Refresh and Discard changes & Refresh; pre-write check. Refresh (and Rescan, which shares it) re-resolves the root and promotes a user config that has appeared, upgrading only: a writable user root is never replaced, a user root that disappears keeps its path so the first-run card returns, and `--config`/`$VESPERA_CONFIG` stay pinned; the selected root is logged and a status line names it on switch. |
| Routing | Sidecar destinations beside the main config; portal Browse; include added on save or first routed write; main-config route with badge; a new rule routed before a later rule file saves with a precedence note and status-line warning (later rules there win for the same keys), while a later empty list, a packaged target, or a target dropped from the merged entries still refuses; rows disable while blocked. |
| Prerequisites | Static table in `src/dependencies.rs`; same-page off switch hides dependents, cross-file/runtime prerequisites keep the row with `Needs …` + notice, configured/pending rows never hide, informational notices have no badge, all-hidden groups drop; Raw, Diagnostics, and keybinds are not gated. |
| Workspace inventory | `output.<name>.workspaces` is Dynamic (`"dynamic"`/omitted), Fixed count (1–64), or Named list (1–64 unique non-empty); non-inventory values show `Invalid value`; `min_workspaces` requires dynamic; model switches are pending edits and inventory keys never preview. |
| Config files | Discovery of unloaded `.toml` files with whole-file **Include** or **Exclude**; routing impact (`N sections`) on each row; ignore manifest `$XDG_STATE_HOME/vespera/discovered.json`; Dashboard **Config files** card with **Rescan**, **Open folder**, **Export copy**. |
| Rules | Window, layer, workspace, scratchpad, security-context; draft adds, delete, same-file reorder (cross-file refused); window and layer rules show live match counts from the last live query. Window rules evaluate `match.layout` as an exact enum (empty array unconstrained), scrolling-column `match.is_alone` (tiled only; every window of a scrolling workspace's only occupied column matches), `match.is_only_window` (floating and minimized peers count; pinned and scratchpad peers are ignored, and such a window itself never matches), `match.is_fullscreen` (the live fullscreen flag), and `match.output` (regex/substring against the connector or the monitor descriptor `<make> <model> <serial>`, used when any EDID field exists with missing fields rendered `Unknown`; connector-only when no EDID field exists, and no output never matches a configured selector). Rules using `match.is_cast_target`/`match.at_startup` carry a not-evaluated note. Layer rules match namespace and layer only, with the startup note. Apply-only. |
| Keybinds | Paged list/detail with search; New and Change action share one Action field that fuzzy-searches the action catalog inline (case-insensitive over name/usage/description, results below the field; in New keybind, typed text not picked from the list is used as the action as typed, while in Change action typing only filters and the binding keeps its current action until a catalog pick; picking an action that takes arguments opens the composer), with a Change chord editor and Record for New; the recorder covers keys plus `WheelUp`/`WheelDown`/`WheelLeft`/`WheelRight` with modifiers, mapped from the scroll direction Umbriel receives (positive vertical delta is `WheelUp`, positive horizontal is `WheelLeft`; a bare wheel is refused with `Hold a modifier and scroll.`); catalog from `umbriel msg --help`; exact duplicates block and normalized duplicates warn. Conflicts are scoped to the strict `submap[name]` chord prefix (leading whitespace, an empty name, or a missing `]` is part of the chord; the table `submap` field is a post-action transition, not layer membership). Normalization folds modifier names, order, and keysym case (`Super+K` = `Super+k`); `super`/`logo`/`win` all mean Super, `meta` is not an alias, and a spaced `Super + K` is invalid and never normalizes. The detail page lists peers as full `chord · layer · source · action` in a list capped at `keybind-conflict-max-height` under a fixed header, inside a panel bound to `content-inner-width - panel-padding * 2`; exact-duplicate messages name the source file and layer; no preview. Writes stay in `toml_edit`, so regular tables, inline tables, and scalar bindings are updated in place with decor and comments preserved, and a scalar promoted to a table keeps its original decor. The row's `Conflict` badge renders with `if`, so a conflict-free row leaves its eliding action text the full width. |
| Raw TOML | Exact-text editor with gutter, caret band, horizontal scrollbar; display-only highlighting for headers, keys, operators, strings, numbers, booleans, dates, comments, plain; syntax check before write, validation with rollback, diagnostics jump; the `Unsaved` badge renders only while dirty, so it reserves no width. |

## Verification

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build
```

CI runs fmt, clippy, build, and tests on every branch push (`.github/workflows/ci.yml`),
and a push-only `package` job builds and verifies the artifacts; successful `main` builds
also refresh the `continuous` prerelease after verification. 929 tests pass (516 unit,
3 metadata-description integration, 37 packaging consistency, 373 headless journeys),
none failing or ignored; journeys use the compiled Slint accessibility tree and need no
display.

Journeys reach a page through `TestApp::show_section`, which invokes the same
`select-section` callback a sidebar click runs, because the testing backend cannot
pointer-click a row clipped by the sidebar viewport; journeys that exercise pointer
behaviour still click. The harness starts at 920×600, the documented minimum and
`Theme.window-min-width`, instead of the testing backend's 800×600 fallback, which is
narrower than any window a user can produce, so green covers the smallest reachable
layout.

Packaging builds `target/dist/vespera` with `--profile dist` (thin LTO, one codegen unit),
while `cargo build --release` and `tools/install-local.sh` stay on the fast `release`
profile, which pays no LTO. Both compiling CI jobs use `sccache` with `-fuse-ld=lld` and
`CARGO_INCREMENTAL=0`.

| Suite | Covers |
| --- | --- |
| Unit (`src/*.rs`) | Merge, comment preservation, rollback, crash recovery (published bytes, conflicts, corrupt markers, warning-only keep), the blocking-diagnostic policy (warning-only accepted, malformed report refused), includes, history, validation, routing, discovery/ignore, export (claimed timestamp windows, collision suffixes, first-free suffix), theme, tokenizer, prerequisites, chord normalization (exact normalized strings), wheel direction mapping, action parsing, validator retry, single-instance locking, rule-entry snapshot memoization, rule match selectors (exact layout, scrolling-column alone, only-window, output), Flatpak identity parsing and native-app-ID/Flatpak autostart selection, routed rule-order notes and merge order, 72 mimeapps preservation/freshness/backup/undo/symlink/refusal tests, desktop-entry and curated MIME discovery, conservative desktop-ID filtering, release-body parsing, dotted and prerelease version comparison, and update-settings defaults/round-trip/missing/corrupt/truncated. |
| `tests/metadata_descriptions.rs` | Generated descriptions, page map, parent-leaf sharing, removed options, the renamed `layout.scrolling.scroll_step` and removed `input.mouse.scroll_wheel_step`, pinned `0.1.0` / `b111b9e3ff63` and 307-description count. |
| `tests/ui_journeys.rs` | Navigation/search, control edits, undo/redo/reset/discard/save, accordion, Advanced, Dashboard Configuration/Compositor cards, the Updates card (initial lines, toggle persistence to Vespera's settings file, Check now disabled when the check is off, no install/download control, disabled Release page) and nav count pill, rule drafts/matches/layout/alone/only-window/output/fullscreen/notes, keybind pages/merged Action field search/composer/wheel-direction recording/conflict peers/layer scoping, raw gutter/highlighting/jumps, diagnostics (seeded include file/line/column, exact messages), close guard, routing, discovery/inventory/export, config-root promotion and pinned selections, packaged-config copy (offer, byte-exact, warning-only, refusals), conflicts, layout stability, About, workspace models, preview-journal crash recovery, state-root sweeping, second-thread root resolution, the General → Autostart native app-ID branch, 20 Default Apps page journeys (curated rows/current defaults, chooser search and Current badge, immediate save/undo, external-change protection, no global controls, keyboard focus loop, 920×600 layout, all-web MIME writes), and routed-rule precedence warnings (status note, validation warning, no error banner). |
| `tests/packaging.rs` | Package identity and licence; `.deb`/`.rpm` metadata, dependencies, and disclaimers; the exact README independence disclaimer and a scan rejecting official, endorsed, affiliated, maintained-by, and member-of claims; asset install paths and sources from `target/dist/vespera`, including the `freedesktop-desktop-entry` MPL-2.0 notice and its `CREDITS.md`/`PLAN.md` pins; desktop entry and icon identity; executable, offline packaging scripts on `--profile dist` while `tools/install-local.sh` stays `--release`; `[profile.dist]` ownership of LTO and codegen settings and `[profile.release]` staying on compiled-in defaults; CI and release workflow pins kept in step, including `--profile dist`, `sccache`, byte-identical `RUSTFLAGS`, and `lld` in every compiling job; curated stable release notes extracted from the `CHANGELOG.md` version section into `RUNNER_TEMP`, rejected when the section is missing or empty, and published with `--notes-file` instead of `--generate-notes`. |

The rule and keybind corrections are pinned by
`window_rule_matching_is_only_window_counts_minimized_floating_windows`,
`window_rule_matching_output_selector_searches_the_monitor_descriptor`,
`normalize_chord_is_case_insensitive_for_keys_and_modifiers`,
`normalize_chord_accepts_umbriel_modifier_aliases_only`,
`normalize_chord_rejects_spaced_tokens`,
`keybind_layer_prefix_is_parsed_like_umbriel`,
`keybind_conflicts_ignore_other_submaps`,
`keybind_conflict_panel_handles_many_peers_at_minimum_window`,
`keybind_conflict_detail_clears_when_the_detail_closes`,
`window_rule_live_match_count_is_alone_in_a_scrolling_column`,
`window_rule_live_match_count_is_only_window_ignores_pinned_peers`,
`window_rule_live_match_count_is_only_window_counts_minimized_peers`,
`window_rule_live_match_count_is_fullscreen`,
`window_rule_live_match_count_honors_output_selector`,
`window_rule_live_match_count_honors_output_descriptor`,
`window_rule_live_match_count_uses_a_partial_edid_descriptor`,
`keybind_conflict_panel_spans_the_detail_column`,
`keybind_conflicts_require_a_strict_submap_prefix`,
`keybind_conflicts_lowercase_keysyms_and_normalize_modifiers`, and
`layer_rule_startup_selector_is_flagged`.

The rule-order and autostart corrections are pinned by
`routed_rule_add_before_a_later_rule_warns_and_keeps_the_route`,
`routed_rule_add_to_an_unloaded_file_before_a_later_rule_warns_and_keeps_the_route`,
`optional_include_with_later_rules_warns_about_a_new_required_route`,
`route_notice_flags_an_unloaded_destination_before_a_later_rule`,
`autostart_command_for_uses_the_window_app_id_for_native_apps`,
`autostart_command_for_prefers_the_flatpak_id_over_the_window_app_id`,
`parse_flatpak_info_rejects_unsafe_app_ids`, and
`autostart_picker_pid_branch_uses_the_window_app_id`.

The Default Apps page is pinned by
`default_apps_page_lists_curated_categories_and_current_defaults`,
`default_apps_choosing_an_app_saves_immediately_and_preserves_comments`,
`default_apps_undo_last_change_restores_the_previous_file`,
`default_apps_external_change_is_not_overwritten`,
`default_apps_page_has_no_global_save_discard_or_preview_controls`,
`default_apps_page_fits_minimum_window_without_clipping`,
`default_apps_chooser_tab_backtab_and_return_focus`, and
`default_apps_chooser_writes_all_web_mimes`; 30 `default_apps_*` journeys run in total,
alongside the 72 `mimeapps` unit tests.

Unit and journey names are in the suites; limits: [Known gaps](#known-gaps-and-issues).

## Known gaps and issues

### Parked work

**Portals page — dropped, not shipped.** A page for per-interface XDG desktop portal
backend selection was designed, implemented, tested, and rejected four times in review. It
is not in the shipped tree and has no milestone; do not describe it as shipped, planned, or
coming soon.

- **Why it was parked.** It writes session-wide portal configuration that affects every
  application's file dialogs; `PLAN.md` scopes v1 to Umbriel configuration; and repeated
  reviews found classes of bug from modelling `portals.conf` semantics incorrectly.
- **Where the work is.** `/tmp/opencode/portals-parked.patch` (293 KB, 7 files, clean under
  `git apply --check`). `/tmp` is ephemeral, so these findings are the real deliverable and
  must be read before any future attempt.
- **`portals.conf` semantics that the design got wrong** (the specification to follow on a
  retry):
  1. `xdg-desktop-portal` reads exactly one config per directory: for each lowercased
     `XDG_CURRENT_DESKTOP` entry it tries `<desktop>-portals.conf`, else `portals.conf`.
     They are alternatives, never precedence layers.
  2. A write target must always be a `$XDG_CONFIG_HOME` file. System (`/etc/xdg`) and
     vendor (`/usr/share`, data dirs) files are read-only, for display only, and must
     never be loaded as the write object.
  3. The created file must be one the portal will actually read: `umbriel-portals.conf`
     only when the session's desktop list contains `umbriel`, otherwise `portals.conf`.
  4. `*` means "first installed backend lexicographically" — an active preference, not
     "no override". Removing a key is a separate operation.
  5. `none` is case-sensitive. `default=none` disables only an interface with no key of
     its own; an absent `UseIn` is not an unrestricted wildcard; `UseIn` matches every
     `XDG_CURRENT_DESKTOP` entry.
  6. GKeyFile has no inline comments: `#` is value data. This is the finding that produced
     a real fix in shipped code (the Default Apps writer).
  7. `XDG_DESKTOP_PORTAL_DIR`, when set, makes every other config directory irrelevant.
     Desktop names must be validated (ASCII alphanumeric, `-`, `_`), and malformed
     `.portal` D-Bus names rejected.
  8. `xdg-desktop-portal-umbriel` implements InputCapture, ScreenCast, Screenshot, and
     GlobalShortcuts — never FileChooser. Its shipped config sets `default=umbriel;gtk`
     and a FileChooser backend of Luciole when installed, else gtk.

### High priority

- **Packaging gaps.** Prebuilt x86_64 AppImage, `.deb`, and `.rpm` artifacts now exist,
  but there is no AUR or Nix package, and Flatpak is deferred until a
  `flatpak-spawn --host` bridge and `--filesystem=home` support exist. There is no package
  signing, repository, or auto-update, and no non-x86_64 build. Artifacts target glibc
  2.35+; the AppImage needs FUSE (`libfuse2`) or `--appimage-extract-and-run`. Publishing
  requires a `v<Cargo version>` tag; `workflow_dispatch` only builds.

### Public-release hardening (deferred)

- **CI write scope and supply chain.** The `package` job holds job-level
  `contents: write` on every branch push, and actions are pinned by tag
  (`actions/checkout@v5`, `actions/upload-artifact@v4`,
  `mozilla-actions/sccache-action@v0.0.9`). Add Dependabot and CodeQL, and pin every action
  to a commit SHA.
- **GitHub protections.** There is no branch or tag protection and no immutable releases.
  The rolling `continuous` tag does not identify the build it carries; use a per-build tag
  before enabling release immutability so a refresh never has to move a protected tag.
- **Commit identity history.** Seven historical commits carry a personal email address.
  They are already public; the maintainer decides whether to rewrite history or accept it.
- **Release anchors.** The v0.1.0 release object was recreated after publication. v0.1.1 is
  the new stable anchor; never move a published tag.
- **PR-era files.** `CODE_OF_CONDUCT.md`, a pull-request template, DCO/CLA, and
  `cargo-deny`/`cargo audit` are still missing. `.github/workflows/close-pull-requests.yml`
  stays until pull requests open.
- **Unreferenced asset.** `docs/screenshot-hero.png` remains on disk but is not referenced
  by the README; either use it or delete it.

### Packaging

- cargo-generate-rpm 0.21.1 renders the RPM `DESCRIPTION` from `summary`, so `rpm -qi`
  shows the short "Unofficial …" summary; the full no-affiliation disclaimer reaches
  users only through the packaged `README.md` and `CHANGELOG.md`.
- RPMs from cargo-generate-rpm 0.21.1 omit `RPMTAG_LONGARCHIVESIZE`/`ARCHIVESIZE`, so
  `rpm2cpio` 4.14–4.18 (Ubuntu 22.04 and 24.04, Debian 12, Fedora 36–38) exits 1 with
  empty stderr after writing the complete payload. RHEL 9 carries a patched `rpm2cpio`,
  and rpm 4.19+ ships a script that works.
- Vespera therefore verifies with `rpm2archive`/`tar`. To unpack a package by hand, use
  `rpm2archive`, `bsdtar`, `rpm -i --test`, or `dnf`; the zstd payload requires
  `rpmlib(PayloadIsZstd)`, so an rpm without zstd support refuses to install it.
- The generator is pinned at 0.21.1; no released cargo-generate-rpm or rpm-rs writes the
  size tags, so revisit this if upstream emits them.
- Packaging docs that name source-only paths (`PLAN.md`, `tools/gen_metadata.py`,
  `assets/metadata.generated.json`, `Cargo.lock`) do not resolve inside an installed
  package, and the packaged `README.md` links to `CREDITS.md` and `LICENSE` can dangle:
  the `.deb` installs the licence as `copyright`, and the RPM keeps the licence and
  credits outside the README's directory. The README palette images
  (`docs/screenshot-palettes.png`, the four `docs/screenshot-dashboard-*.png` captures, and
  `docs/screenshot-palettes.gif`) share the problem: no artifact ships `docs/`, so every
  image link dangles inside an installed package. `docs/screenshot-hero.png` is no longer
  referenced by the README but is kept on disk.
- `tools/verify-packages.sh` checks package identity, version, requirements, and the
  exact payload, but not the rendered `Description`/`Summary` disclaimer.
- The CI `package` workflow artifact carries no `SHA256SUMS`; the `continuous` prerelease
  publishes `SHA256SUMS` beside the three artifacts, and versioned GitHub Releases ship
  their own. The workflow artifact remains a verification convenience, not a
  distributable release.
- CI artifacts are not byte-identical to release artifacts because the CI and release
  runner images differ; compare versions and payloads, not hashes.
- Local packaging tools are absent on the current RakuOS 45 host: `cargo-deb` 3.8.0,
  `cargo-generate-rpm` 0.21.1, `appimagetool` 1.9.1, and `dpkg-deb` are not installed, so
  `tools/package-local.sh` cannot build artifacts here; it was syntax-checked, not run
  end-to-end, and CI builds the artifacts. CI packaging and the test suite are unaffected.

### Build profile and CI caching

- `cargo deb --no-build` runs without `--profile dist`, so cargo-deb 3.8.0 classifies
  `target/dist/vespera` as a non-built asset. Benign today: the package declares explicit
  `depends`, has no `$auto`, the binary is already stripped, and the payload was verified
  byte-identical to `target/dist/vespera`. It becomes relevant only if `$auto` dependency
  generation or dbgsym generation is enabled.
- sccache is pinned by version tag (`mozilla-actions/sccache-action@v0.0.9`), not by SHA,
  consistent with the repository's other actions. It runs in the `package` job, which holds
  job-level `contents: write`, so SHA pinning is stronger supply-chain hygiene if the
  repository ever moves to SHA pins.
- sccache shows no gain on the first run after landing (cold cache), and the `check` job
  (`ubuntu-latest`) cannot share cache with `package` (`ubuntu-22.04`). Any CI speedup is
  expected after the cache warms and is not yet measured.
- Local packaging tools remain absent on this host, so the packaged artifacts were not
  rebuilt locally; see the packaging bullet above. Reviewer verification of the `.deb` and
  `.rpm` payloads is recorded in the Landed row.

### Save safety

- Save candidates are not fsynced before rename: `src/edit.rs` stages them with
  `fs::write`, unlike `atomic_replace_bytes`, so after power loss a torn target can match
  neither original nor published and be misreported as a hand-edit conflict.
- Moving an unreadable marker aside renames onto `save-transaction.corrupt.json`
  unconditionally, so an earlier corrupt marker is overwritten; use a no-replace rename
  or unique suffix, and fail cleanly when that path is a directory.
- The marker `version` field is written but never checked; an unknown version should be
  refused as unsupported/corrupt rather than parsed as version 1.
- Crash recovery judges keep-versus-restore from the merged report only, not per target:
  a crash between publishing an include and the root rename can keep already-published
  include bytes when the merged config is warning-only. Nothing is corrupt; the merged
  config is non-blocking.
- The shared policy trusts Umbriel's severity label. A diagnostic with an unrecognised
  severity blocks (fail-closed), but a future upstream downgrade of a real error to
  `warning` would loosen every gate at once.
- The validator's exit status is ignored: only empty stdout is treated as failure, so a
  validator that exits non-zero while printing a warning-only report passes every gate.
- Inherent limits: recovery is check-then-rename, so a write landing between the read and
  the restore can still be replaced, and a hand edit byte-identical to `published` is
  indistinguishable from Vespera's own bytes.

### Update check

- Startup marshalling is not covered by a journey: the journey harness builds `AppWindow`
  directly and bypasses `main`. `update_card_shows_its_initial_state_and_persists_the_toggle`
  mirrors the wiring offline (initial lines, toggle persistence, no install/download control,
  disabled Release page), but the startup spawn, the `vespera-update-check` thread, and
  `invoke_from_event_loop` delivery stay unasserted, and no test makes the request.
- The harness clears `checking_updates` after attaching the production wiring, because the
  testing backend is initialized without an event loop and the spawned thread's
  `invoke_from_event_loop` completion is dropped. The busy state, the "Checking…" label,
  and the busy half of the **Check now** gate are therefore unasserted.
- Non-discovery journey constructors read the real `$XDG_CONFIG_HOME/vespera/settings.toml`
  read-only instead of a temporary one; only `TestApp::new_discovered` installs a temporary
  `XDG_CONFIG_HOME`, and the update journeys use it.
- The response is taken at face value: a valid `tag_name` plus `html_url` from the public
  API is trusted, with no signature or TLS pinning beyond HTTPS to GitHub. This is why no
  automatic update path may exist.

### Autostart picker

- A native entry is the bare app ID from `umbriel windows`; app IDs are identifiers, not
  guaranteed shell commands, so a saved entry can fail to start the application. The picker
  does not resolve `/proc/<pid>/exe` or a desktop `Exec`, by design.
- The Flatpak identity is read from `/proc/<pid>/root/.flatpak-info` as the same user, so
  a same-user process can spoof it, and a reused PID can be read for the wrong process; the
  PID comes from `umbriel windows`, not a handshake. `flatpak run <id>` resolves the default
  branch and architecture at launch, not the installed one.
- The real `/proc` Flatpak path is covered only through the fixture seam: the unit tests
  read a temporary proc root and the journey exercises the native app-ID branch, so no test
  reads a real Flatpak process's `.flatpak-info`.
- Follow-ups: rename the boolean validator `flatpak_app_id` to
  `is_valid_flatpak_app_id`; cover a non-UTF-8 `.flatpak-info`; reword the symlink-check
  comment to acknowledge the check-then-open window before `.flatpak-info` is read.
- Saved entries are never migrated: an old host executable, a `/app/...` path, or a wrong
  `flatpak run ...` value must be removed and re-added through **Pick app…**.

### Default Apps

- The backend and page are landed: `2ddfc04` carries the writer and discovery, `ff8073c`
  the page. `src/ini.rs` is the shared byte-preserving INI line model and writer;
  `src/mimeapps.rs` rewrites `[Default Applications]`/`[Removed Associations]` in place,
  takes a private backup, refuses a file changed since load, atomically replaces the
  target, and returns an undo handle. `src/desktop_entries.rs` discovers visible
  `.desktop` entries and pins the curated category MIME lists. GKeyFile has no inline
  comments, so `#` is value data: `text/html=firefox.desktop # note` round-trips and is
  replaced correctly, and the row displays the ` # note` text because that is what the
  desktop environment reads. Choosing the current default renders identical bytes and
  skips the backup, replace, and mtime change.
- Low cleanup: the model's `empty` field is no longer read, and the row's `unset`
  presentation helper duplicates `current_text`; remove or consolidate them.
- The chooser traps Tab/Escape and returns focus, but the dimmed page remains in the
  screen-reader tree; a modal-background accessibility pass is pending.
- A category choice writes every MIME in that category; this matches the curated feature
  and is accepted, not a bug.
- There is no live watcher for external `mimeapps.list` changes after a save; changes are
  caught on page reload/open or by the save freshness check, so reopen or reload before
  editing.
- Desktop IDs containing whitespace (including an internal space), `#`, or `..` are
  rejected by both discovery and the writer, so a valid application whose `.desktop`
  filename contains a space (for example `My App.desktop`) is not offered. This is a
  conservative first-pass choice to avoid inline-comment and key parsing ambiguity and
  path-like values; a future relaxation could allow internal ASCII spaces while still
  rejecting leading/trailing whitespace and `#`.
- The MPL-2.0 notice `LICENSES/freedesktop-desktop-entry-MPL-2.0.txt` is committed in
  `2ddfc04`. Artifacts from 0.1.1 onward ship it; the 0.1.0 artifacts predate it.
- `mimeapps.list` is shared with the desktop environment and other tools. The freshness
  check protects a Vespera save, but another writer can still change the file afterward;
  reload before editing.

### Functional gaps

- Generic map and float/int array editors are missing, so those settings are read-only;
  string arrays and existing `environment.*` entries are editable. No Noctalia shell config
  editing.
- No cross-file rule reordering; it needs a consolidation flow. `match.is_cast_target`
  (window rules) and `match.at_startup` (window and layer rules) have no Umbriel 0.1.0 data
  source, so a rule using them shows a not-evaluated note and only its remaining selectors
  decide the count. Scratchpad windows report an empty workspace in `umbriel windows`, so
  Vespera cannot evaluate `match.layout`, `match.is_alone`, or `match.is_only_window` for
  them; Umbriel itself evaluates the rule against the scratchpad workspace. Other live
  selectors still apply.
- An existing binding whose action form the composer cannot represent must be edited in
  Raw TOML; the keybind pages have no inline action field.
- In the merged Action field, typed text is always the catalog filter: in New keybind it
  is also committed as the action as typed, but Change action has no free-text commit, so
  the binding keeps its current action until a catalog pick. A typed argument draft hides
  the catalog row for that action; pick the action first, then fill in its arguments. This
  is a workflow limitation, not a bug.
- The keybind layer comes only from a strict `submap[` prefix, and chord comparison folds
  keysym case: a hand-written prefix with leading whitespace, an empty name, or a missing
  `]` is part of the chord rather than a layer, and `Super+K` and `Super+k` conflict; a
  spaced `Super + K` is invalid and never equals a valid chord.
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
- Accessibility remains partial: every toolbar action and primary button is focusable and
  keyboard-activatable, but full keyboard traversal and screen-reader coverage are
  incomplete. The action catalog's `ActionRow` results are pointer-only and not
  keyboard-focusable. No localization.
- Workspace inventory keys have no live preview by design. Named → Fixed → Named
  re-seeds numeric names; Undo/Reset restores the previous names, but the seed is not
  preserved.
- Metadata coverage is 307 of 490 leaves (63%); the rest use heuristics, with the
  largest holes in per-event `animation.*` and the `scratchpad`, `workspace`, and
  `input` families. Tests never compare the asset with the installed schema; CI has no
  Umbriel, so the manual revision check in `PLAN.md` catches staleness.
- `environment.*` is restart-required upstream but absent from `restart_required`, so
  existing variables take a live preview and show no restart badge. The advanced
  Environment page edits existing variables only; its map has no add/remove editor.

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
- Sidebar search still pays a per-query prerequisite gate scan (`gate_for_key`) of roughly
  3–13 ms on broad queries after rule-entry memoization; caching or narrowing it is an
  optional follow-up.

### Config files

- No content preview or diff in the inventory; summaries only. Only `.toml` files are
  considered, and the inventory does not validate until Include. Exports are copies, not
  archives.
- A created or copied config is fixed `0644` regardless of umask; files edited in place
  keep their own modes. A copy writes only the main file: include lines survive verbatim,
  but the included files themselves are not copied, and the card names the includes it
  leaves behind.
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

### Rule routing

- The status-line rule-order note can elide at the 920 px minimum; a wrapped Window Rules
  page notice or a shorter string is planned. The note uses the raw `window_rule` key and
  names only the earliest later rule file.
- The note is built from the pre-save snapshot, so a mixed save that also deletes the later
  rule can still warn about it.
- Existing rules already in a routed file keep their old precedence; only newly added rules
  are appended to that file and still load before the later file.
- `edit::merge_order_for` duplicates the include traversal in `config.rs`; keep them in
  step.
- Missing coverage: a declared-but-missing optional target, a loaded target followed by a
  later empty list, and an unloaded target after the only existing rule file.

### UX polish

- First design-review pilot on the Dashboard found, as follow-ups not part of the skill
  change: (P1) the discovery overlay's fixed 520 px height leaves ~295 px of empty list
  with two rows, and it lacks a dialog focus trap, role, Escape handling, and initial
  focus; (P2) the scrollbar handle misses 3:1 contrast, the read-only root says "No TOML
  files found", and the Dashboard Metadata revision is proportional while About uses mono.
  No test counts change.
- No confirmation when reloading raw content and discarding edits (the button is
  explicit); no "remove key from file" reset (per-row revert removes pending edits
  only); no hover tooltips for paths or reset buttons; no Save/Discard/Cancel close
  prompt (close is refused).
- Restart-required options show only the restart badge: there is no per-row "Apply to
  see" hint, and a failed preview restore is reported in the error banner with no manual
  retry (the next start retries it).
- Startup recovery messages, including a retained marker after a conflict, render in the
  generic error banner headed "Could not make that change". A conflict has no in-app
  review, retry, or resolution action beyond that banner: a retained marker blocks every
  save including Raw until the file is fixed externally and the app restarts, and a
  "Keep my edits and discard recovery data" action is planned.
- `PrimaryButton` uses two design literals for disabled opacity (`0.4`, matching
  `ToolButton`) and the hover mix (`0.12`) instead of `ui/theme.slint` tokens.
- The first-run **Creating…** state is advisory only: creation is synchronous, so the busy
  label cannot be observed before the card clears.

### Test harness limits

- The testing backend does not materialize clipped items, so fully scrolled-out
  sidebar rows are absent; reveal is asserted via `absolute_position()` after
  `invoke_select_section`.
- Unit tests hold the process-wide `ENV_LOCK` for `TempHome`, while journeys hold a
  `SERIAL` mutex; both override `XDG_STATE_HOME`, and the Slint testing backend is
  process-global. `TempHome::with_config` also sets `XDG_CONFIG_HOME` and
  `XDG_CONFIG_DIRS` but deliberately leaves `HOME` untouched, because routing and
  discovery unit tests read `HOME` without the lock; discovered-config journeys use the
  harness `XdgHome` through `TestApp::new_discovered*` instead. The journey harness
  resolves a fixture root only under `SERIAL` and caches the process's real `HOME` on the
  first sample, because `XdgHome` swaps `HOME` for a discovery app; `real_test_root` takes
  `SERIAL` while the cache is empty. That keeps a plain app built on another thread from
  creating its directory under the discovery app's temporary tree, which the app then
  removes and leaves a recreated tree behind;
  `a_plain_app_on_another_thread_resolves_the_real_home` covers the leak. A `TestApp`
  holds `SERIAL` for its whole lifetime, so two in one test deadlock on the non-reentrant
  mutex: drop the first before building the second. Journey roots are keyed by pid and a
  per-run nonce under `~/.cache/vespera-ui-tests/state`: shared roots persist for the run,
  isolated and `reserve_state`/`with_seeded_state` roots are removed on drop, and entries
  untouched for 24 hours are swept when the suite first uses the base.
  `with_seeded_state` keeps what the test writes before construction, which is how crash
  journals and save markers are seeded. The `ExecutableFileBusy` retry is `#[cfg(test)]`
  for lib tests only. The testing backend's default size is not the component's laid-out
  size, so geometry tests always step through `set_size`.
- Journeys render no pixels: highlighting asserts kinds/columns, geometry, saved bytes,
  and accessibility, never rendered ink. IME preedit and context-menu enablement are
  unasserted; `RawTokenRun` labels can still match text queries.
- The `existed: false` recovery branch (removal of a file Vespera created) has no unit
  or journey test — the journey helper hardcodes `"existed": true` — so removal of a new
  file still equal to `published`, a modified one staying a conflict, an already-absent
  target, and a second start with a retained marker are unasserted.
- State-file mode assertions cover the state directory, preview journal, backups, and
  discovery manifest, but not every state artifact (the save marker, for example).
- There is no real-binary Umbriel integration smoke test (`#[ignore]` or env-gated):
  lib tests use fake binaries and journeys use a shell-script fake, so CI never runs the
  installed `umbriel`.
- No test hashes the app icon or the README screenshots, and there is no automated
  dependency-licence or project-scope scan.
- `tools/check-window-max-size.sh` is manual and Wayland-only, asserts width only, and
  skips when `WAYLAND_DISPLAY`, `umbriel`, or `timeout` is missing.
- An intermittent suite failure, roughly one run in ten, has not been reproduced or
  attributed to a test; it remains unexplained.

## Recommended next steps

1. **Public-release hardening** — address the deferred items in
   [Public-release hardening](#public-release-hardening-deferred): CI write scope, action
   SHA pins, Dependabot/CodeQL, GitHub protections and per-build `continuous` tags, the
   historical commit-email decision, the v0.1.1 anchor, the missing PR-era files, and the
   unreferenced hero image.
2. **Build pipeline follow-up** — read the next two CI runs to confirm the sccache hit rate;
   the first run after landing is expected to be slower on a cold cache, and the `check`
   job cannot share cache with `package`. Decide on SHA pinning for the sccache action if
   the repository adopts SHA pins.
3. **Packaging and robustness** — AUR/Nix, package signing or a repository if demand
   warrants, keyboard navigation and focus order; keep headless journeys in CI and add a
   separate screenshot job for layout/palette regressions.
4. **Raw editor polish** — highlight opt-out or per-theme hue tuning if fixed hues
   prove limiting.
5. **Keybind polish** — saved named presets if live/curated ones prove insufficient, and
   keyboard-focusable action-catalog rows (an accessibility follow-up).
6. **Search polish (optional)** — cache or narrow the `gate_for_key` prerequisite scan so
   broad sidebar queries stay under about 10 ms.
7. **Rule completeness** — cross-file consolidation, full match evaluator, bulk
   add/import.
8. **Longer term** — maps/array editors, Noctalia config schema sidecar,
   profiles/export/diff, a Flatpak host bridge, accessibility and i18n.

## Developer notes

### Key files

| Path | Purpose |
| --- | --- |
| `src/main.rs`, `src/lib.rs` | CLI/logging/instance entry; library target for tests. |
| `src/app.rs` | UI state, callbacks, search, raw editor, rule/keybind models, autostart picker. |
| `src/edit.rs`, `src/config.rs` | Preview/save/journal/rollback/doc edits including routed rule precedence; merge and provenance. |
| `src/ini.rs`, `src/mimeapps.rs`, `src/desktop_entries.rs` | Shared INI writer; XDG mimeapps reader/writer; desktop-entry/MIME discovery (Default Apps backend and page). |
| `src/dependencies.rs`, `src/toml_syntax.rs` | Prerequisite table/gating; display-only tokenizer. |
| `src/routing.rs`, `src/discovery.rs`, `src/export.rs` | Route sidecar; discovery/ignores; export. |
| `src/file_picker.rs`, `src/watch.rs`, `src/instance.rs` | Portal pickers; watcher; instance lock. |
| `src/schema.rs`, `src/metadata.rs`, `src/umbriel.rs` | Schema; metadata; Umbriel CLI/JSON/catalog. |
| `src/theme.rs`, `src/test_support.rs`, `tests/support/mod.rs` | Palette; test env; journey harness. |
| `ui/app.slint`, `ui/components.slint`, `ui/theme.slint` | Pages; controls/editors/overlay; tokens. |
| `tools/gen_metadata.py`, `tools/install-local.sh`, `tools/check-window-max-size.sh` | Descriptions; source install; max-size check. |
| `tools/package-local.sh`, `tools/package-appimage.sh`, `tools/verify-packages.sh` | Local package build; AppImage builder; artifact checks. |
| `.github/workflows/release.yml` | Tag-triggered build, verification, and GitHub Release publishing. |
| `tests/packaging.rs` | Packaging metadata and artifact consistency. |
| `Cargo.toml` | Manifest; `cargo-deb` and `cargo-generate-rpm` metadata. |
| `examples/screenshot.rs` | Dev-only README screenshot capture (not built into the app). |
| `.opencode/skills/` | Project skills, including the local design-review skill for `@vespera-ux`. |

### Invariants

- **Never write through `toml::Value`.** Field writes use `toml_edit`; raw saves write
  exact text after syntax checking.
- **Syntax tokens are display-only.** `src/toml_syntax.rs` never feeds a write path;
  its degradation (empty above 400 lines, plain tab/non-ASCII lines) must never change
  the buffer or a save.
- **`RawHighlightCache` is per-window.** `App::attach` clears it so a second window
  re-applies its own models.
- **The config root only upgrades.** Refresh promotes an existing, user-owned config over a
  packaged or missing-user selection, never replaces a writable user root, and never
  downgrades: a user root that disappears keeps its path so the first-run card returns.
  `--config` and `$VESPERA_CONFIG` stay pinned.
- **A first-run copy is byte-exact and no-clobber.** The packaged bytes are written
  verbatim (no `toml_edit` in the write path), validated as a staged candidate in the
  destination directory, published by an atomic no-clobber link, and the packaged file is
  never modified.
- **Every write is validated and backed up.** Backups are written and verified before the
  first rename; a main-config-only save pre-validates its staged candidate; every save
  records a transaction marker with each target's original and published bytes, and
  post-publish validation rolls back atomically on failure.
- **One validation policy gates every write.** `edit::blocking_diagnostics` blocks when a
  diagnostic severity is not exactly `warning`, or when `valid` is false with no
  diagnostics; warnings are reported after success. Raw, creation, routed, include, and
  recovery paths all call it rather than comparing `valid` themselves.
- **Crash recovery restores only published bytes.** On the next start, a target still
  matching what Vespera published is restored to its original bytes (or removed when the
  save created it), one still matching its original is left alone, and anything else is a
  conflict: untouched, marker kept, error naming the paths. A merged config with no
  blocking diagnostics drops the marker; a validation that cannot run keeps it for the next
  start; an unreadable marker moves to `save-transaction.corrupt.json`.
- **A preview backup is dropped only after its restore succeeds.** Failed restores stay in
  the session and the journal, surface on discard and save (logged on close), and are
  retried on the next start; closing is never blocked on a restore failure.
- **Restart-required keys never preview.** `general.autostart`, `general.xwayland`,
  `general.xwayland_native_resolution`, `general.xwayland_xsettings`, and `drm.*` skip
  `config set`, including pre-save revalidation, and wait for Save.
- **State files are private.** The journal, backups, and save marker are created `0600` in
  a `0700` `$XDG_STATE_HOME/vespera`; state temp files are `0600` too. State writers refuse
  symlinked state paths rather than following them. User config modes are preserved.
- **Inventory keys never preview.** `output.<name>.workspaces` and `.min_workspaces`
  skip `config set` and pre-save revalidation; only the staged write and post-write
  validation gate them.
- **Row display path != edit key.** `RowItem.path` is display (`path · type`);
  `RowItem.key` is the edit path.
- **Group targets must be canonicalized** with `canonical_target`; mixing
  `config.root` with canonical includes creates two groups and silently overwrites
  edits.
- **A routed rule before a later rule file saves with a note, not a refusal.** The rule
  goes to the routed file, no existing include is reordered and the route sidecar is
  untouched, and the later file is never written. Only a later empty list such as
  `window_rule = []`, a packaged target, or a target missing from the merged entries after
  save still refuses; the status line names the later file and says its rules can override
  for the same keys.
- **Autostart stages the app ID, not an executable.** A native window uses the bare
  `umbriel windows` app ID; a Flatpak window uses `flatpak run <flatpak-id>` from
  `.flatpak-info`. Both are shell-quoted; an empty app ID keeps the "no app ID" error.
  Native IDs are identifiers, not guaranteed commands, and saved entries are not migrated.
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

### Cut a release

1. Update the version in `Cargo.toml` and `CHANGELOG.md`, then commit.
2. Push a `v<version>` tag that matches the Cargo version. `.github/workflows/release.yml`
   runs the tests, builds and verifies the x86_64 AppImage, `.deb`, and `.rpm` artifacts,
   uploads them with `SHA256SUMS`, and creates or updates the GitHub Release. Stable notes
   come from the `## [<version>]` section of `CHANGELOG.md`; a missing or empty section
   fails before any release is created or updated.
3. `workflow_dispatch` builds and uploads the same artifacts without publishing.

Build the same packages locally with `tools/package-local.sh --verify`; artifacts land in
`target/package/`.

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
- Default Apps list: `$XDG_CONFIG_HOME/<desktop>-mimeapps.list` when present, else
  `$XDG_CONFIG_HOME/mimeapps.list`.
- Preview journal: `$XDG_STATE_HOME/vespera/preview-journal.json`.
- Save transaction marker: `$XDG_STATE_HOME/vespera/save-transaction.json` (removed after
  a successful save; reconciled from published bytes on the next start).
- Corrupt save marker: `$XDG_STATE_HOME/vespera/save-transaction.corrupt.json` (an
  unreadable `save-transaction.json` is moved here; saving continues).
- Backups: `$XDG_STATE_HOME/vespera/backups/`.
- Ignore manifest: `$XDG_STATE_HOME/vespera/discovered.json`.
- Instance lock: `$XDG_RUNTIME_DIR/vespera.lock`, falling back to
  `$XDG_CACHE_HOME/vespera/instance.lock`.
- `$XDG_STATE_HOME/vespera` is `0700` where Vespera creates it for the journal,
  backups, or the save marker; those files, and the state temp files beside them, are
  `0600`. State writers refuse a symlinked state path. User config files keep their own
  modes.
- Max-size check: `tools/check-window-max-size.sh` (Wayland only;
  `VESPERA_MAX_SIZE_SECONDS` timeout, default 5 s).

## Open decisions

Settled in `PLAN.md` §14: license (GPL-3.0-or-later with Slint), v1 scope (Umbriel
only), in-place editing, distribution order (tag-triggered prebuilt releases, then
AUR/Nix, Flatpak later), and branding (the Vespera name and original star mark). Still
open:

- Whether the seven fixed syntax hues should follow the palette.
- Whether to add a Noctalia config schema sidecar and edit the shell config.
