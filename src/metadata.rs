use std::collections::HashMap;
use std::sync::OnceLock;

use crate::schema::OptionDef;
use toml::Value;

/// Sidebar order. Sections not listed here are appended alphabetically.
pub fn section_order() -> &'static [&'static str] {
    &[
        "dashboard",
        "general",
        "appearance",
        "colors",
        "animation",
        "effects",
        "layout",
        "input",
        "output",
        "keybinds",
        "window_rule",
        "layer_rule",
        "workspace",
        "workspaces",
        "scratchpad",
        "hot_corners",
        "overview",
        "security_context_rule",
        "environment",
        "events",
        "screencast",
        "routing",
        "include",
        "drm",
        "diagnostics",
        "about",
    ]
}

pub fn section_group(id: &str) -> &'static str {
    match id {
        "dashboard" | "general" => "Overview",
        "appearance" | "colors" | "animation" | "effects" | "layout" => "Appearance",
        "input" | "output" | "keybinds" => "Input & Output",
        "window_rule" | "layer_rule" | "workspace" | "workspaces" | "scratchpad"
        | "hot_corners" => "Rules",
        "overview"
        | "security_context_rule"
        | "environment"
        | "events"
        | "screencast"
        | "routing"
        | "include"
        | "drm"
        | "default_apps"
        | "diagnostics"
        | "about" => "System",
        "raw" => "Advanced",
        _ => "Other",
    }
}

pub fn section_label(id: &str) -> String {
    match id {
        "dashboard" => "Dashboard".into(),
        "diagnostics" => "Diagnostics".into(),
        "about" => "About".into(),
        "general" => "General".into(),
        "appearance" => "Appearance".into(),
        "colors" => "Colors".into(),
        "animation" => "Animation".into(),
        "effects" => "Effects".into(),
        "layout" => "Layout".into(),
        "input" => "Input".into(),
        "output" => "Outputs".into(),
        "keybinds" => "Keybinds".into(),
        "window_rule" => "Window Rules".into(),
        "layer_rule" => "Layer Rules".into(),
        "workspace" => "Workspace Rules".into(),
        "workspaces" => "Workspaces".into(),
        "scratchpad" => "Scratchpads".into(),
        "hot_corners" => "Hot Corners".into(),
        "overview" => "Overview".into(),
        "security_context_rule" => "Security Context".into(),
        "environment" => "Environment".into(),
        "events" => "Lid & Events".into(),
        "screencast" => "Screencast".into(),
        "include" => "Includes".into(),
        "routing" => "File Routing".into(),
        "drm" => "DRM".into(),
        "default_apps" => "Default Apps".into(),
        other => humanize(other),
    }
}

pub fn is_advanced(path: &str) -> bool {
    let section = path.split(['.', '[']).next().unwrap_or("");
    if matches!(
        section,
        "drm" | "include" | "security_context_rule" | "environment" | "events" | "screencast"
    ) {
        return true;
    }

    path.starts_with("input.device.")
        || path.starts_with("input.device[].")
        || path.starts_with("input.tablet.")
        || path.starts_with("animation.windows_drag.")
        || path.contains("button_glyph")
        || path.contains("button_size")
        || path.contains("button_corner_radius")
        || path.contains("calibration")
        || path.contains("matrix")
        || path.contains("nvidia")
        || path.contains("xwayland_")
        || path.ends_with("sdr_gamut")
        || path.ends_with("sdr_transfer")
        || path.ends_with("sdr_white")
        || path.ends_with("color_profile")
        || path.ends_with("bit_depth")
}

pub fn group(path: &str) -> String {
    let section = path.split(['.', '[']).next().unwrap_or("");
    let rest = path
        .strip_prefix(section)
        .unwrap_or(path)
        .trim_start_matches('.')
        .trim_start_matches("[].")
        .trim_start_matches('.');

    if rest.is_empty() || rest == "[]" {
        return section_label(section);
    }

    let mut segments: Vec<&str> = rest.split('.').collect();
    segments.pop(); // the leaf itself

    if segments.is_empty() {
        return match section {
            "window_rule" | "layer_rule" | "workspace" | "scratchpad" => "Behavior".into(),
            "output" => "Output".into(),
            "keybinds" => "Keybind".into(),
            "effects" => "Effects".into(),
            _ => section_label(section),
        };
    }

    if section == "window_rule" && segments.first() == Some(&"match") {
        return "Match".into();
    }
    if section == "layer_rule" && segments.first() == Some(&"match") {
        return "Match".into();
    }
    if section == "workspace" && segments.first() == Some(&"layout") && segments.len() == 1 {
        return "Layout".into();
    }
    if section == "security_context_rule" && segments.first() == Some(&"match") {
        return "Match".into();
    }

    let last = segments.last().copied().unwrap_or(rest);
    humanize(last)
}

