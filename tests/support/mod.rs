use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Mutex, MutexGuard, OnceLock,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::ComponentHandle;
use slint::platform::PointerEventButton;
use vespera::AppWindow;
use vespera::app::App;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);
static RUN_NONCE: OnceLock<u64> = OnceLock::new();

thread_local! {
    /// The Slint platform is thread-local and can only be installed once per
    /// thread; journeys that construct several Apps call TestApp::build
    /// repeatedly, so install it only the first time on this thread.
    static PLATFORM_INSTALLED: Cell<bool> = const { Cell::new(false) };
}
/// The Slint testing backend and component state are process-global, so UI journeys
/// run one at a time even when the test harness uses multiple threads.
static SERIAL: Mutex<()> = Mutex::new(());

/// Distinguishes runs that reuse a HOME, so state from an interrupted or
/// repeated run is never read.
fn run_nonce() -> u64 {
    *RUN_NONCE.get_or_init(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos() as u64)
            .unwrap_or(0)
    })
}

/// The process's real user roots, sampled once while `SERIAL` is held.
///
/// `XdgHome` swaps `HOME` for a discovery app. Resolving a fixture root before
/// the lock could therefore sample another test's temporary `HOME`; the app's
/// directory is then created under a tree that app removes on drop, and the
/// recreated tree stays behind. Root resolution therefore happens under the
/// lock and caches the real `HOME` here.
struct RealRoots {
    home: PathBuf,
}

static REAL_ROOTS: OnceLock<RealRoots> = OnceLock::new();

/// Caches the real roots. The caller holds `SERIAL`, so no discovery app's
/// temporary `HOME` is installed while the environment is read.
fn real_roots() -> &'static RealRoots {
    REAL_ROOTS.get_or_init(|| RealRoots {
        home: PathBuf::from(std::env::var_os("HOME").expect("HOME")),
    })
}

/// Attaches the production update wiring with a fake fetcher, so a journey
/// exercises the real `check_updates`, `set_check_for_updates`, and
/// `open_release_page` callbacks and can never reach the network.
///
/// A startup check is spawned when the setting is on. The testing backend is
/// initialized without an event loop, so the spawned thread's
/// `slint::invoke_from_event_loop` returns `Err` and its completion is dropped.
/// The fake fetch returns `None` at once and touches nothing, so clearing the
/// busy flag the spawn set restores the quiescent state journeys assert.
fn attach_update_wiring(ui: &AppWindow) {
    vespera::update::attach_update_check(ui, || None);
    ui.set_checking_updates(false);
}

/// Resolves the real roots for a helper that may run before any App exists.
/// Takes `SERIAL` while the cache is still empty, so the sample cannot land
/// inside a discovery app's temporary `HOME`.
fn real_roots_or_lock() -> &'static RealRoots {
    if let Some(roots) = REAL_ROOTS.get() {
        return roots;
    }
    let guard = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let roots = real_roots();
    drop(guard);
    roots
}

/// The fixture root inside the real `$HOME`. Resolves the cache for a caller
/// that does not hold `SERIAL`; tests compare paths they did not build.
pub fn real_test_root() -> PathBuf {
    real_roots_or_lock()
        .home
        .join(".cache")
        .join("vespera-ui-tests")
}

fn state_base() -> PathBuf {
    let base = real_test_root().join("state");
    // Shared roots outlive the App that used them by design, so a run that is
    // interrupted leaves one behind that no later run can reuse. Sweep older
    // entries when the suite first touches the base; a concurrent run keeps its
    // own fresh roots.
    SWEPT.get_or_init(|| sweep_stale_state_roots(&base, STALE_STATE_AGE, SystemTime::now()));
    base
}

/// Roots untouched for a day are leftovers from an earlier run.
const STALE_STATE_AGE: Duration = Duration::from_secs(24 * 60 * 60);
static SWEPT: OnceLock<()> = OnceLock::new();

/// Removes every entry of `base` last modified more than `max_age` before
/// `now`. Missing metadata is ignored: this is opportunistic cleanup of a
/// directory that concurrent runs also use.
pub fn sweep_stale_state_roots(base: &Path, max_age: Duration, now: SystemTime) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let stale = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > max_age);
        if stale {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// The state directory for a run identified by `pid` and `nonce`. The process
/// id separates concurrent test binaries sharing a HOME and the nonce separates
/// repeated runs. Tests use this to simulate state left by another run.
pub fn state_root_for_run(name: &str, pid: u32, nonce: u64) -> PathBuf {
    state_base().join(format!("{name}-{pid}-{nonce:016x}"))
}

/// The state directory shared by apps of one name in this run. Apps built with
/// `with_persisted_ignores` keep it, so ignore decisions survive between them.
fn shared_state_root(name: &str) -> PathBuf {
    state_root_for_run(name, std::process::id(), run_nonce())
}

/// A state directory used by exactly one isolated app.
fn isolated_state_root(name: &str, id: u64) -> PathBuf {
    state_base().join(format!(
        "{name}-{}-{:016x}-{id}",
        std::process::id(),
        run_nonce()
    ))
}

/// The fixture root for a build. The caller holds `SERIAL`, so `HOME` is the
/// real one and the cache is warm.
fn test_root() -> PathBuf {
    let home = real_roots().home.clone();
    home.join(".cache").join("vespera-ui-tests")
}

/// Canonicalizes `path`, or its deepest existing ancestor when the path does
/// not exist yet, so a symlinked temporary root is compared by its target.
fn resolved_path(path: &Path) -> PathBuf {
    if let Ok(resolved) = fs::canonicalize(path) {
        return resolved;
    }
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            resolved_path(parent).join(path.file_name().unwrap_or_default())
        }
        _ => path.to_path_buf(),
    }
}

