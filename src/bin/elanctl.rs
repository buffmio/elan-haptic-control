//! 命令行和图形界面共用的特权入口。文件路径固定，外部只能指定已知功能。
#[path = "../hardware.rs"]
mod hardware;
use hardware::{Device, FORCES, LEVELS, TRACKPOINT};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    thread,
    time::Duration,
};

type State = [u16; 9];
type Result<T> = std::result::Result<T, String>;
const CONFIG: &str = "/etc/elan-haptic/config.toml";
const BACKUP: &str = "/var/lib/elan-haptic/baseline.toml";
// 仅此 Z13 的断电实测参考，控制字仅使用两个已知位。
const COLD: State = [13, 0x1300, 0x337, 160, 128, 60, 110, 66, 0x4747];
const NAMES: [&str; 3] = ["low", "middle", "high"];
const HELP: &str = "elanctl status                       查询当前硬件，输出 JSON
elanctl apply 键=值 ...              应用并保存指定项目
  feedback=true|false                触觉反馈开关
  level=0|1|2|3|4|original           振动档位，original 为本机 0x4747
  force=low|middle|high              触摸板力度
  topzone=true|false                 顶部小红点按键区域
  trackpoint=low|middle|high         小红点力度
  restore=off|always                 关闭或开启自动恢复
elanctl restore --auto               按配置恢复
elanctl reset                        恢复首次修改前的备份并关闭自动恢复";

#[derive(Default, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    #[default]
    Off,
    #[serde(alias = "smart")]
    Always,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    feedback: Option<bool>,
    level: Option<String>,
    force: Option<String>,
    topzone: Option<bool>,
    trackpoint: Option<String>,
    restore: Mode,
}

fn parse(args: &[String]) -> Result<Settings> {
    if args.is_empty() {
        return Err(HELP.into());
    }
    let mut items = serde_json::Map::new();
    for arg in args {
        let (k, v) = arg.split_once('=').ok_or_else(|| HELP.to_string())?;
        let value = match k {
            "feedback" | "topzone" => {
                serde_json::Value::Bool(v.parse().map_err(|_| "开关只接受 true 或 false")?)
            }
            "restore" | "level" | "force" | "trackpoint" => serde_json::Value::String(v.into()),
            _ => return Err(HELP.into()),
        };
        if items.insert(k.into(), value).is_some() {
            return Err(format!("重复参数 {k}"));
        }
    }
    items.entry("restore").or_insert("off".into());
    let settings: Settings =
        serde_json::from_value(items.into()).map_err(|e| format!("参数无效 {e}"))?;
    settings.target(COLD)?;
    Ok(settings)
}

fn index(value: &str) -> Result<usize> {
    NAMES
        .iter()
        .position(|s| *s == value)
        .ok_or_else(|| "按压力度必须为 low、middle 或 high".into())
}

