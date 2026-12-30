#!/usr/bin/env bash
# Usage: scripts/test-tray-niri.sh [path/to/faderq]
# Requires bubblewrap, KWin, niri, dbus-run-session, busctl, jq and sqlite3.
set -euo pipefail
bin=${1:-"$(dirname "$0")/../target/release/faderq"}
test -x "$bin"

# Never inherit the desktop, D-Bus, ALSA devices, config or audio sockets.
# The entire test (including both compositors) dies with the PID namespace.
exec timeout -k 3 60 bwrap --die-with-parent --unshare-all --clearenv \
    --ro-bind /usr /usr --ro-bind /etc /etc --symlink usr/bin /bin \
    --symlink usr/lib /lib --symlink usr/lib64 /lib64 --dev /dev --proc /proc \
    --tmpfs /tmp --perms 0700 --dir /tmp/run --ro-bind "$bin" /msd \
    --setenv PATH /usr/bin --setenv LANG C.UTF-8 --setenv HOME /tmp \
    --setenv XDG_RUNTIME_DIR /tmp/run --setenv XDG_CONFIG_HOME /tmp/config \
    --setenv PULSE_SERVER unix:/tmp/no-pulse --setenv PIPEWIRE_REMOTE msd-no-audio \
    --setenv LIBGL_ALWAYS_SOFTWARE 1 dbus-run-session -- bash -seu <<'TEST'
set -o pipefail
trap 'echo "Failed at line $LINENO: $BASH_COMMAND" >&2; tail -n 20 /tmp/*.log >&2' ERR
kwin_wayland --virtual --width 1366 --height 900 --socket virtual \
    --no-lockscreen --no-global-shortcuts --no-kactivities >/tmp/kwin.log 2>&1 &
for _ in {1..100}; do
    [[ -S /tmp/run/virtual ]] && break
    sleep .05
done
test -S /tmp/run/virtual
printf 'animations { off; }\nxwayland-satellite { off; }\n' >/tmp/niri.kdl
# A virtual parent may not supply frame callbacks for vsync.
vblank_mode=0 WAYLAND_DISPLAY=virtual niri -c /tmp/niri.kdl >/tmp/niri.log 2>&1 &
export NIRI_SOCKET=/tmp/run/niri.wayland-1.$!.sock WAYLAND_DISPLAY=wayland-1
for _ in {1..100}; do
    [[ -S "$NIRI_SOCKET" ]] && break
    sleep .05
done
test -S "$NIRI_SOCKET"
dir=$XDG_CONFIG_HOME/FaderQ
socket=$dir/control.sock
start(){
    /msd "$@" >>/tmp/msd.log 2>&1 & pid=$!
    tray=org.kde.StatusNotifierItem-$pid-1
    for _ in {1..100}; do
        kill -0 "$pid"
        if menu=$(busctl --user --json=short -- call "$tray" /MenuBar \
            com.canonical.dbusmenu GetLayout iias 0 -1 1 label 2>/dev/null); then
            if [[ -S "$socket" ]]; then
                test "$(busctl --user get-property "$tray" /StatusNotifierItem org.kde.StatusNotifierItem Title)" = 's "FaderQ"'
                return 0
            fi
        fi
        sleep .05
    done
    echo "Missing tray or control socket for $pid" >&2
    return 1
}
click(){
    local item
    item=$(jq -er --arg label "$1" '.data[1][2][].data | select(.[1].label.data==$label) | .[0]' <<<"$menu")
    busctl --user call "$tray" /MenuBar com.canonical.dbusmenu Event isvu "$item" clicked i 0 0
}
activate(){
    busctl --user call "$tray" /StatusNotifierItem org.kde.StatusNotifierItem Activate ii 0 0
}
wait_window(){
    for _ in {1..100}; do
        kill -0 "$pid"
        windows=$(timeout 3 niri msg -j windows)
        if [[ $1 == closed && $windows == '[]' ]]; then return 0; fi
        if [[ $1 == open ]] && id=$(jq -er --argjson pid "$pid" \
            'select(length==1) | .[0] | select(.pid==$pid and .is_focused) | .id' <<<"$windows"); then
            return 0
        fi
        sleep .05
    done
    echo "Expected window $1 for $pid, got $windows" >&2
    return 1
}
close_window(){
    niri msg action close-window --id "$id"
    wait_window closed
}
wait_mode(){
    for _ in {1..100}; do
        if [[ $(sqlite3 -cmd ".timeout 1000" -readonly "$dir/sound.db" "SELECT json_extract(state,'$.mode') FROM profiles") == "$1" ]]; then
            return 0
        fi
        sleep .05
    done
    echo "Expected saved mode $1" >&2
    return 1
}
finish(){
    wait "$pid"
    if grep -Fq 'panicked at' /tmp/msd.log; then
        grep -A2 'panicked at' /tmp/msd.log >&2
        exit 1
    fi
    test ! -e "$socket"
}

