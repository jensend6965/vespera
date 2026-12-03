use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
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
    /// Non-blocking rule-order warnings, one per routed rule that a later file
    /// can override for the same keys.
    pub notes: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("{0}")]
    Message(String),
    #[error("{}", validation_failure(.0))]
    Validation(Vec<crate::umbriel::Diagnostic>),
}

/// A malformed report blocks with an empty list, so the count is appended only
/// when there is something to count.
fn validation_failure(diagnostics: &[crate::umbriel::Diagnostic]) -> String {
    match diagnostics.len() {
        0 => "configuration validation failed".to_string(),
        count => format!("configuration validation failed with {count} error(s)"),
    }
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

    /// Clear staged edits after a save or discard while keeping preview backups
    /// that could not be restored. Those stay in the journal for the next start.
    pub fn clear_pending(&mut self) {
        self.pending.clear();
        self.history = vec![PendingMap::new()];
        self.history_index = 0;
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
///
/// A backup is removed from the session only after its restore succeeds. If a
/// restore fails, the backup stays in the session and is written to the
/// journal so the next start can retry it.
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
                // Restart-required keys stay pending until Save. A runtime
                // override cannot apply them and would contradict the badge.
                && !restart_required(key)
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    keys.sort();

    let mut first_error = None;
    for key in keys {
        let result = match session.pending().get(&key).cloned() {
            Some(Some(value)) => {
                if !session.has_preview(&key) {
                    let backup = capture_backup(binary, &key);
                    session.insert_preview(key.clone(), backup);
                }
                crate::umbriel::set(binary, &key, &crate::umbriel::to_toml_literal(&value))
            }
            Some(None) => {
                if let Some(backup) = session.previews().get(&key).cloned() {
                    restore_backup(binary, &key, &backup).inspect(|()| {
                        session.take_preview(&key);
                    })
                } else {
                    let _ = crate::umbriel::unset(binary, &key);
                    Ok(())
                }
            }
            None => {
                if let Some(backup) = session.previews().get(&key).cloned() {
                    restore_backup(binary, &key, &backup).inspect(|()| {
                        session.take_preview(&key);
                    })
                } else {
                    Ok(())
                }
            }
        };
        if let Err(error) = result
            && first_error.is_none()
        {
            first_error = Some(error);
        }
    }
    let journal_error = write_journal(session.previews()).err();
    match first_error.or(journal_error) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Put every previewed key back. Used by Discard and after a successful save.
///
/// A key is removed from the session only after its restore succeeds. Failed
/// restores stay in the session, are written back to the journal, and are
/// surfaced to the caller so the next start can retry them.
pub fn restore_all_previews(binary: &Path, session: &mut EditSession) -> Result<()> {
    let previews = session.take_all_previews();
    let mut first_error = None;
    let mut failed = HashMap::new();
    for (path, backup) in previews {
        if let Err(error) = restore_backup(binary, &path, &backup) {
            if first_error.is_none() {
                first_error = Some(error);
            }
            failed.insert(path, backup);
        }
    }
    for (path, backup) in failed {
        session.insert_preview(path, backup);
    }
    let journal_error = write_journal(session.previews()).err();
    match first_error.or(journal_error) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// A crash or forced kill must not leave the compositor in a preview state.
/// The journal records the overrides needed to put the running session back.
pub fn recover_journal(binary: &Path) -> Result<usize> {
    let path = journal_path()?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => {
            return Err(error).with_context(|| {
                format!(
                    "could not read the preview journal at {}; the journal is kept and recovery will retry on the next start",
                    path.display()
                )
            });
        }
    };
    let previews: HashMap<String, PreviewBackup> = serde_json::from_str(&text).unwrap_or_default();
    let total = previews.len();
    let mut first_error = None;
    let mut failed = HashMap::new();
    for (key, backup) in previews {
        if let Err(error) = restore_backup(binary, &key, &backup) {
            if first_error.is_none() {
                first_error = Some(error);
            }
            failed.insert(key, backup);
        }
    }
    let journal_error = write_journal(&failed).err();
    let restored = total - failed.len();
    match first_error.or(journal_error) {
        Some(error) => Err(error).with_context(|| {
            format!(
                "could not restore preview overrides recorded in {}; the journal is kept and recovery will retry on the next start",
                path.display()
            )
        }),
        None => Ok(restored),
    }
}

fn write_journal(previews: &HashMap<String, PreviewBackup>) -> Result<()> {
    let path = journal_path()?;
    if previews.is_empty() {
        return clear_journal();
    }
    let text = serde_json::to_vec_pretty(previews)?;
    write_private_atomic(&path, &text)
}

fn clear_journal() -> Result<()> {
    let path = journal_path()?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn journal_path() -> Result<PathBuf> {
    Ok(ensure_state_dir()?.join("preview-journal.json"))
}

/// One validation policy for every write path: diagnostics that block a write,
/// or `None` when the report may be saved.
///
/// Umbriel sets `valid: false` whenever any diagnostic exists, warnings
/// included, so `valid` alone would refuse a warning-only report such as a
/// missing optional include. Only the literal `"warning"` severity is
/// tolerated: `"error"`, `"fatal"`, an empty severity, and unknown values all
/// block. A refused report with no diagnostics is malformed and blocks with an
/// empty list, which keeps the previous safety behaviour.
pub fn blocking_diagnostics(
    report: &crate::umbriel::ValidateReport,
) -> Option<Vec<crate::umbriel::Diagnostic>> {
    let blocking: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity != "warning")
        .cloned()
        .collect();
    if !blocking.is_empty() {
        Some(blocking)
    } else if !report.valid && report.diagnostics.is_empty() {
        Some(Vec::new())
    } else {
        None
    }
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
    let original_text = String::from_utf8(original.clone())
        .map_err(|_| SaveError::Message(format!("{} is not valid UTF-8", target.display())))?;
    if original_text == content {
        return Ok(SaveOutcome {
            warnings: 0,
            written: Vec::new(),
            notes: Vec::new(),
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

    let existed = target.exists();
    let mode = fs::metadata(&target)
        .ok()
        .map(|metadata| metadata.permissions().mode());
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    let tmp = target.with_file_name(format!(
        ".{file_name}.vespera-raw-{}.tmp",
        std::process::id()
    ));
    if let Err(error) = fs::write(&tmp, content.as_bytes()) {
        let _ = fs::remove_file(&tmp);
        return Err(SaveError::Message(format!(
            "Could not write {}: {error}",
            tmp.display()
        )));
    }
    if let Some(mode) = mode {
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(mode));
    }

    let root = canonical_target(config.root.clone());
    // A raw edit of the main config can be validated in place before publish:
    // the temp file lives beside the real config, so relative includes resolve.
    if target == root {
        match crate::umbriel::validate(binary, Some(&tmp)) {
            Ok(report) => {
                let blocking = blocking_diagnostics(&report).map(|diagnostics| {
                    diagnostics
                        .into_iter()
                        .map(|mut diagnostic| {
                            retarget_diagnostic(&mut diagnostic, &tmp, &target);
                            diagnostic
                        })
                        .collect::<Vec<_>>()
                });
                if let Some(errors) = blocking {
                    let _ = fs::remove_file(&tmp);
                    return Err(SaveError::Validation(errors));
                }
            }
            Err(error) => {
                let _ = fs::remove_file(&tmp);
                return Err(SaveError::Message(format!(
                    "Could not validate the staged configuration: {error}"
                )));
            }
        }
    }

    if backups {
        let backup_dir = match backup_root_result() {
            Ok(directory) => directory,
            Err(error) => {
                let _ = fs::remove_file(&tmp);
                return Err(SaveError::Message(format!(
                    "Could not create a backup directory; {} was not written: {error}",
                    target.display()
                )));
            }
        };
        if let Err(error) =
            write_private_file(&backup_dir.join(format!("raw-{file_name}")), &original)
        {
            let _ = fs::remove_file(&tmp);
            return Err(SaveError::Message(format!(
                "Could not back up {} before saving; it was not written: {error}",
                target.display()
            )));
        }
    }

    let transaction = match begin_transaction(
        &root,
        vec![TransactionEntry {
            target: target.clone(),
            existed,
            mode,
            original: original.clone(),
            published: Some(content.as_bytes().to_vec()),
        }],
    ) {
        Ok(path) => path,
        Err(error) => {
            let _ = fs::remove_file(&tmp);
            return Err(SaveError::Message(format!(
                "Could not record the save transaction; {} was not written: {error}",
                target.display()
            )));
        }
    };

    if let Err(error) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        finish_transaction(&transaction);
        return Err(SaveError::Message(format!(
            "Could not replace {}: {error}",
            target.display()
        )));
    }

    let rollback = |error: SaveError| -> SaveError {
        match rollback_file(&target, &original, existed, mode) {
            Ok(()) => {
                finish_transaction(&transaction);
                error
            }
            Err(rollback) => SaveError::Message(format!(
                "{error}; rollback also failed: {rollback}. Restart Vespera to recover the original file."
            )),
        }
    };

    let report = match crate::umbriel::validate(binary, Some(&config.root)) {
        Ok(report) => report,
        Err(error) => {
            let error =
                SaveError::Message(format!("Could not validate the configuration: {error}"));
            return Err(rollback(error));
        }
    };
    if let Some(errors) = blocking_diagnostics(&report) {
        return Err(rollback(SaveError::Validation(errors)));
    }
    finish_transaction(&transaction);
    let warnings = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == "warning")
        .count();
    Ok(SaveOutcome {
        warnings,
        written: vec![target],
        notes: Vec::new(),
    })
}

/// The comment-only starter file Vespera offers on first run.
///
/// Umbriel uses built-in defaults for anything unset, so seeding values would
/// change behavior the user did not ask for. These are the only bytes written.
pub const NEW_CONFIG_TEXT: &str = "# Vespera created this file. Umbriel uses built-in defaults for anything unset.\n# Comments and formatting are preserved when Vespera edits values.\n";

#[derive(Debug)]
pub struct CreateOutcome {
    /// Messages of warning-severity diagnostics. Warnings never block creation.
    pub warnings: Vec<String>,
}

/// Create the comment-only starter file after validating it with Umbriel.
pub fn create_config(binary: &Path, target: &Path) -> Result<CreateOutcome, SaveError> {
    create_config_from_bytes(binary, target, NEW_CONFIG_TEXT.as_bytes())
}

/// Create a new user config from `bytes` after validating it with Umbriel.
///
/// The target must be absent and user-owned. The candidate is written to a
/// same-directory temp file, validated, then linked into place so no partial
/// file is ever visible. Only blocking diagnostics (see
/// [`blocking_diagnostics`]) refuse it; warnings are returned in
/// `CreateOutcome` and reported after the file exists. `hard_link`
/// refuses an existing destination atomically,
/// so a file that appears during validation is never overwritten. Every failure
/// removes the temp file and leaves the target untouched. `bytes` are written
/// verbatim, so a copied config keeps its comments and formatting.
pub fn create_config_from_bytes(
    binary: &Path,
    target: &Path,
    bytes: &[u8],
) -> Result<CreateOutcome, SaveError> {
    let target = canonical_target(target.to_path_buf());
    if !config::is_user_config_path(&config::resolve_missing_path(&target)) {
        return Err(SaveError::Message(format!(
            "Refusing to create a configuration outside your user config: {}.",
            target.display()
        )));
    }
    if fs::symlink_metadata(&target).is_ok() {
        return Err(existing_target_error(&target));
    }

    let parent = target.parent().ok_or_else(|| {
        SaveError::Message(format!(
            "Could not determine the folder for {}.",
            target.display()
        ))
    })?;
    if let Err(error) = fs::create_dir_all(parent) {
        return Err(SaveError::Message(format!(
            "Could not create {}: {error}",
            parent.display()
        )));
    }

    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let tmp = target.with_file_name(format!(
        ".{file_name}.vespera-create-{}-{unique}.tmp",
        std::process::id()
    ));
    // `create_new` refuses a pre-existing temp path, so a stale file or symlink
    // is never truncated or followed, and only a file this call created is
    // removed on failure.
    let mut candidate = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
    {
        Ok(file) => file,
        Err(error) => {
            return Err(SaveError::Message(format!(
                "Could not write {}: {error}",
                tmp.display()
            )));
        }
    };
    let written = {
        use std::io::Write as _;
        candidate.write_all(bytes)
    };
    if let Err(error) = written {
        drop(candidate);
        let _ = fs::remove_file(&tmp);
        return Err(SaveError::Message(format!(
            "Could not write {}: {error}",
            tmp.display()
        )));
    }
    // `File::set_permissions` chmods the open handle, so the mode cannot be
    // redirected through a path swapped in after creation.
    if let Err(error) = candidate.set_permissions(fs::Permissions::from_mode(0o644)) {
        drop(candidate);
        let _ = fs::remove_file(&tmp);
        return Err(SaveError::Message(format!(
            "Could not set permissions on {}: {error}",
            tmp.display()
        )));
    }
    drop(candidate);

    let report = match crate::umbriel::validate(binary, Some(&tmp)) {
        Ok(report) => report,
        Err(error) => {
            let _ = fs::remove_file(&tmp);
            return Err(SaveError::Message(format!(
                "Could not validate the new configuration: {error}"
            )));
        }
    };
    let blocking = blocking_diagnostics(&report).map(|diagnostics| {
        diagnostics
            .into_iter()
            .map(|mut diagnostic| {
                retarget_diagnostic(&mut diagnostic, &tmp, &target);
                diagnostic
            })
            .collect::<Vec<_>>()
    });
    if let Some(errors) = blocking {
        let _ = fs::remove_file(&tmp);
        return Err(SaveError::Validation(errors));
    }

    // The check below gives a clean message; `install_new_file` is the real
    // guard because it refuses a destination that appeared after the check.
    if fs::symlink_metadata(&target).is_ok() {
        let _ = fs::remove_file(&tmp);
        return Err(existing_target_error(&target));
    }
    if let Err(error) = install_new_file(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(existing_target_error(&target));
        }
        return Err(SaveError::Message(format!(
            "Could not create {}: {error}",
            target.display()
        )));
    }
    let _ = fs::remove_file(&tmp);

    let warnings = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == "warning")
        .map(|diagnostic| diagnostic.message.clone())
        .collect();
    Ok(CreateOutcome { warnings })
}

