//! Steam starts the Flatpak directly. No running LinDeck process or exported credentials.
use super::{client, invalid, validate_app, Pc};
use crate::core::env::{is_gamescope_session, resolve_home_dir};
use crate::core::error::CoreResult;
use crate::core::steam_vdf::{
    compute_shortcut_appid, discover_steam_accounts, find_primary_steam_root, is_steam_running,
    relaunch_steam_silent, remove_shortcut_in_doc, shutdown_steam_gracefully,
    upsert_shortcut_in_doc, ShortcutFile, SteamAccountInfo, SteamShortcutEntry,
    UpsertShortcutParams,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Serialize)]
pub(super) struct Steam {
    running: bool,
    gamescope: bool,
    accounts: Vec<Account>,
}

#[derive(Serialize)]
struct Account {
    id: String,
    name: String,
    links: Vec<Link>,
    readable: bool,
}

#[derive(Serialize)]
struct Link {
    pc: String,
    app: String,
    title: String,
    current: bool,
}

fn accounts(home: &Path) -> Vec<SteamAccountInfo> {
    find_primary_steam_root(home)
        .map(|root| discover_steam_accounts(&root))
        .unwrap_or_default()
}

pub(super) fn inspect(pcs: &[Pc], scope: Option<&str>) -> Steam {
    let home = resolve_home_dir();
    let accounts = accounts(&home)
        .into_iter()
        .map(|account| {
            let file = ShortcutFile::load(&account);
            let mut links = Vec::new();
            if let Ok(file) = &file {
                for entry in &file.entries {
                    if let Some((id, app)) = owned(entry) {
                        if let Some(pc) = pcs.iter().find(|p| p.id == id) {
                            links.push(Link {
                                pc: id.to_owned(),
                                app: app.to_owned(),
                                title: entry.app_name.clone(),
                                current: scope.is_some_and(|scope| {
                                    options(pc, app, scope)
                                        .is_ok_and(|args| args == entry.launch_options)
                                }),
                            });
                        }
                    }
                }
            }
            Account {
                id: account.account_id,
                name: account.persona_name,
                links,
                readable: file.is_ok(),
            }
        })
        .collect();
    Steam {
        accounts,
        running: is_steam_running(&home),
        gamescope: is_gamescope_session(),
    }
}

const PREFIX: &str = "run --branch=stable --env=LINDECK_STREAM=";
const TAG: &str = "LinDeck PC";

// Steam interprets LaunchOptions as a command line (including %command%).
// Keep the application in one quoted argument. Never pass shell expansions,
// substitutions or Steam placeholders through this text field.
fn options(pc: &Pc, app: &str, scope: &str) -> CoreResult<String> {
    if !matches!(scope, "--user" | "--system") {
        return Err(invalid("请重新检查 Moonlight 安装位置"));
    }
    let mut args = client::stream_args(pc, app)?;
    if uuid::Uuid::parse_str(&pc.id).is_err() || app.contains(['"', '\\', '$', '`', '%']) {
        return Err(invalid(
            "应用名含 Steam 启动项特殊字符。可直接串流，或在电脑端改名后再加入游戏库。",
        ));
    }
    args[2] = format!("\"{app}\"");
    let payload = format!("{scope} {} {}", client::APP, args.join(" "));
    Ok(format!(
        "{PREFIX}{}.{} {payload}",
        pc.id,
        stamp(&pc.id, &payload)
    ))
}

// A short change detector, not an authentication credential. If the user edits
// LaunchOptions or retargets the entry, leave it alone.
fn stamp(id: &str, payload: &str) -> String {
    format!("{:x}", Sha256::digest(format!("{id} {payload}").as_bytes()))[..16].to_owned()
}

fn owned(entry: &SteamShortcutEntry) -> Option<(&str, &str)> {
    if entry.exe_unquoted != client::FLATPAK || !entry.tags.iter().any(|t| t == TAG) {
        return None;
    }
    let (marker, payload) = entry.launch_options.strip_prefix(PREFIX)?.split_once(' ')?;
    let (id, hash) = marker.split_once('.')?;
    let (scope, command) = payload.split_once(' ')?;
    if uuid::Uuid::parse_str(id).is_err()
        || stamp(id, payload) != hash
        || !matches!(scope, "--user" | "--system")
        || !command.starts_with(&format!("{} stream ", client::APP))
    {
        return None;
    }
    let app = payload.split('"').nth(1)?;
    validate_app(app).ok()?;
    Some((id, app))
}