pub fn label(path: &str) -> String {
    let last = path.rsplit('.').next().unwrap_or(path);
    if last == "<name>" {
        return match path.split('.').next().unwrap_or("") {
            "environment" => "Variable".into(),
            "keybinds" => "Keybind".into(),
            "effects" => "Entry".into(),
            _ => "Entry".into(),
        };
    }
    if path == "keybinds.<name>" {
        return "Keybind".into();
    }
    if path == "environment.<name>" {
        return "Variable".into();
    }
    if path == "output.<name>" {
        return "Output".into();
    }
    // The display mode and the workspace layout mode sit next to each other in
    // an output card, so `layout.mode` cannot share the plain "Mode" label.
    if path == "output.<name>.layout.mode" {
        return "Layout mode".into();
    }
    if path == "effects.pool.<name>" {
        return "Pool".into();
    }
    if path == "effects.preset.<name>" {
        return "Preset".into();
    }

    match last {
        "app_id" => "Application ID".into(),
        "xdg_tag" => "XDG Tag".into(),
        "mod_key" => "Mod key".into(),
        "numlock_toggle" => "NumLock".into(),
        "xwayland" => "XWayland".into(),
        "xwayland_native_resolution" => "XWayland native resolution".into(),
        "xwayland_xsettings" => "XWayland XSETTINGS".into(),
        "xwayland_primary_output" => "X11 primary output".into(),
        "nvidia_sync_workaround" => "NVIDIA sync workaround".into(),
        "prefer_no_csd" => "Prefer server-side decorations".into(),
        "opaque_fullscreen" => "Opaque fullscreen".into(),
        "drag_opacity" => "Drag opacity".into(),
        "focus_on_activate" => "Focus on activate".into(),
        "attach_modal_dialogs" => "Attach modal dialogs".into(),
        "honor_restored_maximize" => "Honor restored maximize".into(),
        "vrr" => "Variable refresh rate".into(),
        "hdr" => "HDR".into(),
        "sdr_white" => "SDR white".into(),
        "sdr_gamut" => "SDR gamut".into(),
        "sdr_transfer" => "SDR transfer".into(),
        "hdr_active" => "HDR active".into(),
        "blur_ignore_alpha" => "Blur ignore alpha".into(),
        "blur_optimized" => "Optimized blur".into(),
        "blur_popups" => "Blur popups".into(),
        "border_color_focused" => "Focused border color".into(),
        "border_color_unfocused" => "Unfocused border color".into(),
        "border_color_outer" => "Outer border color".into(),
        "default_floating_size" => "Default floating size".into(),
        "default_floating_size_px" => "Default floating size (px)".into(),
        "default_position" => "Default position".into(),
        "default_scrolling_column" => "Default scrolling column".into(),
        "default_scrolling_column_order" => "Column order".into(),
        "default_scrolling_extent" => "Default extent".into(),
        "default_scrolling_extent_px" => "Default extent (px)".into(),
        "default_workspace" => "Default workspace".into(),
        "allow_shortcuts_inhibit" => "Allow shortcuts inhibit".into(),
        "allow_when_inhibited" => "Allow when inhibited".into(),
        "allow_when_locked" => "Allow when locked".into(),
        "cooldown_ms" => "Cooldown".into(),
        "hide_when_empty" => "Hide when empty".into(),
        "spawn_when_empty" => "Spawn when empty".into(),
        "proportional_size" => "Proportional size".into(),
        "workspace_axis" => "Workspace axis".into(),
        "screen_effect" => "Screen effect".into(),
        "screen_cast_effect" => "Screen cast effect".into(),
        "scroll_factor_horizontal" => "Horizontal scroll factor".into(),
        "scroll_factor_vertical" => "Vertical scroll factor".into(),
        "scroll_factor" => "Scroll factor".into(),
        "shortcut_keys" => "Shortcut keys".into(),
        "workspace_wallpaper" => "Workspace wallpaper".into(),
        "disable_dynamic_confirmation" => "Disable dynamic confirmation".into(),
        "lid_close" => "On lid close".into(),
        "lid_open" => "On lid open".into(),
        "empty_above" => "Empty workspaces above".into(),
        "back_and_forth" => "Back and forth".into(),
        "ignored_devices" => "Ignored devices".into(),
        "ignored_pci_addresses" => "Ignored PCI addresses".into(),
        "max_fps" => "Maximum FPS".into(),
        "border_unfocused" => "Border when unfocused".into(),
        "in_capture" => "In capture".into(),
        "default_display" => "Default display".into(),
        "new_tab_position" => "New tab position".into(),
        "middle_click_closes" => "Middle click closes".into(),
        "scroll_switches_tabs" => "Scroll switches tabs".into(),
        "wrap_focus" => "Wrap focus".into(),
        "center_focused" => "Center focused".into(),
        "center_on_overview_select" => "Center on overview select".into(),
        "center_underfull_strip" => "Center underfull strip".into(),
        "new_exits_fullscreen" => "New window exits fullscreen".into(),
        "new_toward_cursor" => "New window toward cursor".into(),
        "preserve_split" => "Preserve split".into(),
        "new_becomes_master" => "New window becomes master".into(),
        "new_on_top" => "New window on top".into(),
        "default_width_fraction" => "Default width fraction".into(),
        "drop_zones" => "Drop zones".into(),
        "client_maximize" => "Client maximize".into(),
        "extent_presets" => "Extent presets".into(),
        "default_extent_fraction" => "Default extent".into(),
        "background_blur" => "Background blur".into(),
        "shortcuts" => "Shortcuts".into(),
        "zoom" => "Zoom".into(),
        "anchor" => "Anchor".into(),
        "x" => "X offset".into(),
        "y" => "Y offset".into(),
        "width" => "Width".into(),
        "height" => "Height".into(),
        other => humanize(other),
    }
}

