//! Config-option prerequisites.
//!
//! Some options only do something when another option is on. Rows that can
//! never apply are hidden; rows whose prerequisite lives in another file or is
//! decided at runtime stay visible with a short notice in their description.
//! A row that is explicitly configured (or has a pending edit) is never hidden,
//! so a hand-written config can always be inspected and changed.
//!
//! The table is static. Scope templates use named captures such as
//! `animation.<event>` or `window_rule[<n>]`; a dependent suffix is relative to
//! the scope. Evaluation never reads the filesystem and never writes config.

use std::collections::HashMap;

use toml::Value;

/// Whether a violated requirement drops the row or only annotates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateMode {
    Hide,
    Notice,
}

/// The result for one concrete key. `hide` is already cleared when the row is
/// configured or pending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowGate {
    pub hide: bool,
    pub notice: Option<String>,
    pub notice_label: Option<String>,
}

/// Values needed to evaluate the table.
///
/// `effective_value` returns the value Umbriel would use, including built-in
/// defaults. `is_configured` asks whether the key is present in the merged
/// config or has a pending edit; defaults do not count.
pub trait GateContext {
    fn effective_value(&self, path: &str) -> Option<Value>;
    fn is_configured(&self, path: &str) -> bool;

    /// True when any saved or pending window rule sets `suffix` to one of
    /// `values`. Pending rule drafts count. String values compare exactly;
    /// booleans compare as `"true"`/`"false"`.
    fn any_window_rule_sets(&self, suffix: &str, values: &[&str]) -> bool;
}

