//! Steam Remote Play and optional Moonlight PC profiles. No credentials or pairing state.
mod client;
mod shortcuts;

use crate::core::db::Database;
use crate::core::error::{CoreError, CoreResult};
use crate::core::host_cmd::host_command;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

const KEY: &str = "pc_stream_profiles_v1";
static MANAGER: Mutex<()> = Mutex::new(());

// Valve's Linux launcher uses these two URIs in steam.desktop. Keep this
// independent of profiles, Flatpak, discovery and shortcut edits. Steam owns
// host selection, so never substitute a local game launch for Remote Play.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SteamPage {
    Library,
    Settings,
}

impl SteamPage {
    fn command(self) -> std::process::Command {
        let mut cmd = host_command("steam");
        cmd.arg(match self {
            Self::Library => "steam://open/games",
            Self::Settings => "steam://open/settings",
        });
        cmd
    }

    pub fn open(self) -> CoreResult<()> {
        if !cfg!(target_os = "linux") {
            return Err(CoreError::UnsupportedPlatform(
                "请直接在掌机上打开 Steam".into(),
            ));
        }
        client::spawn(self.command()).map_err(|_| {
            CoreError::CommandFailed(
                "未能打开 Steam，请按掌机上的 STEAM 键进入游戏库或设置。".into(),
            )
        })
    }
}

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidInput(message.into())
}

fn validate_host(host: &str) -> CoreResult<()> {
    if host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_private()) {
        return Ok(());
    }
    Err(invalid(
        "请填写同一局域网的 IPv4 地址，例如 192.168.1.20。无需网址或端口。",
    ))
}

