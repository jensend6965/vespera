use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use toml::{Table, Value};
use toml_edit::{
    Array as EditArray, Decor, DocumentMut, InlineTable, Item as EditItem, Table as EditTable,
    Value as EditValue,
};

/// A merged view of the main config and every include Umbriel would load.
///
/// `values` is the semantic view used to render current values. Writes use
/// `toml_edit` against the owning file so comments and formatting survive.
#[derive(Debug, Clone, Default)]
pub struct ConfigModel {
    pub root: PathBuf,
    pub loaded: Vec<PathBuf>,
    pub optional_includes: HashSet<PathBuf>,
    /// Declared optional includes that are absent. Missing optional files are
    /// normal; recording them keeps the Dashboard summary accurate.
    pub missing_optional_includes: Vec<PathBuf>,
    pub values: Table,
    pub messages: Vec<String>,
    pub configured: HashSet<String>,
    pub hashes: HashMap<PathBuf, u64>,
    /// Memoized rule entries per rule kind for this loaded snapshot.
    pub rule_entries_cache: RefCell<HashMap<String, Vec<RuleEntry>>>,
}

impl ConfigModel {
    pub fn load(root: &Path) -> Self {
        let mut model = ConfigModel {
            root: root.to_path_buf(),
            ..ConfigModel::default()
        };

        if !root.exists() {
            // A missing user config is the first-run state: the Dashboard offers to
            // create it. Only report a missing file the user cannot create (a packaged
            // or explicit out-of-tree path).
            if !missing_user_config(root) {
                model.messages.push(format!(
                    "No configuration file found at {}. Vespera is showing built-in defaults.",
                    root.display()
                ));
            }
            return model;
        }

        let mut visited = HashSet::new();
        {
            let ConfigModel {
                values,
                loaded,
                optional_includes,
                missing_optional_includes,
                messages,
                hashes,
                ..
            } = &mut model;
            merge_file(
                root,
                false,
                values,
                &mut visited,
                loaded,
                optional_includes,
                missing_optional_includes,
                messages,
                hashes,
            );
        }
        model.missing_optional_includes.sort();
        model.missing_optional_includes.dedup();

        collect_configured_table("", &model.values, &mut model.configured);
        model
    }

    pub fn value_at(&self, path: &str) -> Option<&Value> {
        let mut segments = split_path(path)?;
        let first = segments.remove(0);
        let mut current = self.values.get(&first)?;
        for segment in segments {
            current = current.as_table()?.get(&segment)?;
        }
        Some(current)
    }

    /// Whether a loaded file came from `[include.optional].files`.
    pub fn is_optional_include(&self, path: &Path) -> bool {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.optional_includes.contains(&canonical)
    }

    /// The last file in merge order that defines this leaf. New keys belong to
    /// the main file.
    pub fn owner_for(&self, path: &str) -> Option<PathBuf> {
        for file in self.loaded.iter().rev() {
            let Ok(text) = fs::read_to_string(file) else {
                continue;
            };
            let Ok(document) = text.parse::<DocumentMut>() else {
                continue;
            };
            if document_has_path(&document, path) {
                return Some(file.clone());
            }
        }
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn merge_file(
    path: &Path,
    optional: bool,
    base: &mut Table,
    visited: &mut HashSet<PathBuf>,
    loaded: &mut Vec<PathBuf>,
    optional_includes: &mut HashSet<PathBuf>,
    missing_optional_includes: &mut Vec<PathBuf>,
    messages: &mut Vec<String>,
    hashes: &mut HashMap<PathBuf, u64>,
) {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical.clone()) {
        messages.push(format!(
            "include cycle or duplicate skipped: {}",
            canonical.display()
        ));
        return;
    }

    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            messages.push(format!("could not read {}: {error}", path.display()));
            return;
        }
    };
    hashes.insert(canonical.clone(), hash_text(&text));

    let parsed: Value = match toml::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            messages.push(format!("could not parse {}: {error}", path.display()));
            return;
        }
    };

    let table = match parsed {
        Value::Table(table) => table,
        _ => {
            messages.push(format!("{} does not contain a TOML table", path.display()));
            return;
        }
    };

    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let include = table.get("include").and_then(Value::as_table).cloned();
    if let Some(include) = include {
        if let Some(files) = include.get("files").and_then(Value::as_array) {
            merge_includes(
                files,
                false,
                base_dir,
                base,
                visited,
                loaded,
                optional_includes,
                missing_optional_includes,
                messages,
                hashes,
            );
        }
        if let Some(optional) = include.get("optional").and_then(Value::as_table)
            && let Some(files) = optional.get("files").and_then(Value::as_array)
        {
            merge_includes(
                files,
                true,
                base_dir,
                base,
                visited,
                loaded,
                optional_includes,
                missing_optional_includes,
                messages,
                hashes,
            );
        }
    }

    merge_table(base, table);
    if optional {
        optional_includes.insert(canonical.clone());
    }
    loaded.push(canonical);
}

#[allow(clippy::too_many_arguments)]
fn merge_includes(
    files: &[Value],
    optional: bool,
    base_dir: &Path,
    base: &mut Table,
    visited: &mut HashSet<PathBuf>,
    loaded: &mut Vec<PathBuf>,
    optional_includes: &mut HashSet<PathBuf>,
    missing_optional_includes: &mut Vec<PathBuf>,
    messages: &mut Vec<String>,
    hashes: &mut HashMap<PathBuf, u64>,
) {
    for entry in files {
        let Some(raw) = entry.as_str() else {
            messages.push("include entries must be strings".to_string());
            continue;
        };
        let target = expand_path(raw, base_dir);
        if target.is_file() {
            merge_file(
                &target,
                optional,
                base,
                visited,
                loaded,
                optional_includes,
                missing_optional_includes,
                messages,
                hashes,
            );
        } else if optional {
            // Optional includes are watched by Umbriel; missing is normal.
            missing_optional_includes.push(target);
        } else {
            messages.push(format!(
                "required include not found: {} (from {})",
                target.display(),
                base_dir.display()
            ));
        }
    }
}

