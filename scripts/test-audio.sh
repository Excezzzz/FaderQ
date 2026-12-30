#!/usr/bin/env bash
# Private sockets, silent PulseAudio stream and a null sink. No session manager.
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
export PIPEWIRE_RUNTIME_DIR="$tmp/target/pw-test"
export PULSE_RUNTIME_PATH="$PIPEWIRE_RUNTIME_DIR/pulse"
export PULSE_SERVER="unix:$PULSE_RUNTIME_PATH/native"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$tmp/no-bus"
unset PIPEWIRE_REMOTE
mkdir -p "$PULSE_RUNTIME_PATH"
pipewire >"$tmp/server.log" 2>&1 & server=$!
cleanup(){
    kill ${play:-} ${pulse:-} "$server" 2>/dev/null || true
    wait || true
    rm -rf "$tmp"
}
trap cleanup EXIT
sleep .35
cargo test isolated_output -- --ignored
pipewire-pulse >"$tmp/pulse.log" 2>&1 & pulse=$!
sleep .4
pactl load-module module-null-sink sink_name=MSD_Test
pacat --playback --client-name=msd-probe --device=MSD_Test </dev/zero >/dev/null 2>&1 & play=$!
sleep .3
cargo test isolated_mixer -- --ignored
