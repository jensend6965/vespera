use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Mutex, MutexGuard, OnceLock,
    atomic::{AtomicU64, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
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

fn state_base() -> PathBuf {
    test_root().join("state")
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

fn test_root() -> PathBuf {
    let home = std::env::var_os("HOME").expect("HOME");
    PathBuf::from(home).join(".cache").join("vespera-ui-tests")
}

/// Fixture root outside the user's home, for packaged-config tests. Derived from
/// the system temporary directory so the suite never depends on an
/// agent-environment path.
fn outside_home_root() -> PathBuf {
    std::env::temp_dir().join("vespera-ui-tests")
}

/// A state directory reserved for one upcoming `TestApp`, exposed so a test can
/// seed files before construction. The build clears the directory first, so a
/// reserved root only carries state that the test writes for that app.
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
    /// A directory reserved by the test, emptied before the build.
    Reserved(PathBuf),
    /// A reserved directory the test seeds before the build. Its contents are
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
            StateMode::Reserved(path) => (path, true, true),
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

pub struct TestApp {
    pub config: PathBuf,
    pub ui: AppWindow,
    _app: App,
    dir: PathBuf,
    /// Restores `XDG_STATE_HOME` and removes isolated state. Declared before the
    /// guard so the environment is restored while `SERIAL` is still held.
    _state: StateHome,
    _guard: MutexGuard<'static, ()>,
}

impl TestApp {
    pub fn new(name: &str, config: &str, schema: &str) -> Self {
        Self::with_files(name, config, schema, &[])
    }

    pub fn with_files(name: &str, config: &str, schema: &str, files: &[(&str, &str)]) -> Self {
        Self::build(
            name,
            test_root(),
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            files,
        )
    }

    pub fn with_validate(name: &str, config: &str, schema: &str, validate: &str) -> Self {
        Self::build(name, test_root(), config, schema, validate, &[])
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
            test_root(),
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            files,
            StateMode::Shared,
            None,
            false,
        )
    }

    /// Reserves the state directory for one isolated App so a test can seed or
    /// inspect it before construction. The build clears the directory first.
    pub fn reserve_state(name: &str) -> ReservedState {
        ReservedState {
            name: name.to_string(),
            path: isolated_state_root(name, NEXT_ID.fetch_add(1, Ordering::Relaxed)),
        }
    }

    /// Like `with_files`, but constructed in a reserved state directory.
    pub fn with_reserved_state(
        state: ReservedState,
        config: &str,
        schema: &str,
        files: &[(&str, &str)],
    ) -> Self {
        let ReservedState { name, path } = state;
        Self::build_with_state(
            &name,
            test_root(),
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            files,
            StateMode::Reserved(path),
            None,
            false,
        )
    }

    /// Like `with_reserved_state`, but preserves state the test seeded in the
    /// reserved directory. `seed` runs after the fixture config and `files` are
    /// written and before the app is constructed; it receives the state root
    /// and the real config path, so it can write a save transaction marker
    /// whose target names the file the app will load.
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
            test_root(),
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
            outside_home_root(),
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
            outside_home_root(),
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            &[],
            StateMode::Isolated,
            Some(section),
            false,
        )
    }

    /// A config inside the user's home opened directly on one section, like
    /// `vespera --section <id>` with Advanced off.
    pub fn new_in_section(name: &str, config: &str, schema: &str, section: &str) -> Self {
        Self::build_with_state(
            name,
            test_root(),
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            &[],
            StateMode::Isolated,
            Some(section),
            false,
        )
    }

    /// Like `new_in_section` with Advanced enabled, like
    /// `vespera --section <id> --advanced`. Used for pages that Advanced
    /// reveals, such as Raw TOML.
    pub fn new_in_section_advanced(name: &str, config: &str, schema: &str, section: &str) -> Self {
        Self::build_with_state(
            name,
            test_root(),
            config,
            schema,
            r#"{"valid":true,"diagnostics":[]}"#,
            &[],
            StateMode::Isolated,
            Some(section),
            true,
        )
    }

    fn build(
        name: &str,
        root: PathBuf,
        config: &str,
        schema: &str,
        validate: &str,
        files: &[(&str, &str)],
    ) -> Self {
        Self::build_with_state(
            name,
            root,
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
        root: PathBuf,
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
            root,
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
        root: PathBuf,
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

        TestApp {
            config: config_path,
            ui,
            _app: app,
            dir,
            _state: state,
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
    /// fold, narrows the catalog search to the action's first token.
    pub fn find_action(&self, label: &str) -> ElementHandle {
        if let Some(button) = self.find_button_opt(label) {
            return button;
        }
        let query = label.split_whitespace().next().unwrap_or(label);
        self.type_into("Find an action", query);
        self.find_button(label)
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
