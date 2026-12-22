//! ELAN06A0 的 HID Feature Report 协议。地址和值均为小端序。
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

pub const REGISTERS: [u16; 9] = [
    0x101, 0x103, 0x3a1, 0x3a2, 0x3a3, 0x3a4, 0x3a9, 0x3aa, 0x3ab,
];
pub const LEVELS: [u16; 5] = [0, 0x5050, 0x4040, 0x3030, 0x2020];
pub const FORCES: [[u16; 3]; 3] = [[122, 98, 60], [160, 128, 60], [192, 154, 60]];
pub const TRACKPOINT: [[u16; 2]; 3] = [[80, 60], [110, 66], [140, 84]];
type Snapshot = [u16; 9];
const SET_FEATURE: libc::c_ulong = 0xc0054806;
const GET_FEATURE: libc::c_ulong = 0xc0054807;

pub struct Device(File);

impl Device {
    pub fn open() -> Result<Self, String> {
        let entries =
            fs::read_dir("/sys/class/hidraw").map_err(|e| format!("无法枚举 HID 设备：{e}"))?;
        for entry in entries.flatten() {
            let Ok(info) = fs::read_to_string(entry.path().join("device/uevent")) else {
                continue;
            };
            if !info.lines().any(|s| s == "HID_NAME=ELAN06A0:00 04F3:3231") {
                continue;
            }
            let path = Path::new("/dev").join(entry.file_name());
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&path)
                .map_err(|e| format!("无法打开 {}：{e}", path.display()))?;
            let fd = file.as_raw_fd();
            // SAFETY: 文件在整个调用期间保持打开，关闭时释放互斥锁。
            if unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) } < 0 {
                return Err(format!("无法锁定触摸板：{}", io::Error::last_os_error()));
            }
            // 再次验证已打开的设备，防止枚举期间 hidraw 编号变化。
            let mut raw = [0u8; 8];
            // SAFETY: HIDIOCGRAWINFO 的输出结构固定为 8 字节。
            if unsafe { libc::ioctl(fd, 0x80084803 as libc::c_ulong, raw.as_mut_ptr()) } < 0 {
                return Err(format!("读取 HID 身份失败：{}", io::Error::last_os_error()));
            }
            if raw != [0x18, 0, 0, 0, 0xf3, 4, 0x31, 0x32] {
                return Err("设备总线或厂商、产品编号不匹配".into());
            }
            let mut device = Self(file);
            check_identity(read(&mut device, 0x101)?, read(&mut device, 0x103)?)?;
            return Ok(device);
        }
        Err("未找到 ELAN06A0 04F3:3231 触摸板".into())
    }

    pub fn snapshot(&mut self) -> Result<Snapshot, String> {
        snapshot(self)
    }

    pub fn apply(&mut self, before: Snapshot, target: Snapshot) -> Result<Snapshot, String> {
        apply(self, before, target)
    }
}

trait Transport {
    fn report(&mut self, op: libc::c_ulong, data: &mut [u8; 5]) -> Result<(), String>;
}

impl Transport for Device {
    fn report(&mut self, op: libc::c_ulong, data: &mut [u8; 5]) -> Result<(), String> {
        // SAFETY: 仅用于上述两个长度为 5 的 HID Feature ioctl，缓冲区在调用期间有效。
        let size = unsafe { libc::ioctl(self.0.as_raw_fd(), op, data.as_mut_ptr()) };
        match size {
            5 => Ok(()),
            -1 => Err(format!("HID 通信失败：{}", io::Error::last_os_error())),
            n => Err(format!("HID 报文长度异常（{n} 字节）")),
        }
    }
}

fn check_identity(id: u16, revision: u16) -> Result<(), String> {
    if !matches!(id, 13 | 14) || revision >> 8 != 0x13 {
        return Err(format!("ELAN 身份不匹配（0x{id:04X}，0x{revision:04X}）"));
    }
    Ok(())
}

fn read(dev: &mut impl Transport, addr: u16) -> Result<u16, String> {
    std::thread::sleep(Duration::from_micros(500));
    let [lo, hi] = addr.to_le_bytes();
    dev.report(SET_FEATURE, &mut [13, 5, 3, lo, hi])?;
    let mut reply = [13, 0, 0, 0, 0];
    dev.report(GET_FEATURE, &mut reply)?;
    if reply[..3] != [13, lo, hi] {
        return Err(format!("0x{addr:04X} 响应地址或报告编号不匹配"));
    }
    Ok(u16::from_le_bytes([reply[3], reply[4]]))
}

fn snapshot(dev: &mut impl Transport) -> Result<Snapshot, String> {
    let mut values = [0; 9];
    for (i, addr) in REGISTERS.into_iter().enumerate() {
        values[i] = read(dev, addr)?;
        if i == 1 {
            check_identity(values[0], values[1])?;
        }
    }
    Ok(values)
}

fn write(dev: &mut impl Transport, index: usize, value: u16) -> Result<(), String> {
    let addr = REGISTERS[index];
    let [lo, hi] = addr.to_le_bytes();
    let [a, b] = value.to_le_bytes();
    dev.report(SET_FEATURE, &mut [13, lo, hi, a, b])?;
    let actual = read(dev, addr)?;
    if actual != value {
        return Err(format!(
            "0x{addr:04X} 验证失败，期望 0x{value:04X}，读回 0x{actual:04X}"
        ));
    }
    Ok(())
}