impl Settings {
    fn target(&self, now: State) -> Result<State> {
        let mut out = now;
        for (setting, mask) in [(self.feedback, 0x100), (self.topzone, 2)] {
            if let Some(on) = setting {
                if on {
                    out[2] |= mask;
                } else {
                    out[2] &= !mask;
                }
            }
        }
        if let Some(level) = &self.level {
            out[8] = match level.as_str() {
                "original" => COLD[8],
                "0" | "1" | "2" | "3" | "4" => LEVELS[(level.as_bytes()[0] - b'0') as usize],
                _ => return Err("振动档位必须为 0 至 4 或 original".into()),
            };
        }
        if let Some(force) = &self.force {
            out[3..6].copy_from_slice(&FORCES[index(force)?]);
        }
        if let Some(force) = &self.trackpoint {
            out[6..8].copy_from_slice(&TRACKPOINT[index(force)?]);
        }
        Ok(out)
    }
    fn merge(&mut self, changes: Settings, change_mode: bool) {
        self.feedback = changes.feedback.or(self.feedback);
        self.topzone = changes.topzone.or(self.topzone);
        if changes.level.is_some() {
            self.level = changes.level
        }
        if changes.force.is_some() {
            self.force = changes.force
        }
        if changes.trackpoint.is_some() {
            self.trackpoint = changes.trackpoint
        }
        if change_mode {
            self.restore = changes.restore
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    registers: State,
}

fn status(s: State, settings: &Settings) -> serde_json::Value {
    let name = |i: Option<usize>| i.map(|n| NAMES[n]).unwrap_or("unknown");
    let level = if s[8] == COLD[8] {
        "original".into()
    } else {
        LEVELS
            .iter()
            .position(|v| *v == s[8])
            .map(|i| i.to_string())
            .unwrap_or_else(|| "unknown".into())
    };
    serde_json::json!({"registers":s,"feedback":s[2]&0x100!=0,"topzone":s[2]&2!=0,
        "level":level,"force":name(FORCES.iter().position(|v|s[3..6]==*v)),
        "trackpoint":name(TRACKPOINT.iter().position(|v|s[6..8]==*v)),
        "restore":settings.restore,"managed":settings})
}

fn load<T: serde::de::DeserializeOwned>(path: &str) -> Result<Option<T>> {
    match fs::read_to_string(path) {
        Ok(data) => toml::from_str(&data)
            .map(Some)
            .map_err(|e| format!("{path} 格式错误 {e}")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("无法读取 {path} {e}")),
    }
}

fn save(path: &str, value: &impl Serialize) -> Result<()> {
    let data = toml::to_string(value).map_err(|e| e.to_string())?;
    let path = Path::new(path);
    let dir = path.parent().unwrap();
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let result = f
        .write_all(data.as_bytes())
        .and_then(|_| f.sync_all())
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|e| format!("保存 {} 失败 {e}", path.display()))
}

fn connect(auto: bool) -> Result<(Device, State)> {
    for attempt in 0..=12 {
        match Device::open().and_then(|mut d| d.snapshot().map(|s| (d, s))) {
            Err(_) if auto && attempt < 12 => thread::sleep(Duration::from_millis(250)),
            result => return result,
        }
    }
    unreachable!()
}

fn execute(args: &[String]) -> Result<serde_json::Value> {
    let cmd = args.first().map(String::as_str).unwrap_or_default();
    let changes = match cmd {
        "apply" => Some(parse(&args[1..])?),
        "status" | "reset" if args.len() == 1 => None,
        "restore" if args == ["restore", "--auto"] => None,
        _ => return Err(HELP.into()),
    };
    let auto = cmd == "restore";
    if auto && load::<Settings>(CONFIG)?.unwrap_or_default().restore == Mode::Off {
        return Ok(serde_json::Value::Null);
    }
    let (mut device, before) = connect(auto)?;
    // 持有设备锁后重新读取，避免并发更新覆盖新配置。
    let mut cfg = load::<Settings>(CONFIG)?.unwrap_or_default();
    let target = if let Some(patch) = changes {
        let target = patch.target(before)?;
        cfg.merge(patch, args.iter().any(|s| s.starts_with("restore=")));
        cfg.target(before)?;
        if target != before && load::<Backup>(BACKUP)?.is_none() {
            save(BACKUP, &Backup { registers: before })?;
        }
        target
    } else if cmd == "reset" {
        let mut state = load::<Backup>(BACKUP)?
            .ok_or("没有首次修改前的备份")?
            .registers;
        if state[..2] != before[..2] {
            return Err("备份设备身份不匹配".into());
        }
        state[2] = (before[2] & !0x102) | (state[2] & 0x102);
        cfg = Settings::default();
        state
    } else if auto && cfg.restore != Mode::Off {
        if before[..2] != COLD[..2] {
            return Err("与本机实测身份不符，取消自动恢复".into());
        }
        cfg.target(before)?
    } else {
        before
    };
    let actual = if target != before {
        device.apply(before, target)?
    } else {
        before
    };
    if matches!(cmd, "apply" | "reset") {
        if let Err(error) = save(CONFIG, &cfg) {
            if actual != before {
                device
                    .apply(actual, before)
                    .map_err(|e| format!("{error}，硬件回滚失败 {e}"))?;
            }
            return Err(error);
        }
    }
    Ok(status(actual, &cfg))
}

fn request(line: &[u8]) -> Result<serde_json::Value> {
    let args: Vec<String> =
        serde_json::from_slice(line).map_err(|_| "请求必须为 JSON 字符串数组")?;
    match args.first().map(String::as_str) {
        Some("status" | "apply" | "reset") => execute(&args),
        _ => Err("会话仅允许 status、apply 和 reset".into()),
    }
}

// 每次请求结束即释放设备锁。管道关闭时退出，不执行没有换行的残缺请求。
fn session(mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    const MAX_LINE: u64 = 1024;
    loop {
        let mut line = Vec::new();
        if input
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        let invalid_frame = line.len() > MAX_LINE as usize || !line.ends_with(b"\n");
        let result = if invalid_frame {
            Err("会话请求过长或未完整发送".to_string())
        } else {
            request(&line)
        };
        let reply = result.unwrap_or_else(|error| serde_json::json!({"error":error}));
        writeln!(output, "{reply}")?;
        output.flush()?;
        if invalid_frame {
            return Ok(());
        }
    }
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["session"] {
        return session(io::stdin().lock(), io::stdout().lock())
            .map_err(|e| format!("授权会话通信失败 {e}"));
    }
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let result = execute(&args)?;
    if !result.is_null() {
        println!("{result}");
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(s: &str) -> Settings {
        parse(&s.split_whitespace().map(str::to_owned).collect::<Vec<_>>()).unwrap()
    }
    #[test]
    fn cold_boot_and_warm_restart() {
        let cfg = options("level=3 restore=always");
        let mut warm = COLD;
        warm[8] = 0x3030;
        assert_eq!(cfg.target(COLD).unwrap(), warm);
        assert_eq!(cfg.target(warm).unwrap(), warm);
        let mut other = warm;
        other[8] = 0x4040;
        assert_eq!(cfg.target(other).unwrap(), warm);
        assert_eq!(options("level=original").target(warm).unwrap(), COLD);
    }
    #[test]
    fn groups_and_control_bits() {
        let cfg = options("force=low trackpoint=high feedback=false topzone=false");
        let mut state = COLD;
        state[4] = 100;
        state[8] = 0x5151;
        assert_eq!(
            cfg.target(state).unwrap(),
            [13, 0x1300, 0x235, 122, 98, 60, 140, 84, 0x5151]
        );
    }
    #[test]
    fn legacy_restore_settings() {
        let mut cfg: Settings = toml::from_str(r#"restore = "smart""#).unwrap();
        assert_eq!(cfg.restore, Mode::Always);
        assert_eq!(status(COLD, &cfg)["restore"], "always");
        assert_eq!(options("restore=smart").restore, Mode::Always);
        cfg.merge(options("restore=off"), true);
        assert_eq!(cfg.restore, Mode::Off);
        assert_eq!(Settings::default().restore, Mode::Off);
    }
    #[test]
    fn partial_updates_and_toml() {
        let mut cfg = options("level=3 restore=always");
        cfg.merge(options("force=high"), false);
        let data = toml::to_string(&cfg).unwrap();
        let cfg: Settings = toml::from_str(&data).unwrap();
        assert_eq!(cfg.restore, Mode::Always);
        assert_eq!(
            cfg.target(COLD).unwrap(),
            [13, 0x1300, 0x337, 192, 154, 60, 110, 66, 0x3030]
        );
        assert!(cfg.trackpoint.is_none());
        assert_eq!(status(COLD, &cfg)["level"], "original");
    }
    #[test]
    fn rejects_unrecognized_options() {
        for invalid in [
            "force=1",
            "level=5",
            "topzone=0",
            "feedback=on",
            "register=0",
            "restore=foo",
            "trackpoint=unknown",
            "force=low force=high",
        ] {
            assert!(parse(
                &invalid
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            )
            .is_err());
        }
    }

    #[test]
    fn session_limits_commands_and_continues_after_errors() {
        let input = b"[\"restore\",\"--auto\"]\n[\"session\"]\n[\"apply\",\"level=5\"]\nnot-json\n[\"reset\",\"extra\"]\n";
        let mut output = Vec::new();
        session(&input[..], &mut output).unwrap();
        let replies: Vec<serde_json::Value> = output
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect();
        assert_eq!(replies.len(), 5);
        assert!(replies.iter().all(|r| r["error"].is_string()));
        assert!(replies[2]["error"].as_str().unwrap().contains("振动档位"));
    }

    #[test]
    fn session_rejects_partial_and_oversized_frames() {
        for input in [b"[\"reset\"]".to_vec(), vec![b' '; 1025]] {
            let mut output = Vec::new();
            session(&input[..], &mut output).unwrap();
            let reply: serde_json::Value = serde_json::from_slice(&output).unwrap();
            assert_eq!(reply["error"], "会话请求过长或未完整发送");
        }
    }
}
