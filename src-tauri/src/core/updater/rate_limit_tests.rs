use super::*;
use crate::core::db::Database;
use std::{cell::Cell, fs};
use uuid::Uuid;

const GC: UpdateSourceKind = UpdateSourceKind::GitCode;
const GH: UpdateSourceKind = UpdateSourceKind::GitHub;
const REPO: &str = DEFAULT_GITCODE_OWNER_REPO;
const FILE: &str = "LinDeck-1.2.3-x86_64.AppImage";
const MIRROR: &str = "https://gitcode.com/alltogether/lindeck/releases/download/v1.2.3/LinDeck-1.2.3-x86_64.AppImage";
const ORIGIN: &str =
    "https://github.com/Hukerr/lindeck/releases/download/v1.2.3/LinDeck-1.2.3-x86_64.AppImage";
const SUMS: &str = "https://github.com/Hukerr/lindeck/releases/download/v1.2.3/SHA256SUMS.txt";

fn github(digest: &str) -> SourceProbeResult {
    let data = serde_json::json!({
        "tag_name":"v1.2.3", "body":"Release notes",
        "assets":[
            {"name":"SHA256SUMS.txt", "browser_download_url":SUMS, "digest":format!("sha256:{}", "e".repeat(64))},
            {"name":FILE,"browser_download_url":ORIGIN,"digest":format!("sha256:{digest}")}
        ]
    });
    parse_release_json(GH, &data.to_string(), 40)
}

fn limited(now: DateTime<Utc>) -> SourceProbeResult {
    raw_probe_error(
        GC,
        &RawProbeResponse {
            retry_at: Some(now + Duration::minutes(15)),
            http_code: Some(429),
            body: "sensitive response".into(),
            ..Default::default()
        },
    )
}

#[test]
fn detects_429_in_headers_or_json_and_uses_final_retry_after() {
    let now = DateTime::parse_from_rfc3339("2026-01-01T12:30:00Z")
        .unwrap()
        .to_utc();
    let headers = "HTTP/1.1 200 Connection established\r\nRetry-After: 5\r\n\r\nHTTP/1.1 429 Too Many Requests\r\nrEtRy-AfTeR: 90\r\n\r\nbusy";
    assert_eq!(
        probe_body(headers, Some(429), now),
        ("busy", Some(now + Duration::seconds(90)))
    );
    let dated =
        "HTTP/1.1 429 Too Many Requests\r\nRetry-After: Thu, 01 Jan 2026 12:35:00 GMT\r\n\r\n";
    assert_eq!(
        probe_body(dated, Some(429), now).1,
        Some(now + Duration::minutes(5))
    );
    for payload in [r#"{"error_code":429}"#, r#"{"error_code":"429"}"#] {
        assert_eq!(
            probe_body(payload, Some(200), now).1,
            Some(now + Duration::minutes(15))
        );
    }
    assert_eq!(
        probe_body("HTTP/1.1 200 OK\r\n\r\n{}", Some(200), now),
        ("{}", None)
    );
    assert_eq!(
        probe_body("HTTP/1.1 429\nRetry-After: 999999\n\n", Some(429), now).1,
        Some(now + Duration::days(1))
    );
}

#[test]
fn stops_on_429_from_latest_or_release_list() {
    let until = Utc::now() + Duration::minutes(10);
    for fallback in [false, true] {
        let calls = Cell::new(0);
        let result = probe_releases(
            GC,
            "latest",
            "https://api.gitcode.com/releases?per_page=10",
            |url| {
                calls.set(calls.get() + 1);
                if url == "latest" && fallback {
                    return RawProbeResponse {
                        http_code: Some(404),
                        ..Default::default()
                    };
                }
                RawProbeResponse {
                    retry_at: Some(until),
                    http_code: Some(429),
                    ..Default::default()
                }
            },
        );
        assert_eq!(calls.get(), if fallback { 2 } else { 1 });
        assert_eq!(result.retry_at, Some(until));
        assert!(!result.ok);
    }
}

