#!/usr/bin/env bash
# Shared build and staging for the tarball and package-native.sh.
set -euo pipefail

build_linux() {
    [[ $(uname -sm) == 'Linux x86_64' ]] || { echo "Linux x86_64 required" >&2; exit 1; }
    out="$PWD/target/dist"
    mkdir -p "$out"
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    payload="$tmp/payload"
    mkdir "$payload"
    install -m644 LICENSE "$payload/LICENSE"
    install -m644 docs/QUICKSTART.md "$payload/README.md"
    if [[ -v MSD_RNNOISE_PREFIX ]]; then
        : "${MSD_RNNOISE_PREFIX:?Expected an absolute path to the RNNoise prefix}"
        [[ $MSD_RNNOISE_PREFIX == /* ]]
        for part in include/rnnoise.h lib/librnnoise.a share/licenses/rnnoise/COPYING; do
            test -s "$MSD_RNNOISE_PREFIX/$part" || { echo "Missing $MSD_RNNOISE_PREFIX/$part" >&2; exit 1; }
        done
        install -m644 "$MSD_RNNOISE_PREFIX/share/licenses/rnnoise/COPYING" "$payload/COPYING.rnnoise"
    fi

    # Use this build's Cargo events, including fresh artifacts. Old OUT_DIRs may
    # contain another version of the DSP or a different RNNoise linkage.
    cargo build --locked --release --bin faderq --message-format=json-render-diagnostics > "$tmp/build.jsonl"
    collect_notices linux
    dsp=$(<"$tmp/dsp")
    install -m755 "$(<"$tmp/binary")" "$payload/faderq"
    LC_ALL=C readelf -d "$dsp" > "$tmp/dynamic"
    if grep -Fq 'librnnoise.so' "$tmp/dynamic"; then
        [[ ! -v MSD_RNNOISE_PREFIX ]] || { echo "DSP still needs shared RNNoise" >&2; exit 1; }
    else
        [[ -v MSD_RNNOISE_PREFIX ]] || { echo "Expected DSP linked to system RNNoise" >&2; exit 1; }
    fi
}

# Both targets use the exact dependency set reported by their own Cargo build.
collect_notices() {
    python3 - "$tmp" "$1" <<'PY'
import json
from pathlib import Path
import sys
import tomllib

work = Path(sys.argv[1])
manifests = set()
out_dirs = {}
with (work / "build.jsonl").open() as events:
    for event in map(json.loads, events):
        if event["reason"] == "build-script-executed":
            out_dirs[event["package_id"]] = Path(event["out_dir"])
        elif event["reason"] == "compiler-artifact":
            manifest = Path(event["manifest_path"])
            if manifest != Path.cwd() / "Cargo.toml":
                manifests.add(manifest)
            elif event["target"]["kind"] == ["bin"] and event["target"]["name"] == "faderq":
                binary = event

(work / "binary").write_text(binary["executable"])
if sys.argv[2] == "linux":
    (work / "dsp").write_text(str(out_dirs[binary["package_id"]] / "msd_dsp.so"))
(work / "version").write_text(tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"])

# Include build dependencies as well. Group identical license files once.
texts = {}
packages = []
for manifest in sorted(manifests):
    pkg = tomllib.loads(manifest.read_text())["package"]
    label = f"{pkg['name']} {pkg['version']}"
    if pkg["name"] == "epaint_default_fonts":
        fonts = manifest.parent / "fonts"
    packages.append(f"{label}  {pkg.get('license') or pkg['license-file']}")
    for path in sorted(manifest.parent.iterdir()):
        if path.is_file() and path.name.lower().startswith(("license", "licence", "copying", "notice", "unlicense")):
            texts.setdefault(path.read_text(), []).append(f"{label} / {path.name}")

with (work / "payload/THIRD-PARTY-NOTICES.txt").open("w") as notices:
    def section(title, text):
        if not text.strip():
            raise SystemExit(f"Empty license for {title}")
        print(title, text, "", sep="\n\n", file=notices)

    for name, file in [
        ("Hack Regular", "Hack-Regular.txt"),
        ("Noto Emoji Regular — Copyright 2013 Google Inc. All Rights Reserved.", "OFL.txt"),
        ("Ubuntu Light — Copyright 2011 Canonical Ltd.", "UFL.txt"),
        ("Emoji Icon Font", "emoji-icon-font-mit-license.txt"),
    ]:
        section(name, (fonts / file).read_text())
    section("Cargo dependencies (including build tools)", "\n".join(sorted(packages)))
    for text, labels in texts.items():
        section("\n".join(labels), text)
PY
    version=$(<"$tmp/version")
}

checksum() {
    (cd "$out" && sha256sum "$1" > "$1.sha256" && sha256sum --check "$1.sha256")
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    cd "$(dirname "$0")/.."
    build_linux
    name="FaderQ-$version-linux-x86_64"
    mv "$payload" "$tmp/$name"
    tar --owner=0 --group=0 -C "$tmp" -czf "$out/$name.tar.gz" "$name"
    checksum "$name.tar.gz"
fi
