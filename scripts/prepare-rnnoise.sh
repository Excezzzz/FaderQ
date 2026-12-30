#!/usr/bin/env bash
# Build the pinned PIC archive locally. The model is part of librnnoise.a.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target
prefix="$PWD/target/rnnoise-0.2-static"
work=$(mktemp -d "$PWD/target/rnnoise-build.XXXXXXXX")
trap 'rm -rf "$work"' EXIT

fetch() {
    local file="target/$1" url=$2 sha=$3
    if [[ ! -f $file ]]; then
        curl --fail --location --show-error --silent --proto '=https' \
            --connect-timeout 8 --max-time 60 --retry 2 --retry-max-time 100 \
            --output "$work/$1" "$url"
        echo "$sha  $work/$1" | sha512sum --check
        mv "$work/$1" "$file"
    else
        echo "$sha  $file" | sha512sum --check
    fi
}

# Upstream v0.2 and model_version 0b50c45, SHA512 from Arch rnnoise 1:0.2-1.
fetch rn.tar.gz https://gitlab.xiph.org/xiph/rnnoise/-/archive/v0.2/rnnoise-v0.2.tar.gz \
    930aa892299edbc1d512803df6b845ea6164eb498cacdab9970e5ae799bc6cf3c8c94d2b9576955fb9a2d8aa13a6d255e58fb99d0367a0d0ef842a1cb938e674
fetch rn-model.tar.gz https://media.xiph.org/rnnoise/models/rnnoise_data-0b50c45.tar.gz \
    c15fef7c88d86264a29a3dab14d94bde769da68f255d131d135f6a40d94037b1ffe521f9e0a26339114750dbdd7cf774c3185ba40279c74200fb32732f57db8b

tar -xzf target/rn.tar.gz -C "$work" --strip-components=1
tar -xzf target/rn-model.tar.gz -C "$work" src
cd "$work"
autoreconf -isf
CFLAGS="-O3 -fPIC" ./configure --prefix="$prefix" --disable-shared --enable-static \
    --with-pic --enable-x86-rtcd --disable-examples --disable-doc
make -j"$(nproc)"
make install
install -Dm644 COPYING "$prefix/share/licenses/rnnoise/COPYING"
