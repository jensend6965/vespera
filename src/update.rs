//! Notify-only release check: one read-only GET to the public GitHub Releases
//! API, a dotted-version comparison, and the local opt-out. Nothing here
//! downloads, executes, or installs a release; the package manager owns the
//! installation, and an unreachable API is silence rather than an error.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use slint::{ComponentHandle, SharedString};

use crate::AppWindow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
}

/// Reads the GitHub release body. Missing, blank, or mistyped fields yield
/// `None`, so a changed API answer stays quiet.
pub fn parse_release(json: &str) -> Option<Release> {
    #[derive(serde::Deserialize)]
    struct Body {
        tag_name: Option<String>,
        html_url: Option<String>,
    }

    let body: Body = serde_json::from_str(json).ok()?;
    let version = body.tag_name?;
    let url = body.html_url?;
    if version.trim().is_empty() || url.trim().is_empty() {
        return None;
    }
    Some(Release { version, url })
}

/// Compares releases. A leading `v`/`V` is ignored, build metadata after `+`
/// is dropped, the dotted core is numeric with missing or non-numeric
/// components as 0, a final release outranks its own prereleases, and two
/// prereleases compare identifier by identifier with numeric-aware comparison,
/// so `rc10` outranks `rc2`. Equal is not newer.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (latest_core, latest_pre) = split_version(latest);
    let (current_core, current_pre) = split_version(current);
    match compare_cores(&latest_core, &current_core) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => match (latest_pre, current_pre) {
            (None, None) => false,
            (None, Some(_)) => true,
            (Some(_), None) => false,
            (Some(latest), Some(current)) => {
                compare_prerelease(latest, current) == Ordering::Greater
            }
        },
    }
}

/// A release tag without a leading `v`/`V`, for display. The comparison strips
/// it too, so the shown version and the compared version agree.
pub fn display_version(version: &str) -> &str {
    let version = version.trim();
    version
        .strip_prefix('v')
        .or_else(|| version.strip_prefix('V'))
        .unwrap_or(version)
}

fn split_version(version: &str) -> (Vec<u64>, Option<&str>) {
    let version = version.trim();
    let version = version
        .strip_prefix('v')
        .or_else(|| version.strip_prefix('V'))
        .unwrap_or(version);
    let version = version.split('+').next().unwrap_or(version);
    match version.split_once('-') {
        Some((core, prerelease)) => (core_components(core), Some(prerelease)),
        None => (core_components(version), None),
    }
}

fn core_components(core: &str) -> Vec<u64> {
    core.split('.')
        .map(|component| component.parse().unwrap_or(0))
        .collect()
}

fn compare_cores(latest: &[u64], current: &[u64]) -> Ordering {
    let length = latest.len().max(current.len());
    for index in 0..length {
        let newest = latest.get(index).copied().unwrap_or(0);
        let existing = current.get(index).copied().unwrap_or(0);
        match newest.cmp(&existing) {
            Ordering::Equal => {}
            other => return other,
        }
    }
    Ordering::Equal
}

fn compare_prerelease(latest: &str, current: &str) -> Ordering {
    let mut latest = latest.split('.');
    let mut current = current.split('.');
    loop {
        match (latest.next(), current.next()) {
            (Some(newest), Some(existing)) => match compare_identifier(newest, existing) {
                Ordering::Equal => {}
                other => return other,
            },
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (None, None) => return Ordering::Equal,
        }
    }
}

/// Natural comparison of one prerelease identifier: matching letter runs
/// compare by byte and digit runs compare numerically.
fn compare_identifier(latest: &str, current: &str) -> Ordering {
    let mut latest = latest.as_bytes();
    let mut current = current.as_bytes();
    while !latest.is_empty() && !current.is_empty() {
        if latest[0].is_ascii_digit() && current[0].is_ascii_digit() {
            let (newest, rest) = split_digits(latest);
            let (existing, rest_current) = split_digits(current);
            match compare_digits(newest, existing) {
                Ordering::Equal => {}
                other => return other,
            }
            latest = rest;
            current = rest_current;
        } else {
            if latest[0] != current[0] {
                return latest[0].cmp(&current[0]);
            }
            latest = &latest[1..];
            current = &current[1..];
        }
    }
    latest.len().cmp(&current.len())
}

fn split_digits(bytes: &[u8]) -> (&[u8], &[u8]) {
    let length = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    bytes.split_at(length)
}

fn compare_digits(latest: &[u8], current: &[u8]) -> Ordering {
    let latest = trim_zeros(latest);
    let current = trim_zeros(current);
    latest
        .len()
        .cmp(&current.len())
        .then_with(|| latest.cmp(current))
}

fn trim_zeros(mut bytes: &[u8]) -> &[u8] {
    while let Some((first, rest)) = bytes.split_first() {
        if *first != b'0' {
            break;
        }
        bytes = rest;
    }
    bytes
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub check_for_updates: bool,
}

// Manual, not derived: the check is opt-out, and a derived default would
// silently disable it.
impl Default for Settings {
    fn default() -> Self {
        Self {
            check_for_updates: true,
        }
    }
}