# Keep the first window partially visible behind a temporary floating demo.
# Only this isolated process emits a Wayland trace, used to count commits.
WAYLAND_DEBUG=client start --no-midi
wait_window open
/msd --demo >/tmp/demo.log 2>&1 & demo=$!
for _ in {1..100}; do
    if demo_id=$(niri msg -j windows | jq -er --argjson demo "$demo" \
        '.[] | select(.pid==$demo and .is_focused) | .id'); then break; fi
    sleep .05
done
test -n "$demo_id"
niri msg action toggle-window-floating --id "$demo_id"
sleep .3
niri msg -j windows | jq -e --argjson pid "$pid" \
    '.[] | select(.pid==$pid and (.is_focused | not) and .layout.tile_pos_in_workspace_view)' >/dev/null
frames(){ grep -Ec 'wl_surface[#@][0-9]+\.commit' /tmp/msd.log; }
before=$(frames)
sleep .6
test "$(frames)" -gt "$((before+1))"
niri msg action close-window --id "$demo_id"
wait "$demo"
wait_window open

# Crash recovery and migration of an existing foreground login entry.
kill -KILL "$pid"
wait "$pid" 2>/dev/null || test "$?" -eq 137
: >/tmp/msd.log
test -S "$socket"
sqlite3 "$dir/sound.db" "UPDATE profiles SET state=json_set(state,
    '$.prefs.midi',json('false'),'$.prefs.auto_eq',json('false'))"
desktop=$XDG_CONFIG_HOME/autostart/faderq.desktop
mkdir -p "$(dirname "$desktop")"
printf '[Desktop Entry]\nType=Application\nName=FaderQ by Maltronic\nExec="/msd"\nTerminal=false\n' >"$desktop"

start --background
grep -Fxq 'Exec="/msd" --background' "$desktop"
grep -Fxq 'Name=FaderQ' "$desktop"
timeout 5 /msd --background
sleep .2
wait_window closed
click Effects
wait_window open
wait_mode Effects
first=$id
activate
timeout 5 /msd --mixer
wait_mode Mix
wait_window open
test "$first" = "$id"

# Exercise activation from another workspace, with no GUI frames available.
niri msg action focus-workspace-down
sleep .2
niri msg -j windows | jq -e 'length==1 and (.[0].is_focused | not)' >/dev/null
activate
wait_window open
for view in --mic --effects; do
    close_window
    timeout 5 /msd "$view"
    wait_window open
    if [[ $view == --mic ]]; then wait_mode Mic; else wait_mode Effects; fi
done
close_window
activate
wait_window open
close_window
click Settings
wait_window open
close_window
click Quit
finish

start --background
wait_window closed
/msd --quit
finish
/msd --quit

# Opting out of background mode must also work when the window is hidden.
sqlite3 "$dir/sound.db" "UPDATE profiles SET state=json_set(state,'$.prefs.background',json('false'))"
start --no-midi
wait_window open
niri msg action focus-workspace-down
sleep .2
niri msg action close-window --id "$id"
finish

/msd --purge-user-data
test ! -e "$dir"
test ! -e "$desktop"
echo "Isolated tray, background, autostart and cleanup passed"
TEST
