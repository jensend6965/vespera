use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;

use fuzzy_matcher::FuzzyMatcher;
use fuzzy_matcher::skim::SkimMatcherV2;
use regex::Regex;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use toml::Value;

use crate::config::{self, ConfigModel};
use crate::dependencies;
use crate::desktop_entries::{self, AppCategory, DesktopApp};
use crate::discovery::{self, UnloadedRules};
use crate::edit::{self, EditSession, SaveError};
use crate::export;
use crate::file_picker;
use crate::metadata;
use crate::mimeapps::{MimeAppsFile, MimeAppsUndo};
use crate::routing::{self, Routing};
use crate::schema::{OptionDef, SchemaDoc};
use crate::theme::Palette;
use crate::toml_syntax;
use crate::umbriel;
use crate::watch::ConfigWatch;
use crate::{
    ActionArgItem, ActionItem, AppWindow, ConfigFileItem, DefaultAppChoice, DefaultAppItem,
    DiagItem, DiscoveredRuleItem, KeybindItem, RawFileItem, RouteItem, RowItem, RuleItem,
    SectionItem, SettingGroup, Theme, WindowPickItem,
};

#[derive(Clone)]
pub struct App {
    inner: Rc<RefCell<State>>,
    groups_model: Rc<VecModel<SettingGroup>>,
    action_args_model: Rc<VecModel<ActionArgItem>>,
    raw_highlight: Rc<RefCell<RawHighlightCache>>,
}

/// Remembers the raw text whose gutter and token models are currently applied.
///
/// Every derived value is a pure function of the content, so an unchanged text cannot
/// need a rebuild. The cache is shared by `App` clones rather than duplicated, and it
/// describes one window's models, so `attach` clears it for a newly attached window.
#[derive(Default)]
struct RawHighlightCache {
    applied: Option<String>,
}

impl RawHighlightCache {
    fn needs_update(&self, content: &str) -> bool {
        self.applied.as_deref() != Some(content)
    }

    fn mark(&mut self, content: &str) {
        self.applied = Some(content.to_string());
    }

    fn clear(&mut self) {
        self.applied = None;
    }
}

struct ActionComposer {
    name: String,
    usage: String,
    args: Vec<umbriel::ActionArg>,
    values: Vec<String>,
    name_mode: Vec<bool>,
    presets: Vec<Vec<String>>,
    custom: Vec<bool>,
    previous_text: String,
}

enum KeybindEditor {
    New {
        previous_selection: Option<String>,
    },
    Existing {
        chord: String,
        previous_selection: Option<String>,
    },
    Rename {
        chord: String,
        previous_selection: Option<String>,
    },
}

impl KeybindEditor {
    fn previous_selection(&self) -> Option<String> {
        match self {
            Self::New { previous_selection }
            | Self::Existing {
                previous_selection, ..
            }
            | Self::Rename {
                previous_selection, ..
            } => previous_selection.clone(),
        }
    }

    fn is_new(&self) -> bool {
        matches!(self, Self::New { .. })
    }

    fn is_rename(&self) -> bool {
        matches!(self, Self::Rename { .. })
    }

    fn chord(&self) -> Option<&str> {
        match self {
            Self::New { .. } => None,
            Self::Existing { chord, .. } | Self::Rename { chord, .. } => Some(chord),
        }
    }
}

/// The packaged configuration offered for copying into the user config path.
///
/// Only the main file is copied; `notice` names includes that stay behind.
#[derive(Clone)]
struct CopyOffer {
    source: PathBuf,
    target: PathBuf,
    notice: String,
}

/// Lazy Default Apps page state. Discovery runs only when the section opens, not
/// at startup, and the page never joins the TOML pending-edit machinery.
#[derive(Default)]
struct DefaultAppsState {
    file: Option<MimeAppsFile>,
    apps: Vec<DesktopApp>,
    undo: Option<MimeAppsUndo>,
    ready: bool,
    error: String,
}

struct DefaultAppCategory {
    key: &'static str,
    label: &'static str,
    category: AppCategory,
}

/// Curated categories in display order. The stable key is what the UI passes back
/// when a row chooses an application.
const DEFAULT_APP_CATEGORIES: [DefaultAppCategory; 10] = [
    DefaultAppCategory {
        key: "web",
        label: "Web browser",
        category: AppCategory::Web,
    },
    DefaultAppCategory {
        key: "mail",
        label: "Mail",
        category: AppCategory::Mail,
    },
    DefaultAppCategory {
        key: "files",
        label: "File manager",
        category: AppCategory::Files,
    },
    DefaultAppCategory {
        key: "terminal",
        label: "Terminal",
        category: AppCategory::Terminal,
    },
    DefaultAppCategory {
        key: "text_editor",
        label: "Text editor",
        category: AppCategory::TextEditor,
    },
    DefaultAppCategory {
        key: "images",
        label: "Image viewer",
        category: AppCategory::Images,
    },
    DefaultAppCategory {
        key: "video",
        label: "Video player",
        category: AppCategory::Video,
    },
    DefaultAppCategory {
        key: "music",
        label: "Music player",
        category: AppCategory::Music,
    },
    DefaultAppCategory {
        key: "calendar",
        label: "Calendar",
        category: AppCategory::Calendar,
    },
    DefaultAppCategory {
        key: "pdf",
        label: "PDF viewer",
        category: AppCategory::Pdf,
    },
];

struct State {
    binary: PathBuf,
    schema: SchemaDoc,
    schema_error: Option<String>,
    config: ConfigModel,
    /// An explicit or environment selection is never promoted over.
    config_pinned: bool,
    /// How the selected root was discovered, for the Dashboard summary.
    config_source: umbriel::ConfigSource,
    watch: ConfigWatch,
    external_changes: Vec<PathBuf>,
    routing: Routing,
    routing_error: String,
    route_drafts: HashMap<String, String>,
    route_picker: Option<String>,
    discovered_rules: Vec<UnloadedRules>,
    config_files: Vec<discovery::ConfigFileInfo>,
    discovery_open: bool,
    discovery_ignored: bool,
    discovery_error: String,
    diagnostics: Vec<DiagItem>,
    version: String,
    current_section: String,
    query: String,
    show_advanced: bool,
    selected_rule: usize,
    rule_add_counter: u64,
    expanded_group: Option<String>,
    group_selection_touched: bool,
    live_windows: Vec<umbriel::WindowInfo>,
    live_layers: Vec<umbriel::LayerInfo>,
    live_outputs: Vec<umbriel::OutputInfo>,
    live_workspaces: Vec<umbriel::WorkspaceInfo>,
    live_effects: umbriel::EffectsInfo,
    picker_open: bool,
    picker_autostart: bool,
    picker_error: String,
    actions: Vec<umbriel::ActionInfo>,
    action_query: String,
    action_composer: Option<ActionComposer>,
    keybind_query: String,
    selected_keybind: Option<String>,
    keybind_detail_open: bool,
    keybind_editor: Option<KeybindEditor>,
    raw_path: Option<PathBuf>,
    raw_content: String,
    raw_original: String,
    raw_dirty: bool,
    raw_status: String,
    raw_jump_offset: Option<usize>,
    editing_enabled: bool,
    config_missing: bool,
    config_missing_path: String,
    /// A packaged selection that may be copied to the absent user config.
    config_copy: Option<CopyOffer>,
    creating_config: bool,
    copying_config: bool,
    edits: EditSession,
    status_message: String,
    error_message: String,
    config_action_status: String,
    default_apps: DefaultAppsState,
}

struct Snapshot {
    sections: Vec<SectionItem>,
    groups: Vec<SettingGroup>,
    diagnostics: Vec<DiagItem>,
    page_kind: &'static str,
    page_icon: String,
    title: String,
    subtitle: String,
    status_left: String,
    version_line: String,
    app_version: String,
    app_license: String,
    schema_line: String,
    schema_detail: String,
    config_line: String,
    config_source_label: String,
    config_includes_line: String,
    #[cfg(test)]
    diagnostics_line: String,
    blocking_count: i32,
    warning_count: i32,
    diagnostics_badge: i32,
    live_line: String,
    umbriel_installed_line: String,
    metadata_line: String,
    metadata_match: bool,
    query: String,
    advanced: bool,
    diag_count: i32,
    dirty: bool,
    pending_label: String,
    pending_line: String,
    can_undo: bool,
    can_redo: bool,
    restart_needed: bool,
    error_message: String,
    config_action_status: String,
    external_change_message: String,
    editing_enabled: bool,
    config_missing: bool,
    config_missing_path: String,
    config_copy_offered: bool,
    config_copy_source: String,
    config_copy_target: String,
    config_copy_notice: String,
    creating_config: bool,
    copying_config: bool,
    rules: Vec<RuleItem>,
    rules_visible: bool,
    rule_summary: String,
    rule_selected_title: String,
    rule_selected_detail: String,
    picker_open: bool,
    picker_autostart: bool,
    picker_items: Vec<WindowPickItem>,
    picker_error: String,
    keybinds: Vec<KeybindItem>,
    keybinds_visible: bool,
    keybind_summary: String,
    keybind_query: String,
    keybind_filter_summary: String,
    keybind_detail_open: bool,
    keybind_breadcrumb: String,
    keybind_no_matches: bool,
    keybind_detail_chord: String,
    keybind_detail_action: String,
    keybind_detail_source: String,
    keybind_detail_submap: String,
    keybind_detail_hint: String,
    keybind_conflict_count: i32,
    keybind_conflict_detail: String,
    keybind_editor_open: bool,
    keybind_editor_is_new: bool,
    keybind_editor_is_rename: bool,
    keybind_editor_title: String,
    keybind_editor_hint: String,
    keybind_editor_ready: bool,
    keybind_rename_ready: bool,
    keybind_can_change_action: bool,
    keybind_can_change_chord: bool,
    keybind_catalog_hint: String,
    keybind_chord_warning: String,
    keybind_chord_blocked: bool,
    actions: Vec<ActionItem>,
    action_args: Vec<ActionArgItem>,
    action_composer_open: bool,
    action_composer_name: String,
    action_composer_usage: String,
    action_composer_hint: String,
    action_composer_ready: bool,
    action_composer_apply_label: String,
    raw_files: Vec<RawFileItem>,
    routes: Vec<RouteItem>,
    route_dirty: bool,
    route_picker_busy: bool,
    routing_error: String,
    discovered_rules: Vec<DiscoveredRuleItem>,
    config_files: Vec<ConfigFileItem>,
    discovery_open: bool,
    discovery_ignored: bool,
    discovery_error: String,
    raw_path_label: String,
    raw_content: String,
    raw_dirty: bool,
    raw_editable: bool,
    raw_status: String,
    raw_jump_offset: i32,
    raw_jump_line: i32,
    active_section_offset: f32,
    active_section_height: f32,
    default_app_items: Vec<DefaultAppItem>,
    default_apps_ready: bool,
    default_apps_undo_enabled: bool,
}

/// The header's pending-edit summary. Rule, keybind, and restart-required
/// changes never take a live preview, so they advertise a save instead.
fn pending_edit_label(
    dirty: bool,
    can_redo: bool,
    pending_count: usize,
    needs_save: bool,
) -> String {
    if dirty {
        if needs_save {
            format!(
                "{} unsaved change{} · save to write",
                pending_count,
                if pending_count == 1 { "" } else { "s" }
            )
        } else {
            format!(
                "Previewing {} unsaved change{}",
                pending_count,
                if pending_count == 1 { "" } else { "s" }
            )
        }
    } else if can_redo {
        "Changes undone".to_string()
    } else {
        String::new()
    }
}

impl App {
    pub fn new(
        config: Option<PathBuf>,
        binary: Option<PathBuf>,
        section: Option<String>,
        query: Option<String>,
        advanced: bool,
    ) -> Self {
        let binary = umbriel::binary(binary);
        let (root, config_source) = umbriel::discover_config_source(config);
        let config_pinned = config_source.is_pinned();
        tracing::info!(
            root = %root.display(),
            source = ?config_source,
            "selected the configuration root"
        );

        let (schema, schema_error) = match umbriel::schema(&binary) {
            Ok(schema) => (schema, None),
            Err(error) => (SchemaDoc::default(), Some(error.to_string())),
        };
        let version = umbriel::version(&binary)
            .unwrap_or_else(|error| format!("umbriel (unavailable: {error})"));
        let live_windows = umbriel::windows(&binary).unwrap_or_default();
        let live_layers = umbriel::layers(&binary).unwrap_or_default();
        let live_outputs = umbriel::outputs(&binary).unwrap_or_default();
        let live_workspaces = umbriel::workspaces(&binary).unwrap_or_default();
        let live_effects = umbriel::effects(&binary).unwrap_or_default();
        let actions = umbriel::actions(&binary).unwrap_or_default();
        // Recover an interrupted multi-file save before reading the config, so
        // the loaded model always reflects the restored files.
        let mut startup_errors: Vec<String> = Vec::new();
        let recovered_save = match edit::recover_save_transaction(&binary) {
            Ok(recovery) => recovery,
            Err(error) => {
                startup_errors.push(format!(
                    "Could not recover an interrupted save: {error}. The save marker is kept and recovery will retry on the next start."
                ));
                edit::SaveRecovery::default()
            }
        };
        let config = ConfigModel::load(&root);
        let watch = ConfigWatch::new(&config, preferred_user_config(config_pinned, &config.root));
        let (routing, routing_error) = match Routing::load(&root) {
            Ok(routing) => (routing, String::new()),
            Err(error) => (Routing::default(), error.to_string()),
        };
        let editing_enabled = config_exists_and_is_user(&config);
        let config_missing = config::missing_user_config(&config.root);
        let config_missing_path = if config_missing {
            shorten_path(&config.root)
        } else {
            String::new()
        };
        let config_copy = copy_offer(config_pinned, &config.root);
        let raw_path = Some(fs::canonicalize(&root).unwrap_or_else(|_| root.clone()));
        let raw_content = raw_path
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .unwrap_or_default();
        let recovered = match edit::recover_journal(&binary) {
            Ok(count) => count,
            Err(error) => {
                startup_errors.push(format!("Could not restore live previews: {error}"));
                0
            }
        };
        let (discovered_rules, discovery_error) = match discovery::find(&config) {
            Ok(found) => (found, String::new()),
            Err(error) => (
                Vec::new(),
                format!("Could not scan for rule files: {error}"),
            ),
        };
        let discovery_open = !discovered_rules.is_empty();
        let config_files = discovery::inventory(&config).unwrap_or_default();
        if !recovered_save.conflicts.is_empty() {
            let paths = recovered_save
                .conflicts
                .iter()
                .map(|path| shorten_path(path))
                .collect::<Vec<_>>()
                .join(", ");
            startup_errors.push(format!(
                "Recovery left {} file{} untouched because {} changed after the interrupted save: {paths}. Review {} and restart Vespera; the save marker is kept.",
                recovered_save.conflicts.len(),
                if recovered_save.conflicts.len() == 1 {
                    ""
                } else {
                    "s"
                },
                if recovered_save.conflicts.len() == 1 {
                    "it"
                } else {
                    "they"
                },
                if recovered_save.conflicts.len() == 1 {
                    "it"
                } else {
                    "them"
                }
            ));
        }
        if !discovery_error.is_empty() {
            startup_errors.push(discovery_error.clone());
        }
        let error_message = startup_errors.join(" ");

        let mut state = State {
            binary,
            schema,
            schema_error,
            config,
            config_pinned,
            config_source,
            watch,
            external_changes: Vec::new(),
            routing,
            routing_error,
            route_drafts: HashMap::new(),
            route_picker: None,
            discovered_rules,
            config_files,
            discovery_open,
            discovery_ignored: false,
            discovery_error,
            diagnostics: Vec::new(),
            version,
            current_section: section.unwrap_or_else(|| "dashboard".to_string()),
            query: query.unwrap_or_default(),
            show_advanced: advanced,
            selected_rule: 0,
            rule_add_counter: 0,
            expanded_group: None,
            group_selection_touched: false,
            live_windows,
            live_layers,
            live_outputs,
            live_workspaces,
            live_effects,
            picker_open: false,
            picker_autostart: false,
            picker_error: String::new(),
            actions,
            action_query: String::new(),
            action_composer: None,
            keybind_query: String::new(),
            selected_keybind: None,
            keybind_detail_open: false,
            keybind_editor: None,
            raw_path,
            raw_original: raw_content.clone(),
            raw_content,
            raw_dirty: false,
            raw_status: String::new(),
            raw_jump_offset: None,
            editing_enabled,
            config_missing,
            config_missing_path,
            config_copy,
            creating_config: false,
            copying_config: false,
            edits: EditSession::new(),
            status_message: if recovered_save.restored > 0 {
                format!(
                    "Recovered an interrupted save ({} file{})",
                    recovered_save.restored,
                    if recovered_save.restored == 1 {
                        ""
                    } else {
                        "s"
                    }
                )
            } else if let Some(path) = &recovered_save.corrupt_marker {
                format!(
                    "Moved an unreadable save marker to {}. Saving is available again.",
                    shorten_path(path)
                )
            } else if recovered > 0 {
                format!(
                    "Recovered {} preview override{}",
                    recovered,
                    if recovered == 1 { "" } else { "s" }
                )
            } else {
                String::new()
            },
            error_message,
            config_action_status: String::new(),
            default_apps: DefaultAppsState::default(),
        };
        state.diagnostics = build_diagnostics(&state);

        App {
            inner: Rc::new(RefCell::new(state)),
            groups_model: Rc::new(VecModel::default()),
            action_args_model: Rc::new(VecModel::default()),
            raw_highlight: Rc::new(RefCell::new(RawHighlightCache::default())),
        }
    }

    pub fn attach(&self, ui: &AppWindow) {
        // The cache tracks what is already applied to one window's raw models, so a
        // different window must start from nothing or the first render early-returns and
        // leaves it without a gutter, line count, or tokens.
        self.raw_highlight.borrow_mut().clear();
        crate::theme::apply_fonts(ui);
        Palette::load().apply(ui);
        crate::theme::apply_window_radius(ui, window_corner_radius(&self.inner.borrow()));
        ui.set_groups(ModelRc::new(self.groups_model.clone()));
        ui.set_action_args(ModelRc::new(self.action_args_model.clone()));
        self.render(ui);

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_select_section(move |id| {
            if let Some(ui) = weak.upgrade() {
                let opens_default_apps = id == "default_apps";
                {
                    let mut state = app.inner.borrow_mut();
                    state.current_section = id.to_string();
                    state.selected_rule = 0;
                    state.query.clear();
                    reset_keybind_navigation(&mut state);
                    state.expanded_group = None;
                    state.group_selection_touched = false;
                    state.action_composer = None;
                    state.keybind_editor = None;
                }
                if opens_default_apps {
                    app.load_default_apps(&ui);
                } else {
                    app.render(&ui);
                }
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_set_route(move |section, destination| {
            if let Some(ui) = weak.upgrade() {
                app.set_route(&ui, section.as_str(), destination.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_use_main_config(move |section| {
            if let Some(ui) = weak.upgrade() {
                app.use_main_config(&ui, section.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_pick_route(move |section| {
            if let Some(ui) = weak.upgrade() {
                app.pick_route(&ui, section.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_route_picked(move |section, selected, error| {
            if let Some(ui) = weak.upgrade() {
                app.route_picked(&ui, section.as_str(), selected.as_str(), error.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_route_draft(move |section, destination| {
            if let Some(ui) = weak.upgrade() {
                app.set_route_draft(&ui, section.as_str(), destination.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_discard_route_drafts(move || {
            if let Some(ui) = weak.upgrade() {
                app.discard_route_drafts(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_load_discovered_rules(move |relative| {
            if let Some(ui) = weak.upgrade() {
                app.load_discovered_rules(&ui, relative.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_load_config_file(move |relative| {
            if let Some(ui) = weak.upgrade() {
                app.load_config_relative(&ui, relative.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_ignore_config_file(move |relative| {
            if let Some(ui) = weak.upgrade() {
                app.ignore_config_file(&ui, relative.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_forget_config_file(move |relative| {
            if let Some(ui) = weak.upgrade() {
                app.forget_config_file(&ui, relative.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_edit_config_file(move |relative| {
            if let Some(ui) = weak.upgrade() {
                app.edit_config_file(&ui, relative.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_ignore_discovered_rules(move || {
            if let Some(ui) = weak.upgrade() {
                let (config, files) = {
                    let state = app.inner.borrow();
                    (
                        state.config.clone(),
                        state
                            .discovered_rules
                            .iter()
                            .filter(|file| config::is_user_config_path(&file.path))
                            .cloned()
                            .collect::<Vec<_>>(),
                    )
                };
                if let Err(error) = discovery::ignore(&config, &files) {
                    app.inner.borrow_mut().error_message =
                        format!("Could not save ignored files: {error}");
                }
                let mut state = app.inner.borrow_mut();
                state.discovery_open = false;
                state.discovery_ignored = true;
                state.discovery_error.clear();
                drop(state);
                app.render(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_review_discovered_rules(move || {
            if let Some(ui) = weak.upgrade() {
                app.inner.borrow_mut().discovery_open = true;
                app.render(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_backup_discovered_rules(move || {
            if let Some(ui) = weak.upgrade() {
                app.backup_discovered_rules(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_search_changed(move |query| {
            if let Some(ui) = weak.upgrade() {
                app.inner.borrow_mut().query = query.to_string();
                app.render(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_toggle_advanced(move || {
            if let Some(ui) = weak.upgrade() {
                {
                    let mut state = app.inner.borrow_mut();
                    state.show_advanced = !state.show_advanced;
                }
                app.render(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_toggle_group(move |title, expanded| {
            if let Some(ui) = weak.upgrade() {
                app.toggle_group(&ui, title.as_str(), expanded);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_refresh(move || {
            if let Some(ui) = weak.upgrade() {
                app.refresh(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_check_files(move || {
            if let Some(ui) = weak.upgrade() {
                app.poll_changes(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_discard_and_refresh(move || {
            if let Some(ui) = weak.upgrade() {
                app.discard_and_refresh(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_set_bool(move |path, value| {
            if let Some(ui) = weak.upgrade() {
                app.set_option(&ui, path.as_str(), Some(Value::Boolean(value)));
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_step_enum(move |path, delta| {
            if let Some(ui) = weak.upgrade() {
                app.step_enum(&ui, path.as_str(), delta);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_set_enum(move |path, value| {
            if let Some(ui) = weak.upgrade() {
                app.set_enum(&ui, path.as_str(), value.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_set_position(move |path, x, y| {
            if let Some(ui) = weak.upgrade() {
                app.set_position(&ui, path.as_str(), x.as_str(), y.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_set_number(move |path, value| {
            if let Some(ui) = weak.upgrade() {
                app.set_number(&ui, path.as_str(), f64::from(value));
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_set_text(move |path, value| {
            if let Some(ui) = weak.upgrade() {
                app.set_text(&ui, path.as_str(), value.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_set_list_item(move |path, index, text| {
            if let Some(ui) = weak.upgrade() {
                app.set_list_item(&ui, path.as_str(), index, text.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_add_list_item(move |path, text| {
            if let Some(ui) = weak.upgrade() {
                app.add_list_item(&ui, path.as_str(), text.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_remove_list_item(move |path, index| {
            if let Some(ui) = weak.upgrade() {
                app.remove_list_item(&ui, path.as_str(), index);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_reset_key(move |path| {
            if let Some(ui) = weak.upgrade() {
                app.revert_option(&ui, path.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_apply_changes(move || {
            if let Some(ui) = weak.upgrade() {
                app.apply_changes(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_discard_changes(move || {
            if let Some(ui) = weak.upgrade() {
                app.discard_changes(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_undo(move || {
            if let Some(ui) = weak.upgrade() {
                app.undo(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_set_keybind(move |chord, action| {
            if let Some(ui) = weak.upgrade() {
                app.set_keybind(&ui, chord.as_str(), action.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_delete_keybind(move |chord| {
            if let Some(ui) = weak.upgrade() {
                app.delete_keybind(&ui, chord.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_select_keybind(move |chord| {
            if let Some(ui) = weak.upgrade() {
                app.open_keybind_detail(&ui, chord.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_search_keybinds(move |query| {
            if let Some(ui) = weak.upgrade() {
                app.search_keybinds(&ui, query.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_open_keybind_detail(move |chord| {
            if let Some(ui) = weak.upgrade() {
                app.open_keybind_detail(&ui, chord.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_close_keybind_detail(move || {
            if let Some(ui) = weak.upgrade() {
                app.close_keybind_detail(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_open_keybind_add(move || {
            if let Some(ui) = weak.upgrade() {
                app.open_keybind_add(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_open_keybind_change_action(move || {
            if let Some(ui) = weak.upgrade() {
                app.open_keybind_change_action(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_open_keybind_change_chord(move || {
            if let Some(ui) = weak.upgrade() {
                app.open_keybind_change_chord(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_commit_keybind_add(move || {
            if let Some(ui) = weak.upgrade() {
                app.commit_keybind_add(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_commit_keybind_rename(move || {
            if let Some(ui) = weak.upgrade() {
                app.commit_keybind_rename(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_cancel_keybind_editor(move || {
            if let Some(ui) = weak.upgrade() {
                app.cancel_keybind_editor(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_keybind_draft_changed(move || {
            if let Some(ui) = weak.upgrade() {
                let chord = ui.get_new_keybind_chord().to_string();
                let (warning, blocked, rename_from) = {
                    let state = app.inner.borrow();
                    if ui.get_keybind_editor_is_new() {
                        let (warning, blocked) = keybind_chord_conflict(&state, &chord, None);
                        (warning, blocked, None)
                    } else if ui.get_keybind_editor_is_rename() {
                        let from = state
                            .keybind_editor
                            .as_ref()
                            .and_then(KeybindEditor::chord)
                            .map(str::to_string);
                        let (warning, blocked) =
                            keybind_chord_conflict(&state, &chord, from.as_deref());
                        (warning, blocked, from)
                    } else {
                        (String::new(), false, None)
                    }
                };
                ui.set_keybind_chord_warning(SharedString::from(warning));
                ui.set_keybind_chord_blocked(blocked);
                let ready = keybind_editor_ready(
                    ui.get_keybind_editor_is_new(),
                    ui.get_action_composer_open(),
                    &chord,
                    &ui.get_new_keybind_action(),
                    blocked,
                );
                ui.set_keybind_editor_ready(ready);
                let rename_ready = keybind_rename_ready(rename_from.as_deref(), &chord, blocked);
                ui.set_keybind_rename_ready(rename_ready);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_apply_action(move |name| {
            if let Some(ui) = weak.upgrade() {
                app.apply_action(&ui, name.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_set_action_arg(move |index, value| {
            if let Some(ui) = weak.upgrade() {
                app.set_action_arg(&ui, index, value.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_select_action_arg(move |index, value| {
            if let Some(ui) = weak.upgrade() {
                app.select_action_arg(&ui, index, value.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_toggle_action_arg_name(move |index| {
            if let Some(ui) = weak.upgrade() {
                app.toggle_action_arg_name(&ui, index);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_apply_action_args(move || {
            if let Some(ui) = weak.upgrade() {
                app.apply_action_args(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_cancel_action_args(move || {
            if let Some(ui) = weak.upgrade() {
                app.cancel_action_args(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_action_search(move |query| {
            if let Some(ui) = weak.upgrade() {
                app.inner.borrow_mut().action_query = query.to_string();
                app.render(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_select_raw_file(move |path| {
            if let Some(ui) = weak.upgrade() {
                app.select_raw_file(&ui, path.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_raw_edited(move |text| {
            if let Some(ui) = weak.upgrade() {
                app.raw_edited(&ui, text.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_save_raw(move || {
            if let Some(ui) = weak.upgrade() {
                app.save_raw(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_reload_raw(move || {
            if let Some(ui) = weak.upgrade() {
                app.reload_raw(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_open_diagnostic(move |file, line| {
            if let Some(ui) = weak.upgrade() {
                app.open_diagnostic(&ui, file.as_str(), line);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_record_chord(move |text, alt, ctrl, shift, meta| {
            if let Some(ui) = weak.upgrade() {
                app.record_chord(&ui, text.as_str(), alt, ctrl, shift, meta);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_record_wheel(move |direction, alt, ctrl, shift, meta| {
            let Some(direction) = WheelDirection::from_code(direction) else {
                return;
            };
            if let Some(ui) = weak.upgrade() {
                app.record_wheel(&ui, direction, alt, ctrl, shift, meta);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_add_keybind(move |chord, action| {
            if let Some(ui) = weak.upgrade() {
                app.add_keybind(&ui, chord.as_str(), action.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_add_rule(move || {
            if let Some(ui) = weak.upgrade() {
                app.add_rule(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_move_rule(move |delta| {
            if let Some(ui) = weak.upgrade() {
                app.move_rule(&ui, delta);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_detect_window(move || {
            if let Some(ui) = weak.upgrade() {
                app.open_window_picker(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_open_app_picker(move || {
            if let Some(ui) = weak.upgrade() {
                app.open_autostart_picker(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_close_window_picker(move || {
            if let Some(ui) = weak.upgrade() {
                app.close_window_picker(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_pick_window(move |index| {
            if let Some(ui) = weak.upgrade() {
                app.pick_window(&ui, index);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_pick_application(move |index| {
            if let Some(ui) = weak.upgrade() {
                app.pick_window(&ui, index);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_delete_rule(move || {
            if let Some(ui) = weak.upgrade() {
                app.delete_rule(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_select_rule(move |index| {
            if let Some(ui) = weak.upgrade() {
                app.inner.borrow_mut().selected_rule = index.max(0) as usize;
                app.render(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_redo(move || {
            if let Some(ui) = weak.upgrade() {
                app.redo(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.window().on_close_requested(move || {
            if app.inner.borrow().edits.is_dirty()
                || app.inner.borrow().raw_dirty
                || !app.inner.borrow().route_drafts.is_empty()
            {
                if let Some(ui) = weak.upgrade() {
                    app.set_error(
                        &ui,
                        if app.inner.borrow().raw_dirty {
                            "Save or reload raw TOML before closing."
                        } else if !app.inner.borrow().route_drafts.is_empty() {
                            "Save or discard route edits before closing."
                        } else {
                            "Save config or discard your changes before closing."
                        }
                        .to_string(),
                    );
                }
                slint::CloseRequestResponse::KeepWindowShown
            } else {
                let binary = app.inner.borrow().binary.clone();
                {
                    let mut state = app.inner.borrow_mut();
                    if let Err(error) = edit::restore_all_previews(&binary, &mut state.edits) {
                        // Never block closing on a failed restore: the journal
                        // keeps the backup for the next start.
                        tracing::warn!(
                            %error,
                            "could not restore every preview override; the recovery journal will retry"
                        );
                    }
                }
                slint::CloseRequestResponse::HideWindow
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_open_config_folder(move || {
            if let Some(ui) = weak.upgrade() {
                app.open_config_folder(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_export_configs(move || {
            if let Some(ui) = weak.upgrade() {
                app.export_configs(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_create_config(move || {
            if let Some(ui) = weak.upgrade() {
                app.create_config(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_copy_config(move || {
            if let Some(ui) = weak.upgrade() {
                app.copy_config(&ui);
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_choose_default_app(move |category, id| {
            if let Some(ui) = weak.upgrade() {
                app.choose_default_app(&ui, category.as_str(), id.as_str());
            }
        });

        let app = self.clone();
        let weak = ui.as_weak();
        ui.on_undo_default_apps(move || {
            if let Some(ui) = weak.upgrade() {
                app.undo_default_apps(&ui);
            }
        });

        // `--section default_apps` opens after construction; the journeys that
        // install synthetic XDG data roots select the section through the sidebar,
        // so discovery still runs only when the page opens.
        if self.inner.borrow().current_section == "default_apps" {
            self.load_default_apps(ui);
        }
    }

    /// Load the XDG `mimeapps.list` and installed applications for the Default
    /// Apps page. Called when the section opens, never at startup, so a test can
    /// install synthetic XDG data roots after constructing the app.
    fn load_default_apps(&self, ui: &AppWindow) {
        let loaded = MimeAppsFile::load_user().map(|file| {
            let apps = desktop_entries::installed_apps();
            (file, apps)
        });
        {
            let mut state = self.inner.borrow_mut();
            state.default_apps.ready = true;
            match loaded {
                Ok((file, apps)) => {
                    state.default_apps.file = Some(file);
                    state.default_apps.apps = apps;
                    state.default_apps.error.clear();
                }
                Err(error) => {
                    state.default_apps.file = None;
                    state.default_apps.apps.clear();
                    state.default_apps.error =
                        format!("Could not load default applications: {error}");
                }
            }
        }
        self.render(ui);
    }

    /// Set one curated category to a desktop ID and publish the list immediately.
    /// A validation or save failure never leaves an overwrite behind.
    fn choose_default_app(&self, ui: &AppWindow, category_key: &str, desktop_id: &str) {
        let Some(category) = default_app_category(category_key) else {
            self.inner.borrow_mut().default_apps.error =
                "Unknown default application category.".to_string();
            self.render(ui);
            return;
        };
        let mut state = self.inner.borrow_mut();
        let Some(mut file) = state.default_apps.file.take() else {
            state.default_apps.error =
                "Default applications are still loading; try again.".to_string();
            state.status_message.clear();
            drop(state);
            self.render(ui);
            return;
        };
        let app_name = state
            .default_apps
            .apps
            .iter()
            .find(|app| app.desktop_id == desktop_id)
            .map(|app| app.name.clone())
            .unwrap_or_else(|| desktop_id.to_string());

        let mut set_error = None;
        for mime in category.category.mime_types() {
            if let Err(error) = file.set_default_keeping_previous(mime, desktop_id) {
                set_error = Some(error);
                break;
            }
        }
        if let Some(error) = set_error {
            let reload_error = file.reload().err();
            state.default_apps.file = Some(file);
            state.default_apps.error = format!("Could not set {}: {error}", category.label);
            if let Some(reload_error) = reload_error {
                state
                    .default_apps
                    .error
                    .push_str(&format!(" The list could not be reloaded: {reload_error}"));
            }
            state.status_message.clear();
            drop(state);
            self.render(ui);
            return;
        }

        match file.save() {
            Ok(undo) => {
                state.default_apps.file = Some(file);
                state.default_apps.error.clear();
                if undo.is_unchanged() {
                    // Nothing reached disk, so no undo handle is installed and the
                    // page must not claim a change; an earlier handle still reverts
                    // the last real change.
                    state.status_message =
                        format!("{} is already set to {}.", category.label, app_name);
                } else {
                    state.default_apps.undo = Some(undo);
                    state.status_message = format!("{} set to {}.", category.label, app_name);
                }
            }
            Err(error) => {
                let changed = crate::ini::is_stale_error(&error);
                let reload_error = file.reload().err();
                state.default_apps.file = Some(file);
                state.status_message.clear();
                state.default_apps.error = if changed {
                    "The mimeapps list changed on disk; reloaded it without overwriting the external edit."
                        .to_string()
                } else {
                    format!("Could not save default applications: {error}")
                };
                if let Some(reload_error) = reload_error {
                    state
                        .default_apps
                        .error
                        .push_str(&format!(" The list could not be reloaded: {reload_error}"));
                }
            }
        }
        drop(state);
        self.render(ui);
    }

    /// Restore the bytes from before the last Default Apps save, then reload the
    /// page from disk. The undo handle is kept when the restore fails.
    fn undo_default_apps(&self, ui: &AppWindow) {
        let mut state = self.inner.borrow_mut();
        let Some(undo) = state.default_apps.undo.take() else {
            return;
        };
        match undo.restore() {
            Ok(()) => {
                let reload_error = state
                    .default_apps
                    .file
                    .as_mut()
                    .and_then(|file| file.reload().err());
                state.default_apps.error.clear();
                state.status_message = "Reverted the last default application change.".to_string();
                if let Some(reload_error) = reload_error {
                    state.default_apps.error = format!(
                        "Reverted, but the mimeapps list could not be reloaded: {reload_error}"
                    );
                }
            }
            Err(error) => {
                state.default_apps.undo = Some(undo);
                state.default_apps.error =
                    format!("Could not undo the last default application change: {error}");
                state.status_message.clear();
            }
        }
        drop(state);
        self.render(ui);
    }

    fn reload(&self, ui: &AppWindow) {
        let binary = self.inner.borrow().binary.clone();

        {
            let mut state = self.inner.borrow_mut();
            match umbriel::schema(&binary) {
                Ok(schema) => {
                    state.schema = schema;
                    state.schema_error = None;
                }
                Err(error) => {
                    state.schema_error = Some(error.to_string());
                }
            }
            state.version = umbriel::version(&binary)
                .unwrap_or_else(|error| format!("umbriel (unavailable: {error})"));
            state.live_windows = umbriel::windows(&binary).unwrap_or_default();
            state.live_layers = umbriel::layers(&binary).unwrap_or_default();
            state.live_outputs = umbriel::outputs(&binary).unwrap_or_default();
            state.live_workspaces = umbriel::workspaces(&binary).unwrap_or_default();
            state.live_effects = umbriel::effects(&binary).unwrap_or_default();
            state.actions = umbriel::actions(&binary).unwrap_or_default();
            state.action_composer = None;
            state.keybind_editor = None;
            reset_keybind_navigation(&mut state);
            let root = reload_root(&mut state);
            state.config = ConfigModel::load(&root);
            state.watch = ConfigWatch::new(
                &state.config,
                preferred_user_config(state.config_pinned, &state.config.root),
            );
            state.external_changes.clear();
            state.route_drafts.clear();
            match Routing::load(&root) {
                Ok(routing) => {
                    state.routing = routing;
                    state.routing_error.clear();
                }
                Err(error) => state.routing_error = error.to_string(),
            }
            refresh_edit_state(&mut state);
            state.config_copy = copy_offer(state.config_pinned, &state.config.root);
            reload_raw_buffer(&mut state);
            state.diagnostics = build_diagnostics(&state);
            state.error_message.clear();
            match discovery::find(&state.config) {
                Ok(found) => {
                    state.discovered_rules = found;
                    state.discovery_open =
                        !state.discovery_ignored && !state.discovered_rules.is_empty();
                    state.discovery_error.clear();
                }
                Err(error) => {
                    state.discovery_error = format!("Could not scan for rule files: {error}")
                }
            }
            state.config_files = discovery::inventory(&state.config).unwrap_or_default();
            if !state.discovery_open && !state.discovery_error.is_empty() {
                state.error_message = state.discovery_error.clone();
            }
        }

        self.render(ui);
    }

    fn refresh(&self, ui: &AppWindow) {
        if self.inner.borrow().edits.is_dirty()
            || self.inner.borrow().raw_dirty
            || !self.inner.borrow().route_drafts.is_empty()
        {
            self.set_error(
                ui,
                "Save or discard pending edits, including route paths, before refreshing."
                    .to_string(),
            );
            return;
        }
        let binary = self.inner.borrow().binary.clone();
        {
            let mut state = self.inner.borrow_mut();
            if let Err(error) = edit::restore_all_previews(&binary, &mut state.edits) {
                state.error_message = error.to_string();
                drop(state);
                self.render(ui);
                return;
            }
            state.edits.clear();
        }
        self.reload(ui);
    }

    fn poll_changes(&self, ui: &AppWindow) -> bool {
        let (changed, updated) = {
            let mut state = self.inner.borrow_mut();
            let changed = state.watch.changes();
            let updated = state.external_changes != changed;
            if updated {
                state.external_changes = changed;
            }
            (!state.external_changes.is_empty(), updated)
        };
        if updated {
            self.render(ui);
        }
        changed
    }

    fn block_if_conflict(&self, ui: &AppWindow) -> bool {
        self.poll_changes(ui)
    }

    fn discard_and_refresh(&self, ui: &AppWindow) {
        let binary = self.inner.borrow().binary.clone();
        {
            let mut state = self.inner.borrow_mut();
            if let Err(error) = edit::restore_all_previews(&binary, &mut state.edits) {
                state.error_message = error.to_string();
                drop(state);
                self.render(ui);
                return;
            }
            state.edits.clear();
            state.route_drafts.clear();
            state.status_message = "Discarded changes and refreshed from disk".to_string();
        }
        self.reload(ui);
    }

    fn set_route(&self, ui: &AppWindow, section: &str, destination: &str) {
        if self.block_if_conflict(ui) {
            return;
        }
        let error = {
            let state = self.inner.borrow();
            if !state.editing_enabled {
                Some("Routing requires a writable user config.".to_string())
            } else if state.raw_dirty || state.edits.is_dirty() {
                Some("Save or discard pending changes before changing file routes.".to_string())
            } else if !state.routing_error.is_empty() {
                Some(state.routing_error.clone())
            } else if !state
                .schema
                .leaves()
                .any(|option| option.section() == section)
            {
                Some(format!("Unknown config section: {section}"))
            } else {
                None
            }
        };
        if let Some(error) = error {
            self.set_error(ui, error);
            return;
        }
        let mut state = self.inner.borrow_mut();
        let root = state.config.root.clone();
        let config = state.config.clone();
        let binary = state.binary.clone();
        let mut routing = state.routing.clone();
        match routing.set_with_include(&config, &binary, section, destination) {
            Ok(included) => {
                state.routing = routing;
                if included {
                    state.config = ConfigModel::load(&root);
                    state.watch = state.watch.after_write(
                        &state.config,
                        &[fs::canonicalize(&root).unwrap_or(root.clone())],
                    );
                    reload_raw_buffer(&mut state);
                    state.diagnostics = build_diagnostics(&state);
                    if let Ok(found) = discovery::find(&state.config) {
                        state.discovered_rules = found;
                        state.discovery_open =
                            !state.discovery_ignored && !state.discovered_rules.is_empty();
                    }
                    state.config_files = discovery::inventory(&state.config).unwrap_or_default();
                }
                state.watch.acknowledge(&routing::sidecar(&root));
                state.external_changes = state.watch.changes();
                state.route_drafts.remove(section);
                state.error_message.clear();
                state.status_message = if included {
                    format!(
                        "Route for {} saved and included; existing settings stay in place.",
                        metadata::section_label(section)
                    )
                } else {
                    format!(
                        "Route for {} saved; existing settings stay in place.",
                        metadata::section_label(section)
                    )
                };
            }
            Err(error) => {
                state.error_message = error.to_string();
                state.status_message.clear();
            }
        }
        drop(state);
        self.render(ui);
    }

    fn use_main_config(&self, ui: &AppWindow, section: &str) {
        let destination = self
            .inner
            .borrow()
            .config
            .root
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string);
        let Some(destination) = destination else {
            self.set_error(ui, "The config path has no file name.".to_string());
            return;
        };
        self.set_route(ui, section, &destination);
    }

    fn load_discovered_rules(&self, ui: &AppWindow, relative: &str) {
        self.load_config_relative(ui, relative);
    }

    /// Load the config file at `relative` by including it in the main config.
    /// Does not depend on the discovery modal: any file in the inventory or on
    /// disk may be loaded, not just ones currently listed in `discovered_rules`.
    fn load_config_relative(&self, ui: &AppWindow, relative: &str) {
        if self.block_if_conflict(ui) {
            self.inner.borrow_mut().discovery_error =
                "Config files changed outside Vespera. Refresh before loading.".to_string();
            self.render(ui);
            return;
        }
        let (config, binary, file) = {
            let state = self.inner.borrow();
            if !state.editing_enabled {
                drop(state);
                self.inner.borrow_mut().discovery_error =
                    "Loading requires a writable user config.".to_string();
                self.render(ui);
                return;
            }
            if state.edits.is_dirty() || state.raw_dirty || !state.route_drafts.is_empty() {
                drop(state);
                self.inner.borrow_mut().discovery_error =
                    "Save or discard pending changes before loading a rule file.".to_string();
                self.render(ui);
                return;
            }
            // The discovery snapshot answers first: it carries the staleness
            // checks `UnloadedRules::unchanged` relies on. Files outside the
            // snapshot fall back to a fresh discovery scan.
            let Some(file) = state
                .discovered_rules
                .iter()
                .find(|file| file.relative == relative)
                .cloned()
                .or_else(|| {
                    discovery::find(&state.config)
                        .unwrap_or_default()
                        .into_iter()
                        .find(|file| file.relative == relative)
                })
            else {
                if state
                    .config_files
                    .iter()
                    .any(|file| file.relative == relative && file.loaded)
                {
                    drop(state);
                    self.inner.borrow_mut().status_message =
                        format!("{relative} is already loaded.");
                    self.render(ui);
                }
                return;
            };
            if file.problem.is_some() {
                return;
            }
            (state.config.clone(), state.binary.clone(), file)
        };
        let outcome = if let Some((kind, _)) = file.kinds.first() {
            file.unchanged()
                .and_then(|()| routing::include_existing(&config, &binary, kind, &file.relative))
        } else {
            file.unchanged()
                .and_then(|()| routing::include_file(&config, &binary, &file.relative))
        };
        let mut state = self.inner.borrow_mut();
        match outcome {
            Ok(included) => {
                state.config = ConfigModel::load(&config.root);
                if included {
                    state.watch = state.watch.after_write(
                        &state.config,
                        &[fs::canonicalize(&config.root).unwrap_or(config.root.clone())],
                    );
                }
                state.external_changes = state.watch.changes();
                reload_raw_buffer(&mut state);
                state.diagnostics = build_diagnostics(&state);
                match discovery::find(&state.config) {
                    Ok(found) => {
                        state.discovered_rules = found;
                        state.discovery_open = !state.discovered_rules.is_empty();
                        state.discovery_error.clear();
                    }
                    Err(error) => {
                        state.discovery_error = format!("Could not scan for rule files: {error}")
                    }
                }
                state.config_files = discovery::inventory(&state.config).unwrap_or_default();
                if let Err(error) = discovery::forget_loaded(&config, &file.relative) {
                    state.discovery_error = error.to_string();
                }
                state.error_message.clear();
                state.status_message = format!("Loaded {} into [include].", relative);
            }
            Err(error) => state.discovery_error = error.to_string(),
        }
        drop(state);
        self.render(ui);
    }

    fn ignore_config_file(&self, ui: &AppWindow, relative: &str) {
        let (config, file) = {
            let state = self.inner.borrow();
            let Some(file) = state
                .discovered_rules
                .iter()
                .find(|file| file.relative == relative)
                .cloned()
            else {
                return;
            };
            (state.config.clone(), file)
        };
        if let Err(error) = discovery::ignore(&config, &[file]) {
            self.inner.borrow_mut().error_message = format!("Could not ignore {relative}: {error}");
        }
        let mut state = self.inner.borrow_mut();
        match discovery::find(&state.config) {
            Ok(found) => {
                state.discovered_rules = found;
                state.discovery_open = !state.discovered_rules.is_empty();
                state.discovery_error.clear();
            }
            Err(error) => state.discovery_error = format!("Could not scan for rule files: {error}"),
        }
        state.config_files = discovery::inventory(&state.config).unwrap_or_default();
        state.status_message = format!("Ignored {relative}");
        drop(state);
        self.render(ui);
    }

    fn forget_config_file(&self, ui: &AppWindow, relative: &str) {
        let config = self.inner.borrow().config.clone();
        if let Err(error) = discovery::forget_ignored(&config, relative) {
            self.inner.borrow_mut().error_message = format!("Could not forget {relative}: {error}");
        }
        let mut state = self.inner.borrow_mut();
        match discovery::find(&state.config) {
            Ok(found) => {
                state.discovered_rules = found;
                state.discovery_open = !state.discovered_rules.is_empty();
                state.discovery_error.clear();
            }
            Err(error) => state.discovery_error = format!("Could not scan for rule files: {error}"),
        }
        state.config_files = discovery::inventory(&state.config).unwrap_or_default();
        state.status_message = format!("Forgot {relative}");
        drop(state);
        self.render(ui);
    }

    fn edit_config_file(&self, ui: &AppWindow, relative: &str) {
        let (config, path) = {
            let state = self.inner.borrow();
            let allowed = state
                .config_files
                .iter()
                .find(|file| file.relative == relative)
                .is_some_and(|file| file.loaded);
            if !allowed {
                drop(state);
                self.set_error(
                    ui,
                    format!(
                        "{relative} is not a loaded config file; only loaded files can be edited."
                    ),
                );
                return;
            }
            let base = state.config.root.parent().unwrap_or_else(|| Path::new("."));
            (state.config.clone(), base.join(relative))
        };
        let main = fs::canonicalize(&config.root).unwrap_or_else(|_| config.root.clone());
        let canonical = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if canonical != main && !config.loaded.contains(&canonical) {
            self.set_error(ui, format!("{relative} is not loaded."));
            return;
        }
        {
            let mut state = self.inner.borrow_mut();
            state.show_advanced = true;
            state.current_section = "raw".to_string();
            state.error_message.clear();
        }
        self.select_raw_file(ui, path.to_string_lossy().as_ref());
    }

    fn backup_discovered_rules(&self, ui: &AppWindow) {
        let files = self.inner.borrow().discovered_rules.clone();
        if files.is_empty() {
            return;
        }
        match discovery::backup(&files) {
            Ok(path) => {
                let mut state = self.inner.borrow_mut();
                state.status_message = format!("Copied rule files to {}.", path.display());
                state.error_message.clear();
            }
            Err(error) => self.inner.borrow_mut().error_message = error.to_string(),
        }
        self.render(ui);
    }

    fn pick_route(&self, ui: &AppWindow, section: &str) {
        if self.block_if_conflict(ui) {
            return;
        }
        let root = {
            let mut state = self.inner.borrow_mut();
            if state.route_picker.is_some() || !state.editing_enabled {
                return;
            }
            state.route_picker = Some(section.to_string());
            state.config.root.clone()
        };
        self.render(ui);
        let weak = ui.as_weak();
        let section = section.to_string();
        std::thread::spawn(move || {
            let (selected, error) = match file_picker::open_config_file(&root) {
                Ok(Some(path)) => (path.to_string_lossy().into_owned(), String::new()),
                Ok(None) => (String::new(), String::new()),
                Err(error) => (
                    String::new(),
                    format!("Could not open the file picker: {error}"),
                ),
            };
            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.invoke_route_picked(
                    SharedString::from(section),
                    SharedString::from(selected),
                    SharedString::from(error),
                );
            });
        });
    }

    fn route_picked(&self, ui: &AppWindow, section: &str, selected: &str, error: &str) {
        let root = {
            let mut state = self.inner.borrow_mut();
            if state.route_picker.as_deref() != Some(section) {
                return;
            }
            state.route_picker = None;
            state.config.root.clone()
        };
        if !error.is_empty() {
            self.set_error(ui, error.to_string());
            return;
        }
        if !selected.is_empty() {
            match routing::selected_relative(&root, section, Path::new(selected)) {
                Ok(relative) => {
                    self.set_route_draft(ui, section, &relative);
                    self.inner.borrow_mut().error_message.clear();
                }
                Err(error) => {
                    self.set_error(ui, error.to_string());
                    return;
                }
            }
        }
        self.render(ui);
    }

    fn set_route_draft(&self, ui: &AppWindow, section: &str, destination: &str) {
        let mut state = self.inner.borrow_mut();
        if destination == state.routing.get(section).unwrap_or("") {
            state.route_drafts.remove(section);
        } else {
            state
                .route_drafts
                .insert(section.to_string(), destination.to_string());
        }
        ui.set_route_dirty(!state.route_drafts.is_empty());
    }

    fn discard_route_drafts(&self, ui: &AppWindow) {
        let mut state = self.inner.borrow_mut();
        state.route_drafts.clear();
        state.status_message = "Route edits discarded".to_string();
        drop(state);
        self.render(ui);
    }

    fn sync_previews(&self) -> anyhow::Result<()> {
        let binary = self.inner.borrow().binary.clone();
        let mut state = self.inner.borrow_mut();
        edit::sync_previews(&binary, &mut state.edits)
    }

    fn set_option(&self, ui: &AppWindow, path: &str, value: Option<Value>) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before changing fields.".to_string(),
            );
            return;
        }
        if config::parse_rule_draft(path).is_some() {
            self.set_rule_draft_option(ui, path, value);
            return;
        }
        if config::is_rule_path(path) {
            self.set_rule_option(ui, path, value);
            return;
        }
        if config::is_keybind_field_path(path) {
            self.set_keybind_field_option(ui, path, value);
            return;
        }
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return;
        }

        let previous = self.inner.borrow().edits.pending().clone();
        self.inner.borrow_mut().edits.set(path, value);

        match self.sync_previews() {
            Ok(()) => {
                let mut state = self.inner.borrow_mut();
                state.edits.push_history();
                state.error_message.clear();
                state.status_message.clear();
            }
            Err(error) => {
                {
                    let mut state = self.inner.borrow_mut();
                    state.edits.replace(previous);
                    state.error_message = error.to_string();
                }
                let _ = self.sync_previews();
            }
        }
        self.render(ui);
    }

    fn set_rule_option(&self, ui: &AppWindow, path: &str, value: Option<Value>) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before changing rule fields.".to_string(),
            );
            return;
        }
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return;
        }
        {
            let mut state = self.inner.borrow_mut();
            state.edits.set(path, value);
            state.edits.push_history();
            state.error_message.clear();
        }
        self.render(ui);
    }

    fn set_rule_draft_option(&self, ui: &AppWindow, path: &str, value: Option<Value>) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before changing rule fields.".to_string(),
            );
            return;
        }
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return;
        }
        let Some((add_path, suffix)) = config::parse_rule_draft(path) else {
            return;
        };
        let mut state = self.inner.borrow_mut();
        let mut rule = state
            .edits
            .value_for(add_path)
            .and_then(|value| value.clone())
            .unwrap_or_else(|| Value::Table(Default::default()));
        set_value_suffix(&mut rule, suffix, value);
        state.edits.set(add_path, Some(rule));
        state.edits.push_history();
        state.error_message.clear();
        drop(state);
        self.render(ui);
    }

    fn add_rule(&self, ui: &AppWindow) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before adding rules.".to_string(),
            );
            return;
        }
        let kind = self.inner.borrow().current_section.clone();
        if !config::is_rule_kind(&kind) {
            return;
        }
        let existing_count = {
            let state = self.inner.borrow();
            effective_rule_entries(&state, &kind).len()
        };
        let mut state = self.inner.borrow_mut();
        if let Some(draft_index) = rule_draft_entries(&state, &kind)
            .iter()
            .position(|(path, _)| config::parse_rule_add(path) == Some(kind.as_str()))
        {
            state.selected_rule = existing_count + draft_index;
            state.status_message = "Editing the pending new rule.".to_string();
            state.error_message.clear();
            drop(state);
            self.render(ui);
            return;
        }
        let counter = state.rule_add_counter;
        state.rule_add_counter += 1;
        state.edits.set(
            format!("{}{}::{}", config::RULE_ADD_PREFIX, kind, counter),
            Some(Value::Table(toml::Table::new())),
        );
        state.edits.push_history();
        state.error_message.clear();
        state.status_message = "New rule is editable now; save the config to write it.".to_string();
        state.selected_rule = existing_count;
        drop(state);
        self.render(ui);
    }

    fn open_window_picker(&self, ui: &AppWindow) {
        self.open_picker(ui, false);
    }

    fn open_autostart_picker(&self, ui: &AppWindow) {
        self.open_picker(ui, true);
    }

    fn open_picker(&self, ui: &AppWindow, autostart: bool) {
        let action = if autostart {
            "picking applications"
        } else {
            "detecting windows"
        };
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                format!("Save or reload the raw TOML buffer before {action}."),
            );
            return;
        }
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return;
        }
        {
            let state = self.inner.borrow();
            let section = if autostart { "general" } else { "window_rule" };
            if !state.query.trim().is_empty() || state.current_section != section {
                return;
            }
        }

        let binary = self.inner.borrow().binary.clone();
        let mut state = self.inner.borrow_mut();
        match umbriel::windows(&binary) {
            Ok(windows) => {
                state.live_windows = windows;
                state.picker_error.clear();
            }
            Err(error) => {
                state.live_windows.clear();
                state.picker_error = error.to_string();
            }
        }
        state.picker_autostart = autostart;
        state.picker_open = true;
        state.error_message.clear();
        drop(state);
        self.render(ui);
    }

    fn pick_autostart_window(&self, ui: &AppWindow, window: &umbriel::WindowInfo) {
        let command = autostart_command(window);
        if command.is_empty() {
            self.inner.borrow_mut().picker_error = "That window has no app ID.".to_string();
            self.render(ui);
            return;
        }
        let path = "general.autostart";
        let (items, exists) = {
            let state = self.inner.borrow();
            let existing = match state.edits.value_for(path) {
                Some(value) => value.clone(),
                None => state.config.value_at(path).cloned(),
            };
            let mut items = match existing {
                Some(Value::Array(items)) => items,
                Some(Value::String(item)) => vec![Value::String(item)],
                _ => Vec::new(),
            };
            let exists = items
                .iter()
                .any(|item| item.as_str() == Some(command.as_str()));
            if !exists {
                items.push(Value::String(command.clone()));
            }
            (items, exists)
        };

        {
            let mut state = self.inner.borrow_mut();
            state.picker_open = false;
            state.picker_autostart = false;
            state.picker_error.clear();
        }
        if exists {
            {
                let mut state = self.inner.borrow_mut();
                state.error_message.clear();
                state.status_message = format!("{command} is already in Autostart.");
            }
            self.render(ui);
            return;
        }

        self.set_option(ui, path, Some(Value::Array(items)));
        if self.inner.borrow().error_message.is_empty() {
            let mut state = self.inner.borrow_mut();
            state.status_message = format!("Added {command} to Autostart.");
        }
        self.render(ui);
    }

    fn close_window_picker(&self, ui: &AppWindow) {
        {
            let mut state = self.inner.borrow_mut();
            state.picker_open = false;
            state.picker_autostart = false;
            state.picker_error.clear();
        }
        self.render(ui);
    }

    fn pick_window(&self, ui: &AppWindow, index: i32) {
        let Some(window) = self
            .inner
            .borrow()
            .live_windows
            .get(index.max(0) as usize)
            .cloned()
        else {
            return;
        };
        if !self.inner.borrow().picker_open {
            return;
        }
        if self.inner.borrow().picker_autostart {
            self.pick_autostart_window(ui, &window);
            return;
        }
        let match_app = ui.get_picker_app();
        let match_title = ui.get_picker_title();
        let match_state = ui.get_picker_state();
        if !match_app && !match_title && !match_state {
            self.inner.borrow_mut().picker_error =
                "Enable App ID, Title, or State to choose match fields.".to_string();
            self.render(ui);
            return;
        }
        let Some(fields) = window_match_fields(&window, match_app, match_title, match_state) else {
            self.inner.borrow_mut().picker_error =
                "That window has no matchable values.".to_string();
            self.render(ui);
            return;
        };

        let kind = self.inner.borrow().current_section.clone();
        if kind != "window_rule" {
            return;
        }
        let total = {
            let state = self.inner.borrow();
            effective_rule_entries(&state, &kind).len() + rule_draft_entries(&state, &kind).len()
        };
        if total == 0 {
            self.add_rule(ui);
        }

        let mut state = self.inner.borrow_mut();
        let entries = effective_rule_entries(&state, &kind);
        let drafts = rule_draft_entries(&state, &kind);
        let total = entries.len() + drafts.len();
        if total == 0 {
            return;
        }
        let selected = state.selected_rule.min(total - 1);
        if selected < entries.len() {
            let raw_index = entries[selected].0;
            for (suffix, value) in &fields {
                let key = format!("{kind}[{raw_index}].{suffix}");
                let existing = match state.edits.value_for(&key) {
                    Some(value) => value.clone(),
                    None => state.config.rule_value(&kind, raw_index, suffix),
                };
                let value = match_value_for_picker(&state, suffix, existing.as_ref(), value);
                state.edits.set(key, Some(value));
            }
        } else {
            let (draft_path, draft_value) = &drafts[selected - entries.len()];
            let mut rule = draft_value.clone();
            for (suffix, value) in &fields {
                let existing = config::value_at_suffix(&rule, suffix).cloned();
                let value = match_value_for_picker(&state, suffix, existing.as_ref(), value);
                set_value_suffix(&mut rule, suffix, Some(value));
            }
            state.edits.set(draft_path.clone(), Some(rule));
        }
        state.edits.push_history();
        state.picker_open = false;
        state.picker_autostart = false;
        state.picker_error.clear();
        state.error_message.clear();
        state.status_message = if window.app_id.is_empty() {
            "Added match values from the selected window.".to_string()
        } else {
            format!("Added match values from {}.", window.app_id)
        };
        drop(state);
        self.render(ui);
    }

    fn move_rule(&self, ui: &AppWindow, delta: i32) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before reordering rules.".to_string(),
            );
            return;
        }
        let (kind, entries) = {
            let state = self.inner.borrow();
            (
                state.current_section.clone(),
                effective_rule_entries(&state, &state.current_section),
            )
        };
        if entries.len() < 2 {
            return;
        }
        let selected_raw = self.inner.borrow().selected_rule;
        if selected_raw >= entries.len() {
            let mut state = self.inner.borrow_mut();
            state.status_message = "Apply the new rule before reordering it.".to_string();
            drop(state);
            self.render(ui);
            return;
        }
        let selected = selected_raw.min(entries.len() - 1);
        let target = selected as i32 + delta;
        if target < 0 || target as usize >= entries.len() {
            return;
        }
        let source = entries[selected].1.file.clone();
        if entries.iter().any(|(_, entry)| entry.file != source) {
            self.set_error(
                ui,
                "Rules in different files cannot be reordered. Consolidate them first.".to_string(),
            );
            return;
        }
        let mut order: Vec<usize> = entries.iter().map(|(index, _)| *index).collect();
        order.swap(selected, target as usize);
        {
            let mut state = self.inner.borrow_mut();
            state.edits.set(
                format!("{}{}", config::RULE_ORDER_PREFIX, kind),
                Some(Value::Array(
                    order
                        .into_iter()
                        .map(|index| Value::Integer(index as i64))
                        .collect(),
                )),
            );
            state.edits.push_history();
            state.error_message.clear();
            state.selected_rule = target as usize;
        }
        self.render(ui);
    }

    fn delete_rule(&self, ui: &AppWindow) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before deleting rules.".to_string(),
            );
            return;
        }
        let (kind, entries, drafts) = {
            let state = self.inner.borrow();
            let kind = state.current_section.clone();
            (
                kind.clone(),
                effective_rule_entries(&state, &kind),
                rule_draft_entries(&state, &kind),
            )
        };
        let total = entries.len() + drafts.len();
        if total == 0 {
            return;
        }
        let selected = self.inner.borrow().selected_rule.min(total - 1);
        if selected >= entries.len() {
            let draft = drafts[selected - entries.len()].0.clone();
            let mut state = self.inner.borrow_mut();
            state.edits.remove(&draft);
            state.edits.push_history();
            state.error_message.clear();
            state.status_message = "Pending new rule discarded.".to_string();
            state.selected_rule = selected.saturating_sub(1);
            drop(state);
            self.render(ui);
            return;
        }
        let original = entries[selected].0;
        {
            let mut state = self.inner.borrow_mut();
            state.edits.set(
                format!("{}{}[{}]", config::RULE_DELETE_PREFIX, kind, original),
                Some(Value::Boolean(true)),
            );
            state.edits.push_history();
            state.error_message.clear();
            state.selected_rule = selected.min(entries.len().saturating_sub(2));
        }
        self.render(ui);
    }

    fn search_keybinds(&self, ui: &AppWindow, query: &str) {
        search_keybinds_state(&mut self.inner.borrow_mut(), query);
        self.render(ui);
    }

    fn open_keybind_detail(&self, ui: &AppWindow, chord: &str) {
        open_keybind_detail_state(&mut self.inner.borrow_mut(), chord);
        self.render(ui);
    }

    fn close_keybind_detail(&self, ui: &AppWindow) {
        close_keybind_detail_state(&mut self.inner.borrow_mut());
        self.render(ui);
    }

    fn open_keybind_add(&self, ui: &AppWindow) {
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return;
        }
        {
            let mut state = self.inner.borrow_mut();
            let previous_selection = state.selected_keybind.take();
            state.keybind_detail_open = false;
            state.keybind_editor = Some(KeybindEditor::New { previous_selection });
            state.action_composer = None;
            state.action_query.clear();
            state.error_message.clear();
        }
        ui.set_new_keybind_chord(SharedString::default());
        ui.set_new_keybind_action(SharedString::default());
        ui.set_recording(false);
        self.render(ui);
    }

    fn open_keybind_change_action(&self, ui: &AppWindow) {
        let Some(chord) = self.inner.borrow().selected_keybind.clone() else {
            return;
        };
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return;
        }
        let action = {
            let state = self.inner.borrow();
            keybind_action(&state, &chord).unwrap_or_default()
        };
        {
            let mut state = self.inner.borrow_mut();
            state.keybind_editor = Some(KeybindEditor::Existing {
                chord: chord.clone(),
                previous_selection: Some(chord.clone()),
            });
            state.action_composer = None;
            state.action_query.clear();
            state.error_message.clear();
        }
        ui.set_new_keybind_chord(SharedString::from(chord));
        ui.set_new_keybind_action(SharedString::from(action));
        ui.set_recording(false);
        self.render(ui);
    }

    fn open_keybind_change_chord(&self, ui: &AppWindow) {
        let Some(chord) = self.inner.borrow().selected_keybind.clone() else {
            return;
        };
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return;
        }
        let action = {
            let state = self.inner.borrow();
            keybind_action(&state, &chord).unwrap_or_default()
        };
        {
            let mut state = self.inner.borrow_mut();
            state.keybind_editor = Some(KeybindEditor::Rename {
                chord: chord.clone(),
                previous_selection: Some(chord.clone()),
            });
            state.action_composer = None;
            state.error_message.clear();
        }
        ui.set_new_keybind_chord(SharedString::from(chord));
        ui.set_new_keybind_action(SharedString::from(action));
        ui.set_recording(false);
        self.render(ui);
    }

    fn commit_keybind_rename(&self, ui: &AppWindow) {
        let Some(from) = ({
            let state = self.inner.borrow();
            match state.keybind_editor.as_ref() {
                Some(KeybindEditor::Rename { chord, .. }) => Some(chord.clone()),
                _ => None,
            }
        }) else {
            return;
        };
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before renaming keybinds.".to_string(),
            );
            return;
        }
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return;
        }
        let to = ui.get_new_keybind_chord().trim().to_string();
        if to.is_empty() {
            self.set_error(ui, "A keybind needs a chord.".to_string());
            return;
        }
        if to == from {
            self.cancel_keybind_editor(ui);
            return;
        }
        let (message, blocked) = {
            let state = self.inner.borrow();
            keybind_chord_conflict(&state, &to, Some(&from))
        };
        if blocked {
            self.set_error(ui, message);
            return;
        }
        self.rename_keybind(ui, &from, &to);
    }

    fn rename_keybind(&self, ui: &AppWindow, from: &str, to: &str) -> bool {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before renaming keybinds.".to_string(),
            );
            return false;
        }
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return false;
        }
        {
            let mut state = self.inner.borrow_mut();
            if !apply_keybind_rename(&mut state, from, to) {
                drop(state);
                self.set_error(
                    ui,
                    format!("{from} no longer exists; refresh and try again."),
                );
                return false;
            }
            finish_keybind_edit_state(&mut state, to);
            state.edits.push_history();
            state.error_message.clear();
            state.status_message = format!("Renamed {from} to {to}");
        }
        ui.set_new_keybind_chord(SharedString::default());
        ui.set_new_keybind_action(SharedString::default());
        ui.set_recording(false);
        self.render(ui);
        true
    }

    fn cancel_keybind_editor(&self, ui: &AppWindow) {
        {
            let mut state = self.inner.borrow_mut();
            let Some(editor) = state.keybind_editor.take() else {
                return;
            };
            let previous_selection = editor.previous_selection();
            state.keybind_detail_open = previous_selection.is_some();
            state.selected_keybind = previous_selection;
            state.action_composer = None;
            state.action_query.clear();
            state.error_message.clear();
        }
        ui.set_new_keybind_chord(SharedString::default());
        ui.set_new_keybind_action(SharedString::default());
        ui.set_recording(false);
        self.render(ui);
    }

    fn commit_keybind_add(&self, ui: &AppWindow) {
        let is_new = self
            .inner
            .borrow()
            .keybind_editor
            .as_ref()
            .is_some_and(KeybindEditor::is_new);
        if !is_new {
            return;
        }
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before adding keybinds.".to_string(),
            );
            return;
        }
        let composed = {
            let state = self.inner.borrow();
            state.action_composer.as_ref().map(composer_submission)
        };
        let chord = ui.get_new_keybind_chord().to_string();
        let action = match composed {
            Some((line, missing)) => {
                if missing {
                    self.set_error(
                        ui,
                        "Fill the required arguments marked * before adding the keybind."
                            .to_string(),
                    );
                    return;
                }
                line
            }
            None => ui.get_new_keybind_action().to_string(),
        };
        self.commit_new_keybind(ui, &chord, &action);
    }

    fn commit_new_keybind(&self, ui: &AppWindow, chord: &str, action: &str) -> bool {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before adding keybinds.".to_string(),
            );
            return false;
        }
        let chord = chord.trim();
        let action = action.trim();
        if chord.is_empty() || action.is_empty() {
            self.set_error(ui, "A keybind needs a chord and an action.".to_string());
            return false;
        }
        if keybind_chord_exists(&self.inner.borrow(), chord) {
            self.set_error(
                ui,
                format!(
                    "{chord} is already bound. Cancel, then select it in the keybind list and use Change action instead."
                ),
            );
            return false;
        }
        if !self.set_keybind(ui, chord, action) {
            return false;
        }
        {
            let mut state = self.inner.borrow_mut();
            finish_keybind_edit_state(&mut state, chord);
            state.status_message = format!("Added {chord}");
        }
        ui.set_new_keybind_chord(SharedString::default());
        ui.set_new_keybind_action(SharedString::default());
        ui.set_recording(false);
        self.render(ui);
        true
    }

    fn set_keybind(&self, ui: &AppWindow, chord: &str, action: &str) -> bool {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before changing keybinds.".to_string(),
            );
            return false;
        }
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return false;
        }
        let chord = chord.trim();
        let action = action.trim();
        if chord.is_empty() || action.is_empty() {
            self.set_error(ui, "A keybind needs a chord and an action.".to_string());
            return false;
        }
        {
            let mut state = self.inner.borrow_mut();
            state
                .edits
                .remove(&format!("{}{}", config::KEYBIND_DELETE_PREFIX, chord));
            if let Some((path, _, _)) = pending_keybind_rename(&state, chord) {
                let value = match effective_keybind_value(&state, chord) {
                    Some(Value::Table(mut table)) => {
                        table.insert("action".to_string(), Value::String(action.to_string()));
                        Value::Table(table)
                    }
                    _ => Value::String(action.to_string()),
                };
                state.edits.set(path, Some(value));
            } else {
                let table_path = format!("{}{}", config::KEYBIND_TABLE_PREFIX, chord);
                if let Some(Some(Value::Table(table))) = state.edits.value_for(&table_path) {
                    let mut value = Value::Table(table.clone());
                    set_value_suffix(
                        &mut value,
                        "action",
                        Some(Value::String(action.to_string())),
                    );
                    if let Value::Table(table) = value {
                        state.edits.set(table_path, Some(Value::Table(table)));
                    }
                } else {
                    state.edits.set(
                        format!("{}{}", config::KEYBIND_SET_PREFIX, chord),
                        Some(Value::String(action.to_string())),
                    );
                }
            }
            state.edits.push_history();
            state.error_message.clear();
            state.selected_keybind = Some(chord.to_string());
            state.action_composer = None;
        }
        self.render(ui);
        true
    }

    fn keybind_original_table(state: &State, chord: &str) -> Option<Value> {
        config_table(state, "keybinds")
            .and_then(|table| table.get(chord))
            .map(|value| match value {
                Value::Table(table) => Value::Table(table.clone()),
                Value::String(action) => {
                    let mut table = toml::Table::new();
                    table.insert("action".to_string(), Value::String(action.clone()));
                    Value::Table(table)
                }
                value => value.clone(),
            })
    }

    fn keybind_table_for_edit(state: &State, chord: &str) -> Value {
        let table_path = format!("{}{}", config::KEYBIND_TABLE_PREFIX, chord);
        if let Some(Some(Value::Table(table))) = state.edits.value_for(&table_path) {
            return Value::Table(table.clone());
        }
        let mut table = match Self::keybind_original_table(state, chord) {
            Some(Value::Table(table)) => table,
            _ => toml::Table::new(),
        };
        if let Some(Some(Value::String(action))) =
            state
                .edits
                .value_for(&format!("{}{}", config::KEYBIND_SET_PREFIX, chord))
        {
            table.insert("action".to_string(), Value::String(action.clone()));
        }
        Value::Table(table)
    }

    fn set_keybind_field_option(&self, ui: &AppWindow, path: &str, value: Option<Value>) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before changing keybind fields.".to_string(),
            );
            return;
        }
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return;
        }
        let Some((chord, suffix)) = config::parse_keybind_field_path(path) else {
            return;
        };
        {
            let mut state = self.inner.borrow_mut();
            apply_keybind_field_edit(&mut state, &chord, &suffix, value);
        }
        self.render(ui);
    }

    fn apply_action(&self, ui: &AppWindow, name: &str) {
        if self.inner.borrow().keybind_editor.is_none() {
            self.open_keybind_add(ui);
        }
        let chord = self
            .inner
            .borrow()
            .keybind_editor
            .as_ref()
            .and_then(KeybindEditor::chord)
            .map(str::to_string);
        let action = self
            .inner
            .borrow()
            .actions
            .iter()
            .find(|action| action.name == name)
            .map(|action| (action.usage.clone(), action.args.clone()));
        let Some((usage, args)) = action else {
            return self.select_action(ui, name);
        };
        let current_action = match chord.as_deref() {
            Some(chord) => {
                let state = self.inner.borrow();
                keybind_action(&state, chord)
            }
            None => {
                let draft = ui.get_new_keybind_action().to_string();
                if draft.trim().is_empty() {
                    None
                } else {
                    Some(draft)
                }
            }
        };
        if let Some(current) = current_action.as_deref()
            && umbriel::action_name(current).as_deref() == Some(name)
            && umbriel::parse_action_values(current, name, &args).is_none()
        {
            let restore = {
                let mut state = self.inner.borrow_mut();
                let restore = state
                    .action_composer
                    .take()
                    .map(|composer| composer.previous_text);
                state.error_message = match state.keybind_editor.as_ref() {
                    Some(KeybindEditor::Existing { .. }) => "Vespera cannot edit this action form. Open Raw TOML and change the binding's action there, or pick a different action.".to_string(),
                    _ => "This action uses an argument form the composer cannot edit. Edit it inline in the Action field.".to_string(),
                };
                restore
            };
            if let Some(previous) = restore {
                ui.set_new_keybind_action(SharedString::from(previous));
            }
            self.render(ui);
            return;
        }
        if args.is_empty() {
            return self.select_action(ui, name);
        }

        let presets = {
            let state = self.inner.borrow();
            let scratchpads = scratchpad_names(&state);
            args.iter()
                .map(|arg| {
                    umbriel::argument_presets(
                        arg,
                        name,
                        &state.live_outputs,
                        &state.live_windows,
                        &state.live_workspaces,
                        &state.live_effects,
                        &scratchpads,
                    )
                })
                .collect::<Vec<_>>()
        };
        let (values, custom, name_mode) =
            prefill_action_values(&args, &presets, current_action.as_deref(), name);
        let line = umbriel::action_line(name, &args, &values, &name_mode);
        let previous_text = {
            let state = self.inner.borrow();
            match state.action_composer.as_ref() {
                Some(composer) => composer.previous_text.clone(),
                None => ui.get_new_keybind_action().to_string(),
            }
        };
        {
            let mut state = self.inner.borrow_mut();
            state.action_composer = Some(ActionComposer {
                name: name.to_string(),
                usage,
                args,
                values,
                name_mode,
                presets,
                custom,
                previous_text,
            });
            state.action_query.clear();
            state.error_message.clear();
        }
        ui.set_new_keybind_action(SharedString::from(line));
        self.render(ui);
    }

    fn select_action(&self, ui: &AppWindow, name: &str) {
        let chord = self
            .inner
            .borrow()
            .keybind_editor
            .as_ref()
            .and_then(KeybindEditor::chord)
            .map(str::to_string);
        match chord {
            Some(chord) => {
                if self.set_keybind(ui, &chord, name) {
                    {
                        let mut state = self.inner.borrow_mut();
                        finish_keybind_edit_state(&mut state, &chord);
                        state.status_message = format!("Updated {chord} to {name}");
                    }
                    ui.set_new_keybind_chord(SharedString::default());
                    ui.set_new_keybind_action(SharedString::default());
                    self.render(ui);
                }
            }
            None => {
                if self.inner.borrow().keybind_editor.is_none() {
                    self.open_keybind_add(ui);
                }
                {
                    let mut state = self.inner.borrow_mut();
                    state.action_composer = None;
                    state.action_query.clear();
                }
                ui.set_new_keybind_action(SharedString::from(name));
                self.render(ui);
            }
        }
    }

    fn set_action_arg(&self, ui: &AppWindow, index: i32, value: &str) {
        let line = {
            let mut state = self.inner.borrow_mut();
            let Some(composer) = state.action_composer.as_mut() else {
                return;
            };
            let Some(slot) = usize::try_from(index)
                .ok()
                .filter(|slot| *slot < composer.values.len())
            else {
                return;
            };
            composer.values[slot] = value.to_string();
            if let Some(custom) = composer.custom.get_mut(slot) {
                *custom = true;
            }
            let line = umbriel::action_line(
                &composer.name,
                &composer.args,
                &composer.values,
                &composer.name_mode,
            );
            state.error_message.clear();
            line
        };
        ui.set_new_keybind_action(SharedString::from(line));
        self.render(ui);
    }

    fn select_action_arg(&self, ui: &AppWindow, index: i32, value: &str) {
        let line = {
            let mut state = self.inner.borrow_mut();
            let workspaces = state.live_workspaces.clone();
            let Some(composer) = state.action_composer.as_mut() else {
                return;
            };
            let Some(slot) = usize::try_from(index)
                .ok()
                .filter(|slot| *slot < composer.values.len())
            else {
                return;
            };
            if value == umbriel::CUSTOM_ARG_VALUE {
                if let Some(custom) = composer.custom.get_mut(slot) {
                    *custom = true;
                }
            } else {
                composer.values[slot] = value.to_string();
                if let Some(custom) = composer.custom.get_mut(slot) {
                    *custom = false;
                }
                let name_mode = composer
                    .args
                    .get(slot)
                    .is_some_and(|arg| action_arg_name_mode(arg, value, &workspaces));
                if let Some(mode) = composer.name_mode.get_mut(slot) {
                    *mode = name_mode;
                }
            }
            let line = umbriel::action_line(
                &composer.name,
                &composer.args,
                &composer.values,
                &composer.name_mode,
            );
            state.error_message.clear();
            line
        };
        ui.set_new_keybind_action(SharedString::from(line));
        self.render(ui);
    }

    fn toggle_action_arg_name(&self, ui: &AppWindow, index: i32) {
        let line = {
            let mut state = self.inner.borrow_mut();
            let Some(composer) = state.action_composer.as_mut() else {
                return;
            };
            let Some(slot) = usize::try_from(index)
                .ok()
                .filter(|slot| *slot < composer.name_mode.len())
            else {
                return;
            };
            toggle_name_mode(&mut composer.name_mode, slot);
            let line = umbriel::action_line(
                &composer.name,
                &composer.args,
                &composer.values,
                &composer.name_mode,
            );
            state.error_message.clear();
            line
        };
        ui.set_new_keybind_action(SharedString::from(line));
        self.render(ui);
    }

    fn apply_action_args(&self, ui: &AppWindow) {
        let (line, missing) = {
            let state = self.inner.borrow();
            let Some(composer) = state.action_composer.as_ref() else {
                return;
            };
            composer_submission(composer)
        };
        if missing {
            self.set_error(
                ui,
                "Fill the required arguments marked * before applying.".to_string(),
            );
            return;
        }
        let chord = self
            .inner
            .borrow()
            .keybind_editor
            .as_ref()
            .and_then(KeybindEditor::chord)
            .map(str::to_string);
        match chord {
            Some(chord) => {
                if self.set_keybind(ui, &chord, &line) {
                    {
                        let mut state = self.inner.borrow_mut();
                        finish_keybind_edit_state(&mut state, &chord);
                        state.status_message = format!("Updated {chord} to {line}");
                    }
                    ui.set_new_keybind_chord(SharedString::default());
                    ui.set_new_keybind_action(SharedString::default());
                    self.render(ui);
                }
            }
            None => {
                {
                    let mut state = self.inner.borrow_mut();
                    state.action_composer = None;
                    state.action_query.clear();
                    state.status_message = format!("Press Add keybind to use {line}");
                }
                ui.set_new_keybind_action(SharedString::from(line));
                self.render(ui);
            }
        }
    }

    fn cancel_action_args(&self, ui: &AppWindow) {
        let previous = self
            .inner
            .borrow_mut()
            .action_composer
            .take()
            .map(|composer| composer.previous_text)
            .unwrap_or_default();
        ui.set_new_keybind_action(SharedString::from(previous));
        self.render(ui);
    }

    fn record_chord(
        &self,
        ui: &AppWindow,
        text: &str,
        alt: bool,
        ctrl: bool,
        shift: bool,
        meta: bool,
    ) {
        match chord_from_event(text, alt, ctrl, shift, meta) {
            ChordResult::Chord(chord) => {
                ui.set_new_keybind_chord(SharedString::from(chord.clone()));
                ui.set_recording(false);
                self.inner.borrow_mut().status_message = format!("Recorded {chord}");
                self.render(ui);
            }
            ChordResult::Modifier => {
                self.inner.borrow_mut().status_message =
                    "Hold the modifiers and press a key.".to_string();
                self.render(ui);
            }
            ChordResult::Cancel => {
                ui.set_recording(false);
                self.inner.borrow_mut().status_message = "Recording cancelled".to_string();
                self.render(ui);
            }
        }
    }

    fn record_wheel(
        &self,
        ui: &AppWindow,
        direction: WheelDirection,
        alt: bool,
        ctrl: bool,
        shift: bool,
        meta: bool,
    ) {
        match chord_from_wheel(direction, alt, ctrl, shift, meta) {
            Some(chord) => {
                ui.set_new_keybind_chord(SharedString::from(chord.clone()));
                ui.set_recording(false);
                self.inner.borrow_mut().status_message = format!("Recorded {chord}");
                self.render(ui);
            }
            // Umbriel rejects a wheel chord without a modifier, so keep
            // recording and ask for one instead of staging a bare wheel.
            None => {
                self.inner.borrow_mut().status_message = "Hold a modifier and scroll.".to_string();
                self.render(ui);
            }
        }
    }

    fn add_keybind(&self, ui: &AppWindow, chord: &str, action: &str) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before adding keybinds.".to_string(),
            );
            return;
        }
        let composed = {
            let state = self.inner.borrow();
            state.action_composer.as_ref().map(composer_submission)
        };
        let action = match composed {
            Some((line, missing)) => {
                if missing {
                    self.set_error(
                        ui,
                        "Fill the required arguments marked * before adding the keybind."
                            .to_string(),
                    );
                    return;
                }
                line
            }
            None => action.to_string(),
        };
        self.commit_new_keybind(ui, chord, &action);
    }

    fn delete_keybind(&self, ui: &AppWindow, chord: &str) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw TOML buffer before deleting keybinds.".to_string(),
            );
            return;
        }
        if !self.inner.borrow().editing_enabled {
            self.set_error(
                ui,
                "Editing is disabled because Vespera would write to a packaged config.".to_string(),
            );
            return;
        }
        {
            let mut state = self.inner.borrow_mut();
            let pending_rename = pending_keybind_rename(&state, chord);
            state
                .edits
                .remove(&format!("{}{}", config::KEYBIND_SET_PREFIX, chord));
            state
                .edits
                .remove(&format!("{}{}", config::KEYBIND_TABLE_PREFIX, chord));
            match pending_rename {
                Some((path, from, _)) => {
                    state.edits.remove(&path);
                    state
                        .edits
                        .set(format!("{}{}", config::KEYBIND_DELETE_PREFIX, from), None);
                }
                None => {
                    state
                        .edits
                        .set(format!("{}{}", config::KEYBIND_DELETE_PREFIX, chord), None);
                }
            }
            state.edits.push_history();
            state.error_message.clear();
            deselect_keybind_after_delete(&mut state, chord);
            if matches!(
                &state.keybind_editor,
                Some(KeybindEditor::Existing { chord: target, .. })
                    | Some(KeybindEditor::Rename { chord: target, .. })
                    if target.as_str() == chord
            ) {
                state.keybind_editor = None;
                state.action_composer = None;
            }
        }
        self.render(ui);
    }

    fn select_raw_file(&self, ui: &AppWindow, path: &str) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the current raw buffer before switching files.".to_string(),
            );
            return;
        }
        let path = PathBuf::from(path);
        let Ok(content) = fs::read_to_string(&path) else {
            self.set_error(ui, format!("Could not read {}", path.display()));
            return;
        };
        {
            let mut state = self.inner.borrow_mut();
            state.raw_path = Some(path);
            state.raw_content = content.clone();
            state.raw_original = content;
            state.raw_dirty = false;
            state.raw_status.clear();
            state.raw_jump_offset = None;
        }
        self.render(ui);
    }

    fn raw_edited(&self, ui: &AppWindow, text: &str) {
        let dirty = {
            let mut state = self.inner.borrow_mut();
            state.raw_content = text.to_string();
            state.raw_dirty = text != state.raw_original;
            if state.raw_dirty {
                // A diagnostic jump addresses the pre-edit text. Drop the stale offset so
                // the next snapshot cannot recompute it into a new line and re-select it.
                state.raw_jump_offset = None;
            }
            state.raw_dirty
        };
        if dirty {
            // Clear the UI offset before any render so `changed jump_line` sees -1 and
            // cannot request a jump. An edit reverted to the original text keeps the jump.
            ui.set_raw_jump_offset(-1);
        }
        ui.set_raw_dirty(dirty);
        ui.set_raw_status(SharedString::from(if dirty {
            "Unsaved raw changes"
        } else {
            ""
        }));
        apply_raw_content(ui, text, &self.raw_highlight);
    }

    fn save_raw(&self, ui: &AppWindow) {
        if self.block_if_conflict(ui) {
            return;
        }
        if !self.inner.borrow().route_drafts.is_empty() {
            self.set_error(
                ui,
                "Save or discard route edits before saving raw TOML.".to_string(),
            );
            return;
        }
        if self.inner.borrow().edits.is_dirty() {
            self.set_error(
                ui,
                "Save config or discard field changes before saving raw TOML.".to_string(),
            );
            return;
        }
        let (binary, config, path, content) = {
            let state = self.inner.borrow();
            (
                state.binary.clone(),
                state.config.clone(),
                state.raw_path.clone(),
                state.raw_content.clone(),
            )
        };
        let Some(path) = path else {
            self.set_error(ui, "No raw file selected.".to_string());
            return;
        };
        match edit::save_raw(&config, &path, &content, &binary) {
            Ok(outcome) => {
                let mut state = self.inner.borrow_mut();
                state.error_message.clear();
                state.raw_original = content.clone();
                state.raw_dirty = false;
                state.raw_status = if outcome.warnings > 0 {
                    format!(
                        "Saved raw file · {} warning{}",
                        outcome.warnings,
                        if outcome.warnings == 1 { "" } else { "s" }
                    )
                } else {
                    "Saved raw file".to_string()
                };
                state.config = ConfigModel::load(&config.root);
                state.watch = state.watch.after_write(&state.config, &outcome.written);
                state.external_changes = state.watch.changes();
                refresh_edit_state(&mut state);
                state.diagnostics = build_diagnostics(&state);
                drop(state);
                self.render(ui);
            }
            Err(SaveError::Validation(diagnostics)) => {
                let message = match diagnostics.first() {
                    Some(first) => format!(
                        "{} ({} error{})",
                        first.message,
                        diagnostics.len(),
                        if diagnostics.len() == 1 { "" } else { "s" }
                    ),
                    None => "The raw configuration did not validate.".to_string(),
                };
                self.set_error(ui, message);
            }
            Err(SaveError::Message(message)) => self.set_error(ui, message),
        }
    }

    fn reload_raw(&self, ui: &AppWindow) {
        let path = self.inner.borrow().raw_path.clone();
        let Some(path) = path else {
            return;
        };
        match fs::read_to_string(&path) {
            Ok(content) => {
                {
                    let mut state = self.inner.borrow_mut();
                    state.raw_content = content.clone();
                    state.raw_original = content;
                    state.raw_dirty = false;
                    state.raw_status = "Reloaded from disk".to_string();
                    state.raw_jump_offset = None;
                    state.error_message.clear();
                }
                self.render(ui);
            }
            Err(error) => self.set_error(ui, format!("Could not read {}: {error}", path.display())),
        }
    }

    fn open_diagnostic(&self, ui: &AppWindow, file: &str, line: i32) {
        if self.inner.borrow().raw_dirty {
            self.set_error(
                ui,
                "Save or reload the raw buffer before opening a diagnostic.".to_string(),
            );
            return;
        }
        let root = self.inner.borrow().config.root.clone();
        let candidate = if file.is_empty() {
            root.clone()
        } else {
            PathBuf::from(file)
        };
        let path = if candidate.is_file() {
            fs::canonicalize(&candidate).unwrap_or(candidate)
        } else {
            let loaded = self.inner.borrow().config.loaded.clone();
            loaded
                .into_iter()
                .find(|path| path.ends_with(&candidate) || path == &candidate)
                .unwrap_or(root)
        };
        let Ok(content) = fs::read_to_string(&path) else {
            self.set_error(ui, format!("Could not read {}", path.display()));
            return;
        };
        let offset = byte_offset_for_line(&content, line);
        {
            let mut state = self.inner.borrow_mut();
            state.raw_path = Some(path);
            state.raw_content = content.clone();
            state.raw_original = content;
            state.raw_dirty = false;
            state.raw_status = format!("Opened from diagnostic at line {}", line.max(1));
            state.raw_jump_offset = Some(offset);
            state.show_advanced = true;
            state.current_section = "raw".to_string();
            state.query.clear();
        }
        self.render(ui);
        ui.set_raw_jump_offset(-1);
        ui.set_raw_jump_offset(offset as i32);
    }

    fn revert_option(&self, ui: &AppWindow, path: &str) {
        if let Some((chord, suffix)) = config::parse_keybind_field_path(path) {
            let changed = {
                let mut state = self.inner.borrow_mut();
                revert_keybind_field(&mut state, &chord, &suffix)
            };
            if changed {
                self.render(ui);
            }
            return;
        }

        let previous = self.inner.borrow().edits.pending().clone();
        self.inner.borrow_mut().edits.remove(path);
        match self.sync_previews() {
            Ok(()) => {
                let mut state = self.inner.borrow_mut();
                state.edits.push_history();
                state.error_message.clear();
            }
            Err(error) => {
                {
                    let mut state = self.inner.borrow_mut();
                    state.edits.replace(previous);
                    state.error_message = error.to_string();
                }
                let _ = self.sync_previews();
            }
        }
        self.render(ui);
    }

    fn schema_option(&self, path: &str) -> Option<OptionDef> {
        let state = self.inner.borrow();
        if let Some(option) = state.schema.get(path) {
            return Some(option.clone());
        }
        if let Some(schema_path) = rule_schema_path(path) {
            return state.schema.get(&schema_path).cloned();
        }
        let schema_path = named_schema_path(&state, path)?;
        state.schema.get(&schema_path).cloned()
    }

    fn step_enum(&self, ui: &AppWindow, path: &str, delta: i32) {
        let Some(option) = self.schema_option(path) else {
            return;
        };
        if is_output_workspaces(&option) {
            let current = {
                let state = self.inner.borrow();
                effective_value_owned(&state, path)
            };
            let next = workspace_model_step(current.as_ref(), delta);
            self.set_enum(ui, path, next);
            return;
        }
        // `output_mode` is a live preset list, not a schema enum: the row model
        // carries the advertised modes plus Umbriel's keywords, while the schema
        // option has no values at all.
        let choices = if option.format.as_deref() == Some("output_mode") {
            self.row_enum_choices(path)
        } else {
            option.values.clone()
        };
        if choices.is_empty() {
            return;
        }
        let current = {
            let state = self.inner.borrow();
            effective_value_owned(&state, path)
                .as_ref()
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| {
                    option
                        .default
                        .as_ref()
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string)
                })
        };
        let index = current
            .as_deref()
            .and_then(|value| choices.iter().position(|candidate| candidate == value))
            .unwrap_or(0);
        let count = choices.len() as i32;
        let next = (index as i32 + delta).rem_euclid(count) as usize;
        self.set_option(ui, path, Some(Value::String(choices[next].clone())));
    }

    /// The values the rendered row offers. Only an `output_mode` row needs this
    /// indirection; its choices are live modes that the schema cannot know.
    fn row_enum_choices(&self, key: &str) -> Vec<String> {
        for group_index in 0..self.groups_model.row_count() {
            let Some(group) = self.groups_model.row_data(group_index) else {
                continue;
            };
            for row_index in 0..group.rows.row_count() {
                let Some(row) = group.rows.row_data(row_index) else {
                    continue;
                };
                if row.key.as_str() == key && row.kind.as_str() == "enum" {
                    return row
                        .enum_values
                        .iter()
                        .map(|value| value.to_string())
                        .collect();
                }
            }
        }
        Vec::new()
    }

    fn set_enum(&self, ui: &AppWindow, path: &str, value: &str) {
        let Some(option) = self.schema_option(path) else {
            return;
        };
        if is_output_workspaces(&option) {
            let current = {
                let state = self.inner.borrow();
                effective_value_owned(&state, path)
            };
            if let Some(next) = workspace_model_value(value, current.as_ref()) {
                self.set_option(ui, path, Some(next));
            }
            return;
        }
        // An `output_mode` list is a live preset set, not a schema enum, so a
        // picked mode must be accepted even though `values` is empty.
        if !option.values.iter().any(|candidate| candidate == value)
            && option.format.as_deref() != Some("output_mode")
        {
            return;
        }
        self.set_option(ui, path, Some(Value::String(value.to_string())));
    }

    fn set_number(&self, ui: &AppWindow, path: &str, value: f64) {
        let Some(option) = self.schema_option(path) else {
            return;
        };
        if is_output_workspaces(&option) {
            if let Some(next) = workspace_count_value(value) {
                self.set_option(ui, path, Some(next));
            }
            return;
        }
        let value = clamp_number(&option, value);
        let value = if option.type_name == "int" {
            Value::Integer(value.round() as i64)
        } else {
            Value::Float((value * 1000.0).round() / 1000.0)
        };
        self.set_option(ui, path, Some(value));
    }

    /// Stage Umbriel's `[x, y]` pair from the two Position fields.
    ///
    /// Both fields empty means automatic placement. Umbriel defines automatic
    /// placement by the key's absence, not by an empty array, and an empty array
    /// is ignored with a warning, so a configured pair is never overwritten with
    /// one. Partial input stages nothing, so it cannot be saved.
    fn set_position(&self, ui: &AppWindow, path: &str, x: &str, y: &str) {
        match parse_position(x, y) {
            Ok(Some([x, y])) => self.set_option(
                ui,
                path,
                Some(Value::Array(vec![Value::Integer(x), Value::Integer(y)])),
            ),
            Ok(None) => {
                let configured = self.inner.borrow().config.value_at(path).is_some();
                if configured {
                    self.set_error(
                        ui,
                        "This output has a configured position. Remove the position key in Raw TOML to restore automatic placement.".to_string(),
                    );
                }
            }
            Err(message) => self.set_error(ui, message),
        }
    }

    fn set_text(&self, ui: &AppWindow, path: &str, text: &str) {
        let Some(option) = self.schema_option(path) else {
            return;
        };
        let text = text.trim();
        if option.type_name == "color" && !is_hex_color(text) {
            self.set_error(ui, format!("{text:?} is not a #RRGGBB or #RRGGBBAA color."));
            return;
        }
        if text.is_empty()
            && config::parse_rule_draft(path).is_some()
            && matches!(
                option.type_name.as_str(),
                "int" | "float" | "float_or_table" | "int_or_string"
            )
        {
            self.set_option(ui, path, None);
            return;
        }
        if option.type_name == "int"
            || option.type_name == "float"
            || option.type_name == "float_or_table"
        {
            match text.parse::<f64>() {
                Ok(number) => self.set_number(ui, path, number),
                Err(_) => self.set_error(ui, format!("{text:?} is not a number.")),
            }
            return;
        }
        if option.type_name == "int_or_string" {
            if text.is_empty() {
                self.set_error(ui, "This value cannot be empty.".to_string());
                return;
            }
            if let Ok(number) = text.parse::<i64>() {
                self.set_option(
                    ui,
                    path,
                    Some(Value::Integer(clamp_number(&option, number as f64) as i64)),
                );
            } else {
                self.set_option(ui, path, Some(Value::String(text.to_string())));
            }
            return;
        }
        self.set_option(ui, path, Some(Value::String(text.to_string())));
    }

    fn list_values_for(&self, option: &OptionDef, path: &str) -> Vec<SharedString> {
        let state = self.inner.borrow();
        let value = if config::parse_rule_draft(path).is_some() {
            rule_value_for_path(&state, path)
        } else {
            effective_value_owned(&state, path)
        };
        list_values(option, value.as_ref())
    }

    fn commit_list(
        &self,
        ui: &AppWindow,
        path: &str,
        option: &OptionDef,
        items: Vec<SharedString>,
    ) {
        let array = if is_output_workspaces(option) {
            match workspace_names_array(&items) {
                Ok(array) => array,
                Err(message) => {
                    self.set_error(ui, message);
                    return;
                }
            }
        } else {
            let mut array = Vec::with_capacity(items.len());
            for item in items {
                match list_item_value(option, item.as_str()) {
                    Ok(value) => array.push(value),
                    Err(message) => {
                        self.set_error(ui, message);
                        return;
                    }
                }
            }
            array
        };
        self.set_option(ui, path, Some(Value::Array(array)));
    }

    fn set_list_item(&self, ui: &AppWindow, path: &str, index: i32, text: &str) {
        let Some(option) = self.schema_option(path) else {
            return;
        };
        if !supports_list(&option) {
            return;
        }
        let mut items = self.list_values_for(&option, path);
        let Some(slot) = usize::try_from(index)
            .ok()
            .filter(|slot| *slot < items.len())
        else {
            return;
        };
        items[slot] = SharedString::from(text);
        self.commit_list(ui, path, &option, items);
    }

    fn add_list_item(&self, ui: &AppWindow, path: &str, text: &str) {
        let text = text.trim();
        let Some(option) = self.schema_option(path) else {
            return;
        };
        if !supports_list(&option) {
            return;
        }
        if text.is_empty() {
            if is_output_workspaces(&option) {
                self.set_error(ui, "Workspace names cannot be empty.".to_string());
            }
            return;
        }
        let mut items = self.list_values_for(&option, path);
        items.push(SharedString::from(text));
        self.commit_list(ui, path, &option, items);
    }

    fn remove_list_item(&self, ui: &AppWindow, path: &str, index: i32) {
        let Some(option) = self.schema_option(path) else {
            return;
        };
        if !supports_list(&option) {
            return;
        }
        let mut items = self.list_values_for(&option, path);
        let Some(slot) = usize::try_from(index)
            .ok()
            .filter(|slot| *slot < items.len())
        else {
            return;
        };
        items.remove(slot);
        if is_output_workspaces(&option) && items.is_empty() {
            self.set_error(ui, EMPTY_WORKSPACE_LIST.to_string());
            return;
        }
        self.commit_list(ui, path, &option, items);
    }

    fn apply_changes(&self, ui: &AppWindow) {
        if self.block_if_conflict(ui) {
            return;
        }
        if !self.inner.borrow().route_drafts.is_empty() {
            self.set_error(
                ui,
                "Save or discard route edits before saving config.".to_string(),
            );
            return;
        }
        let routing_error = self.inner.borrow().routing_error.clone();
        if !routing_error.is_empty() {
            self.set_error(ui, routing_error);
            return;
        }
        let (binary, config, pending, routing) = {
            let state = self.inner.borrow();
            (
                state.binary.clone(),
                state.config.clone(),
                state.edits.pending().clone(),
                state.routing.clone(),
            )
        };
        match Routing::load(&config.root) {
            Ok(current) if current == routing => {}
            Ok(_) => {
                self.set_error(
                    ui,
                    "File routing changed on disk. Refresh and try again.".to_string(),
                );
                return;
            }
            Err(error) => {
                self.set_error(ui, error.to_string());
                return;
            }
        }

        // Re-run every value through Umbriel's parser before touching files.
        // The live preview should already have done this, but a key can become
        // invalid after an external config change.
        for (path, value) in &pending {
            if !is_pre_save_revalidated(path) {
                continue;
            }
            if let Some(value) = value
                && let Err(error) = umbriel::set(&binary, path, &umbriel::to_toml_literal(value))
            {
                self.set_error(ui, format!("Could not validate {path}: {error}"));
                return;
            }
        }

        let had_rule_adds = pending.keys().any(|path| config::is_rule_add_path(path));
        match edit::save(&config, &pending, &binary, &routing) {
            Ok(outcome) => {
                let mut state = self.inner.borrow_mut();
                state.error_message.clear();
                if let Err(error) = edit::restore_all_previews(&binary, &mut state.edits) {
                    state.error_message = format!(
                        "Saved, but a preview override could not be restored: {error}. It stays in the recovery journal and will be restored the next time Vespera starts."
                    );
                }
                state.edits.clear_pending();
                state.config = ConfigModel::load(&config.root);
                state.watch = state.watch.after_write(&state.config, &outcome.written);
                state.external_changes = state.watch.changes();
                refresh_edit_state(&mut state);
                reload_raw_buffer(&mut state);
                if had_rule_adds {
                    state.selected_rule = usize::MAX;
                }
                state.diagnostics = build_diagnostics(&state);
                let mut status = String::from("Saved");
                if outcome.warnings > 0 {
                    status.push_str(&format!(
                        " · {} warning{}",
                        outcome.warnings,
                        if outcome.warnings == 1 { "" } else { "s" }
                    ));
                }
                for note in &outcome.notes {
                    status.push_str(" · ");
                    status.push_str(note);
                }
                state.status_message = status;
                drop(state);
                self.render(ui);
            }
            Err(SaveError::Validation(diagnostics)) => {
                let message = match diagnostics.first() {
                    Some(first) => format!(
                        "{} ({} error{})",
                        first.message,
                        diagnostics.len(),
                        if diagnostics.len() == 1 { "" } else { "s" }
                    ),
                    None => "The configuration did not validate.".to_string(),
                };
                self.set_error(ui, message);
            }
            Err(SaveError::Message(message)) => self.set_error(ui, message),
        }
    }

    fn discard_changes(&self, ui: &AppWindow) {
        let binary = self.inner.borrow().binary.clone();
        {
            let mut state = self.inner.borrow_mut();
            match edit::restore_all_previews(&binary, &mut state.edits) {
                Ok(()) => {
                    state.status_message = "Changes discarded".to_string();
                    state.error_message.clear();
                }
                Err(error) => {
                    state.status_message.clear();
                    state.error_message = format!(
                        "Changes discarded, but a preview override could not be restored: {error}. It stays in the recovery journal and will be restored the next time Vespera starts."
                    );
                }
            }
            // Keep failed preview backups so the journal and the session agree.
            state.edits.clear_pending();
        }
        self.render(ui);
    }

    fn toggle_group(&self, ui: &AppWindow, title: &str, expanded: bool) {
        {
            let mut state = self.inner.borrow_mut();
            if !state.query.trim().is_empty() {
                return;
            }
            state.group_selection_touched = true;
            state.expanded_group = if expanded {
                None
            } else {
                Some(title.to_string())
            };
        }
        self.render(ui);
    }

    fn undo(&self, ui: &AppWindow) {
        let changed = {
            let mut state = self.inner.borrow_mut();
            state.edits.undo()
        };
        if changed {
            if let Err(error) = self.sync_previews() {
                self.inner.borrow_mut().error_message = error.to_string();
            }
            self.render(ui);
        }
    }

    fn redo(&self, ui: &AppWindow) {
        let changed = {
            let mut state = self.inner.borrow_mut();
            state.edits.redo()
        };
        if changed {
            if let Err(error) = self.sync_previews() {
                self.inner.borrow_mut().error_message = error.to_string();
            }
            self.render(ui);
        }
    }

    fn set_error(&self, ui: &AppWindow, message: String) {
        {
            let mut state = self.inner.borrow_mut();
            state.error_message = message;
            state.status_message.clear();
        }
        self.render(ui);
    }

    fn open_config_folder(&self, ui: &AppWindow) {
        let folder = self
            .inner
            .borrow()
            .config
            .root
            .parent()
            .map(Path::to_path_buf);
        let Some(folder) = folder else {
            self.inner.borrow_mut().config_action_status =
                "No configuration folder to open.".to_string();
            self.render(ui);
            return;
        };
        if !folder.is_dir() {
            self.inner.borrow_mut().config_action_status =
                format!("Config folder not found: {}", shorten_path(&folder));
            self.render(ui);
            return;
        }
        // Non-blocking: the portal request is modal and blocks its own thread.
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let status = match file_picker::open_directory(&folder) {
                Ok(()) => format!("Opened {}", shorten_path(&folder)),
                Err(error) => open_directory_fallback_status(&folder, error),
            };
            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.set_config_action_status(SharedString::from(status));
            });
        });
    }

    fn export_configs(&self, ui: &AppWindow) {
        let (config, folder) = {
            let state = self.inner.borrow();
            (
                state.config.clone(),
                state.config.root.parent().map(Path::to_path_buf),
            )
        };
        let status = match folder.as_deref().filter(|folder| folder.is_dir()) {
            Some(folder) => match file_picker::pick_export_folder(folder) {
                Ok(Some(destination)) => match export::export_configs_to(&config, &destination) {
                    Ok(result) => format!(
                        "Exported {} files to {}",
                        result.files,
                        result.directory.display()
                    ),
                    Err(error) => format!("Export failed: {error}"),
                },
                Ok(None) => "Export cancelled".to_string(),
                Err(error) => match export::export_configs(&config) {
                    Ok(result) => format!(
                        "Portal unavailable ({error}); exported {} files to {} via the state directory",
                        result.files,
                        result.directory.display()
                    ),
                    Err(fallback_error) => {
                        format!("Export failed: {error}; state export failed too: {fallback_error}")
                    }
                },
            },
            None => match export::export_configs(&config) {
                Ok(result) => format!(
                    "Exported {} files to {}",
                    result.files,
                    result.directory.display()
                ),
                Err(error) => format!("Export failed: {error}"),
            },
        };
        self.inner.borrow_mut().config_action_status = status;
        self.render(ui);
    }

    /// Create the missing user configuration from the Dashboard action.
    ///
    /// In packaged mode the card also offers a blank starter, which must target
    /// the user path rather than the read-only packaged selection. Synchronous by
    /// design: creation is a single small file, so the button's busy state is
    /// advisory only. Every path clears `creating_config`.
    fn create_config(&self, ui: &AppWindow) {
        let (binary, root) = {
            let state = self.inner.borrow();
            let root = state
                .config_copy
                .as_ref()
                .map_or_else(|| state.config.root.clone(), |offer| offer.target.clone());
            (state.binary.clone(), root)
        };
        if fs::symlink_metadata(&root).is_ok() {
            // The file may have appeared while the card was showing (another
            // tool, a dotfiles sync, a second window). Reconcile with what is
            // actually on disk so the card never contradicts the filesystem,
            // then keep the refusal message visible.
            self.inner.borrow_mut().config_copy = None;
            self.reload(ui);
            self.set_error(
                ui,
                format!(
                    "{} already exists. Vespera will not overwrite it.",
                    root.display()
                ),
            );
            return;
        }
        if !config::is_user_config_path(&config::resolve_missing_path(&root)) {
            self.set_error(
                ui,
                format!(
                    "Refusing to create a configuration outside your user config: {}.",
                    root.display()
                ),
            );
            return;
        }

        {
            let mut state = self.inner.borrow_mut();
            state.creating_config = true;
            state.error_message.clear();
        }
        self.render(ui);
        ui.window().request_redraw();

        let result = edit::create_config(&binary, &root);
        self.inner.borrow_mut().creating_config = false;

        match result {
            Ok(outcome) => {
                {
                    let mut state = self.inner.borrow_mut();
                    state.config.root = root.clone();
                    state.config_copy = None;
                    let path = shorten_path(&root);
                    state.status_message =
                        format!("Created {path}{}", create_warning_status(&outcome.warnings));
                }
                self.reload(ui);
            }
            Err(SaveError::Validation(diagnostics)) => {
                self.set_error(ui, create_config_validation_message(&diagnostics, &root));
            }
            Err(SaveError::Message(message)) => self.set_error(ui, message),
        }
        ui.window().request_redraw();
    }

    /// Copy the packaged configuration into the absent user config.
    ///
    /// The bytes are published by `edit::create_config_from_bytes`, so the
    /// validation gate, the no-clobber link, the `0644` mode, and the failure
    /// cleanup are exactly the blank starter's. Synchronous like creation, so
    /// `copying_config` is advisory only; every path clears it.
    fn copy_config(&self, ui: &AppWindow) {
        let (binary, offer) = {
            let state = self.inner.borrow();
            (state.binary.clone(), state.config_copy.clone())
        };
        let Some(offer) = offer else {
            self.set_error(
                ui,
                "No packaged configuration is available to copy.".to_string(),
            );
            return;
        };

        {
            let mut state = self.inner.borrow_mut();
            state.copying_config = true;
            state.error_message.clear();
        }
        self.render(ui);
        ui.window().request_redraw();

        let result = fs::read(&offer.source)
            .map_err(|error| {
                SaveError::Message(format!(
                    "Could not read {}: {error}",
                    offer.source.display()
                ))
            })
            .and_then(|bytes| edit::create_config_from_bytes(&binary, &offer.target, &bytes));
        self.inner.borrow_mut().copying_config = false;

        match result {
            Ok(outcome) => {
                {
                    let mut state = self.inner.borrow_mut();
                    state.config.root = offer.target.clone();
                    state.config_copy = None;
                    let path = shorten_path(&offer.target);
                    state.status_message = format!(
                        "Copied the packaged configuration to {path}{}",
                        create_warning_status(&outcome.warnings)
                    );
                }
                self.reload(ui);
            }
            Err(error) => {
                let appeared = fs::symlink_metadata(&offer.target).is_ok();
                {
                    let mut state = self.inner.borrow_mut();
                    state.config_copy = if appeared {
                        // The target appeared during the copy: drop the now
                        // impossible offer and adopt the user file below.
                        None
                    } else {
                        copy_offer(state.config_pinned, &state.config.root)
                    };
                }
                if appeared {
                    self.reload(ui);
                }
                let message = match error {
                    SaveError::Validation(diagnostics) => {
                        create_config_validation_message(&diagnostics, &offer.target)
                    }
                    SaveError::Message(message) => message,
                };
                self.set_error(ui, message);
            }
        }
        ui.window().request_redraw();
    }

    fn ensure_visible_section(&self) {
        let hidden = {
            let state = self.inner.borrow();
            !section_is_visible(&state, &state.current_section)
        };
        if hidden {
            let mut state = self.inner.borrow_mut();
            state.current_section = "dashboard".to_string();
            state.selected_rule = 0;
            state.action_composer = None;
            state.keybind_editor = None;
            reset_keybind_navigation(&mut state);
        }
    }

    fn render(&self, ui: &AppWindow) {
        self.ensure_visible_section();
        crate::theme::apply_window_radius(ui, window_corner_radius(&self.inner.borrow()));
        let snapshot = self.snapshot(ui);

        if ui.get_query().as_str() != snapshot.query {
            ui.set_query(SharedString::from(snapshot.query.clone()));
        }
        ui.set_advanced(snapshot.advanced);
        ui.set_sections(ModelRc::new(VecModel::from(snapshot.sections)));
        ui.set_active_section_offset(snapshot.active_section_offset);
        ui.set_active_section_height(snapshot.active_section_height);
        sync_groups_model(&self.groups_model, snapshot.groups);
        ui.set_diagnostics(ModelRc::new(VecModel::from(snapshot.diagnostics)));
        ui.set_page_kind(SharedString::from(snapshot.page_kind));
        ui.set_page_icon(SharedString::from(snapshot.page_icon));
        ui.set_page_title(SharedString::from(snapshot.title));
        ui.set_page_subtitle(SharedString::from(snapshot.subtitle));
        ui.set_default_app_items(ModelRc::new(VecModel::from(snapshot.default_app_items)));
        ui.set_default_apps_ready(snapshot.default_apps_ready);
        ui.set_default_apps_undo_enabled(snapshot.default_apps_undo_enabled);
        ui.set_status_left(SharedString::from(snapshot.status_left));
        ui.set_version_line(SharedString::from(snapshot.version_line));
        ui.set_app_version(SharedString::from(snapshot.app_version));
        ui.set_app_license(SharedString::from(snapshot.app_license));
        ui.set_schema_line(SharedString::from(snapshot.schema_line));
        ui.set_schema_detail(SharedString::from(snapshot.schema_detail));
        ui.set_config_line(SharedString::from(snapshot.config_line));
        ui.set_config_source_label(SharedString::from(snapshot.config_source_label));
        ui.set_config_includes_line(SharedString::from(snapshot.config_includes_line));
        ui.set_blocking_count(snapshot.blocking_count);
        ui.set_warning_count(snapshot.warning_count);
        ui.set_diagnostics_badge(snapshot.diagnostics_badge);
        ui.set_live_line(SharedString::from(snapshot.live_line));
        ui.set_umbriel_installed_line(SharedString::from(snapshot.umbriel_installed_line));
        ui.set_metadata_line(SharedString::from(snapshot.metadata_line));
        ui.set_metadata_match(snapshot.metadata_match);
        ui.set_diag_count(snapshot.diag_count);
        ui.set_dirty(snapshot.dirty);
        ui.set_pending_label(SharedString::from(snapshot.pending_label));
        ui.set_pending_line(SharedString::from(snapshot.pending_line));
        ui.set_can_undo(snapshot.can_undo);
        ui.set_can_redo(snapshot.can_redo);
        ui.set_restart_needed(snapshot.restart_needed);
        ui.set_error_message(SharedString::from(snapshot.error_message));
        ui.set_config_action_status(SharedString::from(snapshot.config_action_status));
        ui.set_external_change_message(SharedString::from(snapshot.external_change_message));
        ui.set_editing_enabled(snapshot.editing_enabled);
        ui.set_config_missing(snapshot.config_missing);
        ui.set_config_missing_path(SharedString::from(snapshot.config_missing_path));
        ui.set_config_copy_offered(snapshot.config_copy_offered);
        ui.set_config_copy_source(SharedString::from(snapshot.config_copy_source));
        ui.set_config_copy_target(SharedString::from(snapshot.config_copy_target));
        ui.set_config_copy_notice(SharedString::from(snapshot.config_copy_notice));
        ui.set_creating_config(snapshot.creating_config);
        ui.set_copying_config(snapshot.copying_config);
        ui.set_rules(ModelRc::new(VecModel::from(snapshot.rules)));
        ui.set_rules_visible(snapshot.rules_visible);
        ui.set_rule_summary(SharedString::from(snapshot.rule_summary));
        ui.set_rule_selected_title(SharedString::from(snapshot.rule_selected_title));
        ui.set_rule_selected_detail(SharedString::from(snapshot.rule_selected_detail));
        ui.set_picker_open(snapshot.picker_open);
        ui.set_picker_autostart(snapshot.picker_autostart);
        ui.set_picker_items(ModelRc::new(VecModel::from(snapshot.picker_items)));
        ui.set_picker_error(SharedString::from(snapshot.picker_error));
        ui.set_keybinds(ModelRc::new(VecModel::from(snapshot.keybinds)));
        ui.set_keybinds_visible(snapshot.keybinds_visible);
        ui.set_keybind_summary(SharedString::from(snapshot.keybind_summary));
        if ui.get_keybind_query().as_str() != snapshot.keybind_query {
            ui.set_keybind_query(SharedString::from(snapshot.keybind_query.clone()));
        }
        ui.set_keybind_filter_summary(SharedString::from(snapshot.keybind_filter_summary));
        ui.set_keybind_detail_open(snapshot.keybind_detail_open);
        ui.set_keybind_breadcrumb(SharedString::from(snapshot.keybind_breadcrumb));
        ui.set_keybind_no_matches(snapshot.keybind_no_matches);
        ui.set_keybind_detail_chord(SharedString::from(snapshot.keybind_detail_chord));
        ui.set_keybind_detail_action(SharedString::from(snapshot.keybind_detail_action));
        ui.set_keybind_detail_source(SharedString::from(snapshot.keybind_detail_source));
        ui.set_keybind_detail_submap(SharedString::from(snapshot.keybind_detail_submap));
        ui.set_keybind_detail_hint(SharedString::from(snapshot.keybind_detail_hint));
        ui.set_keybind_conflict_count(snapshot.keybind_conflict_count);
        ui.set_keybind_conflict_detail(SharedString::from(snapshot.keybind_conflict_detail));
        ui.set_keybind_editor_open(snapshot.keybind_editor_open);
        ui.set_keybind_editor_is_new(snapshot.keybind_editor_is_new);
        ui.set_keybind_editor_is_rename(snapshot.keybind_editor_is_rename);
        ui.set_keybind_chord_warning(SharedString::from(snapshot.keybind_chord_warning));
        ui.set_keybind_chord_blocked(snapshot.keybind_chord_blocked);
        ui.set_keybind_editor_title(SharedString::from(snapshot.keybind_editor_title));
        ui.set_keybind_editor_hint(SharedString::from(snapshot.keybind_editor_hint));
        ui.set_keybind_editor_ready(snapshot.keybind_editor_ready);
        ui.set_keybind_rename_ready(snapshot.keybind_rename_ready);
        ui.set_keybind_can_change_action(snapshot.keybind_can_change_action);
        ui.set_keybind_can_change_chord(snapshot.keybind_can_change_chord);
        ui.set_keybind_catalog_hint(SharedString::from(snapshot.keybind_catalog_hint));
        ui.set_actions(ModelRc::new(VecModel::from(snapshot.actions)));
        sync_action_args_model(&self.action_args_model, snapshot.action_args);
        ui.set_action_composer_open(snapshot.action_composer_open);
        ui.set_action_composer_name(SharedString::from(snapshot.action_composer_name));
        ui.set_action_composer_usage(SharedString::from(snapshot.action_composer_usage));
        ui.set_action_composer_hint(SharedString::from(snapshot.action_composer_hint));
        ui.set_action_composer_ready(snapshot.action_composer_ready);
        ui.set_action_composer_apply_label(SharedString::from(
            snapshot.action_composer_apply_label,
        ));
        ui.set_raw_files(ModelRc::new(VecModel::from(snapshot.raw_files)));
        ui.set_routes(ModelRc::new(VecModel::from(snapshot.routes)));
        ui.set_route_dirty(snapshot.route_dirty);
        ui.set_route_picker_busy(snapshot.route_picker_busy);
        ui.set_routing_error(SharedString::from(snapshot.routing_error));
        ui.set_discovered_rules(ModelRc::new(VecModel::from(snapshot.discovered_rules)));
        ui.set_config_files(ModelRc::new(VecModel::from(snapshot.config_files)));
        ui.set_discovery_open(snapshot.discovery_open);
        ui.set_discovery_ignored(snapshot.discovery_ignored);
        ui.set_discovery_error(SharedString::from(snapshot.discovery_error));
        if ui.get_raw_content().as_str() != snapshot.raw_content {
            ui.set_raw_content(SharedString::from(snapshot.raw_content.clone()));
        }
        ui.set_raw_path_label(SharedString::from(snapshot.raw_path_label));
        ui.set_raw_dirty(snapshot.raw_dirty);
        ui.set_raw_editable(snapshot.raw_editable);
        ui.set_raw_status(SharedString::from(snapshot.raw_status));
        ui.set_raw_jump_offset(snapshot.raw_jump_offset);
        apply_raw_content(ui, &snapshot.raw_content, &self.raw_highlight);
        ui.set_raw_jump_line(snapshot.raw_jump_line);
    }

    fn snapshot(&self, ui: &AppWindow) -> Snapshot {
        let state = self.inner.borrow();
        let searching = !state.query.trim().is_empty();
        let page_kind = if searching {
            "settings"
        } else {
            match state.current_section.as_str() {
                "dashboard" => "overview",
                "diagnostics" => "diagnostics",
                "raw" => "raw",
                "routing" => "routing",
                "about" => "about",
                "default_apps" => "default_apps",
                _ => "settings",
            }
        };

        let page_icon = if searching {
            "search".to_string()
        } else {
            if state.current_section == "routing" {
                "include".to_string()
            } else if state.current_section == "about" {
                "about".to_string()
            } else {
                state.current_section.clone()
            }
        };
        let default_app_items = if page_kind == "default_apps" {
            build_default_app_items(&state.default_apps)
        } else {
            Vec::new()
        };
        let default_apps_ready = state.default_apps.ready;
        let default_apps_undo_enabled = state.default_apps.undo.is_some();
        let error_message = if page_kind == "default_apps" && !state.default_apps.error.is_empty() {
            state.default_apps.error.clone()
        } else {
            state.error_message.clone()
        };

        let rules_visible = !searching && config::is_rule_kind(&state.current_section);
        let keybinds_visible = !searching && state.current_section == "keybinds";
        let rules = if rules_visible {
            build_rule_items(&state)
        } else {
            Vec::new()
        };
        let keybind_rows = if keybinds_visible {
            build_keybind_rows(&state)
        } else {
            Vec::new()
        };
        let keybind_total = keybind_rows.len();
        let keybinds = filter_keybind_rows(&keybind_rows, state.keybind_query.as_str());
        let keybind_filter_summary =
            keybind_filter_summary(state.keybind_query.as_str(), keybinds.len(), keybind_total);
        let keybind_no_matches =
            keybind_no_matches(state.keybind_query.as_str(), keybinds.len(), keybind_total);
        let keybind_detail =
            keybind_detail_summary(&keybind_rows, state.selected_keybind.as_deref());
        let keybind_detail_open = keybind_detail_visible(&state);
        let keybind_conflict = if keybind_detail_open {
            keybind_conflict_details(&keybind_rows, &keybind_detail, &state.config.mod_key())
        } else {
            KeybindConflictDetail::default()
        };
        let keybind_breadcrumb = keybind_breadcrumb(&state);
        let keybind_query = state.keybind_query.clone();
        let actions = if keybinds_visible {
            build_action_items(&state)
        } else {
            Vec::new()
        };
        let action_args = state
            .action_composer
            .as_ref()
            .map(action_arg_items)
            .unwrap_or_default();
        let action_composer_open = state.action_composer.is_some();
        let action_composer_ready = state.action_composer.as_ref().is_some_and(|composer| {
            !umbriel::has_missing_required(&composer.args, &composer.values)
        });
        let action_composer_name = state
            .action_composer
            .as_ref()
            .map(|composer| composer.name.clone())
            .unwrap_or_default();
        let action_composer_usage = state
            .action_composer
            .as_ref()
            .map(|composer| composer.usage.clone())
            .unwrap_or_default();
        let action_composer_hint = state
            .action_composer
            .as_ref()
            .map(composer_hint)
            .unwrap_or_default();
        let action_composer_apply_label = if state
            .keybind_editor
            .as_ref()
            .is_some_and(|editor| !editor.is_new())
        {
            "Update binding"
        } else {
            "Use action"
        }
        .to_string();
        let keybind_editor_open = state.keybind_editor.is_some();
        let keybind_editor_is_new = state
            .keybind_editor
            .as_ref()
            .is_some_and(KeybindEditor::is_new);
        let keybind_editor_is_rename = state
            .keybind_editor
            .as_ref()
            .is_some_and(KeybindEditor::is_rename);
        let keybind_editor_title = match state.keybind_editor.as_ref() {
            Some(KeybindEditor::New { .. }) => "New keybind".to_string(),
            Some(KeybindEditor::Existing { chord, .. }) => format!("Change action for {chord}"),
            Some(KeybindEditor::Rename { chord, .. }) => format!("Change chord for {chord}"),
            None => String::new(),
        };
        let keybind_editor_hint = match state.keybind_editor.as_ref() {
            Some(KeybindEditor::New { .. }) => {
                "Choose an action from the catalog, record a chord, then add the keybind. Existing bindings stay unchanged.".to_string()
            }
            Some(KeybindEditor::Existing { chord, .. }) => format!(
                "Choosing an action replaces the current action for {chord}. Use Cancel to keep it."
            ),
            Some(KeybindEditor::Rename { chord, .. }) => format!(
                "Enter a new chord or use Record. The action for {chord} stays unchanged."
            ),
            None => String::new(),
        };
        let keybind_editor_from = state
            .keybind_editor
            .as_ref()
            .and_then(KeybindEditor::chord)
            .map(str::to_string);
        let (keybind_chord_warning, keybind_chord_blocked) = if keybind_editor_is_new {
            keybind_chord_conflict(&state, ui.get_new_keybind_chord().as_str(), None)
        } else if keybind_editor_is_rename {
            keybind_chord_conflict(
                &state,
                ui.get_new_keybind_chord().as_str(),
                keybind_editor_from.as_deref(),
            )
        } else {
            (String::new(), false)
        };
        let keybind_editor_ready = keybind_editor_ready(
            keybind_editor_is_new,
            action_composer_open,
            &ui.get_new_keybind_chord(),
            &ui.get_new_keybind_action(),
            keybind_chord_blocked,
        );
        let keybind_rename_ready = keybind_editor_is_rename
            && keybind_rename_ready(
                keybind_editor_from.as_deref(),
                &ui.get_new_keybind_chord(),
                keybind_chord_blocked,
            );
        let keybind_can_change_action = !keybind_editor_open
            && keybinds_visible
            && keybind_detail_open
            && state.editing_enabled
            && state.selected_keybind.as_deref().is_some_and(|chord| {
                keybind_rows
                    .iter()
                    .any(|row| row.item.chord.as_str() == chord)
            });
        let keybind_can_change_chord = keybind_can_change_action;
        let keybind_catalog_hint = match state.keybind_editor.as_ref() {
            Some(KeybindEditor::New { .. }) => {
                "Type to search the catalog. Pick an action first if it takes arguments; text \
                 not picked from the list is used as the action as typed."
                    .to_string()
            }
            Some(KeybindEditor::Existing { .. }) => {
                "Type to search the catalog. The binding keeps its current action until you pick \
                 a replacement; an action that takes arguments opens its argument editor."
                    .to_string()
            }
            Some(KeybindEditor::Rename { .. }) | None => String::new(),
        };
        let (groups, matched) = if page_kind != "settings" {
            (Vec::new(), 0)
        } else if rules_visible {
            build_rule_rows(&state)
        } else if keybinds_visible {
            if keybind_editor_open || !keybind_detail_open {
                (Vec::new(), 0)
            } else {
                (keybind_detail_groups(&state), 0)
            }
        } else {
            build_rows(&state)
        };
        let pending_adds = if rules_visible {
            pending_rule_adds(&state, &state.current_section)
        } else {
            0
        };
        let rule_summary = if pending_adds > 0 {
            format!(
                "{} rule{} · {} pending",
                rules.len(),
                if rules.len() == 1 { "" } else { "s" },
                pending_adds
            )
        } else {
            format!(
                "{} rule{}",
                rules.len(),
                if rules.len() == 1 { "" } else { "s" }
            )
        };
        let keybind_summary = format!(
            "{} binding{}",
            keybind_total,
            if keybind_total == 1 { "" } else { "s" }
        );
        let keybind_detail_hint = if keybinds_visible && !keybind_editor_open && keybind_detail_open
        {
            keybind_detail_hint(&state)
        } else {
            String::new()
        };
        let selected_rule = rules.iter().find(|rule| rule.active);
        let rule_selected_title = selected_rule
            .map(|rule| rule.title.to_string())
            .unwrap_or_else(|| "No rule selected".to_string());
        let rule_selected_detail = selected_rule
            .map(|rule| {
                if rule.match_text.is_empty() {
                    rule.subtitle.to_string()
                } else {
                    format!("{} · {}", rule.subtitle, rule.match_text)
                }
            })
            .unwrap_or_else(|| "Add a rule to start.".to_string());
        let picker_open = state.picker_open;
        let picker_autostart = state.picker_autostart;
        let picker_items = if picker_open {
            build_window_pick_items(&state)
        } else {
            Vec::new()
        };
        let picker_error = state.picker_error.clone();

        let dirty = state.edits.is_dirty();
        let pending_count = state.edits.len();
        let can_undo = state.edits.can_undo();
        let can_redo = state.edits.can_redo();
        let has_rule_edits = state
            .edits
            .pending()
            .keys()
            .any(|path| config::is_rule_path(path) || config::is_rule_structural_path(path));
        let has_keybind_edits = state
            .edits
            .pending()
            .keys()
            .any(|path| config::is_keybind_edit_path(path));
        let restart_needed = state
            .edits
            .pending()
            .keys()
            .any(|path| edit::restart_required(path));
        let pending_label = pending_edit_label(
            dirty,
            can_redo,
            pending_count,
            has_rule_edits || has_keybind_edits || restart_needed,
        );

        let title = if searching {
            "Search results".to_string()
        } else {
            match page_kind {
                "overview" => "Dashboard".to_string(),
                "diagnostics" => "Diagnostics".to_string(),
                "raw" => "Raw TOML".to_string(),
                "routing" => "File Routing".to_string(),
                "default_apps" => "Default Apps".to_string(),
                _ => metadata::section_label(&state.current_section),
            }
        };

        let subtitle = if searching {
            if matched == 0 {
                format!("No matches for \"{}\"", state.query.trim())
            } else {
                format!(
                    "{} match{} for \"{}\"",
                    matched,
                    if matched == 1 { "" } else { "es" },
                    state.query.trim()
                )
            }
        } else {
            match page_kind {
                "overview" => {
                    "Your compositor, schema, and merged configuration at a glance.".to_string()
                }
                "diagnostics" => {
                    "Configuration diagnostics from umbriel config validate --json.".to_string()
                }
                "raw" => format!(
                    "{} · {}",
                    shorten_path(state.raw_path.as_deref().unwrap_or(&state.config.root)),
                    if state.raw_dirty { "unsaved" } else { "saved" }
                ),
                "routing" => {
                    "Choose where new settings and rules go; existing entries stay in place."
                        .to_string()
                }
                "about" => "Version, license, and credits.".to_string(),
                "default_apps" => {
                    "Choose the application that opens each kind of file or link; changes save immediately."
                        .to_string()
                }
                _ if rules_visible => format!(
                    "{} rule{} · {} fields · save to write",
                    rules.len(),
                    if rules.len() == 1 { "" } else { "s" },
                    matched
                ),
                _ if keybinds_visible => format!(
                    "{} binding{} · save to write",
                    keybind_total,
                    if keybind_total == 1 { "" } else { "s" }
                ),
                _ => format!(
                    "{} options · {}",
                    matched,
                    if state.editing_enabled {
                        "preview live, then save"
                    } else {
                        "read-only schema browser"
                    }
                ),
            }
        };

        let sections = build_sections(&state, searching);
        // Sidebar auto-scroll needs the active row's position in the sidebar list's content
        // coordinates; the layout tokens come from the Slint Theme global.
        let theme = ui.global::<Theme>();
        let (active_section_offset, active_section_height) = active_section_metrics(
            &sections,
            theme.get_sidebar_item_height(),
            theme.get_group_header_height(),
            theme.get_gap_list(),
        );
        let leaf_count = state.schema.leaf_count();
        // Only `"warning"` is non-blocking for the write gate, so every other
        // severity counts as an error here.
        let is_warning = |severity: &str| severity == "warning";
        let blocking_count = state
            .diagnostics
            .iter()
            .filter(|item| !is_warning(item.severity.as_str()))
            .count();
        let warning_count = state
            .diagnostics
            .iter()
            .filter(|item| is_warning(item.severity.as_str()))
            .count();
        let version_line = state.version.clone();
        let app_version = env!("CARGO_PKG_VERSION").to_string();
        let app_license = env!("CARGO_PKG_LICENSE").to_string();
        let (schema_line, schema_detail) = if state.schema_error.is_none() {
            let revision = state
                .schema
                .revision
                .as_deref()
                .map(|revision| &revision[..revision.len().min(8)])
                .unwrap_or("unknown");
            (
                format!(
                    "{} entries · {} options",
                    state.schema.options.len(),
                    leaf_count
                ),
                format!("v{} · rev {}", state.schema.version, revision),
            )
        } else {
            ("schema unavailable".to_string(), String::new())
        };
        let config_line = shorten_path(&state.config.root);
        let config_source_label = config_source_label(state.config_source).to_string();
        let config_includes_line = includes_line(&state.config);
        let pending_line = pending_line(&state.edits);
        #[cfg(test)]
        let diagnostics_line = format!(
            "{} error{}, {} warning{}",
            blocking_count,
            if blocking_count == 1 { "" } else { "s" },
            warning_count,
            if warning_count == 1 { "" } else { "s" }
        );
        let live_line = live_line(&state);
        let umbriel_installed_line = installed_line(&state.schema);
        let metadata_line = pinned_metadata_line();
        let metadata_match = metadata_matches(&state.schema);
        let status_left = if !state.status_message.is_empty() {
            state.status_message.clone()
        } else if state.schema_error.is_some() {
            format!("{} · schema error", compact_version(&state.version))
        } else {
            String::new()
        };
        let raw_files = build_raw_files(&state);
        let routes = build_route_items(&state);
        let raw_path_label = state
            .raw_path
            .as_deref()
            .map(shorten_path)
            .unwrap_or_else(|| shorten_path(&state.config.root));
        let raw_editable = state.editing_enabled && !state.edits.is_dirty();
        let raw_jump_line = raw_line_info(&state.raw_content, state.raw_jump_offset).2;
        let (config_copy_offered, config_copy_source, config_copy_target, config_copy_notice) =
            state.config_copy.as_ref().map_or_else(
                || (false, String::new(), String::new(), String::new()),
                |offer| {
                    (
                        true,
                        shorten_path(&offer.source),
                        shorten_path(&offer.target),
                        offer.notice.clone(),
                    )
                },
            );

        Snapshot {
            sections,
            groups,
            diagnostics: state.diagnostics.clone(),
            page_kind,
            page_icon,
            title,
            subtitle,
            status_left,
            version_line,
            app_version,
            app_license,
            schema_line,
            schema_detail,
            config_line,
            config_source_label,
            config_includes_line,
            #[cfg(test)]
            diagnostics_line,
            blocking_count: blocking_count as i32,
            warning_count: warning_count as i32,
            diagnostics_badge: blocking_count as i32,
            live_line,
            umbriel_installed_line,
            metadata_line,
            metadata_match,
            query: state.query.clone(),
            advanced: state.show_advanced,
            diag_count: state.diagnostics.len() as i32,
            dirty,
            pending_label,
            pending_line,
            can_undo,
            can_redo,
            restart_needed,
            error_message,
            config_action_status: state.config_action_status.clone(),
            external_change_message: state.external_changes.first().map_or_else(
                String::new,
                |path| {
                    let extra = state.external_changes.len() - 1;
                    if extra == 0 {
                        format!("{} changed on disk.", shorten_path(path))
                    } else {
                        format!(
                            "{} and {extra} other file{} changed on disk.",
                            shorten_path(path),
                            if extra == 1 { "" } else { "s" }
                        )
                    }
                },
            ),
            editing_enabled: state.editing_enabled,
            config_missing: state.config_missing,
            config_missing_path: state.config_missing_path.clone(),
            config_copy_offered,
            config_copy_source,
            config_copy_target,
            config_copy_notice,
            creating_config: state.creating_config,
            copying_config: state.copying_config,
            rules,
            rules_visible,
            rule_summary,
            rule_selected_title,
            rule_selected_detail,
            picker_open,
            picker_autostart,
            picker_items,
            picker_error,
            keybinds,
            keybinds_visible,
            keybind_summary,
            keybind_query,
            keybind_filter_summary,
            keybind_detail_open,
            keybind_breadcrumb,
            keybind_no_matches,
            keybind_detail_chord: keybind_detail.chord,
            keybind_detail_action: keybind_detail.action,
            keybind_detail_source: keybind_detail.source,
            keybind_detail_submap: keybind_detail.layer,
            keybind_detail_hint,
            keybind_conflict_count: keybind_conflict.count,
            keybind_conflict_detail: keybind_conflict.detail,
            keybind_editor_open,
            keybind_editor_is_new,
            keybind_editor_is_rename,
            keybind_editor_title,
            keybind_editor_hint,
            keybind_editor_ready,
            keybind_rename_ready,
            keybind_can_change_action,
            keybind_can_change_chord,
            keybind_catalog_hint,
            keybind_chord_warning,
            keybind_chord_blocked,
            actions,
            action_args,
            action_composer_open,
            action_composer_name,
            action_composer_usage,
            action_composer_hint,
            action_composer_ready,
            action_composer_apply_label,
            raw_files,
            routes,
            route_dirty: !state.route_drafts.is_empty(),
            route_picker_busy: state.route_picker.is_some(),
            routing_error: state.routing_error.clone(),
            discovered_rules: state
                .discovered_rules
                .iter()
                .map(|file| DiscoveredRuleItem {
                    path: SharedString::from(file.relative.as_str()),
                    summary: SharedString::from(file.summary()),
                    loadable: file.problem.is_none(),
                })
                .collect(),
            config_files: state
                .config_files
                .iter()
                .map(|file| ConfigFileItem {
                    path: SharedString::from(file.relative.as_str()),
                    status: SharedString::from(file.status.as_str()),
                    summary: SharedString::from(file.summary.as_str()),
                    impact: SharedString::from(if file.loaded {
                        file_impact(&state.routing, file.relative.as_str())
                    } else {
                        String::new()
                    }),
                    loaded: file.loaded,
                    ignored: file.ignored,
                    loadable: file.loadable,
                })
                .collect(),
            discovery_open: state.discovery_open,
            discovery_ignored: state.discovery_ignored && !state.discovered_rules.is_empty(),
            discovery_error: state.discovery_error.clone(),
            raw_path_label,
            raw_content: state.raw_content.clone(),
            raw_dirty: state.raw_dirty,
            raw_editable,
            raw_status: state.raw_status.clone(),
            raw_jump_offset: state.raw_jump_offset.map_or(-1, |offset| offset as i32),
            raw_jump_line,
            active_section_offset,
            active_section_height,
            default_app_items,
            default_apps_ready,
            default_apps_undo_enabled,
        }
    }
}

fn default_app_category(key: &str) -> Option<&'static DefaultAppCategory> {
    DEFAULT_APP_CATEGORIES
        .iter()
        .find(|category| category.key == key)
}

/// Build the ten curated rows. Installed choices are deduplicated by desktop ID
/// and sorted by display name; the current default falls back to the raw first
/// stored token when its application is not installed.
fn build_default_app_items(state: &DefaultAppsState) -> Vec<DefaultAppItem> {
    let Some(file) = state.file.as_ref() else {
        return Vec::new();
    };
    let list = file.list();
    DEFAULT_APP_CATEGORIES
        .iter()
        .map(|category| {
            let mut choices: Vec<&DesktopApp> = if category.category == AppCategory::Terminal {
                desktop_entries::terminal_apps(&state.apps)
            } else {
                category
                    .category
                    .mime_types()
                    .iter()
                    .flat_map(|mime| desktop_entries::apps_for_mime(&state.apps, mime))
                    .collect()
            };
            let mut seen = HashSet::new();
            choices.retain(|app| seen.insert(app.desktop_id.as_str()));
            choices.sort_by(|left, right| {
                left.name
                    .to_lowercase()
                    .cmp(&right.name.to_lowercase())
                    .then_with(|| left.desktop_id.cmp(&right.desktop_id))
            });
            let (current, current_id) = if let Some(app) =
                desktop_entries::current_default(&state.apps, list, category.category)
            {
                (app.name.clone(), app.desktop_id.clone())
            } else if let Some(raw) = category
                .category
                .mime_types()
                .first()
                .and_then(|mime| list.default_for(mime))
            {
                (raw.to_string(), raw.to_string())
            } else {
                ("Not set".to_string(), String::new())
            };
            DefaultAppItem {
                category: SharedString::from(category.key),
                label: SharedString::from(category.label),
                current: SharedString::from(current),
                current_id: SharedString::from(current_id),
                empty: choices.is_empty(),
                choices: ModelRc::new(VecModel::from(
                    choices
                        .into_iter()
                        .map(|app| DefaultAppChoice {
                            id: SharedString::from(app.desktop_id.as_str()),
                            name: SharedString::from(app.name.as_str()),
                        })
                        .collect::<Vec<_>>(),
                )),
            }
        })
        .collect()
}

fn section_visible_count(state: &State, id: &str) -> usize {
    if id == "dashboard" || id == "diagnostics" {
        return 0;
    }
    if id == "keybinds" {
        return build_keybind_items(state).len();
    }
    if config::is_rule_kind(id) {
        return effective_rule_entries(state, id).len() + pending_rule_adds(state, id);
    }
    if id == "output" {
        let fields = state
            .schema
            .leaves()
            .filter(|option| option.section() == "output")
            .filter(|option| state.show_advanced || !metadata::is_advanced(&option.path))
            .count();
        return output_names(state).len() * fields;
    }
    let direct = state
        .schema
        .leaves()
        .filter(|option| option.section() == id)
        .filter(|option| !option.path.contains('<') && !option.path.contains('['))
        .filter(|option| state.show_advanced || !metadata::is_advanced(&option.path))
        .count();
    let named = build_named_groups(state, id)
        .iter()
        .map(|(_, rows)| rows.len())
        .sum::<usize>();
    direct + named
}

fn section_available(state: &State, id: &str) -> bool {
    state.schema.leaves().any(|option| option.section() == id)
}

fn section_is_visible(state: &State, id: &str) -> bool {
    match id {
        "dashboard" | "diagnostics" | "about" | "default_apps" => true,
        "raw" => state.show_advanced,
        "routing" => state.editing_enabled,
        "security_context_rule" if !state.show_advanced => false,
        _ => {
            section_available(state, id)
                && (id == "keybinds"
                    || config::is_rule_kind(id)
                    || section_visible_count(state, id) > 0)
        }
    }
}

fn route_notice(state: &State, section: &str, destination: &str) -> String {
    if destination.is_empty()
        || !config::is_rule_kind(section)
        || state.config.root.file_name().and_then(|name| name.to_str()) == Some(destination)
    {
        return String::new();
    }
    let base = state
        .config
        .root
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let target = base.join(destination);
    let target = fs::canonicalize(&target).unwrap_or(target);
    let Some(later) = edit::later_rule_file(&state.config, section, &target) else {
        return String::new();
    };
    format!(
        "New {} rules routed to {destination} will be ordered before {}; later rules there win for the same keys.",
        metadata::section_label(section),
        shorten_path(&later)
    )
}

fn is_main_route(state: &State, section: &str) -> bool {
    state.config.root.file_name().and_then(|name| name.to_str()) == state.routing.get(section)
}

fn build_route_items(state: &State) -> Vec<RouteItem> {
    let available: HashSet<&str> = state
        .schema
        .leaves()
        .map(|option| option.section())
        .filter(|section| !matches!(*section, "include" | "drm"))
        .collect();
    let mut ordered: Vec<&str> = metadata::section_order()
        .iter()
        .copied()
        .filter(|section| available.contains(section))
        .collect();
    let mut other: Vec<&str> = available
        .into_iter()
        .filter(|section| !ordered.contains(section))
        .collect();
    other.sort_unstable();
    ordered.extend(other);
    ordered
        .into_iter()
        .map(|section| {
            let destination = state
                .route_drafts
                .get(section)
                .map(String::as_str)
                .unwrap_or_else(|| state.routing.get(section).unwrap_or(""));
            RouteItem {
                section: SharedString::from(section),
                label: SharedString::from(metadata::section_label(section)),
                destination: SharedString::from(destination),
                notice: SharedString::from(route_notice(state, section, destination)),
                is_main: is_main_route(state, section),
            }
        })
        .collect()
}

fn build_sections(state: &State, searching: bool) -> Vec<SectionItem> {
    let available: HashSet<&str> = state
        .schema
        .leaves()
        .map(|option| option.section())
        .collect();
    let mut sections = Vec::new();
    let mut current_group: Option<&'static str> = None;
    let mut ordered = HashSet::new();

    let mut push = |id: &str, label: String, count: i32| {
        let group = metadata::section_group(id);
        if current_group != Some(group) {
            sections.push(SectionItem {
                id: SharedString::default(),
                label: SharedString::from(group),
                count: 0,
                active: false,
                show_header: true,
            });
            current_group = Some(group);
        }
        sections.push(SectionItem {
            id: SharedString::from(id),
            label: SharedString::from(label),
            count,
            active: !searching && state.current_section == id,
            show_header: false,
        });
    };

    push("dashboard", metadata::section_label("dashboard"), 0);

    for id in metadata::section_order() {
        ordered.insert(*id);
        if *id == "dashboard" || *id == "diagnostics" || *id == "about" {
            continue;
        }
        if !section_is_visible(state, id) {
            continue;
        }
        push(
            id,
            metadata::section_label(id),
            section_visible_count(state, id) as i32,
        );
    }

    push("default_apps", metadata::section_label("default_apps"), 0);

    push(
        "diagnostics",
        metadata::section_label("diagnostics"),
        state.diagnostics.len() as i32,
    );

    push("about", metadata::section_label("about"), 0);

    let mut extra: Vec<&str> = available
        .iter()
        .copied()
        .filter(|id| !ordered.contains(*id))
        .collect();
    extra.sort_unstable();
    for id in extra {
        if section_is_visible(state, id) {
            push(
                id,
                metadata::section_label(id),
                section_visible_count(state, id) as i32,
            );
        }
    }

    if state.show_advanced {
        push("raw", "Raw TOML".to_string(), 0);
    }

    sections
}

// Sidebar auto-scroll geometry. Heights come from Theme.sidebar-item-height and
// Theme.group-header-height, spacing from Theme.gap-list, and the sidebar content has no
// padding; keep these in step with the sidebar VerticalLayout in ui/app.slint.
fn active_section_metrics(
    sections: &[SectionItem],
    item_height: f32,
    header_height: f32,
    gap: f32,
) -> (f32, f32) {
    let mut y = 0.0;
    for section in sections {
        let height = if section.show_header {
            header_height
        } else {
            item_height
        };
        if section.active && !section.show_header {
            return (y, height);
        }
        y += height + gap;
    }
    (-1.0, 0.0)
}

fn is_enable_gate(row: &RowItem) -> bool {
    row.key.as_str().ends_with(".enabled") || row.label.as_str().eq_ignore_ascii_case("enabled")
}

// Update in place so Slint keeps the group elements alive and can animate their height.
fn sync_groups_model(model: &VecModel<SettingGroup>, groups: Vec<SettingGroup>) {
    if model.row_count() == groups.len() {
        for (index, group) in groups.into_iter().enumerate() {
            model.set_row_data(index, group);
        }
    } else {
        model.set_vec(groups);
    }
}

// Keep text inputs alive while the row count is stable so focus survives edits.
fn sync_action_args_model(model: &VecModel<ActionArgItem>, args: Vec<ActionArgItem>) {
    if model.row_count() == args.len() {
        for (index, arg) in args.into_iter().enumerate() {
            model.set_row_data(index, arg);
        }
    } else {
        model.set_vec(args);
    }
}

fn default_action_arg_values(args: &[umbriel::ActionArg]) -> Vec<String> {
    args.iter()
        .map(|arg| {
            if arg.required {
                arg.choices.first().cloned().unwrap_or_default()
            } else {
                String::new()
            }
        })
        .collect()
}

fn prefill_action_values(
    args: &[umbriel::ActionArg],
    presets: &[Vec<String>],
    action: Option<&str>,
    name: &str,
) -> (Vec<String>, Vec<bool>, Vec<bool>) {
    let mut values = default_action_arg_values(args);
    let mut custom = vec![false; args.len()];
    let mut name_mode = vec![false; args.len()];
    let Some(action) = action else {
        return (values, custom, name_mode);
    };
    let Some(parsed) = umbriel::parse_action_values(action, name, args) else {
        return (values, custom, name_mode);
    };
    for (index, arg) in args.iter().enumerate() {
        let parsed_value = parsed.values.get(index).map(String::as_str).unwrap_or("");
        if arg.raw {
            if !parsed_value.trim().is_empty() {
                values[index] = parsed_value.to_string();
                let in_presets = presets.get(index).is_some_and(|options| {
                    options
                        .iter()
                        .any(|option| option != umbriel::CUSTOM_ARG_VALUE && option == parsed_value)
                });
                custom[index] = !in_presets;
            }
        } else if !arg.choices.is_empty() {
            if arg.choices.iter().any(|choice| choice == parsed_value) {
                values[index] = parsed_value.to_string();
            }
        } else {
            values[index] = parsed_value.to_string();
            let in_presets = presets.get(index).is_some_and(|options| {
                options
                    .iter()
                    .any(|option| option != umbriel::CUSTOM_ARG_VALUE && option == parsed_value)
            });
            custom[index] = !parsed_value.trim().is_empty() && !in_presets;
        }
    }
    for (index, named) in parsed.name_modes.iter().enumerate() {
        if let Some(mode) = name_mode.get_mut(index) {
            *mode = *named;
        }
    }
    (values, custom, name_mode)
}

fn action_arg_name_mode(
    arg: &umbriel::ActionArg,
    value: &str,
    workspaces: &[umbriel::WorkspaceInfo],
) -> bool {
    arg.name == "workspace"
        && !value.is_empty()
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && workspaces
            .iter()
            .any(|workspace| workspace.named && workspace.name == value)
}

fn toggle_name_mode(name_modes: &mut [bool], slot: usize) {
    if let Some(mode) = name_modes.get_mut(slot) {
        *mode = !*mode;
    }
}

fn action_arg_placeholder(arg: &umbriel::ActionArg) -> String {
    if let Some(flag) = arg.flag.as_deref() {
        if arg.variadic {
            format!("{flag} <{}...>", arg.name)
        } else {
            format!("{flag} <{}>", arg.name)
        }
    } else if arg.variadic {
        format!("<{}...>", arg.name)
    } else if arg.required {
        format!("<{}>", arg.name)
    } else {
        "optional".to_string()
    }
}

fn custom_arg_placeholder(arg: &umbriel::ActionArg) -> String {
    match arg.name.as_str() {
        "delta" => "-0.9 to 0.9, non-zero".to_string(),
        "fraction" => "0.1 to 4.0".to_string(),
        "index" => "1-based, or negative from the last".to_string(),
        "nits" => "80 to 1000".to_string(),
        "delta-x" | "delta-y" => "logical pixels".to_string(),
        _ => action_arg_placeholder(arg),
    }
}

fn action_arg_items(composer: &ActionComposer) -> Vec<ActionArgItem> {
    composer
        .args
        .iter()
        .enumerate()
        .map(|(index, arg)| {
            let custom = composer.custom.get(index).copied().unwrap_or(false);
            let options = if custom {
                Vec::new()
            } else {
                composer
                    .presets
                    .get(index)
                    .map(|presets| {
                        presets
                            .iter()
                            .map(|preset| SharedString::from(preset.as_str()))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            };
            ActionArgItem {
                name: SharedString::from(arg.name.as_str()),
                label: SharedString::from(umbriel::humanize_action_arg(&arg.name)),
                value: SharedString::from(
                    composer.values.get(index).map(String::as_str).unwrap_or(""),
                ),
                placeholder: SharedString::from(if custom {
                    custom_arg_placeholder(arg)
                } else {
                    action_arg_placeholder(arg)
                }),
                required: arg.required,
                options: ModelRc::new(VecModel::from(options)),
                name_mode: composer.name_mode.get(index).copied().unwrap_or(false),
            }
        })
        .collect()
}

fn composer_submission(composer: &ActionComposer) -> (String, bool) {
    (
        umbriel::action_line(
            &composer.name,
            &composer.args,
            &composer.values,
            &composer.name_mode,
        ),
        umbriel::has_missing_required(&composer.args, &composer.values),
    )
}

fn composer_hint(composer: &ActionComposer) -> String {
    let (line, missing) = composer_submission(composer);
    if missing {
        "Fill the required arguments marked * before applying.".to_string()
    } else {
        format!("Will use: {line}")
    }
}

fn into_groups(
    grouped: Vec<(String, Vec<RowItem>)>,
    expanded_group: Option<&str>,
    group_selection_touched: bool,
    searching: bool,
) -> Vec<SettingGroup> {
    let mut order: Vec<String> = Vec::new();
    let mut by_title: HashMap<String, Vec<RowItem>> = HashMap::new();

    for (title, rows) in grouped {
        if !by_title.contains_key(&title) {
            order.push(title.clone());
        }
        by_title.entry(title).or_default().extend(rows);
    }

    let default_group = order.first().cloned();
    order
        .into_iter()
        .map(|title| {
            let mut rows = by_title.remove(&title).unwrap_or_default();
            rows.sort_by_key(|row| !is_enable_gate(row));
            let collapsed = if searching {
                false
            } else if group_selection_touched {
                expanded_group != Some(title.as_str())
            } else {
                default_group.as_deref() != Some(title.as_str())
            };
            SettingGroup {
                title: SharedString::from(title),
                rows: ModelRc::new(VecModel::from(rows)),
                collapsed,
            }
        })
        .collect()
}

fn output_names(state: &State) -> Vec<String> {
    let mut names: Vec<String> = state
        .live_outputs
        .iter()
        .map(|output| output.name.clone())
        .filter(|name| !name.is_empty())
        .collect();
    if let Some(table) = state.config.values.get("output").and_then(Value::as_table) {
        for name in table.keys() {
            if !names.iter().any(|existing| existing == name) {
                names.push(name.clone());
            }
        }
    }
    names
}

fn build_output_rows(state: &State) -> (Vec<SettingGroup>, usize) {
    let names = output_names(state);
    let mut grouped: Vec<(String, Vec<RowItem>)> = Vec::new();
    let mut matched = 0;

    for name in names {
        // Modes the live output advertises, if any; only then does `mode` become
        // a dropdown of the accepted strings instead of a free-text field.
        let live_modes = state
            .live_outputs
            .iter()
            .find(|output| output.name == name)
            .map(|output| output.modes.as_slice())
            .filter(|modes| !modes.is_empty());
        for option in state.schema.leaves() {
            if option.section() != "output" {
                continue;
            }
            if !state.show_advanced && metadata::is_advanced(&option.path) {
                continue;
            }
            let Some(suffix) = option.path.strip_prefix("output.<name>.") else {
                continue;
            };
            let key = format!("output.{}.{suffix}", config::quote_path_key(&name));
            if grouped.last().map(|(title, _)| title.as_str()) != Some(name.as_str()) {
                grouped.push((name.clone(), Vec::new()));
            }
            if let Some((_, rows)) = grouped.last_mut()
                && let Some(mut row) = gated_row_for_key(state, option, &key, &name)
            {
                if option.format.as_deref() == Some("output_mode")
                    && let Some(modes) = live_modes
                {
                    let choices: Vec<SharedString> = umbriel::output_mode_choices(modes)
                        .into_iter()
                        .map(SharedString::from)
                        .collect();
                    row.kind = SharedString::from("enum");
                    row.enum_count = choices.len() as i32;
                    row.enum_values = ModelRc::new(VecModel::from(choices));
                }
                rows.push(row);
                matched += 1;
            }
        }
    }

    grouped.retain(|(_, rows)| !rows.is_empty());
    (
        into_groups(
            grouped,
            state.expanded_group.as_deref(),
            state.group_selection_touched,
            false,
        ),
        matched,
    )
}

fn addressable_key(key: &str) -> bool {
    !key.is_empty()
}

fn config_table<'a>(state: &'a State, path: &str) -> Option<&'a toml::Table> {
    state.config.value_at(path)?.as_table()
}

fn keybind_chord_exists(state: &State, chord: &str) -> bool {
    build_keybind_items(state)
        .iter()
        .any(|item| item.chord.as_str() == chord)
}

fn keybind_chord_conflict(state: &State, chord: &str, ignore: Option<&str>) -> (String, bool) {
    let chord = chord.trim();
    if chord.is_empty() {
        return (String::new(), false);
    }
    let items = build_keybind_items(state);
    if let Some(item) = items
        .iter()
        .find(|item| item.chord.as_str() == chord && ignore != Some(item.chord.as_str()))
    {
        let source = if item.source.as_str() == "pending" {
            "this unsaved change".to_string()
        } else {
            item.source.to_string()
        };
        let location = if item.submap.is_empty() {
            source
        } else {
            format!("{source} (submap “{}”)", item.submap)
        };
        let message = if ignore.is_some() {
            format!(
                "{chord} is already bound to “{}” in {location}. Choose a different chord.",
                item.action
            )
        } else {
            format!(
                "{chord} is already bound to “{}” in {location}. Select it in the list and use Change action.",
                item.action
            )
        };
        return (message, true);
    }
    let mod_key = state.config.mod_key();
    let layer = config::keybind_layer(chord);
    let normalized = normalize_chord(chord, &mod_key);
    if let Some(item) = items.iter().find(|item| {
        ignore != Some(item.chord.as_str())
            && config::keybind_layer(&item.chord) == layer
            && normalized.is_some()
            && normalize_chord(&item.chord, &mod_key).as_ref() == normalized.as_ref()
    }) {
        let verb = if ignore.is_some() {
            "Renaming to it"
        } else {
            "Adding it"
        };
        return (
            format!(
                "{chord} conflicts with {}. {verb} will create a duplicate shortcut.",
                item.chord
            ),
            false,
        );
    }
    (String::new(), false)
}

fn keybind_rename_ready(from: Option<&str>, chord: &str, blocked: bool) -> bool {
    let chord = chord.trim();
    !blocked && !chord.is_empty() && from != Some(chord)
}

fn keybind_editor_ready(
    is_new: bool,
    composer_open: bool,
    chord: &str,
    action: &str,
    blocked: bool,
) -> bool {
    is_new && !blocked && !composer_open && !chord.trim().is_empty() && !action.trim().is_empty()
}

/// A pending rename whose new chord is `chord`, as
/// `(path, old chord, effective value)`.
fn pending_keybind_rename(state: &State, chord: &str) -> Option<(String, String, Option<Value>)> {
    state.edits.pending().iter().find_map(|(path, value)| {
        let (from, to) = config::parse_keybind_rename(path)?;
        (to == chord).then(|| (path.clone(), from, value.clone()))
    })
}

fn pending_keybind_value(state: &State, chord: &str) -> Option<Value> {
    if let Some((_, _, value)) = pending_keybind_rename(state, chord) {
        return value;
    }
    for prefix in [config::KEYBIND_SET_PREFIX, config::KEYBIND_TABLE_PREFIX] {
        if let Some(value) = state.edits.value_for(&format!("{prefix}{chord}")) {
            return value.clone();
        }
    }
    None
}

/// The chord a pending rename moved onto `chord`.
fn keybind_rename_source(state: &State, chord: &str) -> Option<String> {
    pending_keybind_rename(state, chord).map(|(_, source, _)| source)
}

/// Move the pending edits for `from` onto `to`, keeping a rename of a rename
/// anchored to its original saved chord. A pending delete of `to` stays
/// pending; saves apply keybind deletes before renames. Returns false when
/// `from` has no binding or pending add to rename.
fn apply_keybind_rename(state: &mut State, from: &str, to: &str) -> bool {
    let set_path = format!("{}{}", config::KEYBIND_SET_PREFIX, from);
    let table_path = format!("{}{}", config::KEYBIND_TABLE_PREFIX, from);
    if let Some((path, source, value)) = pending_keybind_rename(state, from) {
        state.edits.remove(&path);
        if to == source {
            if let Some(Value::Table(table)) = value {
                let edited = Value::Table(table);
                if App::keybind_original_table(state, &source).as_ref() != Some(&edited) {
                    state.edits.set(
                        format!("{}{}", config::KEYBIND_TABLE_PREFIX, source),
                        Some(edited),
                    );
                }
            }
        } else {
            state
                .edits
                .set(config::keybind_rename_path(&source, to), value);
        }
        true
    } else if state.config.keybind_source(from).is_some() {
        let value = pending_keybind_value(state, from);
        state.edits.remove(&set_path);
        state.edits.remove(&table_path);
        state
            .edits
            .remove(&format!("{}{}", config::KEYBIND_DELETE_PREFIX, from));
        state
            .edits
            .set(config::keybind_rename_path(from, to), value);
        true
    } else if let Some(value) = state.edits.value_for(&set_path).cloned() {
        state.edits.remove(&set_path);
        state
            .edits
            .set(format!("{}{}", config::KEYBIND_SET_PREFIX, to), value);
        true
    } else if let Some(value) = state.edits.value_for(&table_path).cloned() {
        state.edits.remove(&table_path);
        state
            .edits
            .set(format!("{}{}", config::KEYBIND_TABLE_PREFIX, to), value);
        true
    } else {
        false
    }
}

/// The value a keybind currently represents, including a pending rename that
/// targets it and any pending action or table edits.
fn effective_keybind_value(state: &State, chord: &str) -> Option<Value> {
    if let Some((_, source, value)) = pending_keybind_rename(state, chord) {
        return value.or_else(|| config_keybind_value(state, &source));
    }
    if let Some(value) = pending_keybind_value(state, chord) {
        return Some(value);
    }
    config_keybind_value(state, chord)
}

fn config_keybind_value(state: &State, chord: &str) -> Option<Value> {
    config_table(state, "keybinds")
        .and_then(|table| table.get(chord))
        .cloned()
}

/// Set one table field on a binding, keeping a pending rename's edits on the
/// rename entry so the saved source entry is untouched.
fn apply_keybind_field_edit(state: &mut State, chord: &str, suffix: &str, value: Option<Value>) {
    if let Some((rename_path, _, _)) = pending_keybind_rename(state, chord) {
        let table = match effective_keybind_value(state, chord) {
            Some(Value::Table(table)) => table,
            Some(Value::String(action)) => {
                let mut table = toml::Table::new();
                table.insert("action".to_string(), Value::String(action));
                table
            }
            _ => toml::Table::new(),
        };
        let mut effective = Value::Table(table);
        set_value_suffix(&mut effective, suffix, value);
        state.edits.set(rename_path, Some(effective));
    } else {
        let original = App::keybind_original_table(state, chord);
        let mut table = App::keybind_table_for_edit(state, chord);
        set_value_suffix(&mut table, suffix, value);
        let table_path = format!("{}{}", config::KEYBIND_TABLE_PREFIX, chord);
        if original.as_ref() == Some(&table) {
            state.edits.remove(&table_path);
        } else {
            state.edits.set(table_path, Some(table));
        }
        state
            .edits
            .remove(&format!("{}{}", config::KEYBIND_SET_PREFIX, chord));
    }
    state.edits.push_history();
    state.error_message.clear();
    state.selected_keybind = Some(chord.to_string());
}

/// Drop one pending field from a table-form binding and report whether there
/// was an edit to revert. A renamed binding restores the source's value and
/// keeps the rename.
fn revert_keybind_field(state: &mut State, chord: &str, suffix: &str) -> bool {
    if let Some((rename_path, source, Some(Value::Table(table)))) =
        pending_keybind_rename(state, chord)
    {
        let original = App::keybind_original_table(state, &source);
        let mut effective = Value::Table(table);
        let source_value = original
            .as_ref()
            .and_then(|value| config::value_at_suffix(value, suffix))
            .cloned();
        set_value_suffix(&mut effective, suffix, source_value);
        if original.as_ref() == Some(&effective) {
            state.edits.set(rename_path, None);
        } else {
            state.edits.set(rename_path, Some(effective));
        }
        state.edits.push_history();
        state.error_message.clear();
        return true;
    }
    let table_path = format!("{}{}", config::KEYBIND_TABLE_PREFIX, chord);
    let Some(Some(Value::Table(table))) = state.edits.value_for(&table_path).cloned() else {
        return false;
    };
    let mut value = Value::Table(table);
    set_value_suffix(&mut value, suffix, None);
    let original = App::keybind_original_table(state, chord);
    let empty = value.as_table().is_some_and(toml::Table::is_empty);
    if empty || original.as_ref() == Some(&value) {
        state.edits.remove(&table_path);
    } else {
        state.edits.set(table_path, Some(value));
    }
    state.edits.push_history();
    state.error_message.clear();
    true
}

fn keybind_value_action(value: &Value) -> Option<String> {
    match value {
        Value::String(action) => Some(action.clone()),
        Value::Table(table) => table
            .get("action")
            .and_then(Value::as_str)
            .map(str::to_string),
        _ => None,
    }
}

fn keybind_action(state: &State, chord: &str) -> Option<String> {
    effective_keybind_value(state, chord).and_then(|value| keybind_value_action(&value))
}

fn scratchpad_names(state: &State) -> Vec<String> {
    scratchpad_names_from(&state.config, &state.live_windows)
}

fn scratchpad_names_from(config: &ConfigModel, windows: &[umbriel::WindowInfo]) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(Value::Array(entries)) = config.value_at("scratchpad") {
        for entry in entries {
            if let Some(name) = entry
                .as_table()
                .and_then(|table| table.get("name"))
                .and_then(Value::as_str)
            {
                push_unique_name(&mut names, name);
            }
        }
    }
    for window in windows {
        push_unique_name(&mut names, &window.scratchpad);
    }
    names
}

fn push_unique_name(names: &mut Vec<String>, name: &str) {
    if name.is_empty() || names.iter().any(|existing| existing == name) {
        return;
    }
    names.push(name.to_string());
}

fn named_table_groups(
    state: &State,
    root: &str,
    group_prefix: &str,
) -> Vec<(String, Vec<RowItem>)> {
    let prefix = format!("{root}.<name>.");
    let leaves: Vec<&OptionDef> = state
        .schema
        .leaves()
        .filter(|option| option.path.starts_with(&prefix))
        .filter(|option| state.show_advanced || !metadata::is_advanced(&option.path))
        .collect();
    let Some(table) = config_table(state, root) else {
        return Vec::new();
    };

    let mut groups = Vec::new();
    for (name, value) in table {
        if !value.is_table() || !addressable_key(name) {
            continue;
        }
        let group = format!("{group_prefix} · {name}");
        let rows: Vec<RowItem> = leaves
            .iter()
            .filter_map(|option| {
                let suffix = option.path.strip_prefix(&prefix)?;
                let key = format!("{root}.{}.{suffix}", config::quote_path_key(name));
                gated_row_for_key(state, option, &key, &group)
            })
            .collect();
        if !rows.is_empty() {
            groups.push((group, rows));
        }
    }
    groups
}

fn named_scalar_groups(state: &State, root: &str) -> Vec<(String, Vec<RowItem>)> {
    let Some(option) = state.schema.get(&format!("{root}.<name>")) else {
        return Vec::new();
    };
    if !state.show_advanced && metadata::is_advanced(&option.path) {
        return Vec::new();
    }
    let Some(table) = config_table(state, root) else {
        return Vec::new();
    };
    let group = metadata::group(&option.path);
    let rows: Vec<RowItem> = table
        .iter()
        .filter(|(name, value)| addressable_key(name) && !value.is_table())
        .filter_map(|(name, _)| {
            let key = format!("{root}.{}", config::quote_path_key(name));
            gated_row_for_key_labeled(state, option, &key, &group, Some(name))
        })
        .collect();
    if rows.is_empty() {
        Vec::new()
    } else {
        vec![(group, rows)]
    }
}

fn table_array_groups(state: &State, kind: &str) -> Vec<(String, Vec<RowItem>)> {
    let prefix = format!("{kind}[].");
    let leaves: Vec<&OptionDef> = state
        .schema
        .leaves()
        .filter(|option| option.path.starts_with(&prefix))
        .filter(|option| state.show_advanced || !metadata::is_advanced(&option.path))
        .collect();
    if leaves.is_empty() {
        return Vec::new();
    }

    let mut groups = Vec::new();
    for (index, _entry) in state.config.rule_entries(kind).iter().enumerate() {
        let fallback = format!("Device {}", index + 1);
        let name = effective_value_owned(state, &format!("{kind}[{index}].name"))
            .and_then(|value| value.as_str().map(str::to_string))
            .filter(|name| !name.is_empty())
            .unwrap_or(fallback);
        let group = format!("Device · {name}");
        let rows: Vec<RowItem> = leaves
            .iter()
            .filter_map(|option| {
                let suffix = option.path.strip_prefix(&prefix)?;
                let key = format!("{kind}[{index}].{suffix}");
                gated_row_for_key(state, option, &key, &group)
            })
            .collect();
        if !rows.is_empty() {
            groups.push((group, rows));
        }
    }
    groups
}

fn global_shortcut_groups(state: &State) -> Vec<(String, Vec<RowItem>)> {
    let Some(option) = state.schema.get("global_shortcuts.<name>.<name>") else {
        return Vec::new();
    };
    if !state.show_advanced && metadata::is_advanced(&option.path) {
        return Vec::new();
    }
    let Some(table) = config_table(state, "global_shortcuts") else {
        return Vec::new();
    };

    let mut groups = Vec::new();
    for (app, value) in table {
        if !addressable_key(app) {
            continue;
        }
        let Some(shortcuts) = value.as_table() else {
            continue;
        };
        let rows: Vec<RowItem> = shortcuts
            .iter()
            .filter(|(chord, value)| addressable_key(chord) && value.is_str())
            .map(|(chord, _)| {
                let key = format!(
                    "global_shortcuts.{}.{}",
                    config::quote_path_key(app),
                    config::quote_path_key(chord)
                );
                row_for_key_labeled(state, option, &key, app, Some(chord))
            })
            .collect();
        if !rows.is_empty() {
            groups.push((app.clone(), rows));
        }
    }
    groups
}

fn build_named_groups(state: &State, section: &str) -> Vec<(String, Vec<RowItem>)> {
    match section {
        "animation" => {
            let mut groups = named_table_groups(state, "animation.springs", "Spring");
            groups.extend(named_scalar_groups(state, "animation.beziers"));
            groups
        }
        "effects" => {
            let mut groups = named_table_groups(state, "effects.preset", "Preset");
            groups.extend(named_table_groups(state, "effects.pool", "Pool"));
            groups
        }
        "environment" => named_scalar_groups(state, "environment"),
        "global_shortcuts" => global_shortcut_groups(state),
        "input" => table_array_groups(state, "input.device"),
        _ => Vec::new(),
    }
}

fn named_search_keys(state: &State, path: &str) -> Vec<String> {
    let segments: Vec<&str> = path.split('.').collect();
    let Some(root) = state.config.values.get(segments[0]) else {
        return Vec::new();
    };
    let mut keys = Vec::new();
    collect_named_search_keys(root, &segments[1..], segments[0].to_string(), &mut keys);
    keys
}

fn collect_named_search_keys(
    value: &Value,
    segments: &[&str],
    path: String,
    keys: &mut Vec<String>,
) {
    if segments.is_empty() {
        keys.push(path);
        return;
    }
    let segment = segments[0];
    if segment == "<name>" {
        let Some(table) = value.as_table() else {
            return;
        };
        for (name, child) in table {
            let path = format!("{path}.{}", config::quote_path_key(name));
            collect_named_search_keys(child, &segments[1..], path, keys);
        }
        return;
    }
    match value.as_table().and_then(|table| table.get(segment)) {
        Some(child) => {
            let path = format!("{path}.{segment}");
            collect_named_search_keys(child, &segments[1..], path, keys);
        }
        None if segments.len() == 1 => keys.push(format!("{path}.{segment}")),
        None => {}
    }
}

fn search_variants(state: &State, option: &OptionDef) -> Vec<(String, String, Option<String>)> {
    if let Some(suffix) = option.path.strip_prefix("output.<name>.") {
        return output_names(state)
            .into_iter()
            .map(|name| {
                let key = format!("output.{}.{suffix}", config::quote_path_key(&name));
                (key, name, None)
            })
            .collect();
    }

    if let Some((kind, suffix)) = option.path.split_once("[].") {
        if kind == "input.device" {
            return state
                .config
                .rule_entries(kind)
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    let name = effective_value_owned(state, &format!("{kind}[{index}].name"))
                        .and_then(|value| value.as_str().map(str::to_string))
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| format!("Device {}", index + 1));
                    (
                        format!("{kind}[{index}].{suffix}"),
                        format!("Device · {name}"),
                        None,
                    )
                })
                .collect();
        }
        if config::is_rule_kind(kind) {
            return effective_rule_entries(state, kind)
                .iter()
                .map(|(index, entry)| {
                    (
                        format!("{kind}[{index}].{suffix}"),
                        rule_title(kind, &entry.value),
                        None,
                    )
                })
                .collect();
        }
        return Vec::new();
    }

    if option.section() == "keybinds" {
        let Some(suffix) = option.path.strip_prefix("keybinds.<name>.") else {
            return Vec::new();
        };
        let Some(table) = config_table(state, "keybinds") else {
            return Vec::new();
        };
        return table
            .iter()
            .filter(|(_, value)| value.is_table())
            .map(|(chord, _)| {
                (
                    format!("keybinds.{}.{suffix}", config::quote_path_key(chord)),
                    format!("Advanced · {chord}"),
                    None,
                )
            })
            .collect();
    }

    if option.path.contains("<name>") {
        let group = metadata::group(&option.path);
        return named_search_keys(state, &option.path)
            .into_iter()
            .map(|key| {
                let label = if option.path.ends_with("<name>") {
                    config::split_path(&key).and_then(|segments| segments.last().cloned())
                } else {
                    None
                };
                (key, group.clone(), label)
            })
            .collect();
    }

    vec![(option.path.clone(), metadata::group(&option.path), None)]
}

struct RowCandidate<'a> {
    option: &'a OptionDef,
    key: String,
    group: String,
    label: Option<String>,
    score: i64,
}

fn build_rows(state: &State) -> (Vec<SettingGroup>, usize) {
    let searching = !state.query.trim().is_empty();
    if !searching && state.current_section == "output" {
        return build_output_rows(state);
    }
    let matcher = SkimMatcherV2::default();
    let mut candidates: Vec<RowCandidate> = Vec::new();

    if searching {
        for option in state.schema.leaves() {
            if !state.show_advanced && metadata::is_advanced(&option.path) {
                continue;
            }
            let label = metadata::label(&option.path);
            let section = metadata::section_label(option.section());
            let description = metadata::description(&option.path, option);
            for (key, group, label_override) in search_variants(state, option) {
                let haystack = format!(
                    "{label} {} {key} {description} {group} {section}",
                    label_override.as_deref().unwrap_or("")
                );
                if let Some(score) = matcher.fuzzy_match(&haystack, state.query.trim()) {
                    candidates.push(RowCandidate {
                        option,
                        key,
                        group: format!("{section} · {group}"),
                        label: label_override,
                        score,
                    });
                }
            }
        }
        candidates.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.key.cmp(&right.key))
        });
    } else {
        for option in state.schema.leaves() {
            if option.section() != state.current_section {
                continue;
            }
            if option.path.contains('<') || option.path.contains('[') {
                continue;
            }
            if !state.show_advanced && metadata::is_advanced(&option.path) {
                continue;
            }
            candidates.push(RowCandidate {
                option,
                key: option.path.clone(),
                group: metadata::group(&option.path),
                label: None,
                score: 0,
            });
        }
    }

    let mut matched = 0;
    let mut grouped: Vec<(String, Vec<RowItem>)> = Vec::new();

    for candidate in &candidates {
        if grouped.last().map(|(title, _)| title.as_str()) != Some(candidate.group.as_str()) {
            grouped.push((candidate.group.clone(), Vec::new()));
        }
        if let Some((_, rows)) = grouped.last_mut()
            && let Some(row) = gated_row_for_key_labeled(
                state,
                candidate.option,
                &candidate.key,
                &candidate.group,
                candidate.label.as_deref(),
            )
        {
            rows.push(row);
            matched += 1;
        }
    }

    if !searching {
        let named = build_named_groups(state, &state.current_section);
        matched += named.iter().map(|(_, rows)| rows.len()).sum::<usize>();
        grouped.extend(named);
    }

    grouped.retain(|(_, rows)| !rows.is_empty());
    (
        into_groups(
            grouped,
            state.expanded_group.as_deref(),
            state.group_selection_touched,
            searching,
        ),
        matched,
    )
}

fn rule_schema_path(path: &str) -> Option<String> {
    if let Some((kind, _, suffix)) = config::parse_rule_path(path) {
        return Some(format!("{kind}[].{suffix}"));
    }
    let (add_path, suffix) = config::parse_rule_draft(path)?;
    let kind = config::parse_rule_add(add_path)?;
    Some(format!("{kind}[].{suffix}"))
}

fn named_schema_path(state: &State, path: &str) -> Option<String> {
    let concrete = config::split_path(path)?;
    state.schema.leaves().find_map(|option| {
        if !option.path.contains("<name>") || option.path.contains("[]") {
            return None;
        }
        let schema: Vec<&str> = option.path.split('.').collect();
        (schema.len() == concrete.len()
            && schema
                .iter()
                .zip(&concrete)
                .all(|(schema, concrete)| *schema == "<name>" || *schema == concrete))
        .then(|| option.path.clone())
    })
}

fn rule_value_for_path(state: &State, path: &str) -> Option<Value> {
    if let Some(value) = state.edits.value_for(path) {
        return value.clone();
    }
    if let Some((kind, index, suffix)) = config::parse_rule_path(path) {
        return state.config.rule_value(kind, index, suffix);
    }
    if let Some((add_path, suffix)) = config::parse_rule_draft(path) {
        let rule = state
            .edits
            .value_for(add_path)
            .and_then(|value| value.clone())
            .unwrap_or_else(|| Value::Table(Default::default()));
        return config::value_at_suffix(&rule, suffix).cloned();
    }
    None
}

fn window_corner_radius(state: &State) -> f32 {
    let radius = match state.edits.value_for("appearance.corner_radius") {
        Some(value) => value.as_ref().and_then(Value::as_integer).unwrap_or(10),
        None => state
            .config
            .value_at("appearance.corner_radius")
            .and_then(Value::as_integer)
            .unwrap_or(10),
    };
    radius as f32
}

fn set_value_suffix(target: &mut Value, suffix: &str, value: Option<Value>) {
    let mut segments = suffix.split('.').peekable();
    let mut current = target;
    while let Some(segment) = segments.next() {
        if !current.is_table() {
            *current = Value::Table(Default::default());
        }
        if segments.peek().is_none() {
            let table = current
                .as_table_mut()
                .expect("rule draft root was normalized to a table");
            match value {
                Some(value) => {
                    table.insert(segment.to_string(), value);
                }
                None => {
                    table.remove(segment);
                }
            }
            return;
        }
        current = current
            .as_table_mut()
            .expect("rule draft root was normalized to a table")
            .entry(segment.to_string())
            .or_insert_with(|| Value::Table(Default::default()));
    }
}

fn effective_rule_entries(state: &State, kind: &str) -> Vec<(usize, crate::config::RuleEntry)> {
    let mut entries: Vec<(usize, crate::config::RuleEntry)> = state
        .config
        .rule_entries(kind)
        .into_iter()
        .enumerate()
        .filter(|(index, _)| {
            !state.edits.contains(&format!(
                "{}{}[{}]",
                config::RULE_DELETE_PREFIX,
                kind,
                index
            ))
        })
        .collect();
    if let Some(order) = state
        .edits
        .pending()
        .get(&format!("{}{}", config::RULE_ORDER_PREFIX, kind))
        .and_then(Option::as_ref)
        .and_then(Value::as_array)
    {
        let mut by_index: HashMap<usize, crate::config::RuleEntry> = entries.into_iter().collect();
        let mut ordered = Vec::new();
        for index in order
            .iter()
            .filter_map(Value::as_integer)
            .filter_map(|index| usize::try_from(index).ok())
        {
            if let Some(entry) = by_index.remove(&index) {
                ordered.push((index, entry));
            }
        }
        let mut rest: Vec<_> = by_index.into_iter().collect();
        rest.sort_by_key(|(index, _)| *index);
        ordered.extend(rest);
        entries = ordered;
    }
    entries
}

fn pending_rule_adds(state: &State, kind: &str) -> usize {
    state
        .edits
        .pending()
        .keys()
        .filter(|path| config::parse_rule_add(path) == Some(kind))
        .count()
}

/// A pending delete hides the binding only while nothing recreates it: a rename
/// (or a re-keyed pending add) targeting the chord runs after the delete on save.
fn keybind_pending_delete_is_final(state: &State, chord: &str) -> bool {
    if !state
        .edits
        .contains(&format!("{}{}", config::KEYBIND_DELETE_PREFIX, chord))
    {
        return false;
    }
    if pending_keybind_rename(state, chord).is_some() {
        return false;
    }
    ![config::KEYBIND_SET_PREFIX, config::KEYBIND_TABLE_PREFIX]
        .iter()
        .any(|prefix| state.edits.contains(&format!("{prefix}{chord}")))
}

fn keybind_detail_groups(state: &State) -> Vec<SettingGroup> {
    let Some(chord) = state.selected_keybind.as_deref() else {
        return Vec::new();
    };
    if keybind_pending_delete_is_final(state, chord) {
        return Vec::new();
    }
    let Some(keybind) = effective_keybind_value(state, chord) else {
        return Vec::new();
    };
    if !keybind.is_table() && !keybind.is_str() {
        return Vec::new();
    }

    let prefix = "keybinds.<name>.";
    let leaves: Vec<&OptionDef> = state
        .schema
        .leaves()
        .filter(|option| option.path.starts_with(prefix))
        .filter(|option| option.path.strip_prefix(prefix) != Some("action"))
        .collect();
    let group = format!("Advanced · {chord}");
    let rows: Vec<RowItem> = leaves
        .iter()
        .filter_map(|option| {
            let suffix = option.path.strip_prefix(prefix)?;
            let key = format!("keybinds.{}.{suffix}", config::quote_path_key(chord));
            Some(row_for_key(state, option, &key, &group))
        })
        .collect();
    if rows.is_empty() {
        return Vec::new();
    }
    into_groups(
        vec![(group, rows)],
        state.expanded_group.as_deref(),
        state.group_selection_touched,
        false,
    )
}

fn keybind_detail_hint(state: &State) -> String {
    let Some(chord) = state.selected_keybind.as_deref() else {
        return String::new();
    };
    if keybind_pending_delete_is_final(state, chord) {
        return String::new();
    }
    let Some(keybind) = effective_keybind_value(state, chord) else {
        return String::new();
    };
    let table_form = keybind.is_table()
        || state
            .edits
            .contains(&format!("{}{}", config::KEYBIND_TABLE_PREFIX, chord));
    let sentence = if table_form {
        format!("Table-form options for {chord}.")
    } else {
        format!(
            "All available fields for {chord}. Editing one converts this binding to table form."
        )
    };
    if config_keybind_value(state, chord).is_none() {
        format!("Pending binding for {chord}. Changes apply when you save. {sentence}")
    } else {
        sentence
    }
}

struct KeybindRow {
    item: KeybindItem,
    layer: String,
}

fn build_keybind_rows(state: &State) -> Vec<KeybindRow> {
    let mut entries: BTreeMap<String, (String, String, String)> = BTreeMap::new();
    for entry in state.config.keybind_entries() {
        entries.insert(
            entry.chord,
            (entry.action, shorten_path(&entry.source), entry.layer),
        );
    }
    for (path, value) in state.edits.pending() {
        if let Some(chord) = path.strip_prefix(config::KEYBIND_SET_PREFIX) {
            if let Some(action) = value.as_ref().and_then(Value::as_str) {
                entries.insert(
                    chord.to_string(),
                    (
                        action.to_string(),
                        "pending".to_string(),
                        config::keybind_layer(chord),
                    ),
                );
            }
        } else if let Some(chord) = path.strip_prefix(config::KEYBIND_DELETE_PREFIX) {
            entries.remove(chord);
        } else if let Some((from, to)) = config::parse_keybind_rename(path) {
            let Some((old_action, _, _)) = entries.remove(&from) else {
                continue;
            };
            let action = value
                .as_ref()
                .and_then(keybind_value_action)
                .unwrap_or(old_action);
            entries.insert(
                to.clone(),
                (action, "pending".to_string(), config::keybind_layer(&to)),
            );
        } else if let Some(chord) = path.strip_prefix(config::KEYBIND_TABLE_PREFIX)
            && let Some(Value::Table(table)) = value.as_ref()
            && let Some(action) = table.get("action").and_then(Value::as_str)
        {
            entries.insert(
                chord.to_string(),
                (
                    action.to_string(),
                    "pending".to_string(),
                    config::keybind_layer(chord),
                ),
            );
        }
    }

    let mod_key = state.config.mod_key();
    let mut conflicts: HashMap<(String, String), usize> = HashMap::new();
    for (chord, (_, _, layer)) in &entries {
        // An unparsable spaced chord is not a binding upstream, so it never
        // shares a normalized key with another row.
        if let Some(normalized) = normalize_chord(chord, &mod_key) {
            *conflicts.entry((layer.clone(), normalized)).or_default() += 1;
        }
    }

    entries
        .into_iter()
        .map(|(chord, (action, source, layer))| {
            let normalized = normalize_chord(&chord, &mod_key);
            let active = state.selected_keybind.as_deref() == Some(chord.as_str());
            let item = KeybindItem {
                chord: SharedString::from(chord),
                action: SharedString::from(action),
                source: SharedString::from(source),
                submap: SharedString::from(layer.as_str()),
                conflict: normalized.is_some_and(|normalized| {
                    conflicts
                        .get(&(layer.clone(), normalized))
                        .is_some_and(|count| *count > 1)
                }),
                active,
            };
            KeybindRow { item, layer }
        })
        .collect()
}

fn build_keybind_items(state: &State) -> Vec<KeybindItem> {
    build_keybind_rows(state)
        .into_iter()
        .map(|row| row.item)
        .collect()
}

/// Case-insensitive substring match over the chord, action, source file, and
/// layer. An empty query matches every binding.
fn keybind_row_matches(row: &KeybindRow, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    row.item.chord.as_str().to_lowercase().contains(query)
        || row.item.action.as_str().to_lowercase().contains(query)
        || row.item.source.as_str().to_lowercase().contains(query)
        || row.layer.to_lowercase().contains(query)
}

fn filter_keybind_rows(rows: &[KeybindRow], query: &str) -> Vec<KeybindItem> {
    let query = query.trim().to_lowercase();
    rows.iter()
        .filter(|row| keybind_row_matches(row, &query))
        .map(|row| KeybindItem {
            chord: row.item.chord.clone(),
            action: row.item.action.clone(),
            source: row.item.source.clone(),
            submap: row.item.submap.clone(),
            conflict: row.item.conflict,
            active: row.item.active,
        })
        .collect()
}

fn keybind_filter_summary(query: &str, filtered: usize, total: usize) -> String {
    if query.trim().is_empty() {
        return String::new();
    }
    format!(
        "{filtered} of {total} binding{}",
        if total == 1 { "" } else { "s" }
    )
}

fn keybind_no_matches(query: &str, filtered: usize, total: usize) -> bool {
    !query.trim().is_empty() && total > 0 && filtered == 0
}

/// The detail page summary comes from the unfiltered rows, so narrowing the
/// list query never blanks the selected binding's chord, action, or provenance.
#[derive(Default)]
struct KeybindDetailSummary {
    chord: String,
    action: String,
    source: String,
    layer: String,
}

fn keybind_detail_summary(rows: &[KeybindRow], selected: Option<&str>) -> KeybindDetailSummary {
    let Some(chord) = selected else {
        return KeybindDetailSummary::default();
    };
    let Some(row) = rows.iter().find(|row| row.item.chord.as_str() == chord) else {
        return KeybindDetailSummary::default();
    };
    KeybindDetailSummary {
        chord: row.item.chord.as_str().to_string(),
        action: row.item.action.as_str().to_string(),
        source: row.item.source.as_str().to_string(),
        layer: row.layer.clone(),
    }
}

/// Conflicts for the selected binding: other bindings in the same layer whose
/// chord normalizes to the same value, one `chord · layer · source · action`
/// line each. Empty when nothing is selected or nothing conflicts.
///
/// `build_keybind_rows` collapses rows into a `BTreeMap` keyed by the raw chord
/// before this runs, so an exact duplicate across files leaves only one row and
/// cannot appear as a peer. Pending renames replace their source entry the same
/// way; distinct keys that normalize equally remain visible.
#[derive(Default)]
struct KeybindConflictDetail {
    count: i32,
    detail: String,
}

fn keybind_conflict_details(
    rows: &[KeybindRow],
    selected: &KeybindDetailSummary,
    mod_key: &str,
) -> KeybindConflictDetail {
    if selected.chord.is_empty() {
        return KeybindConflictDetail::default();
    }
    let Some(normalized) = normalize_chord(&selected.chord, mod_key) else {
        return KeybindConflictDetail::default();
    };
    let mut peers: Vec<&KeybindRow> = rows
        .iter()
        .filter(|row| {
            // The same chord in another layer is a different binding, matching
            // the row conflict badge. Peers share the layer and normalized chord.
            row.layer == selected.layer
                && normalize_chord(row.item.chord.as_str(), mod_key).as_ref() == Some(&normalized)
                && !(row.item.chord.as_str() == selected.chord
                    && row.item.source.as_str() == selected.source)
        })
        .collect();
    peers.sort_by(|a, b| {
        a.item
            .chord
            .as_str()
            .cmp(b.item.chord.as_str())
            .then_with(|| a.layer.cmp(&b.layer))
            .then_with(|| a.item.source.as_str().cmp(b.item.source.as_str()))
    });
    let lines: Vec<String> = peers
        .iter()
        .map(|row| {
            format!(
                "{} · {} · {} · {}",
                row.item.chord.as_str(),
                if row.layer.is_empty() {
                    "-"
                } else {
                    row.layer.as_str()
                },
                row.item.source.as_str(),
                row.item.action.as_str()
            )
        })
        .collect();
    KeybindConflictDetail {
        count: lines.len() as i32,
        detail: lines.join("\n"),
    }
}

fn keybind_detail_visible(state: &State) -> bool {
    if !state.keybind_detail_open {
        return false;
    }
    let Some(chord) = state.selected_keybind.as_deref() else {
        return false;
    };
    !keybind_pending_delete_is_final(state, chord)
        && effective_keybind_value(state, chord).is_some()
}

fn keybind_breadcrumb(state: &State) -> String {
    if keybind_detail_visible(state) {
        state.selected_keybind.as_deref().map_or_else(
            || "Keybinds".to_string(),
            |chord| format!("Keybinds / {chord}"),
        )
    } else {
        "Keybinds".to_string()
    }
}

fn search_keybinds_state(state: &mut State, query: &str) {
    state.keybind_query = query.to_string();
}

fn open_keybind_detail_state(state: &mut State, chord: &str) {
    if state.keybind_editor.is_some() || !keybind_chord_exists(state, chord) {
        return;
    }
    state.selected_keybind = Some(chord.to_string());
    state.keybind_detail_open = true;
    state.action_composer = None;
}

fn close_keybind_detail_state(state: &mut State) {
    state.selected_keybind = None;
    state.keybind_detail_open = false;
    state.action_composer = None;
}

fn reset_keybind_navigation(state: &mut State) {
    state.keybind_query.clear();
    close_keybind_detail_state(state);
}

fn deselect_keybind_after_delete(state: &mut State, chord: &str) {
    if state.selected_keybind.as_deref() == Some(chord) {
        close_keybind_detail_state(state);
    }
}

/// Close an editor after a successful write and show the binding's detail page.
fn finish_keybind_edit_state(state: &mut State, chord: &str) {
    state.selected_keybind = Some(chord.to_string());
    state.keybind_detail_open = true;
    state.keybind_editor = None;
    state.action_composer = None;
    state.action_query.clear();
}

#[derive(Debug, PartialEq)]
enum ChordResult {
    Chord(String),
    Modifier,
    Cancel,
}

fn chord_from_event(text: &str, alt: bool, ctrl: bool, shift: bool, meta: bool) -> ChordResult {
    let Some(character) = text.chars().next() else {
        return ChordResult::Modifier;
    };
    let code = character as u32;
    if matches!(code, 0x10..=0x18) {
        return ChordResult::Modifier;
    }
    if code == 0x1b {
        return ChordResult::Cancel;
    }
    if text.chars().count() > 1 {
        return ChordResult::Modifier;
    }

    let key = if ctrl && (1..=26).contains(&code) {
        char::from(b'A' + code as u8 - 1).to_string()
    } else {
        match code {
            0x08 => "Backspace".to_string(),
            0x09 => "Tab".to_string(),
            0x0a => "Return".to_string(),
            0x7f => "Delete".to_string(),
            0x20 => "Space".to_string(),
            0xF700 => "Up".to_string(),
            0xF701 => "Down".to_string(),
            0xF702 => "Left".to_string(),
            0xF703 => "Right".to_string(),
            0xF704..=0xF717 => format!("F{}", code - 0xF704 + 1),
            0xF727 => "Insert".to_string(),
            0xF729 => "Home".to_string(),
            0xF72B => "End".to_string(),
            0xF72C => "PageUp".to_string(),
            0xF72D => "PageDown".to_string(),
            0xF731 => "PrintScreen".to_string(),
            0xF735 => "Menu".to_string(),
            _ => {
                if character.is_ascii_alphabetic() {
                    character.to_ascii_uppercase().to_string()
                } else {
                    character.to_string()
                }
            }
        }
    };

    let mut parts = Vec::new();
    if meta {
        parts.push("Mod");
    }
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    parts.push(&key);
    ChordResult::Chord(parts.join("+"))
}

#[derive(Clone, Copy)]
enum WheelDirection {
    Up,
    Down,
    Left,
    Right,
}

impl WheelDirection {
    /// Decode the UI scroll callback: 0 = Up, 1 = Down, 2 = Left, 3 = Right.
    fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Up),
            1 => Some(Self::Down),
            2 => Some(Self::Left),
            3 => Some(Self::Right),
            _ => None,
        }
    }
}

/// Build a wheel chord. Umbriel rejects a bare wheel binding, so no modifier
/// yields `None`; modifier names and order match `chord_from_event`.
fn chord_from_wheel(
    direction: WheelDirection,
    alt: bool,
    ctrl: bool,
    shift: bool,
    meta: bool,
) -> Option<String> {
    if !(alt || ctrl || shift || meta) {
        return None;
    }
    let mut parts = Vec::new();
    if meta {
        parts.push("Mod");
    }
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    parts.push(match direction {
        WheelDirection::Up => "WheelUp",
        WheelDirection::Down => "WheelDown",
        WheelDirection::Left => "WheelLeft",
        WheelDirection::Right => "WheelRight",
    });
    Some(parts.join("+"))
}

/// Normalize a chord for duplicate detection the way Umbriel parses keybinds:
/// modifier aliases fold, keysyms lowercase, and the `submap[NAME]` layer is
/// stripped.
///
/// Umbriel splits on `+` without trimming tokens and rejects empty tokens, so a
/// spaced chord such as `Super + K` never parses. It also rejects a non-modifier
/// before the final token. Those return `None` so an invalid chord can never
/// normalize equal to a valid one.
fn normalize_chord(chord: &str, mod_key: &str) -> Option<String> {
    let chord = config::keybind_chord_without_layer(chord);
    let mut modifiers = Vec::new();
    let mut key = String::new();
    let last = chord.split('+').count().saturating_sub(1);
    for (index, part) in chord.split('+').enumerate() {
        if part.trim() != part || part.is_empty() {
            return None;
        }
        let modifier = part.to_ascii_lowercase();
        match modifier.as_str() {
            "mod" => modifiers.push(mod_key.to_ascii_lowercase()),
            // Umbriel accepts `super`, `logo`, and `win`; `meta` is not an alias.
            "super" | "logo" | "win" => modifiers.push("super".to_string()),
            "ctrl" | "control" => modifiers.push("ctrl".to_string()),
            "alt" => modifiers.push("alt".to_string()),
            "shift" => modifiers.push("shift".to_string()),
            // Umbriel folds every token but the last into the modifier state and
            // rejects the chord when one is not a modifier, so only the final
            // token may be the key. An earlier unknown token makes the chord
            // invalid rather than a key that collides with a valid binding.
            _ if index == last => {
                // Umbriel parses keysyms case-insensitively and stores the
                // lowered keysym, so `K` and `k` are the same binding. Wheel and
                // mouse names are lowered upstream too.
                key = modifier;
            }
            _ => return None,
        }
    }
    modifiers.sort();
    modifiers.dedup();
    Some(format!("{}+{key}", modifiers.join("+")))
}

fn build_action_items(state: &State) -> Vec<ActionItem> {
    let query = state.action_query.trim();
    let mut matches: Vec<(&umbriel::ActionInfo, i64)> = if query.is_empty() {
        state.actions.iter().map(|action| (action, 0)).collect()
    } else {
        let matcher = SkimMatcherV2::default().ignore_case();
        state
            .actions
            .iter()
            .filter_map(|action| {
                [&action.name, &action.usage, &action.description]
                    .into_iter()
                    .filter_map(|field| matcher.fuzzy_match(field, query))
                    .max()
                    .map(|score| (action, score))
            })
            .collect()
    };
    if !query.is_empty() {
        matches.sort_by(|left, right| {
            right
                .1
                .cmp(&left.1)
                .then_with(|| left.0.name.cmp(&right.0.name))
        });
    }
    matches
        .into_iter()
        .take(300)
        .map(|(action, _)| {
            let usage = action
                .usage
                .strip_prefix(&action.name)
                .unwrap_or(&action.usage)
                .trim()
                .to_string();
            ActionItem {
                name: SharedString::from(action.name.clone()),
                usage: SharedString::from(usage),
                description: SharedString::from(action.description.clone()),
            }
        })
        .collect()
}

fn rule_draft_entries(state: &State, kind: &str) -> Vec<(String, Value)> {
    let mut drafts: Vec<(String, Value)> = state
        .edits
        .pending()
        .iter()
        .filter(|(path, _)| config::parse_rule_add(path) == Some(kind))
        .map(|(path, value)| {
            (
                path.clone(),
                value
                    .clone()
                    .unwrap_or_else(|| Value::Table(Default::default())),
            )
        })
        .collect();
    drafts.sort_by_key(|(path, _)| {
        path.rsplit("::")
            .next()
            .and_then(|counter| counter.parse::<u64>().ok())
            .unwrap_or(0)
    });
    drafts
}

fn build_window_pick_items(state: &State) -> Vec<WindowPickItem> {
    let mut windows: Vec<(usize, &umbriel::WindowInfo)> =
        state.live_windows.iter().enumerate().collect();
    windows.sort_by_key(|(_, window)| {
        (
            !window.active,
            window.app_id.to_lowercase(),
            window.title.to_lowercase(),
        )
    });
    if state.picker_autostart {
        let mut seen = HashSet::new();
        windows
            .retain(|(_, window)| !window.app_id.is_empty() && seen.insert(window.app_id.clone()));
    }
    windows
        .into_iter()
        .map(|(index, window)| {
            let mut detail = Vec::new();
            if !window.workspace.is_empty() {
                detail.push(window.workspace.clone());
            }
            if !window.output.is_empty() {
                detail.push(window.output.clone());
            }
            if window.active {
                detail.push("active".to_string());
            }
            if !window.parent.is_empty() {
                detail.push("dialog".to_string());
            }
            if window.floating {
                detail.push("floating".to_string());
            }
            if !window.scratchpad.is_empty() {
                detail.push("scratchpad".to_string());
            }
            if window.urgent {
                detail.push("urgent".to_string());
            }
            if window.xwayland {
                detail.push("Xwayland".to_string());
            }
            WindowPickItem {
                index: index as i32,
                app_id: SharedString::from(if window.app_id.is_empty() {
                    "(no app ID)".to_string()
                } else {
                    window.app_id.clone()
                }),
                title: SharedString::from(if window.title.is_empty() {
                    "(no title)".to_string()
                } else {
                    window.title.clone()
                }),
                detail: SharedString::from(detail.join(" · ")),
            }
        })
        .collect()
}

/// The Flatpak app ID that owns a window, if its process runs in a sandbox.
/// Only the application identity is accepted: Flatpak's info file also carries
/// instance-only metadata, which must never become a launch command.
fn parse_flatpak_info(text: &str) -> Option<String> {
    let mut in_application = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(section) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            in_application = section == "Application";
            continue;
        }
        if !in_application {
            continue;
        }
        if let Some((key, value)) = line.split_once('=')
            && key.trim() == "name"
        {
            let id = value.trim();
            return flatpak_app_id(id).then(|| id.to_string());
        }
    }
    None
}

/// Whether `id` is a Flatpak application ID safe to pass to `flatpak run`.
fn flatpak_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 255
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && matches!(id.as_bytes().first(), Some(first) if first.is_ascii_alphanumeric() || *first == b'_')
        && id.contains('.')
        && !id.split('.').any(str::is_empty)
}

/// Reads `<proc_root>/<pid>/root/.flatpak-info`, refusing anything that is not
/// a regular file of at most 64 KiB so a hostile or racing proc tree cannot
/// make the picker read an unbounded amount or follow a symlink.
fn flatpak_app_id_at(proc_root: &Path, pid: u32) -> Option<String> {
    use std::io::Read;

    const LIMIT: u64 = 64 * 1024;
    let path = proc_root
        .join(pid.to_string())
        .join("root")
        .join(".flatpak-info");
    if !fs::symlink_metadata(&path).ok()?.file_type().is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    parse_flatpak_info(std::str::from_utf8(&bytes).ok()?)
}

/// Picks the autostart entry for a picked window: the Flatpak identity as
/// `flatpak run <id>` when one is present (the window app ID can differ, and
/// its sandbox executable cannot run on the host), otherwise the bare app ID
/// from `umbriel windows`, shell-quoted. Native IDs are identifiers reported
/// by the application, not a guaranteed shell command; do not resolve an
/// executable or desktop `Exec` here.
fn autostart_command_for(app_id: &str, flatpak_id: Option<&str>) -> String {
    if let Some(id) = flatpak_id.filter(|id| flatpak_app_id(id)) {
        return format!("flatpak run {}", shell_quote(id));
    }
    if !app_id.is_empty() {
        return shell_quote(app_id);
    }
    String::new()
}

fn autostart_command_at(proc_root: &Path, window: &umbriel::WindowInfo) -> String {
    let flatpak_id = (window.pid > 0)
        .then(|| flatpak_app_id_at(proc_root, window.pid))
        .flatten();
    autostart_command_for(&window.app_id, flatpak_id.as_deref())
}

fn autostart_command(window: &umbriel::WindowInfo) -> String {
    autostart_command_at(Path::new("/proc"), window)
}

fn shell_quote(command: &str) -> String {
    if !command.is_empty()
        && command
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_./:@".contains(character))
    {
        command.to_string()
    } else {
        format!("'{}'", command.replace('\'', "'\\''"))
    }
}

fn build_rule_items(state: &State) -> Vec<RuleItem> {
    let kind = state.current_section.as_str();
    let entries = effective_rule_entries(state, kind);
    let drafts = rule_draft_entries(state, kind);
    let total = entries.len() + drafts.len();
    if total == 0 {
        return Vec::new();
    }
    let selected = state.selected_rule.min(total - 1);
    let mut items: Vec<RuleItem> = entries
        .iter()
        .enumerate()
        .map(|(effective_index, (_, entry))| RuleItem {
            index: effective_index as i32,
            number: SharedString::from((effective_index + 1).to_string()),
            title: SharedString::from(rule_title(kind, &entry.value)),
            subtitle: SharedString::from(format!(
                "{} · #{}",
                shorten_path(&entry.file),
                entry.file_index + 1
            )),
            match_text: SharedString::from(match_text(kind, &entry.value, state)),
            active: effective_index == selected,
        })
        .collect();
    let offset = entries.len();
    for (draft_index, (_, value)) in drafts.iter().enumerate() {
        let index = offset + draft_index;
        items.push(RuleItem {
            index: index as i32,
            number: SharedString::from((index + 1).to_string()),
            title: SharedString::from(rule_title(kind, value)),
            subtitle: SharedString::from("New rule · not saved"),
            match_text: SharedString::from(match_text(kind, value, state)),
            active: index == selected,
        });
    }
    items
}

fn build_rule_rows(state: &State) -> (Vec<SettingGroup>, usize) {
    let kind = state.current_section.as_str();
    let entries = effective_rule_entries(state, kind);
    let drafts = rule_draft_entries(state, kind);
    let total = entries.len() + drafts.len();
    if total == 0 {
        return (Vec::new(), 0);
    }
    let selected = state.selected_rule.min(total - 1);
    let draft = (selected >= entries.len())
        .then(|| drafts.get(selected - entries.len()).cloned())
        .flatten();
    let index = (selected < entries.len()).then(|| entries[selected].0);
    let mut grouped: Vec<(String, Vec<RowItem>)> = Vec::new();
    let mut matched = 0;

    for option in state.schema.leaves() {
        if option.section() != kind {
            continue;
        }
        let Some(suffix) = option.suffix_after_rule() else {
            continue;
        };
        if !state.show_advanced && metadata::is_advanced(&option.path) {
            continue;
        }

        let (key, pending, effective_owned) = if let Some((draft_path, draft_value)) = &draft {
            (
                format!("{}{}::{}", config::RULE_DRAFT_PREFIX, draft_path, suffix),
                false,
                config::value_at_suffix(draft_value, suffix).cloned(),
            )
        } else {
            let index = index.expect("selected rule has an existing entry");
            let key = format!("{kind}[{index}].{suffix}");
            let pending = state.edits.contains(&key);
            let effective_owned = match state.edits.value_for(&key) {
                Some(value) => value.clone(),
                None => state.config.rule_value(kind, index, suffix),
            };
            (key, pending, effective_owned)
        };
        let effective = effective_owned.as_ref();
        let (text, _) = field_text(option, effective);
        let type_label = metadata::type_label(option);
        let (number_value, number_min, number_max, number_step, use_slider) =
            number_state(option, effective);
        let kind = row_kind(option, effective);
        let is_default = effective.is_none() && option.default.is_some();
        let group = metadata::group(&option.path);

        if grouped.last().map(|(title, _)| title.as_str()) != Some(group.as_str()) {
            grouped.push((group, Vec::new()));
        }

        if let Some((_, rows)) = grouped.last_mut() {
            let mut row = RowItem {
                section_id: SharedString::from(kind),
                group: SharedString::from(metadata::group(&option.path)),
                key: SharedString::from(key),
                path: SharedString::from(format!("{}  ·  {}", option.path, type_label)),
                label: SharedString::from(metadata::label(&option.path)),
                description: SharedString::from(metadata::description(&option.path, option)),
                notice: SharedString::new(),
                notice_label: SharedString::new(),
                type_name: SharedString::from(type_label),
                value: SharedString::from(text),
                kind: SharedString::from(kind),
                advanced: metadata::is_advanced(&option.path),
                is_default,
                swatch: color_swatch(option, effective),
                editable: state.editing_enabled
                    && !state.raw_dirty
                    && is_rule_field_editable(option),
                allow_pick: false,
                dirty: pending,
                reset_enabled: pending,
                bool_value: bool_value(option, effective),
                number_value: number_value as f32,
                number_min: number_min as f32,
                number_max: number_max as f32,
                number_step: number_step as f32,
                use_slider,
                number_range: if use_slider && kind == "number" {
                    SharedString::from(number_range_text(
                        option.type_name == "int",
                        number_min,
                        number_max,
                    ))
                } else {
                    SharedString::new()
                },
                text_value: SharedString::from(raw_text(option, effective)),
                enum_count: option.values.len() as i32,
                enum_values: ModelRc::new(VecModel::from(enum_values(option))),
                items: ModelRc::new(VecModel::from(list_values(option, effective))),
            };
            if gate_row(state, &mut row) {
                rows.push(row);
                matched += 1;
            }
        }
    }

    grouped.retain(|(_, rows)| !rows.is_empty());
    if let Some(position) = grouped.iter().position(|(title, _)| title == "Match") {
        let match_group = grouped.remove(position);
        grouped.insert(0, match_group);
    }

    (
        into_groups(
            grouped,
            state.expanded_group.as_deref(),
            state.group_selection_touched,
            false,
        ),
        matched,
    )
}

fn field_text(option: &OptionDef, value: Option<&Value>) -> (String, bool) {
    if let Some(value) = value {
        return (display_value(value, option), false);
    }
    if let Some(default) = &option.default {
        return (display_json(default, option), true);
    }
    ("—".to_string(), false)
}

fn match_text(kind: &str, rule: &Value, state: &State) -> String {
    match kind {
        "window_rule" => {
            let workspace = WorkspaceRuleContext::new(
                &state.live_workspaces,
                &state.live_windows,
                &state.live_outputs,
            );
            let count = state
                .live_windows
                .iter()
                .filter(|window| window_rule_matches(rule, window, &workspace))
                .count();
            let mut text = format!("{count} window{}", if count == 1 { "" } else { "s" });
            if let Some(note) = unevaluated_window_selector_note(rule) {
                text.push_str(" · ");
                text.push_str(&note);
            }
            text
        }
        "layer_rule" => {
            let count = state
                .live_layers
                .iter()
                .filter(|layer| layer.mapped && layer_rule_matches(rule, layer))
                .count();
            let mut text = format!("{count} layer{}", if count == 1 { "" } else { "s" });
            if let Some(note) = unevaluated_layer_selector_note(rule) {
                text.push_str(" · ");
                text.push_str(&note);
            }
            text
        }
        _ => String::new(),
    }
}

fn selector_matches(value: Option<&Value>, target: &str) -> bool {
    match value {
        None => true,
        Some(Value::String(pattern)) => Regex::new(pattern)
            .map(|regex| regex.is_match(target))
            .unwrap_or(false),
        // An empty array places no constraint (Umbriel window-rule docs).
        Some(Value::Array(patterns)) if patterns.is_empty() => true,
        Some(Value::Array(patterns)) => patterns.iter().any(|pattern| {
            pattern
                .as_str()
                .and_then(|pattern| Regex::new(pattern).ok())
                .is_some_and(|regex| regex.is_match(target))
        }),
        _ => true,
    }
}

fn exact_matches(value: Option<&Value>, target: &str) -> bool {
    match value {
        None => true,
        Some(Value::String(expected)) => expected == target,
        Some(Value::Array(expected)) => expected.iter().any(|value| value.as_str() == Some(target)),
        _ => true,
    }
}

fn bool_matches(value: Option<&Value>, actual: bool) -> bool {
    match value {
        None => true,
        Some(Value::Boolean(expected)) => *expected == actual,
        _ => true,
    }
}

fn match_value_for_picker(
    state: &State,
    suffix: &str,
    existing: Option<&Value>,
    incoming: &Value,
) -> Value {
    let appends = state
        .schema
        .get(&format!("window_rule[].{suffix}"))
        .is_some_and(|option| option.type_name == "string_or_string_array");
    if appends {
        merge_match_value(existing, incoming)
    } else {
        incoming.clone()
    }
}

fn merge_match_value(existing: Option<&Value>, incoming: &Value) -> Value {
    let Value::String(incoming) = incoming else {
        return incoming.clone();
    };
    match existing {
        Some(Value::String(current)) if current == incoming => Value::String(current.clone()),
        Some(Value::String(current)) => Value::Array(vec![
            Value::String(current.clone()),
            Value::String(incoming.clone()),
        ]),
        Some(Value::Array(items)) => {
            let mut items = items.clone();
            if !items
                .iter()
                .any(|item| item.as_str() == Some(incoming.as_str()))
            {
                items.push(Value::String(incoming.clone()));
            }
            Value::Array(items)
        }
        _ => Value::String(incoming.clone()),
    }
}

fn window_match_fields(
    window: &umbriel::WindowInfo,
    match_app: bool,
    match_title: bool,
    match_state: bool,
) -> Option<Vec<(&'static str, Value)>> {
    let mut fields = Vec::new();
    if match_app && !window.app_id.is_empty() {
        fields.push(("match.app_id", Value::String(regex::escape(&window.app_id))));
    }
    if match_title && !window.title.is_empty() {
        fields.push(("match.title", Value::String(regex::escape(&window.title))));
    }
    if match_app && !match_title && window.app_id.is_empty() && !window.title.is_empty() {
        fields.push(("match.title", Value::String(regex::escape(&window.title))));
    }
    if match_state {
        fields.push(("match.is_floating", Value::Boolean(window.floating)));
        fields.push(("match.is_pinned", Value::Boolean(window.pinned)));
        fields.push(("match.is_maximized", Value::Boolean(window.maximized)));
        fields.push((
            "match.is_maximized_to_edges",
            Value::Boolean(window.maximized_to_edges),
        ));
        fields.push(("match.is_dialog", Value::Boolean(!window.parent.is_empty())));
        fields.push((
            "match.is_scratchpad",
            Value::Boolean(!window.scratchpad.is_empty()),
        ));
        if !window.content_type.is_empty() {
            fields.push((
                "match.content_type",
                Value::String(window.content_type.clone()),
            ));
        }
        if !window.xdg_tag.is_empty() {
            fields.push((
                "match.xdg_tag",
                Value::String(regex::escape(&window.xdg_tag)),
            ));
        }
    }
    (!fields.is_empty()).then_some(fields)
}

/// Per-evaluation snapshot of live workspace layouts, window counts, and output
/// identities, so `match.output`, `match.layout`, `match.is_alone`, and
/// `match.is_only_window` stay pure.
#[derive(Debug, Clone, Default)]
struct WorkspaceRuleContext {
    /// Live workspace id -> layout name.
    layouts: HashMap<String, String>,
    /// Live workspace id -> tiled windows in its layout.
    tiled: HashMap<String, TiledWindows>,
    /// Live workspace id -> windows that share the workspace with one another.
    shares: HashMap<String, usize>,
    /// Live connector -> reported output identity.
    outputs: HashMap<String, umbriel::OutputInfo>,
}

/// Tiled members of one workspace's layout, as far as a window listing reveals them.
#[derive(Debug, Clone, Default)]
struct TiledWindows {
    total: usize,
    /// Scrolling columns holding at least one tiled window.
    columns: HashSet<i64>,
    /// Tiled windows whose scrolling column the listing did not report.
    unknown_columns: usize,
}

impl TiledWindows {
    fn add(&mut self, window: &umbriel::WindowInfo) {
        self.total += 1;
        if window.column < 0 {
            self.unknown_columns += 1;
        } else {
            self.columns.insert(window.column);
        }
    }
}

/// Umbriel's `sharesWorkspace`: a pinned window floats above the workspace and a
/// scratchpad window has left it, so neither counts as company. Minimized windows
/// stay mapped, so they still share it and count.
fn shares_workspace(window: &umbriel::WindowInfo) -> bool {
    !window.pinned && window.scratchpad.is_empty()
}

/// Umbriel's layout membership: only tiled windows occupy a column, and pinned
/// windows float. A minimized window is always floating, so it is not tiled.
fn is_tiled(window: &umbriel::WindowInfo) -> bool {
    !window.floating && !window.pinned
}

impl WorkspaceRuleContext {
    fn new(
        workspaces: &[umbriel::WorkspaceInfo],
        windows: &[umbriel::WindowInfo],
        outputs: &[umbriel::OutputInfo],
    ) -> Self {
        let layouts = workspaces
            .iter()
            .map(|workspace| (workspace.id.clone(), workspace.layout.clone()))
            .collect();
        let mut tiled: HashMap<String, TiledWindows> = HashMap::new();
        let mut shares: HashMap<String, usize> = HashMap::new();
        for window in windows {
            if window.workspace.is_empty() {
                continue;
            }
            if shares_workspace(window) {
                *shares.entry(window.workspace.clone()).or_default() += 1;
            }
            if is_tiled(window) {
                tiled
                    .entry(window.workspace.clone())
                    .or_default()
                    .add(window);
            }
        }
        let outputs = outputs
            .iter()
            .filter(|output| !output.name.is_empty())
            .map(|output| (output.name.clone(), output.clone()))
            .collect();
        Self {
            layouts,
            tiled,
            shares,
            outputs,
        }
    }

    /// The live layout, or `None` when the window has no workspace or the
    /// workspace is not in the live workspace list.
    fn layout(&self, window: &umbriel::WindowInfo) -> Option<&str> {
        if window.workspace.is_empty() {
            return None;
        }
        self.layouts.get(&window.workspace).map(String::as_str)
    }

    /// Umbriel's `aloneColumn`: true while the workspace holds exactly one occupied
    /// tiled column. A non-scrolling layout needs that column to hold one window;
    /// scrolling matches every window of the sole column together.
    fn is_alone(&self, window: &umbriel::WindowInfo) -> bool {
        if !is_tiled(window) {
            return false;
        }
        let Some(layout) = self.layout(window) else {
            return false;
        };
        let Some(tiled) = self.tiled.get(&window.workspace) else {
            return false;
        };
        if layout != "scrolling" {
            return tiled.total == 1;
        }
        if tiled.total == 1 {
            return true;
        }
        // A missing column, or an unreported peer column, cannot prove a sole column.
        window.column >= 0 && tiled.unknown_columns == 0 && tiled.columns.len() == 1
    }

    /// `match.is_only_window`: no other window shares the workspace. Floating and
    /// minimized windows count, while pinned and scratchpad ones do not.
    fn is_only_window(&self, window: &umbriel::WindowInfo) -> bool {
        if window.workspace.is_empty() || !shares_workspace(window) {
            return false;
        }
        self.shares
            .get(&window.workspace)
            .is_some_and(|count| *count == 1)
    }
}

fn layout_matches(
    value: Option<&Value>,
    window: &umbriel::WindowInfo,
    workspace: &WorkspaceRuleContext,
) -> bool {
    match value {
        None => true,
        // An empty array is a constraint-free selector even when the workspace is unknown.
        Some(Value::Array(patterns)) if patterns.is_empty() => true,
        // `match.layout` is an enum, not a regex: an unknown value simply never matches.
        Some(value @ (Value::String(_) | Value::Array(_))) => workspace
            .layout(window)
            .is_some_and(|layout| exact_matches(Some(value), layout)),
        _ => true,
    }
}

/// `match.output` searches the connector name and the monitor descriptor
/// (`<make> <model> <serial>`). A window without an output never matches a
/// configured selector, and a display with no EDID identity fields answers only
/// to its connector.
fn output_matches(
    value: Option<&Value>,
    window: &umbriel::WindowInfo,
    workspace: &WorkspaceRuleContext,
) -> bool {
    match value {
        None => true,
        // An empty array places no constraint, per the rule docs.
        Some(Value::Array(patterns)) if patterns.is_empty() => true,
        Some(value @ (Value::String(_) | Value::Array(_))) => {
            !window.output.is_empty()
                && (selector_matches(Some(value), &window.output)
                    || workspace
                        .outputs
                        .get(&window.output)
                        .and_then(output_descriptor)
                        .is_some_and(|descriptor| selector_matches(Some(value), &descriptor)))
        }
        _ => true,
    }
}

/// Umbriel's `<make> <model> <serial>` descriptor, or `None` when the display
/// reports no EDID identity field at all. Umbriel uses the descriptor whenever
/// any field is present and renders missing fields as `Unknown`.
fn output_descriptor(output: &umbriel::OutputInfo) -> Option<String> {
    fn or_unknown(value: &str) -> &str {
        if value.is_empty() { "Unknown" } else { value }
    }

    let identified =
        !output.make.is_empty() || !output.model.is_empty() || !output.serial.is_empty();
    identified.then(|| {
        output.config_name.clone().unwrap_or_else(|| {
            format!(
                "{} {} {}",
                or_unknown(&output.make),
                or_unknown(&output.model),
                or_unknown(&output.serial)
            )
        })
    })
}

/// `match.is_cast_target` and `match.at_startup` have no live data source in
/// Umbriel 0.1.0, so a rule using them is only partly evaluated. The workspace
/// selectors (`match.layout`, `match.is_alone`, `match.is_only_window`) remain
/// unavailable for scratchpad windows because `umbriel windows` reports an empty
/// workspace for them; every other selector, including `match.is_fullscreen`, is
/// evaluated.
fn unevaluated_window_selector_note(rule: &Value) -> Option<String> {
    let configured = |suffix: &str| config::value_at_suffix(rule, suffix).is_some();
    match (
        configured("match.is_cast_target"),
        configured("match.at_startup"),
    ) {
        (false, false) => None,
        (true, false) => Some("cast-target selector is not evaluated".to_string()),
        (false, true) => Some("startup selector is not evaluated".to_string()),
        (true, true) => Some("cast-target and startup selectors are not evaluated".to_string()),
    }
}

fn window_rule_matches(
    rule: &Value,
    window: &umbriel::WindowInfo,
    workspace: &WorkspaceRuleContext,
) -> bool {
    let get = |path: &str| config::value_at_suffix(rule, path);
    selector_matches(get("match.app_id"), &window.app_id)
        && selector_matches(get("match.title"), &window.title)
        && selector_matches(get("match.xdg_tag"), &window.xdg_tag)
        && output_matches(get("match.output"), window, workspace)
        && layout_matches(get("match.layout"), window, workspace)
        && exact_matches(get("match.content_type"), &window.content_type)
        && bool_matches(get("match.is_floating"), window.floating)
        && bool_matches(get("match.is_focused"), window.focused)
        && bool_matches(get("match.is_pinned"), window.pinned)
        && bool_matches(get("match.is_fullscreen"), window.fullscreen)
        && bool_matches(get("match.is_dialog"), !window.parent.is_empty())
        && bool_matches(get("match.is_scratchpad"), !window.scratchpad.is_empty())
        && bool_matches(get("match.is_alone"), workspace.is_alone(window))
        && bool_matches(
            get("match.is_only_window"),
            workspace.is_only_window(window),
        )
        && bool_matches(get("match.is_maximized"), window.maximized)
        && bool_matches(
            get("match.is_maximized_to_edges"),
            window.maximized_to_edges,
        )
}

/// `match.at_startup` has no live data source in Umbriel 0.1.0, so a layer rule
/// using it is only partly evaluated.
fn unevaluated_layer_selector_note(rule: &Value) -> Option<String> {
    config::value_at_suffix(rule, "match.at_startup")
        .is_some()
        .then(|| "startup selector is not evaluated".to_string())
}

fn layer_rule_matches(rule: &Value, layer: &umbriel::LayerInfo) -> bool {
    let get = |path: &str| config::value_at_suffix(rule, path);
    selector_matches(get("match.namespace"), &layer.namespace)
        && exact_matches(get("match.layer"), &layer.layer)
}

fn rule_title(kind: &str, value: &Value) -> String {
    let get = |path: &str| config::value_at_suffix(value, path);
    let first = |value: Option<&Value>| -> Option<String> {
        match value {
            Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
            Some(Value::Array(items)) => items
                .iter()
                .find_map(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_string),
            _ => None,
        }
    };

    match kind {
        "window_rule" => first(get("match.app_id"))
            .or_else(|| first(get("match.title")))
            .unwrap_or_else(|| "Any window".to_string()),
        "layer_rule" => first(get("match.namespace"))
            .or_else(|| first(get("match.layer")))
            .unwrap_or_else(|| "Any layer".to_string()),
        "workspace" => first(get("name"))
            .map(|name| format!("Workspace {name}"))
            .or_else(|| {
                get("index")
                    .and_then(Value::as_integer)
                    .map(|index| format!("Workspace {index}"))
            })
            .unwrap_or_else(|| "Workspace rule".to_string()),
        "scratchpad" => first(get("name"))
            .map(|name| format!("Scratchpad {name}"))
            .unwrap_or_else(|| "Scratchpad".to_string()),
        "security_context_rule" => first(get("match.app_id"))
            .or_else(|| first(get("match.sandbox_engine")))
            .unwrap_or_else(|| "Any sandbox context".to_string()),
        _ => "Rule".to_string(),
    }
}

fn toml_list_array(option: &OptionDef, value: &Value) -> Option<Vec<SharedString>> {
    value
        .as_array()?
        .iter()
        .map(|item| toml_list_text(option, item))
        .collect()
}

fn json_list_array(option: &OptionDef, value: &serde_json::Value) -> Option<Vec<SharedString>> {
    value
        .as_array()?
        .iter()
        .map(|item| json_list_text(option, item))
        .collect()
}

fn toml_list_text(option: &OptionDef, value: &Value) -> Option<SharedString> {
    match option.type_name.as_str() {
        "int_array" => match value {
            Value::Integer(number) => Some(SharedString::from(number.to_string())),
            _ => None,
        },
        "float_array" => match value {
            Value::Integer(number) => Some(SharedString::from(number.to_string())),
            Value::Float(number) => Some(SharedString::from(format_float(*number))),
            _ => None,
        },
        "int_or_string_array" => match value {
            Value::String(text) => Some(SharedString::from(text)),
            Value::Integer(number) => Some(SharedString::from(number.to_string())),
            _ => None,
        },
        _ => value.as_str().map(SharedString::from),
    }
}

fn json_list_text(option: &OptionDef, value: &serde_json::Value) -> Option<SharedString> {
    match option.type_name.as_str() {
        "int_array" => value
            .as_i64()
            .map(|number| SharedString::from(number.to_string())),
        "float_array" => value
            .as_f64()
            .map(|number| SharedString::from(format_float(number))),
        "int_or_string_array" => match value {
            serde_json::Value::String(text) => Some(SharedString::from(text)),
            serde_json::Value::Number(number) => number
                .as_i64()
                .map(|number| SharedString::from(number.to_string())),
            _ => None,
        },
        _ => value.as_str().map(SharedString::from),
    }
}

fn supports_list(option: &OptionDef) -> bool {
    matches!(
        option.type_name.as_str(),
        "string_array"
            | "string_or_string_array"
            | "int_array"
            | "float_array"
            | "int_or_string_array"
            | "enum_or_array"
    )
}

fn clamp_number(option: &OptionDef, value: f64) -> f64 {
    let mut value = value;
    if let Some(min) = option.min {
        value = value.max(min);
    }
    match (option.min, option.max) {
        (Some(min), Some(max)) => value.min(if max <= min { min + 1.0 } else { max }),
        (None, Some(max)) => value.min(max),
        _ => value,
    }
}

fn list_item_value(option: &OptionDef, text: &str) -> Result<Value, String> {
    let text = text.trim();
    match option.type_name.as_str() {
        "int_array" => text
            .parse::<i64>()
            .map(|number| Value::Integer(clamp_number(option, number as f64) as i64))
            .map_err(|_| format!("{text:?} is not an integer.")),
        "float_array" => text
            .parse::<f64>()
            .map(|number| {
                let number = clamp_number(option, number);
                Value::Float((number * 1000.0).round() / 1000.0)
            })
            .map_err(|_| format!("{text:?} is not a number.")),
        "int_or_string_array" => {
            if text.is_empty() {
                return Err("List items cannot be empty.".to_string());
            }
            match text.parse::<i64>() {
                Ok(number) => Ok(Value::Integer(clamp_number(option, number as f64) as i64)),
                Err(_) => Ok(Value::String(text.to_string())),
            }
        }
        "enum_or_array" => {
            if option.values.iter().any(|value| value == text) {
                Ok(Value::String(text.to_string()))
            } else {
                Err(format!(
                    "{text:?} is not one of: {}.",
                    option.values.join(", ")
                ))
            }
        }
        _ => Ok(Value::String(text.to_string())),
    }
}

fn is_list_row(option: &OptionDef, value: Option<&Value>) -> bool {
    if option.type_name == "string_array" {
        return true;
    }
    if option.type_name == "enum_or_array" {
        return matches!(value, Some(Value::Array(_)))
            || option
                .default
                .as_ref()
                .is_some_and(serde_json::Value::is_array);
    }
    option.type_name == "string_or_string_array"
        && (matches!(value, Some(Value::Array(_)))
            || option
                .default
                .as_ref()
                .is_some_and(serde_json::Value::is_array))
}

fn enum_values(option: &OptionDef) -> Vec<SharedString> {
    option
        .values
        .iter()
        .map(|value| SharedString::from(value.as_str()))
        .collect()
}

/// Whether `apply_changes` should re-run this pending path through
/// `umbriel config set` before writing. Rule and keybind paths have no scalar
/// runtime form. Output inventory overrides cannot be tracked or restored: a
/// `config set` creates or prunes workspaces and moves windows, so restoring
/// the override cannot undo it. Restart-required keys must not create a live
/// override either. Those keys rely on the staged save plus post-write
/// validation instead.
fn is_pre_save_revalidated(path: &str) -> bool {
    !(config::is_rule_path(path)
        || config::is_rule_structural_path(path)
        || config::is_keybind_edit_path(path)
        || config::is_keybind_table_path(path)
        || config::is_keybind_field_path(path)
        || config::is_output_inventory_key(path)
        || edit::restart_required(path))
}

/// `output.<name>.workspaces` is an `int_or_string_array` whose scalar form is
/// the `"dynamic"` sentinel, not a list item. Concrete rows carry the real key,
/// but the schema option keeps the `<name>` placeholder.
fn is_output_workspaces(option: &OptionDef) -> bool {
    option.path == "output.<name>.workspaces"
}

/// `output.<name>.position` is Umbriel's `[x, y]` pair: exactly two integers,
/// or absent for automatic placement, so it gets a dedicated two-field editor.
fn is_output_position(option: &OptionDef) -> bool {
    option.path == "output.<name>.position"
}

/// Parse the two Position fields into Umbriel's `[x, y]` pair.
///
/// Both fields empty means automatic placement. Exactly one empty field, a
/// non-integer, or a value outside Umbriel's ±100000 range is an error naming
/// the offending field, so partial input can never stage a save.
pub(crate) fn parse_position(x: &str, y: &str) -> Result<Option<[i64; 2]>, String> {
    let x = x.trim();
    let y = y.trim();
    if x.is_empty() && y.is_empty() {
        return Ok(None);
    }
    if x.is_empty() || y.is_empty() {
        return Err("Position needs both X and Y".to_string());
    }
    let parse = |value: &str, field: char| {
        value
            .parse::<i64>()
            .map_err(|_| format!("Position {field} must be an integer."))
            .and_then(|number| {
                if (-100000..=100000).contains(&number) {
                    Ok(number)
                } else {
                    Err(format!(
                        "Position {field} must be within -100000 to 100000."
                    ))
                }
            })
    };
    Ok(Some([parse(x, 'X')?, parse(y, 'Y')?]))
}

fn workspace_model_labels() -> [&'static str; 3] {
    ["Dynamic", "Fixed count", "Named list"]
}

/// Advance the model control one step. An invalid value has no position in the
/// cycle, so either direction resolves it to Dynamic instead of selecting a
/// model the user did not choose.
fn workspace_model_step(current: Option<&Value>, delta: i32) -> &'static str {
    let labels = workspace_model_labels();
    let Some(index) = labels
        .iter()
        .position(|label| *label == workspace_model_label(current))
    else {
        return "Dynamic";
    };
    let next = (index as i32 + delta).rem_euclid(labels.len() as i32) as usize;
    labels[next]
}

fn workspace_model_label(value: Option<&Value>) -> &'static str {
    match value {
        None => "Dynamic",
        Some(Value::String(text)) if text == "dynamic" => "Dynamic",
        Some(Value::Integer(_)) => "Fixed count",
        // Umbriel coerces `true` to a fixed count of 1; `false` is out of range.
        Some(Value::Boolean(true)) => "Fixed count",
        Some(Value::Array(items)) if !items.is_empty() => "Named list",
        _ => "Invalid value",
    }
}

fn workspace_count(value: Option<&Value>) -> i64 {
    let count = match value {
        Some(Value::Integer(number)) => *number,
        Some(Value::Array(items)) => i64::try_from(items.len()).unwrap_or(1),
        _ => 1,
    };
    count.clamp(1, 64)
}

/// The count control is an integer inventory size, never a float.
fn workspace_count_value(value: f64) -> Option<Value> {
    if !value.is_finite() {
        return None;
    }
    Some(Value::Integer(value.round().clamp(1.0, 64.0) as i64))
}

/// Map a model label back to the TOML value Umbriel expects. Switching mode
/// keeps the inventory the user can see: the count becomes the number of
/// names, and an anonymous `n`-position inventory becomes names `"1".."n"`.
/// Named entries persist while unnamed positions are pruned, so those seeded
/// names stay exactly the workspaces the user was looking at.
fn workspace_model_value(label: &str, current: Option<&Value>) -> Option<Value> {
    match label {
        "Dynamic" => Some(Value::String("dynamic".to_string())),
        "Fixed count" => Some(Value::Integer(workspace_count(current))),
        "Named list" => {
            let items = match current {
                Some(Value::Array(items)) if !items.is_empty() => items.clone(),
                _ => (1..=workspace_count(current))
                    .map(|index| Value::String(index.to_string()))
                    .collect(),
            };
            Some(Value::Array(items))
        }
        _ => None,
    }
}

/// Names only, and only for a real array: the `"dynamic"` scalar is a model
/// selector, not a workspace name.
fn workspace_list_values(option: &OptionDef, value: Option<&Value>) -> Vec<SharedString> {
    value
        .and_then(|value| toml_list_array(option, value))
        .unwrap_or_default()
}

fn workspace_names_array(items: &[SharedString]) -> Result<Vec<Value>, String> {
    let mut names: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        let name = item.as_str().trim();
        if name.is_empty() {
            return Err("Workspace names cannot be empty.".to_string());
        }
        if names.iter().any(|existing| existing == name) {
            return Err(format!("Workspace name {name:?} is already used."));
        }
        names.push(name.to_string());
    }
    if names.is_empty() {
        return Err(EMPTY_WORKSPACE_LIST.to_string());
    }
    if names.len() > 64 {
        return Err("A named list supports at most 64 workspaces.".to_string());
    }
    Ok(names.into_iter().map(Value::String).collect())
}

const EMPTY_WORKSPACE_LIST: &str =
    "A named list needs at least one name. Switch to Dynamic to remove all workspaces.";

fn output_min_workspaces_key(key: &str) -> Option<String> {
    key.strip_suffix(".workspaces")
        .map(|prefix| format!("{prefix}.min_workspaces"))
}

/// `min_workspaces` is only valid next to a dynamic inventory. Warn on the row
/// when the same output configures it, or has a pending edit for it.
fn output_min_workspaces_set(state: &State, key: &str) -> bool {
    output_min_workspaces_key(key)
        .is_some_and(|sibling| effective_value_owned(state, &sibling).is_some())
}

fn row_kind(option: &OptionDef, value: Option<&Value>) -> &'static str {
    if is_output_workspaces(option) {
        return "workspace-model";
    }
    if is_output_position(option) {
        return "position";
    }
    if option.type_name == "float_or_table" && value.is_some_and(Value::is_table) {
        return "text";
    }
    if is_list_row(option, value) {
        "list"
    } else {
        metadata::kind(option, value)
    }
}

fn list_values(option: &OptionDef, value: Option<&Value>) -> Vec<SharedString> {
    if is_output_workspaces(option) {
        return workspace_list_values(option, value);
    }
    if !supports_list(option) {
        return Vec::new();
    }
    if let Some(value) = value {
        if let Some(items) = toml_list_array(option, value) {
            return items;
        }
        if let Some(text) = toml_list_text(option, value) {
            return vec![text];
        }
    }
    if let Some(default) = &option.default {
        if let Some(items) = json_list_array(option, default) {
            return items;
        }
        if let Some(text) = json_list_text(option, default) {
            return vec![text];
        }
    }
    Vec::new()
}

struct StateGate<'a> {
    state: &'a State,
}

impl dependencies::GateContext for StateGate<'_> {
    fn effective_value(&self, path: &str) -> Option<Value> {
        if let Some((add_path, suffix)) = config::parse_rule_draft(path) {
            if let Some(value) = self
                .state
                .edits
                .value_for(add_path)
                .and_then(|value| value.as_ref())
                .and_then(|rule| config::value_at_suffix(rule, suffix))
            {
                return Some(value.clone());
            }
            let schema_path =
                config::parse_rule_add(add_path).map(|kind| format!("{kind}[].{suffix}"));
            return schema_path
                .and_then(|path| self.state.schema.get(&path))
                .and_then(|option| option.default.as_ref())
                .and_then(json_to_toml_value);
        }
        if let Some(value) = effective_value_owned(self.state, path) {
            return Some(value);
        }
        let schema_path = if let Some((kind, _, suffix)) = config::parse_rule_path(path) {
            format!("{kind}[].{suffix}")
        } else {
            named_schema_path(self.state, path).unwrap_or_else(|| path.to_string())
        };
        self.state
            .schema
            .get(&schema_path)
            .and_then(|option| option.default.as_ref())
            .and_then(json_to_toml_value)
    }

    fn is_configured(&self, path: &str) -> bool {
        if let Some((add_path, suffix)) = config::parse_rule_draft(path) {
            return self
                .state
                .edits
                .value_for(add_path)
                .and_then(|value| value.as_ref())
                .and_then(|rule| config::value_at_suffix(rule, suffix))
                .is_some();
        }
        if self.state.edits.contains(path) {
            return true;
        }
        if let Some((kind, index, suffix)) = config::parse_rule_path(path) {
            return self.state.config.rule_value(kind, index, suffix).is_some();
        }
        self.state.config.configured.contains(path) || self.state.config.value_at(path).is_some()
    }

    fn any_window_rule_sets(&self, suffix: &str, values: &[&str]) -> bool {
        window_rule_sets(self.state, suffix, values)
    }
}

fn window_rule_sets(state: &State, suffix: &str, values: &[&str]) -> bool {
    for (index, entry) in state.config.rule_entries("window_rule").iter().enumerate() {
        if state.edits.contains(&format!(
            "{}{}[{}]",
            config::RULE_DELETE_PREFIX,
            "window_rule",
            index
        )) {
            continue;
        }
        let key = format!("window_rule[{index}].{suffix}");
        let value = match state.edits.value_for(&key) {
            Some(value) => value.clone(),
            None => config::value_at_suffix(&entry.value, suffix).cloned(),
        };
        if value
            .as_ref()
            .is_some_and(|value| rule_value_in_set(value, values))
        {
            return true;
        }
    }
    for (path, value) in state.edits.pending() {
        if config::parse_rule_add(path) == Some("window_rule")
            && let Some(rule) = value
            && let Some(field) = config::value_at_suffix(rule, suffix)
            && rule_value_in_set(field, values)
        {
            return true;
        }
    }
    false
}

fn rule_value_in_set(value: &Value, values: &[&str]) -> bool {
    match value {
        Value::String(text) => values.contains(&text.as_str()),
        Value::Boolean(flag) => values.contains(&if *flag { "true" } else { "false" }),
        Value::Array(items) => items.iter().any(|item| rule_value_in_set(item, values)),
        _ => false,
    }
}

fn json_to_toml_value(value: &serde_json::Value) -> Option<Value> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::Bool(flag) => Some(Value::Boolean(*flag)),
        serde_json::Value::Number(number) => number
            .as_i64()
            .map(Value::Integer)
            .or_else(|| number.as_f64().map(Value::Float)),
        serde_json::Value::String(text) => Some(Value::String(text.clone())),
        serde_json::Value::Array(items) => Some(Value::Array(
            items.iter().filter_map(json_to_toml_value).collect(),
        )),
        serde_json::Value::Object(map) => Some(Value::Table(
            map.iter()
                .filter_map(|(key, value)| {
                    json_to_toml_value(value).map(|value| (key.clone(), value))
                })
                .collect(),
        )),
    }
}

/// Apply prerequisites to a finished row. Returns false when the row should be
/// dropped; a visible row gets the prerequisite notice prefixed to its
/// description.
fn gate_row(state: &State, row: &mut RowItem) -> bool {
    let key = row.key.to_string();
    let context = StateGate { state };
    let Some(gate) = dependencies::gate_for_key(&key, &context) else {
        return true;
    };
    if gate.hide {
        return false;
    }
    if let Some(note) = gate.notice.filter(|note| !note.is_empty()) {
        row.notice = SharedString::from(note);
    }
    if let Some(label) = gate.notice_label.filter(|label| !label.is_empty()) {
        row.notice_label = SharedString::from(label);
    }
    true
}

fn gated_row_for_key(state: &State, option: &OptionDef, key: &str, group: &str) -> Option<RowItem> {
    gated_row_for_key_labeled(state, option, key, group, None)
}

fn gated_row_for_key_labeled(
    state: &State,
    option: &OptionDef,
    key: &str,
    group: &str,
    label: Option<&str>,
) -> Option<RowItem> {
    let mut row = row_for_key_labeled(state, option, key, group, label);
    gate_row(state, &mut row).then_some(row)
}

fn row_for_key(state: &State, option: &OptionDef, key: &str, group: &str) -> RowItem {
    row_for_key_labeled(state, option, key, group, None)
}

fn row_for_key_labeled(
    state: &State,
    option: &OptionDef,
    key: &str,
    group: &str,
    label: Option<&str>,
) -> RowItem {
    let configured = state
        .config
        .configured
        .contains(&keybind_provenance_key(state, key))
        || config::parse_rule_path(key).is_some();
    let pending = row_pending(state, key);
    let value_owned = effective_value_owned(state, key);
    let value = value_owned.as_ref();
    let workspace_model = is_output_workspaces(option);
    let text = if workspace_model {
        workspace_model_label(value).to_string()
    } else {
        value_text_for_key(option, value, key).0
    };
    // The control binds to the model label; a read-only chip shows the real
    // value so an invalid inventory is not mistaken for a valid model.
    let shown_value = if workspace_model {
        value_text_for_key(option, value, key).0
    } else {
        text.clone()
    };
    let type_label = metadata::type_label(option);
    let (number_value, number_min, number_max, number_step, use_slider) = if workspace_model {
        (workspace_count(value) as f64, 1.0, 64.0, 1.0, true)
    } else {
        number_state(option, value)
    };
    let is_default = if pending {
        value.is_none() && option.default.is_some()
    } else {
        !configured && value.is_some()
    };
    let table_value = option.type_name == "float_or_table" && value.is_some_and(Value::is_table);
    let kind = row_kind(option, value);
    let mut description = metadata::description(&option.path, option);
    if workspace_model
        && matches!(workspace_model_label(value), "Fixed count" | "Named list")
        && output_min_workspaces_set(state, key)
    {
        description = format!("min_workspaces requires dynamic workspaces. {description}");
    }

    RowItem {
        section_id: SharedString::from(option.section()),
        group: SharedString::from(group),
        key: SharedString::from(key),
        path: SharedString::from(format!("{}  ·  {}", key, type_label)),
        label: SharedString::from(
            label
                .map(str::to_string)
                .unwrap_or_else(|| metadata::label(&option.path)),
        ),
        description: SharedString::from(description),
        notice: SharedString::new(),
        notice_label: SharedString::new(),
        type_name: SharedString::from(type_label),
        value: SharedString::from(shown_value),
        kind: SharedString::from(kind),
        advanced: metadata::is_advanced(&option.path),
        is_default,
        swatch: color_swatch(option, value),
        editable: state.editing_enabled
            && !state.raw_dirty
            && !table_value
            && is_editable(key, option),
        allow_pick: key == "general.autostart" && state.editing_enabled && !state.raw_dirty,
        dirty: pending,
        reset_enabled: state.editing_enabled && pending,
        bool_value: bool_value(option, value),
        number_value: number_value as f32,
        number_min: number_min as f32,
        number_max: number_max as f32,
        number_step: number_step as f32,
        use_slider,
        number_range: if use_slider && kind == "number" && !workspace_model {
            SharedString::from(number_range_text(
                option.type_name == "int",
                number_min,
                number_max,
            ))
        } else {
            SharedString::new()
        },
        text_value: SharedString::from(if workspace_model {
            text
        } else {
            raw_text(option, value)
        }),
        enum_count: if workspace_model {
            workspace_model_labels().len() as i32
        } else {
            option.values.len() as i32
        },
        enum_values: ModelRc::new(VecModel::from(if workspace_model {
            workspace_model_labels()
                .iter()
                .map(|label| SharedString::from(*label))
                .collect()
        } else {
            enum_values(option)
        })),
        items: ModelRc::new(VecModel::from(list_values(option, value))),
    }
}

fn effective_value_owned(state: &State, path: &str) -> Option<Value> {
    if let Some(value) = state.edits.value_for(path) {
        return value.clone();
    }
    if let Some((chord, suffix)) = config::parse_keybind_field_path(path)
        && let Some(keybind) = effective_keybind_value(state, &chord)
    {
        let keybind = match keybind {
            Value::String(action) => {
                let mut table = toml::Table::new();
                table.insert("action".to_string(), Value::String(action));
                Value::Table(table)
            }
            value => value,
        };
        if let Some(value) = config::value_at_suffix(&keybind, &suffix) {
            return Some(value.clone());
        }
    }
    if let Some((kind, index, suffix)) = config::parse_rule_path(path) {
        return state.config.rule_value(kind, index, suffix);
    }
    state.config.value_at(path).cloned()
}

fn keybind_provenance_key(state: &State, key: &str) -> String {
    let Some((chord, suffix)) = config::parse_keybind_field_path(key) else {
        return key.to_string();
    };
    let Some(source) = keybind_rename_source(state, &chord) else {
        return key.to_string();
    };
    format!("keybinds.{}.{suffix}", config::quote_path_key(&source))
}

fn row_pending(state: &State, key: &str) -> bool {
    if state.edits.contains(key) {
        return true;
    }
    let Some((chord, suffix)) = config::parse_keybind_field_path(key) else {
        return false;
    };
    let original = if let Some((_, source, value)) = pending_keybind_rename(state, &chord) {
        if value.is_none() {
            return false;
        }
        config_keybind_value(state, &source)
    } else {
        let table_path = format!("{}{}", config::KEYBIND_TABLE_PREFIX, chord);
        if state.edits.value_for(&table_path).is_none() {
            return false;
        }
        App::keybind_original_table(state, &chord)
    };
    let original = original
        .as_ref()
        .and_then(|table| config::value_at_suffix(table, &suffix))
        .cloned();
    effective_value_owned(state, key) != original
}

fn is_editable(key: &str, option: &OptionDef) -> bool {
    if config::split_path(key).is_none()
        && !config::parse_rule_path(key)
            .is_some_and(|(kind, _, _)| config::is_table_array_kind(kind))
    {
        return false;
    }
    matches!(
        option.type_name.as_str(),
        "bool"
            | "int"
            | "float"
            | "string"
            | "enum"
            | "enum_or_array"
            | "color"
            | "string_array"
            | "string_or_string_array"
            | "int_array"
            | "float_array"
            | "int_or_string"
            | "int_or_string_array"
            | "float_or_table"
    )
}

fn is_rule_field_editable(option: &OptionDef) -> bool {
    matches!(
        option.type_name.as_str(),
        "bool"
            | "int"
            | "float"
            | "string"
            | "enum"
            | "enum_or_array"
            | "color"
            | "string_array"
            | "string_or_string_array"
            | "int_array"
            | "float_array"
            | "int_or_string"
            | "int_or_string_array"
    )
}

fn bool_value(option: &OptionDef, value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_bool)
        .or_else(|| option.default.as_ref().and_then(serde_json::Value::as_bool))
        .unwrap_or(false)
}

fn number_state(option: &OptionDef, value: Option<&Value>) -> (f64, f64, f64, f64, bool) {
    let current = value
        .and_then(|value| {
            value
                .as_float()
                .or_else(|| value.as_integer().map(|number| number as f64))
        })
        .or_else(|| {
            option.default.as_ref().and_then(|value| {
                value
                    .as_f64()
                    .or_else(|| value.as_i64().map(|number| number as f64))
            })
        })
        .unwrap_or(0.0);
    let is_int = option.type_name == "int";
    let minimum = option.min.unwrap_or(0.0);
    let maximum = option.max.unwrap_or(if is_int { 100.0 } else { 1.0 });
    let maximum = if maximum <= minimum {
        minimum + 1.0
    } else {
        maximum
    };
    let span = maximum - minimum;
    let step = if is_int {
        1.0
    } else if span <= 1.0 {
        0.01
    } else {
        (span / 100.0).clamp(0.01, 1.0)
    };
    let use_slider = option.min.is_some() && option.max.is_some() && span <= 500.0;
    (
        current.clamp(minimum, maximum),
        minimum,
        maximum,
        step,
        use_slider,
    )
}

fn number_range_text(is_int: bool, minimum: f64, maximum: f64) -> String {
    let bound = |value: f64| {
        if is_int {
            format!("{value:.0}")
        } else {
            format_float(value)
        }
    };
    format!("{}–{}", bound(minimum), bound(maximum))
}

fn raw_text(option: &OptionDef, value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Integer(number)) => number.to_string(),
        Some(Value::Float(number)) => format_float(*number),
        Some(Value::Boolean(flag)) => flag.to_string(),
        Some(Value::Datetime(datetime)) => datetime.to_string(),
        Some(value @ Value::Array(_)) | Some(value @ Value::Table(_)) => {
            display_value(value, option)
        }
        None => option.default.as_ref().map(json_text).unwrap_or_default(),
    }
}

fn json_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Bool(flag) => flag.to_string(),
        serde_json::Value::Number(number) => number.to_string(),
        other => other.to_string(),
    }
}

fn is_hex_color(text: &str) -> bool {
    let text = text.trim();
    let Some(hex) = text.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 6 || hex.len() == 8) && hex.chars().all(|character| character.is_ascii_hexdigit())
}

/// Re-resolve discovery before a reload, so a user config created after startup
/// can take over a packaged selection.
///
/// Promotion is one-way: a pinned selection never moves, and a user-owned root
/// that disappeared keeps its path so the first-run card can offer creation
/// instead of falling back to a packaged config. The adopted path must be an
/// existing user file that differs from the current root, so a reload can never
/// turn a writable config into a read-only one.
fn reload_root(state: &mut State) -> PathBuf {
    let current = state.config.root.clone();
    if state.config_pinned || config::is_user_config_path(&current) {
        return current;
    }
    let (resolved, source) = umbriel::discover_config_source(None);
    if resolved != current && resolved.is_file() && config::is_user_config_path(&resolved) {
        tracing::info!(
            root = %resolved.display(),
            source = ?source,
            "switched the configuration root"
        );
        state.config_source = umbriel::ConfigSource::User;
        state.status_message = format!("Using {}", shorten_path(&resolved));
        resolved
    } else {
        current
    }
}

/// The copy offer for an existing, unpinned, non-user selection.
///
/// Discovery yields such a root only for a packaged config: `Explicit` and
/// `Environment` selections are pinned, and an existing user root is writable.
/// Deriving the offer from those facts keeps it correct after a reload promotes
/// the packaged root, without storing a source classification that can go stale.
fn copy_offer(config_pinned: bool, root: &Path) -> Option<CopyOffer> {
    let target = umbriel::user_config_path()?;
    // The writer resolves the same way, so an offer is never made for a target
    // a symlinked parent smuggles outside the user roots.
    if config_pinned
        || !root.is_file()
        || config::is_user_config_path(root)
        || fs::symlink_metadata(&target).is_ok()
        || !config::is_user_config_path(&config::resolve_missing_path(&target))
    {
        return None;
    }
    Some(CopyOffer {
        source: root.to_path_buf(),
        target,
        notice: copy_include_notice(root),
    })
}

/// Name the includes a copy leaves behind.
///
/// Reading is a display concern here, so unreadable or invalid TOML leaves the
/// notice empty instead of failing the offer. The copy itself still writes the
/// packaged bytes verbatim, include lines included.
fn copy_include_notice(path: &Path) -> String {
    let Ok(text) = fs::read_to_string(path) else {
        return String::new();
    };
    let Ok(document) = text.parse::<toml_edit::DocumentMut>() else {
        return String::new();
    };
    let include = document.get("include");
    let files = include.and_then(|item| item.get("files"));
    let optional = include
        .and_then(|item| item.get("optional"))
        .and_then(|item| item.get("files"));
    let mut entries = Vec::new();
    for item in [files, optional].into_iter().flatten() {
        if let Some(array) = item.as_array() {
            entries.extend(
                array
                    .iter()
                    .filter_map(|value| value.as_str())
                    .map(str::to_string),
            );
        }
    }
    if entries.is_empty() {
        return String::new();
    }
    format!(
        "Only the main file is copied; this configuration includes {}.",
        entries.join(", ")
    )
}

/// The preferred user config to watch while the selected root is not user-owned.
///
/// Discovery prefers an existing user file, so one created after startup stays
/// invisible until a Refresh re-runs discovery; watching the missing path raises
/// the external-change banner instead. A pinned selection is not watched.
fn preferred_user_config(config_pinned: bool, root: &Path) -> Option<PathBuf> {
    (!config_pinned && !config::is_user_config_path(root))
        .then(umbriel::user_config_path)
        .flatten()
}

fn config_exists_and_is_user(config: &ConfigModel) -> bool {
    config.root.exists() && config::is_user_config_path(&config.root)
}

/// Recompute the editability and first-run flags from the loaded config.
///
/// `config_missing` is true only for an absent path Vespera may create, so a
/// missing packaged or out-of-tree target never offers the Dashboard action.
fn refresh_edit_state(state: &mut State) {
    state.editing_enabled = config_exists_and_is_user(&state.config);
    let missing = config::missing_user_config(&state.config.root);
    state.config_missing = missing;
    state.config_missing_path = if missing {
        shorten_path(&state.config.root)
    } else {
        String::new()
    };
}

fn color_swatch(option: &OptionDef, value: Option<&Value>) -> slint::Color {
    if option.type_name != "color" {
        return slint::Color::from_argb_u8(0, 0, 0, 0);
    }
    let text = value
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            option
                .default
                .as_ref()
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        });
    text.as_deref()
        .and_then(parse_color)
        .unwrap_or(slint::Color::from_argb_u8(0, 0, 0, 0))
}

fn parse_color(text: &str) -> Option<slint::Color> {
    let hex = text.trim().trim_start_matches('#');
    let (red, green, blue, alpha) = match hex.len() {
        6 => (
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            255,
        ),
        8 => (
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            u8::from_str_radix(&hex[6..8], 16).ok()?,
        ),
        _ => return None,
    };
    Some(slint::Color::from_argb_u8(alpha, red, green, blue))
}

fn value_text_for_key(option: &OptionDef, value: Option<&Value>, key: &str) -> (String, bool) {
    if let Some(value) = value {
        return (display_value(value, option), false);
    }
    if key == "general.mod_key" {
        return ("Super (auto)".to_string(), true);
    }
    if let Some(placeholder) = contextual_value(key) {
        return (placeholder.to_string(), false);
    }
    if let Some(default) = &option.default {
        return (display_json(default, option), true);
    }
    ("—".to_string(), false)
}

/// Rule and named-table fields do not have one effective value. Say where the
/// value lives instead of rendering an empty row.
fn contextual_value(path: &str) -> Option<&'static str> {
    if path.starts_with("window_rule[].") {
        return Some("Per rule");
    }
    if path.starts_with("layer_rule[].") {
        return Some("Per rule");
    }
    if path.starts_with("security_context_rule[].") {
        return Some("Per rule");
    }
    if path.starts_with("workspace[].") {
        return Some("Per workspace");
    }
    if path.starts_with("scratchpad[].") {
        return Some("Per scratchpad");
    }
    if path.starts_with("output.<name>.") || path == "output.<name>" {
        return Some("Per output");
    }
    if path.starts_with("keybinds.<name>") {
        return Some("Per keybind");
    }
    if path.starts_with("environment.<name>") {
        return Some("Per variable");
    }
    if path.starts_with("effects.preset.<name>.") {
        return Some("Per preset");
    }
    if path.starts_with("effects.pool.<name>.") {
        return Some("Per pool");
    }
    if path.contains("<name>") || path.contains("[].") {
        return Some("Per entry");
    }
    None
}

fn display_value(value: &Value, option: &OptionDef) -> String {
    let unit = metadata::unit(&option.path);
    match value {
        Value::String(text) => {
            if text.is_empty() {
                "—".to_string()
            } else {
                truncate(text, 64)
            }
        }
        Value::Integer(number) => format!("{number}{unit}"),
        Value::Float(number) => format!("{}{unit}", format_float(*number)),
        Value::Boolean(flag) => (if *flag { "On" } else { "Off" }).to_string(),
        Value::Datetime(datetime) => datetime.to_string(),
        Value::Array(items) => {
            if items.is_empty() {
                "Empty".to_string()
            } else if items.len() <= 3 && items.iter().all(Value::is_str) {
                truncate(
                    &items
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", "),
                    64,
                )
            } else {
                format!("{} items", items.len())
            }
        }
        Value::Table(table) => format!("{} keys", table.len()),
    }
}

fn display_json(value: &serde_json::Value, option: &OptionDef) -> String {
    let unit = metadata::unit(&option.path);
    match value {
        serde_json::Value::Null => "—".to_string(),
        serde_json::Value::Bool(flag) => (if *flag { "On" } else { "Off" }).to_string(),
        serde_json::Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                format!("{integer}{unit}")
            } else if let Some(float) = number.as_f64() {
                format!("{}{unit}", format_float(float))
            } else {
                number.to_string()
            }
        }
        serde_json::Value::String(text) => {
            if text.is_empty() {
                "—".to_string()
            } else {
                truncate(text, 64)
            }
        }
        serde_json::Value::Array(items) => {
            if items.is_empty() {
                "Empty".to_string()
            } else if items.len() <= 3 && items.iter().all(|item| item.is_string()) {
                truncate(
                    &items
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", "),
                    64,
                )
            } else {
                format!("{} items", items.len())
            }
        }
        serde_json::Value::Object(map) => format!("{} keys", map.len()),
    }
}

fn reload_raw_buffer(state: &mut State) {
    let main = fs::canonicalize(&state.config.root).unwrap_or_else(|_| state.config.root.clone());
    let path = state
        .raw_path
        .clone()
        .filter(|path| (path == &main || state.config.loaded.contains(path)) && path.exists())
        .unwrap_or(main);
    state.raw_path = Some(path.clone());
    state.raw_content = fs::read_to_string(&path).unwrap_or_default();
    state.raw_original = state.raw_content.clone();
    state.raw_dirty = false;
    state.raw_jump_offset = None;
}

/// Update every raw-editor display model from `content`, skipping unchanged content.
///
/// This is the only place that sets the gutter, the line count, and the syntax tokens,
/// so a path cannot refresh one and leave the others stale. The models are a pure
/// function of the text, so a render triggered by an unrelated page or field can reuse
/// the ones already applied instead of rebuilding thousands of Slint text items.
fn apply_raw_content(ui: &AppWindow, content: &str, cache: &RefCell<RawHighlightCache>) {
    if !cache.borrow().needs_update(content) {
        return;
    }
    let (numbers, count, _) = raw_line_info(content, None);
    let tokens = toml_syntax::to_slint_tokens(&toml_syntax::highlight_toml(content));
    ui.set_raw_line_numbers(SharedString::from(numbers));
    ui.set_raw_line_count(count);
    ui.set_raw_tokens(ModelRc::new(VecModel::from(tokens)));
    cache.borrow_mut().mark(content);
}

/// Gutter text and jump target for the raw editor.
///
/// One number per line, `1\n2\n…\nN` with no trailing newline. A trailing newline adds
/// an empty final line, and empty text is one line. The jump line is 1-based, `-1` when
/// there is no offset, clamped to the text and to a UTF-8 boundary so an offset inside a
/// multi-byte character or past the end never panics.
fn raw_line_info(content: &str, jump_offset: Option<usize>) -> (String, i32, i32) {
    use std::fmt::Write as _;

    let count = content.split('\n').count().max(1);
    let mut numbers = String::with_capacity(count * 3);
    for line in 1..=count {
        if line > 1 {
            numbers.push('\n');
        }
        let _ = write!(numbers, "{line}");
    }
    let jump_line = match jump_offset {
        None => -1,
        Some(offset) => {
            let mut end = offset.min(content.len());
            while !content.is_char_boundary(end) {
                end -= 1;
            }
            let line = content[..end].bytes().filter(|byte| *byte == b'\n').count() + 1;
            line.min(count) as i32
        }
    };
    (numbers, count as i32, jump_line)
}

fn byte_offset_for_line(content: &str, line: i32) -> usize {
    if line <= 1 {
        return 0;
    }
    let mut current = 1;
    let mut offset = 0;
    for (index, character) in content.char_indices() {
        if current >= line {
            break;
        }
        if character == '\n' {
            current += 1;
            offset = index + 1;
        }
    }
    offset.min(content.len())
}

fn build_raw_files(state: &State) -> Vec<RawFileItem> {
    let main = fs::canonicalize(&state.config.root).unwrap_or_else(|_| state.config.root.clone());
    let mut paths = state.config.loaded.clone();
    if !paths.contains(&main) {
        paths.push(main.clone());
    }
    paths
        .iter()
        .map(|path| {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("config.toml");
            RawFileItem {
                path: SharedString::from(path.display().to_string()),
                label: SharedString::from(if *path == main {
                    format!("{name} (main)")
                } else {
                    name.to_string()
                }),
                active: state.raw_path.as_deref() == Some(path.as_path()),
            }
        })
        .collect()
}

fn build_diagnostics(state: &State) -> Vec<DiagItem> {
    let mut diagnostics = Vec::new();

    if let Some(error) = &state.schema_error {
        diagnostics.push(diag(
            "error",
            format!("Could not read the Umbriel schema: {error}"),
            shorten_path(&state.binary),
            state.binary.display().to_string(),
            0,
        ));
    }

    for message in &state.config.messages {
        diagnostics.push(diag(
            "error",
            message.clone(),
            shorten_path(&state.config.root),
            state.config.root.display().to_string(),
            0,
        ));
    }

    if state.config.root.exists() {
        match umbriel::validate(&state.binary, Some(&state.config.root)) {
            Ok(report) => {
                if edit::blocking_diagnostics(&report).is_some_and(|blocking| blocking.is_empty()) {
                    diagnostics.push(diag(
                        "error",
                        "umbriel config validate reported an invalid configuration without diagnostics."
                            .to_string(),
                        shorten_path(&state.config.root),
                        state.config.root.display().to_string(),
                        0,
                    ));
                }
                for issue in report.diagnostics {
                    let location = location_string(issue.file.as_deref(), issue.line, issue.column);
                    let severity = if issue.severity.is_empty() {
                        "error".to_string()
                    } else {
                        issue.severity
                    };
                    let file = issue
                        .file
                        .clone()
                        .unwrap_or_else(|| state.config.root.display().to_string());
                    diagnostics.push(diag(
                        &severity,
                        issue.message,
                        location,
                        file,
                        issue.line.unwrap_or(0) as i32,
                    ));
                }
            }
            Err(error) => diagnostics.push(diag(
                "error",
                format!("Could not validate the configuration: {error}"),
                shorten_path(&state.config.root),
                state.config.root.display().to_string(),
                0,
            )),
        }
    } else {
        diagnostics.push(diag(
            "warning",
            "No user configuration exists yet. Vespera is showing the built-in defaults."
                .to_string(),
            shorten_path(&state.config.root),
            state.config.root.display().to_string(),
            0,
        ));
    }

    diagnostics
}

fn diag(severity: &str, message: String, location: String, file: String, line: i32) -> DiagItem {
    DiagItem {
        severity: SharedString::from(severity),
        message: SharedString::from(message),
        location: SharedString::from(location),
        file: SharedString::from(file),
        line,
    }
}

fn location_string(file: Option<&str>, line: Option<u64>, column: Option<u64>) -> String {
    let Some(file) = file else {
        return String::new();
    };
    let file = shorten_path(Path::new(file));
    match (line, column) {
        (Some(line), Some(column)) => format!("{file}:{line}:{column}"),
        (Some(line), None) => format!("{file}:{line}"),
        _ => file,
    }
}

/// Summarize creation warnings for the status line.
///
/// Naming the first diagnostic tells the user what Umbriel reported instead of
/// only how many warnings it counted.
fn create_warning_status(warnings: &[String]) -> String {
    match warnings.split_first() {
        Some((first, rest)) => format!(
            " · {} warning{}: {}",
            warnings.len(),
            if rest.is_empty() { "" } else { "s" },
            truncate(first, 120)
        ),
        None => String::new(),
    }
}

fn create_config_validation_message(diagnostics: &[umbriel::Diagnostic], root: &Path) -> String {
    let path = shorten_path(root);
    match diagnostics.first() {
        Some(first) => {
            let location = location_string(first.file.as_deref(), first.line, first.column);
            let prefix = if location.is_empty() {
                String::new()
            } else {
                format!("{location}: ")
            };
            format!(
                "Could not create {path}: {prefix}{} ({} error{})",
                first.message,
                diagnostics.len(),
                if diagnostics.len() == 1 { "" } else { "s" }
            )
        }
        None => format!("Could not create {path}: the new configuration did not validate."),
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut output = String::new();
    for (index, character) in text.chars().enumerate() {
        if index >= max_chars {
            output.push('…');
            break;
        }
        output.push(character);
    }
    output
}

fn format_float(value: f64) -> String {
    let mut text = format!("{value:.3}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

fn config_source_label(source: umbriel::ConfigSource) -> &'static str {
    match source {
        umbriel::ConfigSource::Explicit => "explicit",
        umbriel::ConfigSource::Environment => "environment",
        umbriel::ConfigSource::User => "user (auto-selected)",
        umbriel::ConfigSource::Packaged => "packaged",
        umbriel::ConfigSource::MissingUser => "missing user",
    }
}

fn includes_line(config: &ConfigModel) -> String {
    let loaded = config.loaded.len().saturating_sub(1);
    let missing = config.missing_optional_includes.len();
    if loaded == 0 && missing == 0 {
        return "No includes".to_string();
    }
    let mut parts = Vec::new();
    if loaded > 0 {
        parts.push(format!("{loaded} loaded"));
    }
    if missing > 0 {
        parts.push(format!("{missing} optional missing"));
    }
    parts.join(" · ")
}

fn pending_line(edits: &EditSession) -> String {
    let count = edits.len();
    if count == 0 {
        return "No pending changes".to_string();
    }
    let restart = edits
        .pending()
        .keys()
        .filter(|path| edit::restart_required(path))
        .count();
    let mut line = format!("{count} edit{}", if count == 1 { "" } else { "s" });
    if restart > 0 {
        line.push_str(&format!(
            " · {restart} need{} restart",
            if restart == 1 { "s" } else { "" }
        ));
    }
    line
}

fn live_line(state: &State) -> String {
    [
        (state.live_outputs.len(), "output"),
        (state.live_workspaces.len(), "workspace"),
        (state.live_windows.len(), "window"),
        (state.live_layers.len(), "layer"),
    ]
    .iter()
    .map(|(count, noun)| format!("{count} {noun}{}", if *count == 1 { "" } else { "s" }))
    .collect::<Vec<_>>()
    .join(" · ")
}

fn short_revision(revision: &str) -> &str {
    &revision[..revision.len().min(8)]
}

fn installed_line(schema: &SchemaDoc) -> String {
    let Some(revision) = schema
        .revision
        .as_deref()
        .filter(|revision| !revision.is_empty())
    else {
        return String::new();
    };
    if schema.version.is_empty() {
        return String::new();
    }
    format!(
        "{} · installed {}",
        schema.version,
        short_revision(revision)
    )
}

fn pinned_metadata_line() -> String {
    let revision = metadata::generated_revision();
    if revision.is_empty() {
        return String::new();
    }
    let date = metadata::generated_commit_date();
    if date.is_empty() {
        format!("pinned {}", short_revision(revision))
    } else {
        format!("pinned {} · {date}", short_revision(revision))
    }
}

fn metadata_matches(schema: &SchemaDoc) -> bool {
    schema
        .revision
        .as_deref()
        .is_some_and(|revision| !revision.is_empty() && revision == metadata::generated_revision())
}

fn file_impact(routing: &Routing, relative: &str) -> String {
    match routing.section_count(relative) {
        0 => String::new(),
        1 => "1 section".to_string(),
        count => format!("{count} sections"),
    }
}

fn compact_version(version: &str) -> String {
    // "umbriel 0.1.0 (1bbbf155d25b)" -> "umbriel 0.1.0"
    version
        .split('(')
        .next()
        .unwrap_or(version)
        .trim()
        .to_string()
}

pub fn shorten_path(path: &Path) -> String {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return path.display().to_string();
    };
    match path.strip_prefix(&home) {
        Ok(rest) => {
            let rest = rest.display().to_string();
            if rest.is_empty() {
                "~".to_string()
            } else {
                format!("~{}{}", std::path::MAIN_SEPARATOR, rest)
            }
        }
        Err(_) => path.display().to_string(),
    }
}

/// Status message when the desktop portal could not open the config folder:
/// fall back to `xdg-open` then `gio`, as before the portal existed.
fn open_directory_fallback_status(folder: &Path, portal_error: anyhow::Error) -> String {
    let mut message = None;
    for opener in ["xdg-open", "gio"] {
        let spawned = Command::new(opener)
            .arg(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
            Ok(_) => {
                message = Some(format!("Opened {}", shorten_path(folder)));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                message = Some(format!("Could not open {}: {error}", shorten_path(folder)));
                break;
            }
        }
    }
    message.unwrap_or_else(|| {
        format!(
            "Portal unavailable ({portal_error}); no file manager available to open {}",
            shorten_path(folder)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::normalize_chord;
    use crate::umbriel::{ActionArg, WorkspaceInfo};
    use slint::{Model, SharedString};

    const KEYBIND_TEST_SCHEMA: &str = r#"{
        "version": "test",
        "options": [
            {"path": "keybinds.<name>", "type": "string_or_table", "default": ""},
            {"path": "keybinds.<name>.action", "type": "string", "default": ""},
            {"path": "keybinds.<name>.repeat", "type": "bool", "default": false},
            {"path": "keybinds.<name>.cooldown_ms", "type": "int", "min": 0, "max": 10000, "default": 0},
            {"path": "general.mod_key", "type": "enum", "values": ["Super", "Alt"], "default": "Super"}
        ]
    }"#;

    fn collect_configured(
        prefix: &str,
        table: &toml::Table,
        out: &mut std::collections::HashSet<String>,
    ) {
        for (key, value) in table {
            let key = crate::config::quote_path_key(key);
            let path = if prefix.is_empty() {
                key
            } else {
                format!("{prefix}.{key}")
            };
            match value {
                toml::Value::Table(child) => collect_configured(&path, child, out),
                toml::Value::Array(items) if items.iter().all(toml::Value::is_table) => {}
                _ => {
                    out.insert(path);
                }
            }
        }
    }

    fn keybind_state(config: &str) -> super::State {
        let values: toml::Table = toml::from_str(config).expect("test config");
        let mut config = crate::config::ConfigModel {
            values,
            ..crate::config::ConfigModel::default()
        };
        collect_configured("", &config.values, &mut config.configured);
        super::State {
            binary: std::path::PathBuf::new(),
            schema: serde_json::from_str(KEYBIND_TEST_SCHEMA).expect("test schema"),
            schema_error: None,
            watch: crate::watch::ConfigWatch::new(&config, None),
            config,
            config_pinned: false,
            config_source: crate::umbriel::ConfigSource::User,
            external_changes: Vec::new(),
            routing: crate::routing::Routing::default(),
            routing_error: String::new(),
            route_drafts: std::collections::HashMap::new(),
            route_picker: None,
            discovered_rules: Vec::new(),
            config_files: Vec::new(),
            discovery_open: false,
            discovery_ignored: false,
            discovery_error: String::new(),
            diagnostics: Vec::new(),
            version: String::new(),
            current_section: "keybinds".to_string(),
            query: String::new(),
            show_advanced: true,
            selected_rule: 0,
            rule_add_counter: 0,
            expanded_group: None,
            group_selection_touched: false,
            live_windows: Vec::new(),
            live_layers: Vec::new(),
            live_outputs: Vec::new(),
            live_workspaces: Vec::new(),
            live_effects: crate::umbriel::EffectsInfo::default(),
            picker_open: false,
            picker_autostart: false,
            picker_error: String::new(),
            actions: Vec::new(),
            action_query: String::new(),
            action_composer: None,
            keybind_query: String::new(),
            selected_keybind: None,
            keybind_detail_open: false,
            keybind_editor: None,
            raw_path: None,
            raw_content: String::new(),
            raw_original: String::new(),
            raw_dirty: false,
            raw_status: String::new(),
            raw_jump_offset: None,
            editing_enabled: true,
            config_missing: false,
            config_missing_path: String::new(),
            config_copy: None,
            creating_config: false,
            copying_config: false,
            edits: crate::edit::EditSession::new(),
            status_message: String::new(),
            error_message: String::new(),
            config_action_status: String::new(),
            default_apps: super::DefaultAppsState::default(),
        }
    }

    #[test]
    fn refresh_edit_state_offers_creation_only_for_missing_user_paths() {
        let home = crate::test_support::TempHome::new("config-missing-state");
        let mut state = keybind_state("");

        let root = home.path("umbriel/config.toml");
        state.config.root = root.clone();
        super::refresh_edit_state(&mut state);
        assert!(state.config_missing);
        assert!(!state.editing_enabled);
        assert_eq!(state.config_missing_path, super::shorten_path(&root));

        // Creating the file clears the first-run state without a restart.
        std::fs::create_dir_all(root.parent().unwrap()).unwrap();
        std::fs::write(&root, "# created\n").unwrap();
        super::refresh_edit_state(&mut state);
        assert!(!state.config_missing);
        assert!(state.config_missing_path.is_empty());
        assert!(state.editing_enabled);

        state.config.root =
            std::path::PathBuf::from("/usr/share/vespera-test-missing/umbriel/config.toml");
        super::refresh_edit_state(&mut state);
        assert!(!state.config_missing);
        assert!(state.config_missing_path.is_empty());
        assert!(!state.editing_enabled);
    }

    #[test]
    fn create_config_validation_message_names_the_target_and_location() {
        let home = crate::test_support::TempHome::new("config-create-message");
        let root = home.path("umbriel/config.toml");
        let diagnostics = vec![crate::umbriel::Diagnostic {
            severity: "error".to_string(),
            message: "bad option".to_string(),
            file: Some(root.display().to_string()),
            line: Some(2),
            column: Some(5),
        }];

        let message = super::create_config_validation_message(&diagnostics, &root);

        let path = super::shorten_path(&root);
        assert_eq!(
            message,
            format!("Could not create {path}: {path}:2:5: bad option (1 error)")
        );
    }

    #[test]
    fn create_config_refusal_reconciles_with_the_file_that_appeared() {
        static PLATFORM: std::sync::Once = std::sync::Once::new();
        PLATFORM.call_once(i_slint_backend_testing::init_no_event_loop);

        let home = crate::test_support::TempHome::new("config-create-refusal");
        let root = home.path("umbriel/config.toml");
        let binary = home.path("missing-umbriel");
        let app = super::App::new(Some(root.clone()), Some(binary), None, None, false);
        let ui = super::AppWindow::new().expect("AppWindow");
        app.attach(&ui);

        assert!(ui.get_config_missing());
        assert!(!ui.get_editing_enabled());
        assert!(
            app.inner.borrow().config.values.is_empty(),
            "the missing config starts from the empty model"
        );

        // The file appears after the card was rendered, as another tool would.
        std::fs::create_dir_all(root.parent().unwrap()).unwrap();
        let appeared = "[appearance]\ncorner_radius = 42\n";
        std::fs::write(&root, appeared).unwrap();

        app.create_config(&ui);

        assert!(
            !ui.get_config_missing(),
            "a refused creation must clear the first-run card once the file exists"
        );
        assert!(
            ui.get_config_missing_path().is_empty(),
            "the card path must clear with the card"
        );
        assert!(
            ui.get_editing_enabled(),
            "editing must turn on for the file that appeared"
        );
        let error = ui.get_error_message();
        assert!(
            error.contains("already exists") && error.contains("will not overwrite"),
            "the refusal must stay visible: {error:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&root).unwrap(),
            appeared,
            "a refused creation must never touch the file that appeared"
        );
        assert_eq!(
            app.inner
                .borrow()
                .config
                .value_at("appearance.corner_radius")
                .and_then(toml::Value::as_integer),
            Some(42),
            "the reconciled model must load the appeared file, not stay empty"
        );
    }

    #[test]
    fn pending_label_treats_restart_only_edits_as_save_to_write() {
        assert_eq!(
            super::pending_edit_label(true, false, 1, false),
            "Previewing 1 unsaved change"
        );
        assert_eq!(
            super::pending_edit_label(true, false, 2, false),
            "Previewing 2 unsaved changes"
        );
        assert_eq!(
            super::pending_edit_label(true, false, 1, true),
            "1 unsaved change · save to write"
        );
        assert_eq!(
            super::pending_edit_label(true, false, 2, true),
            "2 unsaved changes · save to write"
        );
        assert_eq!(
            super::pending_edit_label(false, true, 0, false),
            "Changes undone"
        );
        assert_eq!(super::pending_edit_label(false, false, 0, false), "");
    }

    fn row_keys(group: &crate::SettingGroup) -> Vec<String> {
        (0..group.rows.row_count())
            .filter_map(|index| group.rows.row_data(index))
            .map(|row| row.key.to_string())
            .collect()
    }

    fn find_row(group: &crate::SettingGroup, key: &str) -> crate::RowItem {
        (0..group.rows.row_count())
            .filter_map(|index| group.rows.row_data(index))
            .find(|row| row.key.as_str() == key)
            .expect("row exists")
    }

    fn default_badges(group: &crate::SettingGroup) -> usize {
        (0..group.rows.row_count())
            .filter_map(|index| group.rows.row_data(index))
            .filter(|row| row.is_default)
            .count()
    }

    fn action_arg(name: &str, required: bool, variadic: bool, choices: &[&str]) -> ActionArg {
        ActionArg {
            name: name.to_string(),
            required,
            variadic,
            raw: false,
            choices: choices.iter().map(|choice| choice.to_string()).collect(),
            flag: None,
        }
    }

    fn flagged_action_arg(name: &str, flag: &str) -> ActionArg {
        ActionArg {
            flag: Some(flag.to_string()),
            ..action_arg(name, false, false, &[])
        }
    }

    #[test]
    fn action_composer_defaults_choice_args_and_leaves_text_blank() {
        let args = [
            action_arg("value", true, false, &["left", "right"]),
            action_arg("output", false, false, &[]),
            action_arg("cmd", true, true, &[]),
        ];
        assert_eq!(
            super::default_action_arg_values(&args),
            vec!["left".to_string(), String::new(), String::new()]
        );
    }

    #[test]
    fn action_argument_placeholders_mark_variadic_required_and_optional() {
        assert_eq!(
            super::action_arg_placeholder(&action_arg("cmd", true, true, &[])),
            "<cmd...>"
        );
        assert_eq!(
            super::action_arg_placeholder(&action_arg("window-id", true, false, &[])),
            "<window-id>"
        );
        assert_eq!(
            super::action_arg_placeholder(&action_arg("output", false, false, &[])),
            "optional"
        );
    }

    #[test]
    fn action_argument_placeholders_include_flag_prefixes() {
        assert_eq!(
            super::action_arg_placeholder(&flagged_action_arg("output", "--output")),
            "--output <output>"
        );
        assert_eq!(
            super::action_arg_placeholder(&flagged_action_arg("window-id", "--window")),
            "--window <window-id>"
        );
    }

    #[test]
    fn action_composer_hint_tracks_missing_required_arguments() {
        let missing = super::ActionComposer {
            name: "spawn".to_string(),
            usage: "spawn <cmd...>".to_string(),
            args: vec![action_arg("cmd", true, true, &[])],
            values: vec![String::new()],
            name_mode: vec![false],
            presets: vec![Vec::new()],
            custom: vec![false],
            previous_text: String::new(),
        };
        assert_eq!(
            super::composer_hint(&missing),
            "Fill the required arguments marked * before applying."
        );
        assert_eq!(
            super::composer_hint(&super::ActionComposer {
                values: vec!["kitty".to_string()],
                ..missing
            }),
            "Will use: spawn kitty"
        );

        let optional = super::ActionComposer {
            name: "screencast-set-output".to_string(),
            usage: "screencast-set-output [<output>]".to_string(),
            args: vec![action_arg("output", false, false, &[])],
            values: vec![String::new()],
            name_mode: vec![false],
            presets: vec![Vec::new()],
            custom: vec![false],
            previous_text: String::new(),
        };
        assert_eq!(
            super::composer_hint(&optional),
            "Will use: screencast-set-output"
        );

        let flagged = super::ActionComposer {
            name: "workspace-switch".to_string(),
            usage: "workspace-switch <workspace> [--output <output>]".to_string(),
            args: vec![
                action_arg("workspace", true, false, &[]),
                flagged_action_arg("output", "--output"),
            ],
            values: vec!["code".to_string(), "DP-1".to_string()],
            name_mode: vec![false, false],
            presets: vec![Vec::new(), Vec::new()],
            custom: vec![false, false],
            previous_text: String::new(),
        };
        assert_eq!(
            super::composer_hint(&flagged),
            "Will use: workspace-switch code --output DP-1"
        );
    }

    #[test]
    fn action_prefill_uses_existing_values_and_detects_custom_text() {
        let args = [
            action_arg("workspace", true, false, &[]),
            flagged_action_arg("output", "--output"),
        ];
        let presets = vec![
            vec!["code".to_string(), "web".to_string()],
            vec!["DP-1".to_string(), "HDMI-A-1".to_string()],
        ];
        assert_eq!(
            super::prefill_action_values(
                &args,
                &presets,
                Some("workspace-switch web --output HDMI-A-1"),
                "workspace-switch",
            ),
            (
                vec!["web".to_string(), "HDMI-A-1".to_string()],
                vec![false, false],
                vec![false, false]
            )
        );
        assert_eq!(
            super::prefill_action_values(
                &args,
                &presets,
                Some("workspace-switch \"My web\" --output eDP-9"),
                "workspace-switch",
            ),
            (
                vec!["My web".to_string(), "eDP-9".to_string()],
                vec![true, true],
                vec![false, false]
            )
        );
        assert_eq!(
            super::prefill_action_values(&args, &presets, None, "workspace-switch"),
            (
                vec![String::new(), String::new()],
                vec![false, false],
                vec![false, false]
            )
        );
    }

    #[test]
    fn action_prefill_copies_named_workspace_modes() {
        let args = [
            action_arg("workspace", true, false, &[]),
            flagged_action_arg("output", "--output"),
        ];
        let presets = vec![
            vec!["2".to_string(), "code".to_string()],
            vec!["DP-1".to_string()],
        ];
        assert_eq!(
            super::prefill_action_values(
                &args,
                &presets,
                Some("workspace-switch --name 2 --output DP-1"),
                "workspace-switch",
            ),
            (
                vec!["2".to_string(), "DP-1".to_string()],
                vec![false, false],
                vec![true, false]
            )
        );
        assert_eq!(
            super::prefill_action_values(
                &args,
                &presets,
                Some("workspace-switch 2 --output DP-1"),
                "workspace-switch",
            ),
            (
                vec!["2".to_string(), "DP-1".to_string()],
                vec![false, false],
                vec![false, false]
            )
        );
    }

    #[test]
    fn workspace_name_mode_enables_only_for_named_numeric_live_workspaces() {
        let workspace = action_arg("workspace", true, false, &[]);
        let output = action_arg("output", false, false, &[]);
        let workspaces = [
            WorkspaceInfo {
                name: "2".to_string(),
                named: true,
                ..Default::default()
            },
            WorkspaceInfo {
                name: "2a".to_string(),
                named: true,
                ..Default::default()
            },
            WorkspaceInfo {
                name: "3".to_string(),
                named: false,
                ..Default::default()
            },
        ];
        assert!(super::action_arg_name_mode(&workspace, "2", &workspaces));
        assert!(!super::action_arg_name_mode(&workspace, "3", &workspaces));
        assert!(!super::action_arg_name_mode(&workspace, "2a", &workspaces));
        assert!(!super::action_arg_name_mode(&workspace, "02", &workspaces));
        assert!(!super::action_arg_name_mode(&workspace, "", &workspaces));
        assert!(!super::action_arg_name_mode(&output, "2", &workspaces));
    }

    #[test]
    fn toggle_name_mode_flips_only_the_selected_slot() {
        let mut modes = vec![false, true];
        super::toggle_name_mode(&mut modes, 0);
        assert_eq!(modes, vec![true, true]);
        super::toggle_name_mode(&mut modes, 1);
        assert_eq!(modes, vec![true, false]);
        super::toggle_name_mode(&mut modes, 9);
        assert_eq!(modes, vec![true, false]);
    }

    #[test]
    fn action_prefill_falls_back_to_choices_and_defaults() {
        let args = [action_arg("value", true, false, &["left", "right"])];
        assert_eq!(
            super::prefill_action_values(
                &args,
                &[vec!["left".to_string(), "right".to_string()]],
                Some("window-move right"),
                "window-move",
            ),
            (vec!["right".to_string()], vec![false], vec![false])
        );
        assert_eq!(
            super::prefill_action_values(
                &args,
                &[vec!["left".to_string(), "right".to_string()]],
                Some("window-move elsewhere"),
                "window-move",
            ),
            (vec!["left".to_string()], vec![false], vec![false])
        );
        assert_eq!(
            super::prefill_action_values(
                &args,
                &[vec!["left".to_string(), "right".to_string()]],
                Some("other-action left"),
                "window-move",
            ),
            (vec!["left".to_string()], vec![false], vec![false])
        );
    }

    #[test]
    fn action_prefill_marks_raw_tails_as_custom() {
        let args = [ActionArg {
            name: "value".to_string(),
            required: true,
            raw: true,
            choices: vec![
                "scrolling".to_string(),
                "dwindle".to_string(),
                "master".to_string(),
                "stacking".to_string(),
                "toggle".to_string(),
            ],
            ..Default::default()
        }];
        let presets = vec![args[0].choices.clone()];
        assert_eq!(
            super::prefill_action_values(
                &args,
                &presets,
                Some("layout-set toggle scrolling master"),
                "layout-set",
            ),
            (
                vec!["toggle scrolling master".to_string()],
                vec![true],
                vec![false]
            )
        );
        assert_eq!(
            super::prefill_action_values(&args, &presets, Some("layout-set master"), "layout-set",),
            (vec!["master".to_string()], vec![false], vec![false])
        );
        assert_eq!(
            super::prefill_action_values(&args, &presets, Some("layout-set"), "layout-set"),
            (vec!["scrolling".to_string()], vec![false], vec![false])
        );
    }

    #[test]
    fn custom_argument_placeholders_describe_the_documented_range() {
        assert_eq!(
            super::custom_arg_placeholder(&action_arg("delta", true, false, &[])),
            "-0.9 to 0.9, non-zero"
        );
        assert_eq!(
            super::custom_arg_placeholder(&action_arg("fraction", true, false, &[])),
            "0.1 to 4.0"
        );
        assert_eq!(
            super::custom_arg_placeholder(&action_arg("index", true, false, &[])),
            "1-based, or negative from the last"
        );
        assert_eq!(
            super::custom_arg_placeholder(&action_arg("nits", true, false, &[])),
            "80 to 1000"
        );
        assert_eq!(
            super::custom_arg_placeholder(&action_arg("delta-x", true, false, &[])),
            "logical pixels"
        );
        assert_eq!(
            super::custom_arg_placeholder(&action_arg("window-id", true, false, &[])),
            "<window-id>"
        );
    }

    #[test]
    fn composer_submission_reports_missing_required_arguments() {
        let mut composer = super::ActionComposer {
            name: "spawn".to_string(),
            usage: "spawn <cmd...>".to_string(),
            args: vec![action_arg("cmd", true, true, &[])],
            values: vec![String::new()],
            name_mode: vec![false],
            presets: vec![Vec::new()],
            custom: vec![false],
            previous_text: String::new(),
        };
        assert_eq!(
            super::composer_submission(&composer),
            ("spawn".to_string(), true)
        );
        composer.values = vec!["kitty -e htop".to_string()];
        assert_eq!(
            super::composer_submission(&composer),
            ("spawn kitty -e htop".to_string(), false)
        );
    }

    #[test]
    fn diagnostic_line_offsets_are_byte_based() {
        let text = "one\ntwo\nthree\n";
        assert_eq!(super::byte_offset_for_line(text, 0), 0);
        assert_eq!(super::byte_offset_for_line(text, 1), 0);
        assert_eq!(super::byte_offset_for_line(text, 2), 4);
        assert_eq!(super::byte_offset_for_line(text, 3), 8);
    }

    #[test]
    fn recorder_maps_modifiers_and_special_keys() {
        assert_eq!(
            super::chord_from_event("e", false, false, false, true),
            super::ChordResult::Chord("Mod+E".to_string())
        );
        assert_eq!(
            super::chord_from_event("\u{F708}", false, true, true, false),
            super::ChordResult::Chord("Ctrl+Shift+F5".to_string())
        );
        assert_eq!(
            super::chord_from_event("\u{0010}", false, false, true, false),
            super::ChordResult::Modifier
        );
        assert_eq!(
            super::chord_from_event("\u{0005}", false, true, false, false),
            super::ChordResult::Chord("Ctrl+E".to_string())
        );
        assert_eq!(
            super::chord_from_event("\u{001b}", false, false, false, false),
            super::ChordResult::Cancel
        );
    }

    #[test]
    fn autostart_command_uses_app_id_without_a_pid() {
        let window = crate::umbriel::WindowInfo {
            app_id: "firefox".to_string(),
            pid: 0,
            ..Default::default()
        };
        assert_eq!(super::autostart_command(&window), "firefox");
        assert_eq!(super::shell_quote("/usr/bin/firefox"), "/usr/bin/firefox");
        assert_eq!(super::shell_quote("/opt/My App/app"), "'/opt/My App/app'");
    }

    #[test]
    fn parse_flatpak_info_reads_the_application_name() {
        let info = "[Application]\nname=com.discordapp.Discord\nruntime=org.freedesktop.Platform/x86_64/24.08\n";
        assert_eq!(
            super::parse_flatpak_info(info),
            Some("com.discordapp.Discord".to_string())
        );
        // The value is trimmed, and an underscore in a component is allowed.
        let spaced = "[Application]\nname=  app.zen_browser.zen  \n";
        assert_eq!(
            super::parse_flatpak_info(spaced),
            Some("app.zen_browser.zen".to_string())
        );
    }

    #[test]
    fn parse_flatpak_info_requires_the_application_section() {
        // No `[Application]` section at all.
        assert_eq!(
            super::parse_flatpak_info("[Instance]\ninstance-id=abc\n"),
            None
        );
        // `name` outside the application section is not the app ID.
        assert_eq!(
            super::parse_flatpak_info("[Instance]\nname=com.discordapp.Discord\n"),
            None
        );
        // The application section has no `name` key.
        assert_eq!(
            super::parse_flatpak_info("[Application]\nruntime=org.freedesktop.Platform\n"),
            None
        );
        // An empty or whitespace-only value is not a name.
        assert_eq!(super::parse_flatpak_info("[Application]\nname=\n"), None);
        assert_eq!(super::parse_flatpak_info("[Application]\nname=   \n"), None);
    }

    #[test]
    fn parse_flatpak_info_rejects_unsafe_app_ids() {
        for name in [
            "--user",
            "foo;bar",
            "../../x",
            "foo bar",
            "",
            "firefox",
            ".com.discordapp.Discord",
            "com..discordapp.Discord",
            "com.discordapp.Discord.",
        ] {
            let info = format!("[Application]\nname={name}\n");
            assert_eq!(
                super::parse_flatpak_info(&info),
                None,
                "unsafe Flatpak app id {name:?} must be rejected"
            );
        }
        // IDs are at most 255 bytes; this one is 256.
        let oversized = format!(
            "[Application]\nname={}.{}\n",
            "a".repeat(127),
            "b".repeat(128)
        );
        assert_eq!(super::parse_flatpak_info(&oversized), None);
    }

    #[test]
    fn autostart_command_for_uses_the_window_app_id_for_native_apps() {
        // The bare app ID reported by `umbriel windows` is the launch command;
        // no `/proc/<pid>/exe` lookup and no desktop `Exec` resolution.
        assert_eq!(
            super::autostart_command_for("dev.noctalia.luciole", None),
            "dev.noctalia.luciole"
        );
        assert_eq!(
            super::autostart_command_for("dev.vespera.Vespera", None),
            "dev.vespera.Vespera"
        );
        assert_eq!(super::autostart_command_for("steam", None), "steam");
    }

    #[test]
    fn autostart_command_for_prefers_the_flatpak_id_over_the_window_app_id() {
        // The window app ID can differ from the Flatpak ID (Spotify's window is
        // `spotify`), and only `flatpak run <id>` is launchable on the host.
        assert_eq!(
            super::autostart_command_for("spotify", Some("com.spotify.Client")),
            "flatpak run com.spotify.Client"
        );
        assert_eq!(
            super::autostart_command_for("com.discordapp.Discord", Some("com.discordapp.Discord")),
            "flatpak run com.discordapp.Discord"
        );
    }

    #[test]
    fn autostart_command_for_falls_back_to_the_app_id() {
        assert_eq!(super::autostart_command_for("firefox", None), "firefox");
    }

    #[test]
    fn autostart_command_for_quotes_an_unsafe_app_id() {
        assert_eq!(
            super::autostart_command_for("firefox; touch /tmp/x", None),
            "'firefox; touch /tmp/x'"
        );
    }

    #[test]
    fn autostart_command_for_rejects_an_empty_app_id() {
        assert_eq!(super::autostart_command_for("", None), "");
        assert_eq!(super::autostart_command_for("", Some("")), "");
    }

    /// A throwaway `/proc`-shaped tree: `<root>/<pid>/root/.flatpak-info` and
    /// `<root>/<pid>/exe`. Removed on drop, so a failed assertion leaves no
    /// fixture behind, and every test gets its own root.
    struct ProcFixture {
        root: std::path::PathBuf,
    }

    impl ProcFixture {
        fn new(test: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "vespera-proc-fixture-{}-{test}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            // Canonicalize so the exe symlink target and the expected host
            // path stay identical even when the system temp dir is a link.
            let root = std::fs::canonicalize(root).unwrap();
            Self { root }
        }

        fn root(&self) -> &std::path::Path {
            &self.root
        }

        /// Creates and returns `<root>/<pid>/root`.
        fn process_root(&self, pid: u32) -> std::path::PathBuf {
            let dir = self.root.join(pid.to_string()).join("root");
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }

        fn write_flatpak_info(&self, pid: u32, text: &str) {
            let path = self.process_root(pid).join(".flatpak-info");
            std::fs::write(path, text).unwrap();
        }

        /// Creates `<root>/<pid>/exe` as an absolute symlink to `target`.
        fn link_exe(&self, pid: u32, target: &std::path::Path) {
            let dir = self.root.join(pid.to_string());
            std::fs::create_dir_all(&dir).unwrap();
            std::os::unix::fs::symlink(target, dir.join("exe")).unwrap();
        }

        /// A regular file that exists on the host, for the exe symlink target.
        fn host_file(&self) -> std::path::PathBuf {
            let path = self.root.join("host-executable");
            std::fs::write(&path, "").unwrap();
            path
        }
    }

    impl Drop for ProcFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn autostart_command_at_prefers_a_fixture_flatpak_identity_over_the_fixture_exe() {
        // End-to-end regression: the wrapper reads the Flatpak identity from
        // the proc root and ignores the fixture exe.
        let fixture = ProcFixture::new("flatpak-identity");
        fixture.write_flatpak_info(4242, "[Application]\nname=com.discordapp.Discord\n");
        let host_file = fixture.host_file();
        fixture.link_exe(4242, &host_file);
        let window = crate::umbriel::WindowInfo {
            app_id: "com.discordapp.Discord".to_string(),
            pid: 4242,
            ..Default::default()
        };
        assert_eq!(
            super::autostart_command_at(fixture.root(), &window),
            "flatpak run com.discordapp.Discord"
        );
    }

    #[test]
    fn autostart_command_at_uses_the_window_app_id_for_native_apps() {
        // The fixture `/proc/<pid>/exe` points at a real host file; the native
        // path must ignore it and use the app ID reported by `umbriel windows`.
        let fixture = ProcFixture::new("native-app-id");
        let host_file = fixture.host_file();
        fixture.link_exe(4242, &host_file);
        let window = crate::umbriel::WindowInfo {
            app_id: "dev.noctalia.luciole".to_string(),
            pid: 4242,
            ..Default::default()
        };
        assert_eq!(
            super::autostart_command_at(fixture.root(), &window),
            "dev.noctalia.luciole"
        );
    }

    #[test]
    fn flatpak_app_id_at_reads_the_application_name() {
        let fixture = ProcFixture::new("reads-name");
        fixture.write_flatpak_info(
            4242,
            "[Application]\nname=com.discordapp.Discord\nruntime=org.freedesktop.Platform\n",
        );
        assert_eq!(
            super::flatpak_app_id_at(fixture.root(), 4242),
            Some("com.discordapp.Discord".to_string())
        );
    }

    #[test]
    fn flatpak_app_id_at_rejects_a_missing_file_and_a_directory() {
        let fixture = ProcFixture::new("missing-and-directory");
        // No pid tree at all: the `.flatpak-info` path is absent.
        assert_eq!(super::flatpak_app_id_at(fixture.root(), 4242), None);
        // `.flatpak-info` exists but is a directory, not a regular file.
        let directory = fixture.process_root(4243).join(".flatpak-info");
        std::fs::create_dir(directory).unwrap();
        assert_eq!(super::flatpak_app_id_at(fixture.root(), 4243), None);
    }

    #[test]
    fn flatpak_app_id_at_rejects_a_symlinked_flatpak_info() {
        let fixture = ProcFixture::new("symlinked-info");
        let target = fixture.root().join("valid-flatpak-info");
        std::fs::write(&target, "[Application]\nname=com.discordapp.Discord\n").unwrap();
        let link = fixture.process_root(4242).join(".flatpak-info");
        std::os::unix::fs::symlink(&target, link).unwrap();
        assert_eq!(super::flatpak_app_id_at(fixture.root(), 4242), None);
    }

    #[test]
    fn flatpak_app_id_at_rejects_an_oversized_file() {
        let fixture = ProcFixture::new("oversized-info");
        // The first lines still parse as a valid identity, so only the 64 KiB
        // limit can reject this file.
        let oversized = format!(
            "[Application]\nname=com.discordapp.Discord\n{}",
            "x".repeat(64 * 1024)
        );
        assert!(oversized.len() > 64 * 1024);
        fixture.write_flatpak_info(4242, &oversized);
        assert_eq!(super::flatpak_app_id_at(fixture.root(), 4242), None);
    }

    #[test]
    fn merge_match_value_appends_without_duplicates() {
        let incoming = toml::Value::String("firefox".to_string());
        assert_eq!(
            super::merge_match_value(None, &incoming),
            toml::Value::String("firefox".to_string())
        );
        assert_eq!(
            super::merge_match_value(Some(&toml::Value::String("^kitty$".into())), &incoming),
            toml::Value::Array(vec![
                toml::Value::String("^kitty$".into()),
                toml::Value::String("firefox".into())
            ])
        );

        let existing = toml::Value::Array(vec![
            toml::Value::String("^kitty$".into()),
            toml::Value::String("firefox".into()),
        ]);
        assert_eq!(
            super::merge_match_value(Some(&existing), &incoming),
            existing
        );
    }

    #[test]
    fn window_rule_matching_uses_app_id_and_defaults() {
        let rule: toml::Value = toml::from_str("[match]\napp_id = \"^foo$\"\n").unwrap();
        let window = crate::umbriel::WindowInfo {
            app_id: "foo".to_string(),
            ..Default::default()
        };
        assert!(super::window_rule_matches(
            &rule,
            &window,
            &Default::default()
        ));
        let other = crate::umbriel::WindowInfo {
            app_id: "bar".to_string(),
            ..Default::default()
        };
        assert!(!super::window_rule_matches(
            &rule,
            &other,
            &Default::default()
        ));
    }

    #[test]
    fn window_rule_matching_covers_is_maximized_including_edges() {
        let maximized_rule: toml::Value = toml::from_str("[match]\nis_maximized = true\n").unwrap();
        let maximized = crate::umbriel::WindowInfo {
            maximized: true,
            ..Default::default()
        };
        // `maximized` is inclusive of maximize-to-edges per docs/user/ipc.md.
        let edges = crate::umbriel::WindowInfo {
            maximized: true,
            maximized_to_edges: true,
            ..Default::default()
        };
        let plain = crate::umbriel::WindowInfo::default();
        let workspace = super::WorkspaceRuleContext::default();
        assert!(super::window_rule_matches(
            &maximized_rule,
            &maximized,
            &workspace
        ));
        assert!(super::window_rule_matches(
            &maximized_rule,
            &edges,
            &workspace
        ));
        assert!(!super::window_rule_matches(
            &maximized_rule,
            &plain,
            &workspace
        ));

        let unmaximized_rule: toml::Value =
            toml::from_str("[match]\nis_maximized = false\n").unwrap();
        assert!(super::window_rule_matches(
            &unmaximized_rule,
            &plain,
            &workspace
        ));
        assert!(!super::window_rule_matches(
            &unmaximized_rule,
            &maximized,
            &workspace
        ));
        assert!(!super::window_rule_matches(
            &unmaximized_rule,
            &edges,
            &workspace
        ));

        let absent: toml::Value = toml::from_str("[match]\n").unwrap();
        assert!(super::window_rule_matches(&absent, &plain, &workspace));
        assert!(super::window_rule_matches(&absent, &maximized, &workspace));
    }

    fn rule_with_match(body: &str) -> toml::Value {
        toml::from_str(&format!("[match]\n{body}\n")).unwrap()
    }

    #[test]
    fn window_rule_matching_layout_requires_a_known_workspace() {
        let workspaces = [
            WorkspaceInfo {
                id: "DP-1:1".to_string(),
                layout: "scrolling".to_string(),
                ..Default::default()
            },
            WorkspaceInfo {
                id: "DP-1:2".to_string(),
                layout: "dwindle".to_string(),
                ..Default::default()
            },
        ];
        let window = |workspace: &str, floating: bool| crate::umbriel::WindowInfo {
            workspace: workspace.to_string(),
            floating,
            ..Default::default()
        };
        let tiled = window("DP-1:1", false);
        let context =
            super::WorkspaceRuleContext::new(&workspaces, std::slice::from_ref(&tiled), &[]);

        // `match.layout` is an enum: the value must name the layout exactly.
        let exact = rule_with_match(r#"layout = "scrolling""#);
        assert!(super::window_rule_matches(&exact, &tiled, &context));
        assert!(!super::window_rule_matches(
            &exact,
            &window("DP-1:2", false),
            &context
        ));

        let array = rule_with_match(r#"layout = ["dwindle", "scrolling"]"#);
        assert!(super::window_rule_matches(&array, &tiled, &context));
        assert!(super::window_rule_matches(
            &array,
            &window("DP-1:2", false),
            &context
        ));
        assert!(!super::window_rule_matches(
            &array,
            &window("DP-9:9", false),
            &context
        ));

        // A substring and a regex never match, and a floating window follows its
        // workspace's layout.
        let substring = rule_with_match(r#"layout = "scroll""#);
        assert!(!super::window_rule_matches(&substring, &tiled, &context));
        let anchored = rule_with_match(r#"layout = "^scrolling$""#);
        assert!(!super::window_rule_matches(&anchored, &tiled, &context));
        assert!(super::window_rule_matches(
            &exact,
            &window("DP-1:1", true),
            &context
        ));
        assert!(!super::window_rule_matches(
            &exact,
            &window("DP-1:2", false),
            &context
        ));

        // An empty array places no constraint, unlike a missing workspace.
        let empty = rule_with_match("layout = []");
        assert!(super::window_rule_matches(&empty, &tiled, &context));
        assert!(super::window_rule_matches(
            &empty,
            &window("", false),
            &context
        ));

        // A window without a workspace, or one the live list does not know, never matches.
        let unknown = super::WorkspaceRuleContext::new(&workspaces, &[], &[]);
        assert!(!super::window_rule_matches(
            &exact,
            &window("", false),
            &unknown
        ));
        assert!(!super::window_rule_matches(
            &exact,
            &window("DP-9:9", false),
            &unknown
        ));
        assert!(super::window_rule_matches(
            &empty,
            &window("", false),
            &unknown
        ));
        assert!(super::window_rule_matches(
            &rule_with_match(""),
            &window("DP-9:9", false),
            &unknown
        ));
    }

    #[test]
    fn window_rule_matching_is_alone_ignores_floating_windows() {
        let workspaces = [WorkspaceInfo {
            id: "DP-1:1".to_string(),
            layout: "dwindle".to_string(),
            ..Default::default()
        }];
        let window = |workspace: &str, floating: bool| crate::umbriel::WindowInfo {
            workspace: workspace.to_string(),
            floating,
            ..Default::default()
        };
        let tiled = window("DP-1:1", false);
        let floating = window("DP-1:1", true);
        let rule = rule_with_match("is_alone = true");
        let off = rule_with_match("is_alone = false");
        let context = |windows: &[crate::umbriel::WindowInfo]| {
            super::WorkspaceRuleContext::new(&workspaces, windows, &[])
        };

        // Floating peers do not stop a lone tiled window from being alone.
        let solo = context(std::slice::from_ref(&tiled));
        assert!(super::window_rule_matches(&rule, &tiled, &solo));
        let with_floating = context(&[tiled.clone(), floating.clone()]);
        assert!(super::window_rule_matches(&rule, &tiled, &with_floating));
        assert!(!super::window_rule_matches(
            &rule,
            &floating,
            &with_floating
        ));
        assert!(super::window_rule_matches(&off, &floating, &with_floating));

        // A tiled peer means the window is not alone.
        let pair = context(&[tiled.clone(), window("DP-1:1", false)]);
        assert!(!super::window_rule_matches(&rule, &tiled, &pair));
        assert!(super::window_rule_matches(&off, &tiled, &pair));

        // A pinned window floats above the workspace: it is neither alone nor company.
        let pinned = crate::umbriel::WindowInfo {
            workspace: "DP-1:1".to_string(),
            pinned: true,
            ..Default::default()
        };
        let with_pinned = context(&[tiled.clone(), pinned.clone()]);
        assert!(super::window_rule_matches(&rule, &tiled, &with_pinned));
        assert!(!super::window_rule_matches(&rule, &pinned, &with_pinned));

        // A window without a workspace is not alone.
        let homeless = window("", false);
        let empty = context(std::slice::from_ref(&homeless));
        assert!(!super::window_rule_matches(&rule, &homeless, &empty));
    }

    #[test]
    fn window_rule_matching_is_alone_in_scrolling_columns() {
        let workspaces = [WorkspaceInfo {
            id: "DP-1:1".to_string(),
            layout: "scrolling".to_string(),
            ..Default::default()
        }];
        let window = |column: i64| crate::umbriel::WindowInfo {
            workspace: "DP-1:1".to_string(),
            column,
            ..Default::default()
        };
        let rule = rule_with_match("is_alone = true");
        let context = |windows: &[crate::umbriel::WindowInfo]| {
            super::WorkspaceRuleContext::new(&workspaces, windows, &[])
        };

        // Every window in the only scrolling column is alone together.
        let first = window(0);
        let second = window(0);
        let one_column = context(&[first.clone(), second.clone()]);
        assert!(super::window_rule_matches(&rule, &first, &one_column));
        assert!(super::window_rule_matches(&rule, &second, &one_column));

        // Two occupied columns mean neither window is alone.
        let split = [window(0), window(1)];
        let two_columns = context(&split);
        assert!(!super::window_rule_matches(&rule, &split[0], &two_columns));
        assert!(!super::window_rule_matches(&rule, &split[1], &two_columns));

        // An unreported column cannot be placed in the sole column.
        let unreported = [window(-1), window(0)];
        let mixed = context(&unreported);
        assert!(!super::window_rule_matches(&rule, &unreported[0], &mixed));
        assert!(!super::window_rule_matches(&rule, &unreported[1], &mixed));

        // A lone tiled window is alone even when the listing omits its column.
        let solo = [window(-1)];
        let alone = context(&solo);
        assert!(super::window_rule_matches(&rule, &solo[0], &alone));

        // A floating window occupies no column.
        let with_floating = [
            window(0),
            crate::umbriel::WindowInfo {
                workspace: "DP-1:1".to_string(),
                floating: true,
                column: 1,
                ..Default::default()
            },
        ];
        let single = context(&with_floating);
        assert!(super::window_rule_matches(
            &rule,
            &with_floating[0],
            &single
        ));
    }

    #[test]
    fn window_rule_matching_is_only_window_counts_floating_windows() {
        let workspaces = [WorkspaceInfo {
            id: "DP-1:1".to_string(),
            ..Default::default()
        }];
        let window = |workspace: &str, floating: bool| crate::umbriel::WindowInfo {
            workspace: workspace.to_string(),
            floating,
            ..Default::default()
        };
        let tiled = window("DP-1:1", false);
        let floating = window("DP-1:1", true);
        let rule = rule_with_match("is_only_window = true");
        let off = rule_with_match("is_only_window = false");
        let context = |windows: &[crate::umbriel::WindowInfo]| {
            super::WorkspaceRuleContext::new(&workspaces, windows, &[])
        };

        let solo = context(std::slice::from_ref(&tiled));
        assert!(super::window_rule_matches(&rule, &tiled, &solo));

        // A floating peer still means the workspace holds two windows.
        let with_floating = context(&[tiled.clone(), floating.clone()]);
        assert!(!super::window_rule_matches(&rule, &tiled, &with_floating));
        assert!(!super::window_rule_matches(
            &rule,
            &floating,
            &with_floating
        ));
        assert!(super::window_rule_matches(&off, &tiled, &with_floating));
        assert!(super::window_rule_matches(&off, &floating, &with_floating));

        // A lone floating window is the only window on its workspace.
        let only_floating = context(std::slice::from_ref(&floating));
        assert!(super::window_rule_matches(&rule, &floating, &only_floating));
        assert!(!super::window_rule_matches(&off, &floating, &only_floating));

        // A window without a workspace is not the only window of anything.
        let homeless = window("", false);
        let empty = context(std::slice::from_ref(&homeless));
        assert!(!super::window_rule_matches(&rule, &homeless, &empty));
        assert!(super::window_rule_matches(&off, &homeless, &empty));
    }

    #[test]
    fn window_rule_matching_is_only_window_ignores_pinned_and_scratchpad_windows() {
        let workspaces = [WorkspaceInfo {
            id: "DP-1:1".to_string(),
            ..Default::default()
        }];
        let window = || crate::umbriel::WindowInfo {
            workspace: "DP-1:1".to_string(),
            ..Default::default()
        };
        let tiled = window();
        let pinned = crate::umbriel::WindowInfo {
            pinned: true,
            ..window()
        };
        let scratchpad = crate::umbriel::WindowInfo {
            scratchpad: "notes".to_string(),
            ..window()
        };
        let rule = rule_with_match("is_only_window = true");
        let off = rule_with_match("is_only_window = false");
        let context = |windows: &[crate::umbriel::WindowInfo]| {
            super::WorkspaceRuleContext::new(&workspaces, windows, &[])
        };

        // A pinned peer does not suppress the only window.
        let with_pinned = context(&[tiled.clone(), pinned.clone()]);
        assert!(super::window_rule_matches(&rule, &tiled, &with_pinned));
        assert!(!super::window_rule_matches(&rule, &pinned, &with_pinned));
        assert!(super::window_rule_matches(&off, &pinned, &with_pinned));

        // A lone pinned window is not the only window of its workspace.
        let only_pinned = context(std::slice::from_ref(&pinned));
        assert!(!super::window_rule_matches(&rule, &pinned, &only_pinned));

        // A scratchpad window has left the workspace, so it does not count.
        let with_scratchpad = context(&[tiled.clone(), scratchpad.clone()]);
        assert!(super::window_rule_matches(&rule, &tiled, &with_scratchpad));
        assert!(!super::window_rule_matches(
            &rule,
            &scratchpad,
            &with_scratchpad
        ));
    }

    #[test]
    fn window_rule_matching_is_only_window_counts_minimized_floating_windows() {
        let workspaces = [WorkspaceInfo {
            id: "DP-1:1".to_string(),
            ..Default::default()
        }];
        let window = || crate::umbriel::WindowInfo {
            workspace: "DP-1:1".to_string(),
            ..Default::default()
        };
        let tiled = window();
        // Only floating windows can minimize, and minimization keeps them mapped.
        let minimized = crate::umbriel::WindowInfo {
            minimized: true,
            floating: true,
            ..window()
        };
        let rule = rule_with_match("is_only_window = true");
        let off = rule_with_match("is_only_window = false");
        let context = |windows: &[crate::umbriel::WindowInfo]| {
            super::WorkspaceRuleContext::new(&workspaces, windows, &[])
        };

        // A minimized floater is still company, so it suppresses the only window.
        let with_minimized = context(&[tiled.clone(), minimized.clone()]);
        assert!(!super::window_rule_matches(&rule, &tiled, &with_minimized));
        assert!(!super::window_rule_matches(
            &rule,
            &minimized,
            &with_minimized
        ));
        assert!(super::window_rule_matches(&off, &tiled, &with_minimized));
        assert!(super::window_rule_matches(
            &off,
            &minimized,
            &with_minimized
        ));

        // A lone minimized float is the only window on its workspace.
        let only_minimized = context(std::slice::from_ref(&minimized));
        assert!(super::window_rule_matches(
            &rule,
            &minimized,
            &only_minimized
        ));
        assert!(!super::window_rule_matches(
            &off,
            &minimized,
            &only_minimized
        ));
    }

    #[test]
    fn window_rule_matching_honors_output_selector() {
        let window = |output: &str| crate::umbriel::WindowInfo {
            output: output.to_string(),
            ..Default::default()
        };
        let on_hdmi = window("HDMI-A-1");
        let context = super::WorkspaceRuleContext::default();

        let single = rule_with_match(r#"output = "HDMI""#);
        assert!(super::window_rule_matches(&single, &on_hdmi, &context));
        assert!(!super::window_rule_matches(
            &single,
            &window("DP-1"),
            &context
        ));

        let array = rule_with_match(r#"output = ["DP-1", "HDMI-A-1"]"#);
        assert!(super::window_rule_matches(&array, &on_hdmi, &context));
        assert!(!super::window_rule_matches(
            &array,
            &window("DP-2"),
            &context
        ));

        // A window without an output never matches a configured selector.
        assert!(!super::window_rule_matches(&single, &window(""), &context));
        // An empty array places no constraint.
        assert!(super::window_rule_matches(
            &rule_with_match("output = []"),
            &window(""),
            &context
        ));
        assert!(super::window_rule_matches(
            &rule_with_match(""),
            &window(""),
            &context
        ));
    }

    #[test]
    fn window_rule_matching_output_selector_searches_the_monitor_descriptor() {
        let outputs = [crate::umbriel::OutputInfo {
            name: "HDMI-A-1".to_string(),
            make: "ASUSTek COMPUTER INC".to_string(),
            model: "VG30VQL1A".to_string(),
            serial: "MBLMDW017927".to_string(),
            config_name: Some("ASUSTek COMPUTER INC VG30VQL1A MBLMDW017927".to_string()),
            modes: Vec::new(),
        }];
        let hdmi = crate::umbriel::WindowInfo {
            output: "HDMI-A-1".to_string(),
            ..Default::default()
        };
        let context = super::WorkspaceRuleContext::new(&[], &[], &outputs);

        // The connector still matches.
        let connector = rule_with_match(r#"output = "HDMI""#);
        assert!(super::window_rule_matches(&connector, &hdmi, &context));

        // The model alone matches inside the `<make> <model> <serial>` descriptor.
        for pattern in ["VG30VQL1A", "^ASUSTek", "MBLMDW", "VG30VQL1A MBLMDW"] {
            let descriptor = rule_with_match(&format!("output = {pattern:?}"));
            assert!(
                super::window_rule_matches(&descriptor, &hdmi, &context),
                "{pattern}"
            );
        }
        // An array matches any element, across connector and descriptor.
        let array = rule_with_match(r#"output = ["DP-9", "VG30VQL1A"]"#);
        assert!(super::window_rule_matches(&array, &hdmi, &context));
        // Neither name matches an unrelated panel.
        let other = rule_with_match(r#"output = "DELL U2720Q""#);
        assert!(!super::window_rule_matches(&other, &hdmi, &context));

        // A display with no EDID identity fields answers only to its connector.
        let plain = [crate::umbriel::OutputInfo {
            name: "DP-2".to_string(),
            ..Default::default()
        }];
        let dp = crate::umbriel::WindowInfo {
            output: "DP-2".to_string(),
            ..Default::default()
        };
        let plain_context = super::WorkspaceRuleContext::new(&[], &[], &plain);
        assert!(super::window_rule_matches(
            &rule_with_match(r#"output = "DP-2""#),
            &dp,
            &plain_context
        ));
        for pattern in ["Unknown Unknown Unknown", "Unknown"] {
            assert!(
                !super::window_rule_matches(
                    &rule_with_match(&format!("output = {pattern:?}")),
                    &dp,
                    &plain_context
                ),
                "{pattern}"
            );
        }

        // A window without an output never matches a configured selector.
        let homeless = crate::umbriel::WindowInfo::default();
        for pattern in [r#"output = "HDMI""#, r#"output = "VG30""#] {
            assert!(!super::window_rule_matches(
                &rule_with_match(pattern),
                &homeless,
                &context
            ));
        }
    }

    #[test]
    fn partial_edid_identity_still_produces_a_descriptor() {
        let panel = crate::umbriel::OutputInfo {
            name: "eDP-1".to_string(),
            make: "AU Optronics".to_string(),
            model: "0x6693".to_string(),
            serial: String::new(),
            config_name: None,
            modes: Vec::new(),
        };
        // Missing fields render as `Unknown`, matching Umbriel's identity helper.
        assert_eq!(
            super::output_descriptor(&panel),
            Some("AU Optronics 0x6693 Unknown".to_string())
        );
        // The JSON descriptor wins when Umbriel supplies one.
        let reported = crate::umbriel::OutputInfo {
            config_name: Some("AU Optronics 0x6693 Unknown".to_string()),
            ..panel.clone()
        };
        assert_eq!(
            super::output_descriptor(&reported),
            Some("AU Optronics 0x6693 Unknown".to_string())
        );

        let outputs = [panel.clone()];
        let window = crate::umbriel::WindowInfo {
            output: "eDP-1".to_string(),
            ..Default::default()
        };
        let context = super::WorkspaceRuleContext::new(&[], &[], &outputs);
        // A laptop panel identified only by make and model matches by make and by
        // the full descriptor.
        for pattern in [
            r#"output = "AU Optronics""#,
            r#"output = "^AU Optronics 0x6693 Unknown$""#,
        ] {
            assert!(
                super::window_rule_matches(&rule_with_match(pattern), &window, &context),
                "{pattern}"
            );
        }

        // No identity field at all stays connector-only, never a descriptor.
        let plain = crate::umbriel::OutputInfo {
            name: "DP-2".to_string(),
            ..Default::default()
        };
        assert_eq!(super::output_descriptor(&plain), None);
        assert_eq!(
            super::output_descriptor(&crate::umbriel::OutputInfo {
                config_name: Some("Unknown Unknown Unknown".to_string()),
                ..plain
            }),
            None
        );
    }

    #[test]
    fn empty_array_selectors_place_no_constraint() {
        let empty = toml::Value::Array(Vec::new());
        assert!(super::selector_matches(Some(&empty), "anything"));
        assert!(super::selector_matches(Some(&empty), ""));

        let window = crate::umbriel::WindowInfo {
            app_id: "firefox".to_string(),
            title: "Docs".to_string(),
            xdg_tag: "tag.1".to_string(),
            ..Default::default()
        };
        let context = super::WorkspaceRuleContext::default();
        let rule = rule_with_match("app_id = []\ntitle = []\nxdg_tag = []");
        assert!(super::window_rule_matches(&rule, &window, &context));

        let layer = crate::umbriel::LayerInfo {
            namespace: "wallpaper".to_string(),
            ..Default::default()
        };
        assert!(super::layer_rule_matches(
            &rule_with_match("namespace = []"),
            &layer
        ));
    }

    #[test]
    fn window_rule_matching_keeps_existing_selectors_unconstrained_by_workspace() {
        let window = crate::umbriel::WindowInfo {
            app_id: "firefox".to_string(),
            title: "Docs".to_string(),
            xdg_tag: "tag.1".to_string(),
            content_type: "video".to_string(),
            floating: true,
            focused: true,
            pinned: true,
            parent: "parent".to_string(),
            scratchpad: "notes".to_string(),
            maximized: true,
            maximized_to_edges: true,
            ..Default::default()
        };
        let rule = rule_with_match(
            r#"app_id = "fire"
title = "^Docs$"
xdg_tag = "tag"
content_type = "video"
is_floating = true
is_focused = true
is_pinned = true
is_dialog = true
is_scratchpad = true
is_maximized = true
is_maximized_to_edges = true"#,
        );
        let context = super::WorkspaceRuleContext::default();
        assert!(super::window_rule_matches(&rule, &window, &context));
        assert!(!super::window_rule_matches(
            &rule_with_match(r#"app_id = "^kitty$""#),
            &window,
            &context
        ));
        assert!(!super::window_rule_matches(
            &rule_with_match("is_floating = false"),
            &window,
            &context
        ));
        // Absent layout, is_alone, and is_only_window stay unconstrained.
        assert!(super::window_rule_matches(
            &rule_with_match(r#"app_id = "firefox""#),
            &window,
            &context
        ));
    }

    #[test]
    fn window_rule_match_note_flags_unevaluated_selectors() {
        assert_eq!(
            super::unevaluated_window_selector_note(&rule_with_match("")),
            None
        );
        assert_eq!(
            super::unevaluated_window_selector_note(&rule_with_match("is_cast_target = true")),
            Some("cast-target selector is not evaluated".to_string())
        );
        assert_eq!(
            super::unevaluated_window_selector_note(&rule_with_match("at_startup = false")),
            Some("startup selector is not evaluated".to_string())
        );
        assert_eq!(
            super::unevaluated_window_selector_note(&rule_with_match(
                "is_cast_target = true\nat_startup = true"
            )),
            Some("cast-target and startup selectors are not evaluated".to_string())
        );
    }

    #[test]
    fn layer_rule_match_note_flags_unevaluated_startup_selector() {
        assert_eq!(
            super::unevaluated_layer_selector_note(&rule_with_match("")),
            None
        );
        assert_eq!(
            super::unevaluated_layer_selector_note(&rule_with_match("at_startup = true")),
            Some("startup selector is not evaluated".to_string())
        );
        // Layer rules have no cast-target selector to flag.
        assert_eq!(
            super::unevaluated_layer_selector_note(&rule_with_match("is_cast_target = true")),
            None
        );
    }

    #[test]
    fn window_picker_fields_escape_regex_and_copy_state() {
        let window = crate::umbriel::WindowInfo {
            app_id: "app.zen_browser.zen".to_string(),
            title: "Docs (draft)".to_string(),
            workspace: "DP-2:1".to_string(),
            floating: true,
            maximized: true,
            parent: "parent-id".to_string(),
            content_type: "video".to_string(),
            xdg_tag: "tag.1".to_string(),
            ..Default::default()
        };
        let fields = super::window_match_fields(&window, true, true, true).unwrap();
        let value = |name: &str| {
            fields
                .iter()
                .find(|(suffix, _)| *suffix == name)
                .map(|(_, value)| value.clone())
        };
        assert_eq!(
            value("match.app_id"),
            Some(toml::Value::String("app\\.zen_browser\\.zen".to_string()))
        );
        assert_eq!(
            value("match.title"),
            Some(toml::Value::String("Docs \\(draft\\)".to_string()))
        );
        assert_eq!(value("match.is_floating"), Some(toml::Value::Boolean(true)));
        assert_eq!(
            value("match.is_maximized"),
            Some(toml::Value::Boolean(true))
        );
        assert_eq!(value("match.is_dialog"), Some(toml::Value::Boolean(true)));
        assert_eq!(
            value("match.content_type"),
            Some(toml::Value::String("video".to_string()))
        );
        assert_eq!(
            value("match.xdg_tag"),
            Some(toml::Value::String("tag\\.1".to_string()))
        );
        assert!(super::window_match_fields(&Default::default(), true, false, false).is_none());
    }

    #[test]
    fn mod_and_super_normalize_to_the_same_chord() {
        assert_eq!(
            normalize_chord("Mod+Return", "Super"),
            normalize_chord("Super+Return", "Super")
        );
        assert_eq!(
            normalize_chord("Shift+Mod+K", "Super"),
            normalize_chord("Mod+Shift+K", "Super")
        );
        assert_ne!(
            normalize_chord("Mod+Return", "Super"),
            normalize_chord("Mod+Return", "Alt")
        );
    }

    #[test]
    fn normalize_chord_strips_a_submap_layer_prefix() {
        assert_eq!(
            normalize_chord("submap[resize],Mod+K", "Super"),
            normalize_chord("submap[resize],Super+K", "Super")
        );
        assert_eq!(
            normalize_chord("submap[resize],Mod+K", "Super"),
            normalize_chord("Mod+K", "Super")
        );
        // Spacing around `submap[` is not a prefix, so it stays part of the chord.
        assert_ne!(
            normalize_chord("submap [ resize ] , Mod+K", "Super"),
            normalize_chord("Mod+K", "Super")
        );
        // A missing bracket is not a prefix, so the key stays part of the chord.
        assert_ne!(
            normalize_chord("submap[resize,Mod+K", "Super"),
            normalize_chord("Mod+K", "Super")
        );
        // A malformed prefix leaves a non-final token before the key, so the
        // chord is invalid instead of colliding with the bare key.
        assert_eq!(normalize_chord("submap[broken,Mod+M", "Super"), None);
        assert_ne!(
            normalize_chord("submap[broken,Mod+M", "Super"),
            normalize_chord("M", "Super")
        );
    }

    #[test]
    fn normalize_chord_is_case_insensitive_for_keys_and_modifiers() {
        // Umbriel parses keysyms with XKB_KEYSYM_CASE_INSENSITIVE and stores the
        // lowered keysym, so `K` and `k` are the same binding. Pin the exact
        // normalized forms: comparing two parser calls would also pass if the
        // parser silently invalidated every chord.
        assert_eq!(
            normalize_chord("Super+K", "Super").as_deref(),
            Some("super+k")
        );
        assert_eq!(
            normalize_chord("Super+k", "Super").as_deref(),
            Some("super+k")
        );
        assert_eq!(
            normalize_chord("Mod+K", "Super").as_deref(),
            Some("super+k")
        );
        assert_eq!(
            normalize_chord("Mod+k", "Super").as_deref(),
            Some("super+k")
        );
        // Wheel and mouse names are lowered upstream too.
        assert_eq!(
            normalize_chord("Super+WheelUp", "Super").as_deref(),
            Some("super+wheelup")
        );
        assert_eq!(
            normalize_chord("Super+wheelup", "Super").as_deref(),
            Some("super+wheelup")
        );
        // Modifier names are case-insensitive aliases.
        assert_eq!(
            normalize_chord("super+K", "Super").as_deref(),
            Some("super+k")
        );
        assert_eq!(
            normalize_chord("Super+K", "Super").as_deref(),
            Some("super+k")
        );
        assert_eq!(
            normalize_chord("SHIFT+MOD+K", "Super").as_deref(),
            Some("shift+super+k")
        );
        assert_eq!(
            normalize_chord("Mod+Shift+K", "Super").as_deref(),
            Some("shift+super+k")
        );
    }

    #[test]
    fn normalize_chord_accepts_umbriel_modifier_aliases_only() {
        // Umbriel accepts `super`, `logo`, and `win` for Super.
        assert_eq!(
            normalize_chord("Win+K", "Super"),
            normalize_chord("Super+K", "Super")
        );
        assert_eq!(
            normalize_chord("logo+K", "Super"),
            normalize_chord("Super+K", "Super")
        );
        assert_ne!(
            normalize_chord("Meta+K", "Super"),
            normalize_chord("Super+K", "Super")
        );
        // `meta` is not a modifier alias, and Umbriel rejects a non-modifier
        // before the final token, so the whole chord is invalid and must not
        // collide with the bare `K` binding.
        assert_eq!(normalize_chord("Meta+K", "Super"), None);
        assert_ne!(
            normalize_chord("Meta+K", "Super"),
            normalize_chord("K", "Super")
        );
        // The same rule rejects a key token before the final token. Upstream
        // treats `K+Meta` as a bad chord too, so it is not a distinct `meta`
        // binding.
        assert_eq!(normalize_chord("K+Meta", "Super"), None);
        assert_ne!(
            normalize_chord("K+Meta", "Super"),
            normalize_chord("K", "Super")
        );
    }

    #[test]
    fn normalize_chord_rejects_spaced_tokens() {
        // Umbriel splits on `+` without trimming, so a spaced chord never parses
        // and must not conflict with the valid form.
        assert_eq!(normalize_chord("Super + K", "Super"), None);
        assert_ne!(
            normalize_chord("Super + K", "Super"),
            normalize_chord("Super+K", "Super")
        );
        // Empty tokens are rejected too.
        assert_eq!(normalize_chord("Super++K", "Super"), None);
        // The space after `submap[..],` survives layer stripping and is invalid.
        assert_eq!(normalize_chord("submap[resize], Mod+K", "Super"), None);
    }

    #[test]
    fn scratchpad_names_merge_config_entries_with_live_windows() {
        let values: toml::Table = toml::from_str(
            r#"
[[scratchpad]]
name = "notes"

[[scratchpad]]
name = "music"

[[scratchpad]]
name = ""
"#,
        )
        .unwrap();
        let config = crate::config::ConfigModel {
            values,
            ..Default::default()
        };
        let windows = [
            crate::umbriel::WindowInfo {
                scratchpad: "notes".to_string(),
                ..Default::default()
            },
            crate::umbriel::WindowInfo {
                scratchpad: "scratch".to_string(),
                ..Default::default()
            },
            crate::umbriel::WindowInfo {
                scratchpad: String::new(),
                ..Default::default()
            },
            crate::umbriel::WindowInfo {
                scratchpad: "scratch".to_string(),
                ..Default::default()
            },
        ];
        assert_eq!(
            super::scratchpad_names_from(&config, &windows),
            vec![
                "notes".to_string(),
                "music".to_string(),
                "scratch".to_string()
            ]
        );
        assert_eq!(
            super::scratchpad_names_from(&crate::config::ConfigModel::default(), &windows),
            vec!["notes".to_string(), "scratch".to_string()]
        );
    }

    fn list_option(type_name: &str, default: Option<serde_json::Value>) -> super::OptionDef {
        super::OptionDef {
            path: "general.autostart".to_string(),
            type_name: type_name.to_string(),
            values: Vec::new(),
            min: None,
            max: None,
            format: None,
            default,
        }
    }

    fn strings(values: &[&str]) -> Vec<slint::SharedString> {
        values
            .iter()
            .map(|value| slint::SharedString::from(*value))
            .collect()
    }

    #[test]
    fn list_values_reads_effective_string_array() {
        let value: toml::Value = toml::from_str("items = [\"one\", \"two\"]").unwrap();
        let array = value.get("items").unwrap();
        let option = list_option("string_array", Some(serde_json::json!(["default"])));
        assert_eq!(
            super::list_values(&option, Some(array)),
            strings(&["one", "two"])
        );
    }

    #[test]
    fn list_values_falls_back_to_json_default() {
        let option = list_option("string_array", Some(serde_json::json!(["a", "b"])));
        assert_eq!(super::list_values(&option, None), strings(&["a", "b"]));

        let mixed = list_option("string_array", Some(serde_json::json!(["a", 1])));
        assert!(super::list_values(&mixed, None).is_empty());
    }

    #[test]
    fn list_values_reads_string_or_string_array() {
        let option = list_option("string_or_string_array", None);
        let scalar = toml::Value::String("^foo$".into());
        assert_eq!(
            super::list_values(&option, Some(&scalar)),
            strings(&["^foo$"])
        );
        assert_eq!(super::row_kind(&option, Some(&scalar)), "text");

        let value: toml::Value = toml::from_str("items = [\"^a$\", \"^b$\"]").unwrap();
        let array = value.get("items").unwrap();
        assert_eq!(
            super::list_values(&option, Some(array)),
            strings(&["^a$", "^b$"])
        );
        assert_eq!(super::row_kind(&option, Some(array)), "list");
    }

    #[test]
    fn list_values_reads_numeric_arrays_and_defaults() {
        let value: toml::Value = toml::from_str("items = [1, 2]").unwrap();
        let array = value.get("items").unwrap();
        let option = list_option("int_array", Some(serde_json::json!([3, 4])));
        assert_eq!(
            super::list_values(&option, Some(array)),
            strings(&["1", "2"])
        );
        assert_eq!(super::list_values(&option, None), strings(&["3", "4"]));

        let value: toml::Value = toml::from_str("items = [0.25, 1.5]").unwrap();
        let array = value.get("items").unwrap();
        let option = list_option("float_array", None);
        assert_eq!(
            super::list_values(&option, Some(array)),
            strings(&["0.25", "1.5"])
        );

        let value: toml::Value = toml::from_str("items = [2, \"web\"]").unwrap();
        let array = value.get("items").unwrap();
        let option = list_option("int_or_string_array", Some(serde_json::json!("dynamic")));
        assert_eq!(
            super::list_values(&option, Some(array)),
            strings(&["2", "web"])
        );
        assert_eq!(super::list_values(&option, None), strings(&["dynamic"]));
    }

    #[test]
    fn list_items_follow_the_schema_type() {
        let mut ints = list_option("int_array", None);
        ints.min = Some(1.0);
        ints.max = Some(8.0);
        assert_eq!(
            super::list_item_value(&ints, "0"),
            Ok(toml::Value::Integer(1))
        );
        assert!(super::list_item_value(&ints, "1.5").is_err());

        let floats = list_option("float_array", None);
        assert_eq!(
            super::list_item_value(&floats, "0.33333"),
            Ok(toml::Value::Float(0.333))
        );
        assert!(super::list_item_value(&floats, "high").is_err());

        let mixed = list_option("int_or_string_array", None);
        assert_eq!(
            super::list_item_value(&mixed, "3"),
            Ok(toml::Value::Integer(3))
        );
        assert_eq!(
            super::list_item_value(&mixed, "web"),
            Ok(toml::Value::String("web".into()))
        );
        assert!(super::list_item_value(&mixed, " ").is_err());
    }

    #[test]
    fn enum_arrays_use_the_list_control() {
        let mut option = list_option("enum_or_array", Some(serde_json::json!([])));
        option.values = vec!["tiled".to_string(), "floating".to_string()];
        assert_eq!(super::row_kind(&option, None), "list");
        assert_eq!(
            super::list_item_value(&option, "floating"),
            Ok(toml::Value::String("floating".into()))
        );
        assert!(super::list_item_value(&option, "other").is_err());

        let scalar = toml::Value::String("tiled".into());
        assert_eq!(super::row_kind(&option, Some(&scalar)), "list");

        let mut scalar_option = list_option("enum_or_array", None);
        scalar_option.values = option.values.clone();
        assert_eq!(super::row_kind(&scalar_option, Some(&scalar)), "enum");
    }

    #[test]
    fn scalar_and_list_option_types_are_editable() {
        for type_name in [
            "int_or_string",
            "int_array",
            "float_array",
            "int_or_string_array",
        ] {
            let option = list_option(type_name, None);
            assert!(super::is_rule_field_editable(&option), "{type_name}");
            assert!(super::is_editable("test.value", &option), "{type_name}");
        }
    }

    #[test]
    fn list_values_ignores_non_list_options() {
        let value: toml::Value = toml::from_str("items = [\"one\"]").unwrap();
        let array = value.get("items").unwrap();
        let option = list_option("int_array", Some(serde_json::json!(["a"])));
        assert!(super::list_values(&option, Some(array)).is_empty());
    }

    fn workspace_option() -> super::OptionDef {
        super::OptionDef {
            path: "output.<name>.workspaces".to_string(),
            type_name: "int_or_string_array".to_string(),
            values: vec!["dynamic".to_string()],
            min: Some(1.0),
            max: Some(64.0),
            format: None,
            default: Some(serde_json::json!("dynamic")),
        }
    }

    fn workspace_names(values: &[&str]) -> toml::Value {
        toml::Value::Array(
            values
                .iter()
                .map(|value| toml::Value::String((*value).to_string()))
                .collect(),
        )
    }

    #[test]
    fn workspace_model_label_follows_the_value() {
        let option = workspace_option();
        assert!(super::is_output_workspaces(&option));
        assert_eq!(
            super::workspace_model_labels(),
            ["Dynamic", "Fixed count", "Named list"]
        );

        let dynamic = toml::Value::String("dynamic".to_string());
        let fixed = toml::Value::Integer(3);
        let named = workspace_names(&["web", "music"]);
        assert_eq!(super::workspace_model_label(Some(&dynamic)), "Dynamic");
        assert_eq!(super::workspace_model_label(None), "Dynamic");
        assert_eq!(super::workspace_model_label(Some(&fixed)), "Fixed count");
        assert_eq!(super::workspace_model_label(Some(&named)), "Named list");
        assert_eq!(
            super::workspace_model_label(Some(&toml::Value::Boolean(true))),
            "Fixed count"
        );
        for value in [
            toml::Value::String("grid".to_string()),
            toml::Value::Boolean(false),
            toml::Value::Array(Vec::new()),
            toml::Value::Float(2.5),
            toml::Value::Table(toml::Table::new()),
        ] {
            assert_eq!(super::workspace_model_label(Some(&value)), "Invalid value");
        }
        for value in [Some(&dynamic), Some(&fixed), Some(&named)] {
            assert_eq!(super::row_kind(&option, value), "workspace-model");
        }
    }

    #[test]
    fn stepping_an_invalid_workspace_model_selects_dynamic() {
        for invalid in [
            toml::Value::String("grid".to_string()),
            toml::Value::Boolean(false),
            toml::Value::Array(Vec::new()),
        ] {
            for delta in [1, -1] {
                let label = super::workspace_model_step(Some(&invalid), delta);
                assert_eq!(label, "Dynamic");
                assert_eq!(
                    super::workspace_model_value(label, Some(&invalid)),
                    Some(toml::Value::String("dynamic".to_string()))
                );
            }
        }
    }

    #[test]
    fn pre_save_revalidation_skips_structural_inventory_and_restart_paths() {
        for path in [
            "output.DP-1.workspaces",
            "output.DP-1.min_workspaces",
            "output.<name>.workspaces",
            "output.<name>.min_workspaces",
            "output.\"Dell Inc. DELL U2720Q\".workspaces",
            "window_rule[0].match.app_id",
            "rule_add::window_rule::0",
            "rule_delete::window_rule[0]",
            "rule_order::window_rule",
            "keybind_set::Super+T",
            "keybind_delete::Super+T",
            "keybind_rename::Super+T::Super+Y",
            "keybind_table::keybinds.\"Super+T\"",
            "keybinds.\"Super+T\".repeat",
            // Restart-required keys must never create a live override, at save
            // time or anywhere else.
            "general.autostart",
            "general.xwayland",
            "general.xwayland_native_resolution",
            "general.xwayland_xsettings",
            "drm.ignored_devices",
            "drm.ignored_pci_addresses",
        ] {
            assert!(!super::is_pre_save_revalidated(path), "{path}");
        }
        for path in [
            "output.DP-1.hdr",
            "appearance.corner_radius",
            "general.mod_key",
            "workspaces.empty_above",
        ] {
            assert!(super::is_pre_save_revalidated(path), "{path}");
        }
    }

    #[test]
    fn workspace_row_exposes_the_model_control() {
        let option = workspace_option();
        let state = keybind_state("[output.DP-1]\nworkspaces = [\"web\", \"music\"]\n");
        let row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
        assert_eq!(row.kind.as_str(), "workspace-model");
        assert_eq!(row.text_value.as_str(), "Named list");
        assert_eq!(row.value.as_str(), "web, music");
        assert_eq!(row.enum_count, 3);
        for (index, label) in ["Dynamic", "Fixed count", "Named list"].iter().enumerate() {
            assert_eq!(row.enum_values.row_data(index).unwrap().as_str(), *label);
        }
        assert_eq!(row.items.row_count(), 2);
        assert_eq!(row.items.row_data(0).unwrap().as_str(), "web");
        assert_eq!(row.items.row_data(1).unwrap().as_str(), "music");
        assert_eq!(row.number_value, 2.0);
        assert_eq!(row.number_min, 1.0);
        assert_eq!(row.number_max, 64.0);
        assert_eq!(row.number_step, 1.0);
        assert!(row.use_slider);

        let state = keybind_state("[output.DP-1]\nworkspaces = 5\n");
        let row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
        assert_eq!(row.text_value.as_str(), "Fixed count");
        assert_eq!(row.value.as_str(), "5");
        assert_eq!(row.number_value, 5.0);
        assert_eq!(row.items.row_count(), 0);

        // Umbriel coerces `true` to a fixed count of 1.
        let state = keybind_state("[output.DP-1]\nworkspaces = true\n");
        let row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
        assert_eq!(row.text_value.as_str(), "Fixed count");
        assert_eq!(row.value.as_str(), "On");
        assert_eq!(row.number_value, 1.0);
        assert_eq!(row.items.row_count(), 0);

        let state = keybind_state("[output.DP-1]\nworkspaces = []\n");
        let row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
        assert_eq!(row.text_value.as_str(), "Invalid value");
        assert_eq!(row.value.as_str(), "Empty");
        assert_eq!(row.items.row_count(), 0);

        let state = keybind_state("");
        let row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
        assert_eq!(row.text_value.as_str(), "Dynamic");
        assert_eq!(row.value.as_str(), "dynamic");
        assert_eq!(row.number_value, 1.0);
        assert_eq!(row.items.row_count(), 0);
    }

    #[test]
    fn workspace_row_uses_pending_values() {
        let option = workspace_option();
        let mut state = keybind_state("[output.DP-1]\nworkspaces = \"dynamic\"\n");
        state
            .edits
            .set("output.DP-1.workspaces", Some(toml::Value::Integer(4)));
        let row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
        assert_eq!(row.text_value.as_str(), "Fixed count");
        assert_eq!(row.number_value, 4.0);
        assert!(row.dirty);

        state.edits.remove("output.DP-1.workspaces");
        let row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
        assert_eq!(row.text_value.as_str(), "Dynamic");
        assert_eq!(row.number_value, 1.0);
        assert!(!row.dirty);
        assert_eq!(row.items.row_count(), 0);
    }

    #[test]
    fn workspace_row_warns_that_min_workspaces_needs_dynamic() {
        let option = workspace_option();
        let base = crate::metadata::description(&option.path, &option);
        let expected = format!("min_workspaces requires dynamic workspaces. {base}");

        let state = keybind_state("[output.DP-1]\nmin_workspaces = 2\nworkspaces = 2\n");
        let row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
        assert_eq!(row.description.as_str(), expected);

        let state = keybind_state("[output.DP-1]\nmin_workspaces = 2\n");
        let row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
        assert_eq!(row.description.as_str(), base);

        let mut state = keybind_state("[output.DP-1]\nworkspaces = \"dynamic\"\n");
        state
            .edits
            .set("output.DP-1.min_workspaces", Some(toml::Value::Integer(3)));
        state
            .edits
            .set("output.DP-1.workspaces", Some(toml::Value::Integer(3)));
        let row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
        assert_eq!(row.description.as_str(), expected);
    }

    fn position_option() -> super::OptionDef {
        super::OptionDef {
            path: "output.<name>.position".to_string(),
            type_name: "int_array".to_string(),
            values: Vec::new(),
            min: Some(-100000.0),
            max: Some(100000.0),
            format: None,
            default: None,
        }
    }

    #[test]
    fn parse_position_accepts_two_integers() {
        assert_eq!(super::parse_position("10", "-20"), Ok(Some([10, -20])));
        assert_eq!(
            super::parse_position("-100000", "100000"),
            Ok(Some([-100000, 100000]))
        );
    }

    #[test]
    fn parse_position_treats_both_empty_as_automatic() {
        assert_eq!(super::parse_position("", ""), Ok(None));
        // Whitespace-only counts as empty, so an untouched row writes nothing.
        assert_eq!(super::parse_position(" ", "\t"), Ok(None));
    }

    #[test]
    fn parse_position_rejects_partial_input() {
        for (x, y) in [("10", ""), ("", "-20")] {
            let error = super::parse_position(x, y).expect_err("partial input must fail");
            assert!(
                error.contains('X') && error.contains('Y'),
                "{x:?}/{y:?}: {error}"
            );
        }
    }

    #[test]
    fn parse_position_rejects_non_integers() {
        for (x, y, field) in [
            ("10.5", "0", 'X'),
            ("abc", "0", 'X'),
            ("1e3", "0", 'X'),
            ("0", "abc", 'Y'),
        ] {
            let error = super::parse_position(x, y).expect_err("non-integers must fail");
            assert!(
                error.contains(field),
                "{x:?}/{y:?} must name {field}: {error}"
            );
        }
    }

    #[test]
    fn parse_position_rejects_out_of_range() {
        for (x, y) in [("100001", "0"), ("0", "-100001")] {
            let error = super::parse_position(x, y).expect_err("out of range must fail");
            assert!(
                error.contains("100000"),
                "{x:?}/{y:?} must name the range: {error}"
            );
        }
    }

    #[test]
    fn output_position_row_uses_the_position_editor() {
        let option = position_option();
        for config in ["[output.DP-1]\nposition = [10, -20]\n", "[output.DP-1]\n"] {
            let state = keybind_state(config);
            let row =
                super::row_for_key_labeled(&state, &option, "output.DP-1.position", "DP-1", None);
            assert_eq!(row.kind.as_str(), "position", "{config:?}");
        }
    }

    #[test]
    fn invalid_workspace_model_is_visible_and_does_not_warn() {
        let option = workspace_option();
        let base = crate::metadata::description(&option.path, &option);
        for (source, shown) in [
            ("workspaces = \"grid\"\n", "grid"),
            ("workspaces = false\n", "Off"),
            ("workspaces = []\n", "Empty"),
        ] {
            let state = keybind_state(&format!("[output.DP-1]\nmin_workspaces = 2\n{source}"));
            let row =
                super::row_for_key_labeled(&state, &option, "output.DP-1.workspaces", "DP-1", None);
            assert_eq!(row.text_value.as_str(), "Invalid value", "{source}");
            assert_eq!(row.value.as_str(), shown, "{source}");
            assert_eq!(row.description.as_str(), base, "{source}");
        }
    }

    #[test]
    fn workspace_count_derives_and_clamps() {
        assert_eq!(super::workspace_count(None), 1);
        assert_eq!(super::workspace_count(Some(&toml::Value::Integer(4))), 4);
        assert_eq!(super::workspace_count(Some(&toml::Value::Integer(0))), 1);
        assert_eq!(super::workspace_count(Some(&toml::Value::Integer(99))), 64);
        assert_eq!(
            super::workspace_count(Some(&workspace_names(&["a", "b"]))),
            2
        );
        assert_eq!(super::workspace_count(Some(&workspace_names(&[]))), 1);
    }

    #[test]
    fn workspace_model_value_maps_all_three_models() {
        let dynamic = toml::Value::String("dynamic".to_string());
        let named = workspace_names(&["web", "music"]);
        assert_eq!(
            super::workspace_model_value("Dynamic", Some(&toml::Value::Integer(3))),
            Some(toml::Value::String("dynamic".to_string()))
        );
        assert_eq!(
            super::workspace_model_value("Fixed count", Some(&named)),
            Some(toml::Value::Integer(2))
        );
        assert_eq!(
            super::workspace_model_value("Fixed count", Some(&dynamic)),
            Some(toml::Value::Integer(1))
        );
        assert_eq!(
            super::workspace_model_value("Fixed count", None),
            Some(toml::Value::Integer(1))
        );
        assert_eq!(
            super::workspace_model_value("Named list", Some(&named)),
            Some(named.clone())
        );
        assert_eq!(
            super::workspace_model_value("Named list", Some(&toml::Value::Integer(3))),
            Some(workspace_names(&["1", "2", "3"]))
        );
        assert_eq!(
            super::workspace_model_value("Named list", Some(&dynamic)),
            Some(workspace_names(&["1"]))
        );
        assert_eq!(
            super::workspace_model_value("Named list", None),
            Some(workspace_names(&["1"]))
        );
        assert_eq!(
            super::workspace_model_value("Named list", Some(&workspace_names(&[]))),
            Some(workspace_names(&["1"]))
        );
        assert_eq!(super::workspace_model_value("Other", None), None);
    }

    #[test]
    fn workspace_count_value_writes_a_clamped_integer() {
        assert_eq!(
            super::workspace_count_value(3.4),
            Some(toml::Value::Integer(3))
        );
        assert_eq!(
            super::workspace_count_value(0.0),
            Some(toml::Value::Integer(1))
        );
        assert_eq!(
            super::workspace_count_value(99.0),
            Some(toml::Value::Integer(64))
        );
        assert_eq!(super::workspace_count_value(f64::NAN), None);
    }

    #[test]
    fn workspace_list_values_show_names_only_for_an_array() {
        let option = workspace_option();
        let dynamic = toml::Value::String("dynamic".to_string());
        let named = workspace_names(&["web", "music"]);
        assert!(super::list_values(&option, Some(&dynamic)).is_empty());
        assert!(super::list_values(&option, None).is_empty());
        assert!(super::workspace_list_values(&option, Some(&dynamic)).is_empty());
        assert_eq!(
            super::list_values(&option, Some(&named)),
            strings(&["web", "music"])
        );
        assert!(super::list_values(&option, Some(&toml::Value::Integer(2))).is_empty());
    }

    #[test]
    fn workspace_name_lists_refuse_empty_duplicate_and_last_names() {
        assert_eq!(
            super::workspace_names_array(&[]),
            Err(super::EMPTY_WORKSPACE_LIST.to_string())
        );
        assert_eq!(
            super::workspace_names_array(&strings(&["web", "web"])),
            Err("Workspace name \"web\" is already used.".to_string())
        );
        assert_eq!(
            super::workspace_names_array(&strings(&["web", "  "])),
            Err("Workspace names cannot be empty.".to_string())
        );
        assert_eq!(
            super::workspace_names_array(&strings(&[" web ", "music"])),
            Ok(vec![
                toml::Value::String("web".to_string()),
                toml::Value::String("music".to_string())
            ])
        );
    }

    #[test]
    fn workspace_name_lists_refuse_more_than_64_names() {
        let names = |count: usize| -> Vec<slint::SharedString> {
            (1..=count)
                .map(|index| slint::SharedString::from(index.to_string()))
                .collect()
        };
        assert_eq!(super::workspace_names_array(&names(64)).unwrap().len(), 64);
        assert_eq!(
            super::workspace_names_array(&names(65)),
            Err("A named list supports at most 64 workspaces.".to_string())
        );
    }

    #[test]
    fn min_workspaces_sibling_handles_quoted_output_names() {
        let identity = "output.\"Dell Inc. DELL U2720Q ABC123\".workspaces";
        assert_eq!(
            super::output_min_workspaces_key(identity),
            Some("output.\"Dell Inc. DELL U2720Q ABC123\".min_workspaces".to_string())
        );
        assert_eq!(
            super::output_min_workspaces_key("output.<name>.workspaces"),
            Some("output.<name>.min_workspaces".to_string())
        );
        assert_eq!(
            super::output_min_workspaces_key("output.DP-1.layout.mode"),
            None
        );
    }

    fn empty_groups(titles: &[&str]) -> Vec<(String, Vec<super::RowItem>)> {
        titles
            .iter()
            .map(|title| ((*title).to_string(), Vec::new()))
            .collect()
    }

    #[test]
    fn concrete_output_paths_use_defaults_not_placeholders() {
        let option = super::OptionDef {
            path: "output.<name>.hdr".to_string(),
            type_name: "enum".to_string(),
            values: vec!["off".to_string(), "on".to_string()],
            min: None,
            max: None,
            format: None,
            default: Some(serde_json::json!("off")),
        };
        assert_eq!(
            super::value_text_for_key(&option, None, "output.DP-2.hdr").0,
            "off"
        );
        assert_eq!(
            super::value_text_for_key(&option, None, "output.<name>.hdr").0,
            "Per output"
        );
    }

    #[test]
    fn rule_field_paths_resolve_to_schema_paths() {
        assert_eq!(
            super::rule_schema_path("window_rule[2].match.content_type"),
            Some("window_rule[].match.content_type".to_string())
        );
        assert_eq!(
            super::rule_schema_path("rule_draft::rule_add::window_rule::0::match.app_id"),
            Some("window_rule[].match.app_id".to_string())
        );
        assert_eq!(super::rule_schema_path("appearance.corner_radius"), None);
    }

    #[test]
    fn draft_rule_fields_write_nested_values() {
        let mut rule = toml::Value::Table(toml::Table::new());
        super::set_value_suffix(
            &mut rule,
            "match.app_id",
            Some(toml::Value::String("^a$".to_string())),
        );
        assert_eq!(
            crate::config::value_at_suffix(&rule, "match.app_id").and_then(toml::Value::as_str),
            Some("^a$")
        );

        super::set_value_suffix(&mut rule, "blur", Some(toml::Value::Boolean(true)));
        assert_eq!(
            crate::config::value_at_suffix(&rule, "blur").and_then(toml::Value::as_bool),
            Some(true)
        );

        super::set_value_suffix(&mut rule, "match.app_id", None);
        assert!(crate::config::value_at_suffix(&rule, "match.app_id").is_none());
    }

    #[test]
    fn groups_open_first_by_default_and_only_one_at_a_time() {
        let default = super::into_groups(empty_groups(&["A", "B"]), None, false, false);
        assert!(!default[0].collapsed);
        assert!(default[1].collapsed);

        let selected = super::into_groups(empty_groups(&["A", "B"]), Some("B"), true, false);
        assert!(selected[0].collapsed);
        assert!(!selected[1].collapsed);

        let closed = super::into_groups(empty_groups(&["A", "B"]), None, true, false);
        assert!(closed.iter().all(|group| group.collapsed));

        let searching = super::into_groups(empty_groups(&["A", "B"]), Some("B"), true, true);
        assert!(searching.iter().all(|group| !group.collapsed));
    }

    #[test]
    fn pending_keybind_add_keeps_the_advanced_detail_group() {
        let mut state = keybind_state("[keybinds]\n\"Super+Q\" = \"close-window\"\n");
        state.selected_keybind = Some("Super+T".to_string());
        state.edits.set(
            format!("{}Super+T", crate::config::KEYBIND_SET_PREFIX),
            Some(toml::Value::String("spawn foot".to_string())),
        );

        let groups = super::keybind_detail_groups(&state);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].title.as_str(), "Advanced · Super+T");
        let keys = row_keys(&groups[0]);
        assert!(keys.contains(&"keybinds.\"Super+T\".repeat".to_string()));
        assert!(keys.contains(&"keybinds.\"Super+T\".cooldown_ms".to_string()));
        assert_eq!(
            super::keybind_detail_hint(&state),
            "Pending binding for Super+T. Changes apply when you save. \
             All available fields for Super+T. Editing one converts this binding to table form."
        );
    }

    #[test]
    fn pending_keybind_rename_reads_the_source_table_fields() {
        let mut state = keybind_state(
            "[keybinds.\"Super+Q\"]\naction = \"close-window\"\nrepeat = true\ncooldown_ms = 250\n",
        );
        state.edits.set(
            crate::config::keybind_rename_path("Super+Q", "Super+Shift+Q"),
            None,
        );
        state.selected_keybind = Some("Super+Shift+Q".to_string());

        assert_eq!(
            super::effective_value_owned(&state, "keybinds.\"Super+Shift+Q\".repeat"),
            Some(toml::Value::Boolean(true))
        );
        assert_eq!(
            super::effective_value_owned(&state, "keybinds.\"Super+Shift+Q\".cooldown_ms"),
            Some(toml::Value::Integer(250))
        );
        let groups = super::keybind_detail_groups(&state);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].title.as_str(), "Advanced · Super+Shift+Q");
        assert_eq!(
            super::keybind_detail_hint(&state),
            "Pending binding for Super+Shift+Q. Changes apply when you save. \
             Table-form options for Super+Shift+Q."
        );
    }

    #[test]
    fn pending_keybind_rename_keeps_source_provenance_and_reverts_field_edits() {
        let mut state = keybind_state(
            "[keybinds.\"Super+Q\"]\naction = \"close-window\"\nrepeat = true\ncooldown_ms = 250\n",
        );
        state.selected_keybind = Some("Super+Q".to_string());
        let saved = super::keybind_detail_groups(&state);
        assert_eq!(default_badges(&saved[0]), 0);

        state.edits.set(
            crate::config::keybind_rename_path("Super+Q", "Super+Shift+Q"),
            None,
        );
        state.selected_keybind = Some("Super+Shift+Q".to_string());

        let groups = super::keybind_detail_groups(&state);
        assert_eq!(groups.len(), 1);
        // Both configured fields keep the source's provenance instead of
        // rendering a Default badge on user-set values.
        assert_eq!(default_badges(&groups[0]), 0);
        let repeat = find_row(&groups[0], "keybinds.\"Super+Shift+Q\".repeat");
        assert_eq!(repeat.value.as_str(), "On");
        assert!(!repeat.dirty);
        assert!(!repeat.reset_enabled);

        super::apply_keybind_field_edit(
            &mut state,
            "Super+Shift+Q",
            "repeat",
            Some(toml::Value::Boolean(false)),
        );
        let groups = super::keybind_detail_groups(&state);
        assert_eq!(default_badges(&groups[0]), 0);
        let repeat = find_row(&groups[0], "keybinds.\"Super+Shift+Q\".repeat");
        assert_eq!(repeat.value.as_str(), "Off");
        assert!(repeat.dirty);
        assert!(repeat.reset_enabled);

        assert!(super::revert_keybind_field(
            &mut state,
            "Super+Shift+Q",
            "repeat"
        ));
        assert!(state.edits.contains(&crate::config::keybind_rename_path(
            "Super+Q",
            "Super+Shift+Q"
        )));
        let groups = super::keybind_detail_groups(&state);
        assert_eq!(default_badges(&groups[0]), 0);
        let repeat = find_row(&groups[0], "keybinds.\"Super+Shift+Q\".repeat");
        assert_eq!(repeat.value.as_str(), "On");
        assert!(!repeat.dirty);
        assert!(!repeat.reset_enabled);
    }

    #[test]
    fn renaming_a_pending_add_into_a_deleted_chord_keeps_the_detail_panel() {
        let mut state = keybind_state("[keybinds]\n\"Super+Q\" = \"close-window\"\n");
        state.edits.set(
            format!("{}Super+Q", crate::config::KEYBIND_DELETE_PREFIX),
            None,
        );
        state.edits.set(
            format!("{}Super+W", crate::config::KEYBIND_SET_PREFIX),
            Some(toml::Value::String("spawn foot".to_string())),
        );
        assert!(super::apply_keybind_rename(
            &mut state, "Super+W", "Super+Q"
        ));
        state.selected_keybind = Some("Super+Q".to_string());

        assert!(
            state
                .edits
                .contains(&format!("{}Super+Q", crate::config::KEYBIND_DELETE_PREFIX))
        );
        assert!(
            state
                .edits
                .contains(&format!("{}Super+Q", crate::config::KEYBIND_SET_PREFIX))
        );
        let groups = super::keybind_detail_groups(&state);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].title.as_str(), "Advanced · Super+Q");
        assert_eq!(
            super::keybind_detail_hint(&state),
            "All available fields for Super+Q. \
             Editing one converts this binding to table form."
        );
    }

    #[test]
    fn renaming_a_saved_binding_into_a_deleted_chord_keeps_the_delete_pending() {
        let home = crate::test_support::TempHome::new("app-keybind-rename-delete");
        let path = home.path("config.toml");
        let text = "[keybinds]\n\"Super+Q\" = \"close-window\"\n\"Super+W\" = \"spawn foot\"\n";
        std::fs::write(&path, text).unwrap();
        let mut state = keybind_state(text);
        state.config.root = path.clone();
        state.config.loaded = vec![path];
        state.edits.set(
            format!("{}Super+Q", crate::config::KEYBIND_DELETE_PREFIX),
            None,
        );
        assert!(super::apply_keybind_rename(
            &mut state, "Super+W", "Super+Q"
        ));
        state.selected_keybind = Some("Super+Q".to_string());

        assert!(
            state
                .edits
                .contains(&crate::config::keybind_rename_path("Super+W", "Super+Q"))
        );
        assert!(
            state
                .edits
                .contains(&format!("{}Super+Q", crate::config::KEYBIND_DELETE_PREFIX))
        );
        let groups = super::keybind_detail_groups(&state);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].title.as_str(), "Advanced · Super+Q");
        assert_eq!(
            super::keybind_detail_hint(&state),
            "All available fields for Super+Q. \
             Editing one converts this binding to table form."
        );
    }

    #[test]
    fn renaming_back_to_the_source_keeps_pending_field_edits() {
        let mut state = keybind_state("[keybinds]\n\"Super+W\" = \"close-window\"\n");
        let mut table = toml::Table::new();
        table.insert(
            "action".to_string(),
            toml::Value::String("close-window".to_string()),
        );
        table.insert("repeat".to_string(), toml::Value::Boolean(true));
        let edited = toml::Value::Table(table);
        state.edits.set(
            format!("{}Super+W", crate::config::KEYBIND_TABLE_PREFIX),
            Some(edited.clone()),
        );

        assert!(super::apply_keybind_rename(
            &mut state,
            "Super+W",
            "Super+Shift+Q"
        ));
        assert!(super::apply_keybind_rename(
            &mut state,
            "Super+Shift+Q",
            "Super+W"
        ));
        assert!(super::pending_keybind_rename(&state, "Super+Shift+Q").is_none());
        assert_eq!(
            state
                .edits
                .value_for(&format!("{}Super+W", crate::config::KEYBIND_TABLE_PREFIX)),
            Some(&Some(edited))
        );
    }

    #[test]
    fn saved_keybind_detail_hint_keeps_its_string_and_table_wording() {
        let mut state = keybind_state(
            "[keybinds]\n\"Super+Q\" = \"close-window\"\n\n\
             [keybinds.\"Super+W\"]\naction = \"close-window\"\nrepeat = true\n",
        );
        state.selected_keybind = Some("Super+Q".to_string());
        assert_eq!(
            super::keybind_detail_hint(&state),
            "All available fields for Super+Q. Editing one converts this binding to table form."
        );
        assert_eq!(super::keybind_detail_groups(&state).len(), 1);

        state.selected_keybind = Some("Super+W".to_string());
        assert_eq!(
            super::keybind_detail_hint(&state),
            "Table-form options for Super+W."
        );
        assert_eq!(super::keybind_detail_groups(&state).len(), 1);
    }

    #[test]
    fn missing_or_deleted_keybind_selection_keeps_the_detail_panel_empty() {
        let mut state = keybind_state("[keybinds]\n\"Super+Q\" = \"close-window\"\n");
        assert!(super::keybind_detail_groups(&state).is_empty());
        assert!(super::keybind_detail_hint(&state).is_empty());

        state.selected_keybind = Some("Super+Q".to_string());
        state.edits.set(
            format!("{}Super+Q", crate::config::KEYBIND_DELETE_PREFIX),
            None,
        );
        assert!(super::keybind_detail_groups(&state).is_empty());
        assert!(super::keybind_detail_hint(&state).is_empty());
    }

    fn keybind_page_state() -> super::State {
        let mut state = keybind_state(
            "[general]\nmod_key = \"Super\"\n\n\
             [keybinds]\n\"Super+L\" = \"spawn kitty\"\n\n\
             [keybinds.\"submap[resize],Super+K\"]\naction = \"output-focus-next\"\nsubmap = \"reset\"\n",
        );
        state.config.root = std::env::temp_dir().join("vespera-source-test.toml");
        state
    }

    fn filtered_chords(state: &super::State, query: &str) -> Vec<String> {
        let rows = super::build_keybind_rows(state);
        super::filter_keybind_rows(&rows, query)
            .into_iter()
            .map(|item| item.chord.to_string())
            .collect()
    }

    #[test]
    fn keybind_filter_matches_chord_action_source_and_layer_case_insensitively() {
        let state = keybind_page_state();
        assert_eq!(filtered_chords(&state, "super+l"), vec!["Super+L"]);
        assert_eq!(filtered_chords(&state, "SPAWN"), vec!["Super+L"]);
        assert_eq!(filtered_chords(&state, "SOURCE-TEST.TOML").len(), 2);
        assert_eq!(
            filtered_chords(&state, "RESIZE"),
            vec!["submap[resize],Super+K"]
        );
        assert_eq!(filtered_chords(&state, "").len(), 2);
        assert_eq!(filtered_chords(&state, "  space  ").len(), 0);
    }

    #[test]
    fn keybind_items_carry_the_layer_through_filtering() {
        let state = keybind_page_state();
        let items = super::build_keybind_items(&state);
        let submap_of = |chord: &str| {
            items
                .iter()
                .find(|item| item.chord.as_str() == chord)
                .map(|item| item.submap.to_string())
                .unwrap_or_default()
        };
        assert_eq!(submap_of("submap[resize],Super+K"), "resize");
        assert_eq!(submap_of("Super+L"), "");

        let filtered = super::filter_keybind_rows(&super::build_keybind_rows(&state), "resize");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].submap.as_str(), "resize");
    }

    #[test]
    fn keybind_filter_summary_and_no_matches_track_the_query() {
        let state = keybind_page_state();
        let rows = super::build_keybind_rows(&state);
        let filtered = super::filter_keybind_rows(&rows, "spawn");
        assert_eq!(filtered.len(), 1);
        assert_eq!(super::keybind_filter_summary("", 2, 2), "");
        assert_eq!(
            super::keybind_filter_summary("spawn", filtered.len(), rows.len()),
            "1 of 2 bindings"
        );
        assert_eq!(
            super::keybind_filter_summary("missing", 0, rows.len()),
            "0 of 2 bindings"
        );
        assert_eq!(
            super::keybind_filter_summary("spawn", 1, 1),
            "1 of 1 binding"
        );
        assert!(!super::keybind_no_matches("", 0, 0));
        assert!(!super::keybind_no_matches("", 0, 2));
        assert!(!super::keybind_no_matches("spawn", 1, 2));
        assert!(super::keybind_no_matches("missing", 0, 2));
    }

    #[test]
    fn open_and_close_keybind_detail_track_breadcrumb_groups_and_hint() {
        let mut state = keybind_page_state();
        assert_eq!(super::keybind_breadcrumb(&state), "Keybinds");
        assert!(!super::keybind_detail_visible(&state));

        super::open_keybind_detail_state(&mut state, "Super+L");
        assert!(super::keybind_detail_visible(&state));
        assert_eq!(super::keybind_breadcrumb(&state), "Keybinds / Super+L");
        assert_eq!(super::keybind_detail_groups(&state).len(), 1);
        assert!(super::keybind_detail_hint(&state).contains("Super+L"));

        super::close_keybind_detail_state(&mut state);
        assert!(!super::keybind_detail_visible(&state));
        assert_eq!(super::keybind_breadcrumb(&state), "Keybinds");
        assert!(super::keybind_detail_groups(&state).is_empty());
        assert!(super::keybind_detail_hint(&state).is_empty());
    }

    #[test]
    fn adding_a_keybind_opens_the_detail_page_for_the_new_chord() {
        let mut state = keybind_page_state();
        state.keybind_editor = Some(super::KeybindEditor::New {
            previous_selection: None,
        });
        state.edits.set(
            format!("{}Super+X", crate::config::KEYBIND_SET_PREFIX),
            Some(toml::Value::String("spawn foot".to_string())),
        );

        super::finish_keybind_edit_state(&mut state, "Super+X");

        assert!(state.keybind_editor.is_none());
        assert!(super::keybind_detail_visible(&state));
        assert_eq!(super::keybind_breadcrumb(&state), "Keybinds / Super+X");
        assert_eq!(super::keybind_detail_groups(&state).len(), 1);
        assert!(
            super::keybind_detail_hint(&state).contains("Pending binding for Super+X"),
            "unexpected hint: {}",
            super::keybind_detail_hint(&state)
        );
    }

    #[test]
    fn renaming_a_keybind_keeps_the_detail_page_and_moves_the_breadcrumb() {
        let home = crate::test_support::TempHome::new("app-keybind-detail-rename");
        let path = home.path("config.toml");
        let text = "[keybinds]\n\"Super+L\" = \"spawn kitty\"\n";
        std::fs::write(&path, text).unwrap();
        let mut state = keybind_state(text);
        state.config.root = path.clone();
        state.config.loaded = vec![path];
        super::open_keybind_detail_state(&mut state, "Super+L");

        assert!(super::apply_keybind_rename(
            &mut state,
            "Super+L",
            "Super+Shift+L"
        ));
        super::finish_keybind_edit_state(&mut state, "Super+Shift+L");

        assert!(super::keybind_detail_visible(&state));
        assert_eq!(
            super::keybind_breadcrumb(&state),
            "Keybinds / Super+Shift+L"
        );
        let groups = super::keybind_detail_groups(&state);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].title.as_str(), "Advanced · Super+Shift+L");
        assert!(super::keybind_detail_hint(&state).contains("Super+Shift+L"));
    }

    #[test]
    fn updating_a_binding_keeps_its_detail_page_open() {
        let mut state = keybind_page_state();
        super::open_keybind_detail_state(&mut state, "Super+L");
        state.edits.set(
            format!("{}Super+L", crate::config::KEYBIND_SET_PREFIX),
            Some(toml::Value::String("output-focus-next".to_string())),
        );

        super::finish_keybind_edit_state(&mut state, "Super+L");

        assert!(super::keybind_detail_visible(&state));
        assert_eq!(super::keybind_breadcrumb(&state), "Keybinds / Super+L");
        assert_eq!(super::keybind_detail_groups(&state).len(), 1);
    }

    #[test]
    fn deleting_the_selected_binding_returns_to_the_list() {
        let mut state = keybind_page_state();
        super::open_keybind_detail_state(&mut state, "Super+L");

        super::deselect_keybind_after_delete(&mut state, "Super+L");

        assert!(state.selected_keybind.is_none());
        assert!(!super::keybind_detail_visible(&state));
        assert_eq!(super::keybind_breadcrumb(&state), "Keybinds");
        assert!(super::keybind_detail_groups(&state).is_empty());
        assert!(super::keybind_detail_hint(&state).is_empty());
    }

    #[test]
    fn resetting_navigation_closes_detail_and_clears_the_query() {
        let mut state = keybind_page_state();
        super::open_keybind_detail_state(&mut state, "Super+L");
        super::search_keybinds_state(&mut state, "spawn");

        super::reset_keybind_navigation(&mut state);

        assert!(state.keybind_query.is_empty());
        assert!(state.selected_keybind.is_none());
        assert!(!super::keybind_detail_visible(&state));
        assert_eq!(super::keybind_breadcrumb(&state), "Keybinds");
        assert!(super::keybind_detail_groups(&state).is_empty());
        assert!(super::keybind_detail_hint(&state).is_empty());
    }

    #[test]
    fn filtering_keeps_the_open_detail_page_and_selection() {
        let mut state = keybind_page_state();
        super::open_keybind_detail_state(&mut state, "Super+L");

        super::search_keybinds_state(&mut state, "no-such-binding");

        let rows = super::build_keybind_rows(&state);
        let filtered = super::filter_keybind_rows(&rows, state.keybind_query.as_str());
        assert!(filtered.is_empty());
        assert!(super::keybind_no_matches(
            state.keybind_query.as_str(),
            0,
            2
        ));
        assert!(super::keybind_detail_visible(&state));
        assert_eq!(super::keybind_breadcrumb(&state), "Keybinds / Super+L");
        assert_eq!(state.selected_keybind.as_deref(), Some("Super+L"));

        let summary = super::keybind_detail_summary(&rows, state.selected_keybind.as_deref());
        assert_eq!(summary.action, "spawn kitty");
        assert!(summary.source.ends_with("source-test.toml"));
    }

    #[test]
    fn filtered_query_keeps_the_detail_summary_from_the_unfiltered_rows() {
        let mut state = keybind_page_state();
        super::open_keybind_detail_state(&mut state, "submap[resize],Super+K");
        super::search_keybinds_state(&mut state, "spawn");

        let rows = super::build_keybind_rows(&state);
        let filtered = super::filter_keybind_rows(&rows, state.keybind_query.as_str());
        assert!(!filtered.is_empty());
        assert!(
            !filtered
                .iter()
                .any(|item| item.chord.as_str() == "submap[resize],Super+K")
        );
        assert!(super::keybind_detail_visible(&state));

        let summary = super::keybind_detail_summary(&rows, state.selected_keybind.as_deref());
        assert_eq!(summary.chord, "submap[resize],Super+K");
        assert_eq!(summary.action, "output-focus-next");
        assert!(
            summary.source.ends_with("source-test.toml"),
            "source: {}",
            summary.source
        );
        assert_eq!(summary.layer, "resize");

        super::search_keybinds_state(&mut state, "");
        let rows = super::build_keybind_rows(&state);
        assert_eq!(super::filter_keybind_rows(&rows, "").len(), 2);
        let summary = super::keybind_detail_summary(&rows, state.selected_keybind.as_deref());
        assert_eq!(summary.chord, "submap[resize],Super+K");
        assert_eq!(summary.layer, "resize");
    }

    #[test]
    fn detail_summary_is_empty_without_a_selected_row() {
        let state = keybind_page_state();
        let rows = super::build_keybind_rows(&state);
        for summary in [
            super::keybind_detail_summary(&rows, None),
            super::keybind_detail_summary(&rows, Some("Super+Missing")),
        ] {
            assert!(summary.chord.is_empty());
            assert!(summary.action.is_empty());
            assert!(summary.source.is_empty());
            assert!(summary.layer.is_empty());
        }
    }

    fn conflict_detail(state: &super::State, chord: &str) -> super::KeybindConflictDetail {
        let rows = super::build_keybind_rows(state);
        let summary = super::keybind_detail_summary(&rows, Some(chord));
        super::keybind_conflict_details(&rows, &summary, &state.config.mod_key())
    }

    /// Synthetic rows cover duplicate chord keys, which a merged TOML table can
    /// only produce through includes or pending renames.
    fn synthetic_keybind_row(
        chord: &str,
        layer: &str,
        source: &str,
        action: &str,
    ) -> super::KeybindRow {
        super::KeybindRow {
            item: crate::KeybindItem {
                chord: SharedString::from(chord),
                action: SharedString::from(action),
                source: SharedString::from(source),
                submap: SharedString::from(layer),
                conflict: false,
                active: false,
            },
            layer: layer.to_string(),
        }
    }

    #[test]
    fn keybind_conflict_detail_lists_an_exact_duplicate_peer_line() {
        let rows = vec![
            synthetic_keybind_row("Super+2", "", "a.toml", "spawn a"),
            synthetic_keybind_row("Super+2", "", "b.toml", "spawn b"),
        ];
        let summary = super::keybind_detail_summary(&rows, Some("Super+2"));
        let detail = super::keybind_conflict_details(&rows, &summary, "Super");
        assert_eq!(detail.count, 1);
        assert_eq!(detail.detail, "Super+2 · - · b.toml · spawn b");
    }

    #[test]
    fn keybind_conflict_detail_lists_a_normalized_duplicate_peer_line() {
        let mut state = keybind_state(
            "[general]\nmod_key = \"Super\"\n\n\
             [keybinds]\n\"Super+2\" = \"spawn a\"\n\"Mod+2\" = \"spawn b\"\n",
        );
        state.config.root = std::path::PathBuf::from("/tmp/vespera-keybind-conflict.toml");

        let detail = conflict_detail(&state, "Super+2");

        assert_eq!(detail.count, 1);
        assert_eq!(
            detail.detail,
            "Mod+2 · - · /tmp/vespera-keybind-conflict.toml · spawn b"
        );
    }

    #[test]
    fn keybind_conflict_detail_keeps_layers_separate() {
        let mut state = keybind_state(
            "[general]\nmod_key = \"Super\"\n\n\
             [keybinds]\n\"Super+K\" = \"spawn a\"\n\n\
             [keybinds.\"submap[resize],Mod+K\"]\naction = \"spawn b\"\n\n\
             [keybinds.\"submap[other],Super+K\"]\naction = \"spawn c\"\n",
        );
        state.config.root = std::path::PathBuf::from("/tmp/vespera-keybind-layers.toml");

        // Same normalized chord, different layer: neither is a peer.
        assert_eq!(conflict_detail(&state, "Super+K").count, 0);
        assert_eq!(conflict_detail(&state, "submap[resize],Mod+K").count, 0);
        assert_eq!(conflict_detail(&state, "submap[other],Super+K").count, 0);
    }

    #[test]
    fn keybind_conflicts_group_by_layer_not_the_table_transition() {
        let mut state = keybind_state(
            "[general]\nmod_key = \"Super\"\n\n\
             [keybinds]\n\"submap[resize],Mod+K\" = \"spawn a\"\n\
             \"submap[resize],Super+K\" = \"spawn b\"\n\
             \"submap[other],Super+K\" = \"spawn c\"\n\
             \"Super+K\" = \"spawn d\"\n",
        );
        state.config.root = std::path::PathBuf::from("/tmp/vespera-keybind-layer-peers.toml");

        let rows = super::build_keybind_rows(&state);
        let conflict_of = |chord: &str| {
            rows.iter()
                .find(|row| row.item.chord.as_str() == chord)
                .expect("row exists")
                .item
                .conflict
        };
        assert!(conflict_of("submap[resize],Mod+K"));
        assert!(conflict_of("submap[resize],Super+K"));
        assert!(!conflict_of("submap[other],Super+K"));
        assert!(!conflict_of("Super+K"));

        let detail = conflict_detail(&state, "submap[resize],Mod+K");
        assert_eq!(detail.count, 1);
        assert_eq!(
            detail.detail,
            "submap[resize],Super+K · resize · /tmp/vespera-keybind-layer-peers.toml · spawn b"
        );
    }

    #[test]
    fn keybind_conflict_detail_follows_a_pending_rename() {
        let mut state = keybind_state(
            "[general]\nmod_key = \"Super\"\n\n\
             [keybinds]\n\"Super+W\" = \"spawn old\"\n\"Mod+Shift+Q\" = \"spawn q\"\n",
        );
        state.config.root = std::path::PathBuf::from("/tmp/vespera-keybind-conflict.toml");
        state.edits.set(
            crate::config::keybind_rename_path("Super+W", "Super+Shift+Q"),
            None,
        );

        let renamed = conflict_detail(&state, "Super+Shift+Q");
        assert_eq!(renamed.count, 1);
        assert_eq!(
            renamed.detail,
            "Mod+Shift+Q · - · /tmp/vespera-keybind-conflict.toml · spawn q"
        );
        // The old chord no longer exists, so nothing stale is reported for it.
        assert_eq!(conflict_detail(&state, "Super+W").count, 0);
    }

    #[test]
    fn keybind_conflict_detail_is_empty_without_a_conflict() {
        let mut state = keybind_state(
            "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+Q\" = \"close-window\"\n",
        );
        state.selected_keybind = Some("Super+Q".to_string());

        let detail = conflict_detail(&state, "Super+Q");

        assert_eq!(detail.count, 0);
        assert!(detail.detail.is_empty());
    }

    #[test]
    fn keybind_conflict_detail_orders_peers_by_chord_layer_then_source() {
        let rows = vec![
            synthetic_keybind_row("Super+2", "", "selected.toml", "spawn selected"),
            synthetic_keybind_row("Super+2", "", "b.toml", "spawn b"),
            synthetic_keybind_row("Super+2", "", "a.toml", "spawn a"),
            synthetic_keybind_row("Logo+2", "", "c.toml", "spawn c"),
        ];
        let summary = super::keybind_detail_summary(&rows, Some("Super+2"));

        let detail = super::keybind_conflict_details(&rows, &summary, "Super");

        assert_eq!(detail.count, 3);
        assert_eq!(
            detail.detail.split('\n').collect::<Vec<_>>(),
            vec![
                "Logo+2 · - · c.toml · spawn c",
                "Super+2 · - · a.toml · spawn a",
                "Super+2 · - · b.toml · spawn b",
            ]
        );
    }

    #[test]
    fn keybind_conflict_message_names_the_exact_duplicate_source_and_layer() {
        let mut state = keybind_page_state();
        state.config.root = std::path::PathBuf::from("/tmp/vespera-keybind-message.toml");
        let chord = "submap[resize],Super+K";

        let (message, blocked) = super::keybind_chord_conflict(&state, chord, None);
        assert!(blocked);
        assert_eq!(
            message,
            "submap[resize],Super+K is already bound to “output-focus-next” in \
             /tmp/vespera-keybind-message.toml (submap “resize”). \
             Select it in the list and use Change action."
        );

        let (message, blocked) = super::keybind_chord_conflict(&state, chord, Some("Super+W"));
        assert!(blocked);
        assert_eq!(
            message,
            "submap[resize],Super+K is already bound to “output-focus-next” in \
             /tmp/vespera-keybind-message.toml (submap “resize”). \
             Choose a different chord."
        );

        let (message, blocked) = super::keybind_chord_conflict(&state, "Super+L", None);
        assert!(blocked);
        assert_eq!(
            message,
            "Super+L is already bound to “spawn kitty” in \
             /tmp/vespera-keybind-message.toml. Select it in the list and use Change action."
        );
    }

    #[test]
    fn keybind_conflict_message_calls_a_pending_peer_an_unsaved_change() {
        let mut state = keybind_state(
            "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        );
        state.config.root = std::path::PathBuf::from("/tmp/vespera-keybind-message.toml");
        let chord = "submap[resize],Super+A";
        state.edits.set(
            format!("{}{chord}", crate::config::KEYBIND_SET_PREFIX),
            Some(toml::Value::String("spawn new".to_string())),
        );

        let (message, blocked) = super::keybind_chord_conflict(&state, chord, None);
        assert!(blocked);
        assert_eq!(
            message,
            "submap[resize],Super+A is already bound to “spawn new” in \
             this unsaved change (submap “resize”). \
             Select it in the list and use Change action."
        );
    }

    #[test]
    fn a_successful_add_keeps_the_query_and_fills_the_new_chord() {
        let mut state = keybind_page_state();
        super::search_keybinds_state(&mut state, "super");
        state.keybind_editor = Some(super::KeybindEditor::New {
            previous_selection: None,
        });
        state.edits.set(
            format!("{}Super+X", crate::config::KEYBIND_SET_PREFIX),
            Some(toml::Value::String("spawn foot".to_string())),
        );

        super::finish_keybind_edit_state(&mut state, "Super+X");

        assert_eq!(state.keybind_query, "super");
        assert!(super::keybind_detail_visible(&state));
        let rows = super::build_keybind_rows(&state);
        assert!(
            super::filter_keybind_rows(&rows, state.keybind_query.as_str())
                .iter()
                .any(|item| item.chord.as_str() == "Super+X")
        );
        let summary = super::keybind_detail_summary(&rows, state.selected_keybind.as_deref());
        assert_eq!(summary.chord, "Super+X");
        assert_eq!(summary.action, "spawn foot");
        assert_eq!(summary.source, "pending");
        assert!(summary.layer.is_empty());
    }

    #[test]
    fn a_successful_update_keeps_the_query_and_the_detail_summary() {
        let mut state = keybind_page_state();
        super::open_keybind_detail_state(&mut state, "Super+L");
        super::search_keybinds_state(&mut state, "super");
        state.edits.set(
            format!("{}Super+L", crate::config::KEYBIND_SET_PREFIX),
            Some(toml::Value::String("output-focus-next".to_string())),
        );

        super::finish_keybind_edit_state(&mut state, "Super+L");

        assert_eq!(state.keybind_query, "super");
        let rows = super::build_keybind_rows(&state);
        let summary = super::keybind_detail_summary(&rows, state.selected_keybind.as_deref());
        assert_eq!(summary.chord, "Super+L");
        assert_eq!(summary.action, "output-focus-next");
    }

    #[test]
    fn a_successful_rename_keeps_the_query_and_moves_the_detail_summary() {
        let home = crate::test_support::TempHome::new("app-keybind-detail-query-rename");
        let path = home.path("config.toml");
        let text = "[keybinds]\n\"Super+L\" = \"spawn kitty\"\n";
        std::fs::write(&path, text).unwrap();
        let mut state = keybind_state(text);
        state.config.root = path.clone();
        state.config.loaded = vec![path];
        super::open_keybind_detail_state(&mut state, "Super+L");
        super::search_keybinds_state(&mut state, "super");

        assert!(super::apply_keybind_rename(
            &mut state,
            "Super+L",
            "Super+Shift+L"
        ));
        super::finish_keybind_edit_state(&mut state, "Super+Shift+L");

        assert_eq!(state.keybind_query, "super");
        let rows = super::build_keybind_rows(&state);
        let summary = super::keybind_detail_summary(&rows, state.selected_keybind.as_deref());
        assert_eq!(summary.chord, "Super+Shift+L");
        assert_eq!(summary.action, "spawn kitty");
        assert_eq!(summary.source, "pending");
    }

    #[test]
    fn an_empty_config_with_a_query_reports_no_bindings_not_no_matches() {
        let mut state = keybind_state("[general]\nmod_key = \"Super\"\n");
        super::search_keybinds_state(&mut state, "spawn");

        let rows = super::build_keybind_rows(&state);
        assert!(rows.is_empty());
        assert!(!super::keybind_no_matches(
            state.keybind_query.as_str(),
            0,
            rows.len()
        ));
    }

    #[test]
    fn route_notice_flags_later_rules_and_main_route_clears_it() {
        let home = crate::test_support::TempHome::new("app-route-notice");
        let main = home.path("config.toml");
        std::fs::write(
            &main,
            "[include]\nfiles = [\"window-rules.toml\"]\n\n[include.optional]\nfiles = [\"noctalia.toml\"]\n\n[[window_rule]]\nmatch.app_id = \"^main$\"\n",
        )
        .unwrap();
        std::fs::write(
            home.path("window-rules.toml"),
            "[[window_rule]]\nmatch.app_id = \"^earlier$\"\n",
        )
        .unwrap();
        std::fs::write(
            home.path("noctalia.toml"),
            "[[window_rule]]\nmatch.app_id = \"^noctalia$\"\n",
        )
        .unwrap();

        let mut state = keybind_state("");
        state.config = super::ConfigModel::load(&main);
        state
            .routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();
        let notice = super::route_notice(&state, "window_rule", "window-rules.toml");
        assert!(notice.contains("noctalia.toml"));
        assert!(
            notice.contains("ordered before"),
            "the notice must explain the rule order: {notice:?}"
        );
        assert!(
            notice.contains("same keys"),
            "the notice must say later rules win for the same keys: {notice:?}"
        );
        assert!(
            notice.to_lowercase().contains("win"),
            "the notice must say later rules win: {notice:?}"
        );
        assert!(
            !notice.contains("use the main config"),
            "the old imperative wording must be gone: {notice:?}"
        );
        assert!(!super::is_main_route(&state, "window_rule"));

        state
            .routing
            .set(&main, "window_rule", "config.toml")
            .unwrap();
        assert!(
            !super::route_notice(&state, "window_rule", "window-rules.toml").is_empty(),
            "a draft non-main destination still warns while the saved route is main"
        );
        assert_eq!(
            super::route_notice(&state, "window_rule", "config.toml"),
            ""
        );
        assert!(super::is_main_route(&state, "window_rule"));
    }

    #[test]
    fn route_notice_flags_an_unloaded_destination_before_a_later_rule() {
        let home = crate::test_support::TempHome::new("app-route-notice-unloaded");
        let main = home.path("config.toml");
        std::fs::write(&main, "[include.optional]\nfiles = [\"noctalia.toml\"]\n").unwrap();
        std::fs::write(
            home.path("noctalia.toml"),
            "[[window_rule]]\nmatch.app_id = \"^noctalia$\"\n",
        )
        .unwrap();

        let mut state = keybind_state("");
        state.config = super::ConfigModel::load(&main);
        state
            .routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();

        let notice = super::route_notice(&state, "window_rule", "window-rules.toml");
        assert!(
            !notice.is_empty(),
            "a destination added as a required include loads before the later optional rule, so it must warn: {notice:?}"
        );
        assert!(notice.contains("noctalia.toml"), "{notice:?}");
        assert!(notice.contains("window-rules.toml"), "{notice:?}");
        assert!(
            notice.contains("same keys"),
            "the notice must say later rules win for the same keys: {notice:?}"
        );
        assert!(
            notice.to_lowercase().contains("win"),
            "the notice must say later rules win: {notice:?}"
        );
    }

    #[test]
    fn route_notice_does_not_warn_for_an_unloaded_destination_without_later_rules() {
        let home = crate::test_support::TempHome::new("app-route-notice-unloaded-quiet");
        let main = home.path("config.toml");
        std::fs::write(&main, "# no rules yet\n").unwrap();

        let mut state = keybind_state("");
        state.config = super::ConfigModel::load(&main);
        state
            .routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();

        assert_eq!(
            super::route_notice(&state, "window_rule", "window-rules.toml"),
            "",
            "an unloaded destination with no later rules must not warn"
        );
    }

    #[test]
    fn gate_row_fills_notice_fields_without_changing_the_description() {
        let state = keybind_state("[output.DP-1]\nhdr = \"off\"\n");
        let option = super::OptionDef {
            path: "output.<name>.sdr_white".to_string(),
            type_name: "float".to_string(),
            values: Vec::new(),
            min: None,
            max: None,
            format: None,
            default: Some(serde_json::json!(203.0)),
        };
        let mut row =
            super::row_for_key_labeled(&state, &option, "output.DP-1.sdr_white", "DP-1", None);
        let description = row.description.to_string();
        assert!(super::gate_row(&state, &mut row));
        assert_eq!(row.description.as_str(), description);
        assert_eq!(row.notice.as_str(), "Only applies while HDR is active.");
        assert_eq!(row.notice_label.as_str(), "Needs HDR");
    }

    fn sidebar_section(show_header: bool, active: bool) -> crate::SectionItem {
        crate::SectionItem {
            id: SharedString::default(),
            label: SharedString::from("section"),
            count: 0,
            active,
            show_header,
        }
    }

    #[test]
    fn active_section_metrics_without_sections_or_active_item_returns_none() {
        assert_eq!(
            super::active_section_metrics(&[], 34.0, 36.0, 4.0),
            (-1.0, 0.0)
        );
        let sections = [
            sidebar_section(true, false),
            sidebar_section(false, false),
            sidebar_section(false, false),
        ];
        assert_eq!(
            super::active_section_metrics(&sections, 34.0, 36.0, 4.0),
            (-1.0, 0.0)
        );
    }

    #[test]
    fn active_section_metrics_reports_a_lone_active_item_at_zero() {
        let sections = [sidebar_section(false, true)];
        assert_eq!(
            super::active_section_metrics(&sections, 34.0, 36.0, 4.0),
            (0.0, 34.0)
        );
    }

    #[test]
    fn active_section_metrics_counts_a_leading_header_and_gap() {
        let sections = [sidebar_section(true, false), sidebar_section(false, true)];
        assert_eq!(
            super::active_section_metrics(&sections, 34.0, 36.0, 4.0),
            (40.0, 34.0)
        );
    }

    #[test]
    fn active_section_metrics_sums_every_earlier_height_and_gap() {
        let sections = [
            sidebar_section(true, false),
            sidebar_section(false, false),
            sidebar_section(false, true),
        ];
        assert_eq!(
            super::active_section_metrics(&sections, 30.0, 20.0, 5.0),
            (60.0, 30.0)
        );
    }

    #[test]
    fn active_section_metrics_never_reports_a_header() {
        let sections = [sidebar_section(true, true)];
        assert_eq!(
            super::active_section_metrics(&sections, 34.0, 36.0, 4.0),
            (-1.0, 0.0)
        );
        let sections = [sidebar_section(true, true), sidebar_section(false, false)];
        assert_eq!(
            super::active_section_metrics(&sections, 34.0, 36.0, 4.0),
            (-1.0, 0.0)
        );
    }

    #[test]
    fn build_sections_ends_with_diagnostics_then_about() {
        let mut state = keybind_state("");
        state.show_advanced = false;
        assert!(super::section_is_visible(&state, "about"));

        let sections = super::build_sections(&state, false);
        let ids: Vec<&str> = sections
            .iter()
            .filter(|section| !section.show_header)
            .map(|section| section.id.as_str())
            .collect();
        assert_eq!(ids[ids.len() - 2..], ["diagnostics", "about"]);
        assert!(!ids.contains(&"raw"));

        let about = sections
            .iter()
            .find(|section| section.id.as_str() == "about")
            .expect("about row");
        assert_eq!(about.label.as_str(), "About");
        assert_eq!(about.count, 0);
        assert!(!about.show_header);
    }

    #[test]
    fn raw_highlight_cache_skips_unchanged_content() {
        let mut cache = super::RawHighlightCache::default();
        assert!(cache.needs_update("a = 1"));
        cache.mark("a = 1");
        assert!(!cache.needs_update("a = 1"));
        assert!(cache.needs_update("a = 2"));
        assert!(cache.needs_update(""));

        cache.mark("");
        assert!(!cache.needs_update(""));
    }

    #[test]
    fn raw_highlight_cache_clear_forces_a_rebuild() {
        let mut cache = super::RawHighlightCache::default();
        cache.mark("a = 1");
        assert!(!cache.needs_update("a = 1"));

        cache.clear();
        assert!(cache.needs_update("a = 1"));
        cache.mark("a = 1");
        assert!(!cache.needs_update("a = 1"));
    }

    #[test]
    fn raw_line_info_counts_lines_and_builds_the_gutter() {
        assert_eq!(
            super::raw_line_info("", None),
            ("1".to_string(), 1, -1),
            "empty text is one line"
        );
        assert_eq!(super::raw_line_info("a", None), ("1".to_string(), 1, -1));
        assert_eq!(
            super::raw_line_info("a\nb\nc", None),
            ("1\n2\n3".to_string(), 3, -1)
        );
    }

    #[test]
    fn raw_line_info_trailing_newline_adds_an_empty_line() {
        assert_eq!(
            super::raw_line_info("a\n", None),
            ("1\n2".to_string(), 2, -1)
        );
        assert_eq!(
            super::raw_line_info("a\nb\n", None),
            ("1\n2\n3".to_string(), 3, -1)
        );
    }

    #[test]
    fn raw_line_info_maps_the_jump_offset_to_a_line() {
        let content = "one\ntwo\nthree";
        assert_eq!(super::raw_line_info(content, Some(0)).2, 1);
        assert_eq!(
            super::raw_line_info(content, Some(3)).2,
            1,
            "offset on the newline still belongs to the line above"
        );
        assert_eq!(
            super::raw_line_info(content, Some(4)).2,
            2,
            "offset just after the first newline"
        );
        assert_eq!(
            super::raw_line_info(content, Some(content.len())).2,
            3,
            "offset at the end is the last line"
        );
        assert_eq!(
            super::raw_line_info(content, Some(content.len() + 100)).2,
            3,
            "offset beyond the end clamps to the last line"
        );
    }

    #[test]
    fn raw_line_info_clamps_offsets_inside_a_multibyte_character() {
        let content = "é\nb";
        assert_eq!(
            super::raw_line_info(content, Some(1)).2,
            1,
            "a split UTF-8 character clamps back to its start"
        );
        assert_eq!(super::raw_line_info(content, Some(2)).2, 1);
        assert_eq!(super::raw_line_info(content, Some(3)).2, 2);
        assert_eq!(super::raw_line_info("é", Some(1)).2, 1);
    }

    #[test]
    fn create_warning_status_summarizes_and_truncates_warnings() {
        assert_eq!(
            super::create_warning_status(&[]),
            "",
            "a warning-free creation must not add a status suffix"
        );
        assert_eq!(
            super::create_warning_status(&["include not found".to_string()]),
            " · 1 warning: include not found",
            "one warning must be counted and named"
        );
        assert_eq!(
            super::create_warning_status(&["first".to_string(), "second".to_string()]),
            " · 2 warnings: first",
            "several warnings must pluralize and name the first"
        );

        let long = "x".repeat(130);
        assert_eq!(
            super::create_warning_status(&[long]),
            format!(" · 1 warning: {}…", "x".repeat(120)),
            "a long warning must be truncated to 120 characters plus an ellipsis"
        );
        assert!(
            !super::create_warning_status(&["y".repeat(120)]).contains('…'),
            "a message exactly at the limit must not gain an ellipsis"
        );

        let multibyte = "é".repeat(130);
        assert_eq!(
            super::create_warning_status(&[multibyte]),
            format!(" · 1 warning: {}…", "é".repeat(120)),
            "multibyte text must truncate on a character boundary without panicking"
        );
    }

    #[test]
    fn dashboard_totals_treat_every_non_warning_severity_as_an_error() {
        static PLATFORM: std::sync::Once = std::sync::Once::new();
        PLATFORM.call_once(i_slint_backend_testing::init_no_event_loop);

        let report = crate::umbriel::ValidateReport {
            valid: false,
            diagnostics: vec![
                crate::umbriel::Diagnostic {
                    severity: "fatal".to_string(),
                    message: "future severity".to_string(),
                    file: None,
                    line: None,
                    column: None,
                },
                crate::umbriel::Diagnostic {
                    severity: "warning".to_string(),
                    message: "unused option".to_string(),
                    file: None,
                    line: None,
                    column: None,
                },
            ],
        };
        let blocking = crate::edit::blocking_diagnostics(&report)
            .expect("only a report with no blocking rows may pass the write gate");
        assert_eq!(
            blocking.len(),
            1,
            "the fatal row must block and the warning must not: {blocking:?}"
        );

        let mut state = keybind_state("");
        state.current_section = "dashboard".to_string();
        state.diagnostics = report
            .diagnostics
            .iter()
            .map(|issue| {
                super::diag(
                    &issue.severity,
                    issue.message.clone(),
                    String::new(),
                    String::new(),
                    0,
                )
            })
            .collect();
        let app = super::App {
            inner: std::rc::Rc::new(std::cell::RefCell::new(state)),
            groups_model: std::rc::Rc::new(slint::VecModel::default()),
            action_args_model: std::rc::Rc::new(slint::VecModel::default()),
            raw_highlight: std::rc::Rc::new(std::cell::RefCell::new(
                super::RawHighlightCache::default(),
            )),
        };
        let ui = super::AppWindow::new().expect("AppWindow");

        let snapshot = app.snapshot(&ui);

        assert_eq!(
            snapshot.diagnostics_line, "1 error, 1 warning",
            "the dashboard must count the fatal row as an error, matching what blocks a save: {:?}",
            snapshot.diagnostics_line
        );
        assert_eq!(
            snapshot.diagnostics_line,
            format!(
                "{} error{}, {} warning{}",
                blocking.len(),
                if blocking.len() == 1 { "" } else { "s" },
                report.diagnostics.len() - blocking.len(),
                if report.diagnostics.len() - blocking.len() == 1 {
                    ""
                } else {
                    "s"
                }
            ),
            "the dashboard totals must agree with the write gate: {report:?}"
        );
    }

    // Wheel-chord recording. `chord_from_wheel` and `WheelDirection` do not
    // exist yet, so this block is the intended red state; the implementation
    // lane adds them without changing these assertions.

    #[test]
    fn chord_from_wheel_maps_every_direction() {
        assert_eq!(
            super::chord_from_wheel(super::WheelDirection::Up, false, false, false, true),
            Some("Mod+WheelUp".to_string())
        );
        assert_eq!(
            super::chord_from_wheel(super::WheelDirection::Down, false, false, false, true),
            Some("Mod+WheelDown".to_string())
        );
        assert_eq!(
            super::chord_from_wheel(super::WheelDirection::Left, false, false, false, true),
            Some("Mod+WheelLeft".to_string())
        );
        assert_eq!(
            super::chord_from_wheel(super::WheelDirection::Right, false, false, false, true),
            Some("Mod+WheelRight".to_string())
        );
    }

    #[test]
    fn chord_from_wheel_orders_modifiers_like_keyboard_chords() {
        // `chord_from_event` emits Mod, Ctrl, Alt, Shift in that order; wheel
        // chords must not drift from it.
        let keyboard = match super::chord_from_event("e", true, true, true, true) {
            super::ChordResult::Chord(chord) => chord,
            other => panic!("expected a chord, got {other:?}"),
        };
        let modifiers = keyboard
            .strip_suffix('E')
            .expect("keyboard chord ends with its key");
        assert_eq!(
            super::chord_from_wheel(super::WheelDirection::Down, true, true, true, true),
            Some("Mod+Ctrl+Alt+Shift+WheelDown".to_string())
        );
        assert_eq!(
            super::chord_from_wheel(super::WheelDirection::Down, true, true, true, true),
            Some(format!("{modifiers}WheelDown"))
        );
    }

    #[test]
    fn chord_from_wheel_requires_a_modifier() {
        assert_eq!(
            super::chord_from_wheel(super::WheelDirection::Up, false, false, false, false),
            None
        );
        assert_eq!(
            super::chord_from_wheel(super::WheelDirection::Down, false, false, false, false),
            None
        );
        assert_eq!(
            super::chord_from_wheel(super::WheelDirection::Left, false, false, false, false),
            None
        );
        assert_eq!(
            super::chord_from_wheel(super::WheelDirection::Right, false, false, false, false),
            None
        );
    }

    #[test]
    fn chord_from_wheel_normalizes_for_conflict_detection() {
        // A recorded wheel chord reaches conflict detection through the same
        // parser as a keyboard chord, so it must normalize like one.
        for (direction, expected) in [
            (super::WheelDirection::Up, "super+wheelup"),
            (super::WheelDirection::Down, "super+wheeldown"),
            (super::WheelDirection::Left, "super+wheelleft"),
            (super::WheelDirection::Right, "super+wheelright"),
        ] {
            let chord =
                super::chord_from_wheel(direction, false, false, false, true).expect("wheel chord");
            assert_eq!(normalize_chord(&chord, "Super").as_deref(), Some(expected));
        }
        let chord = super::chord_from_wheel(super::WheelDirection::Down, false, true, true, false)
            .expect("ctrl+shift wheel chord");
        assert_eq!(
            normalize_chord(&chord, "Super").as_deref(),
            Some("ctrl+shift+wheeldown")
        );
        // The recorder's chord must normalize exactly like the keyboard spelling
        // of the same chord, so conflict detection groups them.
        assert_eq!(
            normalize_chord(&chord, "Super"),
            normalize_chord("Ctrl+Shift+WheelDown", "Super")
        );
    }

    #[test]
    fn build_sections_agrees_with_section_group_for_every_section() {
        let state = keybind_state("[general]\n");
        let sections = super::build_sections(&state, false);

        // Walk the emitted list, tracking the header in effect. Every row must be filed
        // under the group `metadata::section_group` reports for it, so a row that quietly
        // joins another group (as Raw TOML joining System once did) fails here.
        let mut current_group: Option<&str> = None;
        let mut filed: Vec<(&str, &str)> = Vec::new();
        for section in &sections {
            if section.show_header {
                current_group = Some(section.label.as_str());
                continue;
            }
            let id = section.id.as_str();
            let expected = crate::metadata::section_group(id);
            let actual = current_group.unwrap_or_else(|| {
                panic!("section {id} was emitted under no group header");
            });
            assert_eq!(
                actual, expected,
                "section {id} is filed under {actual} in the sidebar, but \
                 metadata::section_group reports {expected}; keep build_sections in step \
                 with the section metadata",
            );
            filed.push((id, actual));
        }

        let group_of = |id: &str| {
            filed
                .iter()
                .find(|(section, _)| *section == id)
                .map(|(_, group)| *group)
                .unwrap_or_else(|| panic!("missing section {id}"))
        };
        assert_eq!(group_of("default_apps"), "System");
        assert_eq!(group_of("raw"), "Advanced");
    }
}
