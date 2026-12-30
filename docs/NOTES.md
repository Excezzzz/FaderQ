# FaderQ 1.0

A native desktop mixer for controlling individual apps, with optional MIDI hardware. Linux also includes parametric EQ, per-route effects, microphone processing and live metering.

## Choose a download

- **EndeavourOS / Arch Linux x86-64** — install the `.pkg.tar.zst` package.
- **Ubuntu 24.04 amd64** — open the `.deb` with the software installer.
- **Fedora / openSUSE Tumbleweed x86-64** — install the unsigned `.rpm` using the system package manager. Requires glibc 2.39 or newer and PipeWire.
- **Windows x64** — run the unsigned `-setup.exe` installer. It installs for your account and adds a Start menu shortcut. The ZIP is the portable alternative.
- Linux tarball, corresponding source and individual SHA-256 files are included.

## What changed

- Start with eight app strips and add up to 64. Master stays separate. Extra strips work with the mouse or a learned MIDI control.
- Select an input and use MIDI Learn to assign faders, balance knobs, relative encoders, mute and media buttons. Mappings are stored locally per input.
- On Linux, click empty EQ space to add a band, right-click a point to delete it or press + to append. Assign a fader in the selected band's editor. Each EQ supports up to 16 bands.
- Linux preset changes update the running DSP without rebuilding the filter. Bypass and processing transitions use a short crossfade.

## Verification and limits

**Hardware tested** · FaderQ was created for the Zoom R8 on EndeavourOS Linux with PipeWire. Recorded R8 MIDI events cover faders and a subset of buttons. Linux signal and preset tests use synthetic audio. Listen for glitches on your own route before live use.

**Package tests** · Installation and removal in Arch, Ubuntu 24.04, Fedora 45 and openSUSE Tumbleweed environments. RPM checks cover package dependencies and program files. Windows builds and setup, upgrade and removal are checked on GitHub Actions. Windows Setup and the RPM are unsigned.

**Experimental MIDI** · Zoom R16/R24, Korg nanoKONTROL2, AKAI MIDImix, Behringer X-Touch, X-Touch Mini and BCF2000, Novation Launch Control XL Mk1/Mk2, PreSonus FaderPort v2 and Mackie Control Universal. These layouts use synthetic fixtures. See [controller modes and limitations](https://github.com/Excezzzz/FaderQ/blob/v1.0.0/docs/DEVICES.md). No motor or LED feedback.

**Windows** · Core Audio sessions, Master, microphone endpoint, MIDI Learn and tray. No virtual devices, microphone cleanup or playback EQ on Windows. The installer and unit tests are checked separately from physical audio and MIDI hardware. Real Windows audio routing has not been verified.

Closing the window keeps FaderQ running in the tray. Choose **Quit** before uninstalling. Windows Settings → Apps offers removal with optional profile deletion. On Linux, use **Settings → Profiles → Clear local data** before removing the package if you also want to erase your profiles, MIDI mappings and login entry.
