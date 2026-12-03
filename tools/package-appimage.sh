#!/bin/sh
# Build an AppImage from a release binary.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
outdir=$root/target/package
appdir=$outdir/vespera.AppDir

if [ "$#" -ne 2 ]; then
    printf 'usage: %s <binary> <output.AppImage>\n' "$0" >&2
    exit 2
fi

machine=$(uname -m)
if [ "$machine" != x86_64 ]; then
    printf 'error: only x86_64 AppImages are supported; uname -m reports %s\n' "$machine" >&2
    exit 1
fi

binary=$1
output=$2
appimagetool=${APPIMAGETOOL:-appimagetool}

if [ ! -x "$binary" ]; then
    printf 'error: %s is not an executable binary\n' "$binary" >&2
    exit 1
fi
if ! command -v "$appimagetool" >/dev/null 2>&1; then
    printf 'error: %s not found; install appimagetool 1.9.1 or set APPIMAGETOOL\n' "$appimagetool" >&2
    exit 1
fi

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

if [ -z "${SOURCE_DATE_EPOCH:-}" ] && command -v git >/dev/null 2>&1; then
    epoch=$(git -C "$root" log -1 --format=%ct 2>/dev/null || true)
    if [ -n "$epoch" ]; then
        SOURCE_DATE_EPOCH=$epoch
        export SOURCE_DATE_EPOCH
    fi
fi

mkdir -p -- "$(dirname -- "$output")"
rm -rf -- "$appdir"
mkdir -p -- \
    "$appdir/usr/bin" \
    "$appdir/usr/share/applications" \
    "$appdir/usr/share/icons/hicolor/scalable/apps" \
    "$appdir/usr/share/licenses/vespera" \
    "$appdir/usr/share/doc/vespera" \
    "$appdir/usr/share/doc/vespera/LICENSES"

install -m755 -- "$binary" "$appdir/usr/bin/vespera"
install -m644 -- "$root/data/dev.vespera.Vespera.desktop" "$appdir/usr/share/applications/dev.vespera.Vespera.desktop"
install -m644 -- "$root/data/dev.vespera.Vespera.svg" "$appdir/usr/share/icons/hicolor/scalable/apps/dev.vespera.Vespera.svg"
install -m644 -- "$root/LICENSE" "$appdir/usr/share/licenses/vespera/LICENSE"
install -m644 -- "$root/CREDITS.md" "$appdir/usr/share/doc/vespera/CREDITS.md"
install -m644 -- "$root/LICENSES/Noctalia-MIT.txt" "$appdir/usr/share/doc/vespera/LICENSES/Noctalia-MIT.txt"
install -m644 -- "$root/LICENSES/Umbriel-MIT.txt" "$appdir/usr/share/doc/vespera/LICENSES/Umbriel-MIT.txt"
install -m644 -- "$root/LICENSES/freedesktop-desktop-entry-MPL-2.0.txt" "$appdir/usr/share/doc/vespera/freedesktop-desktop-entry-MPL-2.0.txt"

awk -v version="$version" '
    $0 == "[Desktop Entry]" {
        print
        print "X-AppImage-Version=" version
        next
    }
    { print }
' "$root/data/dev.vespera.Vespera.desktop" > "$appdir/dev.vespera.Vespera.desktop"
chmod 644 -- "$appdir/dev.vespera.Vespera.desktop"
install -m644 -- "$root/data/dev.vespera.Vespera.svg" "$appdir/dev.vespera.Vespera.svg"
ln -s -- dev.vespera.Vespera.svg "$appdir/.DirIcon"

cat > "$appdir/AppRun" <<'EOF'
#!/bin/sh
set -eu
if [ -n "${APPDIR:-}" ]; then
    appdir=$APPDIR
else
    appdir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
fi
exec "$appdir/usr/bin/vespera" "$@"
EOF
chmod 755 -- "$appdir/AppRun"

ARCH=x86_64
export ARCH

set -- --no-appstream "$appdir" "$output"
if [ -n "${APPIMAGE_RUNTIME:-}" ]; then
    set -- --runtime-file "$APPIMAGE_RUNTIME" "$@"
fi
"$appimagetool" "$@"