fn merge_table(base: &mut Table, overlay: Table) {
    for (key, value) in overlay {
        match value {
            Value::Table(table) => {
                if let Some(Value::Table(existing)) = base.get_mut(&key) {
                    merge_table(existing, table);
                } else {
                    base.insert(key, Value::Table(table));
                }
            }
            Value::Array(array) => {
                // An empty array clears earlier entries. Arrays made only of tables
                // are rule collections and accumulate; everything else is replaced.
                if array.is_empty() {
                    base.insert(key, Value::Array(array));
                    continue;
                }
                let accumulates = array.iter().all(Value::is_table);
                if accumulates
                    && let Some(Value::Array(existing)) = base.get_mut(&key)
                    && existing.iter().all(Value::is_table)
                {
                    existing.extend(array);
                    continue;
                }
                base.insert(key, Value::Array(array));
            }
            other => {
                base.insert(key, other);
            }
        }
    }
}

fn collect_configured_table(prefix: &str, table: &Table, out: &mut HashSet<String>) {
    for (key, value) in table {
        let key = quote_path_key(key);
        let path = if prefix.is_empty() {
            key
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            Value::Table(child) => collect_configured_table(&path, child, out),
            Value::Array(items) if items.iter().all(Value::is_table) => {
                // Rule arrays are edited by their dedicated tables later.
            }
            _ => {
                out.insert(path);
            }
        }
    }
}

fn document_has_path(document: &DocumentMut, path: &str) -> bool {
    let Some(segments) = split_path(path) else {
        return false;
    };
    has_item_path(document.as_item(), &segments)
}

fn has_item_path(item: &EditItem, segments: &[String]) -> bool {
    if segments.is_empty() {
        return true;
    }
    if let Some(table) = item.as_table() {
        return table
            .get(&segments[0])
            .is_some_and(|child| has_item_path(child, &segments[1..]));
    }
    item.as_value()
        .and_then(EditValue::as_inline_table)
        .and_then(|table| table.get(&segments[0]))
        .is_some_and(|child| has_value_path(child, &segments[1..]))
}

fn has_value_path(value: &EditValue, segments: &[String]) -> bool {
    if segments.is_empty() {
        return true;
    }
    value
        .as_inline_table()
        .and_then(|table| table.get(&segments[0]))
        .is_some_and(|child| has_value_path(child, &segments[1..]))
}

/// Apply one leaf change to a document in place. Passing `None` removes the key.
pub fn set_document_path(
    document: &mut DocumentMut,
    path: &str,
    value: Option<&Value>,
) -> Result<()> {
    set_table_value(document.as_table_mut(), path, value)
}

pub fn mark_document_path(document: &mut DocumentMut, path: &str, label: &str) -> Result<()> {
    mark_table_path(document.as_table_mut(), path, label)
}

pub fn mark_table_path(table: &mut EditTable, path: &str, label: &str) -> Result<()> {
    let segments =
        split_path(path).ok_or_else(|| anyhow::anyhow!("unsupported config path: {path}"))?;
    mark_in_table(table, &segments, label)
}

fn mark_in_table(table: &mut EditTable, segments: &[String], label: &str) -> Result<()> {
    let head = &segments[0];
    if segments.len() == 1 {
        let (mut key, item) = table
            .get_key_value_mut(head)
            .with_context(|| format!("{head} is missing"))?;
        if let Some(child) = item.as_table_mut()
            && !child.is_dotted()
        {
            mark_decor(child.decor_mut(), label);
        } else {
            mark_decor(key.leaf_decor_mut(), label);
        }
        return Ok(());
    }
    let item = table
        .get_mut(head)
        .with_context(|| format!("{head} is missing"))?;
    if let Some(child) = item.as_table_mut() {
        return mark_in_table(child, &segments[1..], label);
    }
    if item
        .as_value()
        .and_then(EditValue::as_inline_table)
        .is_some()
    {
        let (mut key, _) = table
            .get_key_value_mut(head)
            .with_context(|| format!("{head} is missing"))?;
        let parent = label.rsplit_once('.').map_or(label, |(parent, _)| parent);
        mark_decor(key.leaf_decor_mut(), parent);
        return Ok(());
    }
    anyhow::bail!("{head} is not a table")
}

pub fn mark_decor(decor: &mut Decor, label: &str) {
    let prefix = decor
        .prefix()
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if prefix.contains("# Vespera:") {
        return;
    }
    let label = label.replace(['\r', '\n'], " ");
    let indent = prefix.rsplit('\n').next().unwrap_or("");
    if !indent.is_empty()
        && indent
            .chars()
            .all(|character| character == ' ' || character == '\t')
    {
        let before_indent = &prefix[..prefix.len() - indent.len()];
        decor.set_prefix(format!(
            "{before_indent}{indent}# Vespera: wrote {label}; hand edits are welcome.\n{indent}"
        ));
        return;
    }
    decor.set_prefix(format!(
        "{prefix}# Vespera: wrote {label}; hand edits are welcome.\n"
    ));
}

