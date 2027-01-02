# FaderQ
by Maltronic

FaderQ is a native desktop mixer for Linux and Windows. Control app volume, balance and mute with the mouse, global shortcuts or a MIDI controller. Linux also supports playback EQ, microphone processing, effects and routing to multiple outputs.

[Download the latest release](https://github.com/Excezzzz/FaderQ/releases/latest) for x86-64.

[![Mix eight apps with a separate master fader](docs/images/mixer.png)](docs/images/mixer.png)

## Install

- **Linux** requires PipeWire, WirePlumber and pipewire-pulse. Use the Arch package on EndeavourOS or Arch Linux, the DEB on Ubuntu 24.04 or the RPM on Fedora or openSUSE Tumbleweed. Open the package with your system installer. The Linux tarball includes a standalone executable.
- **Windows** uses Core Audio for app sessions and default audio devices. Run the per-user setup executable or extract the portable ZIP. Windows Setup and the RPM are unsigned.

On Linux, FaderQ EQ initially becomes the temporary system output. Apps that follow the default output play through it. The EQ starts flat. Microphone processing is opt-in. Use `faderq --no-midi` to skip controller detection or `faderq --demo` to explore the interface without opening audio or MIDI devices.

## Screenshots

| Soundpad · Linux 1.0.20 | Keyboard shortcuts · Linux 1.0.20 |
| --- | --- |
| [![Soundpad](docs/images/soundpad.png)](docs/images/soundpad.png) | [![Keyboard shortcuts](docs/images/keyboard.png)](docs/images/keyboard.png) |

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

Start with eight channels and add up to 64. Use the lock beside a channel to reserve it when the app closes. Master stays separate. On Linux, open Bindings (F9) to configure individual controls with MIDI Learn. With the window focused, move an absolute fader through the current value to take over. In the background, volume follows the physical fader immediately.

Zoom R8 was tested on EndeavourOS with PipeWire. Experimental profiles include Zoom R16/R24, Korg nanoKONTROL2, AKAI MIDImix, Behringer X-Touch, X-Touch Mini and BCF2000, Novation Launch Control XL Mk1/Mk2, PreSonus FaderPort v2 and Mackie Control Universal.

**Automatic strips on Linux.** FaderQ ranks playing apps by approximate playback time observed in this profile since boot. Paused streams that have never played stay out of automatic slots. Automatic assignments stay in place until you unassign them or quit FaderQ, even when playback stops or the mixer fills up. Add a strip to accommodate another app. The app’s saved mute preference follows it when it returns. Use the sort icon in Mixer to reorder the mixer without moving locks or Master. An unassigned app stays out of automatic slots for this run unless you choose it manually. Playback is based on stream state, so an app continuously sending silence counts as playing.

**Custom Zoom R8 firmware on Linux.** For custom R8 builds with MIDI feedback, create an empty file named `r8-custom` in `$XDG_CONFIG_HOME/FaderQ` (normally `~/.config/FaderQ`) and reconnect MIDI. In mute mode, pads 1–8 toggle mute on the current mixer page. MASTER toggles the main output. MIDI Learn overrides these defaults. The status LEDs show red for muted and green for unmuted strips. With custom firmware 1.18, empty strips go dark when unassigned. Firmware 1.20 adds strip names and mute lights for eight banks of pads. The first pad hit after a bank change tells FaderQ which bank to display. Remove the file and reconnect MIDI to disable this mode.

**Other controllers on Linux.** Experimental mute feedback uses the factory mappings and requires a matching MIDI output. For nanoKONTROL2, set LED Mode to External. X-Touch Mini uses Global Channel 1. Motorized faders are not driven.

## Linux controls

| Screen | What you can do |
| --- | --- |
| **F1 · Equalizer** | Drag a band to change frequency and gain, scroll to adjust Q and watch the processed spectrum. Check RMS and stereo correlation below the graph. |
| **F2 · Mixer** | Adjust volume, balance and mute per app. Pin an app to a channel or let FaderQ assign new apps to empty channels. |
| **F3 · Microphone** | Choose an input, calibrate for speech and use **Listen** with headphones to monitor live. Other apps fade back in when you stop. Select **FaderQ Mic** in the receiving app. |
| **F4 · Effects** | Set filters, expansion, compression, reverb, stereo width, mono bass and peak limiting independently for playback and microphone. Voice cleanup uses RNNoise. |
| **F5 · Settings** | Manage local profiles, change device defaults, customize meters, colors and login behavior. |
| **F7 · Inputs / Outputs** | Choose playback devices, output profiles and microphone inputs per application on Linux. |

Drag an unlocked channel number or EQ frequency label to move or swap assignments. Moving apps pins them. Click empty graph space to add a band, right-click a point to remove it and scroll over it to adjust Q.

In Inputs / Outputs, read down an application column. Select multiple outputs for simultaneous playback. Adjust device volume in the Volume column. Each output can use Live EQ, Direct or a saved profile. With processing enabled, FaderQ also applies that choice when an app selects a device directly. Explicit matrix assignments take priority. If the main USB output disconnects, EQ waits for the same device to return. Select one microphone per recording app. System releases the assignment. Apps can play through their previous device before detection or after disconnection. Routing does not guarantee audio privacy.

## Keyboard shortcuts

Open **Bindings** (F9) without a controller, or choose **Keyboard** with a controller attached. Search by action, click its row and press Ctrl or Alt with a key. Esc cancels. Conflicts show the current owner. Linux shortcuts belong to the profile. They remain registered while FaderQ is running in the tray. Choose **Current page** to follow bank changes or a numbered slot to trigger the same pad from any view.

FaderQ registers shortcuts directly with Wayland when the compositor supports the hotkey protocol, otherwise through the GlobalShortcuts desktop portal. A portal may ask for permission or let you choose a different key. On X11, FaderQ registers keys on the X server. No compositor configuration is edited. If registration fails, check notifications. Local shortcuts still work in the focused window. Desktop automation can also call `faderq --action pad.current.1` or `faderq --action sounds.stop` while the app runs.

Windows uses native system hotkeys for mixer and player commands. Open **Keyboard** (F9) to configure them.

## Microphone on Linux

**Microphone** (F3) has a 100–400% gain control before the limiter. Use **Auto level** to even out quieter speech and **De-click** to reduce short transients. For calibration, start with silence, type and click during the second step, then speak normally. Keep gain low when monitoring.

**EQ pages on Linux.** The playback and microphone EQs each have their own fader bank. With a Zoom R8, band 9 opens page 2. Use the arrows beside the MIDI range to switch pages. Master stays fixed. In the background, the controller returns to the selected mixer page.

## Soundpad on Linux

Open **Soundpad** with F8. Click an empty pad or use its three-dot menu to assign a clip or microphone effect. Click a pad or press 1–9 on this page to trigger it. Each hit restarts the clip immediately. Shift-click selects a pad silently. MIDI Learn accepts a note or button CC from the selected controller. Use Page Up and Page Down to switch between eight pages of nine slots. Playback continues across pages.

Click a library row to assign it to the selected pad. Use the play icon to preview privately, Shift-click it to restart, or click the waveform to seek. Use the scissors to trim a clip, append another sound and save a separate copy. Configure hardware and keyboard shortcuts in **Bindings** (F9). Use **Monitor** to follow the Master output or send audio directly to a specific headphone device. Previews and editor playback go only to this output. If a pinned device disconnects, monitoring waits for it to return. Normal playback also feeds **FaderQ Mic** when enabled and unmuted. Select that input in your recording app. Clip, monitor and mic levels are independent. Voice effects toggle over the current microphone settings. Effects in the same processing stage replace each other. Stop all clears active effects and playback.

Drop files on a pad or use **Library → Import**. FaderQ copies files to `$XDG_CONFIG_HOME/FaderQ/Sounds` (normally `~/.config/FaderQ/Sounds`). The first three pages contain nine synthesized drum hits and eighteen original reaction sounds. Built-in sounds can be unassigned or edited as copies, but cannot be deleted. Upgrades keep custom assignments. The FX tab includes long reverb, megaphone, underwater filtering and compressed gain. Imports support mono or stereo clips up to 32 MiB and two minutes. Pad assignments and levels are shared across profiles. Deleting an imported or edited sound removes its library copy and clears all pads using it after confirmation.

While Soundpad is focused, available controller buttons trigger slots on the visible page. Hover a marked slot to see its MIDI messages. Other views and the tray use your regular mappings. The custom R8 profile uses eight pads plus Repeat. Other profiles use track status or mute buttons when available.


## Updates and removal

FaderQ checks GitHub at startup and every five minutes while running. Open notifications or restore the window to refresh after 90 seconds. You can also check manually in Settings. Installation requires confirmation. Closing the window normally leaves FaderQ running in the tray. Choose **Quit** before removing the app so it can restore audio routes. On Linux, use **Settings → Profiles → Clear local data** first if you also want to remove profiles, MIDI mappings and the login entry. Remove the package with the system package manager. On Windows, use **Settings → Apps → Installed apps → FaderQ → Uninstall**. For a portable copy, delete the extracted folder after quitting.

## Build

Use stable Rust with Edition 2024 support. On Linux install a C compiler, pkg-config, ALSA, libpulse, PipeWire and SPA development headers. Arch builds use system RNNoise 0.2 or newer. On Ubuntu run `scripts/prepare-rnnoise.sh` and export `MSD_RNNOISE_PREFIX="$PWD/target/rnnoise-0.2-static"`. The [release workflow](https://github.com/Excezzzz/FaderQ/blob/main/.github/workflows/linux.yml) lists packaging dependencies.

```sh
cargo build --release --locked
```

On Windows use the Rust MSVC toolchain with Visual Studio C++ Build Tools. The executable is in `target/release`.

## License

GNU Affero General Public License, version 3 only (AGPL-3.0-only). See [LICENSE](LICENSE).
