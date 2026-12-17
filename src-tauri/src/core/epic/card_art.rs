//! Small, independently cached library cards. Steam Grid keeps its original art.

use super::{detect_image_mime_and_ext, encode_base64, safe_epic_file_stem, MAX_EPIC_COVER_BYTES};
#[cfg(any(target_os = "linux", test))]
use super::{ensure_not_symlink, validate_epic_cdn_url, CoreResult};
use std::{fs, io::Read, path::Path};

const EXTENSIONS: [&str; 3] = ["jpg", "png", "webp"];

pub(super) fn cached_stems(dir: &Path) -> std::collections::HashSet<String> {
    let mut stems = std::collections::HashSet::new();
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return stems;
    }
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let file = entry.file_name();
        let Some((base, ext)) = file.to_str().and_then(|s| s.rsplit_once('.')) else {
            continue;
        };
        let Some((stem, "card" | "wide" | "tall")) = base.rsplit_once('_') else {
            continue;
        };
        if EXTENSIONS.contains(&ext) && entry.file_type().is_ok_and(|t| t.is_file()) {
            stems.insert(stem.to_owned());
        }
    }
    stems
}

fn data_url(bytes: &[u8]) -> Option<(String, &'static str)> {
    if bytes.len() > MAX_EPIC_COVER_BYTES {
        return None;
    }
    let (mime, ext) = detect_image_mime_and_ext(bytes)?;
    Some((format!("data:{mime};base64,{}", encode_base64(bytes)), ext))
}

