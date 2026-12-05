use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::schema::SchemaDoc;
use std::os::unix::fs::PermissionsExt;

#[derive(Debug, Clone, Deserialize)]
pub struct ValidateReport {
    #[serde(default)]
    pub valid: bool,
    #[serde(default)]
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GetReport {
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    #[serde(default, rename = "override")]
    pub had_override: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Diagnostic {
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub line: Option<u64>,
    #[serde(default)]
    pub column: Option<u64>,
}

pub fn binary(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(path) = explicit {
        return path;
    }
    for key in ["VESPERA_UMBRIEL", "UMBRIEL_BIN"] {
        if let Some(value) = std::env::var_os(key) {
            return PathBuf::from(value);
        }
    }
    if command_on_path("umbriel").is_some() {
        return PathBuf::from("umbriel");
    }
    installed_umbriel().unwrap_or_else(|| PathBuf::from("umbriel"))
}

fn command_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| is_executable(candidate))
}

fn installed_umbriel() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        candidates.push(home.join(".local/bin/umbriel"));
        candidates.push(home.join(".cargo/bin/umbriel"));
    }
    candidates.push(PathBuf::from("/usr/local/bin/umbriel"));
    candidates.push(PathBuf::from("/usr/bin/umbriel"));
    candidates
        .into_iter()
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
}

pub fn version(binary: &Path) -> Result<String> {
    let output = Command::new(binary)
        .arg("--version")
        .output()
        .with_context(|| format!("could not run {}", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} --version exited with {}",
            binary.display(),
            output.status
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .lines()
        .next()
        .unwrap_or("umbriel (unknown)")
        .trim()
        .to_string())
}

pub fn schema(binary: &Path) -> Result<SchemaDoc> {
    let output = Command::new(binary)
        .args(["config", "schema", "--json"])
        .output()
        .with_context(|| format!("could not run {}", binary.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "{} config schema --json exited with {}\n{}",
            binary.display(),
            output.status,
            stderr.trim()
        );
    }
    serde_json::from_slice(&output.stdout).context("could not parse the Umbriel schema JSON")
}

/// Umbriel reports no scrolling column for a window that is tiled in a non-scrolling
/// layout, so an absent `column` must never look like the first column.
fn no_column() -> i64 {
    -1
}

#[derive(Debug, Clone, Deserialize)]
pub struct WindowInfo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub app_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub workspace: String,
    #[serde(default)]
    pub xdg_tag: String,
    #[serde(default)]
    pub content_type: String,
    #[serde(default)]
    pub parent: String,
    #[serde(default)]
    pub scratchpad: String,
    #[serde(default)]
    pub floating: bool,
    #[serde(default)]
    pub focused: bool,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub maximized_to_edges: bool,
    #[serde(default)]
    /// Reported by the live listing; a minimized window is always floating, so
    /// rule matching reads `floating` instead.
    #[allow(dead_code)]
    pub minimized: bool,
    /// Scrolling-strip column, or `-1` when the layout has no client-stable column.
    #[serde(default = "no_column")]
    pub column: i64,
    #[serde(default)]
    pub xwayland: bool,
    #[serde(default)]
    pub urgent: bool,
}

