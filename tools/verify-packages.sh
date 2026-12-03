#!/bin/sh
# Verify the built Vespera .deb, .rpm, and AppImage artifacts.
#
# Checks package identity, the exact payload each artifact may contain, and
# `vespera --version` from every artifact. Paths that could ship user configs or
# secrets are rejected. Extraction happens in a temporary directory that is
# removed on exit; the artifacts, the network, and the system package database
# are never touched.
#
# Tools: dpkg-deb for .deb, rpm + rpm2archive + tar for .rpm, and the artifact
# itself for AppImage extraction (no FUSE needed). A missing tool fails that
# artifact; it never silently passes.
set -eu

export LC_ALL=C

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
program=${0##*/}
fail_count=0
pass_count=0

usage() {
    printf 'usage: %s <artifact-dir>\n' "$program" >&2
    printf 'Verifies the .deb, .rpm, and AppImage artifacts built for Vespera.\n' >&2
}

if [ "$#" -ne 1 ]; then
    usage
    exit 2
fi

artifacts=$1
if [ ! -d "$artifacts" ]; then
    printf 'error: %s is not a directory\n' "$artifacts" >&2
    usage
    exit 2
fi
artifacts=$(CDPATH='' cd -- "$artifacts" && pwd)

# Same [package]-scoped read as the release workflow and the packaging scripts.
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
case $version in
    [0-9]*.[0-9]*.[0-9]*) ;;
    *)
        printf 'error: could not read a package version from %s/Cargo.toml\n' "$root" >&2
        exit 1
        ;;
esac

work=$(mktemp -d "${TMPDIR:-/tmp}/vespera-verify.XXXXXX") || {
    printf 'error: could not create a temporary directory\n' >&2
    exit 1
}
cleanup() { rm -rf -- "$work"; }
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

failed() {
    printf 'FAIL %s: %s\n' "$1" "$2" >&2
    fail_count=$((fail_count + 1))
}

# collect <dir> <glob> <out>: one artifact path per line, sorted. A bare glob
# that matches nothing stays literal and is skipped, so an absent type is
# reported by the caller instead of silently passing.
collect() {
    : > "$3"
    for candidate in "$1"/$2; do
        if [ -f "$candidate" ]; then
            printf '%s\n' "$candidate" >> "$3"
        fi
    done
    sort -o "$3" "$3"
}

# list_tree <dir> <out>: relative paths in <dir>, one per line. Fails closed, so
# an unreadable directory can never look like an empty, passing tree.
list_tree() {
    if ! entries=$(CDPATH='' cd -- "$1" && find . -mindepth 1 -print); then
        return 1
    fi
    printf '%s\n' "$entries" | sed -e 's|^\./||' | sort > "$2"
}

expect_path() {
    if ! grep -Fxq "$2" "$1"; then
        failed "$3" "missing $2"
    fi
}

# expect_line <label> <file> <exact line>: the file contains that whole line.
expect_line() {
    if ! grep -Fxq "$3" "$2"; then
        failed "$1" "control metadata lacks '$3'"
    fi
}

expect_version() {
    label=$1
    binary=$2
    display=$3
    if [ ! -f "$binary" ]; then
        failed "$label" "missing $display"
        return
    fi
    if [ ! -x "$binary" ]; then
        failed "$label" "$display is not executable"
        return
    fi
    if ! output=$("$binary" --version 2>&1); then
        failed "$label" "$display --version failed: $output"
        return
    fi
    if [ "$output" != "vespera $version" ]; then
        failed "$label" "$display --version printed '$output', expected 'vespera $version'"
    fi
}