/// Split a dotted config path while honoring quoted segments, matching the
/// syntax accepted by `umbriel config set`, e.g. `global_shortcuts."org.app".action`.
pub fn split_path(path: &str) -> Option<Vec<String>> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut characters = path.chars().peekable();

    while let Some(character) = characters.next() {
        match character {
            '"' => quoted = !quoted,
            '\\' if quoted => match characters.next()? {
                'n' => current.push('\n'),
                'r' => current.push('\r'),
                't' => current.push('\t'),
                character => current.push(character),
            },
            '.' if !quoted => {
                if current.is_empty() {
                    return None;
                }
                segments.push(std::mem::take(&mut current));
            }
            '[' | ']' | '<' | '>' if !quoted => return None,
            character => current.push(character),
        }
    }
    if quoted || current.is_empty() {
        return None;
    }
    segments.push(current);
    Some(segments)
}

/// Quote a path segment with TOML basic-string syntax when it is not a bare key.
pub fn quote_path_key(key: &str) -> String {
    if !key.is_empty()
        && key.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
    {
        return key.to_string();
    }
    let mut out = String::with_capacity(key.len() + 2);
    out.push('"');
    for character in key.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

pub fn set_table_value(table: &mut EditTable, path: &str, value: Option<&Value>) -> Result<()> {
    let segments =
        split_path(path).ok_or_else(|| anyhow::anyhow!("unsupported config path: {path}"))?;
    set_in_table(table, &segments, value)
}

fn set_in_table(table: &mut EditTable, segments: &[String], value: Option<&Value>) -> Result<()> {
    if segments.len() == 1 {
        let leaf = segments[0].as_str();
        match value {
            Some(value) => {
                if let Some(existing) = table.get_mut(leaf) {
                    let decor = existing.as_value().map(|value| value.decor().clone());
                    let mut new_item = item_from_toml(value);
                    if let (Some(decor), Some(new_value)) = (decor, new_item.as_value_mut()) {
                        *new_value.decor_mut() = decor;
                    }
                    *existing = new_item;
                } else {
                    table.insert(leaf, item_from_toml(value));
                }
            }
            None => {
                table.remove(leaf);
            }
        }
        return Ok(());
    }

    let head = segments[0].as_str();
    if !table.contains_key(head) {
        table.insert(head, EditItem::Table(EditTable::new()));
    }
    let existing = table
        .get_mut(head)
        .with_context(|| format!("{head} is not a table"))?;
    if let Some(child) = existing.as_table_mut() {
        return set_in_table(child, &segments[1..], value);
    }
    if let Some(child) = existing
        .as_value_mut()
        .and_then(EditValue::as_inline_table_mut)
    {
        return set_in_inline_table(child, &segments[1..], value);
    }
    anyhow::bail!("{head} is not a table")
}

fn set_in_inline_table(
    table: &mut InlineTable,
    segments: &[String],
    value: Option<&Value>,
) -> Result<()> {
    if segments.len() == 1 {
        let leaf = segments[0].as_str();
        match value {
            Some(value) => {
                let mut new_value = value_from_toml(value);
                if let Some(existing) = table.get(leaf) {
                    *new_value.decor_mut() = existing.decor().clone();
                }
                table.insert(leaf, new_value);
            }
            None => {
                table.remove(leaf);
            }
        }
        return Ok(());
    }

    let head = segments[0].as_str();
    if !table.contains_key(head) {
        table.insert(head, EditValue::InlineTable(InlineTable::new()));
    }
    let child = table
        .get_mut(head)
        .and_then(EditValue::as_inline_table_mut)
        .with_context(|| format!("{head} is not an inline table"))?;
    set_in_inline_table(child, &segments[1..], value)
}

pub fn item_from_toml(value: &Value) -> EditItem {
    match value {
        Value::Table(table) => EditItem::Table(table_from_toml(table)),
        other => EditItem::Value(value_from_toml(other)),
    }
}

pub fn table_from_toml(table: &Table) -> EditTable {
    let mut out = EditTable::new();
    for (key, value) in table {
        out.insert(key, item_from_toml(value));
    }
    out
}

pub(crate) fn value_from_toml(value: &Value) -> EditValue {
    match value {
        Value::String(text) => EditValue::from(text.as_str()),
        Value::Integer(number) => EditValue::from(*number),
        Value::Float(number) => EditValue::from(*number),
        Value::Boolean(flag) => EditValue::from(*flag),
        Value::Datetime(datetime) => datetime
            .to_string()
            .parse::<EditValue>()
            .unwrap_or_else(|_| EditValue::from(datetime.to_string())),
        Value::Array(items) => {
            let mut array = EditArray::new();
            for item in items {
                array.push(value_from_toml(item));
            }
            EditValue::Array(array)
        }
        Value::Table(table) => {
            let mut inline = InlineTable::new();
            for (key, value) in table {
                inline.insert(key, value_from_toml(value));
            }
            EditValue::InlineTable(inline)
        }
    }
}

pub const RULE_ADD_PREFIX: &str = "rule_add::";
pub const RULE_DRAFT_PREFIX: &str = "rule_draft::";
pub const RULE_ORDER_PREFIX: &str = "rule_order::";
pub const RULE_DELETE_PREFIX: &str = "rule_delete::";
pub const KEYBIND_SET_PREFIX: &str = "keybind_set::";
pub const KEYBIND_DELETE_PREFIX: &str = "keybind_delete::";
pub const KEYBIND_TABLE_PREFIX: &str = "keybind_table::";
pub const KEYBIND_RENAME_PREFIX: &str = "keybind_rename::";

/// Build `keybind_rename::<old chord>::<new chord>`.
pub fn keybind_rename_path(from: &str, to: &str) -> String {
    format!("{KEYBIND_RENAME_PREFIX}{from}::{to}")
}

/// Parse `keybind_rename::<old chord>::<new chord>`.
pub fn parse_keybind_rename(path: &str) -> Option<(String, String)> {
    let (from, to) = path.strip_prefix(KEYBIND_RENAME_PREFIX)?.split_once("::")?;
    (!from.is_empty() && !to.is_empty()).then(|| (from.to_string(), to.to_string()))
}

#[derive(Debug, Clone)]
pub struct KeybindEntry {
    /// The full TOML key, including any `submap[name],` prefix.
    pub chord: String,
    pub action: String,
    pub source: PathBuf,
    /// Keybind layer from the chord prefix, not the table `submap` transition.
    pub layer: String,
}

/// Split a `submap[NAME]` layer prefix from a keybind chord key.
///
/// Mirrors Umbriel's `takeSubmapPrefix`: the key must start with `submap[`
/// exactly, the layer is everything up to the first `]` (untrimmed, non-empty),
/// one optional comma may follow `]`, and the remaining chord must be
/// non-empty. Anything else is not a prefix, so the full key stays intact for
/// writes and lookups.
fn split_keybind_layer(chord: &str) -> Option<(&str, &str)> {
    let inner = chord.strip_prefix("submap[")?;
    let close = inner.find(']')?;
    let layer = &inner[..close];
    if layer.is_empty() {
        return None;
    }
    let rest = &inner[close + 1..];
    let rest = rest.strip_prefix(',').unwrap_or(rest);
    if rest.is_empty() {
        return None;
    }
    Some((layer, rest))
}

/// The `submap[NAME]` layer of a keybind chord, or an empty string when absent.
pub fn keybind_layer(chord: &str) -> String {
    split_keybind_layer(chord)
        .map(|(layer, _)| layer.to_string())
        .unwrap_or_default()
}

/// The chord with any `submap[NAME]` layer prefix removed.
pub fn keybind_chord_without_layer(chord: &str) -> &str {
    split_keybind_layer(chord)
        .map(|(_, rest)| rest)
        .unwrap_or(chord)
}

#[derive(Debug, Clone)]
pub struct RuleEntry {
    pub file: PathBuf,
    pub file_index: usize,
    pub value: Value,
}

impl ConfigModel {
    /// Rule entries in merged order: required includes, optional includes, then
    /// the including file, matching Umbriel's array-of-tables merge.
    pub fn rule_entries(&self, kind: &str) -> Vec<RuleEntry> {
        let cached = self.rule_entries_cache.borrow().get(kind).cloned();
        if let Some(entries) = cached {
            return entries;
        }
        let entries = self.read_rule_entries(kind);
        self.rule_entries_cache
            .borrow_mut()
            .insert(kind.to_string(), entries.clone());
        entries
    }

    fn read_rule_entries(&self, kind: &str) -> Vec<RuleEntry> {
        let mut entries = Vec::new();
        for file in &self.loaded {
            let Ok(text) = fs::read_to_string(file) else {
                continue;
            };
            let Ok(value) = toml::from_str::<Value>(&text) else {
                continue;
            };
            let Some(items) = value_at_suffix(&value, kind).and_then(Value::as_array) else {
                continue;
            };
            if items.is_empty() {
                entries.clear();
                continue;
            }
            for (file_index, item) in items.iter().enumerate() {
                if item.is_table() {
                    entries.push(RuleEntry {
                        file: file.clone(),
                        file_index,
                        value: item.clone(),
                    });
                }
            }
        }
        entries
    }

    pub fn rule_value(&self, kind: &str, index: usize, suffix: &str) -> Option<Value> {
        let entries = self.rule_entries(kind);
        let entry = entries.get(index)?;
        value_at_suffix(&entry.value, suffix).cloned()
    }

    pub fn rule_source(&self, kind: &str, index: usize) -> Option<(PathBuf, usize)> {
        let entries = self.rule_entries(kind);
        let entry = entries.get(index)?;
        Some((entry.file.clone(), entry.file_index))
    }

    pub fn keybind_entries(&self) -> Vec<KeybindEntry> {
        let Some(table) = self.values.get("keybinds").and_then(Value::as_table) else {
            return Vec::new();
        };
        let mut sources: HashMap<String, PathBuf> = HashMap::new();
        for file in self.loaded.iter().rev() {
            let Ok(text) = fs::read_to_string(file) else {
                continue;
            };
            let Ok(value) = toml::from_str::<Value>(&text) else {
                continue;
            };
            let Some(keybinds) = value.get("keybinds").and_then(Value::as_table) else {
                continue;
            };
            for chord in keybinds.keys() {
                sources.entry(chord.clone()).or_insert_with(|| file.clone());
            }
        }
        table
            .iter()
            .map(|(chord, value)| {
                let action = match value {
                    Value::String(action) => action.clone(),
                    Value::Table(table) => table
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    _ => String::new(),
                };
                let source = sources
                    .get(chord)
                    .cloned()
                    .unwrap_or_else(|| self.root.clone());
                KeybindEntry {
                    chord: chord.clone(),
                    action,
                    source,
                    layer: keybind_layer(chord),
                }
            })
            .collect()
    }

    pub fn keybind_source(&self, chord: &str) -> Option<(PathBuf, bool)> {
        for file in self.loaded.iter().rev() {
            let Ok(text) = fs::read_to_string(file) else {
                continue;
            };
            let Ok(value) = toml::from_str::<Value>(&text) else {
                continue;
            };
            let Some(table) = value.get("keybinds").and_then(Value::as_table) else {
                continue;
            };
            if let Some(entry) = table.get(chord) {
                return Some((file.clone(), entry.is_table()));
            }
        }
        None
    }

    pub fn mod_key(&self) -> String {
        self.values
            .get("general")
            .and_then(Value::as_table)
            .and_then(|table| table.get("mod_key"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or("Super")
            .to_string()
    }
}

pub fn is_keybind_edit_path(path: &str) -> bool {
    path.starts_with(KEYBIND_SET_PREFIX)
        || path.starts_with(KEYBIND_DELETE_PREFIX)
        || path.starts_with(KEYBIND_RENAME_PREFIX)
}

pub fn is_keybind_table_path(path: &str) -> bool {
    path.starts_with(KEYBIND_TABLE_PREFIX)
}

/// A nested field of a table-form keybind, for example
/// `keybinds."Super+T".repeat`.
pub fn parse_keybind_field_path(path: &str) -> Option<(String, String)> {
    let segments = split_path(path)?;
    if segments.len() < 3 || segments[0] != "keybinds" {
        return None;
    }
    Some((segments[1].clone(), segments[2..].join(".")))
}

pub fn is_keybind_field_path(path: &str) -> bool {
    parse_keybind_field_path(path).is_some()
}

pub fn value_at_suffix<'a>(value: &'a Value, suffix: &str) -> Option<&'a Value> {
    let mut current = value;
    for segment in suffix.split('.') {
        current = current.as_table()?.get(segment)?;
    }
    Some(current)
}

/// Parse `window_rule[2].match.app_id` into its kind, merged index, and suffix.
pub fn parse_rule_path(path: &str) -> Option<(&str, usize, &str)> {
    let (kind, rest) = path.split_once('[')?;
    let (index, suffix) = rest.split_once("].")?;
    let index = index.parse().ok()?;
    Some((kind, index, suffix))
}

pub fn is_rule_kind(kind: &str) -> bool {
    matches!(
        kind,
        "window_rule" | "layer_rule" | "workspace" | "scratchpad" | "security_context_rule"
    )
}

/// Array-of-tables entries that can be edited by index, even though they are
/// not rule sections. They use the same concrete `kind[index].field` paths.
pub fn is_table_array_kind(kind: &str) -> bool {
    is_rule_kind(kind) || kind == "input.device"
}

pub fn is_rule_path(path: &str) -> bool {
    parse_rule_path(path).is_some_and(|(kind, _, _)| is_table_array_kind(kind))
}

pub fn parse_rule_delete(path: &str) -> Option<(&str, usize)> {
    let rest = path.strip_prefix(RULE_DELETE_PREFIX)?;
    let (kind, rest) = rest.split_once('[')?;
    let index = rest.strip_suffix(']')?.parse().ok()?;
    Some((kind, index))
}

pub fn is_rule_delete_path(path: &str) -> bool {
    parse_rule_delete(path).is_some_and(|(kind, _)| is_rule_kind(kind))
}

pub fn parse_rule_add(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(RULE_ADD_PREFIX)?;
    let (kind, _) = rest.split_once("::")?;
    Some(kind)
}

pub fn is_rule_add_path(path: &str) -> bool {
    parse_rule_add(path).is_some_and(is_rule_kind)
}

/// Parse `rule_draft::rule_add::window_rule::0::match.app_id` into the pending
/// add path and the rule field suffix.
pub fn parse_rule_draft(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix(RULE_DRAFT_PREFIX)?;
    let (add_path, suffix) = rest.rsplit_once("::")?;
    is_rule_add_path(add_path).then_some((add_path, suffix))
}

pub fn parse_rule_order(path: &str) -> Option<&str> {
    path.strip_prefix(RULE_ORDER_PREFIX)
        .filter(|kind| is_rule_kind(kind))
}

pub fn is_rule_order_path(path: &str) -> bool {
    parse_rule_order(path).is_some()
}

pub fn is_rule_structural_path(path: &str) -> bool {
    is_rule_add_path(path) || is_rule_delete_path(path) || is_rule_order_path(path)
}

/// `output.<name>.workspaces` and `output.<name>.min_workspaces` describe the
/// live workspace inventory. A runtime override creates or prunes workspaces and
/// moves windows, which restoring the override cannot undo, so these keys are
/// written but never previewed. Concrete and placeholder output names both match;
/// global `workspaces.*` keys and other output keys do not.
pub fn is_output_inventory_key(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("output.") else {
        return false;
    };
    if !(rest.ends_with(".workspaces") || rest.ends_with(".min_workspaces")) {
        return false;
    }
    rest.rsplit_once('.')
        .is_some_and(|(name, _)| !name.is_empty())
}

pub fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Whether Vespera may write this path. Packaged files under /usr are read-only
/// from the app's point of view; the user must create a config first.
pub fn is_user_config_path(path: &Path) -> bool {
    let given = path.to_path_buf();
    let target = fs::canonicalize(path).unwrap_or_else(|_| given.clone());
    if target.starts_with("/usr/share") || target.starts_with("/usr/local/share") {
        return false;
    }
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.push(fs::canonicalize(&home).unwrap_or(home));
    }
    if let Some(config) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
        roots.push(fs::canonicalize(&config).unwrap_or(config));
    }
    roots
        .iter()
        .any(|root| given.starts_with(root) || target.starts_with(root))
}

