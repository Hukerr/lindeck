//! The official GitCode mirror has deterministic asset URLs. A 429 on the
//! metadata API doesn't tell us whether a particular asset is already mirrored.
use super::*;

pub(super) const DIRECT_SOURCE: &str = "gitcode-direct";

pub(super) struct DirectRelease {
    #[cfg(any(target_os = "linux", test))]
    github_url: String,
    gitcode_url: String,
    checksum_url: String,
}

impl DirectRelease {
    fn official(version: &str, filename: &str) -> Option<Self> {
        let parsed = semver::Version::parse(version).ok()?;
        if !parsed.pre.is_empty()
            || !parsed.build.is_empty()
            || filename != format!("LinDeck-{version}-x86_64.AppImage")
        {
            return None;
        }
        let path = format!("releases/download/v{version}");
        let gh = format!("https://github.com/{GITHUB_OWNER_REPO}/{path}");
        Some(Self {
            #[cfg(any(target_os = "linux", test))]
            github_url: format!("{gh}/{filename}"),
            gitcode_url: format!(
                "https://gitcode.com/{DEFAULT_GITCODE_OWNER_REPO}/{path}/{filename}"
            ),
            checksum_url: format!("{gh}/SHA256SUMS.txt"),
        })
    }

    // Rebuild and check both URLs at the command boundary. Never accept an
    // arbitrary mixed-origin download pair or a fallback URL from the UI.
    pub(super) fn validate(
        version: &str,
        filename: &str,
        url: &str,
        checksum: &str,
    ) -> CoreResult<Self> {
        Self::official(version, filename)
            .filter(|r| url == r.gitcode_url && checksum == r.checksum_url)
            .ok_or_else(|| CoreError::SecurityViolation("国内直链与官方版本或文件名不匹配".into()))
    }

    #[cfg(any(target_os = "linux", test))]
    fn matches(&self, probe: &SourceProbeResult) -> bool {
        probe.ok
            && probe.source == "github"
            && probe.appimage_url.as_ref() == Some(&self.github_url)
            && probe.checksum_url.as_ref() == Some(&self.checksum_url)
    }
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn prefer_mirror(report: &mut UpdateCheckReport, repo: &str) {
    if report.source_pref == "github"
        || report.selected_source.as_deref() != Some("github")
        || repo != DEFAULT_GITCODE_OWNER_REPO
        || !report
            .probes
            .iter()
            .any(|p| p.source == "gitcode" && p.retry_at.is_some())
    {
        return;
    }
    let (Some(version), Some(name)) = (&report.latest_version, &report.appimage_name) else {
        return;
    };
    let Some(release) = DirectRelease::official(version, name) else {
        return;
    };
    if !report
        .probes
        .iter()
        .any(|p| release.matches(p) && p.tag_name == Some(format!("v{version}")))
    {
        return;
    }
    report.selected_source = Some(DIRECT_SOURCE.into());
    report.selected_label = Some("GitCode 国内直链".into());
    report.appimage_url = Some(release.gitcode_url);
    report.decision_reason = format!(
        "GitCode 版本查询受限（429）。GitHub 已确认 v{version}，下载时先试 GitCode 国内直链，失败后改从 GitHub 下载同一版本。"
    );
}

#[cfg(any(target_os = "linux", test))]
pub(super) struct Download<'a> {
    pub source: UpdateSourceKind,
    pub filename: &'a str,
    pub url: &'a str,
    pub checksum: &'a str,
    pub direct: Option<DirectRelease>,
}

#[cfg(any(target_os = "linux", test))]
impl Download<'_> {
    pub(super) fn stage_verified(
        &self,
        staged: &Path,
        github_release: Option<&SourceProbeResult>,
        fetch: impl Fn(&str, UpdateSourceKind, &Path, u32) -> CoreResult<()>,
    ) -> CoreResult<(UpdateSourceKind, String, u64)> {
        // Pin both attempts to the same digest. GitHub publishes it in the
        // release API. Older releases can use the official SHA256SUMS instead.
        let pinned = self.direct.as_ref().and_then(|release| {
            github_release
                .filter(|p| release.matches(p))?
                .appimage_sha256
                .as_deref()
                .and_then(decode_hex_32)
        });
        let digest = if let Some(digest) = pinned {
            digest
        } else {
            let source = if self.direct.is_some() {
                UpdateSourceKind::GitHub
            } else {
                self.source
            };
            let sums = staged.with_file_name("SHA256SUMS.txt");
            fetch(self.checksum, source, &sums, 20)?;
            parse_sha256sums_for_file(&std::fs::read_to_string(sums)?, self.filename).ok_or_else(
                || {
                    CoreError::SecurityViolation(format!(
                        "SHA256SUMS.txt does not contain checksum for {}",
                        self.filename
                    ))
                },
            )?
        };

        let attempt = |url: &str, source| {
            let result = fetch(url, source, staged, 300)
                .and_then(|_| verify_staged_appimage(staged, &digest, MIN_APPIMAGE_BYTES))
                .map(|(sha, bytes)| (source, sha, bytes));
            if result.is_err() {
                let _ = std::fs::remove_file(staged);
                let _ = std::fs::remove_file(staged.with_extension("hdr"));
            }
            result
        };
        match (attempt(self.url, self.source), &self.direct) {
            (Err(first), Some(release)) => attempt(&release.github_url, UpdateSourceKind::GitHub)
                .map_err(|second| {
                    CoreError::CommandFailed(format!(
                        "GitCode 直链失败（{first}），GitHub 下载或校验失败（{second}）"
                    ))
                }),
            (result, _) => result,
        }
    }
}
