//! Progressive Epic library cards. Only the visible page may start network work.
use super::*;
use crate::core::epic_deck::{EpicDeckCache, EpicDeckRating};
use std::sync::atomic::AtomicUsize;

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EpicCardEvent {
    Cover {
        app_name: String,
        data_url: Option<String>,
    },
    Deck {
        app_name: String,
        rating: EpicDeckRating,
    },
    Title {
        app_name: String,
        zh_title: String,
    },
}

struct Card {
    app: String,
    title: String,
    needs_cover: bool,
    needs_title: bool,
    rating: OnceLock<EpicDeckRating>,
}

// Keep the page order at dispatch, but publish each result as soon as it completes.
fn run_queue<T: Sync>(
    jobs: &[T],
    limit: usize,
    active: &(impl Fn() -> bool + Sync),
    work: impl Fn(&T) + Sync,
) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..limit.min(jobs.len()) {
            scope.spawn(|| {
                while active() {
                    let Some(item) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        break;
                    };
                    work(item);
                }
            });
        }
    });
}

pub fn stream_epic_cards(
    app_names: &[String],
    cached_covers: &[String],
    force: bool,
    active: impl Fn() -> bool + Sync,
    emit: impl Fn(EpicCardEvent) + Sync,
) {
    stream_page(
        resolve_data_dir(),
        app_names,
        cached_covers,
        force,
        active,
        emit,
    );
}