#[derive(Debug, Clone, Copy)]
enum Predicate {
    Bool(bool),
    /// True when the value is missing or different from `bool`. Used for
    /// "not explicitly false" rule overrides.
    BoolNotEqualTo(bool),
    Equals(&'static str),
    NotEquals(&'static str),
    NonEmpty,
    ArrayNonEmpty,
}

#[derive(Debug, Clone, Copy)]
enum Clause {
    Value {
        path: &'static str,
        predicate: Predicate,
    },
    /// The key is present in the merged config or has a pending edit. Schema
    /// defaults do not count, so an inherited value never looks explicit.
    Configured { path: &'static str },
    /// The scope's own layout mode, with scratchpad defaulting to stacking and
    /// every other scope falling back to the global `layout.mode`.
    LayoutMode { mode: &'static str },
    /// A window rule's own title-bar mode when set, otherwise the global one.
    TitleBarOn {
        rule: &'static str,
        global: &'static str,
    },
    /// `animation.workspaces.style = "reveal"` needs an animation preset name
    /// in the effect field.
    RevealHasPreset { effect: &'static str },
    /// A rule that targets a scratchpad needs `default_focused` to reveal it;
    /// rules without a scratchpad, or with focus already on, need no notice.
    ScratchpadNeedsFocus {
        scratchpad: &'static str,
        focused: &'static str,
    },
    /// Placement only matters for a window that can float. An explicit
    /// `default_floating = false` always warns; otherwise a configured field
    /// warns only when the rule does not float via floating, pinned, or a
    /// scratchpad target.
    FloatingPlacement {
        floating: &'static str,
        pinned: &'static str,
        scratchpad: &'static str,
    },
    /// The global title bar is usable when it is on, or when any rule can force
    /// one for a matching window.
    TitleBarAnywhere { global: &'static str },
    /// Shadows are usable globally or when any rule re-enables them.
    ShadowAnywhere { enabled: &'static str },
    /// The scope's own layout mode decides hiding. An inherited mode is
    /// ambiguous, so it only produces notices (handled by
    /// `WorkspaceEffectiveLayout` and the `Configured` clause).
    ExplicitLayoutMode { mode: &'static str },
    /// Suppresses the mode-mismatch notice when the workspace's own mode is
    /// configured, or when the inherited output/global mode matches. Inherited
    /// modes still carry the separate `Configured` notice.
    WorkspaceEffectiveLayout { mode: &'static str },
    /// The rule's own border effect wins; an explicit `off` still notices.
    BorderEffectUnfocused {
        rule: &'static str,
        global: &'static str,
    },
    /// Scrolling extent applies in the scrolling layout or when a rule
    /// explicitly matches the scrolling layout.
    ScrollingLayoutApplies { match_layout: &'static str },
}

struct Requirement {
    scope: &'static str,
    dependents: &'static [&'static str],
    clauses: &'static [Clause],
    mode: GateMode,
    short: Option<&'static str>,
    note: &'static str,
}

const fn bool_value(path: &'static str, expected: bool) -> Clause {
    Clause::Value {
        path,
        predicate: Predicate::Bool(expected),
    }
}

const fn equals(path: &'static str, expected: &'static str) -> Clause {
    Clause::Value {
        path,
        predicate: Predicate::Equals(expected),
    }
}

const fn not_equals(path: &'static str, expected: &'static str) -> Clause {
    Clause::Value {
        path,
        predicate: Predicate::NotEquals(expected),
    }
}

const fn non_empty(path: &'static str) -> Clause {
    Clause::Value {
        path,
        predicate: Predicate::NonEmpty,
    }
}

const fn array_non_empty(path: &'static str) -> Clause {
    Clause::Value {
        path,
        predicate: Predicate::ArrayNonEmpty,
    }
}

const BLUR_ENABLED: Clause = bool_value("appearance.blur.enabled", true);

const WORKSPACE_MODE_SET: Clause = Clause::Configured {
    path: "workspace[<n>].layout.mode",
};

const OUTPUT_MODE_SET: Clause = Clause::Configured {
    path: "output.<name>.layout.mode",
};

const REQUIREMENTS: &[Requirement] = &[
    Requirement {
        scope: "appearance.blur",
        dependents: &[
            "radius",
            "passes",
            "noise",
            "brightness",
            "contrast",
            "saturation",
            "optimized",
        ],
        clauses: &[BLUR_ENABLED],
        mode: GateMode::Hide,
        short: Some("blur"),
        note: "Only used while blur is enabled.",
    },
    Requirement {
        scope: "appearance.shadow",
        dependents: &["softness", "offset_x", "offset_y"],
        clauses: &[Clause::ShadowAnywhere {
            enabled: "appearance.shadow.enabled",
        }],
        mode: GateMode::Hide,
        short: Some("shadows"),
        note: "Only used while shadows are enabled globally or by a window rule.",
    },
    Requirement {
        scope: "appearance.shadow",
        dependents: &["softness", "offset_x", "offset_y"],
        clauses: &[bool_value("appearance.shadow.enabled", true)],
        mode: GateMode::Notice,
        short: None,
        note: "Only used while shadows are enabled globally or by a window rule.",
    },
    Requirement {
        scope: "appearance.title_bar",
        dependents: &[
            "height",
            "font",
            "title_align",
            "button_position",
            "buttons",
            "button_size",
            "button_gap",
            "button_padding",
            "button_corner_radius",
            "button_glyph",
            "button_glyph_size",
            "button_glyph_stroke",
            "button_background",
        ],
        clauses: &[Clause::TitleBarAnywhere {
            global: "appearance.title_bar.mode",
        }],
        mode: GateMode::Hide,
        short: Some("a title bar"),
        note: "Only used when a title bar is enabled globally or by a window rule.",
    },
    Requirement {
        scope: "appearance.title_bar",
        dependents: &[
            "height",
            "font",
            "title_align",
            "button_position",
            "buttons",
            "button_size",
            "button_gap",
            "button_padding",
            "button_corner_radius",
            "button_glyph",
            "button_glyph_size",
            "button_glyph_stroke",
            "button_background",
        ],
        clauses: &[not_equals("appearance.title_bar.mode", "off")],
        mode: GateMode::Notice,
        short: None,
        note: "Only used when a title bar is enabled globally or by a window rule.",
    },
    Requirement {
        scope: "animation",
        dependents: &["duration_ms", "curve"],
        clauses: &[bool_value("animation.enabled", true)],
        mode: GateMode::Hide,
        short: Some("animations"),
        note: "Only used while animations are enabled.",
    },
    Requirement {
        scope: "animation.<event>",
        dependents: &["duration_ms", "curve", "effect", "style", "scale"],
        clauses: &[bool_value("animation.<event>.enabled", true)],
        mode: GateMode::Hide,
        short: Some("this transition"),
        note: "Only used while this transition is enabled.",
    },
    Requirement {
        scope: "animation.windows_in",
        dependents: &["style", "scale"],
        clauses: &[equals("animation.windows_in.effect", "")],
        mode: GateMode::Hide,
        short: Some("no transition effect"),
        note: "Only used when no transition effect is set.",
    },
    Requirement {
        scope: "animation.windows_out",
        dependents: &["style", "scale"],
        clauses: &[equals("animation.windows_out.effect", "")],
        mode: GateMode::Hide,
        short: Some("no transition effect"),
        note: "Only used when no transition effect is set.",
    },
    Requirement {
        scope: "animation.windows_drag",
        dependents: &[
            "stiffness",
            "damping",
            "coupling",
            "pointer_response",
            "max_displacement_px",
            "settle_after_pause_s",
        ],
        clauses: &[
            bool_value("animation.windows_drag.physics", true),
            bool_value("animation.enabled", true),
        ],
        mode: GateMode::Hide,
        short: Some("spring physics"),
        note: "Only used while spring physics is enabled.",
    },
    Requirement {
        scope: "animation.windows_drag",
        dependents: &["physics"],
        clauses: &[bool_value("animation.enabled", true)],
        mode: GateMode::Notice,
        short: Some("animations"),
        note: "Physics needs animations enabled.",
    },
    Requirement {
        scope: "animation.scratchpad",
        dependents: &["blur"],
        clauses: &[BLUR_ENABLED],
        mode: GateMode::Hide,
        short: Some("blur"),
        note: "Only used while blur is enabled.",
    },
    Requirement {
        scope: "animation.dim_unfocused",
        dependents: &["dim"],
        clauses: &[
            bool_value("animation.enabled", true),
            bool_value("animation.dim_unfocused.enabled", true),
        ],
        mode: GateMode::Hide,
        short: Some("unfocused dimming"),
        note: "Only used while unfocused dimming is enabled.",
    },
    Requirement {
        scope: "overview",
        dependents: &["background_blur"],
        clauses: &[BLUR_ENABLED],
        mode: GateMode::Hide,
        short: Some("blur"),
        note: "Only used while blur is enabled.",
    },
    Requirement {
        scope: "overview",
        dependents: &["shortcut_keys"],
        clauses: &[bool_value("overview.shortcuts", true)],
        mode: GateMode::Hide,
        short: Some("shortcut hints"),
        note: "Only used when shortcut hints are enabled.",
    },
    Requirement {
        scope: "input.focus",
        dependents: &["hover_raises", "follows_mouse_max_scroll"],
        clauses: &[not_equals("input.focus.follows_mouse", "off")],
        mode: GateMode::Hide,
        short: Some("focus-follows-mouse"),
        note: "Only used when focus follows the mouse.",
    },
    Requirement {
        scope: "input.drag_edge_scroll",
        dependents: &["delay_ms", "max_speed", "trigger_zone"],
        clauses: &[bool_value("input.drag_edge_scroll.enabled", true)],
        mode: GateMode::Hide,
        short: Some("edge scrolling"),
        note: "Only used while edge scrolling is enabled.",
    },
    Requirement {
        scope: "hot_corners.<corner>",
        dependents: &["delay_ms", "action"],
        clauses: &[bool_value("hot_corners.<corner>.enabled", true)],
        mode: GateMode::Hide,
        short: Some("this hot corner"),
        note: "Only used while this hot corner is enabled.",
    },
    Requirement {
        scope: "window_rule[<n>]",
        dependents: &["default_scrolling_column_order"],
        clauses: &[non_empty("window_rule[<n>].default_scrolling_column")],
        mode: GateMode::Hide,
        short: Some("a scrolling column"),
        note: "Only used when Default scrolling column is set.",
    },
    Requirement {
        scope: "window_rule[<n>]",
        dependents: &["title_bar_buttons"],
        clauses: &[Clause::TitleBarOn {
            rule: "window_rule[<n>].title_bar",
            global: "appearance.title_bar.mode",
        }],
        mode: GateMode::Hide,
        short: Some("a title bar"),
        note: "Only used when the title bar is enabled for this rule.",
    },
    Requirement {
        scope: "window_rule[<n>]",
        dependents: &["blur_popups", "blur_ignore_alpha", "blur_optimized"],
        clauses: &[
            BLUR_ENABLED,
            Clause::Value {
                path: "window_rule[<n>].blur",
                predicate: Predicate::BoolNotEqualTo(false),
            },
        ],
        mode: GateMode::Hide,
        short: Some("blur"),
        note: "Only used while blur is enabled and not disabled for this rule.",
    },
    Requirement {
        scope: "layer_rule[<n>]",
        dependents: &["blur_popups", "blur_ignore_alpha", "blur_optimized"],
        clauses: &[BLUR_ENABLED],
        mode: GateMode::Hide,
        short: Some("blur"),
        note: "Only used while blur is enabled.",
    },
    Requirement {
        scope: "effects.preset.<name>",
        dependents: &[
            "padding",
            "speed",
            "animated",
            "overlay",
            "light.spread",
            "light.intensity",
            "light.threshold",
        ],
        clauses: &[equals("effects.preset.<name>.kind", "border")],
        mode: GateMode::Hide,
        short: Some("a border preset"),
        note: "Only used by border presets.",
    },
    Requirement {
        scope: "effects.preset.<name>",
        dependents: &["radius"],
        clauses: &[equals("effects.preset.<name>.kind", "cursor")],
        mode: GateMode::Hide,
        short: Some("a cursor preset"),
        note: "Only used by cursor presets.",
    },
    Requirement {
        scope: "workspace[<n>]",
        dependents: &["layout.master.*"],
        clauses: &[Clause::ExplicitLayoutMode { mode: "master" }],
        mode: GateMode::Hide,
        short: Some("master layout"),
        note: "Only used in the master layout.",
    },
    Requirement {
        scope: "workspace[<n>]",
        dependents: &["layout.master.*"],
        clauses: &[Clause::WorkspaceEffectiveLayout { mode: "master" }],
        mode: GateMode::Notice,
        short: Some("master layout"),
        note: "Only used in the master layout.",
    },
    Requirement {
        scope: "workspace[<n>]",
        dependents: &["layout.master.*"],
        clauses: &[WORKSPACE_MODE_SET],
        mode: GateMode::Notice,
        short: None,
        note: "Only used in the master layout.",
    },
    Requirement {
        scope: "workspace[<n>]",
        dependents: &["layout.dwindle.*"],
        clauses: &[Clause::ExplicitLayoutMode { mode: "dwindle" }],
        mode: GateMode::Hide,
        short: Some("dwindle layout"),
        note: "Only used in the dwindle layout.",
    },
    Requirement {
        scope: "workspace[<n>]",
        dependents: &["layout.dwindle.*"],
        clauses: &[Clause::WorkspaceEffectiveLayout { mode: "dwindle" }],
        mode: GateMode::Notice,
        short: Some("dwindle layout"),
        note: "Only used in the dwindle layout.",
    },
    Requirement {
        scope: "workspace[<n>]",
        dependents: &["layout.dwindle.*"],
        clauses: &[WORKSPACE_MODE_SET],
        mode: GateMode::Notice,
        short: None,
        note: "Only used in the dwindle layout.",
    },
    Requirement {
        scope: "workspace[<n>]",
        dependents: &["layout.scrolling.*"],
        clauses: &[Clause::ExplicitLayoutMode { mode: "scrolling" }],
        mode: GateMode::Hide,
        short: Some("scrolling layout"),
        note: "Only used in the scrolling layout.",
    },
    Requirement {
        scope: "workspace[<n>]",
        dependents: &["layout.scrolling.*"],
        clauses: &[Clause::WorkspaceEffectiveLayout { mode: "scrolling" }],
        mode: GateMode::Notice,
        short: Some("scrolling layout"),
        note: "Only used in the scrolling layout.",
    },
    Requirement {
        scope: "workspace[<n>]",
        dependents: &["layout.scrolling.*"],
        clauses: &[WORKSPACE_MODE_SET],
        mode: GateMode::Notice,
        short: None,
        note: "Only used in the scrolling layout.",
    },
    Requirement {
        scope: "scratchpad[<n>]",
        dependents: &["layout.master.*"],
        clauses: &[Clause::LayoutMode { mode: "master" }],
        mode: GateMode::Hide,
        short: Some("master layout"),
        note: "Only used in the master layout.",
    },
    Requirement {
        scope: "scratchpad[<n>]",
        dependents: &["layout.dwindle.*"],
        clauses: &[Clause::LayoutMode { mode: "dwindle" }],
        mode: GateMode::Hide,
        short: Some("dwindle layout"),
        note: "Only used in the dwindle layout.",
    },
    Requirement {
        scope: "scratchpad[<n>]",
        dependents: &["layout.scrolling.*"],
        clauses: &[Clause::LayoutMode { mode: "scrolling" }],
        mode: GateMode::Hide,
        short: Some("scrolling layout"),
        note: "Only used in the scrolling layout.",
    },
    Requirement {
        scope: "output.<name>",
        dependents: &["layout.scrolling.*"],
        clauses: &[Clause::ExplicitLayoutMode { mode: "scrolling" }],
        mode: GateMode::Hide,
        short: Some("scrolling layout"),
        note: "Only used in the scrolling layout.",
    },
    Requirement {
        scope: "output.<name>",
        dependents: &["layout.scrolling.*"],
        clauses: &[OUTPUT_MODE_SET],
        mode: GateMode::Notice,
        short: None,
        note: "Only used in the scrolling layout.",
    },
    Requirement {
        scope: "window_rule[<n>]",
        dependents: &[
            "default_position.x",
            "default_position.y",
            "default_position.anchor",
            "default_floating_size.width",
            "default_floating_size.height",
            "default_floating_size_px.width",
            "default_floating_size_px.height",
        ],
        clauses: &[Clause::FloatingPlacement {
            floating: "window_rule[<n>].default_floating",
            pinned: "window_rule[<n>].default_pinned",
            scratchpad: "window_rule[<n>].default_scratchpad",
        }],
        mode: GateMode::Notice,
        short: Some("Default floating"),
        note: "Only applies to floating windows; enable Default floating for this rule.",
    },
    Requirement {
        scope: "window_rule[<n>]",
        dependents: &["default_scrolling_extent", "default_scrolling_extent_px"],
        clauses: &[Clause::ScrollingLayoutApplies {
            match_layout: "window_rule[<n>].match.layout",
        }],
        mode: GateMode::Notice,
        short: Some("scrolling layout"),
        note: "Only applies in the scrolling layout.",
    },
    Requirement {
        scope: "window_rule[<n>]",
        dependents: &["opacity"],
        clauses: &[bool_value("appearance.opaque_fullscreen", false)],
        mode: GateMode::Notice,
        short: Some("opaque fullscreen off"),
        note: "Fullscreen windows ignore this while Opaque fullscreen is on.",
    },
    Requirement {
        scope: "window_rule[<n>]",
        dependents: &["blur"],
        clauses: &[BLUR_ENABLED],
        mode: GateMode::Notice,
        short: Some("blur"),
        note: "Blur is disabled globally.",
    },
    Requirement {
        scope: "window_rule[<n>]",
        dependents: &["border_effect_unfocused"],
        clauses: &[Clause::BorderEffectUnfocused {
            rule: "window_rule[<n>].border_effect",
            global: "effects.border",
        }],
        mode: GateMode::Notice,
        short: Some("a border effect"),
        note: "Requires a border effect in effects.border.",
    },
    Requirement {
        scope: "window_rule[<n>]",
        dependents: &["border_effect_unfocused"],
        clauses: &[not_equals("window_rule[<n>].border_effect", "off")],
        mode: GateMode::Notice,
        short: Some("border effects on"),
        note: "This rule disables border effects.",
    },
    Requirement {
        scope: "window_rule[<n>]",
        dependents: &["default_focused"],
        clauses: &[Clause::ScratchpadNeedsFocus {
            scratchpad: "window_rule[<n>].default_scratchpad",
            focused: "window_rule[<n>].default_focused",
        }],
        mode: GateMode::Notice,
        short: Some("focus to reveal"),
        note: "A hidden scratchpad stays hidden without this.",
    },
    Requirement {
        scope: "output.<name>",
        dependents: &["sdr_white", "sdr_transfer"],
        clauses: &[not_equals("output.<name>.hdr", "off")],
        mode: GateMode::Notice,
        short: Some("HDR"),
        note: "Only applies while HDR is active.",
    },
    Requirement {
        scope: "output.<name>",
        dependents: &["sdr_gamut"],
        clauses: &[not_equals("output.<name>.color_profile", "none")],
        mode: GateMode::Notice,
        short: Some("a color profile"),
        note: "Only applies while a color profile is active.",
    },
    Requirement {
        scope: "general",
        dependents: &[
            "xwayland_native_resolution",
            "xwayland_xsettings",
            "xwayland_primary_output",
        ],
        clauses: &[bool_value("general.xwayland", true)],
        mode: GateMode::Notice,
        short: Some("Xwayland"),
        note: "Requires Xwayland.",
    },
    Requirement {
        scope: "animation.workspaces",
        dependents: &["style"],
        clauses: &[Clause::RevealHasPreset {
            effect: "animation.workspaces.effect",
        }],
        mode: GateMode::Notice,
        short: Some("an animation preset"),
        note: "Reveal needs a declared animation effect preset.",
    },
    Requirement {
        scope: "effects.preset.<name>",
        dependents: &["shader"],
        clauses: &[non_empty("effects.preset.<name>.shader")],
        mode: GateMode::Notice,
        short: Some("a shader"),
        note: "This preset is inert without a shader.",
    },
    Requirement {
        scope: "effects.pool.<name>",
        dependents: &["choose"],
        clauses: &[array_non_empty("effects.pool.<name>.choose")],
        mode: GateMode::Notice,
        short: Some("pool members"),
        note: "An empty pool is inert.",
    },
    Requirement {
        scope: "security_context_rule[<n>]",
        dependents: &["allow_globals"],
        clauses: &[array_non_empty("security_context_rule[<n>].allow_globals")],
        mode: GateMode::Notice,
        short: Some("allowed globals"),
        note: "This rule is ignored while Allow globals is empty.",
    },
];

/// A pending `rule_add` draft addressed through its `rule_draft::…` row keys.
struct DraftScope {
    prefix: String,
    match_key: String,
    suffix: String,
}

impl DraftScope {
    fn parse(key: &str) -> Option<Self> {
        let (add_path, suffix) = crate::config::parse_rule_draft(key)?;
        let kind = crate::config::parse_rule_add(add_path)?;
        if !crate::config::is_rule_kind(kind) {
            return None;
        }
        let counter = add_path.rsplit("::").next()?;
        Some(Self {
            prefix: format!("{}{}::", crate::config::RULE_DRAFT_PREFIX, add_path),
            match_key: format!("{kind}[{counter}].{suffix}"),
            suffix: suffix.to_string(),
        })
    }

    fn field(&self, suffix: &str) -> String {
        format!("{}{}", self.prefix, suffix)
    }

    fn row_key(&self) -> String {
        self.field(&self.suffix)
    }
}

/// Evaluate every requirement for one concrete row key.
pub fn gate_for_key(key: &str, ctx: &dyn GateContext) -> Option<RowGate> {
    let draft = DraftScope::parse(key);
    let match_key = draft.as_ref().map_or(key, |draft| draft.match_key.as_str());
    let resolved_key = draft
        .as_ref()
        .map_or_else(|| key.to_string(), DraftScope::row_key);
    let mut notes: Vec<&'static str> = Vec::new();
    let mut shorts: Vec<&'static str> = Vec::new();
    let mut hide = false;

    for requirement in REQUIREMENTS {
        if draft.is_some() && requirement.mode == GateMode::Hide {
            continue;
        }
        let Some(scope) = match_scope(requirement, match_key) else {
            continue;
        };
        if !requirement
            .dependents
            .iter()
            .any(|dependent| dependent_matches(dependent, &scope.rest))
        {
            continue;
        }
        if requirement.clauses.iter().all(|clause| {
            clause_satisfied(
                clause,
                requirement.scope,
                &scope.captures,
                &resolved_key,
                draft.as_ref(),
                ctx,
            )
        }) {
            continue;
        }
        if requirement.mode == GateMode::Hide {
            hide = true;
        }
        if !notes.contains(&requirement.note) {
            notes.push(requirement.note);
        }
        if let Some(short) = requirement.short
            && !shorts.contains(&short)
        {
            shorts.push(short);
        }
    }

    if notes.is_empty() {
        return None;
    }
    if hide && draft.is_none() && ctx.is_configured(key) {
        hide = false;
    }
    let notice_label = if hide || shorts.is_empty() {
        None
    } else if shorts.len() == 1 {
        Some(format!("Needs {}", shorts[0]))
    } else {
        Some(format!("Needs {} +{} more", shorts[0], shorts.len() - 1))
    };
    Some(RowGate {
        hide,
        notice: Some(notes.join(" ")),
        notice_label,
    })
}

struct ScopeMatch {
    captures: HashMap<&'static str, String>,
    rest: String,
}

fn match_scope(requirement: &Requirement, key: &str) -> Option<ScopeMatch> {
    let scope_segments: Vec<&'static str> = requirement.scope.split('.').collect();
    let key_segments = split_key(key)?;
    if key_segments.len() <= scope_segments.len() {
        return None;
    }

    let mut captures = HashMap::new();
    for (pattern, segment) in scope_segments.iter().zip(key_segments.iter()) {
        match_scope_segment(pattern, segment, &mut captures)?;
    }
    let rest = key_segments[scope_segments.len()..].join(".");
    if rest.is_empty() {
        return None;
    }
    Some(ScopeMatch { captures, rest })
}

fn match_scope_segment(
    pattern: &'static str,
    segment: &str,
    captures: &mut HashMap<&'static str, String>,
) -> Option<()> {
    let Some(open) = pattern.find('<') else {
        return (pattern == segment).then_some(());
    };
    let close = pattern[open..].find('>')? + open;
    let name = &pattern[open + 1..close];
    let prefix = &pattern[..open];
    let suffix = &pattern[close + 1..];
    let value = segment.strip_prefix(prefix)?.strip_suffix(suffix)?;
    if value.is_empty() {
        return None;
    }
    captures.insert(name, value.to_string());
    Some(())
}

fn dependent_matches(pattern: &str, rest: &str) -> bool {
    match pattern.strip_suffix(".*") {
        Some(prefix) => rest
            .strip_prefix(prefix)
            .is_some_and(|tail| tail.starts_with('.')),
        None => rest == pattern,
    }
}

/// Split a dotted key while keeping quoted segments intact. Quoted names may
/// contain dots, so a plain `split('.')` would break `effects.preset."a.b"`.
fn split_key(key: &str) -> Option<Vec<String>> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut characters = key.chars().peekable();

    while let Some(character) = characters.next() {
        match character {
            '"' => {
                quoted = !quoted;
                current.push(character);
            }
            '\\' if quoted => {
                current.push(character);
                current.push(characters.next()?);
            }
            '.' if !quoted => {
                if current.is_empty() {
                    return None;
                }
                segments.push(std::mem::take(&mut current));
            }
            character => current.push(character),
        }
    }
    if quoted || current.is_empty() {
        return None;
    }
    segments.push(current);
    Some(segments)
}

fn resolve_template(template: &str, captures: &HashMap<&'static str, String>) -> String {
    let mut resolved = template.to_string();
    for (name, value) in captures {
        resolved = resolved.replace(&format!("<{name}>"), value);
    }
    resolved
}

/// Resolve a rule-scoped template through the draft prefix. Global paths pass
/// through unchanged because they do not start with the requirement's scope.
fn resolve_clause_path(
    template: &str,
    scope: &'static str,
    captures: &HashMap<&'static str, String>,
    draft: Option<&DraftScope>,
) -> String {
    let resolved = resolve_template(template, captures);
    if let Some(draft) = draft {
        let scope_path = resolve_template(scope, captures);
        if let Some(rest) = resolved.strip_prefix(&format!("{scope_path}.")) {
            return draft.field(rest);
        }
    }
    resolved
}

/// A field on the requirement's scope, using `::` under a draft and `.` otherwise.
fn scoped_field(
    scope: &'static str,
    captures: &HashMap<&'static str, String>,
    draft: Option<&DraftScope>,
    suffix: &str,
) -> String {
    match draft {
        Some(draft) => draft.field(suffix),
        None => format!("{}.{}", resolve_template(scope, captures), suffix),
    }
}

fn clause_satisfied(
    clause: &Clause,
    scope: &'static str,
    captures: &HashMap<&'static str, String>,
    key: &str,
    draft: Option<&DraftScope>,
    ctx: &dyn GateContext,
) -> bool {
    match clause {
        Clause::Value { path, predicate } => {
            let path = resolve_clause_path(path, scope, captures, draft);
            predicate.satisfied(ctx.effective_value(&path).as_ref())
        }
        Clause::Configured { path } => {
            ctx.is_configured(&resolve_clause_path(path, scope, captures, draft))
        }
        Clause::LayoutMode { mode } => {
            let mode_path = scoped_field(scope, captures, draft, "layout.mode");
            let effective = ctx.effective_value(&mode_path).or_else(|| {
                if scope.starts_with("scratchpad[") {
                    Some(Value::String("stacking".to_string()))
                } else {
                    ctx.effective_value("layout.mode")
                        .or_else(|| Some(Value::String("scrolling".to_string())))
                }
            });
            effective
                .as_ref()
                .and_then(Value::as_str)
                .is_some_and(|value| value == *mode)
        }
        Clause::TitleBarOn { rule, global } => {
            let rule_path = resolve_clause_path(rule, scope, captures, draft);
            let mode = ctx
                .effective_value(&rule_path)
                .and_then(|value| value.as_str().map(str::to_owned))
                .filter(|value| !value.is_empty())
                .or_else(|| {
                    ctx.effective_value(global)
                        .and_then(|value| value.as_str().map(str::to_owned))
                })
                .unwrap_or_else(|| "off".to_string());
            mode != "off"
        }
        Clause::RevealHasPreset { effect } => {
            let style = ctx
                .effective_value(key)
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default();
            if style != "reveal" {
                return true;
            }
            let effect = ctx
                .effective_value(&resolve_clause_path(effect, scope, captures, draft))
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default();
            if effect.is_empty() {
                return false;
            }
            let kind_path = format!(
                "effects.preset.{}.kind",
                crate::config::quote_path_key(&effect)
            );
            ctx.effective_value(&kind_path)
                .as_ref()
                .and_then(Value::as_str)
                .is_some_and(|kind| kind == "animation")
        }
        Clause::ScratchpadNeedsFocus {
            scratchpad,
            focused,
        } => {
            let scratchpad = ctx
                .effective_value(&resolve_clause_path(scratchpad, scope, captures, draft))
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default();
            if scratchpad.is_empty() {
                return true;
            }
            ctx.effective_value(&resolve_clause_path(focused, scope, captures, draft))
                .as_ref()
                .and_then(Value::as_bool)
                .unwrap_or(false)
        }
        Clause::FloatingPlacement {
            floating,
            pinned,
            scratchpad,
        } => {
            let floating = ctx
                .effective_value(&resolve_clause_path(floating, scope, captures, draft))
                .as_ref()
                .and_then(Value::as_bool);
            if floating == Some(false) {
                return false;
            }
            if !ctx.is_configured(key) {
                return true;
            }
            let pinned = ctx
                .effective_value(&resolve_clause_path(pinned, scope, captures, draft))
                .as_ref()
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let scratchpad = ctx
                .effective_value(&resolve_clause_path(scratchpad, scope, captures, draft))
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default();
            floating == Some(true) || pinned || !scratchpad.is_empty()
        }
        Clause::TitleBarAnywhere { global } => {
            let global_on = ctx
                .effective_value(global)
                .and_then(|value| value.as_str().map(str::to_owned))
                .is_some_and(|mode| mode != "off");
            global_on || ctx.any_window_rule_sets("title_bar", &["on", "negotiated", "forced"])
        }
        Clause::ShadowAnywhere { enabled } => {
            ctx.effective_value(enabled)
                .as_ref()
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || ctx.any_window_rule_sets("shadow", &["true"])
        }
        Clause::ExplicitLayoutMode { mode } => {
            let mode_path = scoped_field(scope, captures, draft, "layout.mode");
            if !ctx.is_configured(&mode_path) {
                return true;
            }
            ctx.effective_value(&mode_path)
                .as_ref()
                .and_then(Value::as_str)
                .is_none_or(|current| current == *mode)
        }
        Clause::WorkspaceEffectiveLayout { mode } => {
            let mode_path = scoped_field(scope, captures, draft, "layout.mode");
            if ctx.is_configured(&mode_path) {
                return true;
            }
            let output = ctx
                .effective_value(&scoped_field(scope, captures, draft, "output"))
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default();
            let output_mode = if output.is_empty() {
                None
            } else {
                ctx.effective_value(&format!(
                    "output.{}.layout.mode",
                    crate::config::quote_path_key(&output)
                ))
            };
            output_mode
                .or_else(|| ctx.effective_value("layout.mode"))
                .or_else(|| Some(Value::String("scrolling".to_string())))
                .as_ref()
                .and_then(Value::as_str)
                .is_some_and(|current| current == *mode)
        }
        Clause::BorderEffectUnfocused { rule, global } => {
            let rule = ctx
                .effective_value(&resolve_clause_path(rule, scope, captures, draft))
                .and_then(|value| value.as_str().map(str::to_owned));
            match rule.as_deref() {
                Some("off") => true,
                Some(effect) if !effect.is_empty() => true,
                _ => ctx
                    .effective_value(&resolve_clause_path(global, scope, captures, draft))
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .is_some_and(|effect| !effect.is_empty() && effect != "off"),
            }
        }
        Clause::ScrollingLayoutApplies { match_layout } => {
            let global = ctx
                .effective_value("layout.mode")
                .or_else(|| Some(Value::String("scrolling".to_string())))
                .as_ref()
                .and_then(Value::as_str)
                .is_some_and(|mode| mode == "scrolling");
            if global {
                return true;
            }
            match ctx.effective_value(&resolve_clause_path(match_layout, scope, captures, draft)) {
                Some(Value::String(layout)) => layout == "scrolling",
                Some(Value::Array(items)) => {
                    items.iter().any(|item| item.as_str() == Some("scrolling"))
                }
                _ => false,
            }
        }
    }
}

impl Predicate {
    fn satisfied(&self, value: Option<&Value>) -> bool {
        match self {
            Self::Bool(expected) => value.and_then(Value::as_bool).unwrap_or(false) == *expected,
            Self::BoolNotEqualTo(expected) => value
                .and_then(Value::as_bool)
                .is_none_or(|value| value != *expected),
            Self::Equals(expected) => value.and_then(Value::as_str) == Some(*expected),
            Self::NotEquals(expected) => value.and_then(Value::as_str) != Some(*expected),
            Self::NonEmpty => match value {
                Some(Value::String(text)) => !text.is_empty(),
                Some(Value::Array(items)) => !items.is_empty(),
                _ => false,
            },
            Self::ArrayNonEmpty => value
                .and_then(Value::as_array)
                .is_some_and(|items| !items.is_empty()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[derive(Default)]
    struct TestContext {
        values: HashMap<String, Value>,
        configured: HashSet<String>,
        window_rules: Vec<(String, Value)>,
    }

    impl TestContext {
        fn with(mut self, path: &str, value: Value) -> Self {
            self.values.insert(path.to_string(), value);
            self
        }

        fn configured(mut self, path: &str) -> Self {
            self.configured.insert(path.to_string());
            self
        }

        fn rule(mut self, suffix: &str, value: Value) -> Self {
            self.window_rules.push((suffix.to_string(), value));
            self
        }
    }

    impl GateContext for TestContext {
        fn effective_value(&self, path: &str) -> Option<Value> {
            self.values.get(path).cloned()
        }

        fn is_configured(&self, path: &str) -> bool {
            self.configured.contains(path)
        }

        fn any_window_rule_sets(&self, suffix: &str, values: &[&str]) -> bool {
            self.window_rules
                .iter()
                .any(|(rule_suffix, value)| rule_suffix == suffix && value_in_set(value, values))
        }
    }

    fn value_in_set(value: &Value, values: &[&str]) -> bool {
        match value {
            Value::String(text) => values.contains(&text.as_str()),
            Value::Boolean(flag) => values.contains(&if *flag { "true" } else { "false" }),
            Value::Array(items) => items.iter().any(|item| value_in_set(item, values)),
            _ => false,
        }
    }

    fn text(value: &str) -> Value {
        Value::String(value.to_string())
    }

    fn gate(key: &str, context: &TestContext) -> Option<RowGate> {
        gate_for_key(key, context)
    }

    #[test]
    fn hide_requires_the_master_switch() {
        let off = TestContext::default().with("appearance.blur.enabled", Value::Boolean(false));
        let gated = gate("appearance.blur.radius", &off).expect("radius depends on blur");
        assert!(gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("Only used while blur is enabled.")
        );
        assert_eq!(gated.notice_label, None);

        let on = TestContext::default().with("appearance.blur.enabled", Value::Boolean(true));
        assert_eq!(gate("appearance.blur.radius", &on), None);
    }

    #[test]
    fn notice_mode_keeps_the_row_visible() {
        let off = TestContext::default().with("output.DP-1.hdr", text("off"));
        let gated = gate("output.DP-1.sdr_white", &off).expect("SDR triples need HDR");
        assert!(!gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("Only applies while HDR is active.")
        );
        assert_eq!(gated.notice_label.as_deref(), Some("Needs HDR"));

        let on = TestContext::default().with("output.DP-1.hdr", text("on"));
        assert_eq!(gate("output.DP-1.sdr_white", &on), None);
    }

    #[test]
    fn multiple_requirements_use_the_first_short_plus_count() {
        let context = TestContext::default()
            .with("animation.windows_in.enabled", Value::Boolean(false))
            .with("animation.windows_in.effect", text("slide"))
            .configured("animation.windows_in.style");
        let gated = gate("animation.windows_in.style", &context).unwrap();
        assert!(!gated.hide);
        assert_eq!(
            gated.notice_label.as_deref(),
            Some("Needs this transition +1 more")
        );
    }

    #[test]
    fn configured_rows_reveal_instead_of_hiding() {
        let off = TestContext::default()
            .with("animation.enabled", Value::Boolean(false))
            .configured("animation.duration_ms");
        let gated = gate("animation.duration_ms", &off).expect("duration depends on animation");
        assert!(!gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("Only used while animations are enabled.")
        );
        assert_eq!(gated.notice_label.as_deref(), Some("Needs animations"));
    }

    #[test]
    fn pending_edits_reveal_configured_keys() {
        let off = TestContext::default()
            .with("appearance.shadow.enabled", Value::Boolean(false))
            .configured("appearance.shadow.softness");
        let gated = gate("appearance.shadow.softness", &off).expect("softness depends on shadows");
        assert!(!gated.hide);
        assert_eq!(gated.notice_label.as_deref(), Some("Needs shadows"));
    }

    #[test]
    fn rule_scope_captures_the_index() {
        let not_floating =
            TestContext::default().with("window_rule[2].default_floating", Value::Boolean(false));
        let gated = gate("window_rule[2].default_position.x", &not_floating)
            .expect("position only applies to floating rules");
        assert!(!gated.hide);
        assert!(
            gated
                .notice
                .as_deref()
                .is_some_and(|note| note.contains("floating"))
        );

        let floating =
            TestContext::default().with("window_rule[2].default_floating", Value::Boolean(true));
        assert_eq!(gate("window_rule[2].default_position.x", &floating), None);
    }

    #[test]
    fn rule_column_order_needs_a_column() {
        let empty =
            TestContext::default().with("window_rule[0].default_scrolling_column", text(""));
        assert!(
            gate("window_rule[0].default_scrolling_column_order", &empty)
                .unwrap()
                .hide
        );

        let set =
            TestContext::default().with("window_rule[0].default_scrolling_column", text("media"));
        assert_eq!(
            gate("window_rule[0].default_scrolling_column_order", &set),
            None
        );
    }

    #[test]
    fn effects_kind_gates_border_and_cursor_fields() {
        let border = TestContext::default().with("effects.preset.glow.kind", text("border"));
        assert_eq!(gate("effects.preset.glow.padding", &border), None);
        assert!(gate("effects.preset.glow.radius", &border).unwrap().hide);

        let cursor = TestContext::default().with("effects.preset.pointer.kind", text("cursor"));
        assert_eq!(gate("effects.preset.pointer.radius", &cursor), None);
        assert!(
            gate("effects.preset.pointer.padding", &cursor)
                .unwrap()
                .hide
        );
    }

    #[test]
    fn quoted_effect_names_keep_their_scope() {
        let context = TestContext::default()
            .with("effects.preset.\"my.preset\".kind", text("cursor"))
            .configured("effects.preset.\"my.preset\".padding");
        let gated = gate("effects.preset.\"my.preset\".padding", &context)
            .expect("the padding requirement matches a quoted name");
        assert!(!gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("Only used by border presets.")
        );
    }

    #[test]
    fn animation_event_fields_follow_the_event_switch() {
        let off =
            TestContext::default().with("animation.windows_in.enabled", Value::Boolean(false));
        assert!(gate("animation.windows_in.duration_ms", &off).unwrap().hide);

        let on = TestContext::default().with("animation.windows_in.enabled", Value::Boolean(true));
        assert_eq!(gate("animation.windows_in.duration_ms", &on), None);
        assert_eq!(gate("animation.windows_in.dim", &off), None);
    }

    #[test]
    fn windows_style_needs_no_effect() {
        let no_effect = TestContext::default()
            .with("animation.windows_in.enabled", Value::Boolean(true))
            .with("animation.windows_in.effect", text(""));
        assert_eq!(gate("animation.windows_in.style", &no_effect), None);

        let effect = TestContext::default()
            .with("animation.windows_in.enabled", Value::Boolean(true))
            .with("animation.windows_in.effect", text("slide"));
        assert!(gate("animation.windows_in.style", &effect).unwrap().hide);
    }

    #[test]
    fn window_rule_blur_can_be_disabled_per_rule() {
        let global = TestContext::default()
            .with("appearance.blur.enabled", Value::Boolean(true))
            .with("window_rule[1].blur", Value::Boolean(false));
        assert!(gate("window_rule[1].blur_popups", &global).unwrap().hide);

        let per_rule = TestContext::default()
            .with("appearance.blur.enabled", Value::Boolean(true))
            .with("window_rule[1].blur", Value::Boolean(true));
        assert_eq!(gate("window_rule[1].blur_popups", &per_rule), None);
    }

    #[test]
    fn title_bar_buttons_follow_the_rule_or_global_mode() {
        let off = TestContext::default().with("appearance.title_bar.mode", text("off"));
        assert!(gate("window_rule[0].title_bar_buttons", &off).unwrap().hide);

        let global_on = TestContext::default().with("appearance.title_bar.mode", text("on"));
        assert_eq!(gate("window_rule[0].title_bar_buttons", &global_on), None);

        let rule_off = TestContext::default()
            .with("appearance.title_bar.mode", text("on"))
            .with("window_rule[0].title_bar", text("off"));
        assert!(
            gate("window_rule[0].title_bar_buttons", &rule_off)
                .unwrap()
                .hide
        );
    }

    #[test]
    fn layout_mode_gates_workspace_and_scratchpad_groups() {
        let workspace = TestContext::default()
            .with("workspace[0].layout.mode", text("dwindle"))
            .configured("workspace[0].layout.mode")
            .with("layout.mode", text("scrolling"));
        assert!(
            gate("workspace[0].layout.master.position", &workspace)
                .unwrap()
                .hide
        );
        assert_eq!(
            gate("workspace[0].layout.dwindle.preserve_split", &workspace),
            None
        );

        let scratchpad = TestContext::default().with("scratchpad[0].layout.mode", text("master"));
        assert_eq!(
            gate("scratchpad[0].layout.master.position", &scratchpad),
            None
        );

        let scratchpad_default = TestContext::default();
        assert!(
            gate("scratchpad[0].layout.master.position", &scratchpad_default)
                .unwrap()
                .hide
        );
    }

    #[test]
    fn output_layout_keeps_inherited_scrolling_rows_visible() {
        let inherited = TestContext::default().with("layout.mode", text("dwindle"));
        let gated = gate(
            "output.DP-1.layout.scrolling.default_extent_fraction",
            &inherited,
        )
        .unwrap();
        assert!(!gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("Only used in the scrolling layout.")
        );
        assert_eq!(gated.notice_label, None);

        let explicit_scrolling = TestContext::default()
            .with("output.DP-1.layout.mode", text("scrolling"))
            .configured("output.DP-1.layout.mode");
        assert_eq!(
            gate(
                "output.DP-1.layout.scrolling.default_extent_fraction",
                &explicit_scrolling
            ),
            None
        );

        let explicit_dwindle = TestContext::default()
            .with("layout.mode", text("dwindle"))
            .with("output.DP-1.layout.mode", text("dwindle"))
            .configured("output.DP-1.layout.mode");
        assert!(
            gate(
                "output.DP-1.layout.scrolling.default_extent_fraction",
                &explicit_dwindle
            )
            .unwrap()
            .hide
        );
    }

    #[test]
    fn reveal_style_needs_a_declared_animation_preset() {
        let missing = TestContext::default()
            .with("animation.workspaces.enabled", Value::Boolean(true))
            .with("animation.workspaces.style", text("reveal"))
            .with("animation.workspaces.effect", text(""));
        let gated = gate("animation.workspaces.style", &missing).unwrap();
        assert!(!gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("Reveal needs a declared animation effect preset.")
        );

        let preset = TestContext::default()
            .with("animation.workspaces.enabled", Value::Boolean(true))
            .with("animation.workspaces.style", text("reveal"))
            .with("animation.workspaces.effect", text("swirl"))
            .with("effects.preset.swirl.kind", text("animation"));
        assert_eq!(gate("animation.workspaces.style", &preset), None);

        let wrong_kind = TestContext::default()
            .with("animation.workspaces.enabled", Value::Boolean(true))
            .with("animation.workspaces.style", text("reveal"))
            .with("animation.workspaces.effect", text("swirl"))
            .with("effects.preset.swirl.kind", text("border"));
        assert!(gate("animation.workspaces.style", &wrong_kind).is_some());
    }

    #[test]
    fn array_predicates() {
        let empty: Value = Value::Array(Vec::new());
        assert!(
            gate(
                "effects.pool.glow.choose",
                &TestContext::default().with("effects.pool.glow.choose", empty.clone())
            )
            .unwrap()
            .notice
            .is_some()
        );
        let filled = TestContext::default().with(
            "effects.pool.glow.choose",
            Value::Array(vec![text("one"), text("two")]),
        );
        assert_eq!(gate("effects.pool.glow.choose", &filled), None);

        let present = TestContext::default().with("effects.border", text("glow"));
        assert_eq!(
            gate("window_rule[0].border_effect_unfocused", &present),
            None
        );
        assert!(
            gate(
                "window_rule[0].border_effect_unfocused",
                &TestContext::default()
            )
            .unwrap()
            .notice
            .is_some()
        );
    }

    #[test]
    fn default_focused_only_notices_when_a_scratchpad_needs_revealing() {
        let no_scratchpad = TestContext::default();
        assert_eq!(gate("window_rule[3].default_focused", &no_scratchpad), None);

        let focus_on = TestContext::default()
            .with("window_rule[3].default_scratchpad", text("notes"))
            .with("window_rule[3].default_focused", Value::Boolean(true));
        assert_eq!(gate("window_rule[3].default_focused", &focus_on), None);

        let focus_unset =
            TestContext::default().with("window_rule[3].default_scratchpad", text("notes"));
        let gated = gate("window_rule[3].default_focused", &focus_unset).unwrap();
        assert!(!gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("A hidden scratchpad stays hidden without this.")
        );

        let focus_off = TestContext::default()
            .with("window_rule[3].default_scratchpad", text("notes"))
            .with("window_rule[3].default_focused", Value::Boolean(false));
        let gated = gate("window_rule[3].default_focused", &focus_off).unwrap();
        assert!(!gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("A hidden scratchpad stays hidden without this.")
        );
    }

    #[test]
    fn floating_placement_only_notices_when_it_can_be_wrong() {
        const FIELDS: [&str; 7] = [
            "default_position.x",
            "default_position.y",
            "default_position.anchor",
            "default_floating_size.width",
            "default_floating_size.height",
            "default_floating_size_px.width",
            "default_floating_size_px.height",
        ];

        let clean = TestContext::default();
        assert_eq!(gate("window_rule[0].default_position.x", &clean), None);

        let forced_tiling =
            TestContext::default().with("window_rule[0].default_floating", Value::Boolean(false));
        for field in FIELDS {
            let key = format!("window_rule[0].{field}");
            let gated = gate(&key, &forced_tiling).expect("explicit tiling always warns");
            assert!(!gated.hide);
            assert_eq!(
                gated.notice.as_deref(),
                Some("Only applies to floating windows; enable Default floating for this rule.")
            );
        }

        let configured = TestContext::default().configured("window_rule[0].default_position.x");
        assert!(gate("window_rule[0].default_position.x", &configured).is_some());

        let floating = TestContext::default()
            .configured("window_rule[0].default_position.x")
            .with("window_rule[0].default_floating", Value::Boolean(true));
        assert_eq!(gate("window_rule[0].default_position.x", &floating), None);

        let pinned = TestContext::default()
            .configured("window_rule[0].default_position.x")
            .with("window_rule[0].default_pinned", Value::Boolean(true));
        assert_eq!(gate("window_rule[0].default_position.x", &pinned), None);

        let scratchpad = TestContext::default()
            .configured("window_rule[0].default_position.x")
            .with("window_rule[0].default_scratchpad", text("notes"));
        assert_eq!(gate("window_rule[0].default_position.x", &scratchpad), None);

        let sibling = TestContext::default().configured("window_rule[0].default_position.x");
        assert_eq!(gate("window_rule[0].default_position.y", &sibling), None);
    }

    #[test]
    fn hot_corner_and_general_notices_use_the_scope_capture() {
        let disabled =
            TestContext::default().with("hot_corners.top_left.enabled", Value::Boolean(false));
        let gated = gate("hot_corners.top_left.action", &disabled).unwrap();
        assert!(gated.hide);

        let xwayland = TestContext::default().with("general.xwayland", Value::Boolean(false));
        let gated = gate("general.xwayland_xsettings", &xwayland).unwrap();
        assert!(!gated.hide);
        assert_eq!(gated.notice.as_deref(), Some("Requires Xwayland."));
    }

    #[test]
    fn sdr_gamut_follows_the_color_profile_not_hdr() {
        let hdr_off_profile = TestContext::default()
            .with("output.DP-1.hdr", text("off"))
            .with("output.DP-1.color_profile", text("edid"));
        assert_eq!(gate("output.DP-1.sdr_gamut", &hdr_off_profile), None);

        let no_profile = TestContext::default()
            .with("output.DP-1.hdr", text("off"))
            .with("output.DP-1.color_profile", text("none"));
        let gated = gate("output.DP-1.sdr_gamut", &no_profile).unwrap();
        assert!(!gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("Only applies while a color profile is active.")
        );
        assert_eq!(gated.notice_label.as_deref(), Some("Needs a color profile"));
    }

    #[test]
    fn workspace_layout_uses_the_output_mode_without_hiding() {
        let inherited = TestContext::default()
            .with("layout.mode", text("scrolling"))
            .with("output.DP-1.layout.mode", text("master"))
            .with("workspace[0].output", text("DP-1"));
        let master = gate("workspace[0].layout.master.position", &inherited).unwrap();
        assert!(!master.hide);
        assert_eq!(
            master.notice.as_deref(),
            Some("Only used in the master layout.")
        );
        assert_eq!(master.notice_label, None);
        let other = gate("workspace[0].layout.dwindle.preserve_split", &inherited).unwrap();
        assert!(!other.hide);
        assert_eq!(
            other.notice.as_deref(),
            Some("Only used in the dwindle layout.")
        );
        assert_eq!(other.notice_label.as_deref(), Some("Needs dwindle layout"));

        let explicit = TestContext::default()
            .with("layout.mode", text("scrolling"))
            .with("output.DP-1.layout.mode", text("master"))
            .with("workspace[0].output", text("DP-1"))
            .with("workspace[0].layout.mode", text("dwindle"))
            .configured("workspace[0].layout.mode");
        assert!(
            gate("workspace[0].layout.master.position", &explicit)
                .unwrap()
                .hide
        );
        assert_eq!(
            gate("workspace[0].layout.dwindle.preserve_split", &explicit),
            None
        );
        assert_eq!(gate("workspace[0].layout.master_extra", &explicit), None);

        let own_match = TestContext::default()
            .with("output.DP-1.layout.mode", text("master"))
            .with("workspace[0].output", text("DP-1"))
            .with("workspace[0].layout.mode", text("master"))
            .configured("workspace[0].layout.mode");
        assert_eq!(
            gate("workspace[0].layout.master.position", &own_match),
            None
        );
    }

    #[test]
    fn effective_mode_alone_is_not_explicit() {
        let effective_only = TestContext::default()
            .with("layout.mode", text("scrolling"))
            .with("output.DP-1.layout.mode", text("master"))
            .with("workspace[0].output", text("DP-1"))
            .with("workspace[0].layout.mode", text("dwindle"));
        let master = gate("workspace[0].layout.master.position", &effective_only).unwrap();
        assert!(!master.hide);
        assert_eq!(
            master.notice.as_deref(),
            Some("Only used in the master layout.")
        );

        let dwindle = gate(
            "workspace[0].layout.dwindle.preserve_split",
            &effective_only,
        )
        .unwrap();
        assert!(!dwindle.hide);
        assert_eq!(
            dwindle.notice.as_deref(),
            Some("Only used in the dwindle layout.")
        );
    }

    #[test]
    fn global_title_bar_rows_survive_a_rule_that_forces_a_bar() {
        let forced = TestContext::default()
            .with("appearance.title_bar.mode", text("off"))
            .rule("title_bar", text("forced"));
        assert_eq!(
            gate("appearance.title_bar.button_size", &forced),
            Some(RowGate {
                hide: false,
                notice: Some(
                    "Only used when a title bar is enabled globally or by a window rule."
                        .to_string()
                ),
                notice_label: None,
            })
        );

        let global_on = TestContext::default().with("appearance.title_bar.mode", text("on"));
        assert_eq!(gate("appearance.title_bar.button_size", &global_on), None);

        let plain = TestContext::default().with("appearance.title_bar.mode", text("off"));
        let gated = gate("appearance.title_bar.button_size", &plain).unwrap();
        assert!(gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("Only used when a title bar is enabled globally or by a window rule.")
        );
    }

    #[test]
    fn global_shadow_rows_survive_a_rule_that_enables_shadows() {
        let enabled_by_rule = TestContext::default()
            .with("appearance.shadow.enabled", Value::Boolean(false))
            .rule("shadow", Value::Boolean(true));
        assert_eq!(
            gate("appearance.shadow.softness", &enabled_by_rule),
            Some(RowGate {
                hide: false,
                notice: Some(
                    "Only used while shadows are enabled globally or by a window rule.".to_string()
                ),
                notice_label: None,
            })
        );

        let global_on =
            TestContext::default().with("appearance.shadow.enabled", Value::Boolean(true));
        assert_eq!(gate("appearance.shadow.softness", &global_on), None);

        let plain = TestContext::default().with("appearance.shadow.enabled", Value::Boolean(false));
        let gated = gate("appearance.shadow.softness", &plain).unwrap();
        assert!(gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("Only used while shadows are enabled globally or by a window rule.")
        );
    }

    #[test]
    fn drag_physics_needs_both_switches() {
        let no_animation = TestContext::default()
            .with("animation.enabled", Value::Boolean(false))
            .with("animation.windows_drag.physics", Value::Boolean(true));

        assert!(
            gate("animation.windows_drag.damping", &no_animation)
                .unwrap()
                .hide
        );
        let physics = gate("animation.windows_drag.physics", &no_animation).unwrap();
        assert!(!physics.hide);
        assert_eq!(
            physics.notice.as_deref(),
            Some("Physics needs animations enabled.")
        );
    }

    #[test]
    fn unfocused_dim_requires_both_switches() {
        let animation_off = TestContext::default()
            .with("animation.enabled", Value::Boolean(false))
            .with("animation.dim_unfocused.enabled", Value::Boolean(true));
        assert!(
            gate("animation.dim_unfocused.dim", &animation_off)
                .unwrap()
                .hide
        );

        let dimming_off = TestContext::default()
            .with("animation.enabled", Value::Boolean(true))
            .with("animation.dim_unfocused.enabled", Value::Boolean(false));
        assert!(
            gate("animation.dim_unfocused.dim", &dimming_off)
                .unwrap()
                .hide
        );
    }

    #[test]
    fn rule_border_effect_overrides_the_global_fallback() {
        const GLOBAL_NOTE: &str = "Requires a border effect in effects.border.";
        const RULE_NOTE: &str = "This rule disables border effects.";

        let rule_effect = TestContext::default()
            .with("window_rule[0].border_effect", text("pulse"))
            .with("effects.border", text(""));
        assert_eq!(
            gate("window_rule[0].border_effect_unfocused", &rule_effect),
            None
        );

        let explicit_off = TestContext::default()
            .with("window_rule[0].border_effect", text("off"))
            .with("effects.border", text("pulse"));
        let gated = gate("window_rule[0].border_effect_unfocused", &explicit_off).unwrap();
        assert!(!gated.hide);
        assert_eq!(gated.notice.as_deref(), Some(RULE_NOTE));

        let off_without_global = TestContext::default()
            .with("window_rule[0].border_effect", text("off"))
            .with("effects.border", text(""));
        let gated = gate(
            "window_rule[0].border_effect_unfocused",
            &off_without_global,
        )
        .unwrap();
        assert!(!gated.hide);
        assert_eq!(gated.notice.as_deref(), Some(RULE_NOTE));

        let unset_without_global = TestContext::default().with("effects.border", text(""));
        let gated = gate(
            "window_rule[0].border_effect_unfocused",
            &unset_without_global,
        )
        .unwrap();
        assert!(!gated.hide);
        assert_eq!(gated.notice.as_deref(), Some(GLOBAL_NOTE));

        let unset_with_global = TestContext::default().with("effects.border", text("pulse"));
        assert_eq!(
            gate("window_rule[0].border_effect_unfocused", &unset_with_global),
            None
        );
    }

    #[test]
    fn scrolling_extent_matches_the_rule_layout_selector() {
        let layout_match = TestContext::default()
            .with("layout.mode", text("dwindle"))
            .with("window_rule[0].match.layout", text("scrolling"));
        assert_eq!(
            gate("window_rule[0].default_scrolling_extent", &layout_match),
            None
        );

        let layout_array = TestContext::default()
            .with("layout.mode", text("dwindle"))
            .with(
                "window_rule[0].match.layout",
                Value::Array(vec![text("master"), text("scrolling")]),
            );
        assert_eq!(
            gate("window_rule[0].default_scrolling_extent", &layout_array),
            None
        );

        let no_match = TestContext::default().with("layout.mode", text("dwindle"));
        assert!(
            gate("window_rule[0].default_scrolling_extent", &no_match)
                .unwrap()
                .notice
                .is_some()
        );
    }

    #[test]
    fn quoted_output_names_and_non_rule_keys_are_safe() {
        let hdr_on = TestContext::default().with("output.\"my.monitor\".hdr", text("on"));
        assert_eq!(gate("output.\"my.monitor\".sdr_white", &hdr_on), None);

        let hdr_off = TestContext::default().with("output.\"my.monitor\".hdr", text("off"));
        assert!(
            gate("output.\"my.monitor\".sdr_white", &hdr_off)
                .unwrap()
                .notice
                .is_some()
        );

        let context = TestContext::default();
        assert_eq!(
            gate(
                "rule_draft::rule_add::window_rule::0::default_position.x",
                &context
            ),
            None
        );
        assert_eq!(gate("keybind_table::Super+X.action", &context), None);
    }

    #[test]
    fn draft_rule_fields_get_notices_but_never_hide() {
        const PREFIX: &str = "rule_draft::rule_add::window_rule::0::";
        const POSITION_NOTE: &str =
            "Only applies to floating windows; enable Default floating for this rule.";

        let position = TestContext::default()
            .with(&format!("{PREFIX}default_position.x"), Value::Integer(10))
            .configured(&format!("{PREFIX}default_position.x"));
        let gated = gate(&format!("{PREFIX}default_position.x"), &position).unwrap();
        assert!(!gated.hide);
        assert_eq!(gated.notice.as_deref(), Some(POSITION_NOTE));
        assert_eq!(
            gated.notice_label.as_deref(),
            Some("Needs Default floating")
        );

        let floating = TestContext::default()
            .with(&format!("{PREFIX}default_position.x"), Value::Integer(10))
            .configured(&format!("{PREFIX}default_position.x"))
            .with(&format!("{PREFIX}default_floating"), Value::Boolean(true));
        assert_eq!(
            gate(&format!("{PREFIX}default_position.x"), &floating),
            None
        );

        let cleared = TestContext::default();
        assert_eq!(gate(&format!("{PREFIX}default_position.x"), &cleared), None);

        let blur_off =
            TestContext::default().with("appearance.blur.enabled", Value::Boolean(false));
        assert_eq!(gate(&format!("{PREFIX}blur_popups"), &blur_off), None);

        let forced_title_bar = TestContext::default()
            .with("appearance.title_bar.mode", text("off"))
            .rule("title_bar", text("forced"));
        let gated = gate("appearance.title_bar.button_size", &forced_title_bar).unwrap();
        assert!(!gated.hide);
        assert_eq!(
            gated.notice.as_deref(),
            Some("Only used when a title bar is enabled globally or by a window rule.")
        );
    }

    #[test]
    fn corrected_shorts_and_informational_labels() {
        let opacity =
            TestContext::default().with("appearance.opaque_fullscreen", Value::Boolean(true));
        assert_eq!(
            gate("window_rule[0].opacity", &opacity)
                .unwrap()
                .notice_label
                .as_deref(),
            Some("Needs opaque fullscreen off")
        );

        let no_effect = TestContext::default()
            .with("animation.windows_in.enabled", Value::Boolean(true))
            .with("animation.windows_in.effect", text("slide"))
            .configured("animation.windows_in.style");
        assert_eq!(
            gate("animation.windows_in.style", &no_effect)
                .unwrap()
                .notice_label
                .as_deref(),
            Some("Needs no transition effect")
        );

        let focused =
            TestContext::default().with("window_rule[0].default_scratchpad", text("notes"));
        assert_eq!(
            gate("window_rule[0].default_focused", &focused)
                .unwrap()
                .notice_label
                .as_deref(),
            Some("Needs focus to reveal")
        );

        let reveal = TestContext::default()
            .with("animation.workspaces.enabled", Value::Boolean(true))
            .with("animation.workspaces.style", text("reveal"));
        assert_eq!(
            gate("animation.workspaces.style", &reveal)
                .unwrap()
                .notice_label
                .as_deref(),
            Some("Needs an animation preset")
        );

        assert_eq!(
            gate("effects.preset.glow.shader", &TestContext::default())
                .unwrap()
                .notice_label
                .as_deref(),
            Some("Needs a shader")
        );

        let globals = TestContext::default().with(
            "security_context_rule[0].allow_globals",
            Value::Array(Vec::new()),
        );
        assert_eq!(
            gate("security_context_rule[0].allow_globals", &globals)
                .unwrap()
                .notice_label
                .as_deref(),
            Some("Needs allowed globals")
        );

        let focus = TestContext::default()
            .with("input.focus.follows_mouse", text("off"))
            .configured("input.focus.hover_raises");
        assert_eq!(
            gate("input.focus.hover_raises", &focus)
                .unwrap()
                .notice_label
                .as_deref(),
            Some("Needs focus-follows-mouse")
        );

        let rule_off = TestContext::default()
            .with("window_rule[0].border_effect", text("off"))
            .with("effects.border", text("pulse"));
        assert_eq!(
            gate("window_rule[0].border_effect_unfocused", &rule_off)
                .unwrap()
                .notice_label
                .as_deref(),
            Some("Needs border effects on")
        );

        let global_empty = TestContext::default().with("effects.border", text(""));
        assert_eq!(
            gate("window_rule[0].border_effect_unfocused", &global_empty)
                .unwrap()
                .notice_label
                .as_deref(),
            Some("Needs a border effect")
        );
    }

    #[test]
    fn unrelated_keys_have_no_gate() {
        assert_eq!(
            gate("appearance.corner_radius", &TestContext::default()),
            None
        );
        assert_eq!(
            gate("keybinds.Super+X.action", &TestContext::default()),
            None
        );
        assert_eq!(gate("layout.mode", &TestContext::default()), None);
    }
}
