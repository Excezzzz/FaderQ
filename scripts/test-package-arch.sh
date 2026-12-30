#!/usr/bin/env bash
# No package installs on the host. Run with a private pacman database.
set -euo pipefail
pkg=$(realpath "${1:?pass the Arch package}")
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
mkdir -p "$root"/{var/lib/pacman,var/log,usr}
printf '[options]\nArchitecture = auto\nSigLevel = Never\n' > "$root/pacman.conf"
pm=(pacman --config "$root/pacman.conf" --root "$root" --dbpath "$root/var/lib/pacman" --logfile "$root/var/log/pacman.log" --noconfirm --noscriptlet)
fakeroot "${pm[@]}" -Udd "$pkg"
cmp "$root/usr/bin/faderq" target/release/faderq
cmp "$root/usr/share/licenses/faderq/LICENSE" LICENSE
desktop-file-validate "$root/usr/share/applications/FaderQ.desktop"
fakeroot "${pm[@]}" -Rdd faderq
test ! -d "$root/usr" || test -z "$(find "$root/usr" -type f -print -quit)"