fn valid_text(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value == value.trim()
        && value.chars().count() <= limit
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn validate_name(name: &str) -> CoreResult<()> {
    if !valid_text(name, 48) {
        return Err(invalid("请填写 1 至 48 个字符的电脑名称"));
    }
    Ok(())
}

fn validate_app(app: &str) -> CoreResult<()> {
    if !valid_text(app, 160) || app.starts_with('-') {
        return Err(invalid("应用名称无效，请在 Windows 端检查名称后重新读取"));
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Quality {
    resolution: String,
    fps: u16,
    mbps: u16,
}
impl Default for Quality {
    fn default() -> Self {
        Self {
            resolution: "1280x800".into(),
            fps: 60,
            mbps: 15,
        }
    }
}
impl Quality {
    fn validate(&self) -> CoreResult<()> {
        if !matches!(
            self.resolution.as_str(),
            "1280x720" | "1280x800" | "1920x1080" | "2560x1440" | "3840x2160"
        ) || !matches!(self.fps, 30 | 60 | 90 | 120)
            || !(3..=150).contains(&self.mbps)
        {
            return Err(invalid(
                "请检查分辨率、帧率和码率。码率支持 3 到 150 Mbps。",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Pc {
    id: String,
    name: String,
    host: String,
    quality: Quality,
    apps: Vec<String>,
    selected: Option<String>,
    fetched_at: Option<i64>,
}

impl Pc {
    fn store_apps(&mut self, apps: Vec<String>) {
        self.selected = self
            .selected
            .take()
            .filter(|a| apps.contains(a))
            .or_else(|| {
                apps.iter()
                    .find(|a| a.eq_ignore_ascii_case("Desktop"))
                    .cloned()
            })
            .or_else(|| apps.first().cloned());
        self.apps = apps;
        self.fetched_at = Some(chrono::Utc::now().timestamp());
    }
    fn selected(&self) -> CoreResult<&str> {
        self.selected
            .as_deref()
            .ok_or_else(|| invalid("请先完成配对并读取电脑上的应用"))
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Library {
    pcs: Vec<Pc>,
    last: Option<String>,
}

impl Library {
    fn pc(&mut self, id: &str) -> CoreResult<&mut Pc> {
        self.pcs
            .iter_mut()
            .find(|pc| pc.id == id)
            .ok_or_else(|| invalid("这台电脑已经移除，请刷新后重试"))
    }

    fn save(&mut self, id: Option<String>, name: String, host: String) -> CoreResult<String> {
        let host = host.trim().to_owned();
        let name = name.trim().to_owned();
        validate_host(&host)?;
        validate_name(&name)?;
        if self
            .pcs
            .iter()
            .any(|p| p.host == host && Some(&p.id) != id.as_ref())
        {
            return Err(invalid("这台电脑已在列表中，请选择已有记录"));
        }
        if let Some(id) = id {
            let pc = self.pc(&id)?;
            if pc.host != host {
                pc.host = host;
                pc.apps.clear();
                pc.fetched_at = None;
                pc.selected = None;
            }
            pc.name = name;
            Ok(id)
        } else {
            if self.pcs.len() >= 32 {
                return Err(invalid("最多保存 32 台电脑，请先移除不用的记录"));
            }
            let id = uuid::Uuid::new_v4().to_string();
            self.pcs.push(Pc {
                id: id.clone(),
                name,
                host,
                quality: Quality::default(),
                apps: vec![],
                selected: None,
                fetched_at: None,
            });
            Ok(id)
        }
    }

    fn forget(&mut self, id: &str) -> CoreResult<()> {
        self.pc(id)?;
        self.pcs.retain(|pc| pc.id != id);
        if self.last.as_deref() == Some(id) {
            self.last = self.pcs.first().map(|pc| pc.id.clone());
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Sunshine,
    Apollo,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Inspect,
    Discover,
    Install,
    Check,
    Update,
    Repair,
    Open,
    Guide {
        source: Source,
    },
    Save {
        id: Option<String>,
        name: String,
        host: String,
    },
    Forget {
        id: String,
    },
    Pair {
        id: String,
    },
    Apps {
        id: String,
    },
    Configure {
        id: String,
        quality: Quality,
        app: Option<String>,
    },
    Stream {
        id: String,
    },
    Shortcut {
        id: String,
        account: String,
        app: String,
        remove: bool,
        restart: bool,
    },
}

#[derive(Serialize)]
pub struct Status {
    steam: shortcuts::Steam,
    client: client::Client,
    #[serde(flatten)]
    library: Library,
    found: Option<Vec<client::Found>>,
    update: Option<bool>,
    message: String,
}

pub fn run(db: &Database, request: Request) -> CoreResult<Status> {
    if !cfg!(target_os = "linux") {
        return Err(CoreError::UnsupportedPlatform(
            "请在 Steam Deck 桌面模式使用串流中心".into(),
        ));
    }
    let _guard = MANAGER
        .try_lock()
        .ok_or_else(|| invalid("上一个串流操作还没结束，请稍后再试"))?;
    let mut library: Library = db.get_kv(KEY)?;
    let mut client = client::inspect()?;
    let mut found = None;
    let mut update = None;
    let mut save = false;
    let message = match request {
        Request::Inspect => String::new(),
        Request::Discover => {
            let results = client::discover()?;
            let count = results.len();
            found = Some(results);
            if count == 0 {
                "未发现广播。请确认两端在同一局域网，也可以手动添加电脑。".into()
            } else {
                format!("发现 {count} 台电脑，请选择自己的设备")
            }
        }
        Request::Guide { source } => {
            let url = match source {
                Source::Sunshine => "https://github.com/SunshineStream/Sunshine/releases/latest",
                Source::Apollo => "https://github.com/ClassicOldSong/Apollo/releases/latest",
            };
            let mut cmd = host_command("xdg-open");
            cmd.arg(url);
            client::spawn(cmd)?;
            "已在浏览器打开项目发布页，请在 Windows 电脑上安装服务端".into()
        }
        Request::Install | Request::Repair | Request::Update => {
            let action = match request {
                Request::Install => {
                    client.install()?;
                    "安装"
                }
                Request::Repair => {
                    client.update(true)?;
                    "重新安装"
                }
                _ => {
                    client.update(false)?;
                    "更新"
                }
            };
            client = client::inspect()?;
            if client.scope.is_none() {
                return Err(invalid(
                    "未能找到安装后的 Moonlight 稳定版，请检查 Discover",
                ));
            }
            let _ = db.record_audit("streaming", action, "Moonlight", &client.version, 0, "ok");
            if client.version.is_empty() {
                format!("Moonlight 已{action}")
            } else {
                format!("Moonlight 已{action}，当前版本 {}", client.version)
            }
        }
        Request::Check => {
            let available = client.update_available()?;
            update = Some(available);
            if available {
                "Moonlight 有可用更新".into()
            } else {
                "当前软件源没有 Moonlight 更新".into()
            }
        }
        Request::Open => {
            client.open(&[])?;
            "已请求打开 Moonlight".into()
        }
        Request::Save { id, name, host } => {
            library.last = Some(library.save(id, name, host)?);
            save = true;
            "已保存电脑。已有 Moonlight 配对可直接读取应用。".into()
        }
        Request::Forget { id } => {
            library.forget(&id)?;
            save = true;
            "已移除本机记录。Moonlight 配对保持不变。".into()
        }
        Request::Pair { id } => {
            let pc = library.pc(&id)?;
            validate_host(&pc.host)?;
            client.open(&["pair".into(), pc.host.clone()])?;
            "请查看 Moonlight 窗口，把四位 PIN 输入 Windows 端。完成后回来点「读取应用」。".into()
        }
        Request::Apps { id } => {
            let pc = library.pc(&id)?;
            let apps = client.apps(&pc.host)?;
            let count = apps.len();
            pc.store_apps(apps);
            library.last = Some(id);
            save = true;
            if count == 0 {
                "电脑返回了空列表，请在 Windows 串流服务的 Applications 中添加桌面或游戏。".into()
            } else {
                format!("已从电脑读取 {count} 个应用")
            }
        }
        Request::Configure { id, quality, app } => {
            quality.validate()?;
            let pc = library.pc(&id)?;
            if let Some(name) = app {
                if !pc.apps.contains(&name) {
                    return Err(invalid("应用列表已变化，请重新选择"));
                }
                pc.selected = Some(name);
            }
            pc.quality = quality;
            library.last = Some(id);
            save = true;
            "已保存这台电脑的应用和画质".into()
        }
        Request::Shortcut {
            id,
            account,
            app,
            remove,
            restart,
        } => {
            let pc = library.pc(&id)?;
            let target = if remove {
                None
            } else {
                Some(client.require()?)
            };
            let result = shortcuts::change(pc, &account, &app, target, restart)?;
            let action = if remove {
                "remove_shortcut"
            } else {
                "sync_shortcut"
            };
            let _ = db.record_audit("streaming", action, "Moonlight", "Steam", 0, "ok");
            result
        }
        Request::Stream { id } => {
            let pc = library.pc(&id)?;
            client.open(&client::stream_args(pc, pc.selected()?)?)?;
            library.last = Some(id);
            save = true;
            "已交给 Moonlight 连接，连接结果请看串流窗口".into()
        }
    };
    if save {
        db.set_kv(KEY, &library)?;
    }
    Ok(Status {
        steam: shortcuts::inspect(&library.pcs, client.scope),
        client,
        library,
        found,
        update,
        message,
    })
}

#[cfg(test)]
mod tests;