/// Whether the main config is absent but sits where the user may create it.
///
/// A missing packaged path is not offered for creation; only a user-owned path is.
/// `symlink_metadata` treats a dangling symlink as present, and the path is resolved
/// through its deepest existing ancestor so a symlinked parent cannot smuggle an
/// out-of-tree destination into the user roots.
pub fn missing_user_config(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err() && is_user_config_path(&resolve_missing_path(path))
}

/// Resolve a path whose final component may be absent by canonicalizing its
/// deepest existing ancestor and folding the remaining `.`/`..` components.
///
/// `is_user_config_path` cannot canonicalize a missing path, so without this a
/// symlinked parent could make an out-of-tree target look user-owned.
pub(crate) fn resolve_missing_path(path: &Path) -> PathBuf {
    use std::path::Component;

    let mut existing = path.to_path_buf();
    let mut rest = Vec::new();
    let mut resolved = loop {
        if let Ok(canonical) = fs::canonicalize(&existing) {
            break canonical;
        }
        let Some(component) = existing.components().next_back() else {
            return path.to_path_buf();
        };
        match component {
            Component::Normal(name) => rest.push(name.to_os_string()),
            Component::ParentDir => rest.push("..".into()),
            Component::CurDir => rest.push(".".into()),
            Component::RootDir | Component::Prefix(_) => return path.to_path_buf(),
        }
        let Some(parent) = existing.parent() else {
            return path.to_path_buf();
        };
        existing = parent.to_path_buf();
    };
    for part in rest.iter().rev() {
        match part.to_str() {
            Some(".") | Some("") => {}
            Some("..") => {
                resolved.pop();
            }
            _ => resolved.push(part),
        }
    }
    resolved
}