pub fn type_label(option: &OptionDef) -> String {
    match option.format.as_deref() {
        Some("path") => "Path".into(),
        Some("curve") => "Curve".into(),
        Some("action") => "Action".into(),
        Some("effect") => "Effect".into(),
        Some("regex") => "Regex".into(),
        Some("output_mode") => "Output mode".into(),
        Some("bezier") => "Bezier".into(),
        Some("pci_address") => "PCI address".into(),
        Some("accel_profile") => "Profile".into(),
        _ => match option.type_name.as_str() {
            "bool" => "Toggle".into(),
            "int" | "float" => "Number".into(),
            "string" => "Text".into(),
            "enum" => "Choice".into(),
            "color" => "Color".into(),
            "string_array" => "List".into(),
            "int_array" | "float_array" => "Array".into(),
            "int_or_string_array" => "List".into(),
            "map" => "Map".into(),
            "array_of_tables" => "Rules".into(),
            "table" => "Table".into(),
            "string_or_string_array" => "Text or list".into(),
            "enum_or_array" => "Choices".into(),
            "int_or_string" => "Number or text".into(),
            "float_or_table" => "Number or table".into(),
            "string_or_table" => "Text or table".into(),
            other => humanize(other),
        },
    }
}

pub fn kind(option: &OptionDef, value: Option<&Value>) -> &'static str {
    if option.type_name == "bool" {
        let enabled = value
            .and_then(Value::as_bool)
            .or_else(|| option.default.as_ref().and_then(serde_json::Value::as_bool))
            .unwrap_or(false);
        return if enabled { "bool-on" } else { "bool-off" };
    }
    match option.format.as_deref() {
        Some("path") => return "path",
        Some("curve") => return "curve",
        Some("action") => return "action",
        Some("effect") => return "effect",
        _ => {}
    }
    match option.type_name.as_str() {
        "color" => "color",
        "enum" | "enum_or_array" => "enum",
        "string_array" | "int_array" | "float_array" | "int_or_string_array" => "list",
        "map" | "array_of_tables" | "table" => "table",
        "int" | "float" => "number",
        "float_or_table" => "number",
        _ => "text",
    }
}

pub fn unit(path: &str) -> &'static str {
    if path.ends_with("_ms") {
        " ms"
    } else if path.ends_with("_px") {
        " px"
    } else if path.ends_with("_fps") {
        " fps"
    } else if path.ends_with(".scale") {
        "×"
    } else if path.ends_with("sdr_white") {
        " nits"
    } else {
        ""
    }
}

pub fn description(path: &str, option: &OptionDef) -> String {
    if let Some(text) = full_description(path) {
        return text.to_string();
    }
    if let Some(suffix) = option.suffix_after_rule()
        && let Some(text) = rule_description(suffix)
    {
        return text.to_string();
    }
    if let Some(text) = generated_description(path) {
        return text.clone();
    }
    if let Some(last) = path.rsplit('.').next()
        && let Some(text) = common_description(last)
    {
        return text.to_string();
    }
    if !option.values.is_empty() {
        let values = option
            .values
            .iter()
            .take(6)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let more = if option.values.len() > 6 { ", …" } else { "" };
        return format!("One of: {values}{more}.");
    }
    match option.format.as_deref() {
        Some("path") => {
            return "File or directory path; ~ and environment variables are expanded.".into();
        }
        Some("curve") => {
            return "Animation curve: a named curve, spring:stiffness,damping, or bezier.".into();
        }
        Some("action") => return "An Umbriel action, optionally followed by arguments.".into(),
        Some("effect") => return "An effect preset or pool name.".into(),
        Some("regex") => return "An ECMAScript regular expression.".into(),
        Some("output_mode") => return "An output mode such as 2560x1440@165.".into(),
        _ => {}
    }
    match option.type_name.as_str() {
        "bool" => "Enable or disable this option.".into(),
        "int" | "float" => match (option.min, option.max) {
            (Some(min), Some(max)) => format!(
                "Numeric value from {} to {}.",
                trim_number(min),
                trim_number(max)
            ),
            _ => "Numeric value for this option.".into(),
        },
        "float_or_table" => {
            "A number, or a table of horizontal and vertical values edited in Raw TOML.".into()
        }
        "string" => "Text value for this option.".into(),
        "color" => "Color in #RRGGBBAA form.".into(),
        "string_array" => "A list of strings.".into(),
        "int_array" | "float_array" => "An array of numbers.".into(),
        "int_or_string_array" => "A list of positions or names.".into(),
        "map" => "A table of named entries.".into(),
        "array_of_tables" => "A list of rule tables.".into(),
        _ => "Umbriel configuration option. See the documentation for details.".into(),
    }
}

/// The generated description asset, parsed once.
struct GeneratedMetadata {
    revision: String,
    commit_date: String,
    descriptions: HashMap<String, String>,
}

