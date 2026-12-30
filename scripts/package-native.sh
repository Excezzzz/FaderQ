#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/package-linux.sh

format=${1:-arch}
case "$format" in
arch)
    if [[ -v MSD_RNNOISE_PREFIX ]]; then
        echo "Unset MSD_RNNOISE_PREFIX for Arch (system RNNoise required)" >&2
        exit 2
    fi
    ;;
deb)
    : "${MSD_RNNOISE_PREFIX:?Run scripts/prepare-rnnoise.sh and export MSD_RNNOISE_PREFIX as described in docs/RELEASE.md}"
    ;;
*) echo "Usage: $0 arch|deb" >&2; exit 2;;
esac

build_linux
root="$tmp/root"
doc="$root/usr/share/doc/faderq"
install -Dm755 "$payload/faderq" "$root/usr/bin/faderq"
install -Dm644 packaging/FaderQ.desktop "$root/usr/share/applications/FaderQ.desktop"
install -Dm644 packaging/FaderQ.svg "$root/usr/share/icons/hicolor/scalable/apps/FaderQ.svg"
install -Dm644 "$payload/README.md" "$doc/README.md"
desktop-file-validate "$root/usr/share/applications/FaderQ.desktop"

case "$format" in
arch)
    ver=${version//-/.}
    grep -Fxq "pkgver=$ver" packaging/PKGBUILD || { echo "Expected pkgver=$ver in packaging/PKGBUILD" >&2; exit 1; }
    install -Dm644 "$payload/LICENSE" "$root/usr/share/licenses/faderq/LICENSE"
    install -Dm644 "$payload/THIRD-PARTY-NOTICES.txt" "$root/usr/share/licenses/faderq/THIRD-PARTY-NOTICES.txt"
    cp packaging/PKGBUILD "$tmp/PKGBUILD"
    # Loaded by winit at runtime, invisible to ELF dependency scanners.
    echo 'depends+=(libxcursor libxi libxkbcommon-x11)' >> "$tmp/PKGBUILD"
    (cd "$tmp" && PKGDEST="$out" PKGEXT=.pkg.tar.zst makepkg --force)
    file="faderq-$ver-$(sed -n 's/^pkgrel=//p' packaging/PKGBUILD)-x86_64.pkg.tar.zst"
    pacman -Qip "$out/$file"
    bsdtar -xOf "$out/$file" usr/share/licenses/faderq/THIRD-PARTY-NOTICES.txt | cmp - "$payload/THIRD-PARTY-NOTICES.txt"
    ;;
deb)
    # Ubuntu minimal images can exclude all other files under /usr/share/doc.
    {
        printf 'FaderQ — AGPL-3.0-only\nSource: https://github.com/Excezzzz/FaderQ\n\n'
        cat "$payload/LICENSE"
        printf '\n'
        printf 'Bundled component: RNNoise 0.2 (BSD-3-Clause)\n\n'
        cat "$payload/COPYING.rnnoise"
        printf '\n'
        cat "$payload/THIRD-PARTY-NOTICES.txt"
    } > "$doc/copyright"
    ver=${version/-/\~}
    # Keep '~' in the Debian version only. GitHub may rename such assets.
    file="faderq_${version}_amd64.deb"
    mkdir "$root/DEBIAN"
    glibc=$(readelf --version-info "$root/usr/bin/faderq" "$dsp" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
    cat > "$root/DEBIAN/control" <<CONTROL
Package: faderq
Version: $ver
Architecture: amd64
Maintainer: Maltronic
Section: sound
Priority: optional
Depends: curl, ca-certificates, libc6 (>= ${glibc#GLIBC_}), libgcc-s1, libasound2t64, libpipewire-0.3-0t64,
 libpipewire-0.3-modules, libspa-0.2-modules, libpulse0, pipewire-pulse, wireplumber,
 playerctl, coreutils, libxkbcommon0, libxkbcommon-x11-0, libgl1, libegl1,
 libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6
Recommends: fonts-noto-core
Description: FaderQ by Maltronic
 Application mixer and parametric EQ for PipeWire with optional MIDI control.
CONTROL
    dpkg-deb --root-owner-group --build "$root" "$out/$file"
    dpkg-deb --info "$out/$file"
    dpkg-deb --extract "$out/$file" "$tmp/verify"
    diff -r "$root/usr" "$tmp/verify/usr"
    ;;
esac
checksum "$file"
