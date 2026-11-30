# Security policy

## Reporting a vulnerability

Use GitHub's private vulnerability reporting on the
[Security Advisories](https://github.com/jensend6965/vespera/security/advisories/new) page.
Do not open a public issue for a security problem.

Reports are handled on a best-effort basis. There is no bug bounty.

## In scope

- Config corruption, or loss of comments and formatting, during a write.
- Unexpected writes outside the selected config folder or its includes. Vespera
  intentionally writes backups, the preview journal, the ignore manifest, and the
  instance lock under `$XDG_STATE_HOME/vespera/` and `$XDG_RUNTIME_DIR` or the cache
  directory; exports go to the folder chosen through the portal, falling back to
  `$XDG_STATE_HOME/vespera/exports` when no destination is picked. A write anywhere
  else is in scope.
- Path traversal through route handling. Routes are validated (relative `.toml` only,
  no `..`, under the user's config or home, symlinked parent components rejected; the
  main config target may itself be a symlink and is written through). Includes
  are user-specified paths and may be absolute by design, so only unintended include
  resolution is in scope.
- A preview override that is not restored after discard, undo, failure, save, or crash.
- Instance-lock or preview-journal mishandling.
- Misuse of the XDG desktop portal pickers.

## Out of scope

- Bugs in Umbriel itself; report those
  [upstream](https://github.com/noctalia-dev/umbriel/issues).
- Issues that require root privileges to trigger.
- Social engineering.

## Privacy

Vespera contains no telemetry, accounts, or network services. It reads local
configuration and invokes the local `umbriel` binary; nothing is sent anywhere.
