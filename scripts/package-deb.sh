#!/usr/bin/env bash
# Builds NexusFX-rs for Debian and packages it as a .deb, the counterpart of
# scripts/package.ps1.
#
# Makes dist/nexusfx-rs_<version>_<arch>.deb. The version comes from the
# workspace Cargo.toml. The release binary is smoke-tested against a throwaway
# home folder, and the libraries it needs are written into the package's
# Depends, so `apt install ./dist/nexusfx-rs_*.deb` brings them along.
#
#   scripts/package-deb.sh                build, smoke test, package
#   scripts/package-deb.sh --skip-build   package the existing target/release/nexus-app
#   scripts/package-deb.sh --no-smoke     skip the smoke test (it needs a display)
#   scripts/package-deb.sh -j 4           parallel compile jobs for cargo
#
# DEB_MAINTAINER="Name <mail>" sets the maintainer shown by apt.
set -euo pipefail
umask 022

package=nexusfx-rs
# The app_id of the window (main.rs): the desktop entry has to have its name.
app=nexus-fx-rs
maintainer=${DEB_MAINTAINER:-"NexusFX-rs <nexusfx-rs@localhost>"}

step() { printf '==> %s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }

build=1 smoke=1 jobs=()
while [ $# -gt 0 ]; do
    case $1 in
        --skip-build) build=0 ;;
        --no-smoke) smoke=0 ;;
        -j) [ $# -ge 2 ] || fail '-j needs a number'; jobs=(-j "$2"); shift ;;
        -h | --help) sed -n '2,/^set /{/^#/s/^# \{0,1\}//p}' "$0"; exit 0 ;;
        *) fail "unknown option $1 (see --help)" ;;
    esac
    shift
done

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
for tool in dpkg-deb dpkg-shlibdeps strip; do
    command -v "$tool" >/dev/null || fail "$tool not found. Install it with: sudo apt install dpkg-dev binutils"
done

version=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)
[ -n "$version" ] || fail 'no version line in Cargo.toml'
arch=$(dpkg --print-architecture)
binary=${CARGO_TARGET_DIR:-target}/release/nexus-app
step "Packaging NexusFX-rs $version for $arch"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# --- Build -----------------------------------------------------------------
if [ $build = 1 ]; then
    step 'Building the release binary (cargo)'
    cargo build --release --locked -p nexus-app "${jobs[@]}"
fi
[ -x "$binary" ] || fail "no build found at $binary. Run without --skip-build."

# --- Smoke test ------------------------------------------------------------
if [ $smoke = 1 ]; then
    step 'Smoke test (throwaway home folder)'
    display=()
    if [ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
        command -v xvfb-run >/dev/null ||
            fail 'the smoke test needs a display: run this on the desktop, install xvfb, or pass --no-smoke'
        display=(xvfb-run -a)
    fi
    mkdir -p "$work/home/Documents"
    # The X server's key is looked for in the home folder unless it is named.
    XAUTHORITY=${XAUTHORITY:-$HOME/.Xauthority} HOME=$work/home SHELL=/bin/sh \
        NEXUS_DOCUMENTS_DIR=$work/home/Documents \
        timeout 60 "${display[@]}" "$binary" --smoke || fail 'the smoke test failed'
fi

# --- Stage -----------------------------------------------------------------
step 'Staging'
stage=$work/stage
install -Dm755 "$binary" "$stage/usr/bin/$app"
strip --strip-unneeded "$stage/usr/bin/$app"
install -Dm644 crates/nexus-app/assets/app-icon.png "$stage/usr/share/icons/hicolor/512x512/apps/$app.png"
install -Dm644 "installer/$app.desktop" "$stage/usr/share/applications/$app.desktop"

# --- Control ---------------------------------------------------------------
# The linked libraries, with the versions they need at least. dpkg-shlibdeps
# only runs beside a debian/control.
mkdir -p "$work/shlibs/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' $package $package >"$work/shlibs/debian/control"
linked=$(cd "$work/shlibs" && dpkg-shlibdeps -O "$stage/usr/bin/$app" | sed -n 's/^shlibs:Depends=//p')
[ -n "$linked" ] || fail 'dpkg-shlibdeps named no libraries'
# Opened at run time, so not seen above: the graphics driver and Wayland. The
# fonts are the ones the terminal and the mono text ask for, and DejaVu Sans
# (core): gpui does not start without one of the interface fonts it knows.
opened='libvulkan1, mesa-vulkan-drivers | vulkan-icd, libwayland-client0'
opened+=', fonts-dejavu-core, fonts-dejavu-mono, fonts-liberation'

mkdir -p "$stage/DEBIAN"
cat >"$stage/DEBIAN/control" <<CONTROL
Package: $package
Version: $version
Architecture: $arch
Maintainer: $maintainer
Installed-Size: $(du -k -s --apparent-size "$stage/usr" | cut -f1)
Depends: $linked, $opened
Recommends: xdg-desktop-portal, xdg-desktop-portal-gtk
Section: net
Priority: optional
Homepage: https://github.com/h3ndr4kw/nexus_fx-rs
Description: SSH and local terminal workspace
 NexusFX-rs is a desktop app with tabs and split panes for SSH and local
 terminals, a session manager, notebooks and an SFTP file explorer.
 .
 Its data is in ~/.nexus_fx-rs and ~/Documents/NexusFX. Removing the package
 leaves both alone.
CONTROL
(cd "$stage" && find usr -type f -print0 | sort -z | xargs -0 md5sum) >"$stage/DEBIAN/md5sums"

# --- Package ---------------------------------------------------------------
mkdir -p dist
deb=dist/${package}_${version}_$arch.deb
step "Creating $deb"
dpkg-deb --root-owner-group -Zxz --build "$stage" "$work/out.deb" >/dev/null
install -m644 "$work/out.deb" "$deb"

step 'Done'
printf '    %s  (%s)\n' "$deb" "$(du -h "$deb" | cut -f1)"
printf '    Install: sudo apt install ./%s\n' "$deb"