# check_tree <kind> <label> <path-list>: exact payload allowlist. Anything not
# listed for that artifact kind, and every path that could reach user data or a
# bundled compositor, fails the artifact.
check_tree() {
    kind=$1
    label=$2
    list=$3
    while IFS= read -r path; do
        [ -n "$path" ] || continue
        case $path in
            /*)
                failed "$label" "absolute path in package: $path"
                continue
                ;;
        esac
        case "/$path/" in
            */../*)
                failed "$label" "path escapes the package: $path"
                continue
                ;;
        esac
        case $path in
            etc/*|home/*|root/*|var/*|tmp/*|opt/*|srv/*|boot/*|run/*)
                failed "$label" "unexpected system path: $path"
                continue
                ;;
        esac
        case "/$path/" in
            */.config/*|*/.ssh/*|*/.gnupg/*|*/.git/*|*/.aws/*|*/.kube/*|*/.password-store/*|*/.local/*)
                failed "$label" "unexpected private path: $path"
                continue
                ;;
        esac
        case $path in
            *.toml)
                case $path in
                    usr/share/doc/*) ;;
                    *)
                        failed "$label" "unexpected TOML file outside docs: $path"
                        continue
                        ;;
                esac
                ;;
        esac
        case "$kind:$path" in
            # Directories shared by every artifact.
            *:usr | *:usr/bin | *:usr/share | *:usr/share/applications) ;;
            *:usr/share/doc | *:usr/share/doc/vespera) ;;
            *:usr/share/icons | *:usr/share/icons/hicolor) ;;
            *:usr/share/icons/hicolor/scalable | *:usr/share/icons/hicolor/scalable/apps) ;;
            # Files shared by every artifact.
            *:usr/bin/vespera) ;;
            *:usr/share/applications/dev.vespera.Vespera.desktop) ;;
            *:usr/share/icons/hicolor/scalable/apps/dev.vespera.Vespera.svg) ;;
            # Debian documentation and the bundled MIT notices.
            deb:usr/share/doc/vespera/copyright | deb:usr/share/doc/vespera/CREDITS.md) ;;
            deb:usr/share/doc/vespera/README.md | deb:usr/share/doc/vespera/CHANGELOG.md) ;;
            deb:usr/share/doc/vespera/LICENSES) ;;
            deb:usr/share/doc/vespera/LICENSES/Noctalia-MIT.txt) ;;
            deb:usr/share/doc/vespera/LICENSES/Umbriel-MIT.txt) ;;
            deb:usr/share/doc/vespera/freedesktop-desktop-entry-MPL-2.0.txt) ;;
            # RPM licence directory, plus the documentation it also ships.
            rpm:usr/share/licenses | rpm:usr/share/licenses/vespera) ;;
            rpm:usr/share/licenses/vespera/LICENSE | rpm:usr/share/licenses/vespera/CREDITS.md) ;;
            rpm:usr/share/licenses/vespera/LICENSES) ;;
            rpm:usr/share/licenses/vespera/LICENSES/Noctalia-MIT.txt) ;;
            rpm:usr/share/licenses/vespera/LICENSES/Umbriel-MIT.txt) ;;
            rpm:usr/share/licenses/vespera/freedesktop-desktop-entry-MPL-2.0.txt) ;;
            rpm:usr/share/doc/vespera/README.md | rpm:usr/share/doc/vespera/CHANGELOG.md) ;;
            # AppImage AppDir entry points, licences, and documentation.
            appimage:AppRun | appimage:.DirIcon) ;;
            appimage:dev.vespera.Vespera.desktop | appimage:dev.vespera.Vespera.svg) ;;
            appimage:usr/share/licenses | appimage:usr/share/licenses/vespera) ;;
            appimage:usr/share/licenses/vespera/LICENSE) ;;
            appimage:usr/share/doc/vespera/CREDITS.md) ;;
            appimage:usr/share/doc/vespera/LICENSES) ;;
            appimage:usr/share/doc/vespera/LICENSES/Noctalia-MIT.txt) ;;
            appimage:usr/share/doc/vespera/LICENSES/Umbriel-MIT.txt) ;;
            appimage:usr/share/doc/vespera/freedesktop-desktop-entry-MPL-2.0.txt) ;;
            *)
                failed "$label" "unexpected $kind payload path: $path (not part of the Vespera package layout)"
                ;;
        esac
    done < "$list"
}

verify_deb() {
    artifact=$1
    label=$2
    if ! command -v dpkg-deb >/dev/null 2>&1; then
        failed "$label" "dpkg-deb is required for .deb checks; install it with: apt-get install dpkg"
        return
    fi
    control=$work/deb-control
    if ! dpkg-deb -f "$artifact" Package Version Depends > "$control" 2> "$work/deb-control.err"; then
        failed "$label" "dpkg-deb -f failed; not a readable Debian package"
        sed -e 's/^/  /' "$work/deb-control.err" >&2
        return
    fi
    expect_line "$label" "$control" "Package: vespera"
    expect_line "$label" "$control" "Version: $version"
    if ! grep -Fq 'libc6 (>= 2.35)' "$control"; then
        failed "$label" "control Depends lacks 'libc6 (>= 2.35)': $(tr '\n' ' ' < "$control")"
    fi
    extract=$(mktemp -d "$work/deb.XXXXXX")
    listing=$work/deb-listing
    if ! dpkg-deb -c "$artifact" > "$listing.raw" 2>&1; then
        failed "$label" "dpkg-deb -c failed; not a readable Debian package"
        sed -e 's/^/  /' "$listing.raw" >&2
        return
    fi
    awk '
        {
            line = $0
            sub(/^[^ ]+ +[^ ]+ +[^ ]+ +[^ ]+ +[^ ]+ +/, "", line)
            sub(/^\.\//, "", line)
            sub(/ -> .*$/, "", line)
            if (line != "") print line
        }
    ' "$listing.raw" > "$listing"
    expect_path "$listing" usr/bin/vespera "$label"
    expect_path "$listing" usr/share/applications/dev.vespera.Vespera.desktop "$label"
    expect_path "$listing" usr/share/icons/hicolor/scalable/apps/dev.vespera.Vespera.svg "$label"
    expect_path "$listing" usr/share/doc/vespera/copyright "$label"
    expect_path "$listing" usr/share/doc/vespera/CREDITS.md "$label"
    expect_path "$listing" usr/share/doc/vespera/LICENSES/Noctalia-MIT.txt "$label"
    expect_path "$listing" usr/share/doc/vespera/LICENSES/Umbriel-MIT.txt "$label"
    expect_path "$listing" usr/share/doc/vespera/freedesktop-desktop-entry-MPL-2.0.txt "$label"
    if ! dpkg-deb -x "$artifact" "$extract" 2> "$work/deb-extract.err"; then
        failed "$label" "dpkg-deb -x failed"
        sed -e 's/^/  /' "$work/deb-extract.err" >&2
        return
    fi
    if ! list_tree "$extract" "$work/deb-tree"; then
        failed "$label" "could not list the extracted .deb tree"
        return
    fi
    check_tree deb "$label" "$work/deb-tree"
    expect_version "$label" "$extract/usr/bin/vespera" usr/bin/vespera
}

verify_rpm() {
    artifact=$1
    label=$2
    if ! command -v rpm >/dev/null 2>&1; then
        failed "$label" "rpm is required for .rpm checks; install it with: apt-get install rpm"
        return
    fi
    if ! command -v rpm2archive >/dev/null 2>&1; then
        failed "$label" "rpm2archive is required for .rpm checks; install it with: apt-get install rpm2cpio"
        return
    fi
    if ! identity=$(rpm -qp --qf '%{NAME} %{VERSION}\n' "$artifact" 2> "$work/rpm-identity.err"); then
        failed "$label" "rpm -qp failed; not a readable RPM package"
        sed -e 's/^/  /' "$work/rpm-identity.err" >&2
        return
    fi
    if [ "$identity" != "vespera $version" ]; then
        failed "$label" "rpm identity is '$identity', expected 'vespera $version'"
    fi
    if ! requires=$(rpm -qp --requires "$artifact" 2> "$work/rpm-requires.err"); then
        failed "$label" "rpm -qp --requires failed"
        sed -e 's/^/  /' "$work/rpm-requires.err" >&2
        return
    fi
    for requirement in 'glibc >= 2.35' fontconfig libgcc; do
        if ! printf '%s\n' "$requires" | grep -Fxq "$requirement"; then
            failed "$label" "rpm Requires lacks '$requirement'"
        fi
    done
    extract=$(mktemp -d "$work/rpm.XXXXXX")
    payload=$work/rpm-payload.tar.gz
    # The `-` is not optional: given a path, rpm2archive writes <path>.tgz beside
    # the artifact, exits 0, and leaves stdout empty. That would both pass
    # vacuously and drop a stray .tgz into the directory that `gh release
    # upload dist/*` later publishes. rpm2cpio computes the expected size from
    # RPMTAG_LONGARCHIVESIZE, which cargo-generate-rpm 0.21.1 omits, so it also
    # exits 1 with valid, complete payload bytes and no stderr. Report the exit
    # status and stdout size instead of failing silently.
    status=0
    rpm2archive - < "$artifact" > "$payload" 2> "$work/rpm.err" || status=$?
    if [ "$status" -ne 0 ]; then
        bytes=$(wc -c < "$payload" | tr -d ' ')
        failed "$label" "rpm2archive failed with status $status after writing $bytes payload bytes; not a readable RPM package"
        if [ -s "$work/rpm.err" ]; then
            sed -e 's/^/  /' "$work/rpm.err" >&2
        else
            printf '  (rpm2archive wrote %s bytes to stdout and no stderr)\n' "$bytes" >&2
        fi
        return
    fi
    if [ ! -s "$payload" ]; then
        failed "$label" "rpm2archive wrote no payload"
        return
    fi
    listing=$work/rpm-listing
    if ! tar -tf "$payload" > "$listing.raw" 2> "$work/rpm-list.err"; then
        failed "$label" "tar could not list the RPM payload"
        sed -e 's/^/  /' "$work/rpm-list.err" >&2
        return
    fi
    sed -e 's|^\./||' "$listing.raw" | sort > "$listing"
    expect_path "$listing" usr/bin/vespera "$label"
    expect_path "$listing" usr/share/applications/dev.vespera.Vespera.desktop "$label"
    expect_path "$listing" usr/share/icons/hicolor/scalable/apps/dev.vespera.Vespera.svg "$label"
    expect_path "$listing" usr/share/licenses/vespera/LICENSE "$label"
    expect_path "$listing" usr/share/licenses/vespera/CREDITS.md "$label"
    expect_path "$listing" usr/share/licenses/vespera/LICENSES/Noctalia-MIT.txt "$label"
    expect_path "$listing" usr/share/licenses/vespera/LICENSES/Umbriel-MIT.txt "$label"
    expect_path "$listing" usr/share/licenses/vespera/freedesktop-desktop-entry-MPL-2.0.txt "$label"
    if ! tar -xf "$payload" -C "$extract" 2> "$work/rpm-extract.err"; then
        failed "$label" "tar could not extract the RPM payload"
        sed -e 's/^/  /' "$work/rpm-extract.err" >&2
        return
    fi
    if ! list_tree "$extract" "$work/rpm-tree"; then
        failed "$label" "could not list the extracted .rpm tree"
        return
    fi
    check_tree rpm "$label" "$work/rpm-tree"
    expect_version "$label" "$extract/usr/bin/vespera" usr/bin/vespera
}

verify_appimage() {
    artifact=$1
    label=$2
    if [ ! -x "$artifact" ]; then
        failed "$label" "not executable; chmod +x the artifact"
        return
    fi
    extract=$(mktemp -d "$work/appimage.XXXXXX")
    if ! (CDPATH='' cd -- "$extract" && "$artifact" --appimage-extract > "$work/appimage.log" 2>&1); then
        failed "$label" "AppImage extraction failed; not a readable AppImage"
        sed -e 's/^/  /' "$work/appimage.log" >&2
        return
    fi
    if [ ! -d "$extract/squashfs-root" ]; then
        failed "$label" "AppImage extraction produced no squashfs-root"
        return
    fi
    if ! list_tree "$extract/squashfs-root" "$work/appimage-tree"; then
        failed "$label" "could not list the extracted AppImage tree"
        return
    fi
    expect_path "$work/appimage-tree" AppRun "$label"
    expect_path "$work/appimage-tree" dev.vespera.Vespera.desktop "$label"
    expect_path "$work/appimage-tree" dev.vespera.Vespera.svg "$label"
    expect_path "$work/appimage-tree" usr/bin/vespera "$label"
    expect_path "$work/appimage-tree" usr/share/licenses/vespera/LICENSE "$label"
    expect_path "$work/appimage-tree" usr/share/doc/vespera/CREDITS.md "$label"
    expect_path "$work/appimage-tree" usr/share/doc/vespera/LICENSES/Noctalia-MIT.txt "$label"
    expect_path "$work/appimage-tree" usr/share/doc/vespera/LICENSES/Umbriel-MIT.txt "$label"
    expect_path "$work/appimage-tree" usr/share/doc/vespera/freedesktop-desktop-entry-MPL-2.0.txt "$label"
    check_tree appimage "$label" "$work/appimage-tree"
    expect_version "$label" "$extract/squashfs-root/usr/bin/vespera" usr/bin/vespera
}

verify_one() {
    kind=$1
    artifact=$2
    label=${artifact##*/}
    case $kind in
        deb) expected=vespera_${version}_amd64.deb ;;
        rpm) expected=vespera-${version}-1.x86_64.rpm ;;
        appimage) expected=vespera-${version}-x86_64.AppImage ;;
        *)
            failed "$label" "unknown artifact kind: $kind"
            return
            ;;
    esac
    before=$fail_count
    if [ "$label" != "$expected" ]; then
        failed "$label" "artifact name must be $expected"
    fi
    case $kind in
        deb) verify_deb "$artifact" "$label" ;;
        rpm) verify_rpm "$artifact" "$label" ;;
        appimage) verify_appimage "$artifact" "$label" ;;
    esac
    if [ "$fail_count" -eq "$before" ]; then
        printf 'PASS %s\n' "$label"
        pass_count=$((pass_count + 1))
    fi
}