#[test]
fn reloads_wait_and_success_from_sqlite_with_independent_expirations() {
    let now = Utc::now();
    let db = Database::open(Path::new(":memory:")).unwrap();
    let mut cache = UpdateProbeCache::default();
    cache.probe_both(
        REPO,
        false,
        now,
        || limited(now),
        || github(&"a".repeat(64)),
    );
    assert!(!serde_json::to_string(&cache)
        .unwrap()
        .contains("sensitive response"));
    db.set_kv(UpdateProbeCache::KEY, &cache).unwrap();
    let mut saved: UpdateProbeCache = db.get_kv(UpdateProbeCache::KEY).unwrap();
    let unexpected = || panic!("unexpected request");
    let (gc, gh) = saved.probe_both(
        REPO,
        false,
        now + Duration::seconds(119),
        unexpected,
        unexpected,
    );
    assert_eq!((gc.cached_at, gh.cached_at), (Some(now), Some(now)));
    assert_eq!(
        saved.github_release().unwrap().appimage_sha256,
        Some("a".repeat(64))
    );
    let (gc, gh) = saved.probe_both(REPO, false, now + Duration::minutes(2), unexpected, || {
        github("")
    });
    assert_eq!(gc.retry_at, Some(now + Duration::minutes(15)));
    assert!(gh.ok && gh.cached_at.is_none());
    let (gc, _) = saved.probe_both(
        REPO,
        false,
        now + Duration::minutes(15),
        || SourceProbeResult {
            source: "gitcode".into(),
            ..Default::default()
        },
        || github(""),
    );
    assert_eq!(gc.source, "gitcode");
    assert!(gc.retry_at.is_none());
}

#[test]
fn scopes_gitcode_cache_and_omits_private_releases_and_signed_urls() {
    let now = Utc::now();
    let mut cache = UpdateProbeCache::default();
    cache.probe_both(REPO, false, now, || limited(now), || github(""));
    let mut private = github("");
    private.source = "gitcode".into();
    private.release_notes = "private notes".into();
    let (gc, gh) = cache.probe_both("custom/repo", false, now, || limited(now), || github(""));
    assert!(gc.cached_at.is_none() && gh.cached_at.is_some());
    let (gc, _) = cache.probe_both("custom/repo", true, now, || private.clone(), || github(""));
    assert!(gc.ok);
    assert!(!serde_json::to_string(&cache)
        .unwrap()
        .contains("private notes"));
    private.appimage_url = Some(format!("{MIRROR}?signature=temporary"));
    cache.probe_both(REPO, false, now, || private, || github(""));
    assert!(!serde_json::to_string(&cache).unwrap().contains("signature"));
}

fn choose(
    repo: &str,
    pref: &str,
    gc: SourceProbeResult,
    gh: SourceProbeResult,
) -> UpdateCheckReport {
    let mut report = select_best_source(
        "1.0.0",
        pref,
        Default::default(),
        gc,
        gh,
        &UpdatePrefsState {
            skipped_version: Some("1.2.3".into()),
            ..Default::default()
        },
        Utc::now(),
    );
    direct::prefer_mirror(&mut report, repo);
    report
}

#[test]
fn uses_official_direct_link_only_for_the_correct_repo_preference_and_tag() {
    let gc = limited(Utc::now());
    for pref in ["auto", "gitcode"] {
        let r = choose(REPO, pref, gc.clone(), github(""));
        assert_eq!(r.selected_source.as_deref(), Some(DIRECT_SOURCE));
        assert_eq!(r.appimage_url.as_deref(), Some(MIRROR));
        assert_eq!(r.checksum_url.as_deref(), Some(SUMS));
        assert_eq!(r.release_notes, "Release notes");
        assert!(r.has_update && r.suppressed_by_user);
    }
    let mut mismatched = github("");
    mismatched.tag_name = Some("v1.2.4".into());
    for report in [
        choose(REPO, "github", gc.clone(), github("")),
        choose("custom/repo", "auto", gc.clone(), github("")),
        choose(REPO, "auto", gc.clone(), mismatched),
        choose(REPO, "auto", Default::default(), github("")),
    ] {
        assert_eq!(report.selected_source.as_deref(), Some("github"));
        assert_eq!(report.appimage_url.as_deref(), Some(ORIGIN));
    }
    let offline = choose(REPO, "auto", gc, Default::default());
    assert!(offline.selected_source.is_none() && !offline.has_update);
}

