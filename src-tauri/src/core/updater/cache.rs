use super::*;

/// Store public probe results, not a final decision. Changes to download
/// preferences, skipped versions and snooze settings take effect immediately.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct UpdateProbeCache {
    gitcode_repo: String,
    authenticated: bool,
    gitcode: Option<Entry>,
    github: Option<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    checked_at: DateTime<Utc>,
    result: SourceProbeResult,
}

impl UpdateProbeCache {
    pub(crate) const KEY: &'static str = "update_probes_v1";

    pub(crate) fn github_release(&self) -> Option<&SourceProbeResult> {
        // A displayed update can be applied after the lookup TTL. The caller
        // checks the exact release URLs before using the published digest.
        self.github.as_ref().map(|entry| &entry.result)
    }

    #[cfg(any(target_os = "linux", test))]
    pub(super) fn probe_both(
        &mut self,
        repo: &str,
        authenticated: bool,
        now: DateTime<Utc>,
        gitcode: impl FnOnce() -> SourceProbeResult + Send,
        github: impl FnOnce() -> SourceProbeResult + Send,
    ) -> (SourceProbeResult, SourceProbeResult) {
        if self.gitcode_repo != repo || self.authenticated != authenticated {
            self.gitcode = None;
            self.gitcode_repo = repo.into();
            self.authenticated = authenticated;
        }
        let gc = &mut self.gitcode;
        let gh = &mut self.github;
        std::thread::scope(|scope| {
            let gc = scope.spawn(|| probe(gc, now, !authenticated, gitcode));
            let gh = scope.spawn(|| probe(gh, now, true, github));
            (gc.join().unwrap_or_default(), gh.join().unwrap_or_default())
        })
    }
}

#[cfg(any(target_os = "linux", test))]
fn probe(
    entry: &mut Option<Entry>,
    now: DateTime<Utc>,
    public: bool,
    fetch: impl FnOnce() -> SourceProbeResult,
) -> SourceProbeResult {
    if let Some(saved) = entry.as_ref() {
        let until = saved
            .result
            .retry_at
            .unwrap_or_else(|| saved.checked_at + Duration::minutes(2));
        if saved.checked_at <= now && now < until {
            let mut hit = saved.result.clone();
            hit.cached_at = Some(saved.checked_at);
            return hit;
        }
    }
    let result = fetch();
    // No credentials, authenticated release notes, signed URLs or transient
    // network errors go into the cache. 429 errors only contain a local message.
    let cacheable = public
        && is_valid_appimage_release(&result)
        && result.checksum_url.is_some()
        && [&result.appimage_url, &result.checksum_url, &result.html_url]
            .into_iter()
            .flatten()
            .all(|url| !url.contains(['?', '#']));
    *entry = (cacheable || result.retry_at.is_some()).then(|| Entry {
        checked_at: now,
        result: result.clone(),
    });
    result
}
