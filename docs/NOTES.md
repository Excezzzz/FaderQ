# FaderQ 1.0.9

A native desktop mixer for controlling individual apps, with optional MIDI hardware. Linux also includes parametric EQ, per-route effects, microphone processing and live metering.

## Choose a download

- **EndeavourOS / Arch Linux x86-64** — install the `.pkg.tar.zst` package.
- **Ubuntu 24.04 amd64** — open the `.deb` with the software installer.
- **Fedora / openSUSE Tumbleweed x86-64** — install the unsigned `.rpm` using the system package manager. Requires glibc 2.39 or newer and PipeWire.
- **Windows x64** — run the unsigned `-setup.exe` installer. It installs for your account and adds a Start menu shortcut. The ZIP is the portable alternative.
- Linux tarball, corresponding source and individual SHA-256 files are included.

## What changed

- Linux **Inputs / Outputs** (F7) puts apps in columns and devices in rows. Send each app to one or more outputs, with a separate processing profile for each device. Route a microphone to each recording app independently.
- Drag an unlocked channel number or an EQ frequency label to move or swap assignments. Connected MIDI faders are highlighted. Moved apps are pinned automatically.
- Press anywhere outside notification history to dismiss it without losing the click.
- Linux playback and microphone EQ now let you right-click any point to delete it, including factory and MIDI-bound points.
- Faders 1–8 stay in hardware order. Removing a point frees its slot without moving neighboring assignments. New points use available slots, then appear as mouse-controlled strips.
- Master stays separate, even when every EQ point has been removed. Existing custom assignments are preserved.

## Upgrading to 1.0.9

The updater in the running version handles the restart. If you have the public 1.0.2 build, check for updates in Settings and follow the manual restart prompt this time. Automatic restart applies to future updates from 1.0.3 and to development builds that already include it. For 1.0.1 and portable copies, install the matching download manually.

The automatic restart was tested on Linux with the window open and in the tray. Windows automatic restart has not been tested on a Windows desktop.

## Verification and limits

**Hardware tested** · FaderQ was created for the Zoom R8 on EndeavourOS Linux with PipeWire. Recorded R8 MIDI events cover faders and a subset of buttons. Linux signal and preset tests use synthetic audio. Listen for glitches on your own route before live use.

**Package tests** · Installation and removal in Arch, Ubuntu 24.04, Fedora 45 and openSUSE Tumbleweed environments. RPM checks cover package dependencies and program files. Windows builds and setup, upgrade and removal are checked on GitHub Actions. Windows Setup and the RPM are unsigned.

**Experimental MIDI** · Zoom R16/R24, Korg nanoKONTROL2, AKAI MIDImix, Behringer X-Touch, X-Touch Mini and BCF2000, Novation Launch Control XL Mk1/Mk2, PreSonus FaderPort v2 and Mackie Control Universal. These layouts use synthetic fixtures. See [controller modes and limitations](https://github.com/Excezzzz/FaderQ/blob/v1.0.9/docs/DEVICES.md). No motor or LED feedback.

**Windows** · Core Audio sessions, Master, microphone endpoint, MIDI Learn and tray. No virtual devices, microphone cleanup or playback EQ on Windows. The installer and unit tests are checked separately from physical audio and MIDI hardware. Real Windows audio routing has not been verified.

Closing the window keeps FaderQ running in the tray. Choose **Quit** before uninstalling. Windows Settings → Apps offers removal with optional profile deletion. On Linux, use **Settings → Profiles → Clear local data** before removing the package if you also want to erase your profiles, MIDI mappings and login entry.