impl Settings {
    /// A missing or unreadable file means the default, never a panic.
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        crate::edit::atomic_replace_bytes(path, toml::to_string(self)?.as_bytes(), Some(0o644))
    }
}

/// `$XDG_CONFIG_HOME/vespera/settings.toml`, falling back to
/// `$HOME/.config/vespera/settings.toml`.
pub fn settings_path() -> Option<PathBuf> {
    crate::theme::config_home().map(|config| config.join("vespera").join("settings.toml"))
}

/// One request, no retries, no fallback hosts, and HTTPS only. `None` on any
/// failure. Compiled only outside `cfg(test)`, so a unit test cannot reach the
/// network: the UI wiring takes the fetcher as a parameter.
#[cfg(not(test))]
pub fn fetch_latest() -> Option<Release> {
    /// Read-only, public, unauthenticated: the latest published release.
    const RELEASE_API: &str =
        "https://api.github.com/repos/jensend6965/vespera-umbriel-gui-settings/releases/latest";
    /// Budget for the single request, including connect, TLS, and body.
    const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

    let agent = ureq::AgentBuilder::new()
        .timeout(TIMEOUT)
        .timeout_connect(TIMEOUT)
        .timeout_read(TIMEOUT)
        .timeout_write(TIMEOUT)
        .https_only(true)
        .build();
    // GitHub rejects a request without a User-Agent.
    let body = agent
        .get(RELEASE_API)
        .set("User-Agent", concat!("vespera/", env!("CARGO_PKG_VERSION")))
        .set("Accept", "application/vnd.github+json")
        .call()
        .ok()?
        .into_string()
        .ok()?;
    parse_release(&body)
}

/// The fetcher shared by the startup check and the manual one. A mutex keeps
/// the injected closure `Send` without requiring `Sync`; requests are already
/// serialized by the card's busy flag.
type Fetch = Arc<Mutex<Box<dyn Fn() -> Option<Release> + Send>>>;

/// Wires the notify-only update check into a window. Production passes
/// `update::fetch_latest`; tests pass a fake, so no journey can reach the
/// network.
///
/// At most one request runs at a time, an opted-out check starts none, and any
/// failure leaves the card on "Not checked yet". Nothing is downloaded, run, or
/// installed; the only follow-up is opening the release page.
pub fn attach_update_check(ui: &AppWindow, fetch: impl Fn() -> Option<Release> + Send + 'static) {
    let fetch: Fetch = Arc::new(Mutex::new(Box::new(fetch)));
    let settings_path = settings_path();
    let settings = settings_path
        .as_deref()
        .map(Settings::load)
        .unwrap_or_default();

    ui.set_update_version_line(SharedString::from(env!("CARGO_PKG_VERSION")));
    ui.set_update_latest_line(SharedString::from("Not checked yet"));
    ui.set_check_for_updates(settings.check_for_updates);

    let weak = ui.as_weak();
    let manual_fetch = Arc::clone(&fetch);
    ui.on_check_updates(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        // The opt-out promises no request at all, manual or automatic.
        if !ui.get_check_for_updates() || ui.get_checking_updates() {
            return;
        }
        spawn_update_check(&ui, Arc::clone(&manual_fetch));
    });

    let weak = ui.as_weak();
    ui.on_open_release_page(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let url = ui.get_update_url().to_string();
        if url.is_empty() {
            return;
        }
        if let Err(error) = crate::open_uri(&url) {
            ui.set_error_message(SharedString::from(format!(
                "Could not open the release page: {error}"
            )));
        }
    });

    let weak = ui.as_weak();
    ui.on_set_check_for_updates(move |enabled| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        // Save first: the switch keeps the old value unless the file landed.
        let result = match settings_path.as_deref() {
            Some(path) => Settings {
                check_for_updates: enabled,
            }
            .save(path),
            None => Err(anyhow::anyhow!("no config directory is available")),
        };
        match result {
            Ok(()) => ui.set_check_for_updates(enabled),
            Err(error) => {
                tracing::warn!("could not save the update preference: {error}");
                ui.set_error_message(SharedString::from(format!(
                    "Could not save the update preference: {error}"
                )));
            }
        }
    });

    if settings.check_for_updates {
        spawn_update_check(ui, fetch);
    }
}

fn spawn_update_check(ui: &AppWindow, fetch: Fetch) {
    ui.set_checking_updates(true);
    let weak = ui.as_weak();
    let spawned = std::thread::Builder::new()
        .name("vespera-update-check".into())
        .spawn(move || {
            let release = {
                let fetch = fetch
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                fetch()
            };
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                ui.set_checking_updates(false);
                let Some(release) = release else {
                    return;
                };
                let available = is_newer(&release.version, env!("CARGO_PKG_VERSION"));
                ui.set_update_latest_line(SharedString::from(display_version(&release.version)));
                ui.set_update_available(available);
                ui.set_update_url(SharedString::from(release.url));
            });
        });
    if let Err(error) = spawned {
        tracing::warn!("could not start the update check: {error}");
        ui.set_checking_updates(false);
    }
}

