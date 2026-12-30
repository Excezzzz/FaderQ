#!/usr/bin/env bash
# Cross-build a standalone Windows GUI executable on Linux.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/package-linux.sh

out="$PWD/target/dist"
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
payload="$tmp/payload"
mkdir "$payload"

target=x86_64-pc-windows-gnu
cargo build --locked --release --bin faderq --target "$target" \
    --message-format=json-render-diagnostics > "$tmp/build.jsonl"
collect_notices windows
install -m755 "$(<"$tmp/binary")" "$payload/FaderQ.exe"
install -m644 LICENSE "$payload/LICENSE"
install -m644 docs/WINDOWS.md "$payload/README.md"

export LC_ALL=C
x86_64-w64-mingw32-objdump -p "$payload/FaderQ.exe" > "$tmp/headers"
grep -Fq 'file format pei-x86-64' "$tmp/headers"
grep -Fq '(Windows GUI)' "$tmp/headers"
if grep -Ei 'DLL Name: (libgcc|libstdc\+\+|libwinpthread|libssp)' "$tmp/headers"; then
    echo "Unexpected MinGW runtime dependency" >&2
    exit 1
fi

name="FaderQ-$version-windows-x86_64"
python3 - "$payload" "$name" <<'PY'
from pathlib import Path
from sys import argv
from zipfile import ZipFile, ZIP_DEFLATED

root, name = Path(argv[1]), argv[2]
archive = root.parent / f"{name}.zip"
files = ["FaderQ.exe", "README.md", "LICENSE", "THIRD-PARTY-NOTICES.txt"]
with ZipFile(archive, "w", compression=ZIP_DEFLATED) as z:
    for file in files:
        z.write(root / file, f"{name}/{file}")
with ZipFile(archive) as z:
    for file in files:
        data = z.read(f"{name}/{file}")
        if not data or data != (root / file).read_bytes():
            raise SystemExit(f"Invalid ZIP entry: {file}")
PY
mv "$tmp/$name.zip" "$out/"
checksum "$name.zip"

# Both distributions use the same executable, instructions and notices.
setup="$name-setup.exe"
makensis -WX -DVERSION="$version" -DPAYLOAD="$payload" -DOUTPUT="$tmp/$setup" packaging/windows.nsi
test -s "$tmp/$setup"
mv "$tmp/$setup" "$out/"
checksum "$setup"