fn stream_page(
    data_dir: PathBuf,
    app_names: &[String],
    cached_covers: &[String],
    force: bool,
    active: impl Fn() -> bool + Sync,
    emit: impl Fn(EpicCardEvent) + Sync,
) {
    let covers_dir = epic_covers_dir(&data_dir);
    let mut seen = HashSet::new();
    let mut missing = HashSet::new();
    let mut names = Vec::new();
    // Return disk hits even before reading the full library, Steam or translation caches.
    for raw in app_names.iter().take(MAX_COVER_BATCH_SIZE) {
        if !active() {
            return;
        }
        if !seen.insert(raw) {
            continue;
        }
        let Ok(app) = validate_epic_app_name(raw) else {
            emit(EpicCardEvent::Cover {
                app_name: raw.clone(),
                data_url: None,
            });
            emit(EpicCardEvent::Deck {
                app_name: raw.clone(),
                rating: EpicDeckRating {
                    status: "unavailable".into(),
                    ..Default::default()
                },
            });
            continue;
        };
        if force || !cached_covers.contains(&app) {
            if let Some(url) = (!force)
                .then(|| card_art::read_cached(&covers_dir, &app))
                .flatten()
            {
                emit(EpicCardEvent::Cover {
                    app_name: app.clone(),
                    data_url: Some(url),
                });
            } else {
                missing.insert(app.clone());
            }
        }
        names.push(app);
    }
    if names.is_empty() || !active() {
        return;
    }
    let cfg_dir = epic_legendary_config_dir(&data_dir);
    let catalog: HashMap<_, _> = load_library_cache(&data_dir)
        .unwrap_or_default()
        .games
        .into_iter()
        .filter(|game| seen.contains(&game.app_name))
        .map(|game| (game.app_name.clone(), game))
        .collect();
    let installed = load_installed_map(&cfg_dir);
    let zh_cache = load_zh_titles_cache(&data_dir);
    let deck = EpicDeckCache::load(&data_dir);
    let mut cards = Vec::new();
    for app in names {
        if !active() {
            return;
        }
        let title = catalog
            .get(&app)
            .map(|game| &game.app_title)
            .or_else(|| installed.get(&app).map(|game| &game.title))
            .cloned()
            .unwrap_or_else(|| app.clone());
        let key = normalize_game_title_key(&title);
        let zh = resolve_cached_or_curated_zh_title(&title, &zh_cache);
        let needs_title = zh.is_none()
            && !key.is_empty()
            && (force
                || zh_cache
                    .entries
                    .get(&key)
                    .is_none_or(|entry| is_zh_cache_entry_stale(entry, Utc::now())));
        if let Some(zh_title) = zh {
            emit(EpicCardEvent::Title {
                app_name: app.clone(),
                zh_title,
            });
        }
        let rating = OnceLock::new();
        if let Some(cached) = deck.get(&title) {
            emit(EpicCardEvent::Deck {
                app_name: app.clone(),
                rating: cached.clone(),
            });
            if !deck.needs_refresh(&title, force) {
                let _ = rating.set(cached.clone());
            }
        }
        cards.push(Card {
            needs_cover: missing.contains(&app),
            app,
            title,
            needs_title,
            rating,
        });
    }

    // A verified store match can also supply the fallback art and translation AppID.
    // Never use the non-Steam shortcut ID. Share an in-flight lookup across queues.
    let rating_id = |card: &Card| {
        card.rating
            .get_or_init(|| {
                let rating = deck.refresh(&data_dir, &card.title, &active);
                if active() {
                    emit(EpicCardEvent::Deck {
                        app_name: card.app.clone(),
                        rating: rating.clone(),
                    });
                }
                rating
            })
            .appid
            .or_else(|| lookup_cached_steam_appid(&card.title, &zh_cache))
    };
    let artwork: Vec<_> = cards.iter().filter(|c| c.needs_cover).collect();
    let ratings: Vec<_> = cards.iter().filter(|c| c.rating.get().is_none()).collect();
    let titles: Vec<_> = cards.iter().filter(|c| c.needs_title).collect();

    // A missing Epic image may require a slower Steam search. Route misses
    // away from the primary queue so they cannot hold up the next row.
    let (retry, misses) = std::sync::mpsc::channel::<&Card>();
    let misses = Mutex::new(misses);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            run_queue(&artwork, 6, &active, |card| {
                let app = &card.app;
                let cat = catalog.get(app);
                let wide = cat.and_then(|c| c.cover_wide_url.as_deref());
                let tall = cat.and_then(|c| c.cover_tall_url.as_deref());
                let (mt, mw, _) = if wide.is_none() || tall.is_none() {
                    load_key_images_from_legendary_meta_file(&cfg_dir, app)
                } else {
                    (None, None, None)
                };
                let url = card_art::download(
                    &covers_dir,
                    app,
                    wide.or(mw.as_deref()),
                    tall.or(mt.as_deref()),
                    None,
                    &active,
                );
                if !active() {
                    return;
                }
                if url.is_some() {
                    emit(EpicCardEvent::Cover {
                        app_name: app.clone(),
                        data_url: url,
                    });
                } else {
                    let _ = retry.send(*card);
                }
            });
            drop(retry);
        });
        for _ in 0..artwork.len().min(3) {
            scope.spawn(|| {
                while active() {
                    let Ok(card) = misses.lock().recv() else {
                        break;
                    };
                    if !active() {
                        break;
                    }
                    let id = rating_id(card);
                    #[cfg(target_os = "linux")]
                    let id = id.or_else(|| {
                        if active() && card.rating.get().is_some_and(|r| r.status == "unavailable")
                        {
                            lookup_steam_appid_online(&card.title)
                        } else {
                            None
                        }
                    });
                    if !active() {
                        break;
                    }
                    let mut url = id.and_then(|id| {
                        card_art::download(&covers_dir, &card.app, None, None, Some(id), &active)
                    });
                    if force && url.is_none() {
                        url = card_art::read_cached(&covers_dir, &card.app);
                    }
                    if active() {
                        emit(EpicCardEvent::Cover {
                            app_name: card.app.clone(),
                            data_url: url,
                        });
                    }
                }
            });
        }
        scope.spawn(|| {
            run_queue(&ratings, 4, &active, |card| {
                rating_id(card);
            })
        });
        run_queue(&titles, 2, &active, |card| {
            let appid = rating_id(card);
            if !active() {
                return;
            }
            let mut entry = resolve_authoritative_zh_title_online(&card.title, appid);
            if !active() {
                return;
            }
            if let Some(zh_title) = entry.zh_title.clone() {
                emit(EpicCardEvent::Title {
                    app_name: card.app.clone(),
                    zh_title,
                });
            }
            let key = normalize_game_title_key(&card.title);
            let _ = update_zh_titles_cache_atomic(&data_dir, |cache| {
                if let Some(previous) = cache.entries.get(&key) {
                    if entry.zh_title.is_none() && previous.zh_title.is_some() {
                        return;
                    }
                    entry.steam_appid = entry.steam_appid.or(previous.steam_appid);
                }
                cache.entries.insert(key, entry);
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_hits_stream_before_network_and_skip_in_memory_covers() {
        let root = std::env::temp_dir().join(format!("epic-page-{}", uuid::Uuid::new_v4()));
        let dir = epic_covers_dir(&root);
        std::fs::create_dir_all(&dir).unwrap();
        let names: Vec<_> = (0..24).map(|i| format!("App{i}")).collect();
        let mut image = vec![42u8; 48 * 1024];
        image[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
        // The first game has no file. The second is already in the WebView.
        for app in names.iter().skip(1) {
            std::fs::write(dir.join(format!("{app}_card.jpg")), &image).unwrap();
        }
        let hits = Mutex::new(Vec::new());
        let start = std::time::Instant::now();
        stream_page(
            root.clone(),
            &names,
            &names[1..2],
            false,
            || hits.lock().len() < 22,
            |event| {
                let EpicCardEvent::Cover {
                    app_name,
                    data_url: Some(url),
                } = event
                else {
                    panic!("expected disk artwork before any other work");
                };
                assert!(url.starts_with("data:image/jpeg;base64,"));
                hits.lock().push(app_name);
            },
        );
        eprintln!(
            "22 cached covers (48 KiB each) emitted in {:?}",
            start.elapsed()
        );
        assert_eq!(hits.lock().as_slice(), &names[2..]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_missing_cover_finishes_once_with_a_cached_unmatched_rating() {
        let root = std::env::temp_dir().join(format!("epic-miss-{}", uuid::Uuid::new_v4()));
        let dir = epic_data_root(&root);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            epic_library_cache_path(&root),
            r#"{"games":[{"app_name":"Min","app_title":"Hades"}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("deck-ratings.json"),
            r#"{"hades":{"rating":{"status":"unmatched"},"retry_at":4102444800}}"#,
        )
        .unwrap();
        let events = Mutex::new(Vec::new());
        stream_page(
            root.clone(),
            &["Min".into(), "Min".into()],
            &[],
            false,
            || true,
            |event| events.lock().push(event),
        );
        let events = events.lock();
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, EpicCardEvent::Cover { data_url: None, .. }))
                .count(),
            1
        );
        assert!(events.iter().any(
            |e| matches!(e, EpicCardEvent::Deck { rating, .. } if rating.status == "unmatched")
        ));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fast_cards_are_not_held_by_a_slow_first_card() {
        let (tx, rx) = std::sync::mpsc::channel();
        let rx = Mutex::new(rx);
        let order = Mutex::new(Vec::new());
        run_queue(&[0, 1], 2, &|| true, |&item| {
            if item == 0 {
                rx.lock()
                    .recv_timeout(std::time::Duration::from_secs(3))
                    .unwrap();
            }
            order.lock().push(item);
            if item == 1 {
                tx.send(()).unwrap();
            }
        });
        assert_eq!(*order.lock(), [1, 0]);
    }

    #[test]
    fn switching_page_discards_queued_work() {
        let started = AtomicUsize::new(0);
        run_queue(
            &[0; 24],
            1,
            &|| started.load(Ordering::Relaxed) == 0,
            |_| {
                started.fetch_add(1, Ordering::Relaxed);
            },
        );
        assert_eq!(started.load(Ordering::Relaxed), 1);
    }
}
