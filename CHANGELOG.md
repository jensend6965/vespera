# Changelog

Notable changes to Vespera, in the spirit of [Keep a Changelog](https://keepachangelog.com/).
Vespera is in early preview, so entries describe shipped behavior rather than a stable
interface.

> Vespera is an unofficial, community-built project. It is not part of, affiliated with, or endorsed by the Noctalia or Umbriel projects.

## [Unreleased]

### Fixed

- **Autostart now adds a launchable command for Flatpak applications.** The
  General → Autostart app picker reads a sandboxed application's ID and adds
  `flatpak run <app-id>` (for example `flatpak run com.discordapp.Discord`) instead of the
  sandbox executable (`/app/discord/Discord`), which the host cannot run. Native
  applications keep their host executable, and every staged command is shell-quoted. The
  Flatpak app ID can differ from the window's app ID.
  - **Action required:** saved entries are not migrated. Remove an existing `/app/...` path
    or an incorrect `flatpak run ...` value from General → Autostart and add the
    application again with **Pick app…**.
- **Window Rules routed before a later rule file now save with a precedence warning.**
  Adding a Window Rule to a routed file that loads before a later rule file writes the rule
  there instead of refusing. The route is unchanged and no existing include is reordered;
  the later file is never written, and the status line says that its later rules can
  override the new rule for the same keys. This includes a Noctalia-managed `noctalia.toml`
  loaded later; the main config is the only target always after it. A later empty
  `window_rule = []`, a packaged target, or a target dropped from the merged configuration
  still blocks the save.

### Changed

- The File Routing notice for a destination before a later same-kind rule now says new
  rules there will be ordered before that file and that its later rules win for the same
  keys. **Use main config** remains available when last precedence is wanted.
- The save status line appends such rule-order notes after `Saved` and any
  validation-warning count.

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