fn existing_target_error(target: &Path) -> SaveError {
    SaveError::Message(format!(
        "{} already exists. Vespera will not overwrite it.",
        target.display()
    ))
}

/// Publish a fully written candidate without ever replacing an existing path.
///
/// `rename` silently replaces the destination, which leaves a check-then-rename
/// race. A hard link fails atomically with `AlreadyExists` instead, and the
/// temp file lives in the target directory so both names share a filesystem.
///
/// Hard links are unavailable on some filesystems (FAT/exFAT, some FUSE and
/// network mounts). In that case copy through a `create_new` handle, which keeps
/// the same atomic no-clobber guarantee: the destination either appears complete
/// or not at all.
fn install_new_file(tmp: &Path, target: &Path) -> std::io::Result<()> {
    install_new_file_using(tmp, target, |tmp, target| fs::hard_link(tmp, target))
}

fn install_new_file_using(
    tmp: &Path,
    target: &Path,
    link: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    match link(tmp, target) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(error),
        Err(_) => copy_new_file(tmp, target),
    }
}

fn copy_new_file(tmp: &Path, target: &Path) -> std::io::Result<()> {
    let bytes = fs::read(tmp)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(target)?;
    let written = file
        .write_all(&bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| file.set_permissions(fs::Permissions::from_mode(0o644)));
    if let Err(error) = written {
        drop(file);
        let _ = fs::remove_file(target);
        return Err(error);
    }
    Ok(())
}

/// Point a diagnostic that names the validation temp file at the real target.
///
/// The temp file is removed before the message is shown, so naming it would
/// send the user to a path that no longer exists.
fn retarget_diagnostic(diagnostic: &mut crate::umbriel::Diagnostic, from: &Path, to: &Path) {
    let Some(file) = diagnostic.file.as_deref() else {
        return;
    };
    let from_text = from.to_string_lossy();
    let from_canonical = fs::canonicalize(from).ok();
    let matches = file == from_text.as_ref()
        || from_canonical
            .as_deref()
            .is_some_and(|canonical| Path::new(file) == canonical);
    if matches {
        diagnostic.file = Some(to.display().to_string());
    }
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

/// The first file that would define `kind` rules after `target` in merge order
/// once a new rule is routed there. `None` means the new rule would land last,
/// where no later file can override it for the same keys.
///
/// A target that is already loaded keeps its place. A declared include keeps
/// its declared position even when the file is still missing. An undeclared
/// target is appended to `[include].files`, so it loads after every required
/// include but before every optional include and the main file.
pub(crate) fn later_rule_file(config: &ConfigModel, kind: &str, target: &Path) -> Option<PathBuf> {
    let entries = config.rule_entries(kind);
    if entries.is_empty() {
        return None;
    }
    let target = config::resolve_missing_path(target);
    let mut order = merge_order_for(config, None);
    if !order.contains(&target) {
        // An undeclared target is appended to `[include].files`, after every
        // required include and before every optional include and the main file.
        order = merge_order_for(config, Some(&target));
    }
    let target_position = order.iter().position(|file| *file == target)?;
    entries
        .into_iter()
        .filter_map(|entry| {
            let file = config::resolve_missing_path(&entry.file);
            let position = order.iter().position(|loaded| *loaded == file)?;
            (position > target_position).then_some((position, entry.file))
        })
        .min_by_key(|(position, _)| *position)
        .map(|(_, file)| file)
}

/// The merge order Umbriel uses: a file's required includes, then its optional
/// includes, then the file itself. Missing declared includes keep their place:
/// the routed destination is written before the merged view is read again.
fn merge_order_for(config: &ConfigModel, extra_required: Option<&Path>) -> Vec<PathBuf> {
    let mut order = Vec::new();
    let mut visited = HashSet::new();
    collect_merge_order(&config.root, extra_required, true, &mut order, &mut visited);
    order
}

fn collect_merge_order(
    path: &Path,
    extra_required: Option<&Path>,
    root: bool,
    order: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
) {
    let canonical = config::resolve_missing_path(path);
    if !visited.insert(canonical.clone()) {
        return;
    }
    let include = fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str::<toml::Value>(&text).ok())
        .and_then(|value| {
            value
                .get("include")
                .and_then(toml::Value::as_table)
                .cloned()
        });
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    if let Some(include) = include {
        if let Some(files) = include.get("files").and_then(toml::Value::as_array) {
            for raw in files.iter().filter_map(toml::Value::as_str) {
                let target = config::expand_path(raw, base);
                collect_merge_order(&target, None, false, order, visited);
            }
        }
        if root && let Some(extra) = extra_required {
            let extra = config::resolve_missing_path(extra);
            if visited.insert(extra.clone()) {
                order.push(extra);
            }
        }
        if let Some(files) = include
            .get("optional")
            .and_then(toml::Value::as_table)
            .and_then(|table| table.get("files"))
            .and_then(toml::Value::as_array)
        {
            for raw in files.iter().filter_map(toml::Value::as_str) {
                let target = config::expand_path(raw, base);
                collect_merge_order(&target, None, false, order, visited);
            }
        }
    } else if root && let Some(extra) = extra_required {
        let extra = config::resolve_missing_path(extra);
        if visited.insert(extra.clone()) {
            order.push(extra);
        }
    }
    order.push(canonical);
}

fn rule_order_note(config: &ConfigModel, kind: &str, target: &Path, later: &Path) -> String {
    format!(
        "Added the new {kind} rule to {}; later rules in {} can override it for the same keys.",
        route_file_label(config, target),
        route_file_label(config, later)
    )
}

fn route_file_label(config: &ConfigModel, path: &Path) -> String {
    let base = config
        .root
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let base = fs::canonicalize(base).unwrap_or_else(|_| base.to_path_buf());
    path.strip_prefix(&base)
        .map(|relative| relative.display().to_string())
        .unwrap_or_else(|_| path.display().to_string())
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
            notes: Vec::new(),
        });
    }

    let mut groups: BTreeMap<PathBuf, Vec<DocEdit>> = BTreeMap::new();
    let mut notes = Vec::new();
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
            if !config::is_user_config_path(&target) {
                return Err(SaveError::Message(format!(
                    "Refusing to edit packaged configuration at {}.",
                    target.display()
                )));
            }
            if routing.get(kind).is_some()
                && let Some(later) = later_rule_file(config, kind, &target)
            {
                notes.push(rule_order_note(config, kind, &target, &later));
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
            let mode = fs::metadata(&target)
                .ok()
                .map(|metadata| metadata.permissions().mode());
            if let Some(mode) = mode {
                let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(mode));
            }

            changes.push(FileChange {
                target,
                tmp,
                original,
                published: candidate.into_bytes(),
                existed,
                mode,
            });
        }
        Ok(())
    })();
    if let Err(error) = staged {
        cleanup_staged(&changes);
        return Err(error);
    }

    if changes.is_empty() {
        return Ok(SaveOutcome {
            warnings: 0,
            written: Vec::new(),
            notes: Vec::new(),
        });
    }
    let root = canonical_target(config.root.clone());
    changes.sort_by_key(|change| change.target == root);

    // Validate the staged main config before publishing when it is the only
    // changed file. The temp file lives in the same directory, so relative
    // includes still resolve. Multi-file saves cannot be fully validated until
    // every candidate is in place; those rely on the transaction marker and
    // post-publish validation instead.
    let root_change = changes.iter().find(|change| change.target == root);
    if let Some(root_change) = root_change
        && changes.len() == 1
    {
        match crate::umbriel::validate(binary, Some(&root_change.tmp)) {
            Ok(report) => {
                let blocking = blocking_diagnostics(&report).map(|diagnostics| {
                    diagnostics
                        .into_iter()
                        .map(|mut diagnostic| {
                            retarget_diagnostic(
                                &mut diagnostic,
                                &root_change.tmp,
                                &root_change.target,
                            );
                            diagnostic
                        })
                        .collect::<Vec<_>>()
                });
                if let Some(errors) = blocking {
                    cleanup_staged(&changes);
                    return Err(SaveError::Validation(errors));
                }
            }
            Err(error) => {
                cleanup_staged(&changes);
                return Err(SaveError::Message(format!(
                    "Could not validate the staged configuration: {error}"
                )));
            }
        }
    }

    if backups {
        let backup_dir = match backup_root_result() {
            Ok(directory) => directory,
            Err(error) => {
                cleanup_staged(&changes);
                return Err(SaveError::Message(format!(
                    "Could not create a backup directory; no files were written: {error}"
                )));
            }
        };
        for (index, change) in changes.iter().enumerate() {
            let name = backup_file_name(index, &change.target);
            if let Err(error) = write_private_file(&backup_dir.join(name), &change.original) {
                cleanup_staged(&changes);
                return Err(SaveError::Message(format!(
                    "Could not back up {} before saving; no files were written: {error}",
                    change.target.display()
                )));
            }
        }
    }

    let transaction = match begin_transaction(
        &root,
        changes.iter().map(FileChange::transaction_entry).collect(),
    ) {
        Ok(path) => path,
        Err(error) => {
            cleanup_staged(&changes);
            return Err(SaveError::Message(format!(
                "Could not record the save transaction; no files were written: {error}"
            )));
        }
    };

    let mut committed: Vec<usize> = Vec::new();
    for (index, change) in changes.iter().enumerate() {
        if let Some(parent) = change.target.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(error) = fs::rename(&change.tmp, &change.target) {
            let error = SaveError::Message(format!(
                "Could not replace {}: {error}",
                change.target.display()
            ));
            return Err(rollback_save(&changes, &committed, &transaction, error));
        }
        committed.push(index);
    }

    let report = match crate::umbriel::validate(binary, Some(&config.root)) {
        Ok(report) => report,
        Err(error) => {
            let error =
                SaveError::Message(format!("Could not validate the configuration: {error}"));
            return Err(rollback_save(&changes, &committed, &transaction, error));
        }
    };

    if let Some(errors) = blocking_diagnostics(&report) {
        return Err(rollback_save(
            &changes,
            &committed,
            &transaction,
            SaveError::Validation(errors),
        ));
    }

    if !routed_rules.is_empty() {
        let merged = ConfigModel::load(&config.root);
        for (kind, target) in routed_rules {
            let entries = merged.rule_entries(&kind);
            if !entries.iter().any(|entry| entry.file == target) {
                let error = SaveError::Message(format!(
                    "The new {kind} rule in {} would be cleared by include order. Move the clearing rule list or choose a later file.",
                    target.display()
                ));
                return Err(rollback_save(&changes, &committed, &transaction, error));
            }
        }
    }

    finish_transaction(&transaction);
    let warnings = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == "warning")
        .count();
    Ok(SaveOutcome {
        warnings,
        written: changes.into_iter().map(|change| change.target).collect(),
        notes,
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
    if let Some(existing) = table.get_mut(chord) {
        if let Some(existing_table) = existing.as_table_mut() {
            let old_keys: Vec<String> = existing_table
                .iter()
                .map(|(key, _)| key.to_string())
                .collect();
            for (key, value) in values {
                config::set_table_value(existing_table, key, Some(value))?;
            }
            for key in old_keys {
                if !values.contains_key(&key) {
                    existing_table.remove(&key);
                }
            }
            return Ok(());
        }
        if let Some(inline) = existing
            .as_value_mut()
            .and_then(toml_edit::Value::as_inline_table_mut)
        {
            update_inline_table(inline, values)?;
            return Ok(());
        }
        // A scalar binding becomes a table. Carry the original value decor so
        // a trailing comment and surrounding whitespace stay put.
        let decor = existing.as_value().map(|value| value.decor().clone());
        let mut value = config::value_from_toml(&toml::Value::Table(values.clone()));
        if let Some(decor) = decor {
            *value.decor_mut() = decor;
        }
        *existing = toml_edit::Item::Value(value);
        return Ok(());
    }

    table.insert(
        chord,
        toml_edit::Item::Table(config::table_from_toml(values)),
    );
    Ok(())
}

fn update_inline_table(
    table: &mut toml_edit::InlineTable,
    values: &toml::Table,
) -> anyhow::Result<()> {
    let old_keys: Vec<String> = table.iter().map(|(key, _)| key.to_string()).collect();
    for (key, value) in values {
        let mut new_value = config::value_from_toml(value);
        if let Some(existing) = table.get(key) {
            *new_value.decor_mut() = existing.decor().clone();
        }
        table.insert(key, new_value);
    }
    for key in old_keys {
        if !values.contains_key(&key) {
            table.remove(&key);
        }
    }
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
    published: Vec<u8>,
    existed: bool,
    mode: Option<u32>,
}

fn cleanup_staged(changes: &[FileChange]) {
    for change in changes {
        let _ = fs::remove_file(&change.tmp);
    }
}

/// Restore every committed target from its exact original bytes. Each restore
/// goes through a same-directory temp file and `rename`, so a crash during
/// rollback cannot leave a half-written config.
fn rollback_changes(changes: &[FileChange], committed: &[usize]) -> Result<()> {
    let mut first_error = None;
    for index in committed {
        let change = &changes[*index];
        let result = if change.existed {
            atomic_replace_bytes(&change.target, &change.original, change.mode)
        } else {
            match fs::remove_file(&change.target) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error.into()),
            }
        };
        if let Err(error) = result
            && first_error.is_none()
        {
            first_error = Some(error);
        }
    }
    cleanup_staged(changes);
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn backup_file_name(index: usize, target: &Path) -> String {
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    format!("{index:02}-{}-{file_name}", path_fingerprint(target))
}

