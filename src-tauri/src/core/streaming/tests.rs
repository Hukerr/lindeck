use super::*;

#[test]
fn remote_play_only_opens_valves_library_or_settings() {
    for (key, uri) in [
        ("library", "steam://open/games"),
        ("settings", "steam://open/settings"),
    ] {
        let page = serde_json::from_value::<SteamPage>(serde_json::json!(key)).unwrap();
        let cmd = page.command();
        assert_eq!(cmd.get_program(), "steam");
        assert!(cmd.get_args().eq([std::ffi::OsStr::new(uri)]));
    }
    for input in ["steam://run/123", "--reset", "install", "library; exit"] {
        assert!(serde_json::from_value::<SteamPage>(serde_json::json!(input)).is_err());
    }
}

#[test]
fn private_ipv4_only_and_no_command_or_url() {
    for input in [
        "127.0.0.1",
        "8.8.8.8",
        "172.32.0.9",
        "169.254.169.254",
        "--help",
        "10.0.0.1:443",
        "10.1.1.1;id",
        "http://10.1.2.3",
        "10.01.2.3",
    ] {
        assert!(validate_host(input).is_err(), "{input}");
    }
    for input in ["192.168.1.20", "172.16.0.44", "10.5.3.4"] {
        validate_host(input).unwrap();
    }
    assert!(validate_app("--quit-after").is_err());
    assert!(validate_name("Desk\nTop").is_err());
    assert!(
        serde_json::from_str::<Request>(r#"{"action":"pair","id":"abc","pin":"1234"}"#).is_err()
    );
}

#[test]
fn pc_list_is_local_isolated_and_follows_address_changes() {
    let mut lib = Library::default();
    let id = lib
        .save(None, "游戏电脑".into(), "192.168.1.2".into())
        .unwrap();
    let second = lib.save(None, "客厅".into(), "10.0.0.3".into()).unwrap();
    assert!(lib
        .save(None, "同一台".into(), "192.168.1.2".into())
        .is_err());
    let pc = lib.pc(&id).unwrap();
    pc.quality.fps = 90;
    pc.store_apps(vec!["Steam Big Picture".into(), "Desktop".into()]);
    assert_eq!(pc.selected().unwrap(), "Desktop");
    let mut stored: Library = serde_json::from_str(&serde_json::to_string(&lib).unwrap()).unwrap();
    assert_eq!(stored.pc(&second).unwrap().quality.fps, 60);
    stored
        .save(Some(id.clone()), "主机".into(), "192.168.1.2".into())
        .unwrap();
    assert_eq!(stored.pc(&id).unwrap().selected().unwrap(), "Desktop");
    stored
        .save(Some(id.clone()), "主机".into(), "192.168.1.24".into())
        .unwrap();
    let changed = stored.pc(&id).unwrap();
    assert!(changed.apps.is_empty() && changed.fetched_at.is_none() && changed.selected.is_none());
    assert_eq!(changed.quality.fps, 90);
    stored.last = Some(id.clone());
    stored.forget(&id).unwrap();
    assert_eq!(stored.last, Some(second));
}

#[test]
fn stream_argv_uses_one_app_and_kilobits_and_retains_session() {
    let mut lib = Library::default();
    let id = lib.save(None, "PC".into(), "192.168.1.2".into()).unwrap();
    let pc = lib.pc(&id).unwrap();
    pc.store_apps(vec!["Steam Big Picture".into()]);
    assert_eq!(
        client::stream_args(pc, pc.selected().unwrap()).unwrap(),
        [
            "stream",
            "192.168.1.2",
            "Steam Big Picture",
            "--resolution",
            "1280x800",
            "--fps",
            "60",
            "--bitrate",
            "15000",
            "--no-quit-after"
        ]
    );
    assert!(client::stream_args(pc, "Desktop").is_err());
    pc.store_apps(vec!["Desktop".into(), "Steam Big Picture".into()]);
    assert_eq!(pc.selected().unwrap(), "Steam Big Picture");
    pc.store_apps(vec!["Desktop".into()]);
    assert_eq!(pc.selected().unwrap(), "Desktop");
    pc.quality.mbps = 0;
    assert!(client::stream_args(pc, "Desktop").is_err());
    pc.quality = Quality::default();
    pc.quality.resolution = "1280x800 --quit-after".into();
    assert!(client::stream_args(pc, "Desktop").is_err());
    pc.store_apps(vec![]);
    assert!(pc.selected().is_err());
}
