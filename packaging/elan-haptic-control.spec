Name:           elan-haptic-control
Version:        %{app_version}
Release:        %{app_revision}%{?dist}
Summary:        ELAN 触摸板设置
License:        GPL-3.0-only
ExclusiveArch:  x86_64
Source0:        %{name}-%{version}.tar.gz
BuildRequires:  cargo >= 1.85
BuildRequires:  gcc
BuildRequires:  pkgconfig(gtk4)
BuildRequires:  pkgconfig(libadwaita-1) >= 1.4
BuildRequires:  systemd-rpm-macros
Requires:       /usr/bin/pkexec
Requires:       polkit
Requires:       systemd
Requires:       systemd-udev
Requires:       hicolor-icon-theme

%description
调节 ThinkPad Z13 Gen 1 的 ELAN06A0 触摸板振动和按压力度，
支持在设备上线时恢复保存的设置。

%prep
%setup -q

%build
cargo build --release --locked --offline

%check
cargo test --release --locked --offline

%install
DESTDIR=%{buildroot} ./packaging/install.sh

%files
%license LICENSE COPYRIGHT
%{_bindir}/elanctl
%{_bindir}/elan-haptic-control
%{_datadir}/applications/org.elan.HapticControl.desktop
%{_datadir}/icons/hicolor/scalable/apps/org.elan.HapticControl.svg
%{_datadir}/polkit-1/actions/org.elan.HapticControl.policy
%{_unitdir}/elan-haptic-restore.service
%{_udevrulesdir}/80-elan-haptic.rules
