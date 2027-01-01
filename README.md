# FaderQ
by Maltronic

FaderQ is a native desktop mixer for Linux and Windows. Control app volume, balance and mute with the mouse or a MIDI controller. Linux also supports playback EQ, microphone processing, effects and routing to multiple outputs.

[Download the latest release](https://github.com/Excezzzz/FaderQ/releases/latest) for x86-64.

[![Mix eight apps with a separate master fader](docs/images/mixer.png)](docs/images/mixer.png)

## Install

- **Linux** requires PipeWire, WirePlumber and pipewire-pulse. Use the Arch package on EndeavourOS or Arch Linux, the DEB on Ubuntu 24.04 or the RPM on Fedora or openSUSE Tumbleweed. Open the package with your system installer. The Linux tarball includes a standalone executable.
- **Windows** uses Core Audio for app sessions and default audio devices. Run the per-user setup executable or extract the portable ZIP. Windows Setup and the RPM are unsigned.

On Linux, FaderQ EQ initially becomes the temporary system output. Apps that follow the default output play through it. The EQ starts flat. Microphone processing is opt-in. Use `faderq --no-midi` to skip controller detection or `faderq --demo` to explore the interface without opening audio or MIDI devices.

## Screenshots

FaderQ 1.0.12 on Linux with a Zoom R8 and sample audio streams. Select any image to open it at full size.

| Equalizer | Compressor |
| --- | --- |
| [![Shape playback with the Vocals preset and a live spectrum](docs/images/equalizer.png)](docs/images/equalizer.png) | [![Adjust compressor threshold, ratio and timing](docs/images/effects.png)](docs/images/effects.png) |

| Inputs / Outputs | Microphone |
| --- | --- |
| [![Route apps to speakers, headphones or both](docs/images/io.png)](docs/images/io.png) | [![Set up microphone EQ and monitor the processed signal](docs/images/microphone.png)](docs/images/microphone.png) |

| MIDI Learn | Settings in Russian |
| --- | --- |
| [![Review Zoom R8 fader assignments in MIDI Learn](docs/images/midi.png)](docs/images/midi.png) | [![Choose a language, theme and meter style](docs/images/settings-ru.png)](docs/images/settings-ru.png) |

## Mixer

Start with eight channels and add up to 64. Use the lock beside a channel to reserve it when the app closes. Master stays separate. Use Settings to choose a MIDI input and teach individual controls with MIDI Learn. With the window focused, move an absolute fader through the current value to take over. In the background, volume follows the physical fader immediately.

Zoom R8 was tested on EndeavourOS with PipeWire. Experimental profiles include Zoom R16/R24, Korg nanoKONTROL2, AKAI MIDImix, Behringer X-Touch, X-Touch Mini and BCF2000, Novation Launch Control XL Mk1/Mk2, PreSonus FaderPort v2 and Mackie Control Universal.

**Automatic strips on Linux.** FaderQ ranks playing apps by approximate playback time observed in this profile since boot. Paused streams that have never played stay out of automatic slots. Automatic assignments stay in place until you unassign them or quit FaderQ, even when playback stops or the mixer fills up. Add a strip to accommodate another app. The app’s saved mute preference follows it when it returns. Use **By activity** to reorder the mixer without moving locks or Master. An unassigned app stays out of automatic slots for this run unless you choose it manually. Playback is based on stream state, so an app continuously sending silence counts as playing.

**Custom Zoom R8 firmware on Linux.** For custom R8 builds with MIDI feedback, create an empty file named `r8-custom` in `$XDG_CONFIG_HOME/FaderQ` (normally `~/.config/FaderQ`) and reconnect MIDI. Pads 1–8 toggle mute on the first eight strips. MASTER toggles the main output. MIDI Learn overrides these defaults. The status LEDs show red for muted and green for unmuted strips. With custom firmware 1.18, empty strips go dark when unassigned. Firmware 1.20 adds strip names and mute lights for eight banks of pads. The first pad hit after a bank change tells FaderQ which bank to display. Remove the file and reconnect MIDI to disable this mode.

**Other controllers on Linux.** Experimental mute feedback uses the factory mappings and requires a matching MIDI output. For nanoKONTROL2, set LED Mode to External. X-Touch Mini uses Global Channel 1. Motorized faders are not driven.

## Linux controls

| Screen | What you can do |
| --- | --- |
| **F1 · Equalizer** | Drag a band to change frequency and gain, scroll to adjust Q and watch the processed spectrum. Check RMS and stereo correlation below the graph. |
| **F2 · Mixer** | Adjust volume, balance and mute per app. Pin an app to a channel or let FaderQ assign new apps to empty channels. |
| **F3 · Microphone** | Choose an input, calibrate for speech and use **Listen** with headphones to monitor live. Other apps fade back in when you stop. Select **FaderQ Mic** in the receiving app. |
| **F4 · Effects** | Set filters, expansion, compression, reverb, stereo width, mono bass and peak limiting independently for playback and microphone. Voice cleanup uses RNNoise. |
| **F5 · Settings** | Manage local profiles, change device defaults, bind transport controls and customize meters, colors and login behavior. |
| **F7 · Inputs / Outputs** | Choose playback devices, output profiles and microphone inputs per application on Linux. |

Drag an unlocked channel number or EQ frequency label to move or swap assignments. Moving apps pins them. Click empty graph space to add a band, right-click a point to remove it and scroll over it to adjust Q.

In Inputs / Outputs, read down an application column. Select multiple outputs for simultaneous playback. Adjust device volume in the Volume column. Each output can use Live EQ, Direct or a saved profile. With processing enabled, FaderQ also applies that choice when an app selects a device directly. Explicit matrix assignments take priority. If the main USB output disconnects, EQ waits for the same device to return. Select one microphone per recording app. System releases the assignment. Apps can play through their previous device before detection or after disconnection. Routing does not guarantee audio privacy.

## Updates and removal

Check for updates in Settings. Closing the window normally leaves FaderQ running in the tray. Choose **Quit** before removing the app so it can restore audio routes. On Linux, use **Settings → Profiles → Clear local data** first if you also want to remove profiles, MIDI mappings and the login entry. Remove the package with the system package manager. On Windows, use **Settings → Apps → Installed apps → FaderQ → Uninstall**. For a portable copy, delete the extracted folder after quitting.

## Build

Use stable Rust with Edition 2024 support. On Linux install a C compiler, pkg-config, ALSA, libpulse, PipeWire and SPA development headers. Arch builds use system RNNoise 0.2 or newer. On Ubuntu run `scripts/prepare-rnnoise.sh` and export `MSD_RNNOISE_PREFIX="$PWD/target/rnnoise-0.2-static"`. The [release workflow](https://github.com/Excezzzz/FaderQ/blob/main/.github/workflows/linux.yml) lists packaging dependencies.

```sh
cargo build --release --locked
```

On Windows use the Rust MSVC toolchain with Visual Studio C++ Build Tools. The executable is in `target/release`.

## License

GNU Affero General Public License, version 3 only (AGPL-3.0-only). See [LICENSE](LICENSE).
