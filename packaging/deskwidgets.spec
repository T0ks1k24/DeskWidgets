# Packs a binary that is already built (packaging/build-rpm.sh stages it).
%global debug_package %{nil}
%global __os_install_post %{nil}

Name:           deskwidgets
Version:        %{version_from_cargo}
Release:        1
Summary:        macOS-style desktop widgets for Linux and Windows
License:        MIT
URL:            https://github.com/T0ks1k24/DeskWidgets
# the automatic list would name libraries by the build machine's distribution
AutoReqProv:    no
Requires:       glibc >= 2.35, libgcc, libX11, tzdata
Recommends:     libglvnd-glx, libxkbcommon, libxkbcommon-x11, libXcursor, libXi, libXrandr, upower, libnotify, xdg-utils

%description
DeskWidgets puts small, good-looking cards on your desktop: clocks, calendar, weather,
system monitors, now playing, events, notes, exchange rates, Docker and anime widgets.
Widgets snap to a grid and each one is a folder with widget.json and widget.lua.

%install
cp -a %{stage}/. %{buildroot}/

%post
udevadm control --reload >/dev/null 2>&1 || :
udevadm trigger --subsystem-match=hidraw --action=change >/dev/null 2>&1 || :

%files
/usr/bin/deskwidgets
/usr/lib/udev/rules.d/70-deskwidgets-hid.rules
/usr/share/applications/io.github.toksik.DeskWidgets.Gallery.desktop
/usr/share/icons/hicolor/scalable/apps/io.github.toksik.DeskWidgets.svg
%doc /usr/share/doc/deskwidgets
