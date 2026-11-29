use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};

use crate::config::{self, ConfigModel};
use crate::routing::Routing;

pub type PendingMap = BTreeMap<String, Option<toml::Value>>;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct PreviewBackup {
    pub value: Option<toml::Value>,
    pub had_override: bool,
}

#[derive(Debug, Default)]
pub struct EditSession {
    pending: PendingMap,
    history: Vec<PendingMap>,
    history_index: usize,
    previews: HashMap<String, PreviewBackup>,
}

#[derive(Debug)]
pub struct SaveOutcome {
    pub warnings: usize,
    pub written: Vec<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("{0}")]
    Message(String),
    #[error("configuration validation failed with {} error(s)", .0.len())]
    Validation(Vec<crate::umbriel::Diagnostic>),
}

impl From<anyhow::Error> for SaveError {
    fn from(error: anyhow::Error) -> Self {
        SaveError::Message(error.to_string())
    }
}

impl EditSession {
    pub fn new() -> Self {
        EditSession {
            pending: PendingMap::new(),
            history: vec![PendingMap::new()],
            history_index: 0,
            previews: HashMap::new(),
        }
    }

    pub fn pending(&self) -> &PendingMap {
        &self.pending
    }

    pub fn value_for(&self, path: &str) -> Option<&Option<toml::Value>> {
        self.pending.get(path)
    }

    pub fn contains(&self, path: &str) -> bool {
        self.pending.contains_key(path)
    }

    pub fn is_dirty(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn set(&mut self, path: impl Into<String>, value: Option<toml::Value>) {
        self.pending.insert(path.into(), value);
    }

    pub fn replace(&mut self, pending: PendingMap) {
        self.pending = pending;
    }

    pub fn remove(&mut self, path: &str) {
        self.pending.remove(path);
    }

    pub fn push_history(&mut self) {
        self.history.truncate(self.history_index + 1);
        self.history.push(self.pending.clone());
        self.history_index = self.history.len() - 1;
    }

    pub fn can_undo(&self) -> bool {
        self.history_index > 0
    }

    pub fn can_redo(&self) -> bool {
        self.history_index + 1 < self.history.len()
    }

    pub fn undo(&mut self) -> bool {
        if !self.can_undo() {
            return false;
        }
        self.history_index -= 1;
        self.pending = self.history[self.history_index].clone();
        true
    }

    pub fn redo(&mut self) -> bool {
        if !self.can_redo() {
            return false;
        }
        self.history_index += 1;
        self.pending = self.history[self.history_index].clone();
        true
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.history = vec![PendingMap::new()];
        self.history_index = 0;
        self.previews.clear();
    }

    pub fn previews(&self) -> &HashMap<String, PreviewBackup> {
        &self.previews
    }

    pub fn has_preview(&self, path: &str) -> bool {
        self.previews.contains_key(path)
    }

    pub fn insert_preview(&mut self, path: String, backup: PreviewBackup) {
        self.previews.insert(path, backup);
    }

    pub fn take_preview(&mut self, path: &str) -> Option<PreviewBackup> {
        self.previews.remove(path)
    }

    pub fn take_all_previews(&mut self) -> Vec<(String, PreviewBackup)> {
        std::mem::take(&mut self.previews).into_iter().collect()
    }
}

pub fn capture_backup(binary: &Path, path: &str) -> PreviewBackup {
    match crate::umbriel::get(binary, path) {
        Ok(report) => PreviewBackup {
            value: report
                .value
                .and_then(|value| serde_json::from_value(value).ok()),
            had_override: report.had_override,
        },
        Err(_) => PreviewBackup::default(),
    }
}

pub fn restore_backup(binary: &Path, path: &str, backup: &PreviewBackup) -> Result<()> {
    if backup.had_override
        && let Some(value) = &backup.value
    {
        return crate::umbriel::set(binary, path, &crate::umbriel::to_toml_literal(value));
    }
    match crate::umbriel::unset(binary, path) {
        Ok(()) => Ok(()),
        // Restoring a state that had no override can fail if the key never had one.
        Err(_) if !backup.had_override => Ok(()),
        Err(error) => Err(error),
    }
}

/// Make the running compositor match the pending map. Captures the previous
/// override the first time a key is previewed so cancel/save can put it back.
pub fn sync_previews(binary: &Path, session: &mut EditSession) -> Result<()> {
    let mut keys: Vec<String> = session
        .previews()
        .keys()
        .cloned()
        .chain(session.pending().keys().cloned())
        .filter(|key| {
            // Workspace inventory overrides create or prune live workspaces and
            // move windows; restoring the override cannot undo that, so these
            // keys stay pending/saved but are never previewed.
            !config::is_output_inventory_key(key)
                && !config::is_rule_path(key)
                && !config::is_rule_structural_path(key)
                && !config::is_keybind_edit_path(key)
                && !config::is_keybind_table_path(key)
                && !config::is_keybind_field_path(key)
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    keys.sort();

    for key in keys {
        match session.pending().get(&key).cloned() {
            Some(Some(value)) => {
                if !session.has_preview(&key) {
                    let backup = capture_backup(binary, &key);
                    session.insert_preview(key.clone(), backup);
                }
                crate::umbriel::set(binary, &key, &crate::umbriel::to_toml_literal(&value))?;
            }
            Some(None) => {
                if let Some(backup) = session.take_preview(&key) {
                    restore_backup(binary, &key, &backup)?;
                } else {
                    let _ = crate::umbriel::unset(binary, &key);
                }
            }
            None => {
                if let Some(backup) = session.take_preview(&key) {
                    restore_backup(binary, &key, &backup)?;
                }
            }
        }
    }
    write_journal(session.previews())?;
    Ok(())
}

/// Put every previewed key back. Used by Discard and after a successful save.
pub fn restore_all_previews(binary: &Path, session: &mut EditSession) -> Result<()> {
    let previews = session.take_all_previews();
    let mut first_error = None;
    for (path, backup) in previews {
        if let Err(error) = restore_backup(binary, &path, &backup)
            && first_error.is_none()
        {
            first_error = Some(error);
        }
    }
    let journal_error = clear_journal().err();
    match first_error.or(journal_error) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// A crash or forced kill must not leave the compositor in a preview state.
/// The journal records the overrides needed to put the running session back.
pub fn recover_journal(binary: &Path) -> Result<usize> {
    let Some(path) = journal_path() else {
        return Ok(0);
    };
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(0);
    };
    let previews: HashMap<String, PreviewBackup> = serde_json::from_str(&text).unwrap_or_default();
    let mut first_error = None;
    for (key, backup) in &previews {
        if let Err(error) = restore_backup(binary, key, backup)
            && first_error.is_none()
        {
            first_error = Some(error);
        }
    }
    let _ = fs::remove_file(&path);
    match first_error {
        Some(error) => Err(error),
        None => Ok(previews.len()),
    }
}

fn write_journal(previews: &HashMap<String, PreviewBackup>) -> Result<()> {
    let Some(path) = journal_path() else {
        return Ok(());
    };
    if previews.is_empty() {
        let _ = fs::remove_file(&path);
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(previews)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)?;
    Ok(())
}

fn clear_journal() -> Result<()> {
    let Some(path) = journal_path() else {
        return Ok(());
    };
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn journal_path() -> Option<PathBuf> {
    state_dir().map(|directory| directory.join("vespera").join("preview-journal.json"))
}

/// Save a raw editor buffer exactly as typed. TOML syntax is checked before
/// touching the file; semantic validation and rollback follow the same path as
/// field edits.
pub fn save_raw(
    config: &ConfigModel,
    path: &Path,
    content: &str,
    binary: &Path,
) -> Result<SaveOutcome, SaveError> {
    save_raw_with(config, path, content, binary, true)
}

fn save_raw_with(
    config: &ConfigModel,
    path: &Path,
    content: &str,
    binary: &Path,
    backups: bool,
) -> Result<SaveOutcome, SaveError> {
    let target = canonical_target(path.to_path_buf());
    if !config::is_user_config_path(&target) {
        return Err(SaveError::Message(format!(
            "Refusing to edit packaged configuration at {}.",
            target.display()
        )));
    }

    let original = fs::read(&target).unwrap_or_default();
    let original_text = String::from_utf8(original.clone())
        .map_err(|_| SaveError::Message(format!("{} is not valid UTF-8", target.display())))?;
    if original_text == content {
        return Ok(SaveOutcome {
            warnings: 0,
            written: Vec::new(),
        });
    }
    if let Some(expected) = config.hashes.get(&target)
        && config::hash_text(&original_text) != *expected
    {
        return Err(SaveError::Message(format!(
            "{} changed on disk since it was loaded. Refresh and try again.",
            target.display()
        )));
    }
    toml::from_str::<toml::Value>(content).map_err(|error| {
        SaveError::Message(format!(
            "TOML syntax error in {}: {error}",
            target.display()
        ))
    })?;

    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    let tmp = target.with_file_name(format!(
        ".{file_name}.vespera-raw-{}.tmp",
        std::process::id()
    ));
    fs::write(&tmp, content.as_bytes()).map_err(|error| {
        SaveError::Message(format!("Could not write {}: {error}", tmp.display()))
    })?;
    if let Ok(metadata) = fs::metadata(&target) {
        let _ = fs::set_permissions(&tmp, metadata.permissions());
    }
    if backups && let Some(root) = backup_root() {
        let name = format!("raw-{file_name}");
        let _ = fs::write(root.join(name), &original);
    }
    if let Err(error) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        return Err(SaveError::Message(format!(
            "Could not replace {}: {error}",
            target.display()
        )));
    }

    let report = match crate::umbriel::validate(binary, Some(&config.root)) {
        Ok(report) => report,
        Err(error) => {
            let _ = fs::write(&target, &original);
            return Err(SaveError::Message(format!(
                "Could not validate the configuration: {error}"
            )));
        }
    };
    let errors: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == "error")
        .cloned()
        .collect();
    if !report.valid || !errors.is_empty() {
        let _ = fs::write(&target, original);
        return Err(SaveError::Validation(errors));
    }
    let warnings = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == "warning")
        .count();
    Ok(SaveOutcome {
        warnings,
        written: vec![target],
    })
}

/// Write pending edits through `toml_edit`, validate the result, and roll back
/// on any failure. Comments and untouched formatting survive.
pub fn save(
    config: &ConfigModel,
    pending: &PendingMap,
    binary: &Path,
    routing: &Routing,
) -> Result<SaveOutcome, SaveError> {
    save_with_routes(config, pending, binary, true, routing)
}

fn new_target(
    config: &ConfigModel,
    routing: &Routing,
    section: &str,
    fallback: PathBuf,
    includes: &mut BTreeMap<PathBuf, String>,
) -> Result<PathBuf, SaveError> {
    let Some((target, relative)) = routing.destination(&config.root, section)? else {
        return Ok(canonical_target(fallback));
    };
    let target = canonical_target(target);
    if !config.loaded.contains(&target) {
        includes.insert(target.clone(), relative);
    }
    Ok(target)
}

fn later_rule_clear(config: &ConfigModel, kind: &str, target: &Path) -> Option<PathBuf> {
    let later: Vec<&PathBuf> =
        if let Some(index) = config.loaded.iter().position(|file| file == target) {
            config.loaded[index + 1..].iter().collect()
        } else {
            config
                .loaded
                .iter()
                .filter(|file| **file == canonical_target(config.root.clone()))
                .collect()
        };
    later.into_iter().find_map(|file| {
        let text = fs::read_to_string(file).ok()?;
        let document: toml::Value = toml::from_str(&text).ok()?;
        document
            .get(kind)
            .and_then(toml::Value::as_array)
            .is_some_and(Vec::is_empty)
            .then(|| file.clone())
    })
}

#[cfg(test)]
fn save_with(
    config: &ConfigModel,
    pending: &PendingMap,
    binary: &Path,
    backups: bool,
) -> Result<SaveOutcome, SaveError> {
    save_with_routes(config, pending, binary, backups, &Routing::default())
}

fn save_with_routes(
    config: &ConfigModel,
    pending: &PendingMap,
    binary: &Path,
    backups: bool,
    routing: &Routing,
) -> Result<SaveOutcome, SaveError> {
    if pending.is_empty() {
        return Ok(SaveOutcome {
            warnings: 0,
            written: Vec::new(),
        });
    }

    let mut groups: BTreeMap<PathBuf, Vec<DocEdit>> = BTreeMap::new();
    let mut includes = BTreeMap::new();
    let mut routed_rules = Vec::new();
    for (path, value) in pending {
        if let Some(kind) = config::parse_rule_add(path) {
            let entries = config.rule_entries(kind);
            let fallback = entries
                .last()
                .map(|entry| entry.file.clone())
                .filter(|file| config::is_user_config_path(file))
                .unwrap_or_else(|| config.root.clone());
            let fallback = if config.is_optional_include(&fallback) {
                canonical_target(config.root.clone())
            } else {
                fallback
            };
            let target = new_target(config, routing, kind, fallback, &mut includes)?;
            if routing.get(kind).is_some()
                && let Some(file) = later_rule_clear(config, kind, &target)
            {
                return Err(SaveError::Message(format!(
                    "A later {} clears {kind} = []; remove that override or put new rules in the main config.",
                    file.display()
                )));
            }
            if routing.get(kind).is_some()
                && let Some(last) = entries.last()
                && last.file != target
            {
                let target_order = config.loaded.iter().position(|file| *file == target);
                let last_order = config.loaded.iter().position(|file| *file == last.file);
                if target_order.is_some_and(|order| last_order.is_some_and(|last| order < last))
                    || (target_order.is_none()
                        && last.file == canonical_target(config.root.clone()))
                {
                    return Err(SaveError::Message(format!(
                        "A later {kind} rule lives in {}. Put new rules in that file or move the older rules manually before routing to {}. Use Main config in File Routing to add new rules after every include.",
                        last.file.display(),
                        target.display()
                    )));
                }
            }
            if !config::is_user_config_path(&target) {
                return Err(SaveError::Message(format!(
                    "Refusing to edit packaged configuration at {}.",
                    target.display()
                )));
            }
            if routing.get(kind).is_some() {
                routed_rules.push((kind.to_string(), target.clone()));
            }
            groups.entry(target).or_default().push(DocEdit::RuleAdd {
                kind: kind.to_string(),
                value: value
                    .clone()
                    .unwrap_or_else(|| toml::Value::Table(Default::default())),
            });
        } else if let Some(kind) = config::parse_rule_order(path) {
            let order: Vec<usize> = value
                .as_ref()
                .and_then(toml::Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(toml::Value::as_integer)
                        .filter_map(|index| usize::try_from(index).ok())
                        .collect()
                })
                .unwrap_or_default();
            let Some((file, _)) = order
                .first()
                .and_then(|index| config.rule_source(kind, *index))
            else {
                continue;
            };
            let same_file = order.iter().all(|index| {
                config
                    .rule_source(kind, *index)
                    .is_some_and(|(other, _)| other == file)
            });
            if !same_file {
                return Err(SaveError::Message(
                    "Cannot reorder rules that live in different files.".to_string(),
                ));
            }
            let target = canonical_target(file);
            if !config::is_user_config_path(&target) {
                return Err(SaveError::Message(format!(
                    "Refusing to edit packaged configuration at {}.",
                    target.display()
                )));
            }
            groups.entry(target).or_default().push(DocEdit::RuleOrder {
                kind: kind.to_string(),
                order,
            });
        } else if let Some((from, to)) = config::parse_keybind_rename(path) {
            let Some((file, _)) = config.keybind_source(&from) else {
                return Err(SaveError::Message(format!(
                    "Keybind {from} no longer exists; refresh and try again."
                )));
            };
            let target = canonical_target(file);
            if !config::is_user_config_path(&target) {
                return Err(SaveError::Message(format!(
                    "Refusing to edit packaged configuration at {}.",
                    target.display()
                )));
            }
            // A pending delete of `to` makes replacing it expected. Replacing a
            // pending-deleted target discards that target's comments, which is
            // intended: the user deleted it.
            let replace_target =
                pending.contains_key(&format!("{}{}", config::KEYBIND_DELETE_PREFIX, to));
            groups
                .entry(target)
                .or_default()
                .push(DocEdit::KeybindRename {
                    from,
                    to,
                    value: value.clone(),
                    replace_target,
                });
        } else if let Some(chord) = path.strip_prefix(config::KEYBIND_SET_PREFIX) {
            let action = value
                .as_ref()
                .and_then(toml::Value::as_str)
                .unwrap_or("")
                .to_string();
            let source = config.keybind_source(chord);
            let table_form = source.as_ref().is_some_and(|(_, form)| *form);
            let file = if let Some((file, _)) = source {
                file
            } else {
                new_target(
                    config,
                    routing,
                    "keybinds",
                    config.root.clone(),
                    &mut includes,
                )?
            };
            let target = canonical_target(file);
            if !config::is_user_config_path(&target) {
                return Err(SaveError::Message(format!(
                    "Refusing to edit packaged configuration at {}.",
                    target.display()
                )));
            }
            groups.entry(target).or_default().push(DocEdit::KeybindSet {
                chord: chord.to_string(),
                action,
                table_form,
            });
        } else if let Some(chord) = path.strip_prefix(config::KEYBIND_TABLE_PREFIX) {
            let table = value
                .as_ref()
                .and_then(toml::Value::as_table)
                .cloned()
                .unwrap_or_default();
            let file = if let Some((file, _)) = config.keybind_source(chord) {
                file
            } else {
                new_target(
                    config,
                    routing,
                    "keybinds",
                    config.root.clone(),
                    &mut includes,
                )?
            };
            let target = canonical_target(file);
            if !config::is_user_config_path(&target) {
                return Err(SaveError::Message(format!(
                    "Refusing to edit packaged configuration at {}.",
                    target.display()
                )));
            }
            groups
                .entry(target)
                .or_default()
                .push(DocEdit::KeybindTable {
                    chord: chord.to_string(),
                    table,
                });
        } else if let Some(chord) = path.strip_prefix(config::KEYBIND_DELETE_PREFIX) {
            let Some((file, _)) = config.keybind_source(chord) else {
                continue;
            };
            let target = canonical_target(file);
            if !config::is_user_config_path(&target) {
                return Err(SaveError::Message(format!(
                    "Refusing to edit packaged configuration at {}.",
                    target.display()
                )));
            }
            groups
                .entry(target)
                .or_default()
                .push(DocEdit::KeybindDelete {
                    chord: chord.to_string(),
                });
        } else if let Some((kind, index)) = config::parse_rule_delete(path) {
            let Some((file, entry)) = config.rule_source(kind, index) else {
                continue;
            };
            let target = canonical_target(file);
            if !config::is_user_config_path(&target) {
                return Err(SaveError::Message(format!(
                    "Refusing to edit packaged configuration at {}.",
                    target.display()
                )));
            }
            groups.entry(target).or_default().push(DocEdit::RuleDelete {
                kind: kind.to_string(),
                entry,
            });
        } else if let Some((kind, index, suffix)) = config::parse_rule_path(path) {
            let (file, entry) = config.rule_source(kind, index).ok_or_else(|| {
                SaveError::Message(format!(
                    "Config entry {path} no longer exists; refresh and try again."
                ))
            })?;
            let target = canonical_target(file);
            if !config::is_user_config_path(&target) {
                return Err(SaveError::Message(format!(
                    "Refusing to edit packaged configuration at {}.",
                    target.display()
                )));
            }
            groups.entry(target).or_default().push(DocEdit::Rule {
                kind: kind.to_string(),
                entry,
                suffix: suffix.to_string(),
                value: value.clone(),
            });
        } else {
            let target = if let Some(owner) = config.owner_for(path) {
                owner
            } else if value.is_some() {
                let section = config::split_path(path)
                    .and_then(|parts| parts.into_iter().next())
                    .unwrap_or_default();
                new_target(
                    config,
                    routing,
                    &section,
                    config.root.clone(),
                    &mut includes,
                )?
            } else {
                config.root.clone()
            };
            if !config::is_user_config_path(&target) {
                return Err(SaveError::Message(format!(
                    "Refusing to edit packaged configuration at {}. Create a user config first.",
                    target.display()
                )));
            }
            let target = canonical_target(target);
            groups.entry(target).or_default().push(DocEdit::Path {
                path: path.clone(),
                value: value.clone(),
            });
        }
    }

