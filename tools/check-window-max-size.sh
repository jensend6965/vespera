#!/usr/bin/env bash
# Real-Wayland smoke check for the window maximum-size regression.
#
# The window declares max-width: Theme.window-max-width (100000px) so that a
# fixed-width page shell cannot leak into the winit maximum: without it a
# layout that reports its widest child as the window maximum pins the surface
# at the 920px minimum, and the window never grows. The headless UI journeys
# never ask a compositor to size a surface, so they cannot see this. This
# script starts the real binary under WAYLAND_DEBUG=1 and reads the
# xdg_toplevel set_max_size request instead.
#
# The check is read-only: it writes only under a temporary directory, edits no
# user config, uses no network, and stops only the process it spawned.
set -euo pipefail

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cargo=${CARGO:-cargo}

usage() {
    cat <<'EOF'
Usage: tools/check-window-max-size.sh [binary]

Start Vespera on the current Wayland session, read the xdg_toplevel
set_max_size request from its WAYLAND_DEBUG output, and fail when the maximum
width is capped at the 920 px minimum window width (or anything below
100000 px).

Arguments:
  binary    Vespera binary to check. Default: target/debug/vespera, built with
            cargo first when it is missing.

Skips and exits 0 when WAYLAND_DISPLAY is unset, when umbriel is not on PATH,
or when timeout(1) is unavailable, and also when Vespera exits before the
timeout without a set_max_size request (another instance holding the lock or a
startup failure is reported separately).

Fails when Vespera runs the full timeout and never sends set_max_size: that
means the window never mapped or the sizing path changed.
EOF
}

if [ "${1:-}" = "-h" ] || [ "${1:-}" = "--help" ]; then
    usage
    exit 0
fi
if [ "$#" -gt 1 ]; then
    usage >&2
    exit 2
fi

binary=${1:-$root/target/debug/vespera}

skip() {
    printf 'skip: %s\n' "$*"
    exit 0
}

fail() {
    printf 'FAIL: %s\n' "$*" >&2
    exit 1
}

[ -n "${WAYLAND_DISPLAY:-}" ] || skip "WAYLAND_DISPLAY is not set (run inside a Wayland session)"
umbriel=$(command -v umbriel) || skip "umbriel is not on PATH"
command -v timeout >/dev/null 2>&1 || skip "timeout(1) is not available"

if [ ! -x "$binary" ]; then
    printf 'Building %s\n' "$binary"
    "$cargo" build --manifest-path "$root/Cargo.toml"
fi
[ -x "$binary" ] || fail "$binary is not executable"

if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -d "$XDG_RUNTIME_DIR" ] && [ -w "$XDG_RUNTIME_DIR" ]; then
    tmp=$(mktemp -d "$XDG_RUNTIME_DIR/vespera-max-size.XXXXXX")
else
    tmp=$(mktemp -d "${TMPDIR:-/tmp}/vespera-max-size.XXXXXX")
fi
cleanup() { rm -rf "$tmp"; }
trap cleanup EXIT

mkdir -p "$tmp/state"
cat > "$tmp/config.toml" <<'EOF'
[general]
mod_key = "Super"

[keybinds]
"Super+Q" = "close-window"
EOF

log=$tmp/wayland.log
seconds=${VESPERA_MAX_SIZE_SECONDS:-5}
status=0
WAYLAND_DEBUG=1 XDG_STATE_HOME=$tmp/state timeout --kill-after=2 "$seconds" \
    "$binary" --config "$tmp/config.toml" --umbriel "$umbriel" --section keybinds \
    >/dev/null 2>"$log" || status=$?
timed_out=false
case $status in
    0) ;;
    124 | 137) timed_out=true ;;
    *)
        printf 'Vespera exited with status %s before the window settled:\n' "$status" >&2
        tail -n 20 "$log" >&2
        fail "the smoke check could not observe a window"
        ;;
esac

matches=$(grep -oE 'set_max_size\([0-9]+, *[0-9]+\)' "$log" || true)
if [ -z "$matches" ]; then
    if [ "$timed_out" = true ]; then
        printf 'Vespera ran for the full %ss without an xdg_toplevel set_max_size request:\n' "$seconds" >&2
        tail -n 20 "$log" >&2
        fail "no set_max_size request in the full timeout; the window never mapped or the size path changed"
    fi
    skip "Vespera exited before the ${seconds}s timeout without a set_max_size request (another instance or a startup failure is reported separately)"
fi

last=$(printf '%s\n' "$matches" | tail -n 1)
width=$(printf '%s\n' "$last" | sed -E 's/.*\(([0-9]+), *[0-9]+\)/\1/')
height=$(printf '%s\n' "$last" | sed -E 's/.*\([0-9]+, *([0-9]+)\)/\1/')
min_width=920
unbounded=100000

if [ "$width" -eq 0 ]; then
    printf 'ok: window maximum is unbounded (set_max_size(%s, %s))\n' "$width" "$height"
    exit 0
fi
if [ "$width" -ge "$unbounded" ]; then
    printf 'ok: window maximum width is %s (set_max_size(%s, %s))\n' "$width" "$width" "$height"
    exit 0
fi

printf 'observed set_max_size requests:\n' >&2
printf '%s\n' "$matches" | sed 's/^/  /' >&2
if [ "$width" -eq "$min_width" ]; then
    fail "maximum width $width equals the $min_width px minimum window width; a fixed-width page shell is sizing the window"
fi
fail "maximum width $width is below $unbounded; the window cannot grow past a fixed-width page shell"
