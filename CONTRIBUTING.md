# Contributing to Vespera

Vespera is in early preview. Please read this before opening anything.

> Vespera is an unofficial, community-built project. It is not part of, affiliated with, or endorsed by the Noctalia or Umbriel projects.

## What is welcome

- **Bug reports** and **feature requests** through the
  [issue templates](https://github.com/jensend6965/vespera-umbriel-gui-settings/issues/new/choose).
- Bug reports are read on a best-effort basis; there is no support SLA.

## What is not

- **Pull requests are not being accepted for now.** Review capacity is limited during the
  early preview, so PRs are closed or declined without review. Do not open one expecting
  a merge. The project is release-based until that changes.
- Opened pull requests are closed automatically by
  `.github/workflows/close-pull-requests.yml`.

## Releases

Maintainers cut releases by pushing a `v<version>` tag that matches the version in
`Cargo.toml`. `.github/workflows/release.yml` runs the test suite, builds and verifies
x86_64 AppImage, `.deb`, and `.rpm` artifacts, and attaches them with `SHA256SUMS` to the
GitHub Release. `workflow_dispatch` builds the same artifacts without publishing.

Release notes list user-facing changes and any required action only; install and platform
requirements stay in `README.md` and are not repeated in the notes.

## Development workflow

How maintainers prepare changes; this does not change the policy on pull requests.

- **Test-driven development is required.** Every behavior change in `src/` or `ui/` starts
  with a test that fails for the right reason, then the change, then a green run.
  Test-first, not test-after.
- **Every bug fix lands with a regression test** that fails before the fix and names the
  bug it covers. A fix without one is incomplete.
- **Config safety never changes without a test that would fail if the guarantee
  regressed**: validate before save, atomic write, backup, rollback, crash recovery, and
  preview restore.
- **A change clears `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test`, and review** before it is ready.
- **The test suite is headless and offline.** UI journeys run against the compiled Slint
  accessibility tree and need no display. CI installs no `umbriel` binary, so tests must
  not silently skip when `umbriel` is missing.

## Bug report checklist

A useful report includes:

- Output of `vespera --version`.
- Output of `umbriel --version`, including the revision.
- Distribution, compositor session (Wayland), and how Vespera was built or installed.
- Steps to reproduce, with the expected and actual result.
- A short `RUST_LOG=debug` excerpt around the failure.

Redact personal config paths and values before posting. Never attach a full real config.

## Config safety

Vespera writes to your configuration files, so reproduction matters:

- Reproduce with a temporary config in a scratch directory, for example
  `vespera --config /tmp/vespera-test/config.toml`, not your live config.
- A minimal config that triggers the bug is far more useful than your full one.
- Do not ask maintainers to run privileged commands, install packages, or access your
  machine to reproduce an issue.

## Behavior

Be respectful and keep issues on topic. Harassment, personal attacks, and off-topic
threads are not welcome.

## Rights

Submitting an issue does not grant the project a license to your text or attachments.
Vespera itself is licensed GPL-3.0-or-later; see [LICENSE](LICENSE).