    for (_, relative) in includes {
        groups
            .entry(canonical_target(config.root.clone()))
            .or_default()
            .push(DocEdit::Include {
                relative,
                root: config.root.clone(),
            });
    }

    let mut changes = Vec::new();
    let staged = (|| -> Result<(), SaveError> {
        for (target, edits) in groups {
            let existed = target.exists();
            let original = match fs::read(&target) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                Err(error) => {
                    return Err(SaveError::Message(format!(
                        "Could not read {}: {error}",
                        target.display()
                    )));
                }
            };
            let original_text = String::from_utf8(original.clone()).map_err(|_| {
                SaveError::Message(format!("{} is not valid UTF-8", target.display()))
            })?;
            if let Some(expected) = config.hashes.get(&target)
                && config::hash_text(&original_text) != *expected
            {
                return Err(SaveError::Message(format!(
                    "{} changed on disk since it was loaded. Refresh and try again.",
                    target.display()
                )));
            }

            let mut document: toml_edit::DocumentMut = original_text
                .parse()
                .with_context(|| format!("could not parse {}", target.display()))?;
            let mut keybind_deletes = Vec::new();
            let mut deletes = Vec::new();
            let mut orders = Vec::new();
            let mut updates = Vec::new();
            for edit in edits {
                match edit {
                    DocEdit::KeybindDelete { .. } => keybind_deletes.push(edit),
                    DocEdit::RuleDelete { .. } => deletes.push(edit),
                    DocEdit::RuleOrder { .. } => orders.push(edit),
                    _ => updates.push(edit),
                }
            }
            // Keybind deletes run before every other keybind edit so a rename
            // into a chord that is also pending-deleted sees the target gone.
            for edit in keybind_deletes {
                apply_doc_edit(&mut document, edit).map_err(|error| {
                    SaveError::Message(format!("Could not update {}: {error}", target.display()))
                })?;
            }
            for edit in updates {
                apply_doc_edit(&mut document, edit).map_err(|error| {
                    SaveError::Message(format!("Could not update {}: {error}", target.display()))
                })?;
            }
            for edit in orders {
                apply_doc_edit(&mut document, edit).map_err(|error| {
                    SaveError::Message(format!("Could not update {}: {error}", target.display()))
                })?;
            }
            deletes.sort_by_key(|edit| match edit {
                DocEdit::RuleDelete { entry, .. } => *entry as i64,
                _ => 0,
            });
            for edit in deletes.into_iter().rev() {
                apply_doc_edit(&mut document, edit).map_err(|error| {
                    SaveError::Message(format!("Could not update {}: {error}", target.display()))
                })?;
            }
            let candidate = document.to_string();
            if candidate == original_text {
                continue;
            }

            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    SaveError::Message(format!("Could not create {}: {error}", parent.display()))
                })?;
            }
            let file_name = target
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("config.toml");
            let tmp =
                target.with_file_name(format!(".{file_name}.vespera-{}.tmp", std::process::id()));
            if let Err(error) = fs::write(&tmp, candidate.as_bytes()) {
                let _ = fs::remove_file(&tmp);
                return Err(SaveError::Message(format!(
                    "Could not write {}: {error}",
                    tmp.display()
                )));
            }
            if let Ok(metadata) = fs::metadata(&target) {
                let _ = fs::set_permissions(&tmp, metadata.permissions());
            }

            changes.push(FileChange {
                target,
                tmp,
                original,
                existed,
            });
        }
        Ok(())
    })();
    if let Err(error) = staged {
        restore_changes(&changes, &[]);
        return Err(error);
    }

    if changes.is_empty() {
        return Ok(SaveOutcome {
            warnings: 0,
            written: Vec::new(),
        });
    }
    let root = canonical_target(config.root.clone());
    changes.sort_by_key(|change| change.target == root);

    let backup_root = if backups { backup_root() } else { None };
    let mut committed: Vec<usize> = Vec::new();
    for (index, change) in changes.iter().enumerate() {
        if let Some(parent) = change.target.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(error) = fs::rename(&change.tmp, &change.target) {
            restore_changes(&changes, &committed);
            return Err(SaveError::Message(format!(
                "Could not replace {}: {error}",
                change.target.display()
            )));
        }
        committed.push(index);
        if let Some(root) = &backup_root {
            let name = format!(
                "{:02}-{}",
                index,
                change
                    .target
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("config.toml")
            );
            let _ = fs::write(root.join(name), &change.original);
        }
    }

    let report = match crate::umbriel::validate(binary, Some(&config.root)) {
        Ok(report) => report,
        Err(error) => {
            restore_changes(&changes, &committed);
            return Err(SaveError::Message(format!(
                "Could not validate the configuration: {error}"
            )));
        }
    };

    let errors: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == "error")
        .cloned()
        .collect();
    if !report.valid || !errors.is_empty() {
        restore_changes(&changes, &committed);
        return Err(SaveError::Validation(errors));
    }

    if !routed_rules.is_empty() {
        let merged = ConfigModel::load(&config.root);
        for (kind, target) in routed_rules {
            let entries = merged.rule_entries(&kind);
            if !entries.iter().any(|entry| entry.file == target) {
                restore_changes(&changes, &committed);
                return Err(SaveError::Message(format!(
                    "The new {kind} rule in {} would be cleared by include order. Move the clearing rule list or choose a later file.",
                    target.display()
                )));
            }
            if let Some(last) = entries.last()
                && last.file != target
            {
                restore_changes(&changes, &committed);
                return Err(SaveError::Message(format!(
                    "A later {kind} rule lives in {}. Put new rules in that file, choose a later include, or use Main config in File Routing to add new rules after every include.",
                    last.file.display()
                )));
            }
        }
    }

    let warnings = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == "warning")
        .count();
    Ok(SaveOutcome {
        warnings,
        written: changes.into_iter().map(|change| change.target).collect(),
    })
}

