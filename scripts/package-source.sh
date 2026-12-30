#!/usr/bin/env bash
# Package the same revision as the binaries, with no build products or local profiles.
set -euo pipefail
cd "$(dirname "$0")/.."
git diff --quiet HEAD -- || { echo "Commit tracked changes before packaging source" >&2; exit 1; }
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["package"]["version"])')
name="FaderQ-$version-source"
mkdir -p target/dist
git archive --format=tar --prefix="$name/" HEAD | gzip -n > "target/dist/$name.tar.gz"
cd target/dist
tar -xOzf "$name.tar.gz" "$name/LICENSE" | cmp - ../../LICENSE
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
sha256sum --check "$name.tar.gz.sha256"