// None removes an existing link even if Moonlight was already uninstalled.
fn edit(file: &mut ShortcutFile, pc: &Pc, app: &str, target: Option<&str>) -> CoreResult<String> {
    validate_app(app)?;
    let mut matches = file
        .entries
        .iter()
        .filter(|e| owned(e) == Some((pc.id.as_str(), app)));
    let existing = matches.next();
    let title = format!("{} · {}", pc.name, app);
    let appid = existing
        .map(|e| e.appid_u32)
        .unwrap_or_else(|| compute_shortcut_appid(client::FLATPAK, &title));
    let count = file.entries.iter().filter(|e| e.appid_u32 == appid).count();
    if matches.next().is_some() || count != usize::from(existing.is_some()) {
        return Err(invalid(
            "Steam 中存在冲突或重复的快捷方式，请先核对游戏库。没有修改文件。",
        ));
    }
    let Some(scope) = target else {
        let linked = existing.ok_or_else(|| invalid("未找到可安全移除的串流入口，请刷新游戏库"))?;
        if !remove_shortcut_in_doc(&mut file.doc, linked.appid_u32) {
            return Err(invalid("未找到串流入口"));
        }
        return Ok(format!("已移除「{}」", linked.app_name));
    };
    if existing.is_none()
        && file
            .entries
            .iter()
            .any(|e| e.app_name.eq_ignore_ascii_case(&title))
    {
        return Err(invalid("游戏库已有同名条目，请换一个电脑名称"));
    }
    let title = existing.map(|e| e.app_name.clone()).unwrap_or(title);
    upsert_shortcut_in_doc(
        &mut file.doc,
        &UpsertShortcutParams {
            existing_appid_u32: Some(appid),
            app_name: title.clone(),
            exe: client::FLATPAK.into(),
            start_dir: "/usr/bin".into(),
            launch_options: Some(options(pc, app, scope)?),
            allow_overlay: existing.map_or(true, |e| e.allow_overlay),
            allow_desktop_config: existing.map_or(true, |e| e.allow_desktop_config),
            tags: vec!["LinDeck".into(), TAG.into()],
            ..Default::default()
        },
    )?;
    Ok(format!(
        "已写入「{title}」，可从游戏模式的非 Steam 游戏启动"
    ))
}

