# Contributing to Vespera

Vespera is in early preview. Please read this before opening anything.

> Vespera is an unofficial, community-built project. It is not part of, affiliated with, or endorsed by the Noctalia or Umbriel projects.

## What is welcome

- **Bug reports** and **feature requests** through the
  [issue templates](https://github.com/jensend6965/vespera/issues/new/choose).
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
