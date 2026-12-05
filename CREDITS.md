# Credits and third-party notices

> Vespera is an unofficial, community-built project. It is not part of, affiliated with, or endorsed by the Noctalia or Umbriel projects.

Vespera's code is GPL-3.0-or-later. The projects below are used or referenced under
their own licenses.

## Design language

Vespera's visual language is inspired by **Noctalia v5**, a native Wayland desktop
shell by the Noctalia contributors.

- Project: https://github.com/noctalia-dev/noctalia
- License: MIT
- Inspiration: the radius scale follows Noctalia v5 `lib/ui/style.h` under MIT and is
  cited in `ui/theme.slint`; the wider spacing scale and the control sizes are Vespera's
  own adaptation, alongside the Material 3 color-role vocabulary and grouped settings rows.
  No Noctalia palette colors, logos, wordmarks, icons, or application artwork are copied.
- The upstream MIT notice for the referenced material is in
  `LICENSES/Noctalia-MIT.txt`.
- Attribution: see the "Design language" section of `PLAN.md`.

## Configuration schema and descriptions

The option schema is read at runtime from the installed **Umbriel** binary.

- Project: https://github.com/noctalia-dev/umbriel
- License: MIT; the upstream notice is in `LICENSES/Umbriel-MIT.txt`.
- `assets/metadata.generated.json` contains descriptions derived from Umbriel's user
  documentation, with the source project and revision recorded in the file.
- Regenerate with `tools/gen_metadata.py`.

## Icons

The line icons in `ui/icons/` are original Vespera artwork: 24 × 24 view box,
1.8 px stroke, tinted at runtime through `Image.colorize`. They are licensed
GPL-3.0-or-later with the project and are not copied from Noctalia, Umbriel, Tabler,
or any other icon set.

## GUI toolkit

Slint is used under its GPLv3 option.

- Project: https://github.com/slint-ui/slint
- License: GPL-3.0-only, or commercial/royalty-free alternatives
- `i-slint-backend-testing` is a dev-only dependency for the headless UI journeys. It is
  pinned to the Slint version and used under the GPL-3.0 option.

## Rust crates

`serde`, `serde_json`, `toml`, `toml_edit`, `fuzzy-matcher`, `regex`, `thiserror`,
`anyhow`, `tracing`, `futures`, and `url` are used under their respective
MIT/Apache-2.0 licenses. `ashpd` (MIT; https://github.com/bilelmoussaoui/ashpd)
opens the XDG desktop file chooser portal. See `Cargo.lock` for the exact
dependency set.

`ureq` 2.12.1 (MIT OR Apache-2.0; https://github.com/algesten/ureq) performs the read-only
GitHub Releases API request behind the documented notify-only release check in
`src/update.rs`. It uses rustls, so no OpenSSL or native-tls is linked.

`tracing-subscriber` 0.3 (MIT; https://github.com/tokio-rs/tracing) initializes logging
and the `RUST_LOG` filter.

`freedesktop-desktop-entry` 0.8.4 is used unmodified as a Rust dependency
(`default-features = false`) for the Default Apps backend, not as copied source. It is
MPL-2.0 (https://github.com/pop-os/freedesktop-desktop-entry), statically linked, and
MPL-2.0 is compatible with Vespera's GPL-3.0-or-later license. The upstream notice is in
`LICENSES/freedesktop-desktop-entry-MPL-2.0.txt`.

`png` 0.18 (MIT OR Apache-2.0) is a **dev-only** dependency: `examples/screenshot.rs`
uses it to encode the README screenshots. It is not linked into the application.

Screenshots in `docs/` show only Vespera's own window and contain no Noctalia or
Umbriel logos or application artwork.

## Packaging

- **AppImage type-2 runtime** (AppImageKit/type2-runtime), MIT. The release workflow
  embeds the pinned 20251108 x86_64 runtime into every released AppImage;
  `tools/package-appimage.sh` accepts it through `APPIMAGE_RUNTIME`.
  - Project: https://github.com/AppImage/type2-runtime
  - License: MIT; the upstream notice is reproduced below.
  - The runtime statically links musl libc, libfuse, squashfuse, libzstd, and zlib under
    their own licenses, as listed in that notice.
- `cargo-deb` 3.8.0, `cargo-generate-rpm` 0.21.1, and `appimagetool` 1.9.1 are build-time
  tools run by `tools/package-local.sh` and `.github/workflows/release.yml`. No code from
  them is copied into Vespera, and each remains under its own license. `sccache` and `lld`
  are used only in CI (the `mozilla-actions/sccache-action` action and the `lld` package);
  no code from either is copied into Vespera or shipped in an artifact, and each remains
  under its own license.
- Every artifact carries `CREDITS.md` and the third-party notices. The `.deb` installs
  the MIT notices under `/usr/share/doc/vespera/` with the licence as `copyright`; the
  RPM installs them under `/usr/share/licenses/vespera/`; the AppImage keeps `CREDITS.md`
  and the MIT notices under `usr/share/doc/vespera/` and the licence at
  `usr/share/licenses/vespera/LICENSE`.
- The `freedesktop-desktop-entry` MPL-2.0 notice ships as
  `freedesktop-desktop-entry-MPL-2.0.txt` beside `CREDITS.md`: in the `.deb` and AppImage
  under `/usr/share/doc/vespera/`, and in the RPM under `/usr/share/licenses/vespera/`.
  The repository source remains `LICENSES/freedesktop-desktop-entry-MPL-2.0.txt`.
- No Noctalia, Umbriel, or AppImage logos or wordmarks are used in the packaging.

Upstream runtime notice:

```
MIT License

Copyright (c) 2004-23 probonopd

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

The AppImage runtime executable contains statically linked code from
the following third party libraries, which are licensed under
the following terms:

* musl libc, licensed under the terms of
  https://git.musl-libc.org/cgit/musl/tree/COPYRIGHT
* libfuse, licensed under the terms of
  https://github.com/libfuse/libfuse/blob/master/LGPL2.txt
* squashfuse, licensed under the terms of
  https://github.com/vasi/squashfuse/blob/master/LICENSE
* libzstd, licensed under the terms of
  https://github.com/facebook/zstd/blob/dev/LICENSE
* zlib, licensed under the terms of
  https://zlib.net/zlib_license.html
```
