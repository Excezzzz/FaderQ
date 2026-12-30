#!/usr/bin/env bash
# Exercise the user installer with an isolated home, including paths with spaces.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/Test Home" XDG_DATA_HOME="$tmp/data" XDG_CONFIG_HOME="$tmp/config"
export XDG_RUNTIME_DIR="$tmp" DBUS_SESSION_BUS_ADDRESS="unix:path=$tmp/no-bus"
bin="$HOME/.local/bin/faderq"
entry="$XDG_DATA_HOME/applications/FaderQ.desktop"
icon="$XDG_DATA_HOME/icons/hicolor/scalable/apps/FaderQ.svg"
startup="$XDG_CONFIG_HOME/autostart/faderq.desktop"
profile="$XDG_CONFIG_HOME/FaderQ/sound.db"
mkdir -p "$(dirname "$startup")" "$(dirname "$profile")"
echo 'sample' >"$profile"
scripts/install-user.sh
test ! -e "$startup"
grep -Fxq 'Name=FaderQ' "$entry"
sed 's/^Name=FaderQ$/Name=FaderQ by Maltronic/' "$entry" > "$startup"
scripts/install-user.sh
cmp "$bin" target/release/faderq
cmp "$icon" packaging/FaderQ.svg
desktop-file-validate "$entry" "$startup"
grep -Fxq 'Name=FaderQ' "$startup"
if grep -Eq 'Quit|--quit' "$entry"; then
    echo "Quit belongs in the tray menu only" >&2
    exit 1
fi
grep -Fxq "Exec=\"$bin\" --background" "$startup"
scripts/install-user.sh remove
for path in "$entry" "$bin" "$icon" "$startup"; do test ! -e "$path"; done
grep -Fxq 'sample' "$profile"
scripts/install-user.sh
"$bin" --purge-user-data
test ! -e "$profile"
scripts/install-user.sh remove
echo "User install, upgrade, removal and explicit data purge passed"
