#!/bin/sh
# Build local .deb, .rpm, and AppImage artifacts into target/package.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cargo=${CARGO:-cargo}
outdir=$root/target/package
build=1
verify=0

for arg in "$@"; do
    case $arg in
        --no-build) build=0 ;;
        --verify) verify=1 ;;
        -h|--help)
            printf 'usage: %s [--no-build] [--verify]\n' "$0"
            exit 0
            ;;
        *)
            printf 'error: unknown option: %s\n' "$arg" >&2
            exit 2
            ;;
    esac
done

require() {
    if ! command -v "$1" >/dev/null 2>&1; then
        printf 'error: %s not found; install it with:\n  %s\n' "$1" "$2" >&2
        exit 1
    fi
}

# Artifact names below are x86_64-only; refuse other hosts rather than mislabel.
machine=$(uname -m)
if [ "$machine" != x86_64 ]; then
    printf 'error: only x86_64 packages are supported; uname -m reports %s\n' "$machine" >&2
    exit 1
fi

require cargo-deb 'cargo install --locked --version 3.8.0 cargo-deb'
require cargo-generate-rpm 'cargo install --locked --version 0.21.1 cargo-generate-rpm'
require "${APPIMAGETOOL:-appimagetool}" 'appimagetool 1.9.1 (https://github.com/AppImage/appimagetool); or set APPIMAGETOOL'

# Same [package]-scoped read as the release workflow and verify-packages.sh.
version=$(awk '
    /^\[package\]$/ { in_package = 1; next }
    /^\[/ { in_package = 0 }
    in_package && /^version[[:space:]]*=/ {
        value = $0
        sub(/^[^"]*"/, "", value)
        sub(/".*$/, "", value)
        print value
        exit
    }
' "$root/Cargo.toml")
if [ -z "$version" ]; then
    printf 'error: could not read the version from %s/Cargo.toml\n' "$root" >&2
    exit 1
fi

if [ "$build" -eq 1 ]; then
    (cd -- "$root" && "$cargo" build --release --locked)
fi
if [ ! -x "$root/target/release/vespera" ]; then
    printf 'error: %s/target/release/vespera is missing; run without --no-build\n' "$root" >&2
    exit 1
fi

mkdir -p -- "$outdir"
(cd -- "$root" && "$cargo" deb --no-build)
(cd -- "$root" && "$cargo" generate-rpm)

# Exact emitted names: `[package.metadata.deb] revision = ""` keeps the .deb
# free of a Debian revision, and cargo-generate-rpm defaults to release 1.
deb_src=$root/target/debian/vespera_${version}_amd64.deb
rpm_src=$root/target/generate-rpm/vespera-${version}-1.x86_64.rpm
if [ ! -f "$deb_src" ] || [ ! -f "$rpm_src" ]; then
    printf 'error: cargo deb or cargo generate-rpm produced no %s artifact; expected\n  target/debian/vespera_%s_amd64.deb\n  target/generate-rpm/vespera-%s-1.x86_64.rpm\n' "$version" "$version" "$version" >&2
    exit 1
fi

deb=$outdir/vespera_${version}_amd64.deb
rpm=$outdir/vespera-${version}-1.x86_64.rpm
appimage=$outdir/vespera-${version}-x86_64.AppImage

cp -f -- "$deb_src" "$deb"
cp -f -- "$rpm_src" "$rpm"
sh "$root/tools/package-appimage.sh" "$root/target/release/vespera" "$appimage"

printf '%s\n' "$appimage" "$deb" "$rpm"

if [ "$verify" -eq 1 ]; then
    if [ -f "$root/tools/verify-packages.sh" ]; then
        if [ -x "$root/tools/verify-packages.sh" ]; then
            "$root/tools/verify-packages.sh" "$outdir"
        else
            sh "$root/tools/verify-packages.sh" "$outdir"
        fi
    else
        printf 'note: %s/tools/verify-packages.sh not found; skipping verification\n' "$root" >&2
    fi
fi
