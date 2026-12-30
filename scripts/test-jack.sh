#!/usr/bin/env bash
# A policy-only session manager never enumerates ALSA, Bluetooth or cameras.
cd "$(dirname "$0")/.."
if [[ ${1:-} != --private ]]; then exec dbus-run-session -- bash scripts/test-jack.sh --private; fi
set -eu
tmp=$(mktemp -d)
export XDG_RUNTIME_DIR="$tmp" DBUS_SYSTEM_BUS_ADDRESS="unix:path=$tmp/no-bus"
export PIPEWIRE_RUNTIME_DIR="$tmp/target/pw-test"
export PULSE_RUNTIME_PATH="$PIPEWIRE_RUNTIME_DIR/pulse"
export PULSE_SERVER="unix:$PULSE_RUNTIME_PATH/native"
export XDG_STATE_HOME="$tmp/state" XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache"
export PIPEWIRE_REMOTE=pipewire-0
export GIO_USE_VFS=local
mkdir -p "$PULSE_RUNTIME_PATH"
pipewire >"$tmp/server.log" 2>&1 & server=$!
cleanup(){
    kill ${play:-} ${wp:-} ${pulse:-} $server 2>/dev/null || true
    wait || true
    rm -rf "$tmp"
}
trap cleanup EXIT
sleep .35
wireplumber -p policy >"$tmp/wp.log" 2>&1 & wp=$!
pipewire-pulse >"$tmp/pulse.log" 2>&1 & pulse=$!
sleep .5
pactl load-module module-null-sink sink_name=MSD_Test
sleep .4
test "$(pactl get-default-sink)" = MSD_Test
cc -Wall -Werror tests/jack.c -ljack -o "$tmp/probe"
"$tmp/probe" & play=$!
sleep .5
test "$(pw-link -l | grep -c '  |-> MSD_Test:playback_')" = 2
python3 - <<'PY'
import json, struct, subprocess as sp, time

def sample():
    p = sp.Popen(['parec', '--device=MSD_Test.monitor', '--format=float32le',
                  '--channels=2', '--rate=48000', '--latency-msec=30'], stdout=sp.PIPE)
    try:
        data = p.stdout.read(96000)
        return max(abs(v[0]) for v in struct.iter_unpack('ff', data[-24000:]))
    finally:
        p.terminate()
        p.wait()

bridge = sp.Popen(['target/release/faderq','--jack-worker'],stdin=sp.PIPE)
try:
    time.sleep(1)
    stream, = [s for s in json.loads(sp.check_output(['pactl','-f','json','list','sink-inputs']))
               if s['properties'].get('node.name','').startswith('fq-jack-out-')]
    key = str(stream['index'])
    assert .049 < sample() < .051
    sp.check_call(['pactl','set-sink-input-volume',key,'50%'])
    assert .005 < sample() < .008
    sp.check_call(['pactl','set-sink-input-mute',key,'1'])
    assert sample() < 1e-6
finally:
    bridge.stdin.close()
    assert bridge.wait(timeout=3)==0
assert .049 < sample() < .051
PY
test "$(pw-link -l | grep -c '  |-> MSD_Test:playback_')" = 2
echo 'JACK gain, mute and restoration passed'
