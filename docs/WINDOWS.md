# FaderQ

Native Windows x86-64 mixer by Maltronic. FaderQ uses Windows Core Audio for app sessions, the default output and the default microphone. It does not include the Linux PipeWire effects or virtual devices.

## Install

Open the unsigned **windows-x86_64-setup.exe** for your account. Launch FaderQ from Start. Choose **Quit** from the tray before a manual upgrade. When updating from Settings, the app exits automatically and Setup reopens it after a successful installation. To uninstall, use Windows Settings → Apps → Installed apps → FaderQ → Uninstall. Confirm deletion of settings only if you want to erase the local database and MIDI mappings.

The mixer starts with eight strips. Add strips for more apps, up to 64. Scroll across them while Master stays fixed. Under Settings, enable MIDI and select an input. Choose the action and target, click Learn, then move one control or press a button. Move absolute controls through the current level to take over.

## Portable ZIP

1. Download the Windows ZIP and its matching `.sha256` file from the same release. In PowerShell, compare the output of `Get-FileHash .\FaderQ-<version>-windows-x86_64.zip -Algorithm SHA256` with the first value in the checksum file. Replace `<version>` with the release version.
2. Extract the entire ZIP into a writable folder and open `FaderQ.exe`. No installer is required. The executable is unsigned.
3. Press **F2** for Mixer or **F5** for Settings. Start playback in an app to make its session available. Volume and mute changes affect Windows directly.

To start without MIDI, run `.\FaderQ.exe --no-midi` from the extracted folder in PowerShell. Use `--background` to start in the system tray.

## Exit or remove the portable version

Closing the window keeps the mixer in the tray by default. Click the tray icon to reopen it. Right-click and choose **Quit**, or press **Ctrl+Q** in the window, to exit.

After quitting, delete the extracted folder to remove the app. Settings are stored separately in `%LOCALAPPDATA%\FaderQ\sound.db`. Delete that file only if you want to reset them.

## Source and licenses

The matching source archive is available with the [release](https://github.com/Excezzzz/FaderQ/releases). See `LICENSE` for AGPL-3.0-only and `THIRD-PARTY-NOTICES.txt` for dependencies and embedded fonts.
