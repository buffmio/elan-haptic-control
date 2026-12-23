<p align="center">
  <img src="packaging/org.elan.HapticControl.svg" width="96" height="96" alt="ELAN 触摸板设置图标">
</p>

<h1 align="center">ELAN 触摸板设置</h1>

<p align="center">
  <a href="https://github.com/buffmio/elan-haptic-control/actions/workflows/ci.yml"><img src="https://github.com/buffmio/elan-haptic-control/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
</p>

<p align="center">
  <a href="https://github.com/buffmio/elan-haptic-control/releases/latest">下载最新版</a> ·
  <a href="#安装">安装</a> ·
  <a href="#命令行用法">命令行用法</a> ·
  <a href="#恢复与备份">恢复与备份</a> ·
  <a href="LICENSE">GPL-3.0-only</a>
</p>

在 Linux 上调节 **ThinkPad Z13 Gen 1** 的触摸板点击振动、按压力度和小红点按键。修改立即生效，首次写入前自动备份。可选的自动恢复功能在设备重新上线时运行，无需常驻进程。

这是独立开发的 Rust / GTK4 / libadwaita 工具，界面为中文。运行时无需 Python 或原厂软件。

> **适用范围**　仅针对 x86_64 上的 I²C ELAN06A0（04F3:3231）开发。其他机型或固件未经验证。程序会写入硬件参数，请勿同时运行其他调节工具。

<p align="center">
  <a href="preview.png"><img src="preview.png" width="620" alt="浅色演示界面，显示点击振动、按压力度和自动恢复选项"></a>
</p>

## 安装