deb_list=$work/artifacts.deb
rpm_list=$work/artifacts.rpm
appimage_list=$work/artifacts.appimage
collect "$artifacts" '*.deb' "$deb_list"
collect "$artifacts" '*.rpm' "$rpm_list"
collect "$artifacts" '*.AppImage' "$appimage_list"

if [ ! -s "$deb_list" ]; then
    failed deb "no .deb artifact in $artifacts (expected vespera_${version}_amd64.deb)"
fi
if [ ! -s "$rpm_list" ]; then
    failed rpm "no .rpm artifact in $artifacts (expected vespera-${version}-1.x86_64.rpm)"
fi
if [ ! -s "$appimage_list" ]; then
    failed appimage "no .AppImage artifact in $artifacts (expected vespera-${version}-x86_64.AppImage)"
fi

while IFS= read -r artifact; do
    [ -n "$artifact" ] && verify_one deb "$artifact"
done < "$deb_list"
while IFS= read -r artifact; do
    [ -n "$artifact" ] && verify_one rpm "$artifact"
done < "$rpm_list"
while IFS= read -r artifact; do
    [ -n "$artifact" ] && verify_one appimage "$artifact"
done < "$appimage_list"

if [ "$fail_count" -ne 0 ]; then
    printf 'error: %s artifact(s) passed, %s check failure(s)\n' "$pass_count" "$fail_count" >&2
    exit 1
fi
if [ "$pass_count" -eq 0 ]; then
    printf 'error: no artifacts were verified in %s\n' "$artifacts" >&2
    exit 1
fi
printf 'verified %s artifact(s) in %s\n' "$pass_count" "$artifacts"