/// A short stable fingerprint of the full target path. Two files with the same
/// basename get distinct backup names even outside the per-save index.
fn path_fingerprint(path: &Path) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in path.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

impl FileChange {
    fn transaction_entry(&self) -> TransactionEntry {
        TransactionEntry {
            target: self.target.clone(),
            existed: self.existed,
            mode: self.mode,
            original: self.original.clone(),
            published: Some(self.published.clone()),
        }
    }
}

fn rollback_save(
    changes: &[FileChange],
    committed: &[usize],
    transaction: &Path,
    error: SaveError,
) -> SaveError {
    match rollback_changes(changes, committed) {
        Ok(()) => {
            finish_transaction(transaction);
            error
        }
        Err(rollback) => SaveError::Message(format!(
            "{error}; rollback also failed: {rollback}. Restart Vespera to recover the original files."
        )),
    }
}

pub(crate) fn state_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
}

/// Refuse a state path that is a symlink. Opening or chmodding through it could
/// redirect private config bytes outside the state directory.
fn reject_symlink(path: &Path, action: &str) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            anyhow::bail!(
                "Refusing to {action} {} because it is a symlink.",
                path.display()
            );
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("Could not inspect {}", path.display())),
    }
}

/// Resolve `$XDG_STATE_HOME/vespera`, creating it (and any missing parents)
/// with mode 0700. Existing state directories are tightened to 0700 as well;
/// the user's config files are never touched. A symlinked state directory is
/// refused instead of chmodding through the link.
pub(crate) fn ensure_state_dir() -> Result<PathBuf> {
    let state = state_dir().context("Could not resolve the Vespera state directory.")?;
    let directory = state.join("vespera");
    reject_symlink(&directory, "use the state directory")?;
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder
        .create(&directory)
        .with_context(|| format!("Could not create {}", directory.display()))?;
    reject_symlink(&directory, "use the state directory")?;
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
        .with_context(|| format!("Could not restrict permissions on {}", directory.display()))?;
    Ok(directory)
}

/// Create a private file and verify the bytes landed. Used for state files
/// (journals, backups, transaction markers), which contain config values.
pub(crate) fn write_private_file(path: &Path, bytes: &[u8]) -> Result<()> {
    reject_symlink(path, "write")?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("Could not create {}", path.display()))?;
    // `set_permissions` changes the open handle, so a pre-existing file or a
    // path swapped in after creation cannot keep a wider mode.
    file.set_permissions(fs::Permissions::from_mode(0o600))
        .with_context(|| format!("Could not restrict permissions on {}", path.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .with_context(|| format!("Could not write {}", path.display()))?;
    drop(file);
    let written = fs::read(path).with_context(|| format!("Could not verify {}", path.display()))?;
    if written != bytes {
        anyhow::bail!("Could not verify the contents of {}", path.display());
    }
    Ok(())
}

/// Atomically publish a private state file through a same-directory temp file.
pub(crate) fn write_private_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    if let Err(error) = write_private_file(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("Could not replace {}", path.display()));
    }
    if let Some(parent) = path.parent() {
        sync_directory(parent);
    }
    Ok(())
}

/// Best-effort directory fsync so a rename survives a power loss.
fn sync_directory(path: &Path) {
    if let Ok(directory) = fs::File::open(path) {
        let _ = directory.sync_all();
    }
}

pub(crate) fn backup_root_result() -> Result<PathBuf> {
    let state = ensure_state_dir()?;
    let parent = state.join("backups");
    reject_symlink(&parent, "use the backup directory")?;
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder
        .create(&parent)
        .with_context(|| format!("Could not create {}", parent.display()))?;
    reject_symlink(&parent, "use the backup directory")?;
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700))
        .with_context(|| format!("Could not restrict permissions on {}", parent.display()))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    for suffix in 0..10 {
        let directory = parent.join(format!("{stamp}-{suffix}"));
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        if builder.create(&directory).is_ok() {
            return Ok(directory);
        }
    }
    anyhow::bail!(
        "Could not create a backup directory under {}.",
        parent.display()
    )
}

pub(crate) fn backup_root() -> Option<PathBuf> {
    backup_root_result().ok()
}

/// On-disk marker for an in-progress multi-file save. It carries the exact
/// original bytes and mode for every target plus the bytes Vespera published,
/// so the next start can tell a complete publish from a post-crash hand edit.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct SaveTransaction {
    version: u32,
    root: PathBuf,
    entries: Vec<TransactionEntry>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct TransactionEntry {
    target: PathBuf,
    existed: bool,
    mode: Option<u32>,
    original: Vec<u8>,
    /// Absent in markers written by older builds. Such a marker never restores
    /// a target it cannot prove Vespera published.
    #[serde(default)]
    published: Option<Vec<u8>>,
}

/// What startup recovery did, so the UI can report it without blocking.
#[derive(Debug, Default)]
pub struct SaveRecovery {
    /// Files atomically restored to the marker's original bytes.
    pub restored: usize,
    /// Files changed after the crash by something other than Vespera's publish.
    /// They are left untouched and the marker is kept.
    pub conflicts: Vec<PathBuf>,
    /// Set when an unreadable marker was moved aside so saving works again.
    pub corrupt_marker: Option<PathBuf>,
}

enum LoadedTransaction {
    Missing,
    Corrupt(PathBuf),
    Ready(SaveTransaction),
}

fn transaction_path() -> Result<PathBuf> {
    Ok(ensure_state_dir()?.join("save-transaction.json"))
}

/// Read the marker, moving an unreadable one aside so it can never block saves
/// forever. A readable marker stays authoritative until recovery completes.
fn load_transaction(path: &Path) -> Result<LoadedTransaction> {
    let text = match fs::read(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(LoadedTransaction::Missing);
        }
        Err(error) => {
            return Err(error).with_context(|| {
                format!(
                    "could not read the interrupted save marker at {}",
                    path.display()
                )
            });
        }
    };
    match serde_json::from_slice(&text) {
        Ok(transaction) => Ok(LoadedTransaction::Ready(transaction)),
        Err(error) => {
            let corrupt = path.with_file_name("save-transaction.corrupt.json");
            fs::rename(path, &corrupt).with_context(|| {
                format!(
                    "could not move the unreadable save marker {} to {}",
                    path.display(),
                    corrupt.display()
                )
            })?;
            tracing::warn!(
                %error,
                path = %path.display(),
                moved_to = %corrupt.display(),
                "unreadable save transaction marker moved aside"
            );
            Ok(LoadedTransaction::Corrupt(corrupt))
        }
    }
}

fn begin_transaction(root: &Path, entries: Vec<TransactionEntry>) -> Result<PathBuf> {
    let directory = ensure_state_dir()?;
    let path = directory.join("save-transaction.json");
    match load_transaction(&path)? {
        LoadedTransaction::Missing | LoadedTransaction::Corrupt(_) => {}
        LoadedTransaction::Ready(_) => {
            anyhow::bail!(
                "An interrupted save is still pending recovery. Restart Vespera and try again."
            );
        }
    }
    let transaction = SaveTransaction {
        version: 1,
        root: root.to_path_buf(),
        entries,
    };
    let text = serde_json::to_vec_pretty(&transaction)?;
    write_private_atomic(&path, &text)?;
    Ok(path)
}

fn finish_transaction(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "could not remove save transaction marker");
        }
    }
}

/// Recover a save interrupted by a crash or forced kill.
///
/// A merged configuration without blocking diagnostics means the save
/// completed: the marker is dropped, including a save that only warns. When
/// validation ran and blocked, each target is restored only if its current
/// bytes are exactly what Vespera published; a target still holding its
/// original is left alone, and anything else is a conflict that is left
/// untouched. When validation cannot run, the marker is kept for the next
/// start.
pub fn recover_save_transaction(binary: &Path) -> Result<SaveRecovery> {
    let path = transaction_path()?;
    let transaction = match load_transaction(&path)? {
        LoadedTransaction::Missing => return Ok(SaveRecovery::default()),
        LoadedTransaction::Corrupt(corrupt) => {
            return Ok(SaveRecovery {
                corrupt_marker: Some(corrupt),
                ..SaveRecovery::default()
            });
        }
        LoadedTransaction::Ready(transaction) => transaction,
    };
    let report = crate::umbriel::validate(binary, Some(&transaction.root)).map_err(|error| {
        error.context(format!(
            "could not validate the interrupted save from the marker at {}",
            path.display()
        ))
    })?;
    let blocking = blocking_diagnostics(&report);
    if blocking.is_none() {
        finish_transaction(&path);
        return Ok(SaveRecovery::default());
    }
    let mut recovery = SaveRecovery::default();
    for entry in &transaction.entries {
        let current = match fs::read(&entry.target) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                tracing::warn!(
                    %error,
                    path = %entry.target.display(),
                    "could not read a target during save recovery; leaving it untouched"
                );
                recovery.conflicts.push(entry.target.clone());
                continue;
            }
        };
        let matches_original = if entry.existed {
            current.as_deref() == Some(entry.original.as_slice())
        } else {
            current.is_none()
        };
        if matches_original {
            continue;
        }
        let matches_published = entry
            .published
            .as_deref()
            .is_some_and(|published| current.as_deref() == Some(published));
        if !matches_published {
            recovery.conflicts.push(entry.target.clone());
            continue;
        }
        if entry.existed {
            atomic_replace_bytes(&entry.target, &entry.original, entry.mode)
                .with_context(|| format!("could not restore {}", entry.target.display()))?;
        } else {
            match fs::remove_file(&entry.target) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("could not remove {}", entry.target.display()));
                }
            }
        }
        recovery.restored += 1;
    }
    if recovery.conflicts.is_empty() {
        finish_transaction(&path);
    }
    Ok(recovery)
}

/// Replace a config file with the given bytes through a same-directory temp
/// file, preserving or setting the mode. Unlike `fs::write`, a crash cannot
/// leave a half-written target.
pub(crate) fn atomic_replace_bytes(path: &Path, bytes: &[u8], mode: Option<u32>) -> Result<()> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let tmp = path.with_file_name(format!(
        ".{name}.vespera-restore-{}-{unique}.tmp",
        std::process::id()
    ));
    let mut builder = fs::OpenOptions::new();
    builder
        .write(true)
        .create_new(true)
        .mode(mode.unwrap_or(0o600));
    let mut file = match builder.open(&tmp) {
        Ok(file) => file,
        Err(error) => {
            return Err(error).with_context(|| format!("could not write {}", tmp.display()));
        }
    };
    if let Err(error) = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            mode.map_or(Ok(()), |mode| {
                file.set_permissions(fs::Permissions::from_mode(mode))
            })
        })
    {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("could not write {}", tmp.display()));
    }
    drop(file);
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("could not replace {}", path.display()));
    }
    if let Some(parent) = path.parent() {
        sync_directory(parent);
    }
    Ok(())
}