pub(super) fn change(
    pc: &Pc,
    account_id: &str,
    app: &str,
    target: Option<&str>,
    restart: bool,
) -> CoreResult<String> {
    let home = resolve_home_dir();
    if is_gamescope_session() {
        return Err(invalid("请切到桌面模式再管理 Steam 串流入口"));
    }
    let _guard = crate::core::steam_vdf::SHORTCUT_EDIT.lock();
    let prepare = || {
        let account = accounts(&home)
            .into_iter()
            .find(|a| a.account_id == account_id)
            .ok_or_else(|| invalid("Steam 账号已变化，请刷新并重新选择"))?;
        let mut file = ShortcutFile::load(&account)?;
        let message = edit(&mut file, pc, app, target)?;
        Ok::<_, crate::core::error::CoreError>((file, message))
    };
    let before = prepare()?;
    if !restart && is_steam_running(&home) {
        return Err(invalid("请先完全退出 Steam，或确认由 LinDeck 重启 Steam"));
    }
    let stopped = restart && shutdown_steam_gracefully(&home, 10_000)?;
    let result = (|| {
        // Steam writes its own copy on exit. Revalidate the account, ownership,
        // AppID uniqueness and bytes of the actual document we will commit.
        let (file, message) = if stopped { prepare()? } else { before };
        if is_steam_running(&home) {
            return Err(invalid("Steam 仍在运行，为防止配置覆盖，已停止写入"));
        }
        file.save()?;
        Ok(message)
    })();
    if stopped && relaunch_steam_silent().is_err() {
        return result.map(|msg| format!("{msg}。请手动重新启动 Steam。"));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::steam_vdf::BinaryVdfValue;
    use std::fs;

    #[test]
    fn only_updates_own_steam_links_backs_up_and_removes_one_game() {
        let root = std::env::temp_dir().join(format!("lindeck-{}", uuid::Uuid::new_v4()));
        let account = SteamAccountInfo {
            shortcuts_vdf_path: root
                .join("userdata/10/config/shortcuts.vdf")
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        };
        let mut pc = Pc {
            id: uuid::Uuid::new_v4().to_string(),
            name: "家里的电脑".into(),
            host: "192.168.1.7".into(),
            quality: Default::default(),
            apps: vec!["Desktop".into(), "Steam Big Picture".into()],
            selected: None,
            fetched_at: None,
        };
        let read = || ShortcutFile::load(&account).unwrap();
        let mut f = read();
        edit(&mut f, &pc, "Desktop", Some("--user")).unwrap();
        f.save().unwrap();
        let mut f = read();
        let first = f.entries[0].clone();
        assert_eq!(owned(&first), Some((pc.id.as_str(), "Desktop")));
        assert_eq!(first.exe_unquoted, "/usr/bin/flatpak");
        assert!(first
            .launch_options
            .contains(" --user com.moonlight_stream.Moonlight "));
        let previous = fs::read(&f.path).unwrap();
        edit(&mut f, &pc, "Steam Big Picture", Some("--user")).unwrap();
        f.save().unwrap();
        assert_eq!(
            fs::read(f.path.with_file_name("shortcuts.vdf.lindeck.bak")).unwrap(),
            previous
        );
        pc.quality.fps = 90;
        let mut f = read();
        edit(&mut f, &pc, "Desktop", Some("--system")).unwrap();
        f.save().unwrap();
        let mut f = read();
        assert_eq!(f.entries.len(), 2);
        assert_eq!(f.entries[0].appid_u32, first.appid_u32);
        assert!(f.entries[0].launch_options.contains("--fps 90"));
        assert!(f.entries[0]
            .launch_options
            .contains(" --system com.moonlight_stream.Moonlight "));
        assert!(f.entries[1]
            .launch_options
            .contains("\"Steam Big Picture\""));
        let saved = f.entries[0].clone();
        for change in 0..3 {
            f.entries[0] = saved.clone();
            match change {
                0 => f.entries[0].tags.clear(),
                1 => f.entries[0].exe_unquoted = "/usr/bin/other".into(),
                _ => f.entries[0].launch_options.push_str(" --hdr"),
            }
            assert!(edit(&mut f, &pc, "Desktop", None).is_err());
            assert!(edit(&mut f, &pc, "Desktop", Some("--system")).is_err());
        }
        let mut dup = read();
        let BinaryVdfValue::Map(slots) = &mut dup.doc[0].1 else {
            panic!()
        };
        slots.push(("2".into(), slots[0].1.clone()));
        dup.save().unwrap();
        let mut f = read();
        assert!(edit(&mut f, &pc, "Desktop", None).is_err());
        let BinaryVdfValue::Map(slots) = &mut f.doc[0].1 else {
            panic!()
        };
        slots.pop();
        f.save().unwrap();
        let stale = read();
        let mut f = read();
        pc.apps.clear();
        edit(&mut f, &pc, "Desktop", None).unwrap();
        f.save().unwrap();
        let f = read();
        assert_eq!(f.entries.len(), 1);
        assert_eq!(
            owned(&f.entries[0]),
            Some((pc.id.as_str(), "Steam Big Picture"))
        );
        assert!(stale.save().is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn steam_metacharacters_never_enter_launch_options() {
        let mut pc = Pc {
            id: uuid::Uuid::new_v4().to_string(),
            name: "主机".into(),
            host: "10.0.0.8".into(),
            quality: Default::default(),
            apps: vec![],
            selected: None,
            fetched_at: None,
        };
        for name in [
            "%command%",
            "$(echo test)",
            "app\"; sleep 1;",
            "bad\\",
            "`test`",
        ] {
            pc.apps.push(name.into());
            assert!(options(&pc, name, "--user").is_err());
        }
    }
}
