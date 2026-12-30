#!/usr/bin/env bash
# Requires dbus-run-session, busctl, timeout, playerctl and Python with PyGObject (Gio).
set -euo pipefail
cd "$(dirname "$0")/.."
command -v playerctl >/dev/null
command -v busctl >/dev/null

# Exclude compilation time from the deadline. Run just the transport test.
bin=$(cargo test --locked --no-run --bin faderq --message-format=json-render-diagnostics |
    python3 -c 'import json, sys
for event in map(json.loads, sys.stdin):
    if event.get("executable") and event["profile"]["test"]:
        print(event["executable"])')
test -x "$bin"
tmp=$(mktemp -d /tmp/msd-transport.XXXXXXXX)
trap 'rm -rf "$tmp"' EXIT

# No desktop session, system bus, display, or user configuration in the test.
timeout -k 1s 20s env -i PATH="$PATH" HOME="$tmp" XDG_RUNTIME_DIR="$tmp" \
    DBUS_SYSTEM_BUS_ADDRESS="unix:path=$tmp/no-system-bus" \
    dbus-run-session -- python3 - "$bin" <<'PY'
import os
import shutil
import subprocess
import sys
import threading
from gi.repository import Gio, GLib

calls = []
player = Gio.DBusNodeInfo.new_for_xml("""
<node>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="PlayPause"/>
    <method name="Stop"/>
    <method name="Previous"/>
    <method name="Next"/>
    <property name="PlaybackStatus" type="s" access="read"/>
    <property name="CanControl" type="b" access="read"/>
    <property name="CanPlay" type="b" access="read"/>
    <property name="CanPause" type="b" access="read"/>
    <property name="CanGoPrevious" type="b" access="read"/>
    <property name="CanGoNext" type="b" access="read"/>
  </interface>
</node>
""")

address = os.environ["DBUS_SESSION_BUS_ADDRESS"]
runtime = os.environ["XDG_RUNTIME_DIR"]
connections = []
pending = []

def claim(bus, name, release=False):
    key = "org.mpris.MediaPlayer2." + name
    result = bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus",
                           "org.freedesktop.DBus", "ReleaseName" if release else "RequestName",
                           GLib.Variant("(s)", (key,)) if release else GLib.Variant("(su)", (key, 4)),
                           None, Gio.DBusCallFlags.NONE, 1000)
    if result.unpack() != (1,):
        raise RuntimeError(f"Could not change ownership of {key}")

def register(name, status, disabled=()):
    # Each player needs its own connection to export the same object path.
    flags = Gio.DBusConnectionFlags
    bus = Gio.DBusConnection.new_for_address_sync(
        address, flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION)
    connections.append(bus)
    probes = 0

    def on_call(bus, sender, path, interface, method, args, invocation):
        nonlocal name
        calls.append((name, method))
        if name == "slow":
            pending.append(invocation)  # Never reply. A timeout must not replay the press.
            return
        if name.startswith("browser.") and method == "Stop":
            claim(bus, name, release=True)
            name = "browser.instance_2_77"
            claim(bus, name)
        invocation.return_value(None)

    def get_property(bus, sender, path, interface, prop):
        nonlocal name, probes
        if name == "race.instance1" and prop == "CanGoNext":
            probes += 1
            if probes == 2:  # After refresh, between the press's probe and method call.
                claim(bus, name, release=True)
                name = "race.instance2"
                claim(bus, name)
        if prop == "PlaybackStatus":
            return GLib.Variant("s", status)
        return GLib.Variant("b", prop not in disabled)

    bus.register_object("/org/mpris/MediaPlayer2", player.interfaces[0], on_call, get_property)
    claim(bus, name)

def run(case, expected, path=None):
    calls.clear()
    env = dict(os.environ, MSD_TRANSPORT_TEST_BUS=address, MSD_TEST_CASE=case)
    if path:
        env["PATH"] = path
    if case == "disconnected":
        env["DBUS_SESSION_BUS_ADDRESS"] = env["MSD_TRANSPORT_TEST_BUS"] = f"unix:path={runtime}/absent"
    subprocess.run([sys.argv[1], "--ignored", "--exact", "transport::tests::isolated_mpris"],
                   env=env, cwd=runtime, check=True, timeout=9)
    if calls != expected:
        sys.exit(f"{case}: expected {expected}, received {calls}")
    print(f"{case}: {calls}", flush=True)

loop = GLib.MainLoop()
threading.Thread(target=loop.run, daemon=True).start()
run("empty", [])
run("disconnected", [])
os.symlink(shutil.which("timeout"), os.path.join(runtime, "timeout"))
run("missing", [], runtime)
register("idle", "Stopped")
register("music", "Paused")
register("browser.instance_1_62", "Playing", {"CanGoNext", "CanGoPrevious"})
# Simulate a desktop with playerctl but no busctl.
os.symlink(shutil.which("playerctl"), os.path.join(runtime, "playerctl"))
run("fallback", [("browser.instance_1_62", "PlayPause"), ("music", "Next")], runtime)
register("slow", "Stopped")
register("locked", "Playing", {"CanControl"})
register("race.instance1", "Stopped")
run("multiple", [
    ("race.instance2", "PlayPause"),
    ("browser.instance_1_62", "PlayPause"), ("music", "Next"),
    ("music", "Previous"), ("browser.instance_1_62", "Stop"),
    ("browser.instance_2_77", "PlayPause"), ("slow", "PlayPause"), ("music", "PlayPause"),
])
loop.quit()
PY
