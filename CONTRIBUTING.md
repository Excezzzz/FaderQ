# Building and testing FaderQ

Use a current stable Rust toolchain, a C compiler, pkg-config, ALSA, libpulse, PipeWire and SPA development headers. The desktop session needs PipeWire, WirePlumber and pipewire-pulse. Install playerctl for media bindings and desktop-file-utils for packaging.

On Arch Linux install RNNoise 0.2 or newer. On Ubuntu 24.04 build the pinned RNNoise model and library before starting Cargo. The [Linux workflow](.github/workflows/linux.yml) lists the dependencies and environment variables for both builds. On Ubuntu run the following commands in the same shell before building.

```sh
scripts/prepare-rnnoise.sh
export MSD_RNNOISE_PREFIX="$PWD/target/rnnoise-0.2-static"
```

```sh
cargo build --locked --release
target/release/faderq --demo
```

Use `--demo` for interface work. Use `--replay` to feed the recorded Zoom R8 events into the input handler. Both work without a controller. A normal launch can take over the default audio route.

## Before opening a pull request

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Run the relevant integration checks separately. The scripts start private sessions and use synthetic signals or simulated media players.

| Script | Coverage |
| --- | --- |
| `scripts/test-audio.sh` | Stream control and the PipeWire output |
| `scripts/test-signal.sh` | Routing, spectrum, DSP, meters and microphone preview |
| `scripts/test-transport.sh` | MPRIS players, fallbacks and missing services |
| `scripts/test-tray-niri.sh` | Tray, window lifecycle, login and shutdown on nested Wayland compositors |
| `scripts/test-install-user.sh` | Local installation, upgrade and removal in a temporary home |

Build a release binary first for the tray and installation checks. The tray test needs bubblewrap, KWin, niri, D-Bus, busctl, jq and sqlite3.

Describe the behavior you changed, how to reproduce it and which checks you ran. For a controller profile, include the device model, observed input messages and a replay fixture. Keep channel counts and assignments in the device profile. Separate hardware observations from synthetic tests.
