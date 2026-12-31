#!/usr/bin/env bash
# A policy-only session manager never enumerates ALSA, Bluetooth or cameras.
set -eu
cd "$(dirname "$0")/.."
if [[ ${1:-} != --private ]]; then
    exec env -i PATH="$PATH" HOME="$HOME" CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" \
        RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" \
        dbus-run-session -- bash scripts/test-signal.sh --private
fi
tmp=$(mktemp -d)
export PIPEWIRE_RUNTIME_DIR="$tmp/target/pw-test" XDG_RUNTIME_DIR="$tmp"
export PULSE_RUNTIME_PATH="$PIPEWIRE_RUNTIME_DIR/pulse"
export PULSE_SERVER="unix:$PULSE_RUNTIME_PATH/native"
export XDG_STATE_HOME="$tmp/state" XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache"
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$tmp/no-bus"
unset PIPEWIRE_REMOTE
export GIO_USE_VFS=local
mkdir -p "$PULSE_RUNTIME_PATH"
pipewire >"$tmp/server.log" 2>&1 & server=$!
cleanup(){
    kill ${wp:-} ${pulse:-} "$server" 2>/dev/null || true
    wait || true
    rm -rf "$tmp"
}
trap cleanup EXIT
sleep .35
test -S "$PIPEWIRE_RUNTIME_DIR/pipewire-0"
cargo test --offline --locked isolated_output -- --ignored
wireplumber -p policy >"$tmp/wp.log" 2>&1 & wp=$!
pipewire-pulse >"$tmp/pulse.log" 2>&1 & pulse=$!
sleep .5
pactl load-module module-null-sink sink_name=MSD_Test
sleep .4
pactl load-module module-remap-source source_name=MSD_Input master=MSD_Test.monitor
sleep .3
pactl set-default-sink MSD_Test
pactl set-default-source MSD_Input
cargo test --locked --offline isolated_default_routes -- --ignored --nocapture
cargo test --offline --locked offline_dsp -- --nocapture
pw-metadata -n settings 0 clock.force-quantum 512
for rate in 96000 44100 48000; do
    pw-metadata -n settings 0 clock.force-rate "$rate"
    sleep .25
    MSD_RATE=$rate cargo test --offline --locked isolated_spectrum -- --ignored --nocapture
done
cargo test --locked --offline isolated_signal -- --ignored --nocapture
cargo test --locked --offline isolated_meters -- --ignored --nocapture
cargo test --locked --offline isolated_preview -- --ignored
cargo test --locked --offline isolated_dual_mono -- --ignored --nocapture
pactl load-module module-null-sink sink_name=MSD_Alt
sleep .4
pactl set-default-sink MSD_Test
sleep .2
cargo test --locked --offline isolated_matrix -- --ignored --nocapture
cargo test --locked --offline isolated_capture_routes -- --ignored --nocapture
