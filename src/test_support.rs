//! Process-wide isolation for unit tests that write Vespera's state directory.
//! Tests that inspect discovery data use the explicit-ignored entry points, so
//! they never read `XDG_STATE_HOME` while another test overrides it.

use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Environment changes are process-global, so `TempHome` holds this lock for
/// as long as its override is active.
static ENV_LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    /// A second `TempHome` on the same thread would deadlock on `ENV_LOCK`.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

struct ActiveGuard;

impl ActiveGuard {
    fn acquire() -> Self {
        ACTIVE.with(|active| {
            assert!(!active.replace(true), "TempHome is not reentrant");
        });
        ActiveGuard
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        ACTIVE.with(|active| active.set(false));
    }
}

/// Owns a per-test temp directory plus the environment overrides a test needs,
/// restoring every previous value on drop. The guard serializes tests using
/// this harness so their environment overrides never interleave. One instance
/// per test: a second instance on the same thread fails with a clear panic.
pub(crate) struct TempHome {
    path: PathBuf,
    state: PathBuf,
    config_home: Option<PathBuf>,
    config_dirs: Option<PathBuf>,
    /// Every variable this guard changed, with the value before the change.
    previous: Vec<(&'static str, Option<OsString>)>,
    _active: ActiveGuard,
    _guard: MutexGuard<'static, ()>,
}

impl TempHome {
    /// The original harness: a temp state root under the real home, with only
    /// `XDG_STATE_HOME` overridden.
    pub(crate) fn new(name: &str) -> Self {
        let active = ActiveGuard::acquire();
        let guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let home = std::env::var_os("HOME").expect("HOME");
        let path = PathBuf::from(home)
            .join(".cache")
            .join(format!("vespera-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        let state = path.join("state");
        fs::create_dir_all(&state).unwrap();
        let mut previous = Vec::new();
        override_env(
            &mut previous,
            "XDG_STATE_HOME",
            Some(state.as_os_str().to_os_string()),
        );
        TempHome {
            path,
            state,
            config_home: None,
            config_dirs: None,
            previous,
            _active: active,
            _guard: guard,
        }
    }

    /// A discovery-shaped root: `<base>/{config,share,state}` with
    /// `XDG_CONFIG_HOME`, `XDG_CONFIG_DIRS`, and `XDG_STATE_HOME` pointing
    /// inside it, and any inherited `VESPERA_CONFIG` cleared. `HOME` is left
    /// untouched: `src/routing.rs` and `src/discovery.rs` unit tests read it
    /// without this lock, so overriding it here would let their fixtures be
    /// resolved under a temporary home that this guard then deletes. The base
    /// sits outside the real user roots, so a packaged fixture under `share/`
    /// is never user-owned. Use `user_config_path` and `packaged_config_path`
    /// to seed the two configs.
    pub(crate) fn with_config(name: &str) -> Self {
        let active = ActiveGuard::acquire();
        let guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = discovery_base(name);
        let config_home = path.join("config");
        let config_dirs = path.join("share");
        let state = path.join("state");
        for directory in [&config_home, &config_dirs, &state] {
            fs::create_dir_all(directory).unwrap();
        }
        let mut previous = Vec::new();
        for (key, value) in [
            ("XDG_CONFIG_HOME", &config_home),
            ("XDG_CONFIG_DIRS", &config_dirs),
            ("XDG_STATE_HOME", &state),
        ] {
            override_env(&mut previous, key, Some(value.as_os_str().to_os_string()));
        }
        override_env(&mut previous, "VESPERA_CONFIG", None);
        TempHome {
            path,
            state,
            config_home: Some(config_home),
            config_dirs: Some(config_dirs),
            previous,
            _active: active,
            _guard: guard,
        }
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    pub(crate) fn root(&self) -> &Path {
        &self.path
    }

    pub(crate) fn state(&self) -> &Path {
        &self.state
    }

    /// The temporary `$XDG_CONFIG_HOME`; only a `with_config` root has one.
    pub(crate) fn config_home(&self) -> &Path {
        self.config_home
            .as_deref()
            .expect("config_home() requires TempHome::with_config")
    }

    pub(crate) fn config_dirs(&self) -> &Path {
        self.config_dirs
            .as_deref()
            .expect("config_dirs() requires TempHome::with_config")
    }

    /// `$XDG_CONFIG_HOME/umbriel/config.toml`, the path discovery prefers.
    pub(crate) fn user_config_path(&self) -> PathBuf {
        self.config_home().join("umbriel").join("config.toml")
    }

    /// `$XDG_CONFIG_DIRS/umbriel/config.toml`, like a distro-packaged config.
    pub(crate) fn packaged_config_path(&self) -> PathBuf {
        self.config_dirs().join("umbriel").join("config.toml")
    }

    /// Overrides or removes one environment variable for the rest of the
    /// guard. The guard keeps `ENV_LOCK` until drop, which restores every
    /// changed value; tests must keep it alive while they rely on the override.
    pub(crate) fn set_env(&mut self, key: &'static str, value: Option<OsString>) {
        override_env(&mut self.previous, key, value);
    }

    /// Sets `VESPERA_CONFIG` for the rest of the guard; drop restores the value
    /// that predated construction.
    pub(crate) fn set_explicit_config(&self, path: &Path) {
        assert!(
            self.config_home.is_some(),
            "set_explicit_config requires TempHome::with_config"
        );
        // SAFETY: `TempHome` holds `ENV_LOCK` for its whole lifetime, and drop
        // restores `VESPERA_CONFIG` from `previous` while still holding it.
        unsafe {
            std::env::set_var("VESPERA_CONFIG", path);
        }
    }
}

/// Overrides one environment variable and records how to undo it. Callers must
/// hold `ENV_LOCK`.
fn override_env(
    previous: &mut Vec<(&'static str, Option<OsString>)>,
    key: &'static str,
    value: Option<OsString>,
) {
    previous.push((key, std::env::var_os(key)));
    // SAFETY: the caller holds `ENV_LOCK`, which serializes every harness
    // override and keeps them active until `TempHome::drop`.
    unsafe {
        match value {
            Some(value) => std::env::set_var(key, value),
            None => std::env::remove_var(key),
        }
    }
}

/// A base outside the real `HOME` and `XDG_CONFIG_HOME`, so a packaged fixture
/// under `share/` can never be mistaken for a user config even if the real
/// home later moves.
fn discovery_base(name: &str) -> PathBuf {
    let roots: Vec<PathBuf> = ["HOME", "XDG_CONFIG_HOME"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .map(|path| fs::canonicalize(&path).unwrap_or(path))
        .collect();
    for parent in [std::env::temp_dir(), PathBuf::from("/var/tmp")] {
        let parent = fs::canonicalize(&parent).unwrap_or(parent);
        let base = parent.join(format!("vespera-test-{name}-{}", std::process::id()));
        if roots.iter().any(|root| base.starts_with(root)) {
            continue;
        }
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        return base;
    }
    panic!("no temporary directory outside HOME and XDG_CONFIG_HOME is available");
}

impl Drop for TempHome {
    fn drop(&mut self) {
        // SAFETY: see `new`; the guard field is dropped after this body runs.
        for (key, value) in self.previous.drain(..).rev() {
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::TempHome;

    #[test]
    #[should_panic(expected = "TempHome is not reentrant")]
    fn a_second_temp_home_on_one_thread_fails_clearly() {
        let _home = TempHome::new("reentrant-check");
        let _second = TempHome::new("reentrant-check");
    }

    #[test]
    fn with_config_leaves_home_unchanged() {
        let before = std::env::var_os("HOME");
        {
            let _home = TempHome::with_config("home-untouched");
            assert_eq!(
                std::env::var_os("HOME"),
                before,
                "with_config must not override HOME, which unlocked unit tests read"
            );
        }
        assert_eq!(
            std::env::var_os("HOME"),
            before,
            "dropping the guard must leave HOME unchanged"
        );
    }
}