fn read_image(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_EPIC_COVER_BYTES as u64 {
        return None;
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    options
        .open(path)
        .ok()?
        .take(MAX_EPIC_COVER_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    data_url(&bytes).map(|(url, _)| url)
}

pub(super) fn read_cached(covers_dir: &Path, app_name: &str) -> Option<String> {
    if !fs::symlink_metadata(covers_dir).ok()?.is_dir() {
        return None;
    }
    let stem = safe_epic_file_stem(app_name);
    for slot in ["card", "wide", "tall"] {
        for ext in EXTENSIONS {
            if let Some(url) = read_image(&covers_dir.join(format!("{stem}_{slot}.{ext}"))) {
                return Some(url);
            }
        }
    }
    None
}

#[cfg(any(target_os = "linux", test))]
fn candidates(wide: Option<&str>, tall: Option<&str>, steam_appid: Option<u64>) -> Vec<String> {
    let mut urls = Vec::with_capacity(5);
    for (resize, raw) in [(true, wide), (false, tall)] {
        let Some(url) = raw.and_then(|s| validate_epic_cdn_url(s).ok()) else {
            continue;
        };
        // Preserve signed URLs, and only add resize parameters to Epic image hosts.
        let host = url
            .trim_start_matches("https://")
            .split('/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if resize
            && !url.contains(['?', '#'])
            && (host.ends_with(".epicgames.com") || host.ends_with(".unrealengine.com"))
        {
            urls.push(format!("{url}?h=288&w=512&resize=1"));
        }
        urls.push(url);
    }
    if let Some(id) = steam_appid.filter(|id| *id > 0) {
        let base =
            format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}");
        urls.push(format!("{base}/header.jpg"));
        urls.push(format!("{base}/library_600x900.jpg"));
    }
    let mut seen = std::collections::HashSet::new();
    urls.retain(|url| seen.insert(url.clone()));
    urls
}

#[cfg(any(target_os = "linux", test))]
fn download_with(
    covers_dir: &Path,
    app_name: &str,
    urls: Vec<String>,
    active: &impl Fn() -> bool,
    mut fetch: impl FnMut(&str, &Path, u64) -> CoreResult<Vec<u8>>,
) -> Option<String> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(8);
    ensure_not_symlink(covers_dir).ok()?;
    fs::create_dir_all(covers_dir).ok()?;
    let stem = safe_epic_file_stem(app_name);
    for url in urls {
        let timeout = deadline
            .saturating_duration_since(Instant::now())
            .as_secs()
            .min(3);
        if !active() || timeout == 0 {
            break;
        }
        let tmp = covers_dir.join(format!(".card-{}.tmp", uuid::Uuid::new_v4()));
        let result = fetch(&url, &tmp, timeout)
            .ok()
            .and_then(|bytes| data_url(&bytes));
        if let Some((image, ext)) = result {
            let path = covers_dir.join(format!("{stem}_card.{ext}"));
            // Two overlapping page loads may finish with different image formats.
            // Keep the rename and stale-format cleanup together, outside network I/O.
            static COMMIT: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
            let _guard = COMMIT.lock();
            if !active() {
                let _ = fs::remove_file(&tmp);
                return None;
            }
            if ensure_not_symlink(&path).is_ok() && fs::rename(&tmp, &path).is_ok() {
                // A forced refresh may change formats. Retire stale cards only after commit.
                for old in EXTENSIONS.into_iter().filter(|e| *e != ext) {
                    let stale = covers_dir.join(format!("{stem}_card.{old}"));
                    if fs::symlink_metadata(&stale).is_ok_and(|m| m.is_file()) {
                        let _ = fs::remove_file(stale);
                    }
                }
            } else {
                let _ = fs::remove_file(&tmp);
            }
            return Some(image);
        }
        let _ = fs::remove_file(&tmp);
    }
    None
}

pub(super) fn download(
    covers_dir: &Path,
    app_name: &str,
    wide: Option<&str>,
    tall: Option<&str>,
    steam_appid: Option<u64>,
    active: &impl Fn() -> bool,
) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        download_with(
            covers_dir,
            app_name,
            candidates(wide, tall, steam_appid),
            active,
            super::curl_download_epic_cover_once,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (covers_dir, app_name, wide, tall, steam_appid, active);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JPEG: &[u8] = b"\xff\xd8\xffjpeg";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    const WEBP: &[u8] = b"RIFF\0\0\0\0WEBP";

    #[test]
    fn prefers_resized_wide_deduplicates_and_preserves_signed_urls() {
        let wide = "https://cdn1.epicgames.com/art.jpg";
        let urls = candidates(Some(wide), Some(wide), Some(123));
        assert_eq!(urls.len(), 4);
        assert_eq!(urls[0], format!("{wide}?h=288&w=512&resize=1"));
        assert_eq!(urls[1], wide);
        assert!(urls[2].ends_with("/123/header.jpg"));
        let signed = "https://cdn1.epicgames.com/art.jpg?signature=example";
        assert_eq!(
            candidates(Some(signed), Some("https://invalid.example/x"), None),
            [signed]
        );
    }

    #[test]
    fn rejects_bad_cache_entries_and_falls_back_to_grid_art() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("Game_tall.jpg"), JPEG).unwrap();
        fs::write(dir.join("Game_card.jpg"), b"<html>").unwrap();
        fs::File::create(dir.join("Game_card.png"))
            .unwrap()
            .set_len(MAX_EPIC_COVER_BYTES as u64 + 1)
            .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("Game_tall.jpg"), dir.join("Game_card.webp")).unwrap();
        fs::write(dir.join("Game_wide.png"), PNG).unwrap();
        fs::write(dir.join("Other_logo.png"), PNG).unwrap();
        assert_eq!(
            cached_stems(&dir),
            std::collections::HashSet::from(["Game".to_string()])
        );
        assert!(read_cached(&dir, "Game")
            .unwrap()
            .starts_with("data:image/png;"));
        fs::remove_file(dir.join("Game_wide.png")).unwrap();
        assert!(read_cached(&dir, "Game")
            .unwrap()
            .starts_with("data:image/jpeg;"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_refresh_preserves_cache_then_webp_only_replaces_card() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("Game_card.jpg"), JPEG).unwrap();
        fs::write(dir.join("Game_wide.png"), PNG).unwrap();
        let failed = download_with(&dir, "Game", vec!["bad".into()], &|| true, |_, path, _| {
            fs::write(path, b"error")?;
            Ok(b"error".to_vec())
        });
        assert!(failed.is_none());
        let live = std::cell::Cell::new(true);
        let aborted = download_with(
            &dir,
            "Game",
            vec!["old".into()],
            &|| live.get(),
            |_, path, _| {
                fs::write(path, WEBP)?;
                live.set(false);
                Ok(WEBP.to_vec())
            },
        );
        assert!(aborted.is_none());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        assert_eq!(fs::read(dir.join("Game_card.jpg")).unwrap(), JPEG);
        let result = download_with(
            &dir,
            "Game",
            vec!["bad".into(), "ok".into()],
            &|| true,
            |url, path, timeout| {
                assert!((1..=3).contains(&timeout));
                let bytes = if url == "ok" { WEBP } else { &[] };
                fs::write(path, bytes)?;
                Ok(bytes.to_vec())
            },
        );
        assert_eq!(result, read_cached(&dir, "Game"));
        assert!(result.unwrap().starts_with("data:image/webp;"));
        assert_eq!(fs::read(dir.join("Game_wide.png")).unwrap(), PNG);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }
}
