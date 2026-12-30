use super::*;
use serde_json::json;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("lindeck-mako-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn put(&self, path: &str, data: &str) {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap();
    }

    fn pair(&self) -> Saved {
        self.put(
            "homebrew/plugins/Mako/plugin.json",
            &json!({"name": NAME}).to_string(),
        );
        self.put(
            "homebrew/plugins/Mako/package.json",
            &json!({
                "name": "mako-plugin", "version": "5.9.0",
                "remote_binary": [{"version": "5.9.0", "sha256hash": "renderer"}]
            })
            .to_string(),
        );
        self.put(
            ".local/share/mako-render/active-renderer.json",
            r#"{"version":"5.9.0","owner":"decky","sha256hash":"renderer"}"#,
        );
        for file in [
            "homebrew/plugins/Mako/main.py",
            "homebrew/plugins/Mako/dist/index.js",
            ".local/bin/mako-run",
            ".local/share/mako-render/lib/libmako-render.so",
            ".local/share/vulkan/implicit_layer.d/VkLayer_MAKO_render.json",
        ] {
            self.put(file, "installed");
        }
        Saved {
            current: Some(baseline()),
            install_id: install_id(&self.0),
            newest: Some(Release {
                version: "5.10.0".into(),
                ..baseline()
            }),
            ..Saved::default()
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn published(version: &str) -> Value {
    json!({
        "schema":1, "tag":format!("plugin-v{version}"), "version":version,
        "file":format!("MAKO-Decky-v{version}.zip"), "size":baseline().size, "sha256":baseline().sha256,
    })
}

#[test]
fn domestic_index_is_used_without_contacting_github() {
    let mut calls = vec![];
    let got = fetch_index(None, |source, url| {
        calls.push(source);
        assert_eq!(
            url,
            "https://gitcode.com/alltogether/lindeck/releases/download/mako-decky/mako.json"
        );
        Some(published("5.9.0").to_string())
    });
    assert_eq!(got.unwrap(), (baseline(), Mirror::GitCode));
    assert_eq!(calls, [Mirror::GitCode]);
}

#[test]
fn index_falls_back_on_missing_stale_or_invalid_domestic_metadata() {
    let known = Release {
        version: "5.10.0".into(),
        ..baseline()
    };
    for failure in [
        None,
        Some("not json".into()),
        Some(published("5.9.0").to_string()),
    ] {
        let mut calls = vec![];
        let got = fetch_index(Some(&known), |source, url| {
            calls.push(source);
            if source == Mirror::GitCode {
                return failure.clone();
            }
            assert_eq!(
                url,
                "https://github.com/Hukerr/lindeck/releases/download/mako-decky/mako.json"
            );
            Some(published("5.10.0").to_string())
        });
        assert_eq!(got.unwrap(), (known.clone(), Mirror::GitHub));
        assert_eq!(calls, MIRRORS);
    }
    assert!(fetch_index(Some(&known), |_, _| Some(published("5.9.0").to_string())).is_err());
}

#[test]
fn index_refuses_redirects_wrong_assets_and_previews() {
    for (key, value) in [
        ("schema", json!(2)),
        ("tag", json!("render-v5.9.0")),
        ("file", json!("../MAKO.zip")),
        ("url", json!("https://other.invalid/plugin.zip")),
        ("sha256", json!("a".repeat(63))),
        ("size", json!(MAX_ZIP + 1)),
        ("size", json!(0)),
    ] {
        let mut bad = published("5.9.0");
        bad[key] = value;
        assert_eq!(parse_index(&bad.to_string()), None);
    }
    for version in ["5.8.0", "5.10.0-rc.1", "5.10.0+build", "../latest"] {
        assert_eq!(parse_index(&published(version).to_string()), None);
    }
    assert!(Release {
        sha256: "../invalid".into(),
        ..baseline()
    }
    .cache()
    .is_err());
}

fn example_release() -> Release {
    Release {
        size: 6,
        sha256: "b231dd3e75df3a180fb14be2a82414aa60c8201e7acc8de310415b4f28a74d01".into(),
        ..baseline()
    }
}

#[test]
fn zip_uses_the_domestic_mirror_first_and_verifies_each_download() {
    let h = Home::new();
    let rel = example_release();
    for domestic in ["PKdemo", "PKfake", "partial", "timeout"] {
        let file = h.0.join(domestic);
        let mut calls = vec![];
        let source = download_verified(&rel, &file, |source, url, tmp| {
            calls.push(source);
            assert!(!tmp.exists());
            if source == Mirror::GitCode {
                assert_eq!(url, "https://gitcode.com/alltogether/lindeck/releases/download/mako-decky/MAKO-Decky-v5.9.0.zip");
                fs::write(tmp, domestic)?;
                if domestic == "timeout" {
                    return Err(CoreError::CommandFailed("timeout".into()));
                }
            } else {
                assert_eq!(url, "https://github.com/Hukerr/lindeck/releases/download/mako-decky/MAKO-Decky-v5.9.0.zip");
                fs::write(tmp, "PKdemo")?;
            }
            Ok(())
        }).unwrap();
        assert_eq!(fs::read(file).unwrap(), b"PKdemo");
        if domestic == "PKdemo" {
            assert_eq!(calls, [Mirror::GitCode]);
            assert_eq!(source, "GitCode");
        } else {
            assert_eq!(calls, MIRRORS);
            assert_eq!(source, "GitHub");
        }
    }
}

#[test]
fn a_broken_pair_of_mirrors_never_leaves_a_partial_package() {
    let h = Home::new();
    let tmp = h.0.join("partial.zip");
    let mut calls = vec![];
    assert!(
        download_verified(&example_release(), &tmp, |source, _, file| {
            calls.push(source);
            fs::write(file, "PKfake")?;
            Ok(())
        })
        .is_err()
    );
    assert_eq!(calls, MIRRORS);
    assert!(!tmp.exists());
}

#[test]
fn local_downloads_require_the_published_bytes() {
    let h = Home::new();
    let rel = example_release();
    h.put("Downloads/MAKO-Decky-v5.9.0.zip", "PKfake");
    assert!(local_zip(&h.0, &rel).is_none());
    h.put("下载/MAKO-Decky-v5.9.0.zip", "PKdemo");
    assert_eq!(
        local_zip(&h.0, &rel),
        Some(h.0.join("下载/MAKO-Decky-v5.9.0.zip"))
    );
}

#[test]
fn daily_refresh_and_retry_are_separate_and_never_auto_install_a_missing_panel() {
    assert!(due(10, 0, DAY));
    assert!(!due(10 + DAY - 1, 10, DAY));
    assert!(due(10 + DAY, 10, DAY));
    assert!(due(9, 10, DAY));
    let h = Home::new();
    let mut s = Saved::default();
    assert!(!process(&h.0, &mut s, &Request::Tick, DAY * 2).unwrap());
    assert_eq!(s.last_attempt, 0);
    s = h.pair();
    s.last_attempt = DAY;
    assert!(!process(&h.0, &mut s, &Request::Tick, DAY + 3599).unwrap());
    process(
        &h.0,
        &mut s,
        &Request::Preferences {
            auto_check: false,
            auto_install: true,
        },
        DAY,
    )
    .unwrap();
    assert!(!s.auto_install);
    assert!(!process(&h.0, &mut s, &Request::Tick, DAY * 3).unwrap());
    assert_eq!(s.last_attempt, DAY);
}

#[test]
fn only_update_a_matched_enabled_managed_pair() {
    let h = Home::new();
    let mut s = h.pair();
    let status = inspect(&h.0, &s);
    assert!(status.managed && status.renderer_ready && status.update && should_auto(&status));
    s.auto_install = false;
    assert!(!should_auto(&inspect(&h.0, &s)));
    s.auto_install = true;
    h.put(
        "homebrew/settings/loader.json",
        &json!({"disabled_plugins":[NAME]}).to_string(),
    );
    let off = inspect(&h.0, &s);
    assert!(!off.enabled && !should_auto(&off));
    h.put("homebrew/settings/loader.json", "{}");
    h.put("homebrew/plugins_disabled/.lindeck-safemode.json", "{}");
    assert!(!should_auto(&inspect(&h.0, &s)));
}

#[test]
fn manual_installations_and_replacements_must_be_adopted() {
    let h = Home::new();
    let mut s = h.pair();
    assert!(inspect(&h.0, &s).managed);
    let path = "homebrew/plugins/Mako/package.json";
    let original = h.0.join(path);
    let moved = h.0.join("former-package");
    fs::rename(&original, &moved).unwrap();
    fs::copy(moved, &original).unwrap();
    // Windows copies preserve the last-write timestamp and expose no Unix inode.
    #[cfg(not(unix))]
    fs::OpenOptions::new()
        .write(true)
        .open(&original)
        .unwrap()
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    let status = inspect(&h.0, &s);
    assert!(status.enabled && !status.managed && !should_auto(&status));
    assert!(apply(&h.0, &mut s, &Request::Install).is_err());
    assert!(apply(&h.0, &mut s, &Request::Remove).is_err());
    h.put(
        "homebrew/plugins/renamed/plugin.json",
        &json!({"name":NAME}).to_string(),
    );
    assert!(inspect(&h.0, &s).blocked.is_some());
}

#[test]
fn protect_standalone_and_mismatched_renderer_files() {
    let h = Home::new();
    let s = h.pair();
    h.put(
        ".local/share/mako-render/active-renderer.json",
        r#"{"version":"5.9.0","owner":"decky","sha256hash":"changed"}"#,
    );
    let mismatched = inspect(&h.0, &s);
    assert!(!mismatched.renderer_ready && !should_auto(&mismatched));
    h.put(".local/lib/libmako-render.so", "standalone");
    h.put(
        ".local/share/mako-render/active-renderer.json",
        r#"{"version":"5.9.0","owner":"standalone","sha256hash":"renderer"}"#,
    );
    let shared = inspect(&h.0, &s);
    assert!(shared.standalone && shared.renderer_ready && !should_auto(&shared));
}

#[test]
fn incomplete_panel_stays_repairable_without_automatic_replacement() {
    let h = Home::new();
    let s = h.pair();
    for name in ["main.py", "dist/index.js"] {
        let path = format!("homebrew/plugins/Mako/{name}");
        fs::remove_file(h.0.join(&path)).unwrap();
        let broken = inspect(&h.0, &s);
        assert!(broken.managed && !broken.panel_ready && !should_auto(&broken));
        h.put(&path, "repaired");
        assert!(should_auto(&inspect(&h.0, &s)));
    }
}

#[test]
fn archive_hash_must_not_mask_a_different_payload_or_missing_owner() {
    let h = Home::new();
    let s = h.pair();
    let path = "homebrew/plugins/Mako/package.json";
    let mut package = json(&h.0.join(path));
    package["remote_binary"][0]["payload_sha256hash"] = json!("a".repeat(64));
    h.put(path, &package.to_string());
    let state = ".local/share/mako-render/active-renderer.json";
    let mut active = json(&h.0.join(state));
    active["payload_sha256hash"] = json!("b".repeat(64));
    h.put(state, &active.to_string());
    assert!(!inspect(&h.0, &s).renderer_ready);

    let s = h.pair();
    h.put(state, r#"{"version":"5.9.0","sha256hash":"renderer"}"#);
    assert!(!inspect(&h.0, &s).renderer_ready);
    let s = h.pair();
    h.put(".local/share/mako-render/lib/libmako-render.so", "");
    assert!(!inspect(&h.0, &s).renderer_ready);
}

#[cfg(target_os = "linux")]
#[test]
fn native_payload_damage_invalidates_readiness_and_blocks_automatic_updates() {
    use std::os::unix::fs::PermissionsExt;

    let h = Home::new();
    let mut s = h.pair();
    let root = h.0.join("homebrew/plugins/Mako");
    let dir = h.0.join(".local/share/mako-render");
    let archive = root.join("bin/renderer.tar.xz");
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    let launcher = h.0.join(".local/bin/mako-run");
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).unwrap();
    let files = [
        "lib/libmako-render.so",
        "lib32/libmako-render.so",
        "lib/libmako-render-scaling.so",
        "lib/mako-fg/mako-fg-host",
    ];
    for file in files {
        h.put(&format!(".local/share/mako-render/{file}"), "original");
    }
    fs::set_permissions(dir.join(files[3]), fs::Permissions::from_mode(0o755)).unwrap();
    for (name, lib) in [("", files[0]), (".x86", files[1])] {
        let layer = json!({"layer":{"library_path":dir.join(lib)}}).to_string();
        for prefix in ["", "mako-render/"] {
            h.put(
                &format!(
                    ".local/share/{prefix}vulkan/implicit_layer.d/VkLayer_MAKO_render{name}.json"
                ),
                &layer,
            );
        }
    }
    let output = std::process::Command::new("/usr/bin/python3")
        .args([
            "-I",
            "-B",
            "-c",
            r#"
import hashlib, io, sys, tarfile
sha = hashlib.sha256(b'original').hexdigest()
data = ''.join(f'{sha}  {p}\n' for p in sys.argv[2:]).encode()
with tarfile.open(sys.argv[1], 'w:xz') as tar:
    info = tarfile.TarInfo('./MAKO-Renderer-install-manifest.txt')
    info.size = len(data)
    tar.addfile(info, io.BytesIO(data))
print(hashlib.sha256(data).hexdigest())
"#,
        ])
        .arg(&archive)
        .args(files)
        .output()
        .unwrap();
    assert!(output.status.success());
    let digest = String::from_utf8(output.stdout).unwrap();
    let mut pkg = json(&root.join("package.json"));
    let binary = &mut pkg["remote_binary"][0];
    binary["name"] = json!("renderer.tar.xz");
    binary["payload_sha256hash"] = json!(digest.trim());
    h.put("homebrew/plugins/Mako/package.json", &pkg.to_string());
    s.install_id = install_id(&h.0);
    let state = ".local/share/mako-render/active-renderer.json";
    let mut active = json(&h.0.join(state));
    active["payload_sha256hash"] = json!(digest.trim());
    h.put(state, &active.to_string());
    assert!(should_auto(&inspect(&h.0, &s)));
    for file in files {
        let path = dir.join(file);
        let saved = path.with_extension("before");
        fs::rename(&path, &saved).unwrap();
        fs::write(&path, b"modified").unwrap();
        let damaged = inspect(&h.0, &s);
        assert!(damaged.managed && !damaged.renderer_ready && !should_auto(&damaged));
        fs::rename(saved, path).unwrap();
        assert!(should_auto(&inspect(&h.0, &s)));
    }
    fs::remove_file(&archive).unwrap();
    assert!(!inspect(&h.0, &s).renderer_ready);
}

#[test]
fn detect_steam_games_without_treating_the_steam_client_as_a_game() {
    assert!(in_game(b"HOME=/home/deck\0SteamGameId=123\0"));
    assert!(in_game(b"SteamAppId=4294967295\0"));
    assert!(in_game(b"STEAM_COMPAT_APP_ID=13"));
    assert!(!in_game(b"SteamGameId=0\0SteamAppId=\0NOTSteamAppId=9\0"));
    assert!(!in_game(b"SteamGameId=not-a-number"));
}

#[test]
fn successful_update_repair_and_rollback_keep_the_correct_previous_pair() {
    let h = Home::new();
    let mut s = h.pair();
    let old = s.current.clone();
    let next = s.newest.clone().unwrap();
    let success = |_: &Release, replaced: &mut bool| {
        *replaced = true;
        Ok(String::new())
    };
    install_pair(&h.0, &mut s, old.clone(), next.clone(), false, success).unwrap();
    assert_eq!(s.current.as_ref(), Some(&next));
    assert_eq!(s.previous, old);
    install_pair(
        &h.0,
        &mut s,
        Some(next.clone()),
        next.clone(),
        false,
        success,
    )
    .unwrap();
    assert_eq!(s.previous, old);
    install_pair(
        &h.0,
        &mut s,
        Some(next.clone()),
        old.clone().unwrap(),
        true,
        success,
    )
    .unwrap();
    assert_eq!(s.previous, Some(next));
    assert_eq!(s.current, old);
    assert!(!s.auto_install && s.auto_check);
}

#[test]
fn cancellation_leaves_the_current_pair_alone_and_partial_failure_restores_once() {
    let h = Home::new();
    let mut s = h.pair();
    let old = s.current.clone();
    let next = s.newest.clone().unwrap();
    let before = s.clone();
    let result = install_pair(&h.0, &mut s, old.clone(), next.clone(), false, |_, _| {
        Err(CoreError::CommandFailed("cancelled".into()))
    });
    assert!(result.is_err());
    assert_eq!(s, before);
    let mut attempted = Vec::new();
    let result = install_pair(&h.0, &mut s, old.clone(), next, false, |r, changed| {
        attempted.push(r.version.clone());
        *changed = true;
        if r.version == "5.9.0" {
            Ok(String::new())
        } else {
            Err(CoreError::CommandFailed("failed after replacement".into()))
        }
    });
    assert!(result.unwrap_err().to_string().contains("已恢复上一版"));
    assert_eq!(attempted, ["5.10.0", "5.9.0"]);
    assert_eq!(s.current, old);
    assert!(!s.auto_install && inspect(&h.0, &s).managed);
}
