#!/bin/bash
set -euxo pipefail
export LC_ALL=C
test "$(systemd-detect-virt)" = kvm
test "$(getenforce)" = Enforcing
sestatus
uname -r
if [[ $1 == install ]]; then
  dnf -y --setopt=max_parallel_downloads=12 --setopt=install_weak_deps=False install audit policycoreutils rpm-build xorg-x11-server-Xvfb /usr/bin/xauth /usr/bin/xwininfo dbus-daemon kernel kernel-modules-extra
fi
name=elan-haptic-control
unit=elan-haptic-restore.service
cfg=/etc/elan-haptic/config.toml
backup=/var/lib/elan-haptic/baseline.toml
test "$(getenforce)" = Enforcing
systemctl is-active auditd
auditctl -s
start=$(date +%T)
check_audit() {
  test "$(getenforce)" = Enforcing
  auditctl -s | grep -E '^lost +0$'
  sleep 2
  local rc=0
  ausearch -m AVC,USER_AVC,SELINUX_ERR -ts "$start" > denials 2>&1 || rc=$?
  cat denials
  test "$rc" = 1
  grep -q 'no matches' denials
}
check_install() {
  rpm -q "$name"
  rpm -V "$name"
  # RPM 也列出共享的 .build-id 目录，卸载后只要求文件和符号链接消失。
  rpm -q --qf '[%{FILEMODES:perms} %{FILENAMES}\n]' "$name" | awk '$1 !~ /^d/ {print $2}' > files
  grep -Fx /usr/bin/elanctl files
  xargs -a files matchpathcon -V
  bash packaging/check-selinux.sh
  systemd-analyze verify "$unit"
  udevadm verify /usr/lib/udev/rules.d/80-elan-haptic.rules
  pkaction --action-id org.elan.HapticControl.manage --verbose
  elanctl --help
}
remove_package() {
  dnf -y --disable-repo='*' remove "$name" --no-autoremove
  if rpm -q "$name"; then exit 1; fi
  while read -r path; do test ! -e "$path"; test ! -L "$path"; done < files
  sha256sum -c state
}
if [[ $1 == install ]]; then
  test ! -e "$cfg"
  test ! -e "$backup"
  dnf -y --setopt=max_parallel_downloads=12 --setopt=install_weak_deps=False install ./app.rpm
  check_install
  systemctl start "$unit"
  test ! -e "$cfg"
  test ! -e "$backup"
  if elanctl status 2> error; then exit 1; fi
  grep ELAN06A0 error
  mkdir -p /etc/elan-haptic /var/lib/elan-haptic
  echo 'restore = "off"' > "$cfg"
  echo '# test' > "$backup"
  chmod 600 "$cfg" "$backup"
  sha256sum "$cfg" "$backup" > state
  systemctl start "$unit"
  dnf -y --disable-repo='*' reinstall ./app.rpm
  check_install
  sha256sum -c state
  remove_package
  rpmbuild -bb --define "_topdir $PWD/build" .github/selinux/previous.spec
  dnf -y --disable-repo='*' install ./build/RPMS/noarch/*.rpm
  dnf -y --disable-repo='*' upgrade ./app.rpm
  check_install
  sha256sum -c state
  rm "$cfg" "$backup"
  rmdir /etc/elan-haptic /var/lib/elan-haptic
  cat /proc/sys/kernel/random/boot_id > before
  check_audit
  exit
fi
test "$(cat /proc/sys/kernel/random/boot_id)" != "$(cat before)"
check_install
runuser -u fedora -- xvfb-run -a dbus-run-session -- bash .github/selinux/demo.sh
modprobe uhid
start_device() {
  python3 .github/selinux/device.py &
  pid=$!
  for _ in {1..40}; do
    if grep -qs 'ELAN06A0' /sys/class/hidraw/*/device/uevent; then break; fi
    sleep .25
  done
  udevadm settle
  ls -Z /dev/hidraw*
  bash packaging/check-selinux.sh
}
start_device
elanctl status | grep '"level":"original"'
elanctl apply level=3 restore=always
elanctl status | grep '"level":"3"'
sha256sum "$cfg" "$backup" > state
bash packaging/check-selinux.sh
kill "$pid"
wait "$pid" || true
udevadm settle
start_device
sleep 2
journalctl -b -u "$unit"
systemctl show "$unit" -p Result -p ExecMainStatus
elanctl status | grep '"level":"3"'
sha256sum -c state
elanctl reset | grep '"level":"original"'
kill "$pid"
sha256sum "$cfg" "$backup" > state
remove_package
check_audit
echo PASS
