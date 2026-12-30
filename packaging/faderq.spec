Name: faderq
Version: %{app_version}
Release: 1
Summary: Native audio mixer and parametric EQ for PipeWire
License: AGPL-3.0-only
URL: https://github.com/Excezzzz/FaderQ
ExclusiveArch: x86_64
Requires: /usr/bin/pipewire
Requires: /usr/bin/pipewire-pulse
Requires: /usr/bin/wireplumber
Requires: /usr/bin/playerctl
Requires: /usr/bin/curl
Requires: ca-certificates
Requires: libGL.so.1()(64bit)
Requires: libEGL.so.1()(64bit)
Requires: libxkbcommon.so.0()(64bit)
Requires: libxkbcommon-x11.so.0()(64bit)
Requires: libwayland-client.so.0()(64bit)
Requires: libwayland-egl.so.1()(64bit)
Requires: libX11.so.6()(64bit)
Requires: libX11-xcb.so.1()(64bit)
Requires: libxcb.so.1()(64bit)
Requires: libXcursor.so.1()(64bit)
Requires: libXi.so.6()(64bit)

%description
FaderQ by Maltronic mixes applications, processes playback and microphone
audio and optionally accepts MIDI control. Includes RNNoise in the DSP.

%install
install -Dm755 "%{payload}/faderq" "%{buildroot}/usr/bin/faderq"
install -Dm644 "%{assets}/FaderQ.desktop" "%{buildroot}/usr/share/applications/FaderQ.desktop"
install -Dm644 "%{assets}/FaderQ.svg" "%{buildroot}/usr/share/icons/hicolor/scalable/apps/FaderQ.svg"
install -Dm644 "%{payload}/README.md" "%{buildroot}/usr/share/doc/faderq/README.md"
for f in LICENSE THIRD-PARTY-NOTICES.txt COPYING.rnnoise; do
    install -Dm644 "%{payload}/$f" "%{buildroot}/usr/share/licenses/faderq/$f"
done

%files
/usr/bin/faderq
/usr/share/applications/FaderQ.desktop
/usr/share/icons/hicolor/scalable/apps/FaderQ.svg
%doc /usr/share/doc/faderq
%license /usr/share/licenses/faderq
