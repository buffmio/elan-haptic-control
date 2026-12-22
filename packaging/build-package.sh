#!/bin/sh
# 在目标发行版中以普通用户构建，依赖版本以 Cargo.lock 为准。
set -eu
cd "$(dirname "$0")/.."
name=elan-haptic-control
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
revision=$(sed -n 's/^pkgrel=\([1-9][0-9]*\)$/\1/p' packaging/PKGBUILD)
[ -n "$revision" ] || { echo '无效的打包修订号' >&2; exit 1; }
[ "$(uname -m)" = x86_64 ] || { echo '目前仅支持 x86_64' >&2; exit 1; }
case "${1:-}" in
    deb|rpm) ;;
    *) echo "用法：$0 deb|rpm" >&2; exit 1 ;;
esac
out=$PWD/packaging
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cargo fetch --locked --target x86_64-unknown-linux-gnu
case "$1" in
    deb)
        set -- --locked --release --offline
        if ! pkg-config --atleast-version=1.4 libadwaita-1; then
            pkg-config --atleast-version=1.2 libadwaita-1
            set -- "$@" --no-default-features --features gui
            revision="${revision}~deb12"
        fi
        cargo build "$@"
        cargo test "$@"
        pkg=$work/debian/$name
        DESTDIR=$pkg ./packaging/install.sh
        install -d "$pkg/usr/share/doc/$name"
        cat COPYRIGHT LICENSE > "$pkg/usr/share/doc/$name/copyright"
        cp packaging/debian/control "$work/debian/"
        for hook in postinst postrm; do
            install -Dm755 packaging/debian/reload "$pkg/DEBIAN/$hook"
        done
        cd "$work"
        printf '%s (%s) unstable; urgency=medium\n\n  * 本地构建。\n\n -- Local Builder <root@localhost>  %s\n' \
            "$name" "$version-$revision" "$(LC_ALL=C date -R)" > debian/changelog
        dpkg-shlibdeps "$pkg/usr/bin/"*
        dpkg-gencontrol -P"$pkg"
        dpkg-deb --root-owner-group -Zxz --build "$pkg" "$out/"
        ;;
    rpm)
        mkdir "$work/SOURCES"
        tar -czf "$work/SOURCES/$name-$version.tar.gz" \
            --transform="s,^,$name-$version/," Cargo.toml Cargo.lock LICENSE COPYRIGHT src \
            packaging/install.sh packaging/*.desktop packaging/*.svg \
            packaging/*.policy packaging/*.rules packaging/*.service
        rpmbuild -bb --define "_topdir $work" --define "app_version $version" --define "app_revision $revision" \
            packaging/elan-haptic-control.spec
        cp "$work/RPMS/x86_64/$name-$version-"*.rpm "$out/"
        ;;
esac
