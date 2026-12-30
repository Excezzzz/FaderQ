#!/usr/bin/env bash
# Package the release tarball, including its statically linked RNNoise model.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-"$PWD/target/dist"}
version=$(sed -n 's/^version = "\([0-9.]*\)"$/\1/p' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
name="FaderQ-$version-linux-x86_64"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
(cd "$out" && sha256sum --check "$name.tar.gz.sha256")
tar -C "$tmp" -xzf "$out/$name.tar.gz"
rpmbuild -bb --define "_topdir $tmp/build" --define "app_version $version" \
    --define "payload $tmp/$name" --define "assets $PWD/packaging" packaging/faderq.spec
file="faderq-$version-1.x86_64.rpm"
install -m644 "$tmp/build/RPMS/x86_64/$file" "$out/$file"
cd "$out"
rpm -qpR "$file" > "$tmp/deps"
grep -Fq 'libpipewire-0.3.so.0' "$tmp/deps"
rpm -qpl "$file" | grep -Fx /usr/share/licenses/faderq/COPYING.rnnoise
sha256sum "$file" > "$file.sha256"
sha256sum --check "$file.sha256"
