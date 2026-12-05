# Changelog

Notable changes to Vespera, in the spirit of [Keep a Changelog](https://keepachangelog.com/).
Vespera is in early preview, so entries describe shipped behavior rather than a stable
interface.

> Vespera is an unofficial, community-built project. It is not part of, affiliated with, or endorsed by the Noctalia or Umbriel projects.

## [Unreleased]

## [0.1.1] — 2026-12-05

### Added

- **A redesigned Dashboard.** The old summary grid is replaced by **Configuration**
  (config file, source, includes, and pending edits, with **Open folder** and **Export
  copy**), **Compositor** (installed Umbriel, the pinned metadata revision and commit date
  with a matches/differs pill, the schema line, and live counts), and **Updates** cards. A
  **Config files** card lists the TOML files with content in the folder, showing each
  file's routing impact, with **Rescan**, **Open folder**, and **Export copy** actions; its
  rows offer **Include**, **Exclude**, and **Unignore**. The Diagnostics sidebar item shows
  the blocking-issue count, and the About page gains a **Schema** card with the option
  count, the pinned metadata, and the write-safety summary.
- **Notify-only release check.** One read-only `GET` to this repository's public GitHub
  Releases API; the Dashboard **Updates** card shows the current and latest published
  versions and marks an update only when the published version is strictly newer.
  **Release page** opens the release in a browser. The startup check is on by default and
  can be turned off; with it off, Vespera makes no outbound request at all, including the
  manual **Check now**. It never downloads, executes, installs, or replaces anything, and
  `.deb`/`.rpm` updates stay with the package manager. Failure is silent, and the
  preference is stored in Vespera's own settings file, never Umbriel's configuration.
- **Live Outputs choices.** When an output advertises modes, the Mode row becomes a
  dropdown of `WxH@Hz` values plus `highest_refresh` and `highest_resolution`, with a text
  field otherwise. Position is a two-field X/Y editor that never writes an empty array and
  keeps typed values after a rejected commit.
- **Copy a distribution's configuration on first run.** When Vespera falls back to a
  packaged system configuration and no user config exists, the Dashboard offers **Copy
  configuration**, which copies the packaged bytes exactly, validates them, and turns
  editing on; **Create blank configuration** writes the starter file as the secondary
  action. No offer is made over an explicit or environment-pinned selection.
- **Default Apps page.** A new sidebar page lists ten curated categories (Web browser,
  Mail, File manager, Terminal, Text editor, Image viewer, Video player, Music player,
  Calendar, PDF viewer) with the current default. Choosing an installed application
  searches by name or app ID, marks the current choice, and saves immediately to the XDG
  `mimeapps.list` with a private backup and page-local **Undo last change**. External edits
  are detected and not overwritten, and the page has no global Save or preview.

### Changed

- **The keybind Action field searches the action catalog inline.** New keybind and Change
  action share one Action field that filters the catalog as you type (fuzzy and
  case-insensitive), with the results directly below it; the separate **Find an action** box
  is gone. In New keybind, text not picked from the list is used as the action exactly as
  typed; in Change action, typing only filters the catalog and the binding keeps its current
  action until you pick a replacement. Picking an action that takes arguments opens its
  argument editor. Because the typed text is the filter, pick the action first and then fill
  in its arguments; typing an argument draft first hides the row you would click.
- **The UI font follows the desktop interface font.** The family comes from the desktop's
  configured font (`gsettings`, then GTK `settings.ini`, then `Sans`), including desktops
  that use a coding font; paths, raw TOML, and code keep the separate monospace family.
- **Option descriptions were refreshed for Umbriel 0.1.0 revision `b111b9e3ff63`
  (commit `2026-12-03`).** The asset now covers 307 of 490 leaves (63%) on the 586-entry /
  490-leaf schema. `input.mouse.scroll_wheel_step` moved to
  `layout.scrolling.scroll_step`, and new descriptions cover
  `window_rule[].match.is_fullscreen`, `appearance.blur.client_requests`,
  `input.focus.refocus_raises`, and the `input.mouse.scroll_factor` family.
- **Source installs build faster.** `tools/install-local.sh` now builds the `release`
  profile without link-time optimization, so it compiles in less time and installs a larger
  binary (about 46 MB). The packaged AppImage, `.deb`, and `.rpm` artifacts use a separate
  `dist` profile and are unchanged in size and behavior. No action is required.
- **Refresh picks up a new user config.** Refresh and Rescan re-resolve the main config and
  promote a user configuration that has appeared, while never replacing a writable user
  root or downgrading one that disappears; `--config` and `$VESPERA_CONFIG` stay pinned.
- **Packages include the Default Apps page and its MPL-2.0 notice.** Prebuilt artifacts now
  also ship the `freedesktop-desktop-entry` notice; the 0.1.0 artifacts predate both the
  notice and the page.
- **A rolling `continuous` prerelease.** Successful `main` builds publish an unsigned
  `continuous` prerelease with the AppImage, `.deb`, `.rpm`, and `SHA256SUMS`; versioned
  releases remain tag-triggered.
- The File Routing notice for a destination before a later same-kind rule now says new
  rules there will be ordered before that file and that its later rules win for the same
  keys. **Use main config** remains available when last precedence is wanted.
- The save status line appends such rule-order notes after `Saved` and any
  validation-warning count.
- Choosing the app that is already the default no longer rewrites `mimeapps.list`: when
  the result would be identical there is no backup, no atomic replace, and no modification
  time change. No action required.

### Fixed

- **Keybind wheel recording uses the correct direction.** The chord recorder had both
  wheel axes inverted: scrolling up recorded `WheelDown`, and horizontal scrolls recorded
  the opposite `WheelLeft` or `WheelRight`. It now records all four directions from the
  scroll direction Umbriel receives.
  - **Action required:** a wheel binding recorded with an earlier Vespera build now fires
    in the opposite scroll direction Umbriel receives. Re-record it with the chord recorder,
    or swap `WheelUp`/`WheelDown` and `WheelLeft`/`WheelRight` for that binding in the TOML.
- **Window rules evaluate `match.is_fullscreen`.** The live window list now exposes the
  fullscreen flag, so rules that match or exclude fullscreen windows show the correct live
  match count. `match.is_cast_target` and `match.at_startup` still lack a live data source,
  and the workspace selectors on scratchpad windows (`match.layout`, `match.is_alone`,
  `match.is_only_window`) remain unavailable because `umbriel windows` reports an empty
  workspace for them.
- **Warning-only configurations save again.** Umbriel reports `valid: false` whenever any
  diagnostic exists, warnings included, so a save whose only diagnostics were warnings was
  refused. Every write now blocks only on a diagnostic other than a warning, reports
  warnings after a successful save, and recovery keeps a save that produced no blocking
  diagnostics.
- **Outputs labels are no longer ambiguous.** The output card's workspace layout setting
  reads **Layout mode** instead of sharing **Mode** with the display mode, and screen cast
  effect has its own label.
- **Dashboard detail rows stay legible.** The divider was vertically centred on the row and
  could cut through the text; it is now anchored to the row top.
- **Every toolbar action is keyboard-reachable.** Secondary toolbar actions join the tab
  order, activate with Return or Space, show a focus ring, and do not take focus when
  disabled; hidden **Unsaved** and **Conflict** badges no longer reserve width.
- **Autostart uses the native app ID and `flatpak run` for Flatpak.** The General →
  Autostart app picker now adds the bare app ID reported by `umbriel windows` for a native
  window (for example `dev.noctalia.luciole`, `dev.vespera.Vespera`, or `steam`) instead
  of a resolved host executable. A Flatpak window still adds `flatpak run <flatpak-id>`
  from `.flatpak-info`, because the window app ID can differ and the sandbox executable
  cannot run on the host. Native app IDs are identifiers, not guaranteed shell commands.
  Every entry is shell-quoted.
  - **Action required:** saved entries are not migrated. Remove an old host executable,
    an existing `/app/...` path, or an incorrect `flatpak run ...` value from
    General → Autostart and add the application again with **Pick app…**.
- **Default Apps no longer corrupts a hand-written value containing `#`.** The XDG
  `mimeapps.list` format has no inline comments, so `text/html=firefox.desktop # note` is
  one value. Vespera previously read it as `firefox.desktop` and could rewrite it as
  `newapp.desktop # note`, which is not a valid desktop ID; it now round-trips and is
  replaced correctly. A row shows such a value including the ` # note` text, because that
  is what the desktop environment reads. No action required.
- **Sidebar search stays responsive with rules configured.** The search re-read and
  re-parsed every loaded config file on each keystroke; rule entries are now read once per
  loaded configuration, so typing in the search field no longer stalls. No action required.
- **Window Rules routed before a later rule file now save with a precedence warning.**
  Adding a Window Rule to a routed file that loads before a later rule file writes the rule
  there instead of refusing. The route is unchanged and no existing include is reordered;
  the later file is never written, and the status line says that its later rules can
  override the new rule for the same keys. This includes a Noctalia-managed `noctalia.toml`
  loaded later; the main config is the only target always after it. A later empty
  `window_rule = []`, a packaged target, or a target dropped from the merged configuration
  still blocks the save.

## [0.1.0] — 2026-11-30

First public preview, licensed GPL-3.0-or-later, with prebuilt x86_64 AppImage, Debian
`.deb`, and RPM `.rpm` packages attached to the GitHub Release. `tools/install-local.sh`
remains the source install.

### Added

- **Schema browser.** The option schema is read from the installed `umbriel` binary and
  grouped into sections and cards, with fuzzy search over labels, paths, descriptions,
  groups, and sections. Advanced mode reveals internal options and the raw editor.
- **Safe editing.** Comment- and format-preserving writes to the owning file, live preview
  of scalar values through `umbriel config set` (restored on discard, undo, or failure),
  validation before and after save, timestamped backups, automatic rollback on failure,
  undo/redo, per-row revert, and crash recovery through a preview journal.
- **Hardened saving.** Previews are never lost to a failed restore: the override stays in
  the recovery journal, the failure is reported, and the next start retries it. Backups
  are verified before a file is replaced, and an interrupted save is resolved on the next
  start: a completed write is kept or the previous files restored, a hand edit made after
  the crash is preserved rather than overwritten, and an unreadable recovery marker is set
  aside automatically so saving can continue. Options known to need a restart wait for Save
  instead of previewing, keybind edits keep their comments and formatting, and the recovery
  journal, backups, and save markers under its state directory are readable only by you.
- **First-run setup.** When the main config file is missing, the Dashboard shows its path
  and a **Create configuration** button that writes a comment-only starter file, validates
  it with Umbriel, and turns editing on. If the file appears elsewhere in the meantime,
  the card clears and the "already exists" message stays visible.
- **Includes and provenance.** The main config plus required and optional includes are
  merged with Umbriel's rules, and every row shows the file that owns it.
- **Rules.** Window, layer, workspace, scratchpad, and security-context rules with draft
  adds, delete, and same-file reordering. Window and layer rules show live match counts
  from the last query; window selectors are evaluated live except cast-target and startup,
  which are flagged as not evaluated, and the workspace selectors of scratchpad windows,
  which `umbriel windows` reports without a workspace.
- **Keybinds.** Paged list and detail, chord recorder, action catalog with an argument
  composer, and duplicate detection whose details name each peer's chord, layer, and
  source file.
- **Outputs and workspaces.** Per-output tabs and editors, plus dynamic, fixed-count, and
  named workspace models.
- **Routing and discovery.** Per-section destination files in a sidecar, and discovery of
  unloaded `.toml` files with explicit Load or Ignore.
- **Raw TOML editor.** Exact-text saves with validation, plus display-only syntax
  highlighting for the fallback path.
- **Theming.** Palette import from the system theme files, with dark and light fallbacks.
- Downloadable x86_64 packages: an AppImage, a Debian `.deb`, and an RPM `.rpm`, built by
  a tag-triggered GitHub Actions workflow, verified, and attached to the matching GitHub
  Release with a `SHA256SUMS` file.

### Known limitations

- Map and numeric-array options are read-only; string arrays are editable.
- Cross-file rule reordering is refused.
- Raw highlighting stops above 400 lines and treats tab or non-ASCII lines as plain text.
- Accessibility remains partial: keyboard navigation and screen-reader coverage are
  incomplete.

### Notes

Install requirements and packaging caveats are in the README.

See [README.md](README.md) for the current gaps and [PLAN.md](PLAN.md) for milestones.
