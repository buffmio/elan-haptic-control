Name: elan-haptic-control
Version: 0.1.10
Release: 0
Summary: 用于测试升级事务的占位包
License: LicenseRef-Local
BuildArch: noarch
%description
仅用于模拟升级前的 RPM 文件归属。
%install
mkdir -p %{buildroot}/usr/bin
touch %{buildroot}/usr/bin/elanctl
%files
/usr/bin/elanctl
