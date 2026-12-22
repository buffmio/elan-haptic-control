#!/bin/bash
set -euxo pipefail
export LC_ALL=C
test "$(systemd-detect-virt)" = kvm
test "$(getenforce)" = Enforcing
sestatus
uname -r
if [[ $1 == install ]]; then
  sudo dnf -y install audit policycoreutils rpm-build xorg-x11-server-Xvfb xorg-x11-xauth xwininfo dbus-daemon kernel kernel-modules-extra
  systemctl is-active auditd
  dnf -y install ./app.rpm
  rpm -V elan-haptic-control
  bash packaging/check-selinux.sh
  cat /proc/sys/kernel/random/boot_id > before
  exit
fi
test "$(cat /proc/sys/kernel/random/boot_id)" != "$(cat before)"
modprobe uhid
systemctl is-active auditd