Arch Linux 用户可以通过 [AUR 的 elan-haptic-control-bin](https://aur.archlinux.org/packages/elan-haptic-control-bin) 安装预编译版。使用 `yay -S elan-haptic-control-bin` 或 `paru -S elan-haptic-control-bin`，两者任选其一。该包与手动安装的 `elan-haptic-control` 冲突，切换时请确认包管理器的替换提示。

### 手动安装

从 [GitHub Releases](https://github.com/buffmio/elan-haptic-control/releases/latest) 下载对应的安装包和 `SHA256SUMS`，放在同一目录。以下示例使用 0.1.10-2，升级时按实际文件名替换版本号。

```bash
sha256sum --ignore-missing -c SHA256SUMS
```

确认输出中包含所选文件且校验成功，再在下载目录执行对应命令。安装包未签名，校验值用于检查文件完整性。若系统要求签名，请遵循本机签名策略。

| 发行版 | 安装命令 |
| --- | --- |
| Debian 13、Ubuntu 26.04 LTS 和 26.10 | `sudo apt install ./elan-haptic-control_0.1.10-2_amd64.deb` |
| Debian 12 | `sudo apt install ./elan-haptic-control_0.1.10-2.deb12_amd64.deb` |
| Fedora 44 和 45 | `sudo dnf install ./elan-haptic-control-0.1.10-2.fc44.x86_64.rpm` |
| Arch Linux | `sudo pacman -U ./elan-haptic-control-0.1.10-2-x86_64.pkg.tar.zst` |

Debian 12 本地构建的文件名含 `2~deb12`，发布时改为 `2.deb12`，包内版本保持不变。兼容包使用 libadwaita 1.2，开关和标题栏采用 GTK4 原生控件。Fedora 44 和 45 共用在 Fedora 44 上构建的 RPM。升级无需先卸载。

## 首次使用

1. 在应用菜单打开「ELAN 触摸板设置」。也可先运行 `elan-haptic-control --demo` 预览界面，演示模式不访问硬件。
2. 通过桌面的 Polkit 认证后，程序读取设备并显示设置。一次授权覆盖当前窗口内的操作，关闭窗口时助手退出。
3. 修改所需选项。程序按顺序写入并回读验证。如果写入失败，会取消后续操作并尝试回滚和重新读取。仍无法确认状态时，点击「重新读取」。
4. 需要断电后恢复时，开启「自动恢复设置」。默认关闭，仅恢复由本工具管理的项目。

## 命令行用法

以下示例先查询设备，再把振动设为第 3 档并开启自动恢复。第二条命令会修改系统配置。

```bash
pkexec /usr/bin/elanctl status
pkexec /usr/bin/elanctl apply level=3 restore=always
```

如果硬件已经是第 3 档，界面只提交实际变更的项目。此时使用上面第二条命令显式记录第 3 档即可，读数一致时不重复写入。单独开启恢复不会接管所有硬件参数。

| 参数 | 可选值 | 修改范围 |
|---|---|---|
| feedback | true / false | 点击振动开关 |
| level | 0 至 4 / original | 命令行保留 original，对应本机实测的 0x4747 |
| force | low / middle / high | 按下、松开和拖拽释放三项联动 |
| topzone | true / false | 触摸板顶部作为小红点按键 |
| trackpoint | low / middle / high | 小红点按下和松开两项联动 |
| restore | off / always | 设备出现时的恢复策略 |

「振动强度」菜单只提供 0～4 档。读到 0x4747 时显示「默认」，该状态不可在菜单中选择。「恢复初始设置」会恢复整份备份，只有备份中的振动值是 0x4747 时才会恢复为「默认」。

档位编号沿用 ELAN 1.3，实际振幅顺序尚未标定。反馈开关和振动编码各自独立。未识别的数值保留显示，不能作为任意写入参数。

## 恢复与备份

- 每次应用只修改指定项目。首次实际修改前，保存九项读数到 `/var/lib/elan-haptic/baseline.toml`。这份备份与本机断电实验的读数可能不同。
- 成功后合并保存到 `/etc/elan-haptic/config.toml`。配置作用于整台机器。关闭自动恢复保留已管理项目，重新启用会继续管理这些项目。可在 status 输出的 managed 中查看。
- 默认关闭（`off`）。开启（`always`）后，设备上线时核对身份 0x000D 和 0x1300，仅写入已管理项目中与保存值不同的参数。其他工具对这些项目的更改会被覆盖。开关本身仅保存恢复策略。
- 旧版配置和命令中的 `smart` 视为开启，下一次保存时写成 `always`。升级后不再要求参数先回到断电初始值。
- udev 在匹配设备添加时拉起一次性服务。没有常驻程序，无需 systemctl enable。不会强制登录界面等待。唤醒时如无新设备事件就不会触发。安装时已经在线的设备可直接通过应用设置生效。
- 操作失败会尝试回滚，请按错误提示复查。点击「恢复初始设置…」并确认后，会恢复首次修改前的备份，关闭自动恢复并清空管理列表，保留控制字中的未知位。出于写入范围限制，若备份包含需要写回的未知档位，程序将拒绝恢复。

```bash
# 关闭自动恢复，不改硬件
pkexec /usr/bin/elanctl apply restore=off

# 仅在想恢复首次备份时执行
pkexec /usr/bin/elanctl reset

# 查看本次启动的恢复日志
journalctl -b -u elan-haptic-restore.service
```

卸载时按系统使用 `sudo apt remove elan-haptic-control`、`sudo dnf remove elan-haptic-control` 或 `sudo pacman -R elan-haptic-control`。应用生成的配置和备份保留在上述路径，卸载不会重设硬件。

## 本地打包

在项目根目录以普通用户运行。保留 `Cargo.lock`，构建脚本先获取锁定的依赖，再离线编译和测试，产物位于 `packaging/`。

- Debian 13 构建通用 DEB。安装 `build-essential dpkg-dev pkg-config cargo rustc libadwaita-1-dev` 后运行 `./packaging/build-package.sh deb`。
- Debian 12 构建兼容 DEB。安装 `build-essential dpkg-dev pkg-config cargo-web rustc-web libadwaita-1-dev`，确认 Rust 至少为 1.85 后执行同一命令。脚本按构建机的 libadwaita 版本选择控件。
- Fedora 44 构建 RPM。安装 `rpm-build rust cargo gcc pkgconf-pkg-config gtk4-devel libadwaita-devel systemd-rpm-macros` 后运行 `./packaging/build-package.sh rpm`。
- Arch Linux 安装 `base-devel` 后执行 `cd packaging && makepkg -sif`。

## 开发验证

需要 Rust 1.85 或更高版本、pkg-config、GTK4 和 libadwaita 1.4 或更高版本的开发文件。在含 Cargo.toml 的目录执行以下命令。

```bash
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked --bin elan-haptic-control -- --demo
cargo build --locked --no-default-features --bin elanctl
```

使用 Xvfb 和 D-Bus 可额外验证连续切换、焦点保留和回读同步，无需硬件。

```bash
GTK_A11Y=none GSK_RENDERER=cairo xvfb-run -a dbus-run-session -- cargo test --locked --bin elan-haptic-control rapid_edits -- --ignored
```

验证下拉菜单时，请在启用桌面合成的环境中分别展开三项，用相同的鼠标操作对比顶部尖角、圆角、行距和选中标记。仅检查收起状态或使用未启用合成的 Xvfb 截图会漏掉弹窗轮廓差异。

## 持续集成与发布

向 `main` 推送、提交拉取请求或手动运行 [CI](.github/workflows/ci.yml) 时，GitHub Actions 会检查格式和 Clippy，在 Xvfb 下测试两套界面配置，并在四个发行版容器中分别构建和测试安装包。可在对应的 [Actions 运行记录](https://github.com/buffmio/elan-haptic-control/actions) 中下载构建产物。

所有发行版共用 `packaging/PKGBUILD` 中的打包修订号 `pkgrel`。仅更新打包内容时递增 `pkgrel`。发布新软件版本时，同步更新 `Cargo.toml`、`Cargo.lock` 和 `packaging/PKGBUILD` 的版本号，并将 `pkgrel` 重置为 1。

检查安装示例后推送 `vX.Y.Z-N` 标签，例如 `v0.1.10-2`。只有标签与软件版本、打包修订号匹配且所有测试和构建通过，工作流才会将四个安装包和 SHA256 校验表发布到 GitHub Releases。

GitHub Release 发布成功后，[AUR 工作流](.github/workflows/aur.yml) 会下载 Arch 包并核对 SHA256，再更新 AUR 的 `PKGBUILD` 和 `.SRCINFO`。AUR 的修订号单独计数，同一软件版本重新打包时递增，新软件版本从 1 开始。重复运行不会重复提交。若同步失败，可在 [Actions → AUR](https://github.com/buffmio/elan-haptic-control/actions/workflows/aur.yml) 选择 `main` 手动同步最新正式版，无需重新发布 GitHub Release。

CI 使用模拟设备，无法验证真实触摸板写入、桌面授权、断电恢复或 AppArmor 强制策略下的行为。

## 许可证

Copyright © 2026 buffmio。项目采用 [GNU 通用公共许可证第 3 版](LICENSE)（仅限第 3 版，`GPL-3.0-only`）。
