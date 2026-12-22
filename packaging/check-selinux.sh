#!/bin/sh
# 仅查询策略和标签，不打开设备、不修改系统。
set -eu
if ! command -v getenforce >/dev/null || ! command -v matchpathcon >/dev/null; then
    echo '缺少 getenforce 或 matchpathcon，请检查发行版的 SELinux 工具。' >&2
    exit 2
fi
mode=$(getenforce)
echo "SELinux $mode"
set -- /usr/bin/elan-haptic-control /usr/bin/elanctl \
    /usr/lib/systemd/system/elan-haptic-restore.service \
    /usr/lib/udev/rules.d/80-elan-haptic.rules \
    /usr/share/polkit-1/actions/org.elan.HapticControl.policy \
    /etc/elan-haptic /etc/elan-haptic/config.toml \
    /var/lib/elan-haptic /var/lib/elan-haptic/baseline.toml
found=no
for info in /sys/class/hidraw/*/device/uevent; do
    if [ -r "$info" ] && grep -Fxq 'HID_NAME=ELAN06A0:00 04F3:3231' "$info"; then
        found=yes
        node=${info%/device/uevent}
        set -- "$@" "/dev/${node##*/}"
    fi
done
if [ "$mode" = Disabled ]; then
    echo '内核未启用 SELinux，仅列出本机已安装策略的预期标签。'
    if [ "$found" = no ]; then
        echo '未识别到目标设备，仅用 hidraw0 示例查询预期标签。'
        set -- "$@" /dev/hidraw0
    fi
    checked=no
    for contexts in /etc/selinux/*/contexts/files/file_contexts; do
        [ -f "$contexts" ] || continue
        echo "$contexts"
        matchpathcon -f "$contexts" "$@"
        checked=yes
    done
    [ "$checked" = yes ] || echo "未找到已安装的 SELinux 文件上下文策略。"
    exit 0
fi
[ "$found" = yes ] || echo "未识别到 ELAN06A0，跳过设备节点检查。"
result=0
for path do
    [ -e "$path" ] || continue
    matchpathcon -V "$path" || result=1
done
exit "$result"
