#!/bin/sh
set -eu
assets=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
bins=${1:-"$assets/../target/release"}
root=${DESTDIR:-}/usr
app=org.elan.HapticControl

install -Dm755 "$bins/elanctl" "$root/bin/elanctl"
install -Dm755 "$bins/elan-haptic-control" "$root/bin/elan-haptic-control"
install -Dm644 "$assets/$app.desktop" "$root/share/applications/$app.desktop"
install -Dm644 "$assets/$app.svg" "$root/share/icons/hicolor/scalable/apps/$app.svg"
install -Dm644 "$assets/$app.policy" "$root/share/polkit-1/actions/$app.policy"
install -Dm644 "$assets/80-elan-haptic.rules" "$root/lib/udev/rules.d/80-elan-haptic.rules"
install -Dm644 "$assets/elan-haptic-restore.service" "$root/lib/systemd/system/elan-haptic-restore.service"