#[derive(Debug)]
enum DocEdit {
    Include {
        relative: String,
        root: PathBuf,
    },
    Path {
        path: String,
        value: Option<toml::Value>,
    },
    Rule {
        kind: String,
        entry: usize,
        suffix: String,
        value: Option<toml::Value>,
    },
    KeybindRename {
        from: String,
        to: String,
        /// Effective action or table to apply after the key move, when the
        /// binding also had pending edits.
        value: Option<toml::Value>,
        /// The target chord has a pending delete, so replacing it is expected.
        replace_target: bool,
    },
    KeybindSet {
        chord: String,
        action: String,
        table_form: bool,
    },
    KeybindTable {
        chord: String,
        table: toml::Table,
    },
    KeybindDelete {
        chord: String,
    },
    RuleDelete {
        kind: String,
        entry: usize,
    },
    RuleAdd {
        kind: String,
        value: toml::Value,
    },
    RuleOrder {
        kind: String,
        order: Vec<usize>,
    },
}

fn canonical_target(path: PathBuf) -> PathBuf {
    if path.exists() {
        fs::canonicalize(&path).unwrap_or(path)
    } else {
        path
    }
}

fn apply_doc_edit(document: &mut toml_edit::DocumentMut, edit: DocEdit) -> anyhow::Result<()> {
    match edit {
        DocEdit::Include { relative, root } => add_include(document, &root, &relative),
        DocEdit::Path { path, value } => {
            config::set_document_path(document, &path, value.as_ref())?;
            if value.is_some() {
                config::mark_document_path(document, &path, &path)?;
            }
            Ok(())
        }
        DocEdit::Rule {
            kind,
            entry,
            suffix,
            value,
        } => set_rule_field(document, &kind, entry, &suffix, value.as_ref()),
        DocEdit::KeybindRename {
            from,
            to,
            value,
            replace_target,
        } => {
            rename_keybind(document, &from, &to, replace_target)?;
            match value {
                Some(toml::Value::String(action)) => {
                    set_keybind(document, &to, &action, false)?;
                }
                Some(toml::Value::Table(table)) => set_keybind_table(document, &to, &table)?,
                _ => {}
            }
            mark_keybind(document, &to)
        }
        DocEdit::KeybindSet {
            chord,
            action,
            table_form,
        } => {
            set_keybind(document, &chord, &action, table_form)?;
            mark_keybind_action(document, &chord)
        }
        DocEdit::KeybindTable { chord, table } => {
            set_keybind_table(document, &chord, &table)?;
            mark_keybind(document, &chord)
        }
        DocEdit::KeybindDelete { chord } => delete_keybind(document, &chord),
        DocEdit::RuleDelete { kind, entry } => delete_rule_entry(document, &kind, entry),
        DocEdit::RuleAdd { kind, value } => append_rule_entry(document, &kind, &value),
        DocEdit::RuleOrder { kind, order } => reorder_rule_entries(document, &kind, &order),
    }
}

pub(crate) fn add_include(
    document: &mut toml_edit::DocumentMut,
    root: &Path,
    relative: &str,
) -> anyhow::Result<()> {
    let existing: toml::Value = toml::from_str(&document.to_string())?;
    let include = existing.get("include").and_then(toml::Value::as_table);
    let base = root.parent().unwrap_or_else(|| Path::new("."));
    let target = config::expand_path(relative, base);
    let contains = |files: Option<&toml::Value>| {
        files.and_then(toml::Value::as_array).is_some_and(|files| {
            files.iter().any(|file| {
                file.as_str()
                    .is_some_and(|file| config::expand_path(file, base) == target)
            })
        })
    };
    if contains(include.and_then(|table| table.get("files")))
        || contains(
            include
                .and_then(|table| table.get("optional"))
                .and_then(toml::Value::as_table)
                .and_then(|table| table.get("files")),
        )
    {
        return Ok(());
    }

    let root = document.as_table_mut();
    if !root.contains_key("include") {
        root.insert("include", toml_edit::Item::Table(toml_edit::Table::new()));
    }
    let include = root.get_mut("include").context("include is missing")?;
    let files = if let Some(table) = include.as_table_mut() {
        if !table.contains_key("files") {
            table.insert("files", toml_edit::value(toml_edit::Array::new()));
        }
        table
            .get_mut("files")
            .and_then(toml_edit::Item::as_value_mut)
            .and_then(toml_edit::Value::as_array_mut)
    } else if let Some(table) = include
        .as_value_mut()
        .and_then(toml_edit::Value::as_inline_table_mut)
    {
        if !table.contains_key("files") {
            table.insert("files", toml_edit::Value::Array(toml_edit::Array::new()));
        }
        table
            .get_mut("files")
            .and_then(toml_edit::Value::as_array_mut)
    } else {
        None
    }
    .context("include.files must be an array")?;
    files.push(relative);
    config::mark_document_path(document, "include.files", "include.files")?;
    Ok(())
}

fn mark_keybind(document: &mut toml_edit::DocumentMut, chord: &str) -> anyhow::Result<()> {
    let path = format!("keybinds.{}", config::quote_path_key(chord));
    config::mark_document_path(document, &path, &format!("keybind {chord}"))
}

fn mark_keybind_action(document: &mut toml_edit::DocumentMut, chord: &str) -> anyhow::Result<()> {
    let path = format!("keybinds.{}", config::quote_path_key(chord));
    let item = document
        .as_table()
        .get("keybinds")
        .and_then(toml_edit::Item::as_table)
        .and_then(|table| table.get(chord));
    if item.is_some_and(|item| {
        item.is_table()
            || item
                .as_value()
                .is_some_and(toml_edit::Value::is_inline_table)
    }) {
        config::mark_document_path(
            document,
            &format!("{path}.action"),
            &format!("{path}.action"),
        )
    } else {
        mark_keybind(document, chord)
    }
}

fn append_rule_entry(
    document: &mut toml_edit::DocumentMut,
    kind: &str,
    value: &toml::Value,
) -> anyhow::Result<()> {
    let root = document.as_table_mut();
    if !root.contains_key(kind) {
        root.insert(
            kind,
            toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new()),
        );
    }
    if let Some(item) = root.get_mut(kind)
        && let Some(table) = item.as_table_mut()
    {
        let mut existing = std::mem::take(table);
        existing.set_implicit(false);
        *item = toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new());
        if let Some(tables) = item.as_array_of_tables_mut() {
            tables.push(existing);
        }
    }
    if let Some(item) = root.get_mut(kind)
        && item
            .as_value()
            .and_then(toml_edit::Value::as_array)
            .is_some_and(toml_edit::Array::is_empty)
    {
        *item = toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new());
    }
    let tables = root
        .get_mut(kind)
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| anyhow::anyhow!("expected [[{kind}]] entries"))?;
    let mut table = match value {
        toml::Value::Table(table) if !table.is_empty() && kind == "window_rule" => {
            let mut entry = toml_edit::Table::new();
            if let Some(toml::Value::Table(fields)) = table.get("match")
                && !fields.is_empty()
            {
                let mut matcher = config::table_from_toml(fields);
                matcher.set_dotted(true);
                entry.insert("match", toml_edit::Item::Table(matcher));
            }
            for (key, field) in table {
                if key == "match" {
                    continue;
                }
                let item = if matches!(
                    key.as_str(),
                    "default_position" | "default_floating_size" | "default_floating_size_px"
                ) && field.is_table()
                {
                    toml_edit::Item::Value(config::value_from_toml(field))
                } else {
                    config::item_from_toml(field)
                };
                entry.insert(key, item);
            }
            entry
        }
        toml::Value::Table(table) if !table.is_empty() => config::table_from_toml(table),
        _ => toml_edit::Table::new(),
    };
    config::mark_decor(table.decor_mut(), &format!("new {kind} entry"));
    tables.push(table);
    Ok(())
}

