# Changelog

Notable changes to Vespera, in the spirit of [Keep a Changelog](https://keepachangelog.com/).
Vespera is in early preview, so entries describe shipped behavior rather than a stable
interface.

> Vespera is an unofficial, community-built project. It is not part of, affiliated with, or endorsed by the Noctalia or Umbriel projects.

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
- The `.deb` and `.rpm` install the desktop entry, SVG icon, license/copyright, README,
  changelog, `CREDITS.md`, and both third-party MIT notices, and declare their runtime
  dependencies (fontconfig, libgcc, and glibc 2.35 or newer). The AppImage carries the
  binary, desktop entry, icon, license, `CREDITS.md`, and the MIT notices.
- `tools/install-local.sh` remains the build-and-install-from-source path.

### Known limitations

- Map and numeric-array options are read-only; string arrays are editable.
- Cross-file rule reordering is refused.
- Raw highlighting stops above 400 lines and treats tab or non-ASCII lines as plain text.
- Accessibility is basic: keyboard navigation and screen-reader coverage are partial.

### Notes

- The artifacts are unsigned, and there is no package repository or auto-update. They are
  x86_64 and target glibc 2.35 or newer.
- The packages do not bundle Umbriel; `umbriel` must be on `PATH`, and a Wayland session is
  required.
- The AppImage needs FUSE; install `libfuse2` where available or run with
  `--appimage-extract-and-run`.
- Flatpak is deferred: the sandbox cannot execute the host `umbriel` binary without
  `flatpak-spawn --host`, and full config editing would require `--filesystem=home`.
- RPM packages are built with cargo-generate-rpm 0.21.1, which omits a payload-size
  header, so `rpm2cpio` 4.14–4.18 (Ubuntu 22.04/24.04, Debian 12) exits 1 with empty
  stderr after writing the complete payload; unpack with `rpm2archive` or `bsdtar`
  instead. Installing with `dnf` or `rpm` is unaffected.

See [README.md](README.md) for the current gaps and [PLAN.md](PLAN.md) for milestones.
