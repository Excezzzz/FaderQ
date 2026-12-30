#!/usr/bin/env bash
# Install an already-built release (or remove that installation) for this account.
set -euo pipefail
cd "$(dirname "$0")/.."
bin="$HOME/.local/bin/faderq"
share="${XDG_DATA_HOME:-$HOME/.local/share}"
entry="$share/applications/FaderQ.desktop"
icon="$share/icons/hicolor/scalable/apps/FaderQ.svg"
startup="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/faderq.desktop"
marker='X-FaderQ-Local=true'
if [[ -f $entry ]] && ! grep -Fxq "$marker" "$entry"; then
    echo "Another desktop entry already exists at $entry" >&2
    exit 1
fi
case "${1:-install}" in
install)
    test -x target/release/faderq
    if [[ ! -f $entry && ( -e $bin || -L $bin || -e $icon ) ]]; then
        echo 'A different installation already exists.' >&2
        exit 1
    fi
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    python3 - "$bin" "$tmp/FaderQ.desktop" "$marker" <<'PY'
from pathlib import Path
import sys
exe = sys.argv[1]
if any(c in exe for c in '\n\r'):
    raise ValueError("Unsupported installation path")
exe = exe.replace('%', '%%').replace('\\', '\\\\\\\\')
for c in '"$`':
    exe = exe.replace(c, '\\\\' + c)
desktop = Path('packaging/FaderQ.desktop').read_text()
desktop = desktop.replace('Exec=faderq', f'Exec="{exe}"')
Path(sys.argv[2]).write_text(desktop.replace('Type=Application', 'Type=Application\n'+sys.argv[3]))
PY
    desktop-file-validate "$tmp/FaderQ.desktop"
    install -Dm644 packaging/FaderQ.svg "$icon"
    install -Dm644 "$tmp/FaderQ.desktop" "$entry"
    mkdir -p "$(dirname "$bin")"
    staged=$(mktemp "$bin.XXXXXX")
    install -m755 target/release/faderq "$staged"
    mv -Tf "$staged" "$bin"
    if [[ -f $startup ]] && grep -Exq 'Name=FaderQ( by Maltronic)?' "$startup"; then
        { head -n 1 "$entry"; echo 'Type=Application'; echo 'Name=FaderQ';
          awk '/^Exec=/ {print $0 " --background"; exit}' "$entry"; echo 'Terminal=false'; } > "$tmp/faderq.desktop"
        install -m600 "$tmp/faderq.desktop" "$startup"
    fi
    ;;
remove)
    test -f "$entry"
    if [[ -x $bin ]]; then "$bin" --quit; fi
    if [[ -f $startup ]] && grep -Exq 'Name=FaderQ( by Maltronic)?' "$startup"; then rm -- "$startup"; fi
    rm -f -- "$bin" "$entry" "$icon"
    ;;
*) echo 'Usage: scripts/install-user.sh [install|remove]' >&2; exit 2;;
esac
if command -v update-desktop-database >/dev/null; then update-desktop-database "$share/applications"; fi