fn generated() -> &'static GeneratedMetadata {
    static GENERATED: OnceLock<GeneratedMetadata> = OnceLock::new();
    GENERATED.get_or_init(|| {
        let value: serde_json::Value =
            serde_json::from_str(include_str!("../assets/metadata.generated.json"))
                .unwrap_or(serde_json::Value::Null);
        let text = |key: &str| {
            value
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let descriptions = value
            .get("descriptions")
            .and_then(serde_json::Value::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(key, value)| {
                        value.as_str().map(|text| (key.clone(), text.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        GeneratedMetadata {
            revision: text("umbriel_revision"),
            commit_date: text("umbriel_commit_date"),
            descriptions,
        }
    })
}

/// The Umbriel revision the description asset was generated from.
pub fn generated_revision() -> &'static str {
    &generated().revision
}

/// The committer date of [`generated_revision`], as an ISO date.
pub fn generated_commit_date() -> &'static str {
    &generated().commit_date
}

fn generated_description(path: &str) -> Option<&'static String> {
    generated().descriptions.get(path)
}

fn trim_number(value: f64) -> String {
    let mut text = format!("{value:.3}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

fn full_description(path: &str) -> Option<&'static str> {
    Some(match path {
        "general.autostart" => "Commands started once when the session starts.",
        "general.mod_key" => "Modifier represented by Mod in keybinds.",
        "general.show_cheatsheet" => "Show the keybind cheatsheet at startup.",
        "general.focus_on_activate" => {
            "Let applications focus and reveal their target when they ask."
        }
        "general.attach_modal_dialogs" => "Keep modal dialogs attached to their parent window.",
        "general.honor_restored_maximize" => "Honor maximize requests made while a window opens.",
        "general.xwayland" => "Start Xwayland lazily for X11 applications. Requires a restart.",
        "general.xwayland_native_resolution" => {
            "Show outputs to X11 apps at their physical resolution."
        }
        "general.xwayland_xsettings" => {
            "Publish scale and cursor settings to X11 apps through XSETTINGS."
        }
        "general.xwayland_primary_output" => {
            "Connector or monitor identity X11 should treat as primary."
        }
        "general.nvidia_sync_workaround" => {
            "Wait for GPU completion on NVIDIA outputs without explicit sync."
        }

        "appearance.prefer_no_csd" => {
            "Prefer Umbriel's server-side decorations over client-side ones."
        }
        "appearance.corner_radius" => "Rounded window corner radius in logical pixels.",
        "appearance.border_width" => "Focused window border width in logical pixels.",
        "appearance.outer_border_width" => "Outer border width around decorated windows.",
        "appearance.drag_opacity" => "Opacity of a window while it is being dragged.",
        "appearance.opaque_fullscreen" => "Make fullscreen windows fully opaque.",
        "appearance.blur.enabled" => "Enable background blur for windows and layer surfaces.",
        "appearance.blur.optimized" => "Use the cheaper blur path. Ignored by rules that opt out.",
        "appearance.blur.passes" => "Number of blur passes. More passes cost more GPU time.",
        "appearance.blur.radius" => "Blur radius in logical pixels.",
        "appearance.blur.noise" => "Film grain mixed into the blur to hide banding.",
        "appearance.blur.brightness" => "Brightness multiplier applied to blurred content.",
        "appearance.blur.contrast" => "Contrast multiplier applied to blurred content.",
        "appearance.blur.saturation" => "Saturation multiplier applied to blurred content.",
        "appearance.shadow.enabled" => "Draw shadows behind windows.",
        "appearance.shadow.softness" => "Shadow softness in logical pixels.",
        "appearance.shadow.offset_x" => "Horizontal shadow offset.",
        "appearance.shadow.offset_y" => "Vertical shadow offset.",
        "appearance.title_bar.mode" => {
            "When to show the title bar: off, negotiated, on, or forced."
        }
        "appearance.title_bar.height" => "Title bar height in logical pixels.",
        "appearance.title_bar.font" => "Font used by the title bar.",
        "appearance.title_bar.button_position" => "Put window buttons on the left or right.",
        "appearance.title_bar.buttons" => "Buttons to show, from the title outward.",
        "appearance.title_bar.button_glyph" => {
            "When to draw minimize, maximize, and close symbols."
        }
        "appearance.title_bar.button_background" => {
            "Draw colored backgrounds behind title bar buttons."
        }
        "appearance.tab_bar.style" => "Draw tabs as titles or as a thin indicator.",
        "appearance.tab_bar.height" => "Tab bar height in logical pixels.",
        "appearance.tab_bar.visible" => "Show tab bars. Tabs keep working when hidden.",
        "appearance.tab_bar.hide_when_single" => "Hide a tab bar when the group has only one tab.",
        "appearance.tab_bar.max_tabs" => "Maximum visible tab slots before scrolling.",
        "appearance.tab_bar.overflow" => "Scroll extra tabs or shrink them to fit.",

        "layout.mode" => "Default layout for workspaces: scrolling, dwindle, master, or stacking.",
        "layout.gap" => "Gap between tiled windows and the usable area, in logical pixels.",
        "layout.client_maximize" => "What a window's own maximize button does.",
        "layout.extent_presets" => "Preset column extents cycled by window-extent actions.",
        "layout.scrolling.default_extent_fraction" => {
            "Starting width of a scrolling-layout window."
        }
        "layout.scrolling.center_on_overview_select" => {
            "Center the selected window when leaving the overview."
        }
        "layout.scrolling.center_focused" => "When to center the focused scrolling column.",
        "layout.scrolling.center_underfull_strip" => {
            "Center a strip that does not fill the viewport."
        }
        "layout.stacking.drop_zones" => "Show edge and corner drop zones in the stacking layout.",
        "layout.tabs.default_display" => "Show new tab groups stacked or as a tab bar.",
        "layout.tabs.new_tab_position" => "Where a new tab is inserted.",
        "layout.tabs.middle_click_closes" => "Close a tab with a middle click.",
        "layout.tabs.scroll_switches_tabs" => "Switch tabs with the scroll wheel.",
        "layout.tabs.wrap_focus" => "Wrap tab focus at the ends.",

        "input.keyboard.numlock_toggle" => "Enable NumLock on the first physical keyboard.",
        "input.cursor.theme" => "Cursor theme name.",
        "input.cursor.size" => "Cursor size in logical pixels.",
        "input.focus.follows_mouse" => "Focus follows the pointer: off, sloppy, or always.",
        "input.touchpad.enabled" => "Enable the touchpad.",
        "input.touchpad.natural_scroll" => "Use natural (content-follows-finger) scrolling.",
        "input.touchpad.tap" => "Tap to click.",
        "input.touchpad.tap_button_map" => "Which physical button a tap maps to.",
        "input.touchpad.scroll_method" => "How two-finger scrolling is recognized.",
        "input.touchpad.accel_profile" => "Pointer acceleration profile.",
        "input.touchpad.accel_speed" => "Pointer acceleration speed.",
        "input.touchpad.disable_while_typing" => "Disable the touchpad briefly while typing.",
        "input.mouse.accel_profile" => "Pointer acceleration profile.",
        "input.mouse.accel_speed" => "Pointer acceleration speed.",
        "input.touch.enabled" => "Enable touch input.",
        "input.touch.map_to_output" => "Confine touch input to one output.",

        "animation.enabled" => "Master switch for compositor animations.",
        "animation.duration_ms" => "Default animation duration in milliseconds.",
        "animation.curve" => "Default animation curve.",
        "animation.windows_in.style" => "How new windows appear.",
        "animation.windows_in.scale" => "Starting scale for pop-in window animations.",
        "animation.windows_out.style" => "How closing windows disappear.",
        "animation.windows_opacity.enabled" => "Fade window opacity when focus changes.",
        "animation.workspaces.style" => "How workspace switches are animated.",
        "animation.workspaces.effect" => "Bundled effect used by the workspace reveal style.",
        "animation.overview.enabled" => "Animate the overview.",
        "animation.dialogs.dim" => "Dim the parent window behind an attached modal dialog.",
        "animation.scratchpad.dim" => "Dim the desktop behind an open scratchpad.",
        "animation.scratchpad.blur" => "Blur the desktop behind an open scratchpad.",
        "animation.dim_unfocused.enabled" => "Dim unfocused windows.",
        "animation.layers.enabled" => "Animate layer-shell surfaces. Usually off with Noctalia.",

        "effects.border" => "Border effect preset or pool for windows.",
        "effects.window" => "Window effect preset or pool.",
        "effects.screen" => "Screen effect preset or pool.",
        "effects.cursor" => "Cursor effect preset.",
        "effects.border_unfocused" => "Draw the selected border effect on unfocused windows too.",
        "effects.in_capture" => "Draw effects in screen captures.",
        "effects.max_fps" => "Upper bound for effect animation FPS.",

        "overview.background_blur" => "Blur the background behind the overview.",
        "overview.zoom" => "Overview zoom level.",
        "overview.shortcuts" => "Show shortcut hints in the overview.",
        "overview.workspace_wallpaper" => "Show the wallpaper behind each workspace preview.",

        "hot_corners.top_left.enabled" => "Enable the top-left hot corner.",
        "hot_corners.top_right.enabled" => "Enable the top-right hot corner.",
        "hot_corners.bottom_left.enabled" => "Enable the bottom-left hot corner.",
        "hot_corners.bottom_right.enabled" => "Enable the bottom-right hot corner.",
        "hot_corners.top_left.delay_ms" => "Delay before the top-left action fires.",
        "hot_corners.top_left.action" => "Action to run at the top-left corner.",
        "hot_corners.top_right.action" => "Action to run at the top-right corner.",
        "hot_corners.bottom_left.action" => "Action to run at the bottom-left corner.",
        "hot_corners.bottom_right.action" => "Action to run at the bottom-right corner.",

        "workspaces.back_and_forth" => "Make workspace switching remember the previous workspace.",
        "workspaces.empty_above" => "Keep empty workspaces above occupied ones.",

        "events.lid_close" => "Command run when the laptop lid closes.",
        "events.lid_open" => "Command run when the laptop lid opens.",
        "screencast.disable_dynamic_confirmation" => {
            "Allow screencast target changes without confirmation."
        }

        "include.files" => "Required files merged before this file.",
        "include.optional.files" => {
            "Optional files merged before this file; missing files are ignored."
        }

        "drm.ignored_devices" => "DRM devices Umbriel should not use.",
        "drm.ignored_pci_addresses" => "PCI addresses of DRM devices Umbriel should not use.",

        "colors.border.focused" => "Border color of the focused window.",
        "colors.border.unfocused" => "Border color of unfocused windows.",
        "colors.border.outer" => "Outer border color around decorated windows.",
        "colors.title_bar.close" => "Background color of the close button.",
        "colors.title_bar.maximize" => "Background color of the maximize button.",
        "colors.title_bar.minimize" => "Background color of the minimize button.",
        "colors.title_bar.text" => "Title text color of the focused title bar.",
        "colors.title_bar.text_unfocused" => "Title text color of unfocused windows.",
        "colors.tab_bar.text" => "Title color of inactive, non-urgent tabs.",
        "colors.tab_bar.active_text" => "Title color of the active tab.",
        "colors.tab_bar.active_unfocused_text" => {
            "Title color of the active tab when its window is unfocused."
        }
        "colors.tab_bar.urgent_text" => "Title color of tabs requesting attention.",

        "workspace[].name" => "Name this workspace rule applies to.",
        "workspace[].output" => "Output this workspace rule applies to.",
        "workspace[].index" => "Workspace position this rule applies to.",

        "scratchpad[].name" => "Scratchpad name.",
        "scratchpad[].spawn_when_empty" => "Command run when an empty scratchpad is shown.",
        "scratchpad[].hide_when_empty" => "Hide the scratchpad when it has no windows.",
        "scratchpad[].proportional_size" => "Scale the scratchpad with the output.",

        "output.<name>.enabled" => "Include this output in the desktop.",
        "output.<name>.mode" => {
            "Output mode such as 2560x1440@165, highest_refresh, or highest_resolution."
        }
        "output.<name>.scale" => "Output scale factor.",
        "output.<name>.position" => "Output position in the global layout.",
        "output.<name>.transform" => "Rotate or flip the output.",
        "output.<name>.vrr" => "Variable refresh rate policy.",
        "output.<name>.hdr" => "HDR policy for this output.",
        "output.<name>.bit_depth" => "Requested color bit depth.",
        "output.<name>.color_profile" => "Color profile file for this output.",
        "output.<name>.tearing" => "Allow tearing for fullscreen windows.",
        "output.<name>.direct_scanout" => "Allow direct scanout of fullscreen windows.",
        "output.<name>.focus_at_startup" => "Place the pointer on this output at startup.",
        "output.<name>.workspaces" => {
            "Workspace inventory: dynamic, a fixed count, or a named list."
        }
        "output.<name>.min_workspaces" => {
            "Raise the floor for dynamic workspaces; Umbriel rejects it with a fixed count or name \
             list."
        }

        "keybinds.<name>" => "Key chord and the action it runs.",
        "keybinds.<name>.action" => "Action to run.",
        "keybinds.<name>.submap" => {
            "Submap transition applied after this action (for example “reset”)."
        }
        "keybinds.<name>.repeat" => "Allow the binding to repeat while held.",
        "keybinds.<name>.cooldown_ms" => "Minimum time between activations.",
        "keybinds.<name>.allow_when_locked" => "Allow this binding while the session is locked.",
        "keybinds.<name>.allow_when_inhibited" => {
            "Allow this binding while shortcuts are inhibited."
        }

        "environment.<name>" => "Environment variable applied to Umbriel and its children.",

        _ => return None,
    })
}

fn rule_description(suffix: &str) -> Option<&'static str> {
    Some(match suffix {
        "match.app_id" => "Application ID regex, or a list of regexes.",
        "match.title" => "Window title regex, or a list of regexes.",
        "match.xdg_tag" => "XDG tag regex, or a list of regexes.",
        "match.namespace" => "Layer namespace regex, or a list of regexes.",
        "match.layout" => {
            "The workspace layout: scrolling, dwindle, master, or stacking. A window without a \
             workspace does not match."
        }
        "match.content_type" => "Content type this rule applies to.",
        "match.layer" => "Layer-shell layer this rule applies to.",
        "match.is_alone" => {
            "Alone in its workspace's tiled layout: the only tiled window, or every window in the \
             only occupied column of a scrolling workspace. Floating windows do not count."
        }
        "match.is_floating" => "Match only floating windows.",
        "match.is_dialog" => "Match only dialogs.",
        "match.is_focused" => "Match only the focused window.",
        "match.is_only_window" => {
            "The only window on its workspace. Floating and minimized windows count; pinned \
             and scratchpad windows do not."
        }
        "match.is_pinned" => "Match only pinned windows.",
        "match.is_scratchpad" => "Match only scratchpad windows.",
        "match.is_maximized_to_edges" => "Match only windows maximized to the edges.",
        "match.sandbox_engine" => "Sandbox engine regex, or a list of regexes.",
        "layout.mode" => "Layout mode for this workspace: scrolling, dwindle, master, or stacking.",
        "allow_globals" => "Security globals this context may bind.",
        "blur" => "Blur the surface behind matching windows or layers.",
        "blur_ignore_alpha" => "Skip blur where surface alpha is below this value.",
        "blur_optimized" => "Use the cheaper blur path for this rule.",
        "blur_popups" => "Blur popups belonging to matching surfaces.",
        "dim_behind" => "Dim the windows behind this match.",
        "opacity" => "Window opacity, from 0.0 to 1.0.",
        "default_fullscreen" => "Open matching windows fullscreen.",
        "default_output" => "Send matching windows to this output.",
        "default_pinned" => "Pin matching windows above others.",
        "default_scratchpad" => "Place matching windows in this scratchpad.",
        "default_workspace" => "Send matching windows to this workspace.",
        "default_column_display" => "Show matching columns stacked or as tabs.",
        "default_scrolling_column" => "Place matching windows in this scrolling column.",
        "default_scrolling_column_order" => "Order of the target scrolling column.",
        "default_floating_size.width" => "Floating width as a fraction of the usable area.",
        "default_floating_size.height" => "Floating height as a fraction of the usable area.",
        "default_floating_size_px.width" => "Floating width in logical pixels.",
        "default_floating_size_px.height" => "Floating height in logical pixels.",
        "default_position.anchor" => "Anchor for the initial floating position.",
        "default_position.x" => "Horizontal offset from the anchor.",
        "default_position.y" => "Vertical offset from the anchor.",
        "border_color_focused" => "Border color while the window is focused.",
        "border_color_unfocused" => "Border color while the window is unfocused.",
        "border_color_outer" => "Outer border color.",
        "border_width" => "Border width override, in logical pixels.",
        "outer_border_width" => "Outer border width in logical pixels.",
        "corner_radius" => "Corner radius override, in logical pixels.",
        "shadow" => "Draw a shadow behind matching windows.",
        "window_effect" => "Window effect preset or pool.",
        "border_effect" => "Border effect preset or pool.",
        "tearing" => "Allow tearing for matching windows.",
        "vrr" => "Variable refresh rate policy for matching windows.",
        "hdr" => "HDR policy for matching windows.",
        "focus_on_activate" => "Focus matching windows when they request activation.",
        "allow_shortcuts_inhibit" => "Allow matching windows to inhibit shortcuts.",
        "block_capture" => "Exclude matching windows from screen capture.",
        "background_render" => "Render the window even while fully occluded.",
        "touchpad_scroll_factor" => "Touchpad scroll multiplier for matching windows.",
        _ => return None,
    })
}

fn common_description(leaf: &str) -> Option<&'static str> {
    Some(match leaf {
        "enabled" => "Enable or disable this behavior.",
        "opacity" => "Opacity, from 0.0 to 1.0.",
        "corner_radius" => "Corner radius in logical pixels.",
        "border_width" => "Border width in logical pixels.",
        "scale" => "Scale factor.",
        "duration_ms" => "Duration in milliseconds.",
        "delay_ms" => "Delay in milliseconds.",
        "curve" => "Animation curve.",
        "radius" => "Radius in logical pixels.",
        "offset_x" => "Horizontal offset in logical pixels.",
        "offset_y" => "Vertical offset in logical pixels.",
        "softness" => "Softness in logical pixels.",
        "gap" => "Gap in logical pixels.",
        "layout" => "Layout used by this workspace.",
        "position" => "Position or placement.",
        "transform" => "Rotation or flip.",
        "mode" => "Mode or preset.",
        "name" => "Name.",
        "output" => "Output selector.",
        "font" => "Font description.",
        "theme" => "Theme name.",
        "size" => "Size.",
        "width" => "Width.",
        "height" => "Height.",
        _ => return None,
    })
}