#[test]
fn rejects_mixed_assets_and_untrusted_fallbacks() {
    for (v, name, url, sums) in [
        ("1.2.3", FILE, ORIGIN, SUMS),
        ("1.2.4", FILE, MIRROR, SUMS),
        ("1.2.3", "../other.AppImage", MIRROR, SUMS),
        (
            "1.2.3",
            FILE,
            MIRROR,
            "https://github.com/other/repo/SHA256SUMS.txt",
        ),
        (
            "1.2.3",
            FILE,
            "https://gitcode.com/other/repo/test.AppImage",
            SUMS,
        ),
    ] {
        assert!(DirectRelease::validate(v, name, url, sums).is_err());
    }
}

fn download() -> direct::Download<'static> {
    direct::Download {
        source: GC,
        filename: FILE,
        url: MIRROR,
        checksum: SUMS,
        direct: Some(DirectRelease::validate("1.2.3", FILE, MIRROR, SUMS).unwrap()),
    }
}

#[test]
fn verifies_both_downloads_against_the_same_github_digest_and_cleans_partial_files() {
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    fs::create_dir(&dir).unwrap();
    let staged = dir.join("image.part");
    let mut valid = vec![0u8; MIN_APPIMAGE_BYTES as usize];
    valid[..4].copy_from_slice(&ELF_MAGIC);
    let digest = encode_hex(&Sha256::digest(&valid));
    let release = github(&digest);
    let mut wrong = valid.clone();
    wrong[10] = 1;
    for failure in ["none", "404", "hash", "both"] {
        let result = download().stage_verified(&staged, Some(&release), |url, src, path, _| {
            assert!(!path.exists());
            assert_eq!(url, if src == GC { MIRROR } else { ORIGIN });
            if failure == "404" && src == GC {
                fs::write(path, "partial")?;
                return Err(CoreError::CommandFailed("404".into()));
            }
            let corrupt = failure == "both" || (failure == "hash" && src == GC);
            fs::write(path, if corrupt { &wrong } else { &valid })?;
            Ok(())
        });
        if failure == "both" {
            assert!(result.is_err() && !staged.exists());
        } else {
            assert_eq!(
                result.unwrap(),
                (
                    if failure == "none" { GC } else { GH },
                    digest.clone(),
                    MIN_APPIMAGE_BYTES
                )
            );
            fs::remove_file(&staged).unwrap();
        }
    }
    let mut stale = release;
    stale.appimage_url = Some(ORIGIN.replace("1.2.3", "1.2.2"));
    let (src, hash, _) = download()
        .stage_verified(&staged, Some(&stale), |url, src, path, _| {
            match (src, url) {
                (GH, SUMS) => fs::write(path, format!("{digest}  {FILE}\n"))?,
                (GC, MIRROR) => fs::write(path, &valid)?,
                _ => panic!("unexpected URL {url}"),
            }
            Ok(())
        })
        .unwrap();
    assert_eq!((src, hash), (GC, digest));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "Downloads the latest public AppImage to temporary storage without installing it"]
fn live_mirror_with_simulated_gitcode_429() {
    // Simulate only a previously received 429. Exercise the real check and
    // cache, including the public GitHub query, without hitting the limited API.
    let now = Utc::now();
    let mut cache = UpdateProbeCache::default();
    cache.probe_both(
        REPO,
        false,
        now,
        || limited(now),
        SourceProbeResult::default,
    );
    let report =
        check_updates_dual_source("0.0.0", "auto", REPO, "", &Default::default(), &mut cache);
    assert_eq!(report.probes[0].cached_at, Some(now));
    assert_eq!(
        report.selected_source.as_deref(),
        Some(DIRECT_SOURCE),
        "{}",
        report.decision_reason
    );
    let github = cache.github_release().unwrap();
    let version = report.latest_version.unwrap();
    let filename = report.appimage_name.unwrap();
    let url = report.appimage_url.unwrap();
    let sums = report.checksum_url.unwrap();
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    fs::create_dir(&dir).unwrap();
    let result = direct::Download {
        source: GC,
        filename: &filename,
        url: &url,
        checksum: &sums,
        direct: Some(DirectRelease::validate(&version, &filename, &url, &sums).unwrap()),
    }
    .stage_verified(
        &dir.join("image.part"),
        Some(github),
        |url, src, path, secs| download_with_hop_validation(url, src, path, "", secs),
    );
    fs::remove_dir_all(dir).unwrap();
    let (source, sha, size) = result.unwrap();
    println!("{source:?} {filename} {sha} {size}");
    assert_eq!(source, GC);
    assert_eq!(Some(sha), github.appimage_sha256);
}