fn apply(dev: &mut impl Transport, before: Snapshot, target: Snapshot) -> Result<Snapshot, String> {
    if before[..2] != target[..2] || (before[2] ^ target[2]) & !0x102 != 0 {
        return Err("禁止修改设备身份或未知控制位".into());
    }
    if before[3..6] != target[3..6] && !FORCES.iter().any(|v| v[..] == target[3..6]) {
        return Err("无效的触摸板力度组合".into());
    }
    if before[6..8] != target[6..8] && !TRACKPOINT.iter().any(|v| v[..] == target[6..8]) {
        return Err("无效的小红点力度组合".into());
    }
    if before[8] != target[8] && target[8] != 0x4747 && !LEVELS.contains(&target[8]) {
        return Err("无效的振动参数".into());
    }
    if snapshot(dev)? != before {
        return Err("设备参数已变化，请确认当前设置后再试".into());
    }
    if before == target {
        return Ok(before);
    }

    let mut attempted = Vec::new();
    let result = (|| {
        for group in [2..3, 8..9, 3..6, 6..8] {
            if before[group.clone()] == target[group.clone()] {
                continue;
            }
            for i in group {
                // 回读失败时，刚发出的写入仍可能已生效。
                attempted.push(i);
                write(dev, i, target[i])?;
            }
        }
        if snapshot(dev)? != target {
            return Err("整组参数回读不一致".to_string());
        }
        Ok(target)
    })();
    result.map_err(|err| {
        for i in attempted.into_iter().rev() {
            let _ = write(dev, i, before[i]);
        }
        if snapshot(dev).ok() == Some(before) {
            format!("{err}，已恢复修改前参数")
        } else {
            format!("{err}，无法确认回滚结果，请重新读取硬件参数")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Snapshot = [13, 0x1300, 0x337, 160, 128, 60, 110, 66, 0x4747];

    #[derive(Default)]
    struct Mock {
        values: Snapshot,
        selected: u16,
        writes: Vec<u16>,
        fail_at: usize,
    }

    impl Transport for Mock {
        fn report(&mut self, op: libc::c_ulong, data: &mut [u8; 5]) -> Result<(), String> {
            assert_eq!(data[0], 13);
            let index = |addr| REGISTERS.iter().position(|v| *v == addr).unwrap();
            if op == GET_FEATURE {
                data[1..3].copy_from_slice(&self.selected.to_le_bytes());
                data[3..].copy_from_slice(&self.values[index(self.selected)].to_le_bytes());
            } else {
                assert_eq!(op, SET_FEATURE);
                let word = u16::from_le_bytes([data[3], data[4]]);
                if data[1..3] == [5, 3] {
                    self.selected = word;
                } else {
                    let addr = u16::from_le_bytes([data[1], data[2]]);
                    self.values[index(addr)] = word;
                    self.writes.push(addr);
                    if self.writes.len() == self.fail_at {
                        self.values[index(addr)] ^= 1;
                    }
                }
            }
            Ok(())
        }
    }

    #[test]
    fn groups_and_noop() {
        let mut dev = Mock {
            values: BASE,
            ..Default::default()
        };
        assert_eq!(apply(&mut dev, BASE, BASE).unwrap(), BASE);
        assert!(dev.writes.is_empty());
        let mut target = BASE;
        target[3..6].copy_from_slice(&FORCES[0]);
        assert_eq!(apply(&mut dev, BASE, target).unwrap(), target);
        assert_eq!(dev.writes, [0x3a2, 0x3a3, 0x3a4]);
        dev.writes.clear();
        let mut next = target;
        next[2] ^= 0x102;
        next[6..8].copy_from_slice(&TRACKPOINT[2]);
        next[8] = 0x3030;
        assert_eq!(apply(&mut dev, target, next).unwrap(), next);
        assert_eq!(dev.writes, [0x3a1, 0x3ab, 0x3a9, 0x3aa]);
    }

    #[test]
    fn reject_invalid_changes_and_stale_state() {
        let mut dev = Mock {
            values: BASE,
            ..Default::default()
        };
        for i in [0, 1, 2, 3, 6, 8] {
            let mut invalid = BASE;
            invalid[i] ^= 1;
            assert!(apply(&mut dev, BASE, invalid).is_err());
        }
        dev.values[8] = 0x3030;
        assert!(apply(&mut dev, BASE, BASE).is_err());
        dev.values[0] = 15;
        assert!(snapshot(&mut dev).is_err());
        assert!(dev.writes.is_empty());
    }

    #[test]
    fn rollback_includes_failed_write() {
        let mut dev = Mock {
            values: BASE,
            fail_at: 3,
            ..Default::default()
        };
        let mut target = BASE;
        target[8] = 0x3030;
        target[6..8].copy_from_slice(&TRACKPOINT[0]);
        assert!(apply(&mut dev, BASE, target)
            .unwrap_err()
            .contains("已恢复"));
        assert_eq!(dev.values, BASE);
        assert_eq!(dev.writes, [0x3ab, 0x3a9, 0x3aa, 0x3aa, 0x3a9, 0x3ab]);
    }
}
