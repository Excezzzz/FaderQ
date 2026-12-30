# FaderQ 1.0.2

A native desktop mixer for controlling individual apps, with optional MIDI hardware. Linux also includes parametric EQ, per-route effects, microphone processing and live metering.

## Choose a download

- **EndeavourOS / Arch Linux x86-64** — install the `.pkg.tar.zst` package.
- **Ubuntu 24.04 amd64** — open the `.deb` with the software installer.
- **Fedora / openSUSE Tumbleweed x86-64** — install the unsigned `.rpm` using the system package manager. Requires glibc 2.39 or newer and PipeWire.
- **Windows x64** — run the unsigned `-setup.exe` installer. It installs for your account and adds a Start menu shortcut. The ZIP is the portable alternative.
- Linux tarball, corresponding source and individual SHA-256 files are included.

## What changed

- Switch between English and Russian in Settings. The choice is saved independently of audio profiles.
- View recent events from the bell. Neutral, warning and error cards fade out after five seconds. Destructive actions require confirmation.
- Check for stable GitHub releases at startup or manually in Settings. Downloads start after confirmation and are checked against GitHub asset size and SHA-256 metadata.
- On Linux, direct stereo PipeWire JACK streams now use 20 ms ramps for gain, pan and mute. This was measured on a synthetic test signal at 48 kHz. Standalone JACK and complex patchbay graphs remain outside the bridge.

## Upgrading from 1.0.1

The original public 1.0.1 binaries predate the updater. Install 1.0.2 using the matching package above. Development builds with the updater can check in Settings. The Linux user installation replaces the executable and requires a restart. Distribution packages require a supported graphical installer. Windows Setup asks you to quit FaderQ. Portable builds require manual installation.

## Verification and limits

**Hardware tested** · FaderQ was created for the Zoom R8 on EndeavourOS Linux with PipeWire. Recorded R8 MIDI events cover faders and a subset of buttons. Linux signal and preset tests use synthetic audio. Listen for glitches on your own route before live use.

**Package tests** · Installation and removal in Arch, Ubuntu 24.04, Fedora 45 and openSUSE Tumbleweed environments. RPM checks cover package dependencies and program files. Windows builds and setup, upgrade and removal are checked on GitHub Actions. Windows Setup and the RPM are unsigned.

**Experimental MIDI** · Zoom R16/R24, Korg nanoKONTROL2, AKAI MIDImix, Behringer X-Touch, X-Touch Mini and BCF2000, Novation Launch Control XL Mk1/Mk2, PreSonus FaderPort v2 and Mackie Control Universal. These layouts use synthetic fixtures. See [controller modes and limitations](https://github.com/Excezzzz/FaderQ/blob/v1.0.2/docs/DEVICES.md). No motor or LED feedback.

**Windows** · Core Audio sessions, Master, microphone endpoint, MIDI Learn and tray. No virtual devices, microphone cleanup or playback EQ on Windows. The installer and unit tests are checked separately from physical audio and MIDI hardware. Real Windows audio routing has not been verified.

Closing the window keeps FaderQ running in the tray. Choose **Quit** before uninstalling. Windows Settings → Apps offers removal with optional profile deletion. On Linux, use **Settings → Profiles → Clear local data** before removing the package if you also want to erase your profiles, MIDI mappings and login entry.