fn reorder_rule_entries(
    document: &mut toml_edit::DocumentMut,
    kind: &str,
    order: &[usize],
) -> anyhow::Result<()> {
    let tables = document
        .as_table_mut()
        .get_mut(kind)
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| anyhow::anyhow!("expected [[{kind}]] entries"))?;
    let len = tables.len();
    let mut seen = std::collections::HashSet::new();
    let mut full: Vec<usize> = order
        .iter()
        .copied()
        .filter(|index| *index < len && seen.insert(*index))
        .collect();
    for index in 0..len {
        if seen.insert(index) {
            full.push(index);
        }
    }
    let original_positions = full.clone();
    let mut all = Vec::with_capacity(len);
    while !tables.is_empty() {
        all.push(tables.remove(0));
    }
    let mut slots: Vec<Option<toml_edit::Table>> = all.into_iter().map(Some).collect();
    for index in full {
        if let Some(table) = slots.get_mut(index).and_then(Option::take) {
            tables.push(table);
        }
    }
    for (index, table) in tables.iter_mut().enumerate() {
        table.set_position(index as isize);
        if original_positions.get(index) != Some(&index) {
            config::mark_decor(table.decor_mut(), &format!("reordered {kind} entry"));
        }
    }
    Ok(())
}

fn delete_rule_entry(
    document: &mut toml_edit::DocumentMut,
    kind: &str,
    entry: usize,
) -> anyhow::Result<()> {
    let tables = document
        .as_table_mut()
        .get_mut(kind)
        .and_then(toml_edit::Item::as_array_of_tables_mut)
        .ok_or_else(|| anyhow::anyhow!("expected [[{kind}]] entries"))?;
    if entry >= tables.len() {
        anyhow::bail!("{kind}[{entry}] no longer exists");
    }
    tables.remove(entry);
    Ok(())
}

fn keybind_table(document: &mut toml_edit::DocumentMut) -> anyhow::Result<&mut toml_edit::Table> {
    let root = document.as_table_mut();
    if !root.contains_key("keybinds") {
        root.insert("keybinds", toml_edit::Item::Table(toml_edit::Table::new()));
    }
    root.get_mut("keybinds")
        .and_then(toml_edit::Item::as_table_mut)
        .ok_or_else(|| anyhow::anyhow!("keybinds must be a table"))
}

/// Move a keybind entry to a new chord while keeping its position, key
/// formatting, and attached comments.
fn rename_keybind(
    document: &mut toml_edit::DocumentMut,
    from: &str,
    to: &str,
    replace_target: bool,
) -> anyhow::Result<()> {
    if from == to {
        return Ok(());
    }
    let table = keybind_table(document)?;
    if table.contains_key(to) {
        if !replace_target {
            anyhow::bail!("keybind {to} already exists");
        }
        // A pending delete normally removed the target already; removing it
        // here keeps the rename valid whichever order the edits arrive in.
        table.remove(to);
    }
    let chords: Vec<String> = table.iter().map(|(chord, _)| chord.to_string()).collect();
    let entries: Vec<(toml_edit::Key, toml_edit::Item)> = chords
        .into_iter()
        .filter_map(|chord| table.remove_entry(&chord))
        .collect();
    let mut renamed = false;
    for (key, item) in entries {
        if key.get() == from {
            let mut new_key = toml_edit::Key::new(to);
            *new_key.leaf_decor_mut() = key.leaf_decor().clone();
            *new_key.dotted_decor_mut() = key.dotted_decor().clone();
            table.insert_formatted(&new_key, item);
            renamed = true;
        } else {
            table.insert_formatted(&key, item);
        }
    }
    if !renamed {
        anyhow::bail!("keybind {from} no longer exists");
    }
    Ok(())
}

fn set_keybind(
    document: &mut toml_edit::DocumentMut,
    chord: &str,
    action: &str,
    table_form: bool,
) -> anyhow::Result<()> {
    let table = keybind_table(document)?;
    let existing_table = table.get(chord).is_some_and(|item| {
        item.is_table()
            || item
                .as_value()
                .is_some_and(toml_edit::Value::is_inline_table)
    });
    if table_form || existing_table {
        config::set_table_value(
            table,
            &format!("{}.action", config::quote_path_key(chord)),
            Some(&toml::Value::String(action.to_string())),
        )
    } else {
        config::set_table_value(
            table,
            &config::quote_path_key(chord),
            Some(&toml::Value::String(action.to_string())),
        )
    }
}

fn set_keybind_table(
    document: &mut toml_edit::DocumentMut,
    chord: &str,
    values: &toml::Table,
) -> anyhow::Result<()> {
    let table = keybind_table(document)?;
    if let Some(existing) = table.get_mut(chord).and_then(toml_edit::Item::as_table_mut) {
        let old_keys: Vec<String> = existing.iter().map(|(key, _)| key.to_string()).collect();
        for (key, value) in values {
            config::set_table_value(existing, key, Some(value))?;
        }
        for key in old_keys {
            if !values.contains_key(&key) {
                existing.remove(&key);
            }
        }
        return Ok(());
    }

    let text = toml::to_string(&toml::Value::Table(values.clone()))?;
    let parsed = text.parse::<toml_edit::DocumentMut>()?.into_table();
    table.insert(chord, toml_edit::Item::Table(parsed));
    Ok(())
}

fn delete_keybind(document: &mut toml_edit::DocumentMut, chord: &str) -> anyhow::Result<()> {
    let table = keybind_table(document)?;
    table.remove(chord);
    Ok(())
}

fn array_of_tables_mut<'a>(
    table: &'a mut toml_edit::Table,
    segments: &[&str],
) -> Option<&'a mut toml_edit::ArrayOfTables> {
    if segments.len() == 1 {
        return table.get_mut(segments[0])?.as_array_of_tables_mut();
    }
    let next = table.get_mut(segments[0])?.as_table_mut()?;
    array_of_tables_mut(next, &segments[1..])
}

fn set_rule_field(
    document: &mut toml_edit::DocumentMut,
    kind: &str,
    entry: usize,
    suffix: &str,
    value: Option<&toml::Value>,
) -> anyhow::Result<()> {
    let segments: Vec<&str> = kind.split('.').collect();
    let tables = array_of_tables_mut(document.as_table_mut(), &segments)
        .ok_or_else(|| anyhow::anyhow!("expected [[{kind}]] entries"))?;
    let table = tables
        .get_mut(entry)
        .ok_or_else(|| anyhow::anyhow!("{kind}[{entry}] no longer exists"))?;
    if kind == "window_rule" && value.is_some() {
        if suffix.starts_with("match.") && !table.contains_key("match") {
            let mut matcher = toml_edit::Table::new();
            matcher.set_dotted(true);
            table.insert("match", toml_edit::Item::Table(matcher));
        }
        if let Some((field, _)) = suffix.split_once('.')
            && matches!(
                field,
                "default_position" | "default_floating_size" | "default_floating_size_px"
            )
            && !table.contains_key(field)
        {
            table.insert(
                field,
                toml_edit::Item::Value(
                    toml_edit::Value::InlineTable(toml_edit::InlineTable::new()),
                ),
            );
        }
    }
    config::set_table_value(table, suffix, value)?;
    if value.is_some() {
        config::mark_table_path(table, suffix, &format!("{kind}[{entry}].{suffix}"))?;
    }
    Ok(())
}

struct FileChange {
    target: PathBuf,
    tmp: PathBuf,
    original: Vec<u8>,
    existed: bool,
}

fn restore_changes(changes: &[FileChange], committed: &[usize]) {
    for index in committed {
        let change = &changes[*index];
        if change.existed {
            let _ = fs::write(&change.target, &change.original);
        } else {
            let _ = fs::remove_file(&change.target);
        }
    }
    for change in changes {
        let _ = fs::remove_file(&change.tmp);
    }
}

pub(crate) fn state_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
}

pub(crate) fn backup_root() -> Option<PathBuf> {
    let state = state_dir()?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let parent = state.join("vespera").join("backups");
    fs::create_dir_all(&parent).ok()?;
    for suffix in 0..10 {
        let directory = parent.join(format!("{stamp}-{suffix}"));
        if fs::create_dir(&directory).is_ok() {
            return Some(directory);
        }
    }
    None
}