#[cfg(test)]
// The contract tests deliberately start from the default and then toggle it.
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::{Settings, is_newer, parse_release};
    use crate::test_support::TempHome;
    use std::fs;

    const RELEASE_JSON: &str = r#"{
        "tag_name": "v0.2.0",
        "html_url": "https://github.com/jensend6965/vespera-umbriel-gui-settings/releases/tag/v0.2.0"
    }"#;

    #[test]
    fn parse_release_reads_tag_name_and_html_url() {
        let release = parse_release(RELEASE_JSON).expect("a full release body must parse");
        assert_eq!(
            release.version, "v0.2.0",
            "the tag must stay verbatim; callers compare it with is_newer"
        );
        assert_eq!(
            release.url,
            "https://github.com/jensend6965/vespera-umbriel-gui-settings/releases/tag/v0.2.0",
            "the release URL must be the html_url field"
        );
    }

    #[test]
    fn parse_release_rejects_a_missing_field() {
        for (label, body) in [
            (
                "missing tag_name",
                r#"{"html_url": "https://example.com/release"}"#,
            ),
            ("missing html_url", r#"{"tag_name": "v0.2.0"}"#),
            ("empty body", ""),
            ("invalid JSON", "not json {"),
            (
                "non-string tag_name",
                r#"{"tag_name": 2, "html_url": "https://example.com/release"}"#,
            ),
        ] {
            assert!(
                parse_release(body).is_none(),
                "{label} must not yield a release"
            );
        }
    }

    #[test]
    fn is_newer_compares_dotted_versions() {
        for (latest, current) in [
            ("0.1.1", "0.1.0"),
            ("0.2.0", "0.1.9"),
            ("1.0.0", "0.9.9"),
            ("v0.2.0", "0.1.0"),
            ("v0.1.1", "v0.1.0"),
            ("0.1.0.1", "0.1.0"),
        ] {
            assert!(
                is_newer(latest, current),
                "{latest} must be newer than {current}"
            );
        }
        for (latest, current) in [("0.1.0", "0.1.0"), ("0.1.0", "0.1.1"), ("0.1", "0.1.0")] {
            assert!(
                !is_newer(latest, current),
                "{latest} must not be newer than {current}"
            );
        }
    }

    #[test]
    fn is_newer_orders_a_final_release_after_its_prerelease() {
        assert!(
            is_newer("0.2.0", "0.2.0-rc1"),
            "a final release must beat its own prerelease"
        );
        assert!(
            !is_newer("0.2.0-rc1", "0.2.0"),
            "a prerelease must not beat the final release"
        );
        assert!(
            is_newer("0.2.0-rc2", "0.2.0-rc1"),
            "a later prerelease must beat an earlier one"
        );
        assert!(!is_newer("0.2.0", "0.2.0"), "equal versions are not newer");
    }

    #[test]
    fn settings_default_checks_for_updates() {
        assert!(
            Settings::default().check_for_updates,
            "a fresh install opts into the notify-only update check"
        );
    }

    #[test]
    fn settings_round_trip() {
        let home = TempHome::new("update-settings-round-trip");
        let path = home.path("updates.toml");

        let mut settings = Settings::default();
        settings.check_for_updates = false;
        settings
            .save(&path)
            .expect("saving the settings file must succeed");
        assert!(path.exists(), "save must write the settings file");
        assert!(
            !Settings::load(&path).check_for_updates,
            "false must survive a round trip"
        );

        settings.check_for_updates = true;
        settings
            .save(&path)
            .expect("saving the settings file again must succeed");
        assert!(
            Settings::load(&path).check_for_updates,
            "true must survive a round trip"
        );
    }

    #[test]
    fn settings_missing_file_uses_defaults() {
        let home = TempHome::new("update-settings-missing");
        let path = home.path("missing").join("updates.toml");
        assert!(
            Settings::load(&path).check_for_updates,
            "a missing file must fall back to the default"
        );
    }

    #[test]
    fn settings_corrupt_file_uses_defaults() {
        let home = TempHome::new("update-settings-corrupt");
        let path = home.path("updates.toml");
        fs::write(&path, "not toml [").expect("writing the corrupt fixture must succeed");
        assert!(
            Settings::load(&path).check_for_updates,
            "an unreadable file must fall back to the default"
        );
    }

    /// A save is a plain write, so a torn file must fail safe: the default
    /// (check on) rather than a panic or an accidental opt-out.
    #[test]
    fn settings_truncated_file_uses_defaults() {
        let home = TempHome::new("update-settings-truncated");
        let path = home.path("updates.toml");
        let mut settings = Settings::default();
        settings.check_for_updates = false;
        settings
            .save(&path)
            .expect("saving the settings file must succeed");

        let full = fs::read(&path).expect("the saved settings file must be readable");
        fs::write(&path, &full[..full.len() / 2]).expect("truncating the fixture must succeed");
        assert!(
            Settings::load(&path).check_for_updates,
            "a truncated settings file must load the default instead of panicking"
        );
    }
}