impl Default for WindowInfo {
    fn default() -> Self {
        Self {
            id: String::new(),
            app_id: String::new(),
            title: String::new(),
            pid: 0,
            output: String::new(),
            workspace: String::new(),
            xdg_tag: String::new(),
            content_type: String::new(),
            parent: String::new(),
            scratchpad: String::new(),
            floating: false,
            focused: false,
            active: false,
            pinned: false,
            fullscreen: false,
            maximized: false,
            maximized_to_edges: false,
            minimized: false,
            column: -1,
            xwayland: false,
            urgent: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionArg {
    pub name: String,
    pub required: bool,
    pub variadic: bool,
    pub raw: bool,
    pub choices: Vec<String>,
    pub flag: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ActionInfo {
    pub name: String,
    pub usage: String,
    pub description: String,
    pub args: Vec<ActionArg>,
}

pub fn parse_action_args(usage: &str) -> Vec<ActionArg> {
    let tokens = split_usage_tokens(usage);
    tokens
        .iter()
        .skip(1)
        .filter_map(|token| parse_action_arg(token))
        .collect()
}

fn split_usage_tokens(usage: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    for character in usage.chars() {
        match character {
            '<' | '[' => {
                depth += 1;
                current.push(character);
            }
            '>' | ']' => {
                depth = depth.saturating_sub(1);
                current.push(character);
            }
            character if character.is_whitespace() && depth == 0 => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            character => current.push(character),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn parse_action_arg(token: &str) -> Option<ActionArg> {
    let open = token.find('<')?;
    let close = token[open + 1..].find('>')? + open + 1;
    let inner = token[open + 1..close].trim();
    if inner.is_empty() {
        return None;
    }
    let optional = token[..open].contains('[') && token[close + 1..].contains(']');
    let flag = parse_flag_prefix(&token[..open]);

    if inner.contains('|') {
        let choices: Vec<String> = inner
            .split('|')
            .filter_map(|part| {
                let first = part.split_whitespace().next()?;
                let cleaned = first.trim_matches(|character| character == '[' || character == ']');
                (!cleaned.is_empty()).then(|| cleaned.to_string())
            })
            .collect();
        if choices.is_empty() {
            return None;
        }
        let raw = choice_group_has_variadic_tail(inner);
        return Some(ActionArg {
            name: "value".to_string(),
            required: !optional,
            variadic: false,
            raw,
            choices,
            flag,
        });
    }

    let variadic = inner.ends_with("...");
    let name = inner
        .strip_suffix("...")
        .unwrap_or(inner)
        .trim()
        .trim_matches(|character| character == '[' || character == ']');
    let name = name.split_whitespace().next()?;
    Some(ActionArg {
        name: name.to_string(),
        required: !optional,
        variadic,
        raw: false,
        choices: Vec::new(),
        flag,
    })
}

/// Detect alternates such as `toggle [mode1 mode2 ...]` whose trailing
/// bracketed variadic tail must be appended verbatim rather than quoted.
fn choice_group_has_variadic_tail(inner: &str) -> bool {
    inner.split('|').any(|part| {
        let Some(open) = part.find('[') else {
            return false;
        };
        let Some(close) = part[open + 1..].find(']') else {
            return false;
        };
        part[open + 1..open + 1 + close].trim().ends_with("...")
    })
}

fn parse_flag_prefix(prefix: &str) -> Option<String> {
    let prefix = prefix.trim();
    let prefix = prefix.strip_prefix('[').unwrap_or(prefix).trim_start();
    (!prefix.is_empty() && prefix.starts_with("--")).then(|| prefix.to_string())
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LayerInfo {
    #[serde(default)]
    pub namespace: String,
    #[serde(default)]
    pub layer: String,
    #[serde(default)]
    pub mapped: bool,
}

pub fn actions(binary: &Path) -> Result<Vec<ActionInfo>> {
    let output = Command::new(binary)
        .args(["msg", "--help"])
        .output()
        .with_context(|| format!("could not run {}", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} msg --help exited with {}",
            binary.display(),
            output.status
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut actions = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty()
            || line.trim_start().starts_with("Usage:")
            || line.trim_start().starts_with("Commands:")
        {
            continue;
        }
        let trimmed = line.trim_start();
        let Some(split) = trimmed.find("  ") else {
            continue;
        };
        let usage = trimmed[..split].trim().to_string();
        let description = trimmed[split..].trim().to_string();
        let Some(name) = usage.split_whitespace().next() else {
            continue;
        };
        if name.is_empty() || name == "Options:" || name == "Commands:" {
            continue;
        }
        actions.push(ActionInfo {
            name: name.to_string(),
            args: parse_action_args(&usage),
            usage,
            description,
        });
    }
    Ok(actions)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct OutputInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub make: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub serial: String,
    /// `"make model serial"` when the display reports any EDID identity field,
    /// else `null`.
    #[serde(default)]
    pub config_name: Option<String>,
    /// Modes the display advertises, in the order Umbriel reports them.
    #[serde(default)]
    pub modes: Vec<OutputModeInfo>,
}

/// One mode a connected output advertises.
#[derive(Debug, Clone, Deserialize)]
pub struct OutputModeInfo {
    pub width: i64,
    pub height: i64,
    /// Refresh rate in millihertz; `0` when the mode carries none.
    pub refresh_mhz: i64,
    #[serde(default)]
    #[allow(dead_code)]
    pub preferred: bool,
    #[serde(default)]
    #[allow(dead_code)]
    pub current: bool,
}

/// Format a mode the way Umbriel's `output_mode` parser accepts it:
/// `WIDTHxHEIGHT`, or `WIDTHxHEIGHT@HZ` with the millihertz refresh written in
/// thousandths and trailing zeros trimmed. Integer arithmetic only, so no
/// floating-point formatting drift.
pub fn format_output_mode(width: i64, height: i64, refresh_mhz: i64) -> String {
    if refresh_mhz == 0 {
        return format!("{width}x{height}");
    }
    let hertz = refresh_mhz / 1000;
    let thousandths = refresh_mhz % 1000;
    if thousandths == 0 {
        return format!("{width}x{height}@{hertz}");
    }
    let mut fraction = format!("{thousandths:03}");
    while fraction.ends_with('0') {
        fraction.pop();
    }
    format!("{width}x{height}@{hertz}.{fraction}")
}

/// Advertised modes in Umbriel's order, then `highest_refresh` and
/// `highest_resolution`. Empty input yields no choices, so a caller can keep its
/// plain text field.
pub fn output_mode_choices(modes: &[OutputModeInfo]) -> Vec<String> {
    if modes.is_empty() {
        return Vec::new();
    }
    let mut choices = Vec::new();
    for mode in modes {
        push_unique(
            &mut choices,
            &format_output_mode(mode.width, mode.height, mode.refresh_mhz),
        );
    }
    push_unique(&mut choices, "highest_refresh");
    push_unique(&mut choices, "highest_resolution");
    choices
}

pub fn outputs(binary: &Path) -> Result<Vec<OutputInfo>> {
    let output = Command::new(binary)
        .args(["outputs", "--json"])
        .output()
        .with_context(|| format!("could not run {}", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} outputs --json exited with {}",
            binary.display(),
            output.status
        );
    }
    serde_json::from_slice(&output.stdout).context("could not parse outputs JSON")
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EffectsInfo {
    #[serde(default)]
    pub presets: Vec<EffectPresetInfo>,
    #[serde(default)]
    pub pools: Vec<EffectPoolInfo>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EffectPresetInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub state: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub overlay: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EffectPoolInfo {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub policy: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub members: Vec<EffectPoolMember>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EffectPoolMember {
    #[serde(default)]
    #[allow(dead_code)]
    pub name: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub held: i64,
}

pub fn effects(binary: &Path) -> Result<EffectsInfo> {
    let output = Command::new(binary)
        .args(["effects", "--json"])
        .output()
        .with_context(|| format!("could not run {}", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} effects --json exited with {}",
            binary.display(),
            output.status
        );
    }
    serde_json::from_slice(&output.stdout).context("could not parse effects JSON")
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct WorkspaceInfo {
    #[serde(default)]
    #[allow(dead_code)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub index: i64,
    #[serde(default)]
    pub named: bool,
    /// Layout name: `scrolling`, `dwindle`, `master`, or `stacking`.
    #[serde(default)]
    pub layout: String,
}

pub fn workspaces(binary: &Path) -> Result<Vec<WorkspaceInfo>> {
    let output = Command::new(binary)
        .args(["workspaces", "--json"])
        .output()
        .with_context(|| format!("could not run {}", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} workspaces --json exited with {}",
            binary.display(),
            output.status
        );
    }
    serde_json::from_slice(&output.stdout).context("could not parse workspaces JSON")
}

pub fn humanize_action_arg(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    let mut humanized = name.replace(['-', '_'], " ");
    if let Some(first) = humanized.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    humanized
}

pub const CUSTOM_ARG_VALUE: &str = "Custom…";

pub fn argument_presets(
    arg: &ActionArg,
    action: &str,
    outputs: &[OutputInfo],
    windows: &[WindowInfo],
    workspaces: &[WorkspaceInfo],
    effects: &EffectsInfo,
    scratchpads: &[String],
) -> Vec<String> {
    let choice_group = !arg.choices.is_empty();
    let mut values = if choice_group {
        arg.choices.clone()
    } else {
        match arg.name.as_str() {
            "output" => unique_non_empty(outputs.iter().map(|output| output.name.as_str())),
            "window-id" => unique_non_empty(windows.iter().map(|window| window.id.as_str())),
            "workspace" => {
                let mut names = Vec::new();
                for workspace in workspaces {
                    let name = if !workspace.name.is_empty() {
                        workspace.name.clone()
                    } else if workspace.index > 0 {
                        workspace.index.to_string()
                    } else {
                        continue;
                    };
                    push_unique(&mut names, &name);
                }
                names
            }
            "index" => {
                let mut values: Vec<String> = (1..=9).map(|number| number.to_string()).collect();
                values.extend(["-1", "-2", "-3"].iter().map(|value| value.to_string()));
                values
            }
            "delta" => [
                "-0.5", "-0.25", "-0.1", "-0.02", "0.02", "0.1", "0.25", "0.5",
            ]
            .iter()
            .map(|value| value.to_string())
            .collect(),
            "delta-x" | "delta-y" => ["-100", "-50", "-25", "-10", "10", "25", "50", "100"]
                .iter()
                .map(|value| value.to_string())
                .collect(),
            "fraction" => [
                "0.1", "0.25", "0.333", "0.5", "0.667", "0.75", "1.0", "1.5", "2.0", "3.0", "4.0",
            ]
            .iter()
            .map(|value| value.to_string())
            .collect(),
            "nits" => ["80", "100", "200", "400", "600", "800", "1000"]
                .iter()
                .map(|value| value.to_string())
                .collect(),
            "pool" => effect_pool_presets(action, effects),
            "name" if action.starts_with("effect-") => effect_name_presets(action, effects),
            "scratchpad" => scratchpads.to_vec(),
            "cmd" | "name" | "x" | "y" | "destination" | "anchor" | "action" => Vec::new(),
            _ => Vec::new(),
        }
    };
    if !choice_group && !values.is_empty() {
        values.push(CUSTOM_ARG_VALUE.to_string());
    }
    let mut unique = Vec::with_capacity(values.len());
    for value in values {
        push_unique(&mut unique, &value);
    }
    unique
}

/// The effect kind encoded in an `effect-<kind>-…` action name.
fn effect_kind(action: &str) -> Option<&str> {
    let kind = action.strip_prefix("effect-")?.split('-').next()?;
    matches!(kind, "border" | "window" | "screen" | "cursor").then_some(kind)
}

fn effect_pool_presets(action: &str, effects: &EffectsInfo) -> Vec<String> {
    let Some(kind) = effect_kind(action) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for pool in &effects.pools {
        if pool.kind == kind {
            push_unique(&mut names, &pool.name);
        }
    }
    names
}

fn effect_name_presets(action: &str, effects: &EffectsInfo) -> Vec<String> {
    let kind = effect_kind(action);
    let mut names = Vec::new();
    for preset in &effects.presets {
        if kind.is_some_and(|kind| preset.kind == kind) {
            push_unique(&mut names, &preset.name);
        }
    }
    for pool in &effects.pools {
        if kind.is_some_and(|kind| pool.kind == kind) {
            push_unique(&mut names, &pool.name);
        }
    }
    push_unique(&mut names, "off");
    names
}

fn push_unique(values: &mut Vec<String>, value: &str) {
    if value.is_empty() || values.iter().any(|existing| existing == value) {
        return;
    }
    values.push(value.to_string());
}

fn unique_non_empty<'a>(items: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut values = Vec::new();
    for item in items {
        push_unique(&mut values, item);
    }
    values
}

pub fn quote_action_value(value: &str) -> String {
    if !value
        .chars()
        .any(|character| character.is_whitespace() || matches!(character, '\'' | '"' | '\\'))
    {
        return value.to_string();
    }
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            character => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

pub fn action_line(
    name: &str,
    args: &[ActionArg],
    values: &[String],
    name_modes: &[bool],
) -> String {
    let mut line = String::from(name);
    for (index, value) in values.iter().enumerate() {
        if value.trim().is_empty() {
            continue;
        }
        let arg = args.get(index);
        let named = arg.is_some_and(|arg| arg.name == "workspace")
            && name_modes.get(index).copied().unwrap_or(false);
        line.push(' ');
        if named {
            line.push_str("--name ");
        } else if let Some(flag) = arg.and_then(|arg| arg.flag.as_deref()) {
            line.push_str(flag);
            line.push(' ');
        }
        if arg.is_some_and(|arg| arg.variadic || arg.raw) {
            line.push_str(value);
        } else {
            line.push_str(&quote_action_value(value));
        }
    }
    line
}

pub fn action_name(action: &str) -> Option<String> {
    split_action_words(action)?.into_iter().next()
}

pub fn split_action_words(text: &str) -> Option<Vec<String>> {
    split_action_words_spanned(text).map(|words| words.into_iter().map(|(word, _)| word).collect())
}

fn split_action_words_spanned(text: &str) -> Option<Vec<(String, usize)>> {
    let characters: Vec<(usize, char)> = text.char_indices().collect();
    let mut words = Vec::new();
    let mut word = String::new();
    let mut start = 0usize;
    let mut in_word = false;
    let mut index = 0usize;
    while index < characters.len() {
        let (offset, character) = characters[index];
        if matches!(character, ' ' | '\t' | '\n' | '\r') {
            if in_word {
                words.push((std::mem::take(&mut word), start));
                in_word = false;
            }
            index += 1;
            continue;
        }
        if !in_word {
            in_word = true;
            start = offset;
        }
        match character {
            '\'' => {
                let close = (index + 1..characters.len())
                    .find(|candidate| characters[*candidate].1 == '\'')?;
                word.extend(
                    characters[index + 1..close]
                        .iter()
                        .map(|(_, character)| character),
                );
                index = close + 1;
            }
            '"' => {
                let mut closed = false;
                index += 1;
                while index < characters.len() {
                    let character = characters[index].1;
                    if character == '"' {
                        closed = true;
                        index += 1;
                        break;
                    }
                    if character == '\\'
                        && index + 1 < characters.len()
                        && matches!(characters[index + 1].1, '"' | '\\')
                    {
                        index += 1;
                    }
                    word.push(characters[index].1);
                    index += 1;
                }
                if !closed {
                    return None;
                }
            }
            '\\' => {
                if index + 1 >= characters.len() {
                    return None;
                }
                index += 1;
                word.push(characters[index].1);
                index += 1;
            }
            character => {
                word.push(character);
                index += 1;
            }
        }
    }
    if in_word {
        words.push((word, start));
    }
    Some(words)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedAction {
    pub values: Vec<String>,
    pub name_modes: Vec<bool>,
}

pub fn parse_action_values(action: &str, name: &str, args: &[ActionArg]) -> Option<ParsedAction> {
    let words = split_action_words(action)?;
    if words.first().map(String::as_str) != Some(name) {
        return None;
    }
    let words = split_action_words_spanned(action)?;

    let mut values = vec![String::new(); args.len()];
    let mut name_modes = vec![false; args.len()];
    let positional: Vec<usize> = args
        .iter()
        .enumerate()
        .filter_map(|(index, arg)| arg.flag.is_none().then_some(index))
        .collect();
    let workspace_position = args
        .iter()
        .position(|arg| arg.flag.is_none() && arg.name == "workspace");
    let mut next_positional = 0usize;
    let mut index = 1usize;
    while index < words.len() {
        let word = words[index].0.as_str();
        if word == "--name"
            && let Some(arg_index) = workspace_position
        {
            let (value, _) = words.get(index + 1)?;
            values[arg_index] = value.clone();
            name_modes[arg_index] = true;
            if positional.get(next_positional) == Some(&arg_index) {
                next_positional += 1;
            }
            index += 2;
            continue;
        }
        if let Some(arg_index) = args
            .iter()
            .position(|arg| arg.flag.as_deref() == Some(word))
        {
            let (value, _) = words.get(index + 1)?;
            values[arg_index] = value.clone();
            index += 2;
            continue;
        }
        let &arg_index = positional.get(next_positional)?;
        if args[arg_index].variadic || args[arg_index].raw {
            values[arg_index] = action[words[index].1..].trim_end().to_string();
            return Some(ParsedAction { values, name_modes });
        }
        if word.starts_with("--") {
            return None;
        }
        values[arg_index] = word.to_string();
        next_positional += 1;
        index += 1;
    }
    Some(ParsedAction { values, name_modes })
}

pub fn has_missing_required(args: &[ActionArg], values: &[String]) -> bool {
    args.iter().enumerate().any(|(index, arg)| {
        arg.required
            && values
                .get(index)
                .is_none_or(|value| value.trim().is_empty())
    })
}

pub fn windows(binary: &Path) -> Result<Vec<WindowInfo>> {
    let output = Command::new(binary)
        .args(["windows", "--json"])
        .output()
        .with_context(|| format!("could not run {}", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} windows --json exited with {}",
            binary.display(),
            output.status
        );
    }
    serde_json::from_slice(&output.stdout).context("could not parse windows JSON")
}

pub fn layers(binary: &Path) -> Result<Vec<LayerInfo>> {
    let output = Command::new(binary)
        .args(["layers", "--json"])
        .output()
        .with_context(|| format!("could not run {}", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} layers --json exited with {}",
            binary.display(),
            output.status
        );
    }
    serde_json::from_slice(&output.stdout).context("could not parse layers JSON")
}

pub fn get(binary: &Path, path: &str) -> Result<GetReport> {
    let output = Command::new(binary)
        .args(["config", "get", path, "--json"])
        .output()
        .with_context(|| format!("could not run {}", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} config get {} exited with {}\n{}",
            binary.display(),
            path,
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    serde_json::from_slice(&output.stdout).context("could not parse config get JSON")
}

pub fn set(binary: &Path, path: &str, value: &str) -> Result<()> {
    run(binary, &["config", "set", path, value])
}

pub fn unset(binary: &Path, path: &str) -> Result<()> {
    run(binary, &["config", "unset", path])
}

fn run(binary: &Path, args: &[&str]) -> Result<()> {
    let output = Command::new(binary)
        .args(args)
        .output()
        .with_context(|| format!("could not run {}", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} {} exited with {}\n{}",
            binary.display(),
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

/// Serialize a TOML value as the single value argument accepted by
/// `umbriel config set`, e.g. `"Inter 10"`, `2`, `[0.5, 1.0]`.
pub fn to_toml_literal(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => quote_string(text),
        toml::Value::Integer(number) => number.to_string(),
        toml::Value::Float(number) => {
            if number.is_nan() {
                "nan".to_string()
            } else if number.is_infinite() {
                if *number > 0.0 {
                    "inf".to_string()
                } else {
                    "-inf".to_string()
                }
            } else {
                let mut text = number.to_string();
                if !text.contains(['.', 'e', 'E']) {
                    text.push_str(".0");
                }
                text
            }
        }
        toml::Value::Boolean(flag) => flag.to_string(),
        toml::Value::Datetime(datetime) => datetime.to_string(),
        toml::Value::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(to_toml_literal)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        toml::Value::Table(table) => format!(
            "{{ {} }}",
            table
                .iter()
                .map(|(key, value)| format!("{} = {}", quote_key(key), to_toml_literal(value)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn quote_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            character if (character as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04X}", character as u32));
            }
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

fn quote_key(key: &str) -> String {
    if !key.is_empty()
        && key.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
    {
        key.to_string()
    } else {
        quote_string(key)
    }
}

pub fn validate(binary: &Path, config: Option<&Path>) -> Result<ValidateReport> {
    let output = run_validator(binary, config)?;
    if output.stdout.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "{} config validate --json exited with {}\n{}",
            binary.display(),
            output.status,
            stderr.trim()
        );
    }
    serde_json::from_slice(&output.stdout).context("could not parse config validate JSON")
}

fn run_validator(binary: &Path, config: Option<&Path>) -> Result<std::process::Output> {
    let mut command = Command::new(binary);
    command.args(["config", "validate"]);
    if let Some(config) = config {
        command.arg("-c").arg(config);
    }
    command.arg("--json");
    let context = || format!("could not run {}", binary.display());

    #[cfg(test)]
    {
        // A concurrently forked child (another test's `Command::output`) can still
        // hold this test's freshly written script until it calls execve, because
        // CLOEXEC is only honoured at exec time. execve here then fails with
        // ETXTBSY, so retry briefly instead of failing the save.
        let mut attempt = 0;
        loop {
            match command.output() {
                Ok(output) => return Ok(output),
                Err(error)
                    if error.kind() == std::io::ErrorKind::ExecutableFileBusy && attempt < 50 =>
                {
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                Err(error) => return Err(error).with_context(context),
            }
        }
    }

    #[cfg(not(test))]
    {
        command.output().with_context(context)
    }
}

/// How [`discover_config_source`] selected the configuration root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigSource {
    /// The `--config` / `App::new` argument.
    Explicit,
    /// `$VESPERA_CONFIG`.
    Environment,
    /// An existing file under the user's config roots.
    User,
    /// An existing file under a packaged root (`$XDG_CONFIG_DIRS`, `/usr/share`,
    /// or `/usr/local/share`).
    Packaged,
    /// An absent user path discovery fell back to; creation is offered only when
    /// the path gates agree it is user-owned.
    MissingUser,
}

impl ConfigSource {
    /// An explicit or environment selection is pinned: refresh never promotes
    /// over it.
    pub fn is_pinned(self) -> bool {
        matches!(self, Self::Explicit | Self::Environment)
    }
}

/// Find the config file Umbriel would use, without starting the compositor.
///
/// Production code uses [`discover_config_source`] so it can pin the selection;
/// this path-only wrapper remains for discovery tests.
#[cfg(test)]
pub fn discover_config(explicit: Option<PathBuf>) -> PathBuf {
    discover_config_source(explicit).0
}

/// Find the config file and classify how it was selected.
///
/// Discovery prefers an explicit path, then `$VESPERA_CONFIG`, then an existing
/// user config, then a packaged one, and finally the user path for first-run
/// creation. The classification lets the caller pin the first two and promote
/// only over a packaged or missing-user selection.
pub fn discover_config_source(explicit: Option<PathBuf>) -> (PathBuf, ConfigSource) {
    if let Some(path) = explicit {
        return (path, ConfigSource::Explicit);
    }
    if let Some(path) = std::env::var_os("VESPERA_CONFIG").map(PathBuf::from) {
        return (path, ConfigSource::Environment);
    }
    if let Some(path) = user_config_path()
        && path.exists()
    {
        return (path, ConfigSource::User);
    }
    if let Some(path) = packaged_config_path() {
        return (path, ConfigSource::Packaged);
    }
    (
        user_config_path().unwrap_or_else(|| PathBuf::from("/nonexistent/umbriel/config.toml")),
        ConfigSource::MissingUser,
    )
}

pub fn user_config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("umbriel").join("config.toml"))
}

fn packaged_config_path() -> Option<PathBuf> {
    let data_dirs = std::env::var_os("XDG_CONFIG_DIRS")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/etc/xdg".to_string());
    for directory in data_dirs.split(':') {
        let candidate = PathBuf::from(directory).join("umbriel").join("config.toml");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    for prefix in ["/usr/share", "/usr/local/share"] {
        let candidate = PathBuf::from(prefix).join("umbriel").join("config.toml");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{
        ActionArg, CUSTOM_ARG_VALUE, EffectPoolInfo, EffectPresetInfo, EffectsInfo, OutputInfo,
        ParsedAction, WindowInfo, WorkspaceInfo, action_line, action_name, argument_presets,
        has_missing_required, humanize_action_arg, is_executable, parse_action_args,
        parse_action_values, quote_action_value, split_action_words, to_toml_literal,
    };
    use std::path::Path;
    use toml::Value;

    fn presets(
        arg: &ActionArg,
        action: &str,
        outputs: &[OutputInfo],
        windows: &[WindowInfo],
        workspaces: &[WorkspaceInfo],
    ) -> Vec<String> {
        argument_presets(
            arg,
            action,
            outputs,
            windows,
            workspaces,
            &EffectsInfo::default(),
            &[],
        )
    }

    fn effects_fixture() -> EffectsInfo {
        let preset = |name: &str, kind: &str| EffectPresetInfo {
            name: name.to_string(),
            kind: kind.to_string(),
            ..Default::default()
        };
        let pool = |name: &str, kind: &str| EffectPoolInfo {
            name: name.to_string(),
            kind: kind.to_string(),
            ..Default::default()
        };
        EffectsInfo {
            presets: vec![
                preset("border-a", "border"),
                preset("border-b", "border"),
                preset("window-a", "window"),
                preset("screen-a", "screen"),
                preset("cursor-a", "cursor"),
            ],
            pools: vec![
                pool("border-pool", "border"),
                pool("window-pool", "window"),
                pool("screen-pool", "screen"),
                pool("cursor-pool", "cursor"),
            ],
        }
    }

    fn named_arg(name: &str) -> ActionArg {
        ActionArg {
            name: name.to_string(),
            ..Default::default()
        }
    }

    fn parsed(values: &[&str]) -> Option<ParsedAction> {
        let name_modes = vec![false; values.len()];
        parsed_with(values, &name_modes)
    }

    fn parsed_with(values: &[&str], name_modes: &[bool]) -> Option<ParsedAction> {
        Some(ParsedAction {
            values: values.iter().map(|value| value.to_string()).collect(),
            name_modes: name_modes.to_vec(),
        })
    }

    #[test]
    fn executable_check_rejects_missing_files() {
        assert!(!is_executable(Path::new("/nonexistent/umbriel")));
        let current = std::env::current_exe().unwrap();
        assert!(is_executable(&current));
    }

    #[test]
    fn literals_round_trip_through_toml() {
        let values = [
            Value::String("Inter 10".into()),
            Value::String("quote \" and newline \n and slash \\".into()),
            Value::Integer(12),
            Value::Float(1.0),
            Value::Float(0.05),
            Value::Boolean(true),
            Value::Array(vec![
                Value::String("one".into()),
                Value::String("two".into()),
            ]),
        ];
        for value in values {
            let document = format!("x = {}", to_toml_literal(&value));
            let parsed: Value = toml::from_str(&document).unwrap();
            assert_eq!(parsed.get("x"), Some(&value), "{document}");
        }
    }

    #[test]
    fn parses_required_optional_variadic_and_choice_arguments() {
        assert_eq!(
            parse_action_args("spawn <cmd...>"),
            vec![ActionArg {
                name: "cmd".to_string(),
                required: true,
                variadic: true,
                raw: false,
                choices: Vec::new(),
                flag: None,
            }]
        );
        assert_eq!(
            parse_action_args("window-focus <window-id>"),
            vec![ActionArg {
                name: "window-id".to_string(),
                required: true,
                variadic: false,
                raw: false,
                choices: Vec::new(),
                flag: None,
            }]
        );
        assert_eq!(
            parse_action_args("screencast-set-output [<output>]"),
            vec![ActionArg {
                name: "output".to_string(),
                required: false,
                variadic: false,
                raw: false,
                choices: Vec::new(),
                flag: None,
            }]
        );
        assert_eq!(
            parse_action_args("window-move <left|right|top>"),
            vec![ActionArg {
                name: "value".to_string(),
                required: true,
                variadic: false,
                raw: false,
                choices: vec!["left".to_string(), "right".to_string(), "top".to_string()],
                flag: None,
            }]
        );
    }

    #[test]
    fn parses_flag_arguments_as_optional() {
        assert_eq!(
            parse_action_args("workspace-switch <workspace> [--output <output>]"),
            vec![
                ActionArg {
                    name: "workspace".to_string(),
                    required: true,
                    variadic: false,
                    raw: false,
                    choices: Vec::new(),
                    flag: None,
                },
                ActionArg {
                    name: "output".to_string(),
                    required: false,
                    variadic: false,
                    raw: false,
                    choices: Vec::new(),
                    flag: Some("--output".to_string()),
                },
            ]
        );
        assert_eq!(
            parse_action_args("window-move-by <delta-x> <delta-y> [--window <window-id>]"),
            vec![
                ActionArg {
                    name: "delta-x".to_string(),
                    required: true,
                    variadic: false,
                    raw: false,
                    choices: Vec::new(),
                    flag: None,
                },
                ActionArg {
                    name: "delta-y".to_string(),
                    required: true,
                    variadic: false,
                    raw: false,
                    choices: Vec::new(),
                    flag: None,
                },
                ActionArg {
                    name: "window-id".to_string(),
                    required: false,
                    variadic: false,
                    raw: false,
                    choices: Vec::new(),
                    flag: Some("--window".to_string()),
                },
            ]
        );
        assert_eq!(
            parse_action_args("effect-screen-set <name> [--output <output>]"),
            vec![
                ActionArg {
                    name: "name".to_string(),
                    required: true,
                    variadic: false,
                    raw: false,
                    choices: Vec::new(),
                    flag: None,
                },
                ActionArg {
                    name: "output".to_string(),
                    required: false,
                    variadic: false,
                    raw: false,
                    choices: Vec::new(),
                    flag: Some("--output".to_string()),
                },
            ]
        );
    }

    #[test]
    fn parses_flag_prefixes_on_choice_arguments() {
        assert_eq!(
            parse_action_args("mode-set [--mode <left|right>]"),
            vec![ActionArg {
                name: "value".to_string(),
                required: false,
                variadic: false,
                raw: false,
                choices: vec!["left".to_string(), "right".to_string()],
                flag: Some("--mode".to_string()),
            }]
        );
    }

    #[test]
    fn parses_layout_set_choices_with_a_bracketed_sub_syntax() {
        let args = parse_action_args(
            "layout-set <scrolling|dwindle|master|stacking|toggle [mode1 mode2 ...]>",
        );
        assert_eq!(
            args,
            vec![ActionArg {
                name: "value".to_string(),
                required: true,
                variadic: false,
                raw: true,
                choices: vec![
                    "scrolling".to_string(),
                    "dwindle".to_string(),
                    "master".to_string(),
                    "stacking".to_string(),
                    "toggle".to_string(),
                ],
                flag: None,
            }]
        );
    }

    #[test]
    fn no_argument_usage_has_no_parsed_arguments() {
        assert!(parse_action_args("screencast-follow-stop").is_empty());
        assert!(parse_action_args("broken <").is_empty());
    }

    #[test]
    fn action_line_skips_empty_optional_values() {
        assert_eq!(
            action_line("screencast-follow-stop", &[], &[], &[]),
            "screencast-follow-stop"
        );
        assert_eq!(
            action_line(
                "window-focus",
                &[],
                &["".to_string(), "42".to_string(), "".to_string()],
                &[],
            ),
            "window-focus 42"
        );
        assert_eq!(
            action_line(
                "column-focus-tab",
                &[],
                &["1".to_string(), "unexpected".to_string()],
                &[],
            ),
            "column-focus-tab 1 unexpected"
        );
    }

    #[test]
    fn action_line_places_flags_before_their_values() {
        let args = parse_action_args("workspace-switch <workspace> [--output <output>]");
        assert_eq!(
            action_line(
                "workspace-switch",
                &args,
                &["code".to_string(), String::new()],
                &[],
            ),
            "workspace-switch code"
        );
        assert_eq!(
            action_line(
                "workspace-switch",
                &args,
                &["code".to_string(), "DP-1".to_string()],
                &[],
            ),
            "workspace-switch code --output DP-1"
        );
        assert_eq!(
            action_line(
                "effect-screen-set",
                &parse_action_args("effect-screen-set <name> [--output <output>]"),
                &["blur".to_string(), "HDMI-A-1".to_string()],
                &[],
            ),
            "effect-screen-set blur --output HDMI-A-1"
        );
    }

    #[test]
    fn action_line_orders_mixed_positional_and_flag_arguments() {
        let args = parse_action_args("window-move-by <delta-x> <delta-y> [--window <window-id>]");
        assert_eq!(
            action_line(
                "window-move-by",
                &args,
                &["10".to_string(), "-5".to_string(), "win-1".to_string()],
                &[],
            ),
            "window-move-by 10 -5 --window win-1"
        );
    }

    #[test]
    fn missing_required_values_are_detected() {
        let args = parse_action_args("window-move <direction> [<output>]");
        assert!(has_missing_required(&args, &[]));
        assert!(has_missing_required(&args, &["".to_string()]));
        assert!(!has_missing_required(&args, &["left".to_string()]));
        assert!(!has_missing_required(
            &args,
            &["left".to_string(), "".to_string()]
        ));
    }

    #[test]
    fn humanized_argument_names_use_sentence_case() {
        assert_eq!(humanize_action_arg("window-id"), "Window id");
        assert_eq!(humanize_action_arg("window_id"), "Window id");
        assert_eq!(humanize_action_arg("cmd"), "Cmd");
        assert_eq!(humanize_action_arg("value"), "Value");
        assert_eq!(humanize_action_arg(""), "");
    }

    #[test]
    fn presets_use_live_outputs_windows_and_choices() {
        let outputs = [
            OutputInfo {
                name: "DP-1".to_string(),
                ..Default::default()
            },
            OutputInfo {
                name: String::new(),
                ..Default::default()
            },
            OutputInfo {
                name: "DP-1".to_string(),
                ..Default::default()
            },
            OutputInfo {
                name: "HDMI-A-1".to_string(),
                ..Default::default()
            },
        ];
        let windows = [
            WindowInfo {
                id: "window-a".to_string(),
                ..Default::default()
            },
            WindowInfo {
                id: String::new(),
                ..Default::default()
            },
            WindowInfo {
                id: "window-a".to_string(),
                ..Default::default()
            },
            WindowInfo {
                id: "window-b".to_string(),
                ..Default::default()
            },
        ];
        let workspaces = [
            WorkspaceInfo {
                id: "1".to_string(),
                name: "code".to_string(),
                index: 1,
                named: true,
                ..Default::default()
            },
            WorkspaceInfo {
                id: "2".to_string(),
                name: String::new(),
                index: 2,
                named: false,
                ..Default::default()
            },
        ];

        let output_arg = ActionArg {
            name: "output".to_string(),
            required: true,
            ..Default::default()
        };
        assert_eq!(
            presets(&output_arg, "", &outputs, &windows, &workspaces),
            vec![
                "DP-1".to_string(),
                "HDMI-A-1".to_string(),
                CUSTOM_ARG_VALUE.to_string()
            ]
        );

        let window_arg = ActionArg {
            name: "window-id".to_string(),
            required: true,
            ..Default::default()
        };
        assert_eq!(
            presets(&window_arg, "", &outputs, &windows, &workspaces),
            vec![
                "window-a".to_string(),
                "window-b".to_string(),
                CUSTOM_ARG_VALUE.to_string()
            ]
        );

        let workspace_arg = ActionArg {
            name: "workspace".to_string(),
            required: true,
            ..Default::default()
        };
        assert_eq!(
            presets(&workspace_arg, "", &outputs, &windows, &workspaces),
            vec![
                "code".to_string(),
                "2".to_string(),
                CUSTOM_ARG_VALUE.to_string()
            ]
        );

        let choice_arg = ActionArg {
            name: "value".to_string(),
            required: true,
            choices: vec!["one".to_string(), "two".to_string()],
            ..Default::default()
        };
        assert_eq!(
            presets(&choice_arg, "", &outputs, &windows, &workspaces),
            vec!["one".to_string(), "two".to_string()]
        );

        let index_arg = ActionArg {
            name: "index".to_string(),
            required: true,
            ..Default::default()
        };
        let mut index_values: Vec<String> = (1..=9).map(|number| number.to_string()).collect();
        index_values.extend(["-1", "-2", "-3"].iter().map(|value| value.to_string()));
        index_values.push(CUSTOM_ARG_VALUE.to_string());
        assert_eq!(
            presets(&index_arg, "", &outputs, &windows, &workspaces),
            index_values
        );
    }

    #[test]
    fn argument_presets_cover_documented_domains() {
        let arg = |name: &str| ActionArg {
            name: name.to_string(),
            ..Default::default()
        };
        assert_eq!(
            presets(&arg("delta"), "", &[], &[], &[]),
            [
                "-0.5",
                "-0.25",
                "-0.1",
                "-0.02",
                "0.02",
                "0.1",
                "0.25",
                "0.5",
                CUSTOM_ARG_VALUE
            ]
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
        );
        assert_eq!(
            presets(&arg("delta-x"), "", &[], &[], &[]),
            [
                "-100",
                "-50",
                "-25",
                "-10",
                "10",
                "25",
                "50",
                "100",
                CUSTOM_ARG_VALUE
            ]
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
        );
        assert_eq!(
            presets(&arg("fraction"), "", &[], &[], &[]),
            [
                "0.1",
                "0.25",
                "0.333",
                "0.5",
                "0.667",
                "0.75",
                "1.0",
                "1.5",
                "2.0",
                "3.0",
                "4.0",
                CUSTOM_ARG_VALUE
            ]
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
        );
        assert_eq!(
            presets(&arg("nits"), "", &[], &[], &[]),
            [
                "80",
                "100",
                "200",
                "400",
                "600",
                "800",
                "1000",
                CUSTOM_ARG_VALUE
            ]
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
        );
        assert!(presets(&arg("cmd"), "", &[], &[], &[]).is_empty());
    }

    #[test]
    fn action_values_are_quoted_only_when_the_grammar_needs_it() {
        assert_eq!(quote_action_value("plain"), "plain");
        assert_eq!(quote_action_value(""), "");
        assert_eq!(quote_action_value("two words"), "\"two words\"");
        assert_eq!(quote_action_value("it's"), "\"it's\"");
        assert_eq!(
            quote_action_value("say \"hi\""),
            "\"say \\\"hi\\\"\"".to_string()
        );
        assert_eq!(quote_action_value("back\\slash"), "\"back\\\\slash\"");
    }

    #[test]
    fn action_word_splitting_mirrors_the_config_grammar() {
        assert_eq!(
            split_action_words("  alpha\tbeta\n"),
            Some(vec!["alpha".to_string(), "beta".to_string()])
        );
        assert_eq!(
            split_action_words("'two words' plain"),
            Some(vec!["two words".to_string(), "plain".to_string()])
        );
        assert_eq!(
            split_action_words(r#""two \"quoted\" words" plain"#),
            Some(vec![
                "two \"quoted\" words".to_string(),
                "plain".to_string()
            ])
        );
        assert_eq!(
            split_action_words("alpha\\ beta"),
            Some(vec!["alpha beta".to_string()])
        );
        assert_eq!(split_action_words(""), Some(Vec::new()));
        assert_eq!(split_action_words("'unterminated"), None);
        assert_eq!(split_action_words("\"unterminated"), None);
        assert_eq!(split_action_words("alpha\\"), None);
    }

    #[test]
    fn action_line_round_trips_through_parse_action_values() {
        let args = parse_action_args("workspace-switch <workspace> [--output <output>]");
        let line = action_line(
            "workspace-switch",
            &args,
            &["My web".to_string(), String::new()],
            &[],
        );
        assert_eq!(line, "workspace-switch \"My web\"");
        assert_eq!(
            parse_action_values(&line, "workspace-switch", &args),
            parsed(&["My web", ""])
        );

        let line = action_line(
            "workspace-switch",
            &args,
            &["code".to_string(), "DP-1".to_string()],
            &[],
        );
        assert_eq!(line, "workspace-switch code --output DP-1");
        assert_eq!(
            parse_action_values(&line, "workspace-switch", &args),
            parsed(&["code", "DP-1"])
        );

        let args = parse_action_args(
            "layout-set <scrolling|dwindle|master|stacking|toggle [mode1 mode2 ...]>",
        );
        let line = action_line("layout-set", &args, &["dwindle".to_string()], &[]);
        assert_eq!(
            parse_action_values(&line, "layout-set", &args),
            parsed(&["dwindle"])
        );

        let args = parse_action_args("window-move-by <delta-x> <delta-y> [--window <window-id>]");
        let line = action_line(
            "window-move-by",
            &args,
            &["10".to_string(), "-5".to_string(), "win-1".to_string()],
            &[],
        );
        assert_eq!(line, "window-move-by 10 -5 --window win-1");
        assert_eq!(
            parse_action_values(&line, "window-move-by", &args),
            parsed(&["10", "-5", "win-1"])
        );

        let args = parse_action_args("spawn <cmd...>");
        let line = action_line("spawn", &args, &["kitty -e htop".to_string()], &[]);
        assert_eq!(line, "spawn kitty -e htop");
        assert_eq!(
            parse_action_values(&line, "spawn", &args),
            parsed(&["kitty -e htop"])
        );
    }

    #[test]
    fn action_line_composes_named_workspaces_with_and_without_output() {
        let args = parse_action_args("workspace-switch <workspace> [--output <output>]");
        assert_eq!(
            action_line(
                "workspace-switch",
                &args,
                &["2".to_string(), String::new()],
                &[false, false]
            ),
            "workspace-switch 2"
        );
        assert_eq!(
            action_line(
                "workspace-switch",
                &args,
                &["2".to_string(), String::new()],
                &[true, false]
            ),
            "workspace-switch --name 2"
        );
        assert_eq!(
            action_line(
                "workspace-switch",
                &args,
                &["2".to_string(), "DP-1".to_string()],
                &[true, false]
            ),
            "workspace-switch --name 2 --output DP-1"
        );
        assert_eq!(
            action_line(
                "workspace-switch",
                &args,
                &["My web".to_string(), String::new()],
                &[true, false]
            ),
            "workspace-switch --name \"My web\""
        );
        assert_eq!(
            action_line(
                "workspace-switch",
                &args,
                &[String::new(), String::new()],
                &[true, false]
            ),
            "workspace-switch"
        );
    }

    #[test]
    fn parse_action_values_recognizes_named_workspaces() {
        let args = parse_action_args("workspace-switch <workspace> [--output <output>]");
        assert_eq!(
            parse_action_values("workspace-switch --name 2", "workspace-switch", &args),
            parsed_with(&["2", ""], &[true, false])
        );
        assert_eq!(
            parse_action_values(
                "workspace-switch --name 2 --output DP-1",
                "workspace-switch",
                &args
            ),
            parsed_with(&["2", "DP-1"], &[true, false])
        );
        assert_eq!(
            parse_action_values(
                "workspace-switch --output DP-1 --name 2",
                "workspace-switch",
                &args
            ),
            parsed_with(&["2", "DP-1"], &[true, false])
        );
        assert_eq!(
            parse_action_values("workspace-switch --name", "workspace-switch", &args),
            None
        );
        assert_eq!(
            parse_action_values(
                "workspace-switch --name \"My web\"",
                "workspace-switch",
                &args
            ),
            parsed_with(&["My web", ""], &[true, false])
        );
    }

    #[test]
    fn parse_action_values_handles_flags_before_positionals_and_rejects_extras() {
        let args = parse_action_args("workspace-switch <workspace> [--output <output>]");
        assert_eq!(
            parse_action_values(
                "workspace-switch --output DP-1 code",
                "workspace-switch",
                &args
            ),
            parsed(&["code", "DP-1"])
        );
        assert_eq!(
            parse_action_values("workspace-switch code extra", "workspace-switch", &args),
            None
        );
        assert_eq!(
            parse_action_values("window-focus 42", "workspace-switch", &args),
            None
        );

        let args = parse_action_args("spawn <cmd...>");
        assert_eq!(
            parse_action_values("spawn kitty  -e 'htop'", "spawn", &args),
            parsed(&["kitty  -e 'htop'"])
        );
    }

    #[test]
    fn layout_set_toggle_tail_is_raw_and_recomposed_unquoted() {
        let args = parse_action_args(
            "layout-set <scrolling|dwindle|master|stacking|toggle [mode1 mode2 ...]>",
        );
        assert!(args[0].raw);
        assert_eq!(
            parse_action_values("layout-set toggle scrolling master", "layout-set", &args),
            parsed(&["toggle scrolling master"])
        );
        let line = action_line(
            "layout-set",
            &args,
            &["toggle scrolling master".to_string()],
            &[],
        );
        assert_eq!(line, "layout-set toggle scrolling master");
        assert_eq!(
            parse_action_values(&line, "layout-set", &args),
            parsed(&["toggle scrolling master"])
        );
        assert_eq!(
            parse_action_values("layout-set master", "layout-set", &args),
            parsed(&["master"])
        );
    }

    #[test]
    fn parse_action_values_rejects_unknown_flags() {
        let args = parse_action_args("workspace-switch <workspace> [--output <output>]");
        assert_eq!(
            parse_action_values("workspace-switch --bogus code", "workspace-switch", &args),
            None
        );
        assert_eq!(
            parse_action_values("workspace-switch code --bogus", "workspace-switch", &args),
            None
        );
        assert_eq!(
            parse_action_values(
                "workspace-switch code --output DP-1",
                "workspace-switch",
                &args
            ),
            parsed(&["code", "DP-1"])
        );
    }

    #[test]
    fn raw_positionals_absorb_leading_dash_words() {
        let args = parse_action_args("spawn <cmd...>");
        assert_eq!(
            parse_action_values("spawn --single-instance kitty", "spawn", &args),
            parsed(&["--single-instance kitty"])
        );
        assert_eq!(
            parse_action_values("spawn -e htop", "spawn", &args),
            parsed(&["-e htop"])
        );

        let args = parse_action_args("spawn-floating <cmd...>");
        assert_eq!(
            parse_action_values("spawn-floating --class=foo bar", "spawn-floating", &args),
            parsed(&["--class=foo bar"])
        );

        let args = vec![
            ActionArg {
                name: "class".to_string(),
                required: true,
                ..Default::default()
            },
            ActionArg {
                name: "cmd".to_string(),
                required: true,
                variadic: true,
                ..Default::default()
            },
        ];
        assert_eq!(
            parse_action_values(
                "spawn-floating foo --single-instance kitty",
                "spawn-floating",
                &args
            ),
            parsed(&["foo", "--single-instance kitty"])
        );
    }

    #[test]
    fn action_name_is_the_first_token() {
        assert_eq!(
            action_name("layout-set toggle scrolling master"),
            Some("layout-set".to_string())
        );
        assert_eq!(
            action_name("  spawn 'kitty' --flag"),
            Some("spawn".to_string())
        );
        assert_eq!(action_name(""), None);
        assert_eq!(action_name("'unterminated"), None);
    }

    #[test]
    fn workspace_presets_fall_back_to_the_index_and_skip_unknown_entries() {
        let workspaces = [
            WorkspaceInfo {
                id: "DP-2:1".to_string(),
                name: "code".to_string(),
                index: 1,
                named: true,
                ..Default::default()
            },
            WorkspaceInfo {
                id: "DP-2:2".to_string(),
                name: String::new(),
                index: 2,
                named: false,
                ..Default::default()
            },
            WorkspaceInfo {
                id: "DP-2:3".to_string(),
                name: String::new(),
                index: 0,
                named: false,
                ..Default::default()
            },
        ];
        let arg = ActionArg {
            name: "workspace".to_string(),
            required: true,
            ..Default::default()
        };
        assert_eq!(
            presets(&arg, "", &[], &[], &workspaces),
            vec![
                "code".to_string(),
                "2".to_string(),
                CUSTOM_ARG_VALUE.to_string()
            ]
        );
    }

    #[test]
    fn effect_pool_presets_filter_by_the_action_kind() {
        let effects = effects_fixture();
        let pool_arg = named_arg("pool");
        let cases = [
            ("effect-border-set", "border-pool"),
            ("effect-screen-set", "screen-pool"),
            ("effect-window-set", "window-pool"),
            ("effect-cursor-set", "cursor-pool"),
        ];
        for (action, pool) in cases {
            assert_eq!(
                argument_presets(&pool_arg, action, &[], &[], &[], &effects, &[]),
                vec![pool.to_string(), CUSTOM_ARG_VALUE.to_string()],
                "{action}"
            );
        }
        assert!(
            argument_presets(&pool_arg, "window-focus", &[], &[], &[], &effects, &[]).is_empty()
        );
    }

    #[test]
    fn effect_name_presets_union_presets_pools_and_off() {
        let effects = EffectsInfo {
            presets: vec![
                EffectPresetInfo {
                    name: "shared".to_string(),
                    kind: "window".to_string(),
                    ..Default::default()
                },
                EffectPresetInfo {
                    name: "preset-only".to_string(),
                    kind: "window".to_string(),
                    ..Default::default()
                },
                EffectPresetInfo {
                    name: "border-only".to_string(),
                    kind: "border".to_string(),
                    ..Default::default()
                },
            ],
            pools: vec![
                EffectPoolInfo {
                    name: "shared".to_string(),
                    kind: "window".to_string(),
                    ..Default::default()
                },
                EffectPoolInfo {
                    name: "pool-only".to_string(),
                    kind: "window".to_string(),
                    ..Default::default()
                },
                EffectPoolInfo {
                    name: "border-pool".to_string(),
                    kind: "border".to_string(),
                    ..Default::default()
                },
            ],
        };
        let name_arg = named_arg("name");
        assert_eq!(
            argument_presets(&name_arg, "effect-window-set", &[], &[], &[], &effects, &[]),
            vec![
                "shared".to_string(),
                "preset-only".to_string(),
                "pool-only".to_string(),
                "off".to_string(),
                CUSTOM_ARG_VALUE.to_string()
            ]
        );
        assert!(
            argument_presets(&name_arg, "window-focus", &[], &[], &[], &effects, &[]).is_empty()
        );
    }

    #[test]
    fn scratchpad_presets_use_live_names_and_keep_the_custom_sentinel() {
        let scratchpad_arg = named_arg("scratchpad");
        let scratchpads = ["notes".to_string(), "music".to_string()];
        assert_eq!(
            argument_presets(
                &scratchpad_arg,
                "scratchpad-toggle",
                &[],
                &[],
                &[],
                &EffectsInfo::default(),
                &scratchpads
            ),
            vec![
                "notes".to_string(),
                "music".to_string(),
                CUSTOM_ARG_VALUE.to_string()
            ]
        );
        assert!(
            argument_presets(
                &scratchpad_arg,
                "scratchpad-toggle",
                &[],
                &[],
                &[],
                &EffectsInfo::default(),
                &[]
            )
            .is_empty()
        );
    }

    #[test]
    fn outputs_json_accepts_a_null_config_name() {
        let outputs: Vec<super::OutputInfo> = serde_json::from_str(
            r#"[
                {"name":"DP-1","make":"","model":"","serial":"","config_name":null},
                {"name":"HDMI-A-1","make":"ASUSTek COMPUTER INC","model":"VG30VQL1A",
                 "serial":"MBLMDW017927","config_name":"ASUSTek COMPUTER INC VG30VQL1A MBLMDW017927"}
            ]"#,
        )
        .unwrap();
        assert_eq!(outputs[0].config_name, None);
        assert_eq!(outputs[1].make, "ASUSTek COMPUTER INC");
        assert_eq!(outputs[1].model, "VG30VQL1A");
        assert_eq!(outputs[1].serial, "MBLMDW017927");
        assert_eq!(
            outputs[1].config_name.as_deref(),
            Some("ASUSTek COMPUTER INC VG30VQL1A MBLMDW017927")
        );
    }

    #[test]
    fn output_info_deserializes_advertised_modes() {
        let outputs: Vec<super::OutputInfo> = serde_json::from_str(
            r#"[
                {"name":"DP-1","modes":[
                    {"width":2560,"height":1440,"refresh_mhz":59978,
                     "preferred":true,"current":true},
                    {"width":1920,"height":1080,"refresh_mhz":60000}
                ]},
                {"name":"HDMI-A-1"}
            ]"#,
        )
        .unwrap();
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0].modes.len(), 2);
        assert!(outputs[1].modes.is_empty());
        let first = &outputs[0].modes[0];
        assert_eq!(
            (first.width, first.height, first.refresh_mhz),
            (2560, 1440, 59978)
        );
        assert!(first.preferred);
        assert!(first.current);
        let second = &outputs[0].modes[1];
        assert_eq!(
            (second.width, second.height, second.refresh_mhz),
            (1920, 1080, 60000)
        );
        assert!(!second.preferred);
        assert!(!second.current);
    }

    #[test]
    fn format_output_mode_trims_trailing_zeros() {
        assert_eq!(
            super::format_output_mode(2560, 1440, 59978),
            "2560x1440@59.978"
        );
        assert_eq!(super::format_output_mode(1920, 1080, 60000), "1920x1080@60");
        assert_eq!(
            super::format_output_mode(2560, 1440, 165000),
            "2560x1440@165"
        );
        assert_eq!(
            super::format_output_mode(1280, 720, 59999),
            "1280x720@59.999"
        );
        assert_eq!(super::format_output_mode(1920, 1080, 0), "1920x1080");
    }

    fn advertised_mode(
        width: i64,
        height: i64,
        refresh_mhz: i64,
        preferred: bool,
        current: bool,
    ) -> super::OutputModeInfo {
        super::OutputModeInfo {
            width,
            height,
            refresh_mhz,
            preferred,
            current,
        }
    }

    #[test]
    fn output_mode_choices_keeps_order_dedupes_and_appends_keywords() {
        let modes = [
            advertised_mode(2560, 1440, 59978, true, true),
            advertised_mode(1920, 1080, 60000, false, false),
            advertised_mode(2560, 1440, 59978, false, false),
        ];
        assert_eq!(
            super::output_mode_choices(&modes),
            [
                "2560x1440@59.978",
                "1920x1080@60",
                "highest_refresh",
                "highest_resolution"
            ]
        );
        assert!(super::output_mode_choices(&[]).is_empty());
    }

    #[test]
    fn output_mode_choices_preserves_advertised_order() {
        let modes = [
            advertised_mode(1920, 1080, 60000, false, true),
            advertised_mode(2560, 1440, 165000, true, false),
        ];
        assert_eq!(
            super::output_mode_choices(&modes),
            [
                "1920x1080@60",
                "2560x1440@165",
                "highest_refresh",
                "highest_resolution"
            ]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn validate_retries_while_the_script_is_open_for_writing() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};

        let home = crate::test_support::TempHome::new("validator-etxtbsy");
        let script = home.path("umbriel");
        std::fs::write(
            &script,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\n",
        )
        .unwrap();
        let mut permissions = std::fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).unwrap();

        // Hold the script open for writing for the whole call. execve must fail
        // with ETXTBSY, so the retry loop is the only way back: without it the
        // call returns after one attempt, far below the 50 * 2 ms budget.
        let writer = std::fs::OpenOptions::new()
            .write(true)
            .open(&script)
            .unwrap();
        let started = Instant::now();
        let error = super::validate(&script, None)
            .expect_err("exec must stay busy while the script is open for writing");
        let elapsed = started.elapsed();
        assert!(
            elapsed >= Duration::from_millis(90),
            "validate returned after {elapsed:?}; the retry loop did not run"
        );
        let busy = error
            .root_cause()
            .downcast_ref::<std::io::Error>()
            .expect("the busy error is an io error");
        assert_eq!(busy.kind(), std::io::ErrorKind::ExecutableFileBusy);

        // Once the writer closes, the same call succeeds; this is the state the
        // retry waits for.
        drop(writer);
        let report = super::validate(&script, None).expect("validate after the writer closes");
        assert!(report.valid);
    }
}

#[cfg(test)]
mod discover_tests {
    use super::{
        ConfigSource, discover_config, discover_config_source, packaged_config_path,
        user_config_path,
    };
    use crate::test_support::TempHome;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn write_config(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "[appearance]\ncorner_radius = 8\n").unwrap();
    }

    /// `/usr/share` is outside the harness. When the host ships a system config
    /// there, discovery legitimately prefers it over the first-run user path.
    fn system_packaged_config() -> Option<PathBuf> {
        [
            "/usr/share/umbriel/config.toml",
            "/usr/local/share/umbriel/config.toml",
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.exists())
    }

    #[test]
    fn discover_config_prefers_an_existing_user_file_over_a_packaged_config() {
        let home = TempHome::with_config("discover-prefer-user");
        let user = home.user_config_path();
        let packaged = home.packaged_config_path();
        assert_eq!(user, home.config_home().join("umbriel/config.toml"));
        assert!(
            !packaged.starts_with(home.config_home()),
            "the packaged fixture must sit outside the user config root"
        );
        assert!(
            crate::config::is_user_config_path(&user),
            "the user fixture must be writable"
        );
        assert!(
            !crate::config::is_user_config_path(&packaged),
            "the packaged fixture must not be user-owned"
        );

        write_config(&user);
        assert_eq!(
            discover_config_source(None),
            (user.clone(), ConfigSource::User),
            "an existing user config must classify as User"
        );

        write_config(&packaged);
        assert_eq!(
            discover_config_source(None),
            (user.clone(), ConfigSource::User),
            "an existing user config must win over a packaged config and stay User"
        );
        assert_eq!(
            discover_config(None),
            user,
            "an existing user config must win over a packaged config"
        );
        assert_eq!(
            user_config_path(),
            Some(user.clone()),
            "the preferred user path must be the one discovery checked"
        );
        assert!(
            packaged_config_path().is_some_and(|path| path.exists()),
            "the packaged fixture must exist for the preference check to mean anything"
        );
    }

    #[test]
    fn discover_config_falls_back_to_a_packaged_file_when_the_user_file_is_absent() {
        let home = TempHome::with_config("discover-packaged-fallback");
        let user = home.user_config_path();
        let packaged = home.packaged_config_path();
        assert!(
            !user.exists() && !packaged.exists(),
            "the harness must start with no user or XDG-packaged config"
        );

        // With neither file, discovery returns the user path so first-run
        // creation can offer it -- unless the host ships a system config, which
        // is the real packaged fallback.
        match system_packaged_config() {
            Some(system) => assert_eq!(
                discover_config_source(None),
                (system, ConfigSource::Packaged),
                "a host system config must classify as Packaged"
            ),
            None => assert_eq!(
                discover_config_source(None),
                (user.clone(), ConfigSource::MissingUser),
                "with no user or packaged file, discovery must return the user path as MissingUser"
            ),
        }

        write_config(&packaged);
        assert_eq!(
            discover_config_source(None),
            (packaged.clone(), ConfigSource::Packaged),
            "with only a packaged config, discovery must use it and classify it as Packaged"
        );
        assert_eq!(
            discover_config(None),
            packaged,
            "with only a packaged config, discovery must use it"
        );
    }

    #[test]
    fn discover_config_honors_an_explicit_path_even_when_missing() {
        let home = TempHome::with_config("discover-explicit");
        let user = home.user_config_path();
        let explicit = home.path("pinned/config.toml");
        assert!(!explicit.exists(), "the explicit fixture must not exist");

        assert_eq!(
            discover_config_source(Some(explicit.clone())),
            (explicit.clone(), ConfigSource::Explicit),
            "an explicit --config path must classify as Explicit even when missing"
        );
        assert_eq!(
            discover_config(Some(explicit.clone())),
            explicit,
            "an explicit --config path must win even when the file is missing"
        );

        home.set_explicit_config(&explicit);
        assert_eq!(
            discover_config_source(None),
            (explicit.clone(), ConfigSource::Environment),
            "$VESPERA_CONFIG must classify as Environment"
        );

        write_config(&user);
        assert_eq!(
            discover_config_source(None),
            (explicit.clone(), ConfigSource::Environment),
            "a user config appearing must not reclassify the environment selection"
        );
        assert_eq!(
            discover_config(None),
            explicit,
            "a user config appearing must not displace the VESPERA_CONFIG path"
        );
    }

    #[test]
    fn config_source_is_pinned_only_for_explicit_and_environment() {
        for (source, pinned) in [
            (ConfigSource::Explicit, true),
            (ConfigSource::Environment, true),
            (ConfigSource::User, false),
            (ConfigSource::Packaged, false),
            (ConfigSource::MissingUser, false),
        ] {
            assert_eq!(
                source.is_pinned(),
                pinned,
                "{source:?} must {} pin discovery",
                if pinned { "always" } else { "never" }
            );
        }
    }
}