/// Keys that Umbriel documents as requiring a restart. Keep this small and
/// explicit; guessing would train users to ignore the badge.
pub fn restart_required(path: &str) -> bool {
    matches!(
        path,
        "general.autostart"
            | "general.xwayland"
            | "general.xwayland_native_resolution"
            | "general.xwayland_xsettings"
    ) || path.starts_with("drm.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempHome;

    #[test]
    fn pending_history_undoes_and_redoes() {
        let mut session = EditSession::new();
        session.set("appearance.corner_radius", Some(toml::Value::Integer(12)));
        session.push_history();
        session.set("appearance.border_width", Some(toml::Value::Integer(3)));
        session.push_history();

        assert_eq!(session.len(), 2);
        assert!(session.undo());
        assert_eq!(session.len(), 1);
        assert!(session.redo());
        assert_eq!(session.len(), 2);
    }

    #[test]
    fn restart_badges_are_explicit() {
        assert!(restart_required("general.autostart"));
        assert!(restart_required("drm.ignored_devices"));
        assert!(!restart_required("appearance.corner_radius"));
    }

    #[cfg(unix)]
    fn fake_umbriel(path: &Path, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        fs::write(path, body).unwrap();
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn sync_previews_skips_output_inventory_keys() {
        let home = TempHome::new("preview-inventory");
        let log = home.path("calls.log");
        let binary = home.path("umbriel");
        fake_umbriel(
            &binary,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\nprintf '{{}}\\n'\nexit 0\n",
                log.display()
            ),
        );

        let mut session = EditSession::new();
        session.set("output.DP-1.workspaces", Some(toml::Value::Integer(3)));
        session.set("output.DP-1.min_workspaces", Some(toml::Value::Integer(2)));
        session.set("appearance.corner_radius", Some(toml::Value::Integer(12)));
        sync_previews(&binary, &mut session).unwrap();

        let calls = fs::read_to_string(&log).unwrap();
        assert!(
            calls.contains("config set appearance.corner_radius 12"),
            "ordinary key was not previewed: {calls}"
        );
        assert!(
            !calls.contains("output.DP-1.workspaces")
                && !calls.contains("output.DP-1.min_workspaces"),
            "inventory key was previewed: {calls}"
        );
        assert!(session.has_preview("appearance.corner_radius"));
        assert!(!session.has_preview("output.DP-1.workspaces"));
        assert!(!session.has_preview("output.DP-1.min_workspaces"));
    }

    #[test]
    fn save_validates_against_the_real_umbriel_binary() {
        if std::process::Command::new("umbriel")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let home = TempHome::new("real-umbriel");
        let config_path = home.path("config.toml");
        fs::write(&config_path, "[appearance]\ncorner_radius = 8\n").unwrap();
        let config = ConfigModel::load(&config_path);
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );
        save_with(&config, &pending, Path::new("umbriel"), false).unwrap();
        let text = fs::read_to_string(&config_path).unwrap();
        assert!(text.contains("corner_radius = 12"));
    }

    #[test]
    fn new_window_rule_validates_against_the_real_umbriel_binary() {
        if std::process::Command::new("umbriel")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let home = TempHome::new("real-window-rule");
        let main = home.path("config.toml");
        fs::write(&main, "[[window_rule]]\nmatch.app_id = \"^kitty$\"\n").unwrap();
        let config = ConfigModel::load(&main);
        let rule: toml::Value = toml::from_str(
            "match.app_id = \"discord\"\nmatch.title = \"optinen's Stream\"\ndefault_floating = true\ndefault_position = { anchor = \"top_left\", x = 10, y = 10 }\n",
        )
        .unwrap();
        let mut pending = PendingMap::new();
        pending.insert("rule_add::window_rule::0".to_string(), Some(rule.clone()));
        save_with(&config, &pending, Path::new("umbriel"), false).unwrap();
        let text = fs::read_to_string(&main).unwrap();
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(parsed["window_rule"][1], rule);
    }

    #[test]
    fn routed_setting_and_generated_include_validate_with_umbriel() {
        if std::process::Command::new("umbriel")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let home = TempHome::new("real-routed-include");
        let main = home.path("config.toml");
        fs::write(&main, "# main config\n").unwrap();
        let mut routing = Routing::default();
        routing
            .set(&main, "appearance", "parts/appearance.toml")
            .unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );
        save_with_routes(
            &ConfigModel::load(&main),
            &pending,
            Path::new("umbriel"),
            false,
            &routing,
        )
        .unwrap();
        assert!(
            fs::read_to_string(&main)
                .unwrap()
                .contains("parts/appearance.toml")
        );
        assert_eq!(
            ConfigModel::load(&main)
                .value_at("appearance.corner_radius")
                .and_then(toml::Value::as_integer),
            Some(12)
        );
    }

    #[test]
    fn save_writes_string_arrays() {
        if std::process::Command::new("umbriel")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let home = TempHome::new("array-save");
        let config_path = home.path("config.toml");
        fs::write(
            &config_path,
            "[general]\n# keep this comment\nautostart = [\n  \"noctalia\",\n]\n",
        )
        .unwrap();
        let config = ConfigModel::load(&config_path);
        let mut pending = PendingMap::new();
        pending.insert(
            "general.autostart".to_string(),
            Some(toml::Value::Array(vec![
                toml::Value::String("kitty".into()),
                toml::Value::String("steam".into()),
            ])),
        );
        save_with(&config, &pending, Path::new("umbriel"), false).unwrap();

        let text = fs::read_to_string(&config_path).unwrap();
        assert!(text.contains("# keep this comment"));
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        let items = parsed
            .get("general")
            .and_then(|general| general.get("autostart"))
            .and_then(toml::Value::as_array)
            .unwrap();
        assert_eq!(
            items,
            &[
                toml::Value::String("kitty".into()),
                toml::Value::String("steam".into())
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn field_edits_apply_before_reordering() {
        let home = TempHome::new("rule-field-order");
        let main = home.path("config.toml");
        fs::write(
            &main,
            "[[window_rule]]\nmatch.app_id = \"^a$\"\nblur = false\n\n[[window_rule]]\nmatch.app_id = \"^b$\"\nblur = false\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let config = ConfigModel::load(&main);
        let mut pending = PendingMap::new();
        pending.insert(
            "window_rule[0].blur".to_string(),
            Some(toml::Value::Boolean(true)),
        );
        pending.insert(
            "rule_order::window_rule".to_string(),
            Some(toml::Value::Array(vec![
                toml::Value::Integer(1),
                toml::Value::Integer(0),
            ])),
        );
        save_with(&config, &pending, &valid, false).unwrap();

        let parsed: toml::Value = toml::from_str(&fs::read_to_string(&main).unwrap()).unwrap();
        let rules = parsed.get("window_rule").unwrap().as_array().unwrap();
        assert_eq!(
            rules[0]
                .get("match")
                .and_then(|m| m.get("app_id"))
                .and_then(toml::Value::as_str),
            Some("^b$")
        );
        assert_eq!(
            rules[1].get("blur").and_then(toml::Value::as_bool),
            Some(true)
        );
    }

    #[test]
    fn reorder_function_works() {
        let mut document: toml_edit::DocumentMut =
            "[[window_rule]]\nmatch.app_id = \"^a$\"\n\n[[window_rule]]\nmatch.app_id = \"^b$\"\n"
                .parse()
                .unwrap();
        reorder_rule_entries(&mut document, "window_rule", &[1, 0]).unwrap();
        let text = document.to_string();
        assert!(text.find("^b$").unwrap() < text.find("^a$").unwrap());
        assert_eq!(
            text.matches("# Vespera: wrote reordered window_rule entry")
                .count(),
            2
        );
    }

    #[cfg(unix)]
    #[test]
    fn append_rule_entry_writes_nested_tables_inside_entries() {
        let mut document: toml_edit::DocumentMut =
            "[hot_corners.top_left]\nenabled = true\n".parse().unwrap();
        let mut layout = toml::Table::new();
        layout.insert(
            "mode".to_string(),
            toml::Value::String("dwindle".to_string()),
        );
        let mut rule = toml::Table::new();
        rule.insert("name".to_string(), toml::Value::String("main".to_string()));
        rule.insert("layout".to_string(), toml::Value::Table(layout));
        append_rule_entry(&mut document, "workspace", &toml::Value::Table(rule)).unwrap();

        let text = document.to_string();
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        let entry = parsed
            .get("workspace")
            .and_then(toml::Value::as_array)
            .and_then(|entries| entries.first())
            .expect("workspace entry");
        assert_eq!(
            entry.get("name").and_then(toml::Value::as_str),
            Some("main")
        );
        assert_eq!(
            entry
                .get("layout")
                .and_then(|layout| layout.get("mode"))
                .and_then(toml::Value::as_str),
            Some("dwindle")
        );
    }

    #[test]
    fn new_window_rule_uses_documented_fields_in_one_entry() {
        let original =
            "[[workspace]]\nname = \"main\"\n\n[output.DP-2.layout]\nmode = \"scrolling\"\n";
        let mut document: toml_edit::DocumentMut = original.parse().unwrap();
        let rule: toml::Value = toml::from_str(
            "match.app_id = \"discord\"\nmatch.title = \"optinen's Stream\"\ndefault_floating = true\ndefault_position = { anchor = \"top_left\", x = 10, y = 10 }\n",
        )
        .unwrap();
        append_rule_entry(&mut document, "window_rule", &rule).unwrap();

        let text = document.to_string();
        assert!(text.starts_with(original));
        assert!(text.contains("match.app_id = \"discord\""));
        assert!(text.contains("match.title = \"optinen's Stream\""));
        assert!(text.contains("default_position = {"));
        assert!(text.find("match.app_id").unwrap() < text.find("default_floating").unwrap());
        assert!(!text.contains("[window_rule.match]"));
        assert!(!text.contains("[window_rule.default_position]"));
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        let entries = parsed.get("window_rule").unwrap().as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0], rule);
        assert_eq!(entries[0]["match"].as_table().unwrap().len(), 2);
        assert_eq!(parsed["workspace"][0]["name"].as_str(), Some("main"));
    }

    #[test]
    fn new_rule_can_follow_an_explicitly_cleared_rule_list() {
        let mut document: toml_edit::DocumentMut = "window_rule = []\n".parse().unwrap();
        let rule: toml::Value = toml::from_str("match.app_id = \"discord\"\n").unwrap();
        append_rule_entry(&mut document, "window_rule", &rule).unwrap();
        let parsed: toml::Value = toml::from_str(&document.to_string()).unwrap();
        assert_eq!(parsed["window_rule"][0], rule);
    }

    #[test]
    fn new_fields_on_an_existing_window_rule_follow_documented_format() {
        let mut document: toml_edit::DocumentMut = "[[window_rule]]\ndefault_floating = true\n"
            .parse()
            .unwrap();
        set_rule_field(
            &mut document,
            "window_rule",
            0,
            "match.app_id",
            Some(&toml::Value::String("discord".into())),
        )
        .unwrap();
        set_rule_field(
            &mut document,
            "window_rule",
            0,
            "default_position.anchor",
            Some(&toml::Value::String("top_left".into())),
        )
        .unwrap();
        set_rule_field(
            &mut document,
            "window_rule",
            0,
            "default_position.x",
            Some(&toml::Value::Integer(10)),
        )
        .unwrap();
        let text = document.to_string();
        assert!(text.contains("match.app_id = \"discord\""));
        assert!(text.contains("default_position = {"));
        assert!(!text.contains("[window_rule.match]"));
        assert!(!text.contains("[window_rule.default_position]"));
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(
            parsed["window_rule"][0]["match"]["app_id"].as_str(),
            Some("discord")
        );
        assert_eq!(
            parsed["window_rule"][0]["default_position"]["x"].as_integer(),
            Some(10)
        );
    }

    #[test]
    fn editing_a_hand_written_window_rule_preserves_its_table_style() {
        let original = "[[window_rule]]\ndefault_floating = true\n\n[window_rule.match]\napp_id = \"discord\" # keep matcher\n\n[window_rule.default_position]\nanchor = \"top_left\" # keep position\n";
        let mut document: toml_edit::DocumentMut = original.parse().unwrap();
        set_rule_field(
            &mut document,
            "window_rule",
            0,
            "match.title",
            Some(&toml::Value::String("optinen's Stream".into())),
        )
        .unwrap();
        set_rule_field(
            &mut document,
            "window_rule",
            0,
            "default_position.x",
            Some(&toml::Value::Integer(10)),
        )
        .unwrap();
        let text = document.to_string();
        assert!(text.contains("[window_rule.match]"));
        assert!(text.contains("app_id = \"discord\" # keep matcher"));
        assert!(text.contains("[window_rule.default_position]"));
        assert!(text.contains("anchor = \"top_left\" # keep position"));
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(
            parsed["window_rule"][0]["match"]["title"].as_str(),
            Some("optinen's Stream")
        );
        assert_eq!(
            parsed["window_rule"][0]["default_position"]["x"].as_integer(),
            Some(10)
        );
    }

    #[test]
    fn editing_a_dotted_match_field_marks_that_field() {
        let mut document: toml_edit::DocumentMut =
            "[[window_rule]]\n# hand-written match\nmatch.app_id = \"^kitty$\"\n"
                .parse()
                .unwrap();
        set_rule_field(
            &mut document,
            "window_rule",
            0,
            "match.app_id",
            Some(&toml::Value::String("^discord$".into())),
        )
        .unwrap();
        let text = document.to_string();
        assert!(text.contains("# hand-written match"));
        assert!(text.contains("# Vespera: wrote window_rule[0].match.app_id"));
        assert!(text.contains("match.app_id = \"^discord$\""));
        assert_eq!(
            toml::from_str::<toml::Value>(&text).unwrap()["window_rule"][0]["match"]["app_id"]
                .as_str(),
            Some("^discord$")
        );
    }

    #[test]
    fn append_rule_entry_converts_a_single_table() {
        let mut document: toml_edit::DocumentMut =
            "[workspace]\nname = \"legacy\"\n".parse().unwrap();
        append_rule_entry(
            &mut document,
            "workspace",
            &toml::Value::Table(toml::Table::new()),
        )
        .unwrap();
        let text = document.to_string();
        assert!(text.contains("[[workspace]]"));
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        let entries = parsed
            .get("workspace")
            .and_then(toml::Value::as_array)
            .unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0].get("name").and_then(toml::Value::as_str),
            Some("legacy")
        );
    }

    #[test]
    fn save_adds_and_reorders_rule_entries() {
        let home = TempHome::new("rule-order");
        let main = home.path("config.toml");
        fs::write(
            &main,
            "[[window_rule]]\nmatch.app_id = \"^a$\"\n\n[[window_rule]]\nmatch.app_id = \"^b$\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );

        let config = ConfigModel::load(&main);
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_order::window_rule".to_string(),
            Some(toml::Value::Array(vec![
                toml::Value::Integer(1),
                toml::Value::Integer(0),
            ])),
        );
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::Value::Table({
                let mut rule = toml::Table::new();
                let mut matcher = toml::Table::new();
                matcher.insert(
                    "app_id".to_string(),
                    toml::Value::String("^new$".to_string()),
                );
                rule.insert("match".to_string(), toml::Value::Table(matcher));
                rule
            })),
        );
        save_with(&config, &pending, &valid, false).unwrap();

        let text = fs::read_to_string(&main).unwrap();
        assert!(text.find("^b$").unwrap() < text.find("^a$").unwrap());
        assert!(text.contains("^new$"));
        assert_eq!(text.matches("[[window_rule]]").count(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn save_deletes_a_rule_entry() {
        let home = TempHome::new("rule-delete");
        let main = home.path("config.toml");
        fs::write(
            &main,
            "[[window_rule]]\nmatch.app_id = \"^a$\"\n\n[[window_rule]]\nmatch.app_id = \"^b$\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );

        let config = ConfigModel::load(&main);
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_delete::window_rule[0]".to_string(),
            Some(toml::Value::Boolean(true)),
        );
        save_with(&config, &pending, &valid, false).unwrap();
        let text = fs::read_to_string(&main).unwrap();
        assert!(!text.contains("^a$"));
        assert!(text.contains("^b$"));
    }

    #[test]
    fn save_raw_validates_against_the_real_umbriel_binary() {
        if std::process::Command::new("umbriel")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let home = TempHome::new("raw-real");
        let main = home.path("config.toml");
        fs::write(&main, "[appearance]\ncorner_radius = 8\n").unwrap();
        let config = ConfigModel::load(&main);
        let content = "# raw real\n[appearance]\ncorner_radius = 9\n";
        save_raw_with(&config, &main, content, Path::new("umbriel"), false).unwrap();
        assert_eq!(fs::read_to_string(&main).unwrap(), content);
    }

    #[cfg(unix)]
    #[test]
    fn save_raw_writes_exact_text_and_rejects_syntax_errors() {
        let home = TempHome::new("raw");
        let main = home.path("config.toml");
        fs::write(&main, "# old\n[appearance]\ncorner_radius = 8\n").unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let config = ConfigModel::load(&main);

        let content = "# new\n[appearance]\ncorner_radius = 14 # inline\n";
        save_raw_with(&config, &main, content, &valid, false).unwrap();
        assert_eq!(fs::read_to_string(&main).unwrap(), content);

        let config = ConfigModel::load(&main);
        assert!(matches!(
            save_raw_with(&config, &main, "[appearance\n", &valid, false),
            Err(SaveError::Message(_))
        ));
        assert_eq!(fs::read_to_string(&main).unwrap(), content);
    }

    #[cfg(unix)]
    #[test]
    fn save_raw_rolls_back_on_validation_failure() {
        let home = TempHome::new("raw-rollback");
        let main = home.path("config.toml");
        fs::write(&main, "[appearance]\ncorner_radius = 8\n").unwrap();
        let invalid = home.path("umbriel-bad");
        fake_umbriel(
            &invalid,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"nope\"}]}\\n'\nexit 1\n",
        );
        let config = ConfigModel::load(&main);
        assert!(matches!(
            save_raw_with(
                &config,
                &main,
                "[appearance]\ncorner_radius = 22\n",
                &invalid,
                false
            ),
            Err(SaveError::Validation(_))
        ));
        assert!(
            fs::read_to_string(&main)
                .unwrap()
                .contains("corner_radius = 8")
        );
    }

    #[cfg(unix)]
    #[test]
    fn save_edits_and_deletes_keybinds() {
        let home = TempHome::new("keybind");
        let main = home.path("config.toml");
        fs::write(
            &main,
            "# keys\n[keybinds]\n\"Mod+Return\" = \"spawn kitty\"\n\n[keybinds.\"Mod+T\"]\naction = \"spawn foot\"\nsubmap = \"term\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );

        let config = ConfigModel::load(&main);
        let mut pending = PendingMap::new();
        pending.insert(
            "keybind_set::Mod+Return".to_string(),
            Some(toml::Value::String("spawn foot".to_string())),
        );
        pending.insert(
            "keybind_set::Mod+T".to_string(),
            Some(toml::Value::String("spawn shell".to_string())),
        );
        save_with(&config, &pending, &valid, false).unwrap();

        let text = fs::read_to_string(&main).unwrap();
        assert!(text.contains("# keys"));
        assert!(text.contains("\"Mod+Return\" = \"spawn foot\""));
        assert!(text.contains("action = \"spawn shell\""));
        assert!(text.contains("submap = \"term\""));

        let config = ConfigModel::load(&main);
        let mut pending = PendingMap::new();
        pending.insert(
            "keybind_delete::Mod+Return".to_string(),
            Some(toml::Value::Boolean(true)),
        );
        save_with(&config, &pending, &valid, false).unwrap();
        let text = fs::read_to_string(&main).unwrap();
        assert!(!text.contains("Mod+Return"));
    }

    #[cfg(unix)]
    #[test]
    fn editing_keybind_actions_keeps_hand_comments_and_inline_tables() {
        let home = TempHome::new("keybind-comments");
        let main = home.path("config.toml");
        fs::write(
            &main,
            "[keybinds]\n\"Mod+Return\" = \"spawn kitty\" # keep scalar\n\"Mod+Y\" = { action = \"spawn old\", repeat = true } # keep inline\n\n[keybinds.\"Mod+T\"]\n# keep action\naction = \"spawn foot\" # keep suffix\nsubmap = \"term\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut pending = PendingMap::new();
        for (chord, action) in [
            ("Mod+Return", "spawn terminal"),
            ("Mod+Y", "spawn browser"),
            ("Mod+T", "spawn shell"),
        ] {
            pending.insert(
                format!("keybind_set::{chord}"),
                Some(toml::Value::String(action.to_string())),
            );
        }
        save_with(&ConfigModel::load(&main), &pending, &valid, false).unwrap();
        let text = fs::read_to_string(&main).unwrap();
        assert!(text.contains("\"Mod+Return\" = \"spawn terminal\" # keep scalar"));
        assert!(
            text.contains(
                "\"Mod+Y\" = { action = \"spawn browser\", repeat = true } # keep inline"
            )
        );
        assert!(text.contains(
            "# keep action\n# Vespera: wrote keybinds.\"Mod+T\".action; hand edits are welcome.\naction = \"spawn shell\" # keep suffix"
        ));
        assert!(text.contains("submap = \"term\""));
        assert_eq!(text.matches("# Vespera:").count(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn renaming_keybinds_keeps_position_comments_and_fields() {
        let home = TempHome::new("keybind-rename");
        let main = home.path("config.toml");
        fs::write(
            &main,
            "# keys\n[keybinds]\n\"Mod+A\" = \"spawn a\"\n\n# keep return\n\"Mod+Return\" = \"spawn kitty\" # keep scalar\n\n# keep table\n[keybinds.\"Mod+T\"]\n# keep action\naction = \"spawn foot\" # keep suffix\nsubmap = \"term\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut pending = PendingMap::new();
        pending.insert("keybind_rename::Mod+Return::Mod+Enter".to_string(), None);
        let mut table = toml::Table::new();
        table.insert(
            "action".to_string(),
            toml::Value::String("spawn shell".to_string()),
        );
        table.insert(
            "submap".to_string(),
            toml::Value::String("term".to_string()),
        );
        pending.insert(
            "keybind_rename::Mod+T::Mod+Shift+T".to_string(),
            Some(toml::Value::Table(table)),
        );
        save_with(&ConfigModel::load(&main), &pending, &valid, false).unwrap();

        let text = fs::read_to_string(&main).unwrap();
        assert!(!text.contains("Mod+Return"));
        assert!(!text.contains("[keybinds.\"Mod+T\"]"));
        assert!(text.contains("# keep return"));
        assert!(text.contains("\"Mod+Enter\" = \"spawn kitty\" # keep scalar"));
        assert!(text.contains("# keep action"));
        assert!(text.contains("action = \"spawn shell\" # keep suffix"));
        assert!(text.contains("submap = \"term\""));
        assert!(text.contains("[keybinds.\"Mod+Shift+T\"]"));
        let a = text.find("\"Mod+A\"").unwrap();
        let renamed = text.find("\"Mod+Enter\"").unwrap();
        let table = text.find("[keybinds.\"Mod+Shift+T\"]").unwrap();
        assert!(a < renamed && renamed < table);
    }

    #[cfg(unix)]
    #[test]
    fn deleting_a_chord_then_renaming_into_it_replaces_the_saved_entry() {
        let home = TempHome::new("keybind-rename-delete");
        let main = home.path("config.toml");
        fs::write(
            &main,
            "[keybinds]\n\"Super+Q\" = \"close-window\"\n\"Super+W\" = \"spawn foot\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut pending = PendingMap::new();
        pending.insert("keybind_delete::Super+Q".to_string(), None);
        pending.insert("keybind_rename::Super+W::Super+Q".to_string(), None);
        save_with(&ConfigModel::load(&main), &pending, &valid, false).unwrap();

        let text = fs::read_to_string(&main).unwrap();
        assert_eq!(
            text,
            "[keybinds]\n\
             # Vespera: wrote keybind Super+Q; hand edits are welcome.\n\
             \"Super+Q\" = \"spawn foot\"\n"
        );
        assert!(!text.contains("Super+W"));
    }

    #[cfg(unix)]
    #[test]
    fn renaming_a_live_chord_still_refuses_an_existing_target() {
        let home = TempHome::new("keybind-rename-live");
        let main = home.path("config.toml");
        let original = "[keybinds]\n\"Super+Q\" = \"close-window\"\n\"Super+W\" = \"spawn foot\"\n";
        fs::write(&main, original).unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut pending = PendingMap::new();
        pending.insert("keybind_rename::Super+W::Super+Q".to_string(), None);
        let error = save_with(&ConfigModel::load(&main), &pending, &valid, false).unwrap_err();
        assert!(
            error.to_string().contains("keybind Super+Q already exists"),
            "{error}"
        );
        assert_eq!(fs::read_to_string(&main).unwrap(), original);
    }

    #[cfg(unix)]
    #[test]
    fn renaming_into_a_shadowed_deleted_chord_replaces_both_copies() {
        let home = TempHome::new("keybind-rename-shadowed");
        let main = home.path("config.toml");
        let alpha = home.path("alpha.toml");
        let beta = home.path("beta.toml");
        fs::write(
            &main,
            "# main\n[include]\nfiles = [\"alpha.toml\", \"beta.toml\"]\n",
        )
        .unwrap();
        fs::write(
            &alpha,
            "# alpha file\n[keybinds]\n# alpha comment\n\"Mod+A\" = \"spawn a\"\n# shadowed beta\n\"Mod+B\" = \"stale b\"\n",
        )
        .unwrap();
        fs::write(
            &beta,
            "# beta file\n[keybinds]\n# effective beta\n\"Mod+B\" = \"spawn b\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut pending = PendingMap::new();
        pending.insert("keybind_delete::Mod+B".to_string(), None);
        pending.insert("keybind_rename::Mod+A::Mod+B".to_string(), None);
        save_with(&ConfigModel::load(&main), &pending, &valid, false).unwrap();

        let alpha_text = fs::read_to_string(&alpha).unwrap();
        assert!(alpha_text.contains("# alpha file"));
        assert!(alpha_text.contains("# alpha comment"));
        assert!(alpha_text.contains("\"Mod+B\" = \"spawn a\""));
        assert!(!alpha_text.contains("Mod+A"));
        assert!(!alpha_text.contains("stale b"));

        let beta_text = fs::read_to_string(&beta).unwrap();
        assert!(beta_text.contains("# beta file"));
        assert!(!beta_text.contains("Mod+B"));
        assert!(!beta_text.contains("spawn b"));

        let merged = ConfigModel::load(&main);
        let keybinds = merged
            .values
            .get("keybinds")
            .and_then(toml::Value::as_table)
            .unwrap();
        assert_eq!(keybinds.len(), 1);
        assert_eq!(
            keybinds.get("Mod+B").and_then(toml::Value::as_str),
            Some("spawn a")
        );
    }

    #[cfg(unix)]
    #[test]
    fn renaming_keybinds_writes_in_the_owning_include() {
        let home = TempHome::new("keybind-rename-include");
        let main = home.path("config.toml");
        let keys = home.path("keys.toml");
        fs::write(&main, "[include]\nfiles = [\"keys.toml\"]\n").unwrap();
        fs::write(&keys, "[keybinds]\n\"Mod+T\" = \"spawn foot\"\n").unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let before = fs::read_to_string(&main).unwrap();
        let mut pending = PendingMap::new();
        pending.insert("keybind_rename::Mod+T::Mod+Y".to_string(), None);
        save_with(&ConfigModel::load(&main), &pending, &valid, false).unwrap();

        assert_eq!(fs::read_to_string(&main).unwrap(), before);
        let text = fs::read_to_string(&keys).unwrap();
        assert!(text.contains("\"Mod+Y\" = \"spawn foot\""));
        assert!(!text.contains("Mod+T"));
    }

    #[cfg(unix)]
    #[test]
    fn save_edits_the_selected_rule_entry() {
        let home = TempHome::new("rule");
        let main = home.path("config.toml");
        let rules = home.path("window-rules.toml");
        fs::write(&main, "[include]\nfiles = [\"window-rules.toml\"]\n").unwrap();
        fs::write(
            &rules,
            "# rules\n[[window_rule]]\nmatch.app_id = \"^foo$\"\nblur = false\n",
        )
        .unwrap();

        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );

        let config = ConfigModel::load(&main);
        assert_eq!(config.rule_entries("window_rule").len(), 1);
        let mut pending = PendingMap::new();
        pending.insert(
            "window_rule[0].blur".to_string(),
            Some(toml::Value::Boolean(true)),
        );
        save_with(&config, &pending, &valid, false).unwrap();

        let text = fs::read_to_string(&rules).unwrap();
        assert!(text.contains("# rules"));
        assert!(text.contains("blur = true"));
    }

    #[cfg(unix)]
    #[test]
    fn new_window_rule_joins_existing_rules_in_their_include() {
        let home = TempHome::new("new-included-window-rule");
        let main = home.path("config.toml");
        let rules = home.path("window-rules.toml");
        let main_text = "[include]\nfiles = [\"window-rules.toml\"]\n\n[output.DP-2.layout]\nmode = \"scrolling\"\n";
        fs::write(&main, main_text).unwrap();
        let existing =
            "# keep existing rules\n[[window_rule]]\nmatch.app_id = \"^kitty$\"\nblur = false\n";
        fs::write(&rules, existing).unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );

        let config = ConfigModel::load(&main);
        let mut pending = PendingMap::new();
        let rule: toml::Value = toml::from_str(
            "match.app_id = \"discord\"\nmatch.title = \"optinen's Stream\"\ndefault_floating = true\ndefault_position = { anchor = \"top_left\", x = 10, y = 10 }\n",
        )
        .unwrap();
        pending.insert("rule_add::window_rule::0".to_string(), Some(rule.clone()));
        save_with(&config, &pending, &valid, false).unwrap();

        assert_eq!(fs::read_to_string(&main).unwrap(), main_text);
        let text = fs::read_to_string(&rules).unwrap();
        assert!(text.starts_with(existing));
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        let entries = parsed["window_rule"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1], rule);
    }

    #[cfg(unix)]
    #[test]
    fn routed_new_setting_creates_a_valid_include_and_marks_only_written_values() {
        let home = TempHome::new("route-setting");
        let main = home.path("config.toml");
        let original = "# keep main\n[appearance]\n# hand-written\ncorner_radius = 8\n";
        fs::write(&main, original).unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut routing = Routing::default();
        routing
            .set(&main, "appearance", "parts/appearance.toml")
            .unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.blur".to_string(),
            Some(toml::Value::Boolean(true)),
        );
        save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).unwrap();

        let main_text = fs::read_to_string(&main).unwrap();
        assert!(main_text.contains(original));
        assert!(main_text.contains("parts/appearance.toml"));
        assert!(!main_text.contains("blur = true"));
        assert!(main_text.contains("# Vespera: wrote include.files"));
        let routed = home.path("parts/appearance.toml");
        let routed_text = fs::read_to_string(&routed).unwrap();
        assert!(routed_text.contains("# Vespera: wrote appearance.blur"));
        assert!(routed_text.contains("blur = true"));
        assert_eq!(
            ConfigModel::load(&main)
                .value_at("appearance.blur")
                .and_then(toml::Value::as_bool),
            Some(true)
        );

        pending.insert(
            "appearance.blur".to_string(),
            Some(toml::Value::Boolean(false)),
        );
        save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).unwrap();
        assert_eq!(
            fs::read_to_string(&routed)
                .unwrap()
                .matches("# Vespera:")
                .count(),
            1
        );
        assert_eq!(
            fs::read_to_string(&main)
                .unwrap()
                .matches("parts/appearance.toml")
                .count(),
            1
        );
    }

    #[cfg(unix)]
    #[test]
    fn routing_never_moves_an_existing_setting() {
        let home = TempHome::new("route-existing");
        let main = home.path("config.toml");
        fs::write(&main, "[appearance]\ncorner_radius = 8\n").unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut routing = Routing::default();
        routing.set(&main, "appearance", "appearance.toml").unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );
        save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).unwrap();
        assert!(
            fs::read_to_string(&main)
                .unwrap()
                .contains("corner_radius = 12")
        );
        assert!(!home.path("appearance.toml").exists());
        assert!(!fs::read_to_string(&main).unwrap().contains("[include]"));
    }

    #[cfg(unix)]
    #[test]
    fn routing_respects_existing_inline_keys_in_an_include() {
        let home = TempHome::new("route-inline-owner");
        let main = home.path("config.toml");
        let included = home.path("appearance.toml");
        fs::write(&main, "[include]\nfiles = [\"appearance.toml\"]\n").unwrap();
        fs::write(&included, "appearance = { blur = { radius = 8 } }\n").unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut routing = Routing::default();
        routing.set(&main, "appearance", "other.toml").unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.blur.radius".to_string(),
            Some(toml::Value::Integer(12)),
        );
        save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).unwrap();
        assert!(!home.path("other.toml").exists());
        assert_eq!(
            toml::from_str::<toml::Value>(&fs::read_to_string(&included).unwrap()).unwrap()
                ["appearance"]["blur"]["radius"]
                .as_integer(),
            Some(12)
        );
    }

    #[cfg(unix)]
    #[test]
    fn cleared_route_falls_back_to_main_config_not_an_optional_include() {
        let home = TempHome::new("route-optional-fallback");
        let main = home.path("config.toml");
        let original = "[include]\nfiles = [\"window-rules.toml\"]\n\n[include.optional]\nfiles = [\"noctalia.toml\"]\n";
        fs::write(&main, original).unwrap();
        fs::write(
            home.path("window-rules.toml"),
            "[[window_rule]]\nmatch.app_id = \"^earlier$\"\n",
        )
        .unwrap();
        let noctalia = "[[window_rule]]\nmatch.app_id = \"^noctalia$\"\n";
        fs::write(home.path("noctalia.toml"), noctalia).unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"^discord$\"\n").unwrap()),
        );
        let config = ConfigModel::load(&main);
        assert!(config.is_optional_include(&home.path("noctalia.toml")));
        assert!(!config.is_optional_include(&home.path("window-rules.toml")));
        save_with_routes(&config, &pending, &valid, false, &Routing::default()).unwrap();
        let text = fs::read_to_string(&main).unwrap();
        assert!(text.contains("^discord$"));
        assert_eq!(
            fs::read_to_string(home.path("noctalia.toml")).unwrap(),
            noctalia
        );
        assert!(text.contains("noctalia.toml"));
    }

    #[cfg(unix)]
    #[test]
    fn routing_to_an_optional_include_does_not_add_a_duplicate_include() {
        let home = TempHome::new("route-optional");
        let main = home.path("config.toml");
        let original = "[include.optional]\nfiles = [\"./rules/window-rules.toml\"]\n";
        fs::write(&main, original).unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut routing = Routing::default();
        routing
            .set(&main, "window_rule", "rules/window-rules.toml")
            .unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"^discord$\"\n").unwrap()),
        );
        save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).unwrap();
        assert_eq!(fs::read_to_string(&main).unwrap(), original);
        assert!(
            fs::read_to_string(home.path("rules/window-rules.toml"))
                .unwrap()
                .contains("match.app_id = \"^discord$\"")
        );
    }

    #[cfg(unix)]
    #[test]
    fn routing_appends_to_a_hand_formatted_include_list_without_losing_comments() {
        let home = TempHome::new("route-include-format");
        let main = home.path("config.toml");
        fs::write(
            &main,
            "[include]\n# keep this note\nfiles = [\n  \"base.toml\", # keep this entry\n]\n",
        )
        .unwrap();
        fs::write(home.path("base.toml"), "# base config\n").unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut routing = Routing::default();
        routing.set(&main, "appearance", "appearance.toml").unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );
        save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).unwrap();
        let text = fs::read_to_string(&main).unwrap();
        assert!(text.contains("# keep this note"));
        assert!(text.contains("# keep this entry"));
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        let files = parsed["include"]["files"].as_array().unwrap();
        assert_eq!(files[0].as_str(), Some("base.toml"));
        assert_eq!(files[1].as_str(), Some("appearance.toml"));
    }

    #[cfg(unix)]
    #[test]
    fn new_keybinds_follow_their_section_route() {
        let home = TempHome::new("route-keybinds");
        let main = home.path("config.toml");
        fs::write(&main, "# main config\n").unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut routing = Routing::default();
        routing.set(&main, "keybinds", "keybinds.toml").unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "keybind_set::Super+T".to_string(),
            Some(toml::Value::String("spawn foot".into())),
        );
        save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).unwrap();
        assert!(fs::read_to_string(&main).unwrap().contains("keybinds.toml"));
        let text = fs::read_to_string(home.path("keybinds.toml")).unwrap();
        assert!(text.contains("# Vespera: wrote keybind Super+T"));
        assert_eq!(
            toml::from_str::<toml::Value>(&text).unwrap()["keybinds"]["Super+T"].as_str(),
            Some("spawn foot")
        );
    }

    #[cfg(unix)]
    #[test]
    fn routed_save_rolls_back_the_include_and_new_file_on_validation_failure() {
        let home = TempHome::new("route-rollback");
        let main = home.path("config.toml");
        let original = "# main\n[general]\nmod_key = \"Super\"\n";
        fs::write(&main, original).unwrap();
        let invalid = home.path("umbriel-bad");
        fake_umbriel(
            &invalid,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"invalid rule\"}]}\\n'\nexit 1\n",
        );
        let mut routing = Routing::default();
        routing.set(&main, "general", "general.toml").unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "general.autostart".to_string(),
            Some(toml::Value::Array(vec![toml::Value::String(
                "kitty".into(),
            )])),
        );
        assert!(matches!(
            save_with_routes(
                &ConfigModel::load(&main),
                &pending,
                &invalid,
                false,
                &routing
            ),
            Err(SaveError::Validation(_))
        ));
        assert_eq!(fs::read_to_string(&main).unwrap(), original);
        assert!(!home.path("general.toml").exists());
    }

    #[cfg(unix)]
    #[test]
    fn failed_route_staging_cleans_up_the_other_staged_files() {
        let home = TempHome::new("route-staging");
        let main = home.path("config.toml");
        let original = "[general]\nmod_key = \"Super\"\n";
        fs::write(&main, original).unwrap();
        fs::write(home.path("z-invalid.toml"), "[invalid\n").unwrap();
        let mut routing = Routing::default();
        routing.set(&main, "appearance", "z-invalid.toml").unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );
        let error = save_with_routes(
            &ConfigModel::load(&main),
            &pending,
            Path::new("umbriel"),
            false,
            &routing,
        )
        .unwrap_err();
        assert!(error.to_string().contains("z-invalid.toml"));
        assert_eq!(fs::read_to_string(&main).unwrap(), original);
        assert!(
            !home
                .path(&format!(".config.toml.vespera-{}.tmp", std::process::id()))
                .exists()
        );
    }

    #[cfg(unix)]
    #[test]
    fn routed_rule_addition_preserves_rule_precedence() {
        let home = TempHome::new("route-rule-order");
        let main = home.path("config.toml");
        fs::write(&main, "[[window_rule]]\nmatch.app_id = \"^kitty$\"\n").unwrap();
        let mut routing = Routing::default();
        routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"discord\"\n").unwrap()),
        );
        let error = save_with_routes(
            &ConfigModel::load(&main),
            &pending,
            Path::new("umbriel"),
            false,
            &routing,
        )
        .unwrap_err();
        assert!(error.to_string().contains("later window_rule rule"));
        assert!(
            error
                .to_string()
                .contains("Use Main config in File Routing")
        );
        assert!(!home.path("window-rules.toml").exists());
    }

    #[cfg(unix)]
    #[test]
    fn routed_rule_is_not_silently_discarded_by_a_later_empty_list() {
        let home = TempHome::new("route-rule-clear");
        let main = home.path("config.toml");
        let original = "window_rule = []\n";
        fs::write(&main, original).unwrap();
        let mut routing = Routing::default();
        routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"discord\"\n").unwrap()),
        );
        let error = save_with_routes(
            &ConfigModel::load(&main),
            &pending,
            Path::new("umbriel"),
            false,
            &routing,
        )
        .unwrap_err();
        assert!(error.to_string().contains("clears window_rule = []"));
        assert_eq!(fs::read_to_string(&main).unwrap(), original);
    }

    #[cfg(unix)]
    #[test]
    fn optional_include_cannot_silently_clear_a_new_routed_rule() {
        let home = TempHome::new("route-optional-rule-clear");
        let main = home.path("config.toml");
        let original = "[include.optional]\nfiles = [\"clear.toml\"]\n";
        fs::write(&main, original).unwrap();
        fs::write(home.path("clear.toml"), "window_rule = []\n").unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut routing = Routing::default();
        routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"discord\"\n").unwrap()),
        );
        let error = save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing)
            .unwrap_err();
        assert!(error.to_string().contains("cleared by include order"));
        assert_eq!(fs::read_to_string(&main).unwrap(), original);
        assert!(!home.path("window-rules.toml").exists());
    }

    #[cfg(unix)]
    #[test]
    fn optional_include_with_later_rules_rejects_a_new_required_route() {
        let home = TempHome::new("route-optional-rule-order");
        let main = home.path("config.toml");
        let original =
            "[include]\nfiles = [\"base.toml\"]\n[include.optional]\nfiles = [\"optional.toml\"]\n";
        fs::write(&main, original).unwrap();
        fs::write(
            home.path("base.toml"),
            "[[window_rule]]\nmatch.app_id = \"base\"\n",
        )
        .unwrap();
        let optional = "[[window_rule]]\nmatch.app_id = \"optional\"\n";
        fs::write(home.path("optional.toml"), optional).unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut routing = Routing::default();
        routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"new\"\n").unwrap()),
        );
        let error = save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing)
            .unwrap_err();
        assert!(error.to_string().contains("later window_rule rule"));
        assert_eq!(fs::read_to_string(&main).unwrap(), original);
        assert_eq!(
            fs::read_to_string(home.path("optional.toml")).unwrap(),
            optional
        );
        assert!(!home.path("window-rules.toml").exists());
    }

    #[cfg(unix)]
    #[test]
    fn main_config_route_appends_after_optional_includes_and_rolls_back() {
        let home = TempHome::new("route-main-rule");
        let main = home.path("config.toml");
        let original = "# keep this header\n[include.optional]\nfiles = [\"noctalia.toml\"]\n\n[[window_rule]]\nmatch.app_id = \"^main$\"\n";
        fs::write(&main, original).unwrap();
        fs::write(
            home.path("noctalia.toml"),
            "[[window_rule]]\nmatch.app_id = \"^noctalia$\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let invalid = home.path("umbriel-fail");
        fake_umbriel(
            &invalid,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"bad\"}]}\\n'\nexit 0\n",
        );
        let mut routing = Routing::default();
        routing.set(&main, "window_rule", "config.toml").unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"discord\"\n").unwrap()),
        );

        assert!(
            save_with_routes(
                &ConfigModel::load(&main),
                &pending,
                &invalid,
                false,
                &routing,
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&main).unwrap(), original);

        save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).unwrap();
        let text = fs::read_to_string(&main).unwrap();
        assert!(text.contains("# keep this header"));
        assert!(!text.contains("^noctalia$"));
        assert!(text.contains("^main$"));
        assert!(text.contains("discord"));
        let merged = ConfigModel::load(&main);
        let entries = merged.rule_entries("window_rule");
        assert_eq!(
            entries
                .last()
                .and_then(|entry| {
                    entry
                        .value
                        .get("match")
                        .and_then(|match_| match_.get("app_id"))
                })
                .and_then(toml::Value::as_str),
            Some("discord")
        );
        assert_eq!(
            entries.last().map(|entry| entry.file.clone()),
            Some(fs::canonicalize(&main).unwrap())
        );
        assert!(!text.contains("window-rules.toml"));
        let _ = fs::remove_dir_all(home.path("."));
    }

    #[cfg(unix)]
    #[test]
    fn main_config_route_handles_a_pending_rule_delete_and_add() {
        let home = TempHome::new("route-main-delete");
        let main = home.path("config.toml");
        fs::write(
            &main,
            "[[window_rule]]\nmatch.app_id = \"^a$\"\n\n[[window_rule]]\nmatch.app_id = \"^b$\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let mut routing = Routing::default();
        routing.set(&main, "window_rule", "config.toml").unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_delete::window_rule[0]".to_string(),
            Some(toml::Value::Boolean(true)),
        );
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"^new$\"\n").unwrap()),
        );
        save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).unwrap();
        let text = fs::read_to_string(&main).unwrap();
        assert!(!text.contains("^a$"));
        assert!(text.contains("^b$"));
        assert!(text.contains("^new$"));
        let entries = ConfigModel::load(&main).rule_entries("window_rule");
        assert_eq!(
            entries.last().map(|entry| entry.file.clone()),
            Some(fs::canonicalize(&main).unwrap())
        );
    }

    #[cfg(unix)]
    #[test]
    fn save_writes_the_file_that_owns_an_included_key() {
        let home = TempHome::new("include");
        let main = home.path("config.toml");
        let include = home.path("appearance.toml");
        fs::write(&main, "[include]\nfiles = [\"appearance.toml\"]\n").unwrap();
        fs::write(
            &include,
            "# appearance include\n[appearance]\ncorner_radius = 8\n",
        )
        .unwrap();

        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );

        let config = ConfigModel::load(&main);
        assert_eq!(
            config.owner_for("appearance.corner_radius"),
            Some(fs::canonicalize(&include).unwrap())
        );
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );
        save_with(&config, &pending, &valid, false).unwrap();

        let main_text = fs::read_to_string(&main).unwrap();
        let include_text = fs::read_to_string(&include).unwrap();
        assert!(main_text.contains("appearance.toml"));
        assert!(include_text.contains("# appearance include"));
        assert!(include_text.contains("corner_radius = 12"));
    }

    #[cfg(unix)]
    #[test]
    fn save_writes_comments_and_rolls_back_on_validation_failure() {
        let home = TempHome::new("save");
        let config_path = home.path("config.toml");
        fs::write(
            &config_path,
            "# keep me\n[appearance]\n# radius\ncorner_radius = 8 # inline\nblur = true\n",
        )
        .unwrap();

        let valid = home.path("umbriel-ok");
        fake_umbriel(
            &valid,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let invalid = home.path("umbriel-bad");
        fake_umbriel(
            &invalid,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"nope\"}]}\\n'\nexit 1\n",
        );

        let config = ConfigModel::load(&config_path);
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );

        save_with(&config, &pending, &valid, false).unwrap();
        let text = fs::read_to_string(&config_path).unwrap();
        assert!(text.contains("# keep me"));
        assert!(text.contains("# radius"));
        assert!(text.contains("corner_radius = 12"));
        assert!(text.contains("# inline"));
        assert!(text.contains("blur = true"));

        let config = ConfigModel::load(&config_path);
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(16)),
        );
        assert!(matches!(
            save_with(&config, &pending, &invalid, false),
            Err(SaveError::Validation(_))
        ));
        let text = fs::read_to_string(&config_path).unwrap();
        assert!(text.contains("corner_radius = 12"));
    }
}
