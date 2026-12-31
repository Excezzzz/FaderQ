# Changelog

## 1.0.10

- Open the bell to slide notification history over the workspace. On Linux the panel follows the sidebar, even when collapsed. Faders and graphs stay in place.
- Close history with the header ×, the bell, Escape or a click outside. Dismiss individual entries or clear the whole list.
- Temporary notices now fit their text and fade out after five seconds. Warnings use amber, errors use red. Dismissing a temporary notice keeps it in history.

## 1.0.9

- Linux **Inputs / Outputs** (F7) puts apps in columns and devices in rows. Send each app to one or more outputs, with a separate processing profile for each device. Route a microphone to each recording app independently.
- Drag an unlocked channel number or an EQ frequency label to move or swap assignments. Connected MIDI faders are highlighted. Moved apps are pinned automatically.
- Press anywhere outside notification history to dismiss it without losing the click.
- Linux playback and microphone EQ now let you right-click any point to delete it, including factory and MIDI-bound points.
- Faders 1–8 stay in hardware order. Removing a point frees its slot without moving neighboring assignments. New points use available slots, then appear as mouse-controlled strips.
- Master stays separate, even when every EQ point has been removed. Existing custom assignments are preserved.

## 1.0.8

- App and Master volume faders respond immediately while FaderQ is unfocused or in the tray. This includes MIDI Learn volume assignments. Check physical fader positions before moving them, especially at high levels.
- The focused window keeps pickup. Pan controls are unchanged.

## 1.0.7

- Use the padlock beside a channel number to reserve the strip for an app. Unlock it before reassigning it. Locked strips stay reserved while the app is offline.
- Exact app identities take priority. A single matching versioned build can reclaim a strip. Linux groups streams that report the same application ID.
- Restore saved mix settings on Linux even when an app restarts between scans and reuses a stream index.
- Click the bell to open or close history. The compact header has a single Clear all action.

## 1.0.6

- Click the bell to open or close notification history on the right. The transition follows the animation speed and reduced motion settings.
- The panel header contains only Clear all. Each notification has its own dismiss button. Right-clicking the bell has no effect.
- Clearing history leaves available updates accessible in Settings.

## 1.0.5

- Click the bell to see the full history on the right. Remove one entry or clear the list.
- Right-click the bell for notification actions and available updates. Opening the menu keeps history intact.
- Dark mode uses near-black cards with amber warnings and red errors. Pop-ups fade after five seconds. Dismissing a pop-up leaves it in history.
- Clearing history keeps available updates accessible in Settings and the bell menu.

## 1.0.4

- Separate notification cards use gray for information, orange for warnings and red for errors.
- The latest version and its Update button stay in the notification center after the five-second card fades.
- Check for stable releases at startup and every six hours. Show a new release found in the tray when the window gets focus.

## 1.0.3

- Restart automatically after a confirmed in-app upgrade. The public 1.0.2 updater still needs one manual restart.
- Preserve the Linux tray state and honor `--no-midi` in background mode.
- Check the new Linux executable before switching versions.

## 1.0.2

- Added English and Russian UI, a notification history, and bottom-right confirmations.
- Check GitHub for stable releases on startup and verify downloads before installation.
- Smooth JACK gain, balance and mute over 20 ms on Linux.

## 1.0.1

- Linux now bridges direct stereo PipeWire JACK streams into the mixer and restores the original links on exit.
- Added dual mono microphone output and per-profile channel selection.
- Replaced EQ and mixer page buttons with horizontal scrolling. Protected original and hardware-bound EQ points, and inserted new bands in frequency order.

## 1.0.0

First stable release. Added a shared x86-64 RPM for Fedora and openSUSE Tumbleweed alongside Arch, Ubuntu, Linux portable and Windows packages. See [platform features and test coverage](docs/NOTES.md).

## 0.1.0-alpha.15

- Added per-input MIDI Learn, six experimental controller layouts and up to 64 app strips.
- Added Linux EQ band insertion, deletion and fader assignment for up to 16 bands, with fixed DSP capacity and real-time preset updates.
- Added per-user Windows Setup, an uninstaller and Linux local data removal in Settings.
- See [release notes](docs/NOTES.md) for platform differences and test coverage.

## 0.1.0-alpha.14

- Connected independent EQ handles with a smooth control spline. Cached the curve geometry during edits.
- Crossfaded playback on startup, bypass and exit. Kept microphone mute immediate.
- Added experimental Zoom R16/R24, Korg nanoKONTROL2 and AKAI MIDImix layouts.
- Added a Windows x64 Core Audio mixer preview, a color picker with an eyedropper and revised settings search.
- Added adjustable interface speed, a motion preview and smoother transitions for navigation, EQ points, faders, buttons and theme colors.
- Included the GNU AGPL version 3 license in the Linux packages and portable archive.

## 0.1.0-alpha.13

- The window, tray, launcher and login entry now use the short name FaderQ.
- Older login entries keep their background behavior after an upgrade.
- The tray service shuts down explicitly when the application exits.

## 0.1.0-alpha.12

- Renamed MidiSoundDeck to FaderQ. The executable is now `faderq`.
- Excluded older virtual outputs from routing targets.
- Moved Quit to the tray menu. Ctrl+Q and `faderq --quit` remain available.

## 0.1.0-alpha.11

- Added stereo expansion, mono bass, a downward expander and independent compressor and limiter release times.
- Added RMS and stereo correlation meters and saved per-stage bypass states in profiles.
- Updated appearance controls with a meter preview, color swatches, hex input and RGB sliders.
