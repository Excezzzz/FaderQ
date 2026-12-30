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
unset PIPEWIRE_CORE PIPEWIRE_CONFIG_DIR PIPEWIRE_CONFIG_NAME PIPEWIRE_CONFIG_PREFIX PIPEWIRE_PROPS PIPEWIRE_NODE PIPEWIRE_TARGET_OBJECT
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
# Exercise retargeting within a 20 ms fade as well as across process blocks.
pw-metadata -n settings 0 clock.force-quantum 256
cc -Wall -Werror tests/jack.c -ljack -o "$tmp/probe"
"$tmp/probe" & play=$!
sleep .5
test "$(pw-link -l | grep -c '  |-> MSD_Test:playback_')" = 2
python3 - <<'PY'
import json, struct, subprocess as sp, tempfile, time

def stream_info():
    stream, = [s for s in json.loads(sp.check_output(['pactl','-f','json','list','sink-inputs']))
               if s['properties'].get('node.name','').startswith('fq-jack-out-')]
    return stream

def measure(key):
    # Opposite DC polarities expose channel swaps and every gain discontinuity.
    with tempfile.TemporaryFile() as f:
        p = sp.Popen(['parec', '--device=MSD_Test.monitor', '--format=float32le',
                      '--channels=2', '--rate=48000', '--latency-msec=30'], stdout=f)
        marks = []
        def check_level(left, right):
            time.sleep(.16)
            marks.append((f.tell() // 8, (.05 * left**3, -.05 * right**3)))

        def volume(*levels):
            sp.check_call(['pactl','set-sink-input-volume',key,*levels])

        try:
            time.sleep(.2)
            check_level(1, 1)
            volume('50%')
            check_level(.5, .5)
            volume('100%', '0%')
            check_level(1, 0)
            volume('0%', '100%')
            check_level(0, 1)
            sp.check_call(['pactl','set-sink-input-mute',key,'1'])
            check_level(0, 0)
            volume('75%', '50%')
            check_level(0, 0)
            stream = stream_info()
            assert stream['mute']
            assert [v['value'] for v in stream['volume'].values()] == [49152, 32768]
            sp.check_call(['pactl','set-sink-input-mute',key,'0'])
            check_level(.75, .5)
            volume('125%')
            check_level(1.25, 1.25)
            for level in [20, 40, 60, 80, 100, 60, 20, 0, 100]:
                volume(f'{level}%')
                time.sleep(.006)
            check_level(1, 1)
        finally:
            p.terminate()
            p.wait()
        f.seek(0)
        data = list(struct.iter_unpack('<ff', f.read()))
        for end, expected in marks:
            assert end >= 480
            for frame in data[end-480:end]:
                assert all(abs(a-b) < 1e-6 for a,b in zip(frame, expected)), (frame, expected)
        for channel in range(2):
            x = [v[channel] for v in data[marks[0][0]-480:]]
            peak = max(abs(a-b) for a,b in zip(x,x[1:]))
            # Even the largest possible move (125% to silence) spans 960 frames.
            assert peak <= .05 * 1.25**3 / 960 + 1e-7, (channel, peak)
            print(f'Channel {channel+1} maximum sample step {peak:.8f}')
        for (start, before), (end, after) in zip(marks, marks[1:-1]):
            for channel in range(2):
                x = [v[channel] for v in data[start-1:end]]
                moving = sum(abs(a-b) > 1e-7 for a,b in zip(x,x[1:]))
                assert moving == (960 if before[channel] != after[channel] else 0), moving

bridge = sp.Popen(['target/release/faderq','--jack-worker'],stdin=sp.PIPE)
try:
    time.sleep(1)
    key = str(stream_info()['index'])
    measure(key)
    sp.check_call(['pactl','load-module','module-null-sink','sink_name=MSD_Alt'])
    time.sleep(.3)
    for dest in ['MSD_Alt', 'MSD_Test']:
        sp.check_call(['pactl','move-sink-input',key,dest])
        # A successful Pulse request precedes the asynchronous policy relink.
        deadline = time.monotonic() + 2
        while True:
            links = sp.check_output(['pw-link','-l'], text=True)
            if links.count(f'|-> {dest}:playback_') == 2:
                break
            assert time.monotonic() < deadline, (dest, links)
            time.sleep(.04)
finally:
    bridge.stdin.close()
    assert bridge.wait(timeout=3)==0
with sp.Popen(['parec', '--device=MSD_Test.monitor', '--format=float32le',
               '--channels=2', '--rate=48000', '--latency-msec=30'], stdout=sp.PIPE) as p:
    data = p.stdout.read(96000)
    p.terminate()
    assert len(data) == 96000
    assert all(.049 < l < .051 and -.051 < r < -.049
               for l,r in struct.iter_unpack('<ff', data[-24000:]))

PY
test "$(pw-link -l | grep -c '  |-> MSD_Test:playback_')" = 2
echo 'JACK gain, pan, mute ramps and restoration passed'