fn rollback_file(target: &Path, original: &[u8], existed: bool, mode: Option<u32>) -> Result<()> {
    if existed {
        atomic_replace_bytes(target, original, mode)
    } else {
        match fs::remove_file(target) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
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
        for key in [
            "general.autostart",
            "general.xwayland",
            "general.xwayland_native_resolution",
            "general.xwayland_xsettings",
            "drm.ignored_devices",
            "drm.some_future_device_list",
        ] {
            assert!(restart_required(key), "{key} must require a restart");
        }
        for key in [
            "appearance.corner_radius",
            "general.mod_key",
            "input.repeat_rate",
        ] {
            assert!(!restart_required(key), "{key} must not require a restart");
        }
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
    fn valid_umbriel(path: &Path) {
        fake_umbriel(
            path,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
    }

    #[cfg(unix)]
    fn create_temp_names(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
                    .filter(|name| name.contains(".vespera-create-"))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[cfg(unix)]
    #[test]
    fn create_config_writes_the_comment_only_starter_file() {
        use std::os::unix::fs::PermissionsExt;

        let home = TempHome::new("create-config");
        let binary = home.path("umbriel");
        valid_umbriel(&binary);
        let target = home.path("config.toml");

        create_config(&binary, &target).unwrap();

        assert_eq!(fs::read_to_string(&target).unwrap(), NEW_CONFIG_TEXT);
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644);
        assert!(create_temp_names(home.root()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn create_config_creates_a_missing_parent_directory() {
        let home = TempHome::new("create-config-parent");
        let binary = home.path("umbriel");
        valid_umbriel(&binary);
        let target = home.path("nested/deeper/umbriel/config.toml");
        assert!(!target.parent().unwrap().exists());

        create_config(&binary, &target).unwrap();

        assert!(target.is_file());
        assert!(target.parent().unwrap().is_dir());
        assert_eq!(fs::read_to_string(&target).unwrap(), NEW_CONFIG_TEXT);
    }

    #[cfg(unix)]
    #[test]
    fn create_config_refuses_an_existing_target_and_keeps_it() {
        let home = TempHome::new("create-config-existing");
        let binary = home.path("umbriel");
        valid_umbriel(&binary);
        let target = home.path("config.toml");
        fs::write(&target, "corner_radius = 8\n").unwrap();

        let error = create_config(&binary, &target).unwrap_err();

        match error {
            SaveError::Message(message) => {
                assert!(message.contains("already exists"), "{message}")
            }
            other => panic!("unexpected error: {other}"),
        }
        assert_eq!(fs::read_to_string(&target).unwrap(), "corner_radius = 8\n");
        assert!(create_temp_names(home.root()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn create_config_validation_failure_leaves_nothing_behind() {
        let home = TempHome::new("create-config-invalid");
        let binary = home.path("umbriel");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"bad option\",\"file\":\"%s\",\"line\":1,\"column\":2}]}\\n' \"$4\"\nexit 0\n",
        );
        let target = home.path("nested/umbriel/config.toml");

        let error = create_config(&binary, &target).unwrap_err();

        match error {
            SaveError::Validation(diagnostics) => {
                assert_eq!(diagnostics.len(), 1);
                assert_eq!(diagnostics[0].message, "bad option");
                // The temp file is gone; diagnostics must name the real target.
                let target_text = target.display().to_string();
                assert_eq!(diagnostics[0].file.as_deref(), Some(target_text.as_str()));
            }
            other => panic!("unexpected error: {other}"),
        }
        assert!(!target.exists());
        assert!(create_temp_names(target.parent().unwrap()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn create_config_blocks_on_error_severity_diagnostics() {
        let home = TempHome::new("create-config-error-severity");
        let binary = home.path("umbriel");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"bad option\",\"file\":\"%s\",\"line\":3,\"column\":7}]}\\n' \"$4\"\nexit 0\n",
        );
        let target = home.path("config.toml");

        let error =
            create_config_from_bytes(&binary, &target, b"corner_radius = \"nope\"\n").unwrap_err();

        match error {
            SaveError::Validation(diagnostics) => {
                assert_eq!(diagnostics.len(), 1);
                assert_eq!(diagnostics[0].severity, "error");
                assert_eq!(diagnostics[0].message, "bad option");
                // The validator was handed the staged temp path (`$4`), which is
                // removed before the message is shown, so the surfaced file must
                // name the real target instead.
                assert_eq!(
                    diagnostics[0].file.as_deref(),
                    Some(target.display().to_string().as_str()),
                    "the diagnostic must be retargeted from the staged temp file to the target"
                );
            }
            other => panic!("unexpected error: {other}"),
        }
        assert!(
            !target.exists(),
            "an error diagnostic must not create the target"
        );
        assert!(
            create_temp_names(home.root()).is_empty(),
            "the staged candidate must be removed: {:?}",
            create_temp_names(home.root())
        );
    }

    #[cfg(unix)]
    #[test]
    fn create_config_accepts_warning_only_diagnostics() {
        let home = TempHome::new("create-config-warning");
        let binary = home.path("umbriel");
        let warning = "unused option appearance.legacy_blur_radius: Umbriel parsed it but this build ignores it";
        fake_umbriel(
            &binary,
            &format!(
                "#!/bin/sh\nprintf '{{\"valid\":false,\"diagnostics\":[{{\"severity\":\"warning\",\"message\":\"{warning}\"}}]}}\\n'\nexit 0\n"
            ),
        );
        let target = home.path("config.toml");
        let bytes = b"# keep me\ncorner_radius = 8\n";

        let outcome = create_config_from_bytes(&binary, &target, bytes).unwrap();

        assert!(
            target.is_file(),
            "a warning-only report must create the target"
        );
        assert_eq!(fs::read(&target).unwrap(), bytes);
        // Umbriel flags any diagnostic as `valid: false`, so the warning text
        // must reach the caller unmodified rather than be mistaken for a block.
        assert_eq!(outcome.warnings, [warning]);
        assert!(create_temp_names(home.root()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn create_config_blocks_a_malformed_report_without_diagnostics() {
        let home = TempHome::new("create-config-malformed-report");
        let binary = home.path("umbriel");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let target = home.path("config.toml");

        let error = create_config_from_bytes(&binary, &target, b"corner_radius = 8\n").unwrap_err();

        // The count is appended only when there is something to count, so an
        // empty report keeps the bare message and never renders "with 0".
        assert_eq!(
            error.to_string(),
            "configuration validation failed",
            "an empty diagnostic list must not render a zero count"
        );
        match error {
            SaveError::Validation(diagnostics) => assert!(diagnostics.is_empty()),
            other => panic!("unexpected error: {other}"),
        }
        assert!(
            !target.exists(),
            "an invalid report with no diagnostics must not create the target"
        );
        assert!(create_temp_names(home.root()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn unknown_severity_blocks_creation() {
        let home = TempHome::new("create-config-unknown-severity");
        // Umbriel sets `valid: false` for any diagnostic. Only the literal
        // `"warning"` severity may be tolerated; an unrecognized value is not
        // proof that the diagnostic is harmless, so creation must refuse.
        let mut observed = Vec::new();
        // `"Warning"` is not `"warning"`: the comparison is exact and
        // case-sensitive, so a capitalized severity is unrecognized and blocks.
        for (label, severity) in [
            ("fatal", "fatal"),
            ("capitalized", "Warning"),
            ("empty", ""),
        ] {
            let binary = home.path(&format!("umbriel-{label}"));
            fake_umbriel(
                &binary,
                &format!(
                    "#!/bin/sh\nprintf '{{\"valid\":false,\"diagnostics\":[{{\"severity\":\"{severity}\",\"message\":\"odd severity\"}}]}}\\n'\nexit 0\n"
                ),
            );
            let target = home.path(&format!("{label}/config.toml"));
            let result = create_config_from_bytes(&binary, &target, b"corner_radius = 8\n");
            // The staged candidate lives next to the target, not at the temp
            // home root, so a leaked temp file only shows up in this directory.
            observed.push((
                label,
                severity,
                result.is_err(),
                target.exists(),
                create_temp_names(&home.path(label)),
                format!("{result:?}"),
            ));
        }

        assert!(
            observed
                .iter()
                .all(|(_, _, refused, created, leaked, _)| *refused
                    && !*created
                    && leaked.is_empty()),
            "only the \"warning\" severity may be tolerated; observed (label, severity, refused, target created, leaked temp names, result): {observed:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn create_config_refuses_a_dangling_symlink_target() {
        let home = TempHome::new("create-config-symlink");
        let binary = home.path("umbriel");
        valid_umbriel(&binary);
        let target = home.path("config.toml");
        let missing = home.path("nowhere.toml");
        std::os::unix::fs::symlink(&missing, &target).unwrap();

        let error = create_config(&binary, &target).unwrap_err();

        match error {
            SaveError::Message(message) => {
                assert!(message.contains("already exists"), "{message}")
            }
            other => panic!("unexpected error: {other}"),
        }
        assert!(fs::symlink_metadata(&target).unwrap().is_symlink());
        assert!(!missing.exists());
        assert!(create_temp_names(home.root()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn install_new_file_never_replaces_an_existing_target() {
        let home = TempHome::new("install-new-file");
        let tmp = home.path(".config.toml.vespera-create.tmp");
        let target = home.path("config.toml");
        fs::write(&tmp, "candidate\n").unwrap();
        fs::write(&target, "existing\n").unwrap();

        let error = install_new_file(&tmp, &target).unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&target).unwrap(), "existing\n");
        assert_eq!(fs::read_to_string(&tmp).unwrap(), "candidate\n");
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

    #[cfg(unix)]
    #[test]
    fn save_validates_the_staged_candidate() {
        let home = TempHome::new("staged-validation");
        let config_path = home.path("config.toml");
        fs::write(&config_path, "[appearance]\ncorner_radius = 8\n").unwrap();
        let log = home.path("validate.log");
        let binary = home.path("umbriel");
        fake_umbriel(
            &binary,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\nprintf '{{\"valid\":true,\"diagnostics\":[]}}\\n'\nexit 0\n",
                log.display()
            ),
        );
        let config = ConfigModel::load(&config_path);
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );
        save_with(&config, &pending, &binary, false).unwrap();
        let text = fs::read_to_string(&config_path).unwrap();
        assert!(text.contains("corner_radius = 12"));
        let calls = fs::read_to_string(&log).unwrap();
        assert!(
            calls.contains(".vespera-"),
            "the configured binary never validated the staged candidate: {calls}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn warning_only_validation_does_not_block_a_field_save() {
        let home = TempHome::new("save-warning-only");
        let config_path = home.path("config.toml");
        fs::write(&config_path, "[appearance]\ncorner_radius = 8\n").unwrap();
        // Umbriel reports `valid: false` whenever any diagnostic exists, so a
        // missing include arrives as an invalid report that only warns.
        let binary = home.path("umbriel-warning");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"warning\",\"message\":\"include not found: appearance.toml\"}]}\\n'\nexit 0\n",
        );
        let config = ConfigModel::load(&config_path);
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );

        let result = save_with(&config, &pending, &binary, false);

        assert!(
            !matches!(&result, Err(SaveError::Validation(_))),
            "a warning-only report must not block a field save: {result:?}"
        );
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => panic!("the warning-only field save failed: {error:?}"),
        };
        assert_eq!(
            outcome.warnings, 1,
            "the warning must be counted after a successful save: {outcome:?}"
        );
        let written: toml::Value =
            toml::from_str(&fs::read_to_string(&config_path).unwrap()).unwrap();
        assert_eq!(
            written
                .get("appearance")
                .and_then(|appearance| appearance.get("corner_radius"))
                .and_then(toml::Value::as_integer),
            Some(12),
            "the warning-only save must publish the edited value"
        );
    }

    #[cfg(unix)]
    #[test]
    fn warning_only_validation_does_not_block_a_save_that_needs_pre_publish_validation() {
        let home = TempHome::new("save-warning-only-staged");
        let config_path = home.path("config.toml");
        fs::write(&config_path, "[appearance]\ncorner_radius = 8\n").unwrap();
        let log = home.path("validate.log");
        let binary = home.path("umbriel-warning");
        fake_umbriel(
            &binary,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\nprintf '{{\"valid\":false,\"diagnostics\":[{{\"severity\":\"warning\",\"message\":\"include not found: appearance.toml\"}}]}}\\n'\nexit 0\n",
                log.display()
            ),
        );
        let config = ConfigModel::load(&config_path);
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );

        let result = save_with(&config, &pending, &binary, false);

        assert!(
            !matches!(&result, Err(SaveError::Validation(_))),
            "a warning-only report must not block a main-config-only save: {result:?}"
        );
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => panic!("the warning-only staged save failed: {error:?}"),
        };
        assert_eq!(
            outcome.warnings, 1,
            "the warning must be counted after a successful save: {outcome:?}"
        );
        let calls = fs::read_to_string(&log).unwrap_or_default();
        let first = calls.lines().next().unwrap_or_default();
        assert!(
            first.contains(".vespera-"),
            "a main-config-only save must still validate its staged candidate before publishing; validator calls: {calls:?}"
        );
        let written: toml::Value =
            toml::from_str(&fs::read_to_string(&config_path).unwrap()).unwrap();
        assert_eq!(
            written
                .get("appearance")
                .and_then(|appearance| appearance.get("corner_radius"))
                .and_then(toml::Value::as_integer),
            Some(12),
            "the pre-publish validation must accept warnings and publish the edit"
        );
    }

    #[cfg(unix)]
    #[test]
    fn new_window_rule_is_saved_after_validation() {
        let home = TempHome::new("window-rule-validation");
        let main = home.path("config.toml");
        fs::write(&main, "[[window_rule]]\nmatch.app_id = \"^kitty$\"\n").unwrap();
        let binary = home.path("umbriel");
        valid_umbriel(&binary);
        let config = ConfigModel::load(&main);
        let rule: toml::Value = toml::from_str(
            "match.app_id = \"discord\"\nmatch.title = \"optinen's Stream\"\ndefault_floating = true\ndefault_position = { anchor = \"top_left\", x = 10, y = 10 }\n",
        )
        .unwrap();
        let mut pending = PendingMap::new();
        pending.insert("rule_add::window_rule::0".to_string(), Some(rule.clone()));
        save_with(&config, &pending, &binary, false).unwrap();
        let text = fs::read_to_string(&main).unwrap();
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(parsed["window_rule"][1], rule);
    }

    #[cfg(unix)]
    #[test]
    fn routed_setting_and_generated_include_are_saved_after_validation() {
        let home = TempHome::new("routed-include");
        let main = home.path("config.toml");
        fs::write(&main, "# main config\n").unwrap();
        let binary = home.path("umbriel");
        valid_umbriel(&binary);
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
            &binary,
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

    #[cfg(unix)]
    #[test]
    fn save_writes_string_arrays() {
        let home = TempHome::new("array-save");
        let config_path = home.path("config.toml");
        fs::write(
            &config_path,
            "[general]\n# keep this comment\nautostart = [\n  \"noctalia\",\n]\n",
        )
        .unwrap();
        let binary = home.path("umbriel");
        valid_umbriel(&binary);
        let config = ConfigModel::load(&config_path);
        let mut pending = PendingMap::new();
        pending.insert(
            "general.autostart".to_string(),
            Some(toml::Value::Array(vec![
                toml::Value::String("kitty".into()),
                toml::Value::String("steam".into()),
            ])),
        );
        save_with(&config, &pending, &binary, false).unwrap();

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

    #[cfg(unix)]
    #[test]
    fn save_raw_validates_the_staged_text_with_the_configured_binary() {
        let home = TempHome::new("raw-validated");
        let main = home.path("config.toml");
        fs::write(&main, "[appearance]\ncorner_radius = 8\n").unwrap();
        let log = home.path("validate.log");
        let binary = home.path("umbriel");
        fake_umbriel(
            &binary,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\nprintf '{{\"valid\":true,\"diagnostics\":[]}}\\n'\nexit 0\n",
                log.display()
            ),
        );
        let config = ConfigModel::load(&main);
        let content = "# raw real\n[appearance]\ncorner_radius = 9\n";
        save_raw_with(&config, &main, content, &binary, false).unwrap();
        assert_eq!(fs::read_to_string(&main).unwrap(), content);
        let calls = fs::read_to_string(&log).unwrap();
        assert!(
            calls.contains(".vespera-raw-"),
            "the raw save never validated a staged file: {calls}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn warning_only_validation_does_not_block_a_raw_save() {
        let home = TempHome::new("raw-warning-only");
        let main = home.path("config.toml");
        fs::write(&main, "# old\n[appearance]\ncorner_radius = 8\n").unwrap();
        let binary = home.path("umbriel-warning");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"warning\",\"message\":\"include not found: appearance.toml\"}]}\\n'\nexit 0\n",
        );
        let config = ConfigModel::load(&main);
        let content = "# new\n[appearance]\ncorner_radius = 14 # keep\n";

        let result = save_raw_with(&config, &main, content, &binary, false);

        assert!(
            !matches!(&result, Err(SaveError::Validation(_))),
            "a warning-only report must not block a raw save: {result:?}"
        );
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => panic!("the warning-only raw save failed: {error:?}"),
        };
        assert_eq!(
            outcome.warnings, 1,
            "the warning must be counted after a successful save: {outcome:?}"
        );
        assert_eq!(
            fs::read_to_string(&main).unwrap(),
            content,
            "the warning-only raw save must write the edited bytes exactly"
        );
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
        use std::os::unix::fs::MetadataExt;

        let home = TempHome::new("raw-rollback");
        let main = home.path("config.toml");
        let original = b"[appearance]\ncorner_radius = 8\n";
        fs::write(&main, original).unwrap();
        let log = home.path("validate.log");
        let invalid = home.path("umbriel-bad");
        fake_umbriel(
            &invalid,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\nprintf '{{\"valid\":false,\"diagnostics\":[{{\"severity\":\"error\",\"message\":\"nope\"}}]}}\\n'\nexit 1\n",
                log.display()
            ),
        );
        let config = ConfigModel::load(&main);
        let before = fs::metadata(&main).unwrap();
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
        assert_eq!(fs::read(&main).unwrap(), original);

        // The invalid buffer is validated as a staged file. A publish-then-
        // rollback regression restores the same bytes, so pin the inode and the
        // validation target too: the real config must never be replaced or seen
        // by the validator, and no transaction marker may be recorded.
        let after = fs::metadata(&main).unwrap();
        assert_eq!(
            after.ino(),
            before.ino(),
            "the invalid raw save replaced the real config"
        );
        assert_eq!(
            after.modified().unwrap(),
            before.modified().unwrap(),
            "the invalid raw save touched the real config"
        );
        let calls = fs::read_to_string(&log).unwrap();
        assert!(
            calls.contains(".vespera-raw-"),
            "the validator never saw a staged raw file: {calls}"
        );
        let real = fs::canonicalize(&main).unwrap();
        assert!(
            !calls.contains(&real.display().to_string()),
            "the validator saw the real config instead of a staged file: {calls}"
        );
        assert!(
            !transaction_path().unwrap().exists(),
            "an invalid raw save recorded a transaction marker"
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
        let outcome =
            save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).unwrap();
        assert!(
            outcome.notes.is_empty(),
            "a route whose target becomes the last rule file must not warn: {:?}",
            outcome.notes
        );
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
        assert!(!transaction_path().unwrap().exists());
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
    fn routed_rule_add_before_a_later_rule_warns_and_keeps_the_route() {
        let home = TempHome::new("route-rule-order-warn");
        let main = home.path("config.toml");
        let main_text = "# keep the main header\n[include]\nfiles = [\"window-rules.toml\"]\n\n[include.optional]\nfiles = [\"noctalia.toml\"]\n";
        fs::write(&main, main_text).unwrap();
        let rules_before = "# keep the earlier rule\n[[window_rule]]\nmatch.app_id = \"^kitty$\"\n";
        fs::write(home.path("window-rules.toml"), rules_before).unwrap();
        let noctalia_before =
            "# keep the noctalia rule\n[[window_rule]]\nmatch.app_id = \"^noctalia$\"\n";
        fs::write(home.path("noctalia.toml"), noctalia_before).unwrap();
        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);
        let mut routing = Routing::default();
        routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();
        let sidecar_before = fs::read_to_string(crate::routing::sidecar(&main)).unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"^new$\"\n").unwrap()),
        );

        let outcome = save_with_routes(&ConfigModel::load(&main), &pending, &valid, true, &routing)
            .expect("a routed rule before a later rule must save with a warning, not refuse");
        assert_eq!(outcome.warnings, 0);
        assert!(
            outcome
                .written
                .iter()
                .any(|path| path.file_name().and_then(|name| name.to_str())
                    == Some("window-rules.toml")),
            "the routed target must be written: {:?}",
            outcome.written
        );
        assert!(
            !outcome.written.iter().any(
                |path| path.file_name().and_then(|name| name.to_str()) == Some("noctalia.toml")
            ),
            "the later rule file must not be written: {:?}",
            outcome.written
        );
        assert_eq!(
            outcome.notes.len(),
            1,
            "the save must surface exactly one rule-order note: {:?}",
            outcome.notes
        );
        let note = &outcome.notes[0];
        assert!(
            note.contains("window-rules.toml"),
            "the note must name the routed target: {note:?}"
        );
        assert!(
            note.contains("noctalia.toml"),
            "the note must name the later rule file: {note:?}"
        );
        assert!(
            note.contains("override"),
            "the note must say later rules override the routed ones for the same keys: {note:?}"
        );
        assert!(
            note.contains("same keys"),
            "the note must limit the warning to the same keys: {note:?}"
        );

        assert_eq!(
            fs::read_to_string(&main).unwrap(),
            main_text,
            "the main config must stay byte-identical"
        );
        assert_eq!(
            fs::read_to_string(home.path("noctalia.toml")).unwrap(),
            noctalia_before,
            "the later rule file must stay byte-identical"
        );
        assert_eq!(
            fs::read_to_string(crate::routing::sidecar(&main)).unwrap(),
            sidecar_before,
            "the route sidecar must stay unchanged"
        );
        let rules_text = fs::read_to_string(home.path("window-rules.toml")).unwrap();
        assert!(
            rules_text.contains("# keep the earlier rule"),
            "{rules_text}"
        );
        let rules: toml::Value = toml::from_str(&rules_text).unwrap();
        let entries = rules["window_rule"].as_array().unwrap();
        assert_eq!(
            entries.len(),
            2,
            "the routed file must keep its rule and gain the new one: {rules_text}"
        );
        assert_eq!(entries[0]["match"]["app_id"].as_str(), Some("^kitty$"));
        assert_eq!(entries[1]["match"]["app_id"].as_str(), Some("^new$"));

        let merged = ConfigModel::load(&main);
        let entries = merged.rule_entries("window_rule");
        assert_eq!(
            entries.last().map(|entry| entry.file.clone()),
            Some(fs::canonicalize(home.path("noctalia.toml")).unwrap()),
            "the later optional rule must stay last in merged order"
        );
        let new_index = entries
            .iter()
            .position(|entry| {
                entry
                    .value
                    .get("match")
                    .and_then(|match_| match_.get("app_id"))
                    .and_then(toml::Value::as_str)
                    == Some("^new$")
            })
            .expect("the new rule must be in the merged list");
        assert!(
            new_index + 1 < entries.len(),
            "the new rule must be ordered before the later rule"
        );
    }

    #[cfg(unix)]
    #[test]
    fn routed_rule_add_to_an_unloaded_file_before_a_later_rule_warns_and_keeps_the_route() {
        let home = TempHome::new("route-rule-order-unloaded");
        let main = home.path("config.toml");
        let main_text =
            "# keep the optional include\n[include.optional]\nfiles = [\"noctalia.toml\"]\n";
        fs::write(&main, main_text).unwrap();
        let noctalia_before =
            "# keep the noctalia rule\n[[window_rule]]\nmatch.app_id = \"^noctalia$\"\n";
        fs::write(home.path("noctalia.toml"), noctalia_before).unwrap();
        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);
        let mut routing = Routing::default();
        routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();
        let sidecar_before = fs::read_to_string(crate::routing::sidecar(&main)).unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"^new$\"\n").unwrap()),
        );

        let outcome =
            save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).expect(
                "an unloaded routed file added as a required include must warn, not refuse",
            );
        assert!(
            outcome
                .written
                .iter()
                .any(|path| path.file_name().and_then(|name| name.to_str())
                    == Some("window-rules.toml")),
            "the routed target must be created: {:?}",
            outcome.written
        );
        assert_eq!(
            outcome.notes.len(),
            1,
            "the save must surface exactly one rule-order note: {:?}",
            outcome.notes
        );
        let note = &outcome.notes[0];
        assert!(
            note.contains("window-rules.toml"),
            "the note must name the routed target: {note:?}"
        );
        assert!(
            note.contains("noctalia.toml"),
            "the note must name the later rule file: {note:?}"
        );
        assert!(
            note.contains("override"),
            "the note must say later rules override the routed ones for the same keys: {note:?}"
        );
        assert!(
            note.contains("same keys"),
            "the note must limit the warning to the same keys: {note:?}"
        );

        let main_after = fs::read_to_string(&main).unwrap();
        let parsed: toml::Value = toml::from_str(&main_after).unwrap();
        assert_eq!(
            parsed["include"]["files"].as_array().unwrap(),
            &[toml::Value::String("window-rules.toml".to_string())],
            "the routed file must be added as a required include: {main_after}"
        );
        assert_eq!(
            parsed["include"]["optional"]["files"].as_array().unwrap(),
            &[toml::Value::String("noctalia.toml".to_string())],
            "the optional include must stay optional: {main_after}"
        );
        assert_eq!(
            fs::read_to_string(home.path("noctalia.toml")).unwrap(),
            noctalia_before,
            "the later rule file must stay byte-identical"
        );
        assert_eq!(
            fs::read_to_string(crate::routing::sidecar(&main)).unwrap(),
            sidecar_before,
            "the route sidecar must stay unchanged"
        );
        let created: toml::Value =
            toml::from_str(&fs::read_to_string(home.path("window-rules.toml")).unwrap()).unwrap();
        assert_eq!(
            created["window_rule"][0]["match"]["app_id"].as_str(),
            Some("^new$"),
            "the created routed file must hold the new rule"
        );

        let merged = ConfigModel::load(&main);
        assert_eq!(
            merged
                .rule_entries("window_rule")
                .last()
                .map(|entry| entry.file.clone()),
            Some(fs::canonicalize(home.path("noctalia.toml")).unwrap()),
            "the later optional rule must stay last after the required include is added"
        );
    }

    #[cfg(unix)]
    #[test]
    fn routed_rule_add_to_the_main_config_has_no_rule_order_note() {
        let home = TempHome::new("route-rule-main-no-note");
        let main = home.path("config.toml");
        let main_text = "[include.optional]\nfiles = [\"noctalia.toml\"]\n";
        fs::write(&main, main_text).unwrap();
        fs::write(
            home.path("noctalia.toml"),
            "[[window_rule]]\nmatch.app_id = \"^noctalia$\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);
        let mut routing = Routing::default();
        routing.set(&main, "window_rule", "config.toml").unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"^new$\"\n").unwrap()),
        );

        let outcome =
            save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing)
                .expect("routing new rules to the main config must save");
        assert!(
            outcome.notes.is_empty(),
            "the main config loads after every include, so no rule-order note applies: {:?}",
            outcome.notes
        );
        let parsed: toml::Value = toml::from_str(&fs::read_to_string(&main).unwrap()).unwrap();
        assert_eq!(
            parsed["window_rule"][0]["match"]["app_id"].as_str(),
            Some("^new$"),
            "the new rule must be appended to the main config"
        );
        let entries = ConfigModel::load(&main).rule_entries("window_rule");
        assert_eq!(
            entries.last().map(|entry| entry.file.clone()),
            Some(fs::canonicalize(&main).unwrap()),
            "the main config's new rule must be last in merged order"
        );
        assert_eq!(
            entries.last().and_then(|entry| entry
                .value
                .get("match")
                .and_then(|match_| match_.get("app_id"))
                .and_then(toml::Value::as_str)),
            Some("^new$")
        );
    }

    #[cfg(unix)]
    #[test]
    fn routed_rule_addition_before_a_later_rule_warns_and_preserves_precedence() {
        let home = TempHome::new("route-rule-order");
        let main = home.path("config.toml");
        let main_before = "# keep the later rule\n[include]\nfiles = [\"window-rules.toml\"]\n\n[[window_rule]]\nmatch.app_id = \"^kitty$\"\n";
        fs::write(&main, main_before).unwrap();
        fs::write(
            home.path("window-rules.toml"),
            "# keep the earlier rule\n[[window_rule]]\nmatch.app_id = \"^earlier$\"\n",
        )
        .unwrap();
        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);
        let mut routing = Routing::default();
        routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"^discord$\"\n").unwrap()),
        );
        let outcome =
            save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing)
                .expect("a routed rule before the main config's later rule must warn, not refuse");
        assert_eq!(
            outcome.notes.len(),
            1,
            "the save must surface exactly one rule-order note: {:?}",
            outcome.notes
        );
        let note = &outcome.notes[0];
        assert!(
            note.contains("window-rules.toml"),
            "the note must name the routed target: {note:?}"
        );
        assert!(
            note.contains("config.toml"),
            "the note must name the later rule file: {note:?}"
        );
        assert!(
            note.contains("override"),
            "the note must say later rules override the routed ones for the same keys: {note:?}"
        );
        assert!(
            note.contains("same keys"),
            "the note must limit the warning to the same keys: {note:?}"
        );

        assert_eq!(
            fs::read_to_string(&main).unwrap(),
            main_before,
            "the later rule file must stay byte-identical"
        );
        let rules_text = fs::read_to_string(home.path("window-rules.toml")).unwrap();
        assert!(
            rules_text.contains("# keep the earlier rule"),
            "{rules_text}"
        );
        assert!(
            rules_text.contains("match.app_id = \"^earlier$\""),
            "{rules_text}"
        );
        assert!(
            rules_text.contains("match.app_id = \"^discord$\""),
            "{rules_text}"
        );
        let entries = ConfigModel::load(&main).rule_entries("window_rule");
        assert_eq!(
            entries.last().map(|entry| entry.file.clone()),
            Some(fs::canonicalize(&main).unwrap()),
            "the later main-config rule must stay last and still win for the same keys"
        );
        assert_eq!(
            entries.last().and_then(|entry| entry
                .value
                .get("match")
                .and_then(|match_| match_.get("app_id"))
                .and_then(toml::Value::as_str)),
            Some("^kitty$")
        );
        let new_index = entries
            .iter()
            .position(|entry| {
                entry
                    .value
                    .get("match")
                    .and_then(|match_| match_.get("app_id"))
                    .and_then(toml::Value::as_str)
                    == Some("^discord$")
            })
            .expect("the new rule must be in the merged list");
        assert!(
            new_index + 1 < entries.len(),
            "the new rule must be ordered before the later rule"
        );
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
        assert!(
            !home.path("window-rules.toml").exists(),
            "the later empty list must refuse before the routed file is created"
        );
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
    fn optional_include_with_later_rules_warns_about_a_new_required_route() {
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
        valid_umbriel(&valid);
        let mut routing = Routing::default();
        routing
            .set(&main, "window_rule", "window-rules.toml")
            .unwrap();
        let mut pending = PendingMap::new();
        pending.insert(
            "rule_add::window_rule::0".to_string(),
            Some(toml::from_str("match.app_id = \"new\"\n").unwrap()),
        );
        let outcome =
            save_with_routes(&ConfigModel::load(&main), &pending, &valid, false, &routing).expect(
                "an unloaded required route before a later optional rule must warn, not refuse",
            );
        assert_eq!(
            outcome.notes.len(),
            1,
            "the save must surface exactly one rule-order note: {:?}",
            outcome.notes
        );
        let note = &outcome.notes[0];
        assert!(
            note.contains("window-rules.toml"),
            "the note must name the routed target: {note:?}"
        );
        assert!(
            note.contains("optional.toml"),
            "the note must name the later rule file: {note:?}"
        );
        assert!(
            note.contains("override"),
            "the note must say later rules override the routed ones for the same keys: {note:?}"
        );
        assert!(
            note.contains("same keys"),
            "the note must limit the warning to the same keys: {note:?}"
        );

        let main_after = fs::read_to_string(&main).unwrap();
        let parsed: toml::Value = toml::from_str(&main_after).unwrap();
        assert_eq!(
            parsed["include"]["files"].as_array().unwrap(),
            &[
                toml::Value::String("base.toml".to_string()),
                toml::Value::String("window-rules.toml".to_string()),
            ],
            "the routed file must be appended as a required include after the existing one: {main_after}"
        );
        assert_eq!(
            parsed["include"]["optional"]["files"].as_array().unwrap(),
            &[toml::Value::String("optional.toml".to_string())],
            "the optional include must stay optional: {main_after}"
        );
        assert_eq!(
            fs::read_to_string(home.path("optional.toml")).unwrap(),
            optional,
            "the later optional rule file must stay byte-identical"
        );
        let created: toml::Value =
            toml::from_str(&fs::read_to_string(home.path("window-rules.toml")).unwrap()).unwrap();
        assert_eq!(
            created["window_rule"][0]["match"]["app_id"].as_str(),
            Some("new"),
            "the created routed file must hold the new rule"
        );
        let merged = ConfigModel::load(&main);
        assert_eq!(
            merged
                .rule_entries("window_rule")
                .last()
                .map(|entry| entry.file.clone()),
            Some(fs::canonicalize(home.path("optional.toml")).unwrap()),
            "the later optional rule must stay last after the required include is added"
        );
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
        use std::os::unix::fs::MetadataExt;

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
        let log = home.path("validate.log");
        let invalid = home.path("umbriel-bad");
        fake_umbriel(
            &invalid,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\nprintf '{{\"valid\":false,\"diagnostics\":[{{\"severity\":\"error\",\"message\":\"nope\"}}]}}\\n'\nexit 1\n",
                log.display()
            ),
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

        let before = fs::read(&config_path).unwrap();
        let before_metadata = fs::metadata(&config_path).unwrap();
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
        assert_eq!(fs::read(&config_path).unwrap(), before);

        // Restoring the same bytes is not enough: the invalid save must be
        // rejected while staged. A publish-then-rollback regression keeps the
        // bytes equal but changes the inode, validates the real target, and
        // records a transaction marker.
        let after_metadata = fs::metadata(&config_path).unwrap();
        assert_eq!(
            after_metadata.ino(),
            before_metadata.ino(),
            "the invalid save replaced the real config"
        );
        assert_eq!(
            after_metadata.modified().unwrap(),
            before_metadata.modified().unwrap(),
            "the invalid save touched the real config"
        );
        let calls = fs::read_to_string(&log).unwrap();
        assert!(
            calls.contains(".vespera-"),
            "the validator never saw a staged candidate: {calls}"
        );
        let real = fs::canonicalize(&config_path).unwrap();
        assert!(
            !calls.contains(&real.display().to_string()),
            "the validator saw the real config instead of a staged candidate: {calls}"
        );
        assert!(
            !transaction_path().unwrap().exists(),
            "an invalid save recorded a transaction marker"
        );
    }

    #[cfg(unix)]
    #[test]
    fn failed_preview_restore_keeps_the_journal_entry() {
        let home = TempHome::new("preview-restore-fail");
        let log = home.path("calls.log");
        let binary = home.path("umbriel");
        fake_umbriel(
            &binary,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\nif [ \"$1\" = config ] && [ \"$2\" = set ]; then exit 1; fi\nprintf '{{}}\\n'\nexit 0\n",
                log.display()
            ),
        );
        let mut session = EditSession::new();
        session.insert_preview(
            "appearance.corner_radius".to_string(),
            PreviewBackup {
                value: Some(toml::Value::Integer(12)),
                had_override: true,
            },
        );

        let error = restore_all_previews(&binary, &mut session).unwrap_err();

        assert!(session.has_preview("appearance.corner_radius"));
        let journal = home.state().join("vespera/preview-journal.json");
        assert!(journal.exists());
        assert!(
            fs::read_to_string(&journal)
                .unwrap()
                .contains("appearance.corner_radius")
        );
        assert!(error.to_string().contains("config set"), "{error}");

        // The next start retries the entry that stayed in the journal.
        fake_umbriel(
            &binary,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\nprintf '{{}}\\n'\nexit 0\n",
                log.display()
            ),
        );
        assert_eq!(recover_journal(&binary).unwrap(), 1);
        assert!(
            fs::read_to_string(&log)
                .unwrap()
                .contains("config set appearance.corner_radius 12")
        );
        assert!(!journal.exists());
    }

    #[cfg(unix)]
    #[test]
    fn backup_failure_aborts_before_any_target_changes() {
        let home = TempHome::new("backup-fail");
        let main = home.path("config.toml");
        let original = b"# keep\n[appearance]\ncorner_radius = 8\n";
        fs::write(&main, original).unwrap();
        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);
        let config = ConfigModel::load(&main);
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );

        // Make the state root a file so the backup directory cannot be created.
        fs::remove_dir_all(home.state()).unwrap();
        fs::write(home.state(), b"not a directory").unwrap();

        let error = save_with(&config, &pending, &valid, true).unwrap_err();

        assert!(error.to_string().contains("backup"), "{error}");
        assert_eq!(fs::read(&main).unwrap(), original);
        assert!(
            !home
                .path(&format!(".config.toml.vespera-{}.tmp", std::process::id()))
                .exists()
        );
    }

    #[cfg(unix)]
    #[test]
    fn include_only_validation_failure_restores_exact_original_bytes() {
        let home = TempHome::new("include-rollback");
        let main = home.path("config.toml");
        let include = home.path("appearance.toml");
        let main_original = b"# main\n[include]\nfiles = [\"appearance.toml\"]\n";
        let include_original = b"# include\n[appearance]\ncorner_radius = 8 # keep\n";
        fs::write(&main, main_original).unwrap();
        fs::write(&include, include_original).unwrap();
        let invalid = home.path("umbriel-bad");
        fake_umbriel(
            &invalid,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"nope\"}]}\\n'\nexit 0\n",
        );
        let config = ConfigModel::load(&main);
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );

        assert!(matches!(
            save_with(&config, &pending, &invalid, false),
            Err(SaveError::Validation(_))
        ));

        assert_eq!(fs::read(&main).unwrap(), main_original);
        assert_eq!(fs::read(&include).unwrap(), include_original);
        assert!(!transaction_path().unwrap().exists());
    }

    #[cfg(unix)]
    #[test]
    fn multi_file_validation_failure_restores_every_original_byte() {
        let home = TempHome::new("multi-rollback");
        let main = home.path("config.toml");
        let include = home.path("appearance.toml");
        let main_original =
            b"# main\n[general]\nmod_key = \"Super\"\n\n[include]\nfiles = [\"appearance.toml\"]\n";
        let include_original = b"# include\n[appearance]\ncorner_radius = 8 # keep\n";
        fs::write(&main, main_original).unwrap();
        fs::write(&include, include_original).unwrap();
        // The staged main config validates; the published merge does not.
        let binary = home.path("umbriel-mixed");
        fake_umbriel(
            &binary,
            "#!/bin/sh\ncase \"$4\" in *\".vespera-\"*) printf '{\"valid\":true,\"diagnostics\":[]}\\n';; *) printf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"nope\"}]}\\n';; esac\nexit 0\n",
        );
        let config = ConfigModel::load(&main);
        let mut pending = PendingMap::new();
        pending.insert(
            "general.mod_key".to_string(),
            Some(toml::Value::String("Alt".into())),
        );
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );

        assert!(matches!(
            save_with(&config, &pending, &binary, false),
            Err(SaveError::Validation(_))
        ));

        assert_eq!(fs::read(&main).unwrap(), main_original);
        assert_eq!(fs::read(&include).unwrap(), include_original);
        assert!(!transaction_path().unwrap().exists());
    }

    #[cfg(unix)]
    #[test]
    fn crash_marker_restores_originals_on_the_next_start() {
        let home = TempHome::new("crash-marker");
        let main = home.path("config.toml");
        let original = b"# original\n[appearance]\ncorner_radius = 8\n";
        fs::write(&main, original).unwrap();
        let invalid = home.path("umbriel-bad");
        fake_umbriel(
            &invalid,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"nope\"}]}\\n'\nexit 0\n",
        );
        let broken = b"# broken\n[appearance\n";
        let marker = write_transaction(&main, vec![transaction_entry(&main, original, broken)]);
        // Simulate a crash after a broken candidate was published.
        fs::write(&main, broken).unwrap();

        let recovered = recover_save_transaction(&invalid).unwrap();
        assert_eq!(recovered.restored, 1);
        assert!(recovered.conflicts.is_empty());
        assert_eq!(fs::read(&main).unwrap(), original);
        assert!(!marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn crash_marker_is_cleared_when_the_published_save_validates() {
        let home = TempHome::new("crash-marker-valid");
        let main = home.path("config.toml");
        let current = b"[appearance]\ncorner_radius = 12\n";
        fs::write(&main, current).unwrap();
        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);
        let marker = write_transaction(
            &main,
            vec![transaction_entry(
                &main,
                b"[appearance]\ncorner_radius = 8\n",
                current,
            )],
        );

        let recovered = recover_save_transaction(&valid).unwrap();
        assert_eq!(recovered.restored, 0);
        assert!(recovered.conflicts.is_empty());
        assert_eq!(fs::read(&main).unwrap(), current);
        assert!(!marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn crash_recovery_keeps_a_published_save_that_only_warns() {
        let home = TempHome::new("crash-marker-warning-only");
        let main = home.path("config.toml");
        let original = b"# original\n[appearance]\ncorner_radius = 8\n";
        let published = b"# published\n[appearance]\ncorner_radius = 12\n";
        // The interrupted save published these bytes; validation then reports
        // the missing include as `valid: false` with only a warning.
        fs::write(&main, published).unwrap();
        let binary = home.path("umbriel-warning");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"warning\",\"message\":\"include not found: appearance.toml\"}]}\\n'\nexit 0\n",
        );
        let marker = write_transaction(&main, vec![transaction_entry(&main, original, published)]);

        let recovered = recover_save_transaction(&binary).unwrap();

        assert_eq!(
            fs::read_to_string(&main).unwrap(),
            String::from_utf8(published.to_vec()).unwrap(),
            "a published save that only warns must be kept, not rolled back"
        );
        assert_eq!(
            recovered.restored, 0,
            "recovery must not restore a save whose only complaint is a warning: {recovered:?}"
        );
        assert!(
            recovered.conflicts.is_empty(),
            "keeping a warning-only save is not a conflict: {recovered:?}"
        );
        assert!(
            !marker.exists(),
            "a kept save must drop the transaction marker"
        );
    }

    #[cfg(unix)]
    fn transaction_entry(target: &Path, original: &[u8], published: &[u8]) -> TransactionEntry {
        TransactionEntry {
            target: target.to_path_buf(),
            existed: true,
            mode: Some(0o644),
            original: original.to_vec(),
            published: Some(published.to_vec()),
        }
    }

    #[cfg(unix)]
    fn transaction_entry_without_published(target: &Path, original: &[u8]) -> TransactionEntry {
        TransactionEntry {
            target: target.to_path_buf(),
            existed: true,
            mode: Some(0o644),
            original: original.to_vec(),
            published: None,
        }
    }

    #[cfg(unix)]
    fn write_transaction(root: &Path, entries: Vec<TransactionEntry>) -> PathBuf {
        let transaction = SaveTransaction {
            version: 1,
            root: root.to_path_buf(),
            entries,
        };
        let marker = transaction_path().unwrap();
        write_private_atomic(&marker, &serde_json::to_vec(&transaction).unwrap()).unwrap();
        marker
    }

    #[cfg(unix)]
    fn invalid_umbriel(home: &TempHome, name: &str) -> PathBuf {
        let binary = home.path(name);
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"nope\"}]}\\n'\nexit 0\n",
        );
        binary
    }

    #[test]
    fn transaction_entry_records_the_published_bytes() {
        let change = FileChange {
            target: PathBuf::from("/tmp/config.toml"),
            tmp: PathBuf::from("/tmp/config.toml.tmp"),
            original: b"old".to_vec(),
            published: b"new".to_vec(),
            existed: true,
            mode: Some(0o644),
        };

        let entry = change.transaction_entry();

        assert_eq!(entry.original.as_slice(), b"old");
        assert_eq!(entry.published.as_deref(), Some(b"new".as_slice()));
    }

    #[test]
    fn transaction_marker_without_published_bytes_reads_as_unknown() {
        let json = r#"{"version":1,"root":"/tmp/config.toml","entries":[{"target":"/tmp/config.toml","existed":true,"mode":420,"original":[111,108,100]}]}"#;

        let transaction: SaveTransaction = serde_json::from_str(json).unwrap();

        assert!(transaction.entries[0].published.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn crash_marker_preserves_external_edits_and_reports_conflicts() {
        let home = TempHome::new("crash-marker-conflict");
        let main = home.path("config.toml");
        let original = b"# original\n[appearance]\ncorner_radius = 8\n";
        let published = b"# broken\n[appearance\n";
        let hand_edit = b"# hand written after the crash\n[appearance]\ncorner_radius = 5\n";
        let invalid = invalid_umbriel(&home, "umbriel-bad");
        let marker = write_transaction(&main, vec![transaction_entry(&main, original, published)]);
        fs::write(&main, hand_edit).unwrap();

        let recovered = recover_save_transaction(&invalid).unwrap();

        assert_eq!(recovered.restored, 0);
        assert_eq!(recovered.conflicts, vec![main.clone()]);
        assert_eq!(fs::read(&main).unwrap(), hand_edit);
        assert!(marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn crash_marker_leaves_untouched_targets_alone() {
        let home = TempHome::new("crash-marker-untouched");
        let main = home.path("config.toml");
        let original = b"# original\n[appearance]\ncorner_radius = 8\n";
        fs::write(&main, original).unwrap();
        let invalid = invalid_umbriel(&home, "umbriel-bad");
        let marker = write_transaction(
            &main,
            vec![transaction_entry(&main, original, b"# published\n")],
        );

        let recovered = recover_save_transaction(&invalid).unwrap();

        assert_eq!(recovered.restored, 0);
        assert!(recovered.conflicts.is_empty());
        assert_eq!(fs::read(&main).unwrap(), original);
        assert!(!marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn crash_marker_restores_only_published_targets() {
        let home = TempHome::new("crash-marker-mixed");
        let main = home.path("config.toml");
        let include = home.path("appearance.toml");
        let main_original = b"# main\n[general]\nmod_key = \"Super\"\n";
        let include_original = b"# include\n[appearance]\ncorner_radius = 8\n";
        let include_published = b"# include\n[appearance]\ncorner_radius = 12\n";
        fs::write(&main, b"# published\n").unwrap();
        fs::write(&include, include_original).unwrap();
        let invalid = invalid_umbriel(&home, "umbriel-bad");
        let marker = write_transaction(
            &main,
            vec![
                transaction_entry(&include, include_original, include_published),
                transaction_entry(&main, main_original, b"# published\n"),
            ],
        );

        let recovered = recover_save_transaction(&invalid).unwrap();

        assert_eq!(recovered.restored, 1);
        assert!(recovered.conflicts.is_empty());
        assert_eq!(fs::read(&main).unwrap(), main_original);
        assert_eq!(fs::read(&include).unwrap(), include_original);
        assert!(!marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn crash_marker_does_not_clobber_an_edit_after_a_completed_publish() {
        let home = TempHome::new("crash-marker-late-edit");
        let main = home.path("config.toml");
        let original = b"[appearance]\ncorner_radius = 8\n";
        let published = b"[appearance]\ncorner_radius = 12\n";
        let hand_edit = b"# edited after the save completed\n[appearance]\ncorner_radius = 5\n";
        fs::write(&main, hand_edit).unwrap();
        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);
        let marker = write_transaction(&main, vec![transaction_entry(&main, original, published)]);

        let recovered = recover_save_transaction(&valid).unwrap();

        assert_eq!(recovered.restored, 0);
        assert!(recovered.conflicts.is_empty());
        assert_eq!(fs::read(&main).unwrap(), hand_edit);
        assert!(!marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn crash_marker_without_published_bytes_never_restores() {
        let home = TempHome::new("crash-marker-legacy");
        let main = home.path("config.toml");
        let original = b"[appearance]\ncorner_radius = 8\n";
        let current = b"[appearance]\ncorner_radius = 12\n";
        fs::write(&main, current).unwrap();
        let invalid = invalid_umbriel(&home, "umbriel-bad");
        let marker = write_transaction(
            &main,
            vec![transaction_entry_without_published(&main, original)],
        );

        let recovered = recover_save_transaction(&invalid).unwrap();

        assert_eq!(recovered.restored, 0);
        assert_eq!(recovered.conflicts, vec![main.clone()]);
        assert_eq!(fs::read(&main).unwrap(), current);
        assert!(marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn crash_marker_is_kept_when_validation_cannot_run() {
        let home = TempHome::new("crash-marker-no-validation");
        let main = home.path("config.toml");
        let original = b"[appearance]\ncorner_radius = 8\n";
        let published = b"[appearance]\ncorner_radius = 12\n";
        fs::write(&main, published).unwrap();
        let marker = write_transaction(&main, vec![transaction_entry(&main, original, published)]);

        let error = recover_save_transaction(&home.path("missing-umbriel")).unwrap_err();

        assert!(error.to_string().contains("validate"), "{error}");
        assert_eq!(fs::read(&main).unwrap(), published);
        assert!(marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_transaction_marker_is_moved_aside_and_saving_continues() {
        let home = TempHome::new("crash-marker-corrupt");
        let state = home.state().join("vespera");
        fs::create_dir_all(&state).unwrap();
        let marker = state.join("save-transaction.json");
        fs::write(&marker, b"not json").unwrap();
        let corrupt = state.join("save-transaction.corrupt.json");
        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);

        let recovered = recover_save_transaction(&valid).unwrap();

        assert_eq!(recovered.corrupt_marker.as_deref(), Some(corrupt.as_path()));
        assert!(!marker.exists());
        assert_eq!(fs::read(&corrupt).unwrap(), b"not json");

        let transaction = begin_transaction(&home.path("config.toml"), Vec::new()).unwrap();
        assert!(transaction.exists());
        finish_transaction(&transaction);
    }

    #[cfg(unix)]
    #[test]
    fn readable_transaction_marker_still_blocks_a_new_save() {
        let home = TempHome::new("crash-marker-authoritative");
        let main = home.path("config.toml");
        let marker = write_transaction(
            &main,
            vec![transaction_entry(&main, b"# original\n", b"# published\n")],
        );

        let error = begin_transaction(&main, Vec::new()).unwrap_err();

        assert!(error.to_string().contains("interrupted save"), "{error}");
        assert!(marker.exists());
    }

    #[cfg(unix)]
    #[test]
    fn write_private_file_refuses_a_symlink() {
        use std::os::unix::fs::PermissionsExt;

        let home = TempHome::new("private-symlink");
        let real = home.path("real-state.json");
        fs::write(&real, b"keep").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        let link = home.path("journal.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let error = write_private_file(&link, b"secret").unwrap_err();

        assert!(error.to_string().contains("symlink"), "{error}");
        assert_eq!(fs::read(&real).unwrap(), b"keep");
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[cfg(unix)]
    #[test]
    fn ensure_state_dir_refuses_a_symlinked_directory() {
        use std::os::unix::fs::PermissionsExt;

        let home = TempHome::new("state-symlink");
        let real = home.state().join("real-vespera");
        fs::create_dir(&real).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o755)).unwrap();
        let link = home.state().join("vespera");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let error = ensure_state_dir().unwrap_err();

        assert!(error.to_string().contains("symlink"), "{error}");
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[cfg(unix)]
    #[test]
    fn save_raw_propagates_read_failures_before_writing() {
        let home = TempHome::new("raw-read-failure");
        let target = home.path("config.toml");
        fs::create_dir(&target).unwrap();
        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);
        let config = ConfigModel {
            root: target.clone(),
            ..ConfigModel::default()
        };

        let error = save_raw_with(
            &config,
            &target,
            "[appearance]\ncorner_radius = 9\n",
            &valid,
            false,
        )
        .unwrap_err();

        let SaveError::Message(message) = error else {
            panic!("expected a plain read error, got {error:?}");
        };
        assert!(message.contains("Could not read"), "{message}");
        assert!(target.is_dir());
        assert!(
            !home
                .path(&format!(
                    ".config.toml.vespera-raw-{}.tmp",
                    std::process::id()
                ))
                .exists()
        );
    }

    #[cfg(unix)]
    #[test]
    fn install_new_file_falls_back_when_hard_links_are_unsupported() {
        use std::os::unix::fs::PermissionsExt;

        let home = TempHome::new("link-fallback");
        let tmp = home.path("candidate.tmp");
        let target = home.path("config.toml");
        fs::write(&tmp, NEW_CONFIG_TEXT).unwrap();
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).unwrap();

        install_new_file_using(&tmp, &target, |_, _| {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "hard links are unsupported",
            ))
        })
        .unwrap();

        assert_eq!(fs::read_to_string(&target).unwrap(), NEW_CONFIG_TEXT);
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert!(tmp.exists(), "the caller removes the validated temp file");
    }

    #[cfg(unix)]
    #[test]
    fn install_new_file_fallback_never_clobbers_an_existing_target() {
        let home = TempHome::new("link-fallback-clobber");
        let tmp = home.path("candidate.tmp");
        let target = home.path("config.toml");
        fs::write(&tmp, NEW_CONFIG_TEXT).unwrap();
        fs::write(&target, b"existing").unwrap();

        let error = install_new_file_using(&tmp, &target, |_, _| {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "hard links are unsupported",
            ))
        })
        .unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&target).unwrap(), b"existing");
    }

    #[test]
    fn backup_names_disambiguate_paths_with_the_same_basename() {
        let first = Path::new("/home/a/config.toml");
        let second = Path::new("/home/b/config.toml");

        assert_ne!(path_fingerprint(first), path_fingerprint(second));
        assert_ne!(backup_file_name(0, first), backup_file_name(0, second));
        assert!(backup_file_name(0, first).starts_with("00-"));
        assert!(backup_file_name(0, first).ends_with("-config.toml"));
    }

    #[cfg(unix)]
    #[test]
    fn restart_keys_stay_pending_while_other_keys_preview() {
        let home = TempHome::new("restart-preview");
        let log = home.path("calls.log");
        let binary = home.path("umbriel");
        fake_umbriel(
            &binary,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\nprintf '{{}}\\n'\nexit 0\n",
                log.display()
            ),
        );
        let main = home.path("config.toml");
        fs::write(
            &main,
            "[general]\nautostart = []\n\n[appearance]\ncorner_radius = 8\n",
        )
        .unwrap();
        let config = ConfigModel::load(&main);
        let mut session = EditSession::new();
        session.set(
            "general.autostart",
            Some(toml::Value::Array(vec![toml::Value::String(
                "kitty".into(),
            )])),
        );
        session.set("appearance.corner_radius", Some(toml::Value::Integer(12)));

        sync_previews(&binary, &mut session).unwrap();

        let calls = fs::read_to_string(&log).unwrap();
        assert!(
            calls.contains("config set appearance.corner_radius 12"),
            "{calls}"
        );
        assert!(!calls.contains("general.autostart"), "{calls}");
        assert!(session.contains("general.autostart"));
        assert!(session.contains("appearance.corner_radius"));
        assert!(!session.has_preview("general.autostart"));

        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);
        save_with(&config, session.pending(), &valid, false).unwrap();
        let parsed: toml::Value = toml::from_str(&fs::read_to_string(&main).unwrap()).unwrap();
        assert_eq!(parsed["general"]["autostart"][0].as_str(), Some("kitty"));
        assert_eq!(parsed["appearance"]["corner_radius"].as_integer(), Some(12));
    }

    #[test]
    fn keybind_inline_and_scalar_edits_preserve_comments() {
        let original = "[keybinds]\n\"Mod+Return\" = \"spawn kitty\" # keep scalar\n\"Mod+Y\" = { action = \"spawn old\", repeat = true } # keep inline\n";
        let mut document: toml_edit::DocumentMut = original.parse().unwrap();
        let mut scalar = toml::Table::new();
        scalar.insert(
            "action".to_string(),
            toml::Value::String("spawn terminal".to_string()),
        );
        set_keybind_table(&mut document, "Mod+Return", &scalar).unwrap();
        let mut inline = toml::Table::new();
        inline.insert(
            "action".to_string(),
            toml::Value::String("spawn browser".to_string()),
        );
        inline.insert("repeat".to_string(), toml::Value::Boolean(false));
        set_keybind_table(&mut document, "Mod+Y", &inline).unwrap();

        let text = document.to_string();
        assert!(text.contains("# keep scalar"), "{text}");
        assert!(text.contains("# keep inline"), "{text}");
        assert!(!text.contains("spawn old"), "{text}");
        assert!(text.contains("\"Mod+Y\" = {"), "{text}");
        assert!(text.contains("\"Mod+Return\" = {"), "{text}");
        assert!(!text.contains("[keybinds.\"Mod+Y\"]"), "{text}");
        assert!(!text.contains("[keybinds.\"Mod+Return\"]"), "{text}");
        let parsed: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(
            parsed["keybinds"]["Mod+Return"]["action"].as_str(),
            Some("spawn terminal")
        );
        assert_eq!(
            parsed["keybinds"]["Mod+Y"]["action"].as_str(),
            Some("spawn browser")
        );
        assert_eq!(parsed["keybinds"]["Mod+Y"]["repeat"].as_bool(), Some(false));
    }

    #[cfg(unix)]
    #[test]
    fn state_files_and_backup_directories_are_private() {
        use std::os::unix::fs::PermissionsExt;

        let home = TempHome::new("state-perms");
        let mut previews = HashMap::new();
        previews.insert(
            "appearance.corner_radius".to_string(),
            PreviewBackup {
                value: Some(toml::Value::Integer(12)),
                had_override: true,
            },
        );
        write_journal(&previews).unwrap();
        let state = home.state().join("vespera");
        assert_eq!(
            fs::metadata(&state).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let journal = state.join("preview-journal.json");
        assert_eq!(
            fs::metadata(&journal).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let root = backup_root().unwrap();
        assert_eq!(
            fs::metadata(&root).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(root.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        let backup = root.join("raw-config.toml");
        write_private_file(&backup, b"secret").unwrap();
        assert_eq!(
            fs::metadata(&backup).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // A real save with backups enabled also writes private backups.
        let main = home.path("config.toml");
        fs::write(&main, "[appearance]\ncorner_radius = 8\n").unwrap();
        let valid = home.path("umbriel-ok");
        valid_umbriel(&valid);
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );
        save_with(&ConfigModel::load(&main), &pending, &valid, true).unwrap();
        let mut checked = false;
        for entry in fs::read_dir(state.join("backups")).unwrap() {
            let entry = entry.unwrap();
            assert_eq!(
                fs::metadata(entry.path()).unwrap().permissions().mode() & 0o777,
                0o700
            );
            for file in fs::read_dir(entry.path()).unwrap() {
                let file = file.unwrap();
                assert_eq!(
                    fs::metadata(file.path()).unwrap().permissions().mode() & 0o777,
                    0o600
                );
                checked = true;
            }
        }
        assert!(checked, "no save backup was written");
    }

    #[cfg(unix)]
    #[test]
    fn unknown_severity_blocks_a_field_save() {
        let home = TempHome::new("save-unknown-severity");
        let config_path = home.path("config.toml");
        let original = "[appearance]\ncorner_radius = 8\n";
        fs::write(&config_path, original).unwrap();
        // Only the literal `warning` severity is tolerated; an unknown value
        // must keep the previous fail-closed behaviour.
        let binary = home.path("umbriel-fatal");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"fatal\",\"message\":\"future severity\"}]}\\n'\nexit 0\n",
        );
        let config = ConfigModel::load(&config_path);
        let mut pending = PendingMap::new();
        pending.insert(
            "appearance.corner_radius".to_string(),
            Some(toml::Value::Integer(12)),
        );

        let result = save_with(&config, &pending, &binary, false);

        match result {
            Err(SaveError::Validation(diagnostics)) => {
                assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
                assert_eq!(diagnostics[0].severity, "fatal");
                assert_eq!(diagnostics[0].message, "future severity");
            }
            other => panic!("an unknown severity must block a field save: {other:?}"),
        }
        assert_eq!(
            fs::read_to_string(&config_path).unwrap(),
            original,
            "a refused field save must leave the file unchanged"
        );
        assert!(
            !transaction_path().unwrap().exists(),
            "a refused field save must not record a transaction marker"
        );
    }

    #[cfg(unix)]
    #[test]
    fn unknown_severity_blocks_a_raw_save() {
        let home = TempHome::new("raw-unknown-severity");
        let main = home.path("config.toml");
        let original = "# old\n[appearance]\ncorner_radius = 8\n";
        fs::write(&main, original).unwrap();
        let binary = home.path("umbriel-fatal");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"fatal\",\"message\":\"future severity\"}]}\\n'\nexit 0\n",
        );
        let config = ConfigModel::load(&main);
        let content = "# new\n[appearance]\ncorner_radius = 14\n";

        let result = save_raw_with(&config, &main, content, &binary, false);

        match result {
            Err(SaveError::Validation(diagnostics)) => {
                assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
                assert_eq!(diagnostics[0].severity, "fatal");
                assert_eq!(diagnostics[0].message, "future severity");
            }
            other => panic!("an unknown severity must block a raw save: {other:?}"),
        }
        assert_eq!(
            fs::read_to_string(&main).unwrap(),
            original,
            "a refused raw save must leave the file unchanged"
        );
        assert!(
            !transaction_path().unwrap().exists(),
            "a refused raw save must not record a transaction marker"
        );
    }

    #[cfg(unix)]
    #[test]
    fn crash_recovery_restores_when_a_diagnostic_is_not_a_warning() {
        let home = TempHome::new("crash-marker-non-warning");
        let main = home.path("config.toml");
        let original = b"# original\n[appearance]\ncorner_radius = 8\n";
        let published = b"# published\n[appearance]\ncorner_radius = 12\n";
        // The interrupted save published these bytes, then validation reported
        // a severity Vespera must not treat as a warning.
        fs::write(&main, published).unwrap();
        let binary = home.path("umbriel-fatal");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[{\"severity\":\"fatal\",\"message\":\"future severity\"}]}\\n'\nexit 0\n",
        );
        let marker = write_transaction(&main, vec![transaction_entry(&main, original, published)]);

        let recovered = recover_save_transaction(&binary).unwrap();

        assert_eq!(
            fs::read(&main).unwrap(),
            original,
            "a non-warning diagnostic must restore the original bytes"
        );
        assert_eq!(
            recovered.restored, 1,
            "recovery must count the restored target: {recovered:?}"
        );
        assert!(
            recovered.conflicts.is_empty(),
            "a target matching the published bytes is not a conflict: {recovered:?}"
        );
        assert!(
            !marker.exists(),
            "a completed recovery must drop the transaction marker"
        );
    }

    #[cfg(unix)]
    #[test]
    fn crash_recovery_restores_a_malformed_report() {
        let home = TempHome::new("crash-marker-malformed-report");
        let main = home.path("config.toml");
        let original = b"# original\n[appearance]\ncorner_radius = 8\n";
        let published = b"# published\n[appearance]\ncorner_radius = 12\n";
        fs::write(&main, published).unwrap();
        // Umbriel reports `valid: false` with no diagnostics; the malformed
        // branch of `blocking_diagnostics` must still block the save.
        let binary = home.path("umbriel-malformed");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":false,\"diagnostics\":[]}\\n'\nexit 0\n",
        );
        let marker = write_transaction(&main, vec![transaction_entry(&main, original, published)]);

        let recovered = recover_save_transaction(&binary).unwrap();

        assert_eq!(
            fs::read(&main).unwrap(),
            original,
            "an invalid report with no diagnostics must restore the original bytes"
        );
        assert_eq!(
            recovered.restored, 1,
            "recovery must count the restored target: {recovered:?}"
        );
        assert!(
            recovered.conflicts.is_empty(),
            "a target matching the published bytes is not a conflict: {recovered:?}"
        );
        assert!(
            !marker.exists(),
            "a completed recovery must drop the transaction marker"
        );
    }

    #[cfg(unix)]
    #[test]
    fn crash_recovery_keeps_a_save_with_valid_true_and_warnings() {
        let home = TempHome::new("crash-marker-valid-with-warning");
        let main = home.path("config.toml");
        let original = b"# original\n[appearance]\ncorner_radius = 8\n";
        let published = b"# published\n[appearance]\ncorner_radius = 12\n";
        fs::write(&main, published).unwrap();
        let binary = home.path("umbriel-valid-warning");
        fake_umbriel(
            &binary,
            "#!/bin/sh\nprintf '{\"valid\":true,\"diagnostics\":[{\"severity\":\"warning\",\"message\":\"include not found: appearance.toml\"}]}\\n'\nexit 0\n",
        );
        let marker = write_transaction(&main, vec![transaction_entry(&main, original, published)]);

        let recovered = recover_save_transaction(&binary).unwrap();

        assert_eq!(
            fs::read_to_string(&main).unwrap(),
            String::from_utf8(published.to_vec()).unwrap(),
            "a valid report with warnings must keep the published save"
        );
        assert_eq!(
            recovered.restored, 0,
            "a valid report with warnings must not restore anything: {recovered:?}"
        );
        assert!(
            recovered.conflicts.is_empty(),
            "a kept save is not a conflict: {recovered:?}"
        );
        assert!(
            !marker.exists(),
            "a kept save must drop the transaction marker"
        );
    }
}
