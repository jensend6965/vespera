#!/bin/sh
# Build and install Vespera for the current user.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
bindir=${XDG_BIN_HOME:-$HOME/.local/bin}
datadir=${XDG_DATA_HOME:-$HOME/.local/share}
appdir=$datadir/applications
icondir=$datadir/icons/hicolor/scalable/apps
binary=$bindir/vespera
cargo=${CARGO:-cargo}

"$cargo" build --release --manifest-path "$root/Cargo.toml"

install -Dm755 "$root/target/release/vespera" "$binary"
install -Dm644 "$root/data/dev.vespera.Vespera.svg" "$icondir/dev.vespera.Vespera.svg"

mkdir -p "$appdir"
awk -v exe="$binary" '
    $0 == "Exec=vespera" {
        print "Exec=" exe
        print "TryExec=" exe
        next
    }
    { print }
' "$root/data/dev.vespera.Vespera.desktop" > "$appdir/dev.vespera.Vespera.desktop"
chmod 644 "$appdir/dev.vespera.Vespera.desktop"

if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$appdir/dev.vespera.Vespera.desktop"
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$appdir" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$datadir/icons/hicolor" >/dev/null 2>&1 || true
fi

printf 'Installed %s\n' "$binary"
printf 'Desktop entry: %s\n' "$appdir/dev.vespera.Vespera.desktop"
