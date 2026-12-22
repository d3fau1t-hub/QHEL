%global debug_package %{nil}
Name:           qhel
Version:        1.0.0
Release:        1
Summary:        GUI for QEMU virtual machines
# Замените на свою лицензию
License:        MIT AND OFL-1.1
Source0:        %{name}-%{version}.tar.gz
BuildRequires:  cargo gcc pkgconfig
Requires:       qemu-system-x86 qemu-img qemu-ui-gtk xdg-desktop-portal
Requires:       libxkbcommon libxkbcommon-x11 libwayland-client libwayland-cursor
Requires:       libglvnd-egl libglvnd-glx libX11 libXcursor libXi libXrandr

%description
QHEL creates and runs QEMU virtual machines.

%prep
%autosetup

%build
cargo build --release --locked

%install
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/qhel" %{buildroot}%{_bindir}/qhel
install -Dm644 assets/qhel-icon.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/qhel.png
install -Dm644 packaging/qhel.desktop %{buildroot}%{_datadir}/applications/qhel.desktop
install -Dm644 assets/OFL.txt %{buildroot}%{_datadir}/licenses/qhel/OFL.txt

%files
%{_bindir}/qhel
%{_datadir}/icons/hicolor/256x256/apps/qhel.png
%{_datadir}/applications/qhel.desktop
%{_datadir}/licenses/qhel/OFL.txt
