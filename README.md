# FaderQ

FaderQ was built for the **Zoom R8 on EndeavourOS Linux** with PipeWire. Control individual apps, shape playback with a parametric equalizer and send a processed microphone to calls or recordings. Use the mouse and keyboard or connect a Zoom R8.

![FaderQ running without MIDI, showing the Vocals EQ curve, live spectrum and stereo meters](docs/images/equalizer.png)

[Quick start](docs/QUICKSTART.md) · [Effects guide](docs/QUICKSTART.md#voice-and-output-effects) · [Changelog](CHANGELOG.md) · [Build and test](CONTRIBUTING.md)

**[Windows x64](docs/WINDOWS.md)** · Native Core Audio mixer with per-app controls, MIDI and a system tray. EQ, effects and virtual devices currently require Linux.

[Download FaderQ 1.0.10](https://github.com/Excezzzz/FaderQ/releases) · [Tested platforms and controller modes](docs/NOTES.md)

## Screenshots

These are unedited screenshots of the Linux app built from this branch. The equalizer above and the compressor below show a live pink noise test on an isolated PipeWire server. The mixer and Russian settings use the built-in demo. The latest packaged release may differ.

| Mixer | Compressor | Settings in Russian |
| --- | --- | --- |
| [![Mixer in demo mode](docs/images/mixer.png)](docs/images/mixer.png) | [![Compressor controls with live meters](docs/images/effects.png)](docs/images/effects.png) | [![Russian interface in demo mode](docs/images/settings-ru.png)](docs/images/settings-ru.png) |

## Try it on Linux

**Linux x86_64**. FaderQ requires PipeWire, WirePlumber and pipewire-pulse. The available package formats are Arch Linux, Ubuntu 24.04, Fedora/openSUSE RPM and a portable Linux archive. See [installation and removal](docs/QUICKSTART.md#install-or-remove) for package commands.

To try the interface without opening MIDI ports or changing audio routes, run `faderq --demo`. For live processing without a controller, run `faderq --no-midi`.

**On first launch**, FaderQ EQ becomes the temporary system output. Apps following the system default play through it. The EQ starts flat. Microphone processing is opt-in. Closing the window keeps the mixer running. To quit and release the routes, right-click the tray icon and choose **Quit**, or press **Ctrl+Q** in the window.

## Work with sound on Linux

| Screen | What you can do |
| --- | --- |
| **F1 · Equalizer** | Drag a band to change frequency and gain, scroll to adjust Q and watch the processed spectrum. Check RMS and stereo correlation below the graph. |
| **F2 · Mixer** | Adjust volume, balance and mute per app. Pin an app to a channel or let FaderQ reuse idle channels as new apps start. |
| **F3 · Microphone** | Choose an input, calibrate for speech and play back a four-second test. Select **FaderQ Mic** in the receiving app. |
| **F4 · Effects** | Set filters, expansion, compression, reverb, stereo width, mono bass and peak limiting independently for playback and microphone. Voice cleanup uses RNNoise. |
| **F5 · Settings** | Manage local profiles, change device defaults, bind transport controls and customize meters, colors and login behavior. |
| **F7 · Inputs / Outputs** | Choose playback devices, output profiles and microphone inputs per application on Linux. |


**Drag assignments** by the channel number or EQ frequency label. Drop on a free position to move or on another assignment to swap. Moving apps pins them to their new channels. Unlock a pinned channel before moving it again. The accent stripe marks faders mapped to the connected MIDI device. Master stays on the right.

**Start with eight app strips** and add up to 64. Master remains independent of the strip count. On Linux, click empty graph space to add an EQ point or right-click any point to delete it. Its fader stays free until you add or assign another point. Master stays separate. Assign a physical fader in the band editor. Use **MIDI Learn** in Settings for custom controllers.

**Lock an app to a strip** with the padlock beside its channel number. A locked strip stays reserved when the app closes. Unlock it before changing the assignment. On Linux, locks belong to the current profile. Windows stores them in local settings. FaderQ prefers an exact app identity and only follows a versioned name or supported update path when there is a single match. On Linux, streams reporting the same application ID share a strip.

**MIDI faders** use pickup while the window has focus. When FaderQ loses focus or runs in the tray, moving a fader immediately sets the corresponding app or Master volume to its physical position. A high fader can cause a sudden increase. Pan controls keep their normal behavior. A manually pinned channel stays reserved even when the app closes.

## Current limits

- Zoom R8 is the hardware-tested profile. Zoom R16/R24, Korg nanoKONTROL2, AKAI MIDImix, Behringer X-Touch, X-Touch Mini, BCF2000, Novation Launch Control XL, PreSonus FaderPort v2 and Mackie Control Universal have experimental mappings tested with synthetic MIDI only. See the [device notes](docs/DEVICES.md) and [hardware measurements](docs/HARDWARE.md) in Russian.
- Apps with a fixed output can bypass the system EQ. Switching hardware or quitting can briefly interrupt playback.
- The limiter controls sample peaks. It does not measure intersample peaks.
- Profiles are stored locally in SQLite. Package removal keeps them. See [how to remove saved data](docs/QUICKSTART.md#install-or-remove).

For a reproducible problem, include the app version, audio route and steps in a [bug report](.github/ISSUE_TEMPLATE/bug_report.yml). Leave private audio, profile databases and shell bindings out of public reports.

## License

FaderQ is licensed under the [GNU Affero General Public License, version 3 only](LICENSE) (`AGPL-3.0-only`). Third-party components retain their own licenses.