pub(crate) fn expand_path(raw: &str, base_dir: &Path) -> PathBuf {
    let expanded = expand_environment(raw);
    let path = if expanded == "~" {
        home_dir().unwrap_or_else(|| PathBuf::from(&expanded))
    } else if let Some(rest) = expanded.strip_prefix("~/") {
        home_dir()
            .map(|home| home.join(rest))
            .unwrap_or_else(|| PathBuf::from(&expanded))
    } else {
        PathBuf::from(&expanded)
    };

    if path.is_absolute() {
        path
    } else {
        base_dir.join(path)
    }
}

fn expand_environment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(character) = chars.next() {
        if character != '$' {
            out.push(character);
            continue;
        }

        match chars.peek().copied() {
            Some('{') => {
                chars.next();
                let name: String = chars.by_ref().take_while(|&c| c != '}').collect();
                if let Ok(value) = std::env::var(&name) {
                    out.push_str(&value);
                }
            }
            Some(next) if next.is_alphabetic() || next == '_' => {
                let mut name = String::new();
                while let Some(next) = chars.peek().copied() {
                    if next.is_alphanumeric() || next == '_' {
                        name.push(next);
                        chars.next();
                    } else {
                        break;
                    }
                }
                if let Ok(value) = std::env::var(&name) {
                    out.push_str(&value);
                }
            }
            _ => out.push('$'),
        }
    }

    out
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> Table {
        match toml::from_str::<Value>(text).unwrap() {
            Value::Table(table) => table,
            _ => panic!("not a table"),
        }
    }

    #[test]
    fn tables_merge_and_arrays_of_tables_accumulate() {
        let mut base = table(
            r#"
            [appearance]
            corner_radius = 8

            [[window_rule]]
            match.app_id = "a"
            "#,
        );
        let overlay = table(
            r#"
            [appearance]
            border_width = 2

            [[window_rule]]
            match.app_id = "b"
            "#,
        );
        merge_table(&mut base, overlay);

        let appearance = base.get("appearance").unwrap().as_table().unwrap();
        assert_eq!(
            appearance.get("corner_radius").unwrap().as_integer(),
            Some(8)
        );
        assert_eq!(
            appearance.get("border_width").unwrap().as_integer(),
            Some(2)
        );
        assert_eq!(
            base.get("window_rule").unwrap().as_array().unwrap().len(),
            2
        );
    }

    #[test]
    fn rule_entries_uses_the_loaded_snapshot_without_rereading_files() {
        let home = crate::test_support::TempHome::new("rule-entries-snapshot");
        let root = home.path("config.toml");
        fs::write(
            &root,
            "[general]\nmod_key = \"Super\"\n\n[[window_rule]]\nmatch.app_id = [\"a\"]\n",
        )
        .unwrap();

        let model = ConfigModel::load(&root);
        let first = model.rule_entries("window_rule");
        assert_eq!(first.len(), 1);

        // Rewrite the file behind the loaded model. A snapshot-backed
        // `rule_entries` must keep returning the single entry it loaded.
        fs::write(
            &root,
            "[general]\nmod_key = \"Super\"\n\n[[window_rule]]\nmatch.app_id = [\"a\"]\n\n[[window_rule]]\nmatch.app_id = [\"b\"]\n",
        )
        .unwrap();

        let second = model.rule_entries("window_rule");
        assert_eq!(
            second.len(),
            first.len(),
            "rule_entries used the config snapshot loaded at ConfigModel::load"
        );
        let app_id = |entry: &RuleEntry| {
            value_at_suffix(&entry.value, "match.app_id")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        assert_eq!(
            app_id(&second[0]),
            app_id(&first[0]),
            "rule_entries must keep the first entry loaded with the model"
        );
    }

    #[test]
    fn empty_arrays_clear_rule_entries_from_earlier_files() {
        let dir =
            std::env::temp_dir().join(format!("vespera-rule-clear-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("first.toml");
        let second = dir.join("second.toml");
        std::fs::write(&first, "[[window_rule]]\nmatch.app_id = \"^a$\"\n").unwrap();
        std::fs::write(&second, "window_rule = []\n").unwrap();

        let model = ConfigModel {
            loaded: vec![first, second],
            ..ConfigModel::default()
        };
        assert!(model.rule_entries("window_rule").is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_arrays_clear_earlier_values() {
        let mut base = table(
            r#"
            [[window_rule]]
            match.app_id = "a"
            "#,
        );
        merge_table(&mut base, table("window_rule = []"));
        assert!(
            base.get("window_rule")
                .unwrap()
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn writes_through_inline_tables() {
        let mut document: DocumentMut = r#"
[workspace]
layout = { mode = "dwindle", gap = 8 }
"#
        .parse()
        .unwrap();
        set_document_path(
            &mut document,
            "workspace.layout.mode",
            Some(&Value::String("scrolling".into())),
        )
        .unwrap();
        assert_eq!(
            document["workspace"]["layout"]["mode"].as_str(),
            Some("scrolling")
        );
        assert_eq!(document["workspace"]["layout"]["gap"].as_integer(), Some(8));
    }

    #[test]
    fn quoted_paths_address_dotted_map_keys() {
        assert_eq!(
            split_path(r#"global_shortcuts."org.example.App"."push-to-talk""#),
            Some(vec![
                "global_shortcuts".to_string(),
                "org.example.App".to_string(),
                "push-to-talk".to_string()
            ])
        );

        let mut document: DocumentMut = r#"
[global_shortcuts."org.example.App"]
"push-to-talk" = "Mod+Shift+M"
"#
        .parse()
        .unwrap();
        set_document_path(
            &mut document,
            r#"global_shortcuts."org.example.App"."push-to-talk""#,
            Some(&Value::String("Mod+Shift+T".to_string())),
        )
        .unwrap();
        assert_eq!(
            document["global_shortcuts"]["org.example.App"]["push-to-talk"].as_str(),
            Some("Mod+Shift+T")
        );
    }

    #[test]
    fn writes_preserve_comments_and_neighbours() {
        let mut document: DocumentMut = r#"
# keep me
[appearance]
# radius comment
corner_radius = 8 # inline
blur = true
"#
        .parse()
        .unwrap();

        set_document_path(
            &mut document,
            "appearance.corner_radius",
            Some(&Value::Integer(12)),
        )
        .unwrap();

        let text = document.to_string();
        assert!(text.contains("# keep me"));
        assert!(text.contains("# radius comment"));
        assert!(text.contains("corner_radius = 12"));
        assert!(text.contains("# inline"));
        assert!(text.contains("blur = true"));
    }

    #[test]
    fn app_comment_is_adjacent_to_a_written_key_and_not_duplicated() {
        let mut document: DocumentMut =
            "[appearance]\n# hand-written detail\ncorner_radius = 8 # inline\nblur = true\n"
                .parse()
                .unwrap();
        for radius in [12, 14] {
            set_document_path(
                &mut document,
                "appearance.corner_radius",
                Some(&Value::Integer(radius)),
            )
            .unwrap();
            mark_document_path(
                &mut document,
                "appearance.corner_radius",
                "appearance.corner_radius",
            )
            .unwrap();
        }
        let text = document.to_string();
        assert!(text.contains("# hand-written detail"));
        assert!(text.contains("# inline"));
        assert!(text.contains("blur = true"));
        assert_eq!(text.matches("# Vespera:").count(), 1);
        assert!(text.contains(
            "# Vespera: wrote appearance.corner_radius; hand edits are welcome.\ncorner_radius = 14"
        ));
    }

    #[test]
    fn inline_tables_keep_their_owning_file_and_get_one_comment() {
        let mut document: DocumentMut =
            "[[window_rule]]\ndefault_position = { anchor = \"center\" }\n"
                .parse()
                .unwrap();
        set_table_value(
            document["window_rule"]
                .as_array_of_tables_mut()
                .unwrap()
                .get_mut(0)
                .unwrap(),
            "default_position.x",
            Some(&Value::Integer(10)),
        )
        .unwrap();
        mark_table_path(
            document["window_rule"]
                .as_array_of_tables_mut()
                .unwrap()
                .get_mut(0)
                .unwrap(),
            "default_position.x",
            "window_rule[0].default_position.x",
        )
        .unwrap();
        assert!(document.to_string().contains(
            "# Vespera: wrote window_rule[0].default_position; hand edits are welcome.\ndefault_position = {"
        ));
    }

    #[test]
    fn app_comment_keeps_key_indentation() {
        let mut document: DocumentMut = "[appearance]\n  # original\n  corner_radius = 8\n"
            .parse()
            .unwrap();
        set_document_path(
            &mut document,
            "appearance.corner_radius",
            Some(&Value::Integer(12)),
        )
        .unwrap();
        mark_document_path(
            &mut document,
            "appearance.corner_radius",
            "appearance.corner_radius",
        )
        .unwrap();
        let text = document.to_string();
        assert!(text.contains(
            "  # original\n  # Vespera: wrote appearance.corner_radius; hand edits are welcome.\n  corner_radius = 12"
        ));
    }

    #[test]
    fn removes_a_key_without_touching_its_neighbours() {
        let mut document: DocumentMut = r#"
[appearance]
corner_radius = 8
blur = true
"#
        .parse()
        .unwrap();

        set_document_path(&mut document, "appearance.corner_radius", None).unwrap();

        let text = document.to_string();
        assert!(!text.contains("corner_radius"));
        assert!(text.contains("blur = true"));
    }

    #[test]
    fn creates_missing_tables() {
        let mut document: DocumentMut = "".parse().unwrap();
        set_document_path(
            &mut document,
            "appearance.blur.radius",
            Some(&Value::Integer(6)),
        )
        .unwrap();

        let text = document.to_string();
        assert!(text.contains("[appearance.blur]"));
        assert!(text.contains("radius = 6"));
    }

    #[test]
    fn parses_draft_rule_field_paths() {
        assert_eq!(
            parse_rule_draft("rule_draft::rule_add::window_rule::0::match.app_id"),
            Some(("rule_add::window_rule::0", "match.app_id"))
        );
        assert_eq!(parse_rule_draft("rule_add::window_rule::0"), None);
    }

    #[test]
    fn output_inventory_keys_match_only_inventory_suffixes() {
        assert!(is_output_inventory_key("output.DP-1.workspaces"));
        assert!(is_output_inventory_key("output.DP-1.min_workspaces"));
        assert!(is_output_inventory_key("output.<name>.workspaces"));
        assert!(is_output_inventory_key("output.<name>.min_workspaces"));
        assert!(is_output_inventory_key(
            "output.\"ASUSTek COMPUTER INC VG30VQL1A MBLMDW017927\".workspaces"
        ));
        assert!(is_output_inventory_key(
            "output.\"Dell Inc. DELL U2720Q\".min_workspaces"
        ));

        assert!(!is_output_inventory_key("workspaces.empty_above"));
        assert!(!is_output_inventory_key("workspaces.back_and_forth"));
        assert!(!is_output_inventory_key("output.DP-1.layout.mode"));
        assert!(!is_output_inventory_key("output.DP-1.workspaces.extra"));
        assert!(!is_output_inventory_key("output.workspaces"));
        assert!(!is_output_inventory_key("output..workspaces"));
        assert!(!is_output_inventory_key("appearance.corner_radius"));
    }

    #[test]
    fn keybind_layer_comes_from_the_chord_prefix_not_the_table_transition() {
        let model = ConfigModel {
            values: table(
                r#"
                [keybinds]
                "submap[resize],Mod+K" = { action = "spawn kitty", submap = "reset" }
                "Mod+L" = "spawn foot"
                "Mod+T" = { action = "spawn term", submap = "reset" }
                " submap [ moved ] , Mod+J" = "spawn spaces"
                "submap[broken,Mod+M" = "spawn broken"
                "#,
            ),
            ..ConfigModel::default()
        };
        let entries = model.keybind_entries();
        let entry = |chord: &str| {
            entries
                .iter()
                .find(|entry| entry.chord == chord)
                .expect("entry exists")
        };

        let prefixed = entry("submap[resize],Mod+K");
        assert_eq!(prefixed.layer, "resize");
        assert_eq!(prefixed.chord, "submap[resize],Mod+K");

        let bare = entry("Mod+L");
        assert!(bare.layer.is_empty());

        // The table `submap` field is a transition and never supplies a layer.
        assert!(entry("Mod+T").layer.is_empty());

        // Umbriel requires `submap[` exactly: leading or interior whitespace is not a prefix.
        assert!(entry(" submap [ moved ] , Mod+J").layer.is_empty());
        // A missing `]` is not a prefix.
        assert!(entry("submap[broken,Mod+M").layer.is_empty());
    }

    #[test]
    fn keybind_layer_prefix_is_parsed_like_umbriel() {
        // Strict prefix: no leading whitespace, layer untrimmed, optional comma.
        assert_eq!(keybind_layer("submap[resize],Mod+K"), "resize");
        assert_eq!(keybind_layer("submap[resize]Mod+K"), "resize");
        assert_eq!(keybind_layer("submap[ resize ],Mod+K"), " resize ");
        assert_eq!(keybind_chord_without_layer("submap[resize],Mod+K"), "Mod+K");
        assert_eq!(keybind_chord_without_layer("submap[resize]Mod+K"), "Mod+K");

        // A space after the comma is not trimmed from the remaining chord, but the
        // prefix is still taken exactly as Umbriel does.
        assert_eq!(keybind_layer("submap[resize], Mod+K"), "resize");
        assert_eq!(
            keybind_chord_without_layer("submap[resize], Mod+K"),
            " Mod+K"
        );

        // Anything else is not a prefix, and the full key is kept.
        for chord in [
            " submap[resize],Mod+K",
            "submap [resize],Mod+K",
            "submap[],Mod+K",
            "submap[resize],",
            "submap[resize]",
            "submap[resize,Mod+K",
            "submapx[resize],Mod+K",
        ] {
            assert_eq!(keybind_layer(chord), "", "{chord}");
            assert_eq!(keybind_chord_without_layer(chord), chord, "{chord}");
        }
    }

    #[test]
    fn missing_user_config_only_offers_user_owned_paths() {
        let home = crate::test_support::TempHome::new("missing-config");
        let user = home.path("umbriel/config.toml");
        assert!(missing_user_config(&user), "{}", user.display());

        // Packaged paths are never offered for creation, even when absent.
        assert!(!missing_user_config(Path::new(
            "/usr/share/vespera-test-missing/umbriel/config.toml"
        )));
        assert!(!missing_user_config(Path::new(
            "/usr/local/share/vespera-test-missing/umbriel/config.toml"
        )));

        // An existing user file is not "missing".
        let existing = home.path("existing.toml");
        fs::write(&existing, "# present\n").unwrap();
        assert!(!missing_user_config(&existing));
    }

    #[cfg(unix)]
    #[test]
    fn missing_user_config_resolves_symlinked_parents_and_parent_segments() {
        use std::os::unix::fs::symlink;

        let home = crate::test_support::TempHome::new("missing-config-escape");
        let link = home.path("linked");
        symlink("/usr/share", &link).unwrap();

        // A symlinked parent must not make a packaged destination look creatable.
        assert!(!missing_user_config(&link.join("vespera-test/config.toml")));

        // `..` segments are folded before the ownership check.
        let mut escaped = home.path("umbriel");
        for _ in 0..12 {
            escaped.push("..");
        }
        escaped.push("usr/share/vespera-test/config.toml");
        assert!(!missing_user_config(&escaped));

        // A dangling symlink is an existing directory entry, not a missing file.
        let dangling = home.path("dangling.toml");
        symlink(home.path("nowhere.toml"), &dangling).unwrap();
        assert!(!missing_user_config(&dangling));
    }
}
