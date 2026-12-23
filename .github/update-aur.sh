#!/bin/bash
# 在 AUR 现有配方上只更新版本和校验值，不在宿主机执行 PKGBUILD。
set -euo pipefail
tag=$1
hash=$2
cd "$3"
[[ $hash =~ ^[0-9a-f]{64}$ ]]
[[ $tag =~ ^v([0-9]+\.[0-9]+\.[0-9]+)-([1-9][0-9]*)$ ]]
version=${BASH_REMATCH[1]}
release=${BASH_REMATCH[2]}

old=$(sed -n 's/^pkgver=//p' PKGBUILD)
revision=$(sed -n 's/^pkgrel=//p' PKGBUILD)
previous=$(sed -n 's/^_release=//p' PKGBUILD)
[[ $old =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $revision =~ ^[1-9][0-9]*$ && $previous =~ ^[1-9][0-9]*$ ]]
grep -Eq "^sha256sums=\\('[0-9a-f]{64}'\\)$" PKGBUILD

if [[ $version == "$old" ]]; then
    if (( release == previous )); then
        grep -Fxq "sha256sums=('$hash')" PKGBUILD || { echo '同一发布版本的校验值发生变化，已停止。' >&2; exit 1; }
    elif (( release > previous )); then
        revision=$((revision + 1))
    else
        echo '拒绝回退打包修订号。' >&2
        exit 1
    fi
elif [[ $(printf '%s\n' "$old" "$version" | sort -V | tail -1) == "$version" ]]; then
    revision=1
else
    echo '拒绝回退软件版本。' >&2
    exit 1
fi

sed -i -e "s/^pkgver=.*/pkgver=$version/" -e "s/^pkgrel=.*/pkgrel=$revision/" \
    -e "s/^_release=.*/_release=$release/" -e "s/^sha256sums=.*/sha256sums=('$hash')/" PKGBUILD

# 只将打包脚本传入断网容器，容器无法访问 SSH 私钥和工作目录。
docker run --rm -i --network none --user 1000:1000 archlinux:base-devel \
    bash -ec 'cd /tmp; cat > PKGBUILD; makepkg --printsrcinfo' < PKGBUILD > .SRCINFO
source_url="https://github.com/buffmio/elan-haptic-control/releases/download/$tag/elan-haptic-control-${tag#v}-x86_64.pkg.tar.zst"
grep -Fxq $'\t'"pkgver = $version" .SRCINFO
grep -Fxq $'\t'"pkgrel = $revision" .SRCINFO
grep -Fxq "pkgbase = elan-haptic-control-bin" .SRCINFO
grep -Fxq "pkgname = elan-haptic-control-bin" .SRCINFO
grep -Fxq $'\t'"source = $source_url" .SRCINFO
grep -Fxq $'\t'"sha256sums = $hash" .SRCINFO
if [[ $version == "$old" && $release == "$previous" ]]; then
    git diff --exit-code -- PKGBUILD .SRCINFO
else
    git diff -- PKGBUILD .SRCINFO
fi
