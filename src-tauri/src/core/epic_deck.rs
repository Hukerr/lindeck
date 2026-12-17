//! Steam Deck ratings for matching Steam releases, independent of Epic artwork and shortcuts.

use super::epic_zh_titles::normalize_game_title_key;
#[cfg(any(target_os = "linux", test))]
use super::epic_zh_titles::{contains_cjk, url_encode_query};
use super::error::CoreResult;
use super::save_archive::ensure_not_symlink;
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const CACHE_FILE: &str = "deck-ratings.json";
const DAY: i64 = 86_400;
static CACHE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicDeckRating {
    pub status: String,
    pub appid: Option<u64>,
    pub name: Option<String>,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedRating {
    rating: EpicDeckRating,
    // Separate from checked_at so a failed refresh never changes the last successful date.
    retry_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EpicDeckCache(BTreeMap<String, CachedRating>);

// Only remove packaging suffixes. Remakes, remasters, director's cuts and sequels can
// have their own Steam AppID and a completely different Deck rating.
fn title_key(title: &str) -> String {
    let key =
        normalize_game_title_key(&title.replace(['：', '（', '）', '《', '》', '【', '】'], " "));
    for suffix in [" game of the year edition", " goty edition", " goty"] {
        if let Some(base) = key.strip_suffix(suffix) {
            return format!("{base} game of the year");
        }
    }
    for suffix in [
        " digital deluxe edition",
        " deluxe edition",
        " standard edition",
        "数字豪华版",
        "豪华版",
        "标准版",
    ] {
        if let Some(base) = key.strip_suffix(suffix) {
            if !base.trim().is_empty() {
                return base.trim().to_owned();
            }
        }
    }
    key
}

#[cfg(any(target_os = "linux", test))]
fn search_url(key: &str) -> String {
    let (language, country) = if contains_cjk(key) {
        ("schinese", "CN")
    } else {
        ("english", "US")
    };
    let input = serde_json::json!({
        "query_name": "store_search", "search_term": key, "max_results": 8,
        "context": { "language": language, "country_code": country },
        "data_request": { "include_platforms": true }
    });
    format!(
        "https://api.steampowered.com/IStoreQueryService/SearchSuggestions/v1/?input_json={}",
        url_encode_query(&input.to_string())
    )
}

fn parse_rating(key: &str, response: &Value) -> Option<EpicDeckRating> {
    let response = response.get("response")?;
    let mut rating = EpicDeckRating {
        status: "unmatched".into(),
        checked_at: Utc::now().to_rfc3339(),
        ..Default::default()
    };
    // SearchSuggestions omits the entire store_items field for an empty result.
    if response["metadata"]["total_matching_records"] == 0 {
        return Some(rating);
    }
    let items = response.get("store_items")?.as_array()?;
    for item in items {
        if item["success"] != 1 || item["item_type"] != 0 || item["type"] != 0 {
            continue;
        }
        let (Some(id), Some(name)) = (item["appid"].as_u64(), item["name"].as_str()) else {
            continue;
        };
        if id == 0 || key.is_empty() || title_key(name) != key {
            continue;
        }
        if rating.appid.is_some_and(|prev| prev != id) {
            // Multiple distinct games share this name. Never guess from search rank.
            return Some(EpicDeckRating {
                status: "unmatched".into(),
                checked_at: rating.checked_at,
                ..Default::default()
            });
        }
        rating.name = Some(name.trim().to_owned());
        rating.appid = Some(id);
        rating.status = match item["platforms"]["steam_deck_compat_category"].as_u64() {
            Some(3) => "verified",
            Some(2) => "playable",
            Some(1) => "unsupported",
            _ => "unknown",
        }
        .into();
    }
    Some(rating)
}

impl EpicDeckCache {
    pub fn load(data_dir: &Path) -> Self {
        let dir = data_dir.join("epic");
        let path = dir.join(CACHE_FILE);
        if ensure_not_symlink(&dir).is_err()
            || ensure_not_symlink(&path).is_err()
            || !path.is_file()
        {
            return Self::default();
        }
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self, data_dir: &Path) -> CoreResult<()> {
        let dir = data_dir.join("epic");
        ensure_not_symlink(&dir)?;
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(CACHE_FILE);
        ensure_not_symlink(&path)?;
        let tmp = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4().simple()));
        let bytes = serde_json::to_vec(self)?;
        if let Err(err) = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, path)) {
            let _ = std::fs::remove_file(&tmp);
            return Err(err.into());
        }
        Ok(())
    }

    pub fn get(&self, title: &str) -> Option<&EpicDeckRating> {
        self.0.get(&title_key(title)).map(|entry| &entry.rating)
    }

    pub fn needs_refresh(&self, title: &str, force: bool) -> bool {
        let key = title_key(title);
        !key.is_empty()
            && (force
                || self
                    .0
                    .get(&key)
                    .is_none_or(|e| e.retry_at <= Utc::now().timestamp()))
    }

    pub fn refresh(
        &self,
        data_dir: &Path,
        title: &str,
        active: &impl Fn() -> bool,
    ) -> EpicDeckRating {
        let key = title_key(title);
        #[cfg(target_os = "linux")]
        let response = super::epic_zh_titles::curl_get_json_simple(&search_url(&key), 7);
        #[cfg(not(target_os = "linux"))]
        let response: Option<Value> = None;
        let result = response.as_ref().and_then(|v| parse_rating(&key, v));
        self.store(data_dir, key, result, active)
    }

    fn store(
        &self,
        data_dir: &Path,
        key: String,
        result: Option<EpicDeckRating>,
        active: &impl Fn() -> bool,
    ) -> EpicDeckRating {
        // Only serialize disk updates. Each worker merges with the latest on-disk snapshot.
        let _guard = CACHE_LOCK.lock();
        if !active() {
            return result.unwrap_or_default();
        }
        let mut cache = Self::load(data_dir);
        let ttl = match result.as_ref().map(|r| r.status.as_str()) {
            Some("verified" | "playable" | "unsupported") => 7 * DAY,
            Some(_) => DAY,
            None => 5 * 60,
        };
        let rating = result
            .or_else(|| {
                cache
                    .0
                    .get(&key)
                    .or_else(|| self.0.get(&key))
                    .map(|e| e.rating.clone())
            })
            .unwrap_or_else(|| EpicDeckRating {
                status: "unavailable".into(),
                checked_at: Utc::now().to_rfc3339(),
                ..Default::default()
            });
        cache.0.insert(
            key,
            CachedRating {
                rating: rating.clone(),
                retry_at: Utc::now().timestamp() + ttl,
            },
        );
        let _ = cache.save(data_dir);
        rating
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn game(name: &str, id: u64, category: u8) -> Value {
        json!({
            "success": 1, "item_type": 0, "type": 0, "appid": id, "name": name,
            "platforms": { "steam_deck_compat_category": category, "steamos_compat_category": 3 }
        })
    }

    #[test]
    fn matches_only_one_same_game_and_only_the_deck_category() {
        let mut dlc = game("Hades", 20, 3);
        dlc["type"] = json!(4);
        for (category, status) in [
            (0, "unknown"),
            (1, "unsupported"),
            (2, "playable"),
            (3, "verified"),
        ] {
            let response = json!({"response": {"store_items": [
                dlc, game("Hades II", 2, 3), game("Hades Remastered", 3, 3),
                game("Hades", 0, 3), game("Hades™", 1, category)
            ]}});
            let rating = parse_rating(&title_key("Hades - Deluxe Edition"), &response).unwrap();
            assert_eq!(rating.status, status);
            assert_eq!(rating.appid, Some(1));
        }
        let ambiguous = json!({"response": {"store_items": [
            game("Hades", 1, 3), game("Hades", 2, 1)
        ]}});
        let rating = parse_rating("hades", &ambiguous).unwrap();
        assert_eq!(rating.status, "unmatched");
        assert!(rating.appid.is_none());
        let mut missing = game("黑帝斯: 神殿", 1, 3);
        missing["platforms"] = json!({"steamos_compat_category": 3});
        let response = json!({"response": {"store_items": [missing]}});
        let key = title_key("《黑帝斯：神殿》（标准版）");
        assert_eq!(parse_rating(&key, &response).unwrap().status, "unknown");
        assert_ne!(key, title_key("《黑帝斯：神殿》（重制版）"));
        assert_eq!(
            title_key("Tomb Raider GOTY Edition"),
            title_key("Tomb Raider Game of the Year")
        );
        assert!(search_url(&key).contains("schinese"));
    }

    #[test]
    fn no_results_are_distinct_from_malformed_responses() {
        let empty = json!({"response": {"metadata": {
            "total_matching_records": 0, "start": 0, "count": 0
        }}});
        let rating = parse_rating("epic exclusive", &empty).unwrap();
        assert_eq!(rating.status, "unmatched");
        assert!(rating.appid.is_none());
        assert!(parse_rating("hades", &json!({"response": {}})).is_none());
        assert!(parse_rating("hades", &json!({})).is_none());
    }

    #[test]
    fn concurrent_updates_merge_and_failed_refresh_keeps_stale_rating() {
        let dir = std::env::temp_dir().join(format!("epic-deck-{}", uuid::Uuid::new_v4()));
        let cache = EpicDeckCache::default();
        std::thread::scope(|scope| {
            scope.spawn(|| cache.store(&dir, "other".into(), None, &|| true));
            scope.spawn(|| {
                cache.store(
                    &dir,
                    "hades".into(),
                    Some(EpicDeckRating {
                        status: "verified".into(),
                        checked_at: "2020-01-01T00:00:00Z".into(),
                        ..Default::default()
                    }),
                    &|| true,
                )
            });
        });
        let mut cached = EpicDeckCache::load(&dir);
        assert_eq!(cached.get("Other").unwrap().status, "unavailable");
        assert!(!cached.needs_refresh("Other", false));
        assert!(cached.needs_refresh("Other", true));
        assert!(!cached.needs_refresh("Hades", false));
        cached.0.get_mut("hades").unwrap().retry_at = 0;
        cached.save(&dir).unwrap();
        assert!(cached.needs_refresh("Hades", false));
        let rating = cache.store(&dir, "hades".into(), None, &|| true);
        assert_eq!(rating.status, "verified");
        assert_eq!(rating.checked_at, "2020-01-01T00:00:00Z");
        assert!(!EpicDeckCache::load(&dir).needs_refresh("Hades", false));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
