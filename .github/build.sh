#!/bin/bash
# 仅在临时构建容器内运行。源码只读挂载，编译和测试使用普通用户。
set -euo pipefail
case "$1" in
  deb|deb12)
    export DEBIAN_FRONTEND=noninteractive
    rust=(cargo rustc)
    if [[ $1 == deb12 ]]; then rust=(cargo-web rustc-web); fi
    apt-get update
    apt-get install -y --no-install-recommends build-essential dpkg-dev pkg-config ca-certificates libadwaita-1-dev "${rust[@]}"
    ;;
  rpm)
    dnf install -y rpm-build rust cargo gcc pkgconf-pkg-config gtk4-devel libadwaita-devel systemd-rpm-macros tar gzip shadow-utils
    ;;
  arch)
    pacman -Syu --noconfirm --needed base-devel rust gtk4 libadwaita polkit
    ;;
  *) exit 1 ;;
esac
useradd -m builder
cd /home/builder
cp -r /source/{Cargo.toml,Cargo.lock,LICENSE,COPYRIGHT,src,packaging} .
chown -R builder:builder .
case "$1" in
  arch)
    cd packaging
    runuser -u builder -- makepkg
    cp ./*.pkg.tar.zst /out/
    ;;
  rpm)
    runuser -u builder -- ./packaging/build-package.sh rpm
    cp packaging/*.rpm /out/
    ;;
  deb*)
    runuser -u builder -- ./packaging/build-package.sh deb
    cp packaging/*.deb /out/
    ;;
esac
