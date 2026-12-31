# FaderQ

Linux x86_64. Extract the archive to a permanent directory and run `./faderq`. The app uses ALSA, libpulse, PipeWire, WirePlumber and pipewire-pulse. The app loads the PipeWire filter-chain module directly. Media controls use playerctl. The Arch build requires RNNoise 0.2. Noto Sans is recommended.

## License and source

FaderQ is licensed under GNU AGPL version 3 only (AGPL-3.0-only). The [project repository](https://github.com/Excezzzz/FaderQ) contains the source and build scripts. Use the source archive matching your build when downloading a release. Bundled libraries and fonts retain their own licenses.

## Install or remove

For a single-user installation from source on Arch, run `cargo build --release --locked` and `scripts/install-user.sh`. This installs the executable under `~/.local/bin`, the menu entry and icon. Use `scripts/install-user.sh remove` to quit, remove the startup entry and uninstall these files. Profiles remain available unless purged explicitly.

Install the matching Linux x86_64 package from its download directory. Use `sudo pacman -U ./faderq-*.pkg.tar.zst` on Arch or EndeavourOS and `sudo apt install ./faderq_*_amd64.deb` on Ubuntu 24.04. On Fedora or openSUSE open the x86_64 RPM with the system software center, or use `sudo dnf install ./faderq-*.rpm` or `sudo zypper install ./faderq-*.rpm`. Keep one package version in that directory. Launch FaderQ from the desktop menu. No system audio configuration files are installed.

Closing the window keeps the engine, MIDI control and any active microphone running by default. Click the tray icon or launch again to reopen it. Right-click the tray icon to open Equalizer, Mixer, Microphone, Effects or Settings. Turn off **Run in background** under Settings → General to quit on close. To stop everything, choose **Quit** in the tray menu, press Ctrl+Q or run `faderq --quit`. The app attempts to restore the previous routes, channel volumes and mute states when switching profiles or quitting. It skips disconnected streams and values changed by another program. Forced termination or a disconnected audio server can prevent restoration.

For a full reset, open Settings → Profiles → Clear local data and confirm Delete and quit. Otherwise turn off Launch at login and quit before package removal. To erase saved profiles, imported legacy files and the startup entry, run `faderq --purge-user-data` after quitting, as the same user. This permanently deletes your settings. Remove the package with `sudo pacman -R faderq` , `sudo apt remove faderq`, `sudo dnf remove faderq` or `sudo zypper remove faderq`. Package managers leave personal data intact.

## Start here

MIDI is optional. The mixer, EQ, effects and microphone work with a mouse and keyboard. Run with `--no-midi` to skip controller detection.

On first launch, **Processing** starts flat. FaderQ EQ becomes the temporary system output. Apps that follow the system default connect directly to it. An app with a fixed device may bypass it. Processing off fades existing streams to unity and returns new players to the previous device. Quit restores the system output unless you changed it yourself. Closing to the tray keeps processing active.

| Screen | Controls |
|---|---|
| F1 · Equalizer | Drag a point to set frequency and gain. Select a point to edit Frequency, Gain and Q below the graph. Drag a slider horizontally or scroll over it. Hold Shift for fine adjustments. Click a value to type it. Scroll over a graph point to change Q. Click empty space to add a point or use + to append a band. Right-click any point to delete it. Faders 1–8 keep their positions and Master stays on the right. A new point takes a free fader when available. Scroll past the hardware bank to edit unassigned bands with the mouse. Click the band label to disable a point without removing it. Assign a fader in the band editor. Up to 16 bands are available per EQ. |
| F2 · Mixer | Select an app at the top of a channel, drag the fader and choose a destination under Route to. EQ routes through FaderQ EQ. Use the channel menu to restore level, pan and mute to their values before your first edit in this session or to unassign an app. |
| F3 · Microphone | Choose the source. Test records four seconds after EQ in memory and plays it back once. Turn Input on and select FaderQ Mic in your communication or recording app. |
| F4 · Effects | Switch between the output and microphone chains. F6 also opens this screen. |
| F5 · Settings | Configure startup, profiles, audio devices and MIDI bindings. |
| **F7 · Inputs / Outputs** | Choose playback devices, output profiles and microphone inputs per application on Linux. |
| Settings → Diagnostics | Inspect controller positions and the event log. While focused, this page only observes incoming MIDI. |


**Drag assignments** by the channel number or EQ frequency label. Drop on a free position to move or on another assignment to swap. Moving apps pins them to their new channels. Unlock a pinned channel before moving it again. The accent stripe marks faders mapped to the connected MIDI device. Master stays on the right.

Click a gain, volume or pan readout to reset that value alone. Double-click a band fader to reset gain only. Right-click the fader to reset frequency, gain, Q and enabled state together. Double-click Master to return to 100%. Bypass fades out EQ, headroom compensation and effects over 75 ms while keeping Master and Mute. Processing off also fades the output Master back to unity. Mute stays in force on routed streams. Quitting releases the routes. The first connection, a change of playback device or quitting can interrupt the signal. Mute silences the selected processing path.

The spectrum runs automatically. Equalizer shows the final output mix, including streams that bypass EQ. Microphone shows the processed input during use or a test. The analyzer uses mean stereo power, an 8192-sample Hann window and a fixed −90 to 0 dBFS range. The right-hand dB scale is for EQ gain.

MIC IN and POST FX show the higher of the two channel peaks in dBFS while the microphone is active or a test is recording. The meters discard samples after measuring them. Programs using the physical microphone directly bypass the processing.

**Settings → Audio → Default microphone** is off by default. Enable it to make FaderQ Mic the system input while Input is on. Test alone never requests a default change. If you select another input yourself, the app leaves it in place.

**Auto setup** appears on Microphone when Input is active, unmuted and receiving audio. Stay quiet for two seconds, then speak normally for five. The app measures short blocks in memory and discards the samples. Review the proposed low cut, RNNoise, compression and limiter settings before choosing Apply. Choose Undo to revert immediately. Clipping or insufficient speech triggers a retry.

## Mixer gain and stereo balance

An automatic channel remembers its last app and shows Available when the app closes. Returning apps reclaim their channels first. New apps use empty channels before replacing an inactive automatic assignment in channel order. Active and pinned channels stay in place. Assigning an app by hand pins its position. The pin also reserves an empty channel. Click the pin again or choose **Allow automatic assignment** in the channel menu to release it. Sort auto A–Z only rearranges automatic channels. Assignments from older profiles start pinned to preserve their order.

The sidebar button or Ctrl+B switches between compact and labeled navigation. Enable Reduce motion in Settings to skip the transition. L and R show the final mix in dBFS. The Microphone screen shows MIC IN and POST FX instead.

Application strips use a tapered scale from silence to +12 dB. The 0 dB mark is at 76% of travel, matching the approximate position on the Zoom R8 panel. Above unity the stream can clip. Double-click to return to unity. Scroll over a fader in 0.5 dB steps or hold Shift for 0.1 dB. The hardware Master tops out at 0 dB. The horizontal L/R control balances paired channels. Double-click it to center. Mono streams have no stereo balance control.

## Inputs / Outputs on Linux

Open **F7**. Read down an app column and click a square in a device row. **System** releases FaderQ’s assignment and restores the previous route when available. Settings are saved in the current profile.

- **Outputs** can send the same app to headphones and speakers together. Each device mixes all apps sent to it before processing. Choose **Live EQ** for current playback settings, **Direct** for dry sound, or a saved profile for its playback EQ, effects, mute and master level. The active profile follows live edits. Deleting a referenced profile switches its outputs to Direct.
- **Inputs** lists apps while they have a microphone stream open. Select one source per app. Turn on microphone processing to make **FaderQ Mic** available. Monitor streams are excluded. FaderQ does not open an app’s microphone for it.

Routing follows the application identity reported by PipeWire’s PulseAudio server. Apps sharing one identity share a route. A new stream may briefly use its original device before detection. If a device disconnects, system fallback may be audible. This feature does not isolate private audio. Separate hardware clocks and Bluetooth buffering can produce different delays.


## Profiles

Select **Custom** in a preset menu to return to your last manual edit. Output and microphone each have separate Custom memories for EQ and effects in every profile, including after a restart.

Open Manage to select a profile. New starts with flat EQs, an empty mixer configuration and the microphone off. Duplicate copies the active profile. Rename changes its name. Changes save automatically. To delete an inactive profile, choose Delete on its row and confirm. Each profile remembers both EQs, processing switches, selected input, mixer assignments, app levels, stereo balance and mute changes made here. Hardware volume is never automatically restored. Theme, MIDI and microphone restoration preferences follow you across profiles.

The SQLite database is stored in `$XDG_CONFIG_HOME/FaderQ/sound.db` or `~/.config/FaderQ/sound.db`. The first run imports legacy session and mixer files once. Quit the app before copying the database.

## Settings

Open Settings from the sidebar or press F5. General controls the theme, accent color, interface size, meter style, peak hold, login, MIDI and Fine adjustment. Open Accent to choose a swatch, enter a six-digit hex value or sample a screen color with the eyedropper. The preview shows the selected meter style. Audio contains output processing, microphone restoration and source selection. Hold Shift while dragging an EQ or mixer fader for one tenth of the normal speed. Fine adjustment reverses this shortcut. Profiles manages saved mixes. Press Escape to return.

In **General → Motion**, drag **Animation speed** from 50% to 200% in steps of 25%. Click the percentage to reset to 125%. Click **Preview motion** to replay the transition. **Reduce motion** skips interface transitions. Audio fades, MIDI pickup and signal meters keep their own timing.

Launch at login and microphone restoration are opt-in. If the executable moves, toggle launch at login off and on to update the path. Use `--no-midi` to skip controller detection or `--demo` for an offline preview.

The line is a control spline through the active band gains. Bypass dims it so you can keep editing. The spectrum shows the signal after processing. Overlapping filters can produce a different total gain from the individual control points.

With the window unfocused, in the tray or in Settings (except focused Diagnostics), the hardware faders control mixer stream volumes. Refocusing restores the selected mode and requires pickup again. Band faders run from −12 dB through 0 dB at the center to +12 dB. Positive gain boosts that band relative to others. Automatic headroom lowers the overall level to compensate for the highest peak of the combined curve. Master controls output level separately.

With a Zoom R8, move the hardware fader through the displayed target to take control after switching modes. The header reports connectivity.

If EQ has no effect, check the stream count, Bypass, and the destination in Mixer. Streams on other devices can be routed to FaderQ EQ manually. After changing the default output, toggle Processing off and on. Hardware direct monitoring is outside the software signal path.

## JACK playback and scrolling

FaderQ recognizes direct stereo playback from PipeWire JACK clients. A temporary PipeWire filter exposes each supported pair as a mixer stream. Volume, stereo balance and mute changes ramp over 20 ms, even if a new adjustment arrives mid-fade. The bridge leaves multi-output patches and standalone JACK servers alone. A program writing directly to an ALSA hardware device is outside the PipeWire mixer.

Extra strips scroll horizontally with the wheel, trackpad or draggable bar. Master stays fixed. Hold Alt while scrolling over a fader to adjust its gain when the bank overflows.

Under **Settings → Audio → FaderQ Mic channels**, select **Mono L → L + R** or **Mono R → L + R** to hear a single input on both sides. **Stereo** preserves both inputs. The setting is saved in each profile.

## MIDI Learn

Open Settings → MIDI Learn. Automatic connects to a known layout. For another device, select the exact input. Choose an action and Master or an app strip, click Learn and move one control within 12 seconds. Use a button for mute or media. Relative balance expects sign-magnitude CC values. Remove a mapping to restore the built-in response. Mappings are shared across local profiles for the same MIDI input.

The mixer starts with eight channels. Add channels up to 64. Added strips can stay software-only. The first eight channel targets also control assigned EQ bands when the equalizer or microphone page has focus. In the EQ editor choose Unassigned for mouse-only operation. Assigning a used fader swaps the two assignments.

## Controller and media

In Mixer, Effects, Settings and the background, the jog wheel adjusts Master balance by default. Click the channel number or its pan control to target a stereo channel. Left and Right step through active stereo channels. Up centers balance and Down returns to Master. Each detent changes balance by 2 percentage points, or 0.5 with Fine adjustment. The Zoom status buttons toggle channel mute. In the background, the first fader movement sets app or Master volume directly, even if this causes a jump. Pickup resumes when the window regains focus. Physical button positions still need device confirmation.

Open Settings → Bindings to target an MPRIS player. Auto prefers playing apps, then paused apps with support for the requested action. An explicit selection follows that player across changes in its instance ID. Use Refresh after opening a new player. Browser tabs may only offer Play / Pause. PLAY toggles play and pause, STOP stops, REW and FF change tracks. REC starts unassigned. Learn button consumes the next MIDI note without firing it. Choose a media action or explicitly save a trusted shell command. These commands run as your desktop user even while the window is closed. Assignments override the default action for that note.

## Voice and output effects

Open **Effects** with F4 or select **Voice FX** on the Microphone screen. Output and Microphone have independent settings in each profile. A filled dot marks an active stage. A dash marks a bypassed stage. Each stage remembers its Bypass state and settings in the profile. Bypass all also bypasses EQ. Check the footer for inactive, muted or bypassed signal paths. Reset stage changes only the displayed stage. Reset FX clears the chain and leaves EQ and Master intact.

For speech, choose **Microphone → Voice focus**. Test a sentence with a few seconds of silence using **Test · 4 s** on Microphone. Lower RNNoise if it clips consonants. For music, try **Studio room** or **Concert hall** on Output. **Dry** restores neutral effects. Changing presets replaces all six effect stages for the selected source. A new profile starts dry.

1. **Filters / Voice cleanup** follows the EQ. RNNoise blends cleaned speech with time-aligned input. Any nonzero setting adds about 30 ms at 48 kHz. Low cut removes rumble and High cut reduces treble above the cutoff. The filters have 12 dB/octave slopes. Set Low cut to 0 Hz or High cut to 20 kHz to disable it.
2. **Expander** reduces quiet sounds between words. Start with a threshold just above the room noise and a ratio of 2:1. At 10 dB below threshold this applies 10 dB of extra attenuation. Increase Release if word endings fade too quickly. Set the ratio to 1:1 for neutral operation.
3. **Compressor** links the two channels. Drag the threshold on the graph. Above it, a 3:1 ratio turns 3 dB of extra input into 1 dB of extra output. Attack controls how quickly compression engages. Release controls recovery. Makeup restores level. Use 1:1 and 0 dB makeup for neutral dynamics. Gain reduction shows the combined action of expander, compressor and limiter.
4. **Reverb** blends the direct path with a stereo room. Start at 8–12% Mix. Pre-delay separates the onset from the reflections. Decay sets the approximate time for low frequencies to drop by 60 dB. Lower Damping frequency darkens the tail. Width changes only the wet stereo image. The graph shows the calculated decay envelope. Set Mix to 0% to remove reverb.
5. **Stereo imaging** controls the entire stereo signal including the room. Drag up or down for Width. 100% preserves the original width, 0% collapses to mono. Drag horizontally for Mono bass. Try 100 Hz to center the low end or 0 Hz to turn it off.
6. **Peak limiter** sets a sample peak ceiling after stereo imaging and before Master. Its Release is independent of compressor Release. A ceiling of −1 dBFS leaves a little margin. This limiter does not measure intersample peaks.

**Reading the meters**. RMS shows average stereo power in dBFS. Correlation near +1 indicates similar left and right signals. Persistent negative values warn that summing to mono may cancel parts of the sound. Reduce Width and check the mix at 0%. Correlation is unavailable when either channel is silent.

## Notifications and updates

Choose **Settings → General → Language** to switch between English and Russian. On Windows, open **Settings → Language**. The language follows your system on first run. Your choice applies to every profile.

The bell slides notification history over the workspace from the left. Click outside the panel, press Escape, click the bell again or use the header × to close it. The × beside a message removes just that entry. **Clear all** empties the history. Individual notices appear in the bottom right for five seconds. Dismissing a temporary notice keeps its history entry. Escape cancels a pending confirmation. Closing the window keeps the current session history when background mode is enabled. Quitting discards it.

On startup, FaderQ requests the latest stable release metadata from GitHub using system curl. This sends a standard HTTPS request with the installed version, without profiles, MIDI data or audio. The offline demo skips this check. You can also check manually in Settings. A newer stable version adds an indicator on the bell. Confirm **Download and install** to fetch a package. FaderQ verifies the file size and SHA-256 against GitHub release metadata before opening it.

- The Linux user installation replaces its executable atomically. After a successful update, FaderQ saves the profile and restarts automatically. A mixer running in the tray stays in the tray. Audio processing may pause briefly.
- Distribution packages open in a supported graphical installer. Confirm the change there. FaderQ restarts when it detects the requested version within ten minutes. On systems without a supported installer, download the package from [Releases](https://github.com/Excezzzz/FaderQ/releases/latest).
- On Windows, in-app updates close FaderQ and relaunch it after Setup succeeds. Older versions can still require a manual restart.
- Portable copies require a manual upgrade.