/// Fixture root outside the user's configuration, for packaged-config tests.
/// `TMPDIR` may itself sit under `$HOME`, so probe the system temporary
/// directory and fall back to `/var/tmp`; a run with no root outside the user
/// config fails loudly instead of silently testing an editable config.
fn outside_home_root() -> PathBuf {
    for candidate in [
        std::env::temp_dir().join("vespera-ui-tests"),
        PathBuf::from("/var/tmp/vespera-ui-tests"),
    ] {
        let resolved = resolved_path(&candidate);
        let roots = ["HOME", "XDG_CONFIG_HOME"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from);
        if roots
            .into_iter()
            .all(|root| !resolved.starts_with(resolved_path(&root)))
        {
            return candidate;
        }
    }
    panic!(
        "no temporary directory outside $HOME and $XDG_CONFIG_HOME is available for packaged-config journeys"
    );
}

/// A state directory reserved for one upcoming `TestApp`, exposed so a test can
/// seed files before construction. `with_seeded_state` keeps what the test
/// writes for that app and removes the directory on drop.
pub struct ReservedState {
    name: String,
    path: PathBuf,
}

impl ReservedState {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// How a `TestApp` gets its state directory.
enum StateMode {
    /// One directory per App, emptied before the build and removed on drop.
    Isolated,
    /// The directory shared by apps of one name in this run, kept on drop.
    Shared,
    /// A directory reserved by the test with seeded contents. Its contents are
    /// kept for the build and removed on drop.
    Seeded(PathBuf),
}

/// Owns `XDG_STATE_HOME` for the lifetime of one `TestApp`, restoring the
/// previous value on drop. An isolated app starts from an empty state root and
/// removes it on drop, so its preview journal, backups, and discovery manifest
/// cannot leak into another app.
struct StateHome {
    path: PathBuf,
    previous: Option<OsString>,
    remove_on_drop: bool,
}

impl StateHome {
    fn create(name: &str, mode: StateMode) -> Self {
        let (path, clear_before, remove_on_drop) = match mode {
            StateMode::Shared => (shared_state_root(name), false, false),
            StateMode::Seeded(path) => (path, false, true),
            StateMode::Isolated => (
                isolated_state_root(name, NEXT_ID.fetch_add(1, Ordering::Relaxed)),
                true,
                true,
            ),
        };
        if clear_before {
            let _ = fs::remove_dir_all(&path);
        }
        fs::create_dir_all(&path).unwrap();
        let previous = std::env::var_os("XDG_STATE_HOME");
        // SAFETY: `TestApp` holds `SERIAL` for its whole lifetime and drops this
        // before releasing it, so no other test thread builds or drops an App
        // while the process-global override is installed.
        unsafe {
            std::env::set_var("XDG_STATE_HOME", &path);
        }
        StateHome {
            path,
            previous,
            remove_on_drop,
        }
    }
}

impl Drop for StateHome {
    fn drop(&mut self) {
        match self.previous.take() {
            // SAFETY: as in StateHome::create; `SERIAL` is still held here
            // because this field drops before the guard.
            Some(value) => unsafe { std::env::set_var("XDG_STATE_HOME", value) },
            None => unsafe { std::env::remove_var("XDG_STATE_HOME") },
        }
        if self.remove_on_drop {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// A temporary XDG layout for discovery journeys. The base lives outside the
/// real user roots, so the packaged fixture under `share/` is not user-owned.
/// Owns `HOME`, `XDG_CONFIG_HOME`, `XDG_CONFIG_DIRS`, `XDG_STATE_HOME`, and any
/// inherited `VESPERA_CONFIG` for the app's lifetime.
struct XdgHome {
    root: PathBuf,
    home: PathBuf,
    config_home: PathBuf,
    config_dirs: PathBuf,
    previous: Vec<(&'static str, Option<OsString>)>,
}

impl XdgHome {
    fn create(name: &str) -> Self {
        let root = outside_home_root().join(format!(
            "{name}-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        let home = root.join("home");
        let config_home = home.join(".config");
        let config_dirs = root.join("share");
        let state = root.join("state");
        for directory in [&home, &config_home, &config_dirs, &state] {
            fs::create_dir_all(directory).unwrap();
        }
        let mut previous = Vec::new();
        for (key, value) in [
            ("HOME", &home),
            ("XDG_CONFIG_HOME", &config_home),
            ("XDG_CONFIG_DIRS", &config_dirs),
            ("XDG_STATE_HOME", &state),
        ] {
            previous.push((key, std::env::var_os(key)));
            // SAFETY: `TestApp` holds `SERIAL` for its whole lifetime and drops
            // this before releasing it, so no other test thread builds or drops
            // an App while the process-global overrides are installed.
            unsafe {
                std::env::set_var(key, value);
            }
        }
        previous.push(("VESPERA_CONFIG", std::env::var_os("VESPERA_CONFIG")));
        // SAFETY: as above.
        unsafe {
            std::env::remove_var("VESPERA_CONFIG");
        }
        Self {
            root,
            home,
            config_home,
            config_dirs,
            previous,
        }
    }

    fn user_config(&self) -> PathBuf {
        self.config_home.join("umbriel").join("config.toml")
    }

    /// Replaces `$XDG_CONFIG_HOME/umbriel` with a symlink to the packaged tree
    /// root, so the preferred user config path is still spelled normally but
    /// resolves outside the user roots. The target file stays absent, which is
    /// what lets a copy offer be computed for it.
    fn link_user_dir_to_packaged_tree(&self) {
        let link = self.config_home.join("umbriel");
        let _ = fs::remove_dir_all(&link);
        std::os::unix::fs::symlink(&self.config_dirs, &link).unwrap();
    }

    fn packaged_config(&self) -> PathBuf {
        self.config_dirs.join("umbriel").join("config.toml")
    }

    /// Sets `$VESPERA_CONFIG` for the rest of the guard; drop restores the
    /// value that predated construction. Create clears any inherited value
    /// first, so other journeys stay hermetic.
    fn set_explicit_env(&self, path: &Path) {
        // SAFETY: `TestApp` holds `SERIAL` for its whole lifetime and drops
        // this guard before releasing it, so no other test thread builds or
        // drops an App while the process-global override is installed.
        unsafe {
            std::env::set_var("VESPERA_CONFIG", path);
        }
    }
}

impl Drop for XdgHome {
    fn drop(&mut self) {
        for (key, value) in self.previous.drain(..).rev() {
            // SAFETY: as in `create`; `TestApp`'s `SERIAL` guard is still held.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A temporary XDG layout whose roots a test can populate before constructing an
/// app. The directories live outside the real user roots and are removed when
/// the guard drops.
pub struct XdgRoots {
    root: PathBuf,
    config_home: PathBuf,
    data_home: PathBuf,
    data_dirs: PathBuf,
}

impl XdgRoots {
    pub fn new(name: &str) -> Self {
        let root = outside_home_root().join(format!(
            "xdg-{name}-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        let config_home = root.join("config");
        let data_home = root.join("data-home");
        let data_dirs = root.join("data-dirs");
        fs::create_dir_all(&config_home).unwrap();
        fs::create_dir_all(data_home.join("applications")).unwrap();
        fs::create_dir_all(&data_dirs).unwrap();
        Self {
            root,
            config_home,
            data_home,
            data_dirs,
        }
    }

    pub fn config_home(&self) -> &Path {
        &self.config_home
    }

    pub fn data_home(&self) -> &Path {
        &self.data_home
    }

    pub fn data_dirs(&self) -> &Path {
        &self.data_dirs
    }
}

impl Drop for XdgRoots {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Installs the roots of an [`XdgRoots`] while `SERIAL` is held and restores the
/// previous environment on drop. Unlike `XdgHome` this does not own `HOME`; the
/// app built with it receives an explicit config path.
struct XdgDataHome {
    previous: Vec<(&'static str, Option<OsString>)>,
}

impl XdgDataHome {
    fn install(config_home: &Path, data_home: &Path, data_dirs: &Path) -> Self {
        let mut previous = Vec::new();
        for (key, value) in [
            (
                "XDG_CONFIG_HOME",
                Some(config_home.as_os_str().to_os_string()),
            ),
            ("XDG_DATA_HOME", Some(data_home.as_os_str().to_os_string())),
            ("XDG_DATA_DIRS", Some(data_dirs.as_os_str().to_os_string())),
            // The plain `mimeapps.list` is the fixture; a desktop-specific name
            // would shadow it.
            ("XDG_CURRENT_DESKTOP", None),
            ("VESPERA_CONFIG", None),
        ] {
            previous.push((key, std::env::var_os(key)));
            // SAFETY: the caller holds `SERIAL` and keeps this guard in the
            // `TestApp` until after every other field drops, so no other journey
            // constructs or samples an app while these roots are installed.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
        Self { previous }
    }
}

impl Drop for XdgDataHome {
    fn drop(&mut self) {
        for (key, value) in self.previous.drain(..).rev() {
            // SAFETY: as in `install`; `TestApp` still holds `SERIAL` here.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

pub struct TestApp {
    pub config: PathBuf,
    pub ui: AppWindow,
    _app: App,
    dir: PathBuf,
    /// The preferred user config and packaged fixture for a discovery-env app.
    user_config: Option<PathBuf>,
    packaged_config: Option<PathBuf>,
    /// Restores `XDG_STATE_HOME` and removes isolated state. Declared before the
    /// guard so the environment is restored while `SERIAL` is still held.
    _state: StateHome,
    /// Restores `HOME` and the XDG roots for a discovery-env app.
    _xdg: Option<XdgHome>,
    /// Restores `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, and `XDG_DATA_DIRS` for an
    /// explicit-root app built by `new_in_section_with_xdg`.
    _xdg_data: Option<XdgDataHome>,
    /// Removes the temporary roots for that app.
    _xdg_roots: Option<XdgRoots>,
    _guard: MutexGuard<'static, ()>,
}

impl TestApp {
    pub fn new(name: &str, config: &str, schema: &str) -> Self {
        Self::with_files(name, config, schema, &[])
    }

    pub fn with_files(name: &str, config: &str, schema: &str, files: &[(&str, &str)]) -> Self {
        Self::build(
            name,
            test_root,
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            files,
        )
    }

    pub fn with_validate(name: &str, config: &str, schema: &str, validate: &str) -> Self {
        Self::build(name, test_root, config, schema, validate, &[])
    }

    /// Like `with_files`, but keeps the discovery ignore manifest between Apps.
    pub fn with_persisted_ignores(
        name: &str,
        config: &str,
        schema: &str,
        files: &[(&str, &str)],
    ) -> Self {
        Self::build_with_state(
            name,
            test_root,
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            files,
            StateMode::Shared,
            None,
            false,
        )
    }

    /// Reserves the state directory for one upcoming App so a test can seed it
    /// before construction. `with_seeded_state` keeps what the test writes for
    /// that app; the directory is removed on drop.
    pub fn reserve_state(name: &str) -> ReservedState {
        ReservedState {
            name: name.to_string(),
            path: isolated_state_root(name, NEXT_ID.fetch_add(1, Ordering::Relaxed)),
        }
    }

    /// Constructed in a reserved state directory with state the test seeds.
    /// `seed` runs after the fixture config and `files` are written and before
    /// the app is constructed; it receives the state root and the real config
    /// path, so it can write a save transaction marker whose target names the
    /// file the app will load, or a preview journal the app must recover.
    pub fn with_seeded_state<F>(
        state: ReservedState,
        config: &str,
        schema: &str,
        validate: &str,
        files: &[(&str, &str)],
        seed: F,
    ) -> Self
    where
        F: FnOnce(&Path, &Path),
    {
        let ReservedState { name, path } = state;
        Self::build_with_state_seed(
            &name,
            test_root,
            config,
            schema,
            validate,
            files,
            StateMode::Seeded(path),
            None,
            false,
            seed,
        )
    }

    /// A config outside the user's home, like a packaged system config.
    pub fn new_outside_home(name: &str, config: &str, schema: &str) -> Self {
        Self::build(
            name,
            outside_home_root,
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            &[],
        )
    }

    /// A config outside the user's home opened directly on one section, like
    /// `vespera --section <id>`. A read-only config resolves a requested
    /// section through the same visibility gate as the sidebar.
    pub fn new_outside_home_in_section(
        name: &str,
        config: &str,
        schema: &str,
        section: &str,
    ) -> Self {
        Self::build_with_state(
            name,
            outside_home_root,
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            &[],
            StateMode::Isolated,
            Some(section),
            false,
        )
    }

    /// A config chosen by discovery inside a temporary `HOME`/XDG layout.
    /// `user` seeds `$XDG_CONFIG_HOME/umbriel/config.toml`; `packaged` seeds
    /// `$XDG_CONFIG_DIRS/umbriel/config.toml`. With `explicit`, the app gets
    /// the packaged path as `--config` instead of discovering a root.
    pub fn new_discovered(
        name: &str,
        user: Option<&str>,
        packaged: Option<&str>,
        schema: &str,
        explicit: bool,
    ) -> Self {
        Self::new_discovered_with(name, user, packaged, schema, explicit, false, false)
    }

    /// A discovery layout whose preferred user config path is not user-owned:
    /// `$XDG_CONFIG_HOME/umbriel` is a symlink into the packaged
    /// `$XDG_CONFIG_DIRS` tree, so `$XDG_CONFIG_HOME/umbriel/config.toml`
    /// resolves outside the user roots and stays absent. A copy offer must not
    /// be computed for a target that creation would refuse.
    pub fn new_discovered_with_unowned_user_config(
        name: &str,
        packaged: &str,
        schema: &str,
    ) -> Self {
        Self::new_discovered_with(name, None, Some(packaged), schema, false, false, true)
    }

    /// A root pinned through `$VESPERA_CONFIG`, with the app constructed from
    /// `App::new(None, ..)` like a shell-exported path. `packaged` seeds a
    /// fixture outside the user roots, so only the pin keeps it selected.
    pub fn new_discovered_from_environment(name: &str, packaged: &str, schema: &str) -> Self {
        Self::new_discovered_with(name, None, Some(packaged), schema, false, true, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn new_discovered_with(
        name: &str,
        user: Option<&str>,
        packaged: Option<&str>,
        schema: &str,
        explicit: bool,
        environment: bool,
        unowned_user_config: bool,
    ) -> Self {
        assert!(
            user.is_some() || packaged.is_some(),
            "new_discovered needs at least one config fixture"
        );
        assert!(
            !explicit || packaged.is_some(),
            "an explicit config needs the packaged fixture"
        );
        assert!(
            !environment || (packaged.is_some() && !explicit),
            "an environment pin needs the packaged fixture and no --config argument"
        );
        assert!(
            !unowned_user_config || user.is_none(),
            "an unowned user config path cannot also seed a user config"
        );
        let guard = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !PLATFORM_INSTALLED.with(|installed| installed.replace(true)) {
            i_slint_backend_testing::init_no_event_loop();
        }
        // Cache the real roots before `XdgHome` installs a temporary `HOME`.
        real_roots();
        let env = XdgHome::create(name);
        let state = StateHome::create(name, StateMode::Isolated);

        let user_path = env.user_config();
        let packaged_path = env.packaged_config();
        assert!(
            !packaged_path.starts_with(&env.home),
            "the packaged fixture must sit outside the temporary HOME"
        );
        if unowned_user_config {
            env.link_user_dir_to_packaged_tree();
        }
        if let Some(text) = user {
            write_config(&user_path, text);
        }
        if let Some(text) = packaged {
            write_config(&packaged_path, text);
        }
        if environment {
            env.set_explicit_env(&packaged_path);
        }
        let dir = if packaged.is_some() {
            packaged_path
                .parent()
                .expect("the packaged config has a parent")
                .to_path_buf()
        } else {
            user_path
                .parent()
                .expect("the user config has a parent")
                .to_path_buf()
        };
        fs::create_dir_all(&dir).unwrap();
        let fake = write_fixtures(&dir, schema, r#"{"valid":true,"diagnostics":[]}"#);

        let config_arg = explicit.then(|| packaged_path.clone());
        let selected = config_arg.clone().unwrap_or_else(|| {
            if user_path.exists() {
                user_path.clone()
            } else if packaged_path.exists() {
                packaged_path.clone()
            } else {
                user_path.clone()
            }
        });
        let app = App::new(config_arg, Some(fake), None, None, false);
        let ui = AppWindow::new().unwrap();
        app.attach(&ui);
        // Start at the documented minimum. The testing backend's 800x600
        // fallback is narrower than Theme.window-min-width, which no user can
        // produce.
        ui.window().set_size(slint::PhysicalSize::new(920, 600));
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));
        attach_update_wiring(&ui);

        TestApp {
            config: selected,
            ui,
            _app: app,
            dir,
            user_config: Some(user_path),
            packaged_config: Some(packaged_path),
            _state: state,
            _xdg: Some(env),
            _xdg_data: None,
            _xdg_roots: None,
            _guard: guard,
        }
    }

    /// The preferred user config for a `new_discovered` app.
    pub fn user_config_path(&self) -> PathBuf {
        self.user_config.clone().expect("not a new_discovered app")
    }

    /// The packaged fixture for a `new_discovered` app.
    pub fn packaged_config_path(&self) -> PathBuf {
        self.packaged_config
            .clone()
            .expect("not a new_discovered app")
    }

    /// A config inside the user's home opened directly on one section, like
    /// `vespera --section <id>` with Advanced off.
    pub fn new_in_section(name: &str, config: &str, schema: &str, section: &str) -> Self {
        Self::build_with_state(
            name,
            test_root,
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            &[],
            StateMode::Isolated,
            Some(section),
            false,
        )
    }

    /// Like `new_in_section`, but installs `roots` as the XDG config/data layout
    /// only after `SERIAL` is held, then constructs the app before releasing it.
    /// `roots` is kept by the app and removed on drop. Use this for a page that
    /// loads during `App::attach`, where installing the environment after
    /// construction would race another live `TestApp`.
    pub fn new_in_section_with_xdg(
        name: &str,
        config: &str,
        schema: &str,
        section: &str,
        roots: XdgRoots,
    ) -> Self {
        let config_home = roots.config_home().to_path_buf();
        let data_home = roots.data_home().to_path_buf();
        let data_dirs = roots.data_dirs().to_path_buf();
        let slot: std::rc::Rc<std::cell::RefCell<Option<XdgDataHome>>> =
            std::rc::Rc::new(std::cell::RefCell::new(None));
        let seed_slot = std::rc::Rc::clone(&slot);
        let mut app = Self::build_with_state_seed(
            name,
            test_root,
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            &[],
            StateMode::Isolated,
            Some(section),
            false,
            move |_, _| {
                *seed_slot.borrow_mut() =
                    Some(XdgDataHome::install(&config_home, &data_home, &data_dirs));
            },
        );
        app._xdg_data = slot.borrow_mut().take();
        app._xdg_roots = Some(roots);
        app
    }

    /// Like `new_in_section` with Advanced enabled, like
    /// `vespera --section <id> --advanced`. Used for pages that Advanced
    /// reveals, such as Raw TOML.
    pub fn new_in_section_advanced(name: &str, config: &str, schema: &str, section: &str) -> Self {
        Self::build_with_state(
            name,
            test_root,
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            &[],
            StateMode::Isolated,
            Some(section),
            true,
        )
    }

    /// `resolve_root` runs only after `SERIAL` is held, so a fixture root can
    /// never be sampled from another test's temporary `HOME`.
    fn build(
        name: &str,
        resolve_root: impl FnOnce() -> PathBuf,
        config: &str,
        schema: &str,
        validate: &str,
        files: &[(&str, &str)],
    ) -> Self {
        Self::build_with_state(
            name,
            resolve_root,
            config,
            schema,
            validate,
            files,
            StateMode::Isolated,
            None,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build_with_state(
        name: &str,
        resolve_root: impl FnOnce() -> PathBuf,
        config: &str,
        schema: &str,
        validate: &str,
        files: &[(&str, &str)],
        state_mode: StateMode,
        section: Option<&str>,
        advanced: bool,
    ) -> Self {
        Self::build_with_state_seed(
            name,
            resolve_root,
            config,
            schema,
            validate,
            files,
            state_mode,
            section,
            advanced,
            |_, _| {},
        )
    }

    /// Like `build_with_state`, but runs `seed(state_root, config_path)` after
    /// the fixture files exist and before `App::new`, so a test can write state
    /// that names the real config path (such as a save transaction marker).
    #[allow(clippy::too_many_arguments)]
    fn build_with_state_seed<F>(
        name: &str,
        resolve_root: impl FnOnce() -> PathBuf,
        config: &str,
        schema: &str,
        validate: &str,
        files: &[(&str, &str)],
        state_mode: StateMode,
        section: Option<&str>,
        advanced: bool,
        seed: F,
    ) -> Self
    where
        F: FnOnce(&Path, &Path),
    {
        let guard = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !PLATFORM_INSTALLED.with(|installed| installed.replace(true)) {
            i_slint_backend_testing::init_no_event_loop();
        }
        // Cache the real roots before any temporary `HOME` can exist, then
        // resolve the fixture root under the lock.
        real_roots();
        let root = resolve_root();
        let state = StateHome::create(name, state_mode);

        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = root.join(format!("{name}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let config_path = dir.join("config.toml");
        fs::write(&config_path, config).unwrap();
        for (name, content) in files {
            let path = dir.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        let fake = write_fixtures(&dir, schema, validate);

        seed(&state.path, &config_path);

        let app = App::new(
            Some(config_path.clone()),
            Some(fake.clone()),
            section.map(str::to_string),
            None,
            advanced,
        );
        let ui = AppWindow::new().unwrap();
        app.attach(&ui);
        // Start at the documented minimum; see `new_discovered`.
        ui.window().set_size(slint::PhysicalSize::new(920, 600));
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));
        attach_update_wiring(&ui);

        TestApp {
            config: config_path,
            ui,
            _app: app,
            dir,
            user_config: None,
            packaged_config: None,
            _state: state,
            _xdg: None,
            _xdg_data: None,
            _xdg_roots: None,
            _guard: guard,
        }
    }

    pub fn find_button_opt(&self, label: &str) -> Option<ElementHandle> {
        ElementQuery::from_root(&self.ui)
            .match_accessible_role(AccessibleRole::Button)
            .match_accessible_label(label)
            .find_first()
    }

    pub fn find_button(&self, label: &str) -> ElementHandle {
        self.find_button_opt(label)
            .unwrap_or_else(|| panic!("button {label:?} not found"))
    }

    /// Finds a catalog action button. When the action is below the visible
    /// fold, narrows the catalog through the keybind editor's merged Action
    /// field, which is the catalog search box and the action draft at once.
    ///
    /// Searching rewrites that shared field, so capture the caller's draft and
    /// put it back before returning; otherwise a catalog click would also
    /// change the action text and the composer's `previous_text`.
    pub fn find_action(&self, label: &str) -> ElementHandle {
        if let Some(button) = self.find_button_opt(label) {
            return button;
        }
        let draft = self
            .find_text_input_opt("Action")
            .and_then(|field| field.accessible_value().map(|value| value.to_string()));
        let query = label.split_whitespace().next().unwrap_or(label);
        self.type_into("Action", query);
        let button = self.find_button(label);
        if let Some(draft) = draft {
            self.type_into("Action", &draft);
        }
        button
    }

    pub fn click_action(&self, label: &str) {
        self.find_action(label).invoke_accessible_default_action();
    }

    pub fn find_sidebar(&self, label: &str) -> ElementHandle {
        ElementQuery::from_root(&self.ui)
            .match_type_name("SidebarItem")
            .match_accessible_label(label)
            .find_first()
            .unwrap_or_else(|| panic!("sidebar item {label:?} not found"))
    }

    pub fn click_sidebar(&self, label: &str) {
        self.find_sidebar(label)
            .mock_single_click(PointerEventButton::Left);
    }

    /// Shows a page through the same `select-section` callback a `SidebarItem`
    /// click invokes. A row clipped by the sidebar scroll viewport cannot be
    /// clicked: the testing backend materializes only a sliver of a row whose
    /// center lies below the viewport, and `mock_single_click` targets the
    /// element center, so the click never lands. Journeys that only need the
    /// page use this; journeys that exercise pointer behaviour still click.
    pub fn show_section(&self, id: &str) {
        self.ui.invoke_select_section(id.into());
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(250));
    }

    pub fn find_switch(&self, label: &str) -> ElementHandle {
        ElementQuery::from_root(&self.ui)
            .match_accessible_role(AccessibleRole::Switch)
            .match_accessible_label(label)
            .find_first()
            .unwrap_or_else(|| panic!("switch {label:?} not found"))
    }

    pub fn find_combobox(&self, label: &str) -> ElementHandle {
        ElementQuery::from_root(&self.ui)
            .match_accessible_role(AccessibleRole::Combobox)
            .match_accessible_label(label)
            .find_first()
            .unwrap_or_else(|| panic!("combobox {label:?} not found"))
    }

    pub fn find_slider(&self, label: &str) -> ElementHandle {
        ElementQuery::from_root(&self.ui)
            .match_accessible_role(AccessibleRole::Slider)
            .match_accessible_label(label)
            .find_first()
            .unwrap_or_else(|| panic!("slider {label:?} not found"))
    }

    pub fn find_group_header(&self, label: &str) -> ElementHandle {
        ElementHandle::find_by_element_id(&self.ui, "SettingGroupPanel::group_header")
            .find(|element| element.accessible_label().as_deref() == Some(label))
            .unwrap_or_else(|| panic!("group header {label:?} not found"))
    }

    pub fn find_group_tab(&self, label: &str) -> ElementHandle {
        ElementQuery::from_root(&self.ui)
            .match_type_name("ToolButton")
            .match_accessible_label(label)
            .find_first()
            .unwrap_or_else(|| panic!("group tab {label:?} not found"))
    }

    pub fn find_rule(&self, label: &str) -> ElementHandle {
        ElementQuery::from_root(&self.ui)
            .match_type_name("RuleRow")
            .match_accessible_label(label)
            .find_first()
            .unwrap_or_else(|| panic!("rule row {label:?} not found"))
    }

    pub fn find_editor(&self, label: &str) -> ElementHandle {
        ElementQuery::from_root(&self.ui)
            .match_accessible_label(label)
            .match_predicate(|element| element.type_name().as_deref() == Some("TextInput"))
            .find_first()
            .unwrap_or_else(|| panic!("editor {label:?} not found"))
    }

    pub fn find_diagnostic(&self, label: &str) -> ElementHandle {
        ElementQuery::from_root(&self.ui)
            .match_type_name("DiagnosticEntry")
            .match_accessible_label(label)
            .find_first()
            .unwrap_or_else(|| panic!("diagnostic {label:?} not found"))
    }

    pub fn find_text_input_opt(&self, label: &str) -> Option<ElementHandle> {
        ElementQuery::from_root(&self.ui)
            .match_accessible_role(AccessibleRole::TextInput)
            .match_accessible_label(label)
            .find_first()
    }

    pub fn find_text_input(&self, label: &str) -> ElementHandle {
        self.find_text_input_opt(label)
            .unwrap_or_else(|| panic!("text input {label:?} not found"))
    }

    /// Calls the app made to the fake `umbriel config set/unset` branch.
    pub fn preview_calls(&self) -> String {
        fs::read_to_string(self.dir.join("calls.log")).unwrap_or_default()
    }

    /// Replaces the fake `umbriel windows --json` and `workspaces --json`
    /// payloads. Live rule matching reads both after `Refresh`, so seed them
    /// together to keep workspace layouts and window membership in step.
    pub fn seed_live_windows_and_workspaces(&self, windows: &str, workspaces: &str) {
        fs::write(self.dir.join("windows.json"), windows).unwrap();
        fs::write(self.dir.join("workspaces.json"), workspaces).unwrap();
    }

    /// The `XDG_STATE_HOME` this App was built with.
    pub fn state_root(&self) -> &Path {
        &self._state.path
    }

    /// The directory holding this app's fake `umbriel` script and JSON
    /// fixtures. Tests use it to stage a different `validate.json`.
    pub fn fixture_dir(&self) -> &Path {
        &self.dir
    }

    /// Replaces this app's fake `umbriel` script. Tests use it to make a
    /// specific subcommand fail or report a prior override.
    pub fn write_fake_umbriel(&self, script: &str) {
        write_executable(&self.dir.join("umbriel"), script);
    }

    /// Installs a fake `umbriel` whose `config get` reports `prior_json` with
    /// `override: true`, so the next preview captures a restore backup. When
    /// `fail_restore` is set, `config set` and `config unset` log their call
    /// and exit non-zero instead of succeeding.
    pub fn install_override_fake(&self, prior_json: &str, fail_restore: bool) {
        let mut script = FAKE_UMBRIEL.to_string();
        let get_branch = r#"get) printf '%s\n' '{"value":null,"override":false}' ;;"#;
        assert!(
            script.contains(get_branch),
            "the base fake umbriel script changed; update install_override_fake"
        );
        script = script.replace(
            get_branch,
            &format!(r#"get) printf '%s\n' '{{"value":{prior_json},"override":true}}' ;;"#),
        );
        if fail_restore {
            let set_branch = r#"set) shift 2; printf 'set %s\n' "$*" >> "$dir/calls.log" ;;"#;
            let unset_branch = r#"unset) shift 2; printf 'unset %s\n' "$*" >> "$dir/calls.log" ;;"#;
            assert!(
                script.contains(set_branch) && script.contains(unset_branch),
                "the base fake umbriel script changed; update install_override_fake"
            );
            script = script.replace(
                set_branch,
                r#"set) shift 2; printf 'set %s\n' "$*" >> "$dir/calls.log"; exit 1 ;;"#,
            );
            script = script.replace(
                unset_branch,
                r#"unset) shift 2; printf 'unset %s\n' "$*" >> "$dir/calls.log"; exit 1 ;;"#,
            );
        }
        self.write_fake_umbriel(&script);
    }

    pub fn type_into(&self, label: &str, text: &str) {
        let input = self.find_text_input(label);
        input.set_accessible_value(text);
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn write_config(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Writes the JSON fixtures and fake `umbriel` into `dir` and returns its path.
fn write_fixtures(dir: &Path, schema: &str, validate: &str) -> PathBuf {
    fs::write(dir.join("schema.json"), schema).unwrap();
    fs::write(dir.join("validate.json"), validate).unwrap();
    fs::write(dir.join("windows.json"), "[]").unwrap();
    fs::write(dir.join("layers.json"), "[]").unwrap();
    fs::write(dir.join("outputs.json"), "[]").unwrap();
    fs::write(
        dir.join("effects.json"),
        r#"{"presets":[],"pools":[],"cursor":{},"owners":[]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("workspaces.json"),
        r#"[{"id":"DP-2:1","name":"main","index":1,"active":true},{"id":"DP-2:2","name":"social","index":2,"active":false},{"id":"DP-2:3","name":"game","index":3,"active":false}]"#,
    )
    .unwrap();
    fs::write(dir.join("actions.txt"), ACTIONS_HELP).unwrap();

    let fake = dir.join("umbriel");
    write_executable(&fake, FAKE_UMBRIEL);
    fake
}

fn write_executable(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, body).unwrap();
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).unwrap();
}

const FAKE_UMBRIEL: &str = r#"#!/bin/sh
dir=$(dirname "$0")
case "$1" in
  --version) printf '%s\n' 'umbriel 9.9.9' ;;
  config)
    case "$2" in
      schema) cat "$dir/schema.json" ;;
      validate) cat "$dir/validate.json" ;;
      get) printf '%s\n' '{"value":null,"override":false}' ;;
      set) shift 2; printf 'set %s\n' "$*" >> "$dir/calls.log" ;;
      unset) shift 2; printf 'unset %s\n' "$*" >> "$dir/calls.log" ;;
    esac ;;
  windows) cat "$dir/windows.json" ;;
  layers) cat "$dir/layers.json" ;;
  outputs) cat "$dir/outputs.json" ;;
  workspaces) cat "$dir/workspaces.json" ;;
  effects) cat "$dir/effects.json" ;;
  msg) cat "$dir/actions.txt" ;;
  *) exit 1 ;;
esac
"#;

const ACTIONS_HELP: &str = r#"Usage: umbriel msg <action> [arguments]

Apps:
  spawn <cmd...>                        Run a command
  spawn-floating <cmd...>               Run a command whose first window opens floating

Screencasting:
  screencast-set-output [<output>]      Set the screencast output

Focus:
  window-focus <window-id>              Focus a window

Workspaces:
  workspace-switch <workspace> [--output <output>]  Switch to a workspace

Move & size:
  window-move <left|right|top|bottom|top_left|top_right|bottom_left|bottom_right>  Move the focused window

Windows:
  close-window                          Close the focused window

Layout:
  output-focus-next                     Focus the next output
  column-focus-tab <index>              Focus a tab by index
  layout-set <scrolling|dwindle|master|stacking|toggle [mode1 mode2 ...]>  Set the layout mode

Extents & display:
  window-modify-primary-extent <delta>  Grow or shrink the focused window's primary extent
  window-set-primary-extent <fraction>  Set the focused window's primary extent
  output-sdr-white <nits> [--output <output>]  Set an output's SDR white level

Effects:
  effect-border-cycle [<pool>] [--window <window-id>]  Cycle a border effect pool
  effect-screen-cycle [<pool>] [--output <output>]  Cycle a screen effect pool
  effect-border-set <name> [--window <window-id>]  Set a border effect preset

Scratchpads:
  scratchpad-toggle [<scratchpad>]  Toggle a scratchpad
"#;

/// Regression: a fixture root resolved while another test owns a discovery app
/// must not come from that app's temporary `HOME`. Before the fix, `with_files`
/// resolved `test_root()` before `SERIAL`, so a plain app built from a second
/// thread landed under the discovery app's temporary tree, which that app then
/// removed; the recreated directories stayed behind under `/tmp`.
#[test]
fn a_plain_app_on_another_thread_resolves_the_real_home() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "general.mod_key", "type": "enum", "values": ["Super", "Alt"], "default": "Super"}
        ]
    }"#;
    let real_root = real_test_root();
    let real_home = real_roots().home.clone();
    let discovery = TestApp::new_discovered(
        "home-leak-owner",
        None,
        Some("[general]\nmod_key = \"Super\"\n"),
        schema,
        false,
    );
    assert!(
        !discovery.config.starts_with(&real_root),
        "the discovery app must own a temporary HOME for this regression: {:?}",
        discovery.config
    );
    assert_ne!(
        PathBuf::from(std::env::var_os("HOME").expect("HOME")),
        real_home,
        "the discovery app must install its temporary HOME"
    );

    // The second thread blocks on `SERIAL`; the root it resolves afterwards
    // must be the real one, and its config must stay editable.
    let handle = std::thread::spawn(move || {
        let plain = TestApp::with_files("home-leak-plain", "[general]\n", schema, &[]);
        (plain.config.clone(), plain.ui.get_editing_enabled())
    });
    drop(discovery);
    let (config, editing_enabled) = handle.join().expect("the second-thread app builds");

    assert!(
        config.starts_with(&real_root),
        "the plain app resolved its root outside the real test root: {config:?} not under {real_root:?}"
    );
    assert!(
        editing_enabled,
        "a config under the real test root must stay editable: {config:?}"
    );
}