pub fn humanize(input: &str) -> String {
    let mut words = input
        .split(['_', '-', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| match word {
            "id" => "ID".to_string(),
            "xdg" => "XDG".to_string(),
            "hdr" => "HDR".to_string(),
            "vrr" => "VRR".to_string(),
            "drm" => "DRM".to_string(),
            "gpu" => "GPU".to_string(),
            "csd" => "CSD".to_string(),
            "ssd" => "SSD".to_string(),
            "dwt" => "DWT".to_string(),
            "px" => "px".to_string(),
            "ms" => "ms".to_string(),
            "fps" => "FPS".to_string(),
            "x11" => "X11".to_string(),
            "xwayland" => "XWayland".to_string(),
            "nvidia" => "NVIDIA".to_string(),
            "numlock" => "NumLock".to_string(),
            "sdr" => "SDR".to_string(),
            "ec" => "EC".to_string(),
            other => {
                let mut characters = other.chars();
                match characters.next() {
                    Some(first) => {
                        let mut word = first.to_uppercase().collect::<String>();
                        word.push_str(characters.as_str());
                        word
                    }
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>();

    if words.is_empty() {
        return input.to_string();
    }
    let mut out = words.remove(0);
    for word in words {
        out.push(' ');
        out.push_str(&word);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{description, label, section_group};
    use crate::schema::OptionDef;

    fn output_option(path: &str, type_name: &str, values: &[&str]) -> OptionDef {
        OptionDef {
            path: path.to_string(),
            type_name: type_name.to_string(),
            values: values.iter().map(|value| value.to_string()).collect(),
            min: None,
            max: None,
            format: None,
            default: None,
        }
    }

    #[test]
    fn output_workspaces_description_explains_the_inventory_not_selectors() {
        let option = output_option(
            "output.<name>.workspaces",
            "int_or_string_array",
            &["dynamic"],
        );
        let text = description(&option.path, &option);
        assert_ne!(
            text,
            "Inventory, layout, activity, occupancy, window count, focused window, urgency, \
             output, or focus"
        );
        assert!(!text.contains("occupancy"), "selector list leaked: {text}");
        assert!(
            text.contains("dynamic") && text.contains("named list"),
            "missing models: {text}"
        );
        assert!(
            text.len() <= 100,
            "description is {} characters: {text}",
            text.len()
        );
    }

    #[test]
    fn output_min_workspaces_description_notes_the_dynamic_only_rule() {
        let option = output_option("output.<name>.min_workspaces", "int", &[]);
        let text = description(&option.path, &option);
        assert!(text.contains("dynamic"), "missing dynamic scope: {text}");
        assert!(
            text.contains("rejects it"),
            "missing rejection for fixed inventories: {text}"
        );
    }

    #[test]
    fn curated_title_bar_and_tab_bar_colors_name_their_subject() {
        let cases = [
            (
                "colors.title_bar.close",
                "Background color of the close button.",
            ),
            (
                "colors.title_bar.maximize",
                "Background color of the maximize button.",
            ),
            (
                "colors.title_bar.minimize",
                "Background color of the minimize button.",
            ),
            (
                "colors.title_bar.text",
                "Title text color of the focused title bar.",
            ),
            (
                "colors.title_bar.text_unfocused",
                "Title text color of unfocused windows.",
            ),
            (
                "colors.tab_bar.text",
                "Title color of inactive, non-urgent tabs.",
            ),
            (
                "colors.tab_bar.active_text",
                "Title color of the active tab.",
            ),
            (
                "colors.tab_bar.active_unfocused_text",
                "Title color of the active tab when its window is unfocused.",
            ),
            (
                "colors.tab_bar.urgent_text",
                "Title color of tabs requesting attention.",
            ),
        ];
        for (path, expected) in cases {
            let option = output_option(path, "color", &[]);
            assert_eq!(description(path, &option), expected, "{path}");
        }
    }

    #[test]
    fn curated_runtime_descriptions_name_their_modes() {
        let cases = [
            (
                "appearance.title_bar.mode",
                "When to show the title bar: off, negotiated, on, or forced.",
            ),
            (
                "input.focus.follows_mouse",
                "Focus follows the pointer: off, sloppy, or always.",
            ),
            (
                "output.<name>.mode",
                "Output mode such as 2560x1440@165, highest_refresh, or highest_resolution.",
            ),
        ];
        for (path, expected) in cases {
            let option = output_option(path, "string", &[]);
            assert_eq!(description(path, &option), expected, "{path}");
        }
    }

    #[test]
    fn curated_window_rule_match_descriptions_state_the_implemented_behavior() {
        let cases = [
            (
                "window_rule[].match.is_alone",
                "Alone in its workspace's tiled layout: the only tiled window, or every \
                 window in the only occupied column of a scrolling workspace. Floating \
                 windows do not count.",
            ),
            (
                "window_rule[].match.is_only_window",
                "The only window on its workspace. Floating and minimized windows count; \
                 pinned and scratchpad windows do not.",
            ),
            (
                "window_rule[].match.layout",
                "The workspace layout: scrolling, dwindle, master, or stacking. A window \
                 without a workspace does not match.",
            ),
        ];
        for (path, expected) in cases {
            let option = output_option(path, "bool", &[]);
            assert_eq!(description(path, &option), expected, "{path}");
        }
    }

    #[test]
    fn section_groups_match_sidebar_layout() {
        for id in ["dashboard", "general"] {
            assert_eq!(section_group(id), "Overview");
        }
        for id in ["appearance", "colors", "animation", "effects", "layout"] {
            assert_eq!(section_group(id), "Appearance");
        }
        for id in ["input", "output", "keybinds"] {
            assert_eq!(section_group(id), "Input & Output");
        }
        for id in [
            "window_rule",
            "layer_rule",
            "workspace",
            "workspaces",
            "scratchpad",
            "hot_corners",
        ] {
            assert_eq!(section_group(id), "Rules");
        }
        for id in [
            "overview",
            "security_context_rule",
            "environment",
            "events",
            "screencast",
            "include",
            "drm",
            "default_apps",
            "diagnostics",
        ] {
            assert_eq!(section_group(id), "System");
        }
        assert_eq!(section_group("raw"), "Advanced");
        assert_eq!(section_group("unknown_section"), "Other");
    }

    #[test]
    fn output_output_mode_labels_are_distinct() {
        // The display mode, the workspace layout mode, and the placement sit
        // next to each other in one output card.
        assert_eq!(label("output.<name>.layout.mode"), "Layout mode");
        assert_eq!(label("output.<name>.mode"), "Mode");
        assert_eq!(label("output.<name>.position"), "Position");
    }

    #[test]
    fn screen_and_screencast_effects_have_distinct_labels() {
        let screen = label("output.<name>.screen_effect");
        let cast = label("output.<name>.screen_cast_effect");
        assert_ne!(
            screen, cast,
            "screen effect and screen cast effect share one label: {screen}"
        );
        assert!(!screen.is_empty(), "screen effect label is empty");
        assert!(!cast.is_empty(), "screen cast effect label is empty");
        assert_eq!(screen, "Screen effect");
        assert_eq!(cast, "Screen cast effect");
    }

    #[test]
    fn workspace_layout_mode_label_stays_mode() {
        // Journeys locate the workspace row by "Mode"; the output-scoped
        // rename must not leak into the workspace section.
        assert_eq!(label("workspace[<n>].layout.mode"), "Mode");
    }
}
