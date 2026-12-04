//! Reader and writer for the XDG `mimeapps.list` default-applications file.
//!
//! Parsing keeps every original line and line ending, so rendering an unchanged
//! list is byte-identical: comments, blank lines, group order, unknown groups,
//! CRLF, and a missing trailing newline all survive. A change rewrites only the
//! affected `[Default Applications]` and `[Removed Associations]` entries. A
//! save publishes through a same-directory atomic rename after a private backup
//! of the replaced bytes, refuses a file that changed after load, and follows a
//! symlinked target while keeping the link.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::edit::{atomic_replace_bytes, backup_root_result, write_private_file};

const DEFAULT_MODE: u32 = 0o644;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Eol {
    Lf,
    CrLf,
    None,
}

impl Eol {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Lf => b"\n",
            Self::CrLf => b"\r\n",
            Self::None => b"",
        }
    }
}

struct Line {
    content: Vec<u8>,
    eol: Eol,
}

impl Line {
    fn is_blank(&self) -> bool {
        self.content.iter().all(|byte| byte.is_ascii_whitespace())
    }
}

/// A parsed `mimeapps.list` that preserves its source bytes.
pub struct MimeAppsList {
    lines: Vec<Line>,
    bom: bool,
    invalid_utf8: bool,
}

impl MimeAppsList {
    /// Parse without validation: every byte is kept so `render` is
    /// byte-identical. BOM and non-UTF-8 inputs are recorded and refuse writes.
    pub fn parse(bytes: &[u8]) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        for (index, byte) in bytes.iter().enumerate() {
            if *byte != b'\n' {
                continue;
            }
            let mut end = index;
            let eol = if end > start && bytes[end - 1] == b'\r' {
                end -= 1;
                Eol::CrLf
            } else {
                Eol::Lf
            };
            lines.push(Line {
                content: bytes[start..end].to_vec(),
                eol,
            });
            start = index + 1;
        }
        if start < bytes.len() {
            lines.push(Line {
                content: bytes[start..].to_vec(),
                eol: Eol::None,
            });
        }
        Self {
            lines,
            bom: bytes.starts_with(b"\xef\xbb\xbf"),
            invalid_utf8: std::str::from_utf8(bytes).is_err(),
        }
    }

    pub fn render(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for line in &self.lines {
            out.extend_from_slice(&line.content);
            out.extend_from_slice(line.eol.bytes());
        }
        out
    }

    pub fn default_for(&self, mime: &str) -> Option<&str> {
        self.default_tokens(mime).next()
    }

    /// Every fallback token for `mime`, in order, with any inline comment
    /// removed. Empty tokens are skipped.
    pub fn default_tokens(&self, mime: &str) -> impl Iterator<Item = &str> + '_ {
        self.default_value(mime)
            .map(value_tokens)
            .unwrap_or_default()
            .into_iter()
    }

    fn default_value(&self, mime: &str) -> Option<&str> {
        let (start, end) = self.group_range("Default Applications")?;
        for line in &self.lines[start + 1..end] {
            let Some((key, value, _)) = entry_parts(&line.content) else {
                continue;
            };
            if key == mime {
                return Some(value);
            }
        }
        None
    }

    pub fn set_default(&mut self, mime: &str, desktop_id: &str) -> Result<()> {
        validate_mime(mime)?;
        validate_desktop_id(desktop_id)?;
        self.validate_writable()?;
        if let Some((start, end)) = self.group_range("Default Applications") {
            let mut updated = false;
            for line in &mut self.lines[start + 1..end] {
                let Some((key, _, _)) = entry_parts(&line.content) else {
                    continue;
                };
                if key != mime {
                    continue;
                }
                line.content = rewrite_value(&line.content, desktop_id);
                updated = true;
                break;
            }
            if !updated {
                let index = insertion_index(&self.lines, start, end);
                self.insert_entry(index, format!("{mime}={desktop_id}"), start);
            }
        } else {
            self.append_group("Default Applications", &format!("{mime}={desktop_id}"));
        }
        self.remove_removed_association(mime, desktop_id);
        Ok(())
    }

    /// Append `desktop_id` as a fallback to an existing default line, keeping
    /// the leading whitespace, inline comment, and trailing-semicolon style.
    fn append_default_fallback(&mut self, mime: &str, desktop_id: &str) -> Result<()> {
        validate_mime(mime)?;
        validate_desktop_id(desktop_id)?;
        let Some((start, end)) = self.group_range("Default Applications") else {
            return Ok(());
        };
        for line in &mut self.lines[start + 1..end] {
            let Some((key, _, _)) = entry_parts(&line.content) else {
                continue;
            };
            if key != mime {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&line.content) else {
                return Ok(());
            };
            let Some(eq) = text.find('=') else {
                return Ok(());
            };
            let after = &text[eq + 1..];
            let leading_len = after.len() - after.trim_start().len();
            let leading = &after[..leading_len];
            let (body, comment) = split_inline_comment(&after[leading_len..]);
            let core = body.trim_end();
            let gap = &body[core.len()..];
            if value_tokens(core).contains(&desktop_id) {
                return Ok(());
            }
            let value = if core.is_empty() {
                desktop_id.to_string()
            } else if core.ends_with(';') {
                format!("{core}{desktop_id};")
            } else {
                format!("{core};{desktop_id}")
            };
            line.content = format!("{}{leading}{value}{gap}{comment}", &text[..=eq]).into_bytes();
            return Ok(());
        }
        Ok(())
    }

    /// Refuse a write that could lose data: a BOM, non-UTF-8 bytes, or an
    /// ambiguous duplicate group, key, or removed association.
    fn validate_writable(&self) -> Result<()> {
        if self.bom {
            bail!("Refusing to write a mimeapps list that starts with a byte order mark (BOM).");
        }
        if self.invalid_utf8 {
            bail!("Refusing to write a mimeapps list that is not valid UTF-8.");
        }
        let mut default_groups = 0;
        let mut removed_groups = 0;
        let mut default_keys = HashSet::new();
        let mut removed_keys = HashSet::new();
        let mut group: Option<String> = None;
        for line in &self.lines {
            if let Some(name) = group_name(&line.content) {
                if name == "Default Applications" {
                    default_groups += 1;
                    if default_groups > 1 {
                        bail!("Refusing to write duplicate [Default Applications] groups.");
                    }
                }
                if name == "Removed Associations" {
                    removed_groups += 1;
                    if removed_groups > 1 {
                        bail!("Refusing to write duplicate [Removed Associations] groups.");
                    }
                }
                group = Some(name);
                continue;
            }
            let Some((key, value, _)) = entry_parts(&line.content) else {
                continue;
            };
            match group.as_deref() {
                Some("Default Applications") => {
                    if !default_keys.insert(key.to_string()) {
                        bail!("Refusing to write a duplicate {key} key.");
                    }
                }
                Some("Removed Associations") => {
                    if !removed_keys.insert(key.to_string()) {
                        bail!("Refusing to write a duplicate {key} removed association.");
                    }
                    let mut seen = HashSet::new();
                    for token in value_tokens(value) {
                        if !seen.insert(token) {
                            bail!("Refusing to write a duplicate removed association.");
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The header index of `name` and the exclusive index where its body ends.
    fn group_range(&self, name: &str) -> Option<(usize, usize)> {
        let mut header = None;
        for (index, line) in self.lines.iter().enumerate() {
            let Some(group) = group_name(&line.content) else {
                continue;
            };
            if let Some(start) = header {
                return Some((start, index));
            }
            if group == name {
                header = Some(index);
            }
        }
        header.map(|start| (start, self.lines.len()))
    }

    fn remove_removed_association(&mut self, mime: &str, desktop_id: &str) {
        let Some((start, end)) = self.group_range("Removed Associations") else {
            return;
        };
        for line in &mut self.lines[start + 1..end] {
            let Some((key, _, eq)) = entry_parts(&line.content) else {
                continue;
            };
            if key != mime {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&line.content) else {
                return;
            };
            let (body, comment) = split_inline_comment(&text[eq + 1..]);
            let Some(value) = remove_token(body, desktop_id) else {
                return;
            };
            line.content = format!("{}{value}{comment}", &text[..=eq]).into_bytes();
            return;
        }
    }

    fn insert_entry(&mut self, index: usize, content: String, group_start: usize) {
        let eol = self.detected_eol(group_start);
        self.insert_line(index, content.into_bytes(), eol);
    }

    fn append_group(&mut self, name: &str, entry: &str) {
        let eol = self
            .lines
            .iter()
            .map(|line| line.eol)
            .find(|eol| *eol != Eol::None)
            .unwrap_or(Eol::Lf);
        let final_newline = self.file_has_final_newline();
        if let Some(last) = self.lines.last_mut()
            && last.eol == Eol::None
        {
            last.eol = eol;
        }
        if !self.lines.is_empty() && !self.lines.last().is_some_and(Line::is_blank) {
            self.lines.push(Line {
                content: Vec::new(),
                eol,
            });
        }
        self.lines.push(Line {
            content: format!("[{name}]").into_bytes(),
            eol,
        });
        self.lines.push(Line {
            content: entry.as_bytes().to_vec(),
            eol: if final_newline { eol } else { Eol::None },
        });
    }

    fn detected_eol(&self, anchor: usize) -> Eol {
        if let Some(line) = self.lines.get(anchor)
            && line.eol != Eol::None
        {
            return line.eol;
        }
        self.lines
            .iter()
            .map(|line| line.eol)
            .find(|eol| *eol != Eol::None)
            .unwrap_or(Eol::Lf)
    }

    fn file_has_final_newline(&self) -> bool {
        self.lines.last().is_none_or(|line| line.eol != Eol::None)
    }

    fn insert_line(&mut self, index: usize, content: Vec<u8>, eol: Eol) {
        let final_newline = self.file_has_final_newline();
        if index > 0 {
            let previous = &mut self.lines[index - 1];
            if previous.eol == Eol::None {
                previous.eol = eol;
            }
        }
        let new_eol = if index == self.lines.len() && !final_newline {
            Eol::None
        } else {
            eol
        };
        self.lines.insert(
            index,
            Line {
                content,
                eol: new_eol,
            },
        );
    }
}

/// `[Group]` lines only; comments and entries return `None`.
fn group_name(content: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(content).ok()?.trim();
    let inner = text.strip_prefix('[')?.strip_suffix(']')?;
    Some(inner.to_string())
}

/// The trimmed key, the raw value, and the byte index of `=` for an entry line.
fn entry_parts(content: &[u8]) -> Option<(&str, &str, usize)> {
    let text = std::str::from_utf8(content).ok()?;
    let trimmed = text.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
        return None;
    }
    let eq = text.find('=')?;
    Some((text[..eq].trim(), &text[eq + 1..], eq))
}

/// Split a value at an inline `#` comment. A `#` only starts a comment at the
/// beginning of the value or after whitespace, so it can still appear inside a
/// token.
fn split_inline_comment(value: &str) -> (&str, &str) {
    let bytes = value.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'#' && (index == 0 || bytes[index - 1].is_ascii_whitespace()) {
            return (&value[..index], &value[index..]);
        }
    }
    (value, "")
}

/// The non-empty semicolon-separated tokens of a value, comment removed.
fn value_tokens(value: &str) -> Vec<&str> {
    split_inline_comment(value)
        .0
        .split(';')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect()
}

fn validate_mime(mime: &str) -> Result<()> {
    if mime.is_empty() {
        bail!("Invalid MIME type: it is empty.");
    }
    if mime
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
        || mime.contains([';', '='])
    {
        bail!("Invalid MIME type: it contains a forbidden character.");
    }
    let mut parts = mime.split('/');
    let Some(major) = parts.next() else {
        bail!("Invalid MIME type: it has no slash.");
    };
    let Some(minor) = parts.next() else {
        bail!("Invalid MIME type: it has no slash.");
    };
    if major.is_empty() || minor.is_empty() || parts.next().is_some() {
        bail!("Invalid MIME type: it must contain exactly one non-empty slash.");
    }
    Ok(())
}

/// Conservative shared predicate for desktop IDs. The writer and discovery
/// both use it so neither accepts an ID the other would filter.
pub(crate) fn desktop_id_problem(desktop_id: &str) -> Option<&'static str> {
    if desktop_id.is_empty() {
        return Some("it is empty");
    }
    if desktop_id.trim() != desktop_id {
        return Some("it has leading or trailing whitespace");
    }
    if desktop_id.chars().any(char::is_whitespace) {
        return Some("it contains whitespace");
    }
    if desktop_id.chars().any(char::is_control) {
        return Some("it contains a control character");
    }
    if desktop_id.contains([';', '/', '#']) || desktop_id.contains("..") {
        return Some("it contains an unsafe character");
    }
    let Some(stem) = desktop_id.strip_suffix(".desktop") else {
        return Some("it must end with .desktop");
    };
    if stem.is_empty() {
        return Some("the name before .desktop is empty");
    }
    None
}

fn validate_desktop_id(desktop_id: &str) -> Result<()> {
    if let Some(problem) = desktop_id_problem(desktop_id) {
        bail!("Invalid desktop ID: {problem}.");
    }
    Ok(())
}

/// Move `desktop_id` to the front of an entry's value, keeping fallback IDs,
/// the surrounding whitespace, an inline comment, and the presence or absence
/// of a trailing semicolon.
fn rewrite_value(content: &[u8], desktop_id: &str) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(content) else {
        return content.to_vec();
    };
    let Some(eq) = text.find('=') else {
        return content.to_vec();
    };
    let prefix = &text[..=eq];
    let after = &text[eq + 1..];
    let leading_len = after.len() - after.trim_start().len();
    let leading = &after[..leading_len];
    let (body, comment) = split_inline_comment(&after[leading_len..]);
    let core = body.trim_end();
    let gap = &body[core.len()..];
    let semicolon = core.ends_with(';');
    let mut tokens = value_tokens(core);
    if tokens.len() > 1 {
        tokens.retain(|token| *token != desktop_id);
        tokens.insert(0, desktop_id);
    } else {
        // A lone default has no fallback IDs to keep; replace it.
        tokens = vec![desktop_id];
    }
    let mut value = tokens.join(";");
    if semicolon {
        value.push(';');
    }
    format!("{prefix}{leading}{value}{gap}{comment}").into_bytes()
}

/// Remove `desktop_id` from a semicolon-separated list. Returns `None` when the
/// list does not contain it; an empty result keeps the `key=` line.
fn remove_token(value: &str, desktop_id: &str) -> Option<String> {
    let mut tokens = Vec::new();
    let mut start = 0;
    for (index, byte) in value.bytes().enumerate() {
        if byte != b';' {
            continue;
        }
        push_token(value, start, index, &mut tokens);
        start = index + 1;
    }
    push_token(value, start, value.len(), &mut tokens);

    let (token_start, token_end) = tokens
        .into_iter()
        .find(|(start, end)| &value[*start..*end] == desktop_id)?;
    let mut remove_start = token_start;
    let mut remove_end = token_end;
    if let Some(semicolon) = value[token_end..].find(';') {
        remove_end = token_end + semicolon + 1;
        while remove_end < value.len() && value.as_bytes()[remove_end] == b' ' {
            remove_end += 1;
        }
    } else if let Some(semicolon) = value[..token_start].rfind(';') {
        remove_start = semicolon;
    }
    let rebuilt = format!("{}{}", &value[..remove_start], &value[remove_end..]);
    Some(if rebuilt.trim().is_empty() {
        String::new()
    } else {
        rebuilt
    })
}

fn push_token(value: &str, start: usize, end: usize, tokens: &mut Vec<(usize, usize)>) {
    let raw = &value[start..end];
    let token = raw.trim();
    if let Some(offset) = raw.find(token)
        && !token.is_empty()
    {
        tokens.push((start + offset, start + offset + token.len()));
    }
}

fn insertion_index(lines: &[Line], start: usize, end: usize) -> usize {
    let mut index = end;
    while index > start + 1 && lines[index - 1].is_blank() {
        index -= 1;
    }
    index
}

/// A `mimeapps.list` file with its resolved target and last-known bytes.
pub struct MimeAppsFile {
    path: PathBuf,
    list: MimeAppsList,
    published: Option<Vec<u8>>,
    mode: u32,
}

impl MimeAppsFile {
    pub fn load(path: &Path) -> Result<Self> {
        let (_, published, mode) = inspect_target(path)?;
        let list = MimeAppsList::parse(published.as_deref().unwrap_or_default());
        Ok(Self {
            path: path.to_path_buf(),
            list,
            published,
            mode,
        })
    }

    pub fn load_user() -> Result<Self> {
        Self::load(&user_list_path()?)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn exists(&self) -> bool {
        self.published.is_some()
    }

    pub fn list(&self) -> &MimeAppsList {
        &self.list
    }

    /// Reload from disk after an undo (or any external write). A stale object
    /// still holds the pre-undo bytes, so a later save would be refused as
    /// changed; callers must reload before using the file again.
    pub fn reload(&mut self) -> Result<()> {
        let (_, published, mode) = inspect_target(&self.path)?;
        self.list = MimeAppsList::parse(published.as_deref().unwrap_or_default());
        self.published = published;
        self.mode = mode;
        Ok(())
    }

    pub fn default_for(&self, mime: &str) -> Option<&str> {
        self.list.default_for(mime)
    }

    pub fn set_default(&mut self, mime: &str, desktop_id: &str) -> Result<()> {
        self.list.set_default(mime, desktop_id)
    }

    /// Set the default and keep the previous first token as a fallback.
    ///
    /// The Default Apps page chooses one application for a whole category. A
    /// previous default stays in the value so the XDG fallback order still names
    /// it if the chosen application cannot open that type. Existing fallbacks are
    /// unchanged and a repeated choice does not duplicate the token.
    pub fn set_default_keeping_previous(&mut self, mime: &str, desktop_id: &str) -> Result<()> {
        // An old value can be hand-written and malformed. Keep it out of the
        // fallback append before mutating: the chosen default must still win, and
        // an invalid token must not fail the whole selection after `set_default`
        // has already changed the in-memory list.
        let previous = self
            .default_for(mime)
            .map(str::to_string)
            .filter(|previous| previous != desktop_id && desktop_id_problem(previous).is_none());
        self.set_default(mime, desktop_id)?;
        if let Some(previous) = previous
            && !self
                .list
                .default_tokens(mime)
                .any(|token| token == previous)
        {
            self.list.append_default_fallback(mime, &previous)?;
        }
        Ok(())
    }

    pub fn save(&mut self) -> Result<MimeAppsUndo> {
        self.list.validate_writable()?;
        let (target, current, stored_mode) = inspect_target(&self.path)?;
        if current != self.published {
            bail!(
                "{} changed on disk since Vespera loaded it; reload before saving.",
                self.path.display()
            );
        }
        let existed = current.is_some();
        let (mode, previous) = match current {
            Some(bytes) => {
                let metadata = fs::metadata(&target)
                    .with_context(|| format!("Could not inspect {}", target.display()))?;
                let mode = metadata.permissions().mode() & 0o777;
                if mode & 0o222 == 0 {
                    bail!("{} is read-only.", target.display());
                }
                // Catch permissions the mode bits cannot see without truncating.
                fs::OpenOptions::new()
                    .write(true)
                    .open(&target)
                    .with_context(|| format!("{} is not writable.", target.display()))?;
                (mode, bytes)
            }
            None => (stored_mode, Vec::new()),
        };
        let rendered = self.list.render();
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Could not create {}", parent.display()))?;
        }
        if existed {
            let backup = backup_root_result()?;
            write_private_file(&backup.join(backup_name(&target)), &previous)?;
        }
        atomic_replace_bytes(&target, &rendered, Some(mode))?;
        self.published = Some(rendered.clone());
        self.mode = mode;
        Ok(MimeAppsUndo {
            target,
            previous,
            saved: rendered,
            mode,
            created: !existed,
        })
    }
}

/// One successful save, enough to undo it without re-reading the old value.
pub struct MimeAppsUndo {
    target: PathBuf,
    previous: Vec<u8>,
    saved: Vec<u8>,
    mode: u32,
    created: bool,
}

impl MimeAppsUndo {
    pub fn previous_bytes(&self) -> &[u8] {
        &self.previous
    }

    /// Undo the save. After this succeeds, call [`MimeAppsFile::reload`] before
    /// using the file object again; it still holds the saved bytes, so a stale
    /// save would be refused as changed. The page must reload, never save a
    /// stale object.
    pub fn restore(&self) -> Result<()> {
        let metadata = match fs::metadata(&self.target) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("Could not inspect {}", self.target.display()));
            }
        };
        if let Some(metadata) = &metadata
            && !metadata.file_type().is_file()
        {
            bail!("{} is not a regular file.", self.target.display());
        }
        let current = match &metadata {
            Some(_) => Some(
                fs::read(&self.target)
                    .with_context(|| format!("Could not read {}", self.target.display()))?,
            ),
            None => None,
        };
        if current.as_deref() != Some(self.saved.as_slice()) {
            bail!(
                "{} changed on disk since Vespera saved it; reload before undoing.",
                self.target.display()
            );
        }
        if let Some(metadata) = &metadata {
            let mode = metadata.permissions().mode() & 0o777;
            if mode & 0o222 == 0 {
                bail!(
                    "{} is read-only; undo cannot replace it.",
                    self.target.display()
                );
            }
            fs::OpenOptions::new()
                .write(true)
                .open(&self.target)
                .with_context(|| format!("{} is not writable.", self.target.display()))?;
        }
        let backup = backup_root_result()?;
        write_private_file(&backup.join(backup_name(&self.target)), &self.saved)?;
        if self.created {
            match fs::remove_file(&self.target) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error)
                    .with_context(|| format!("Could not remove {}", self.target.display())),
            }
        } else {
            atomic_replace_bytes(&self.target, &self.previous, Some(self.mode))
        }
    }
}

/// `$XDG_CONFIG_HOME/<desktop>-mimeapps.list` when it exists, else
/// `$XDG_CONFIG_HOME/mimeapps.list`.
pub fn user_list_path() -> Result<PathBuf> {
    let config_home = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => {
            let home = std::env::var_os("HOME")
                .context("Could not resolve HOME for the mimeapps list.")?;
            PathBuf::from(home).join(".config")
        }
    };
    if let Some(candidate) = desktop_candidate(&config_home)
        && candidate.exists()
    {
        return Ok(candidate);
    }
    Ok(config_home.join("mimeapps.list"))
}

/// The first `XDG_CURRENT_DESKTOP` component as a safe file stem inside
/// `config_home`. A missing, empty, or path-like component falls back.
fn desktop_candidate(config_home: &Path) -> Option<PathBuf> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok()?;
    let name = desktop.split(':').next()?.to_lowercase();
    if name.is_empty() || name == ".." || name.contains(['/', '\\']) {
        return None;
    }
    let candidate = config_home.join(format!("{name}-mimeapps.list"));
    (candidate.parent() == Some(config_home)).then_some(candidate)
}

struct ResolvedTarget {
    path: PathBuf,
    via_symlink: bool,
}

/// Follow every symlink so the write replaces the real file, not the link.
fn resolve_target(path: &Path) -> Result<ResolvedTarget> {
    let mut current = path.to_path_buf();
    let mut visited = HashSet::new();
    let mut via_symlink = false;
    for _ in 0..40 {
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                via_symlink = true;
                if !visited.insert(current.clone()) {
                    bail!(
                        "Could not resolve {} because it has a symbolic link loop.",
                        path.display()
                    );
                }
                let link = fs::read_link(&current)
                    .with_context(|| format!("Could not read {}", current.display()))?;
                current = if link.is_absolute() {
                    link
                } else {
                    current
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join(link)
                };
            }
            Ok(_) => {
                return Ok(ResolvedTarget {
                    path: current,
                    via_symlink,
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(ResolvedTarget {
                    path: current,
                    via_symlink,
                });
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("Could not inspect {}", current.display()));
            }
        }
    }
    bail!(
        "Could not resolve {} because it has too many symbolic links.",
        path.display()
    )
}

/// Resolve a path and stat it before reading, so a dangling symlink or a
/// non-regular target is rejected without blocking.
fn inspect_target(path: &Path) -> Result<(PathBuf, Option<Vec<u8>>, u32)> {
    let target = resolve_target(path)?;
    match fs::metadata(&target.path) {
        Ok(metadata) => {
            if !metadata.file_type().is_file() {
                bail!("{} is not a regular file.", target.path.display());
            }
            let bytes = fs::read(&target.path)
                .with_context(|| format!("Could not read {}", target.path.display()))?;
            Ok((
                target.path,
                Some(bytes),
                metadata.permissions().mode() & 0o777,
            ))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if target.via_symlink {
                bail!("{} is a dangling symbolic link.", path.display());
            }
            Ok((target.path, None, DEFAULT_MODE))
        }
        Err(error) => {
            Err(error).with_context(|| format!("Could not inspect {}", target.path.display()))
        }
    }
}

fn backup_name(target: &Path) -> String {
    target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mimeapps.list")
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fs;
    use std::os::unix::fs::{FileTypeExt, PermissionsExt, symlink};
    use std::path::{Path, PathBuf};

    use super::{MimeAppsFile, MimeAppsList, user_list_path};
    use crate::test_support::TempHome;

    fn rendered(list: &MimeAppsList) -> String {
        String::from_utf8(list.render()).expect("mimeapps.list output is UTF-8")
    }

    fn assert_renders(list: &MimeAppsList, expected: &str) {
        assert_eq!(rendered(list), expected);
    }

    fn parsed(bytes: &[u8]) -> MimeAppsList {
        MimeAppsList::parse(bytes)
    }

    fn write(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    fn entry_names(directory: &Path) -> Vec<String> {
        let mut names = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect::<Vec<String>>();
        names.sort();
        names
    }

    fn backup_files(state: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        collect_files(&state.join("vespera").join("backups"), &mut files);
        files.sort();
        files
    }

    fn collect_files(directory: &Path, files: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_files(&path, files);
            } else {
                files.push(path);
            }
        }
    }

    fn count_occurrences(haystack: &[u8], needle: &[u8]) -> usize {
        haystack
            .windows(needle.len())
            .filter(|window| *window == needle)
            .count()
    }

    fn set_default_ok(list: &mut MimeAppsList, mime: &str, desktop_id: &str) {
        list.set_default(mime, desktop_id).unwrap();
    }

    fn set_default_error(list: &mut MimeAppsList, mime: &str, desktop_id: &str) -> String {
        match list.set_default(mime, desktop_id) {
            Ok(()) => panic!("set_default must reject {mime:?} / {desktop_id:?}"),
            Err(error) => format!("{error}"),
        }
    }

    fn file_set_default_ok(file: &mut MimeAppsFile, mime: &str, desktop_id: &str) {
        file.set_default(mime, desktop_id).unwrap();
    }

    fn file_set_default_error(file: &mut MimeAppsFile, mime: &str, desktop_id: &str) -> String {
        match file.set_default(mime, desktop_id) {
            Ok(()) => panic!("MimeAppsFile::set_default must reject {mime:?} / {desktop_id:?}"),
            Err(error) => format!("{error}"),
        }
    }

    fn save_error(file: &mut MimeAppsFile) -> String {
        match file.save() {
            Ok(_) => panic!("save must refuse an unsafe list"),
            Err(error) => format!("{error}"),
        }
    }

    fn file_set_default_keeping_previous_ok(file: &mut MimeAppsFile, mime: &str, desktop_id: &str) {
        file.set_default_keeping_previous(mime, desktop_id).unwrap();
    }

    fn file_set_default_keeping_previous_error(
        file: &mut MimeAppsFile,
        mime: &str,
        desktop_id: &str,
    ) -> String {
        match file.set_default_keeping_previous(mime, desktop_id) {
            Ok(()) => panic!("set_default_keeping_previous must reject {mime:?} / {desktop_id:?}"),
            Err(error) => format!("{error}"),
        }
    }

    #[test]
    fn render_preserves_comments_blank_lines_group_order_and_unknown_groups() {
        let bytes = b"# mimeapps.list\n\
# hand-written\n\
\n\
[Default Applications]\n\
text/html=firefox.desktop;chromium.desktop;\n\
\n\
[Added Associations]\n\
text/html=chromium.desktop\n\
\n\
[X-Custom]\n\
weird = 'kept'\n";
        let list = parsed(bytes);
        assert_renders(
            &list,
            "# mimeapps.list\n\
# hand-written\n\
\n\
[Default Applications]\n\
text/html=firefox.desktop;chromium.desktop;\n\
\n\
[Added Associations]\n\
text/html=chromium.desktop\n\
\n\
[X-Custom]\n\
weird = 'kept'\n",
        );
    }

    #[test]
    fn render_preserves_crlf_line_endings() {
        let bytes = b"[Default Applications]\r\n\
text/html=firefox.desktop;\r\n\
\r\n\
[Added Associations]\r\n\
text/html=chromium.desktop;\r\n";
        let list = parsed(bytes);
        assert_renders(
            &list,
            "[Default Applications]\r\n\
text/html=firefox.desktop;\r\n\
\r\n\
[Added Associations]\r\n\
text/html=chromium.desktop;\r\n",
        );
    }

    #[test]
    fn render_preserves_a_missing_trailing_newline() {
        let list = parsed(b"[Default Applications]\ntext/html=firefox.desktop;");
        assert_renders(&list, "[Default Applications]\ntext/html=firefox.desktop;");
    }

    #[test]
    fn render_preserves_an_empty_list() {
        let list = parsed(b"");
        assert_renders(&list, "");
    }

    #[test]
    fn default_for_returns_the_first_desktop_id_of_an_entry() {
        let list = parsed(
            b"[Default Applications]\n\
text/html=first.desktop;second.desktop;\n\
image/png=png.desktop\n\
application/pdf=pdf.desktop;\n",
        );
        assert_eq!(list.default_for("text/html"), Some("first.desktop"));
        assert_eq!(list.default_for("image/png"), Some("png.desktop"));
        assert_eq!(list.default_for("application/pdf"), Some("pdf.desktop"));
        assert_eq!(list.default_for("text/plain"), None);
    }

    #[test]
    fn default_for_trims_whitespace_around_keys_and_values() {
        let list =
            parsed(b"[Default Applications]\n text/html = first.desktop ; second.desktop;\n");
        assert_eq!(list.default_for("text/html"), Some("first.desktop"));
    }

    #[test]
    fn default_tokens_lists_all_fallbacks_while_default_for_returns_the_first() {
        let list = parsed(b"[Default Applications]\ntext/html=uninstalled.desktop;zen.desktop;\n");
        assert_eq!(
            list.default_for("text/html"),
            Some("uninstalled.desktop"),
            "default_for must keep returning the raw first token"
        );
        assert_eq!(
            list.default_tokens("text/html").collect::<Vec<_>>(),
            vec!["uninstalled.desktop", "zen.desktop"]
        );
        assert!(list.default_tokens("text/plain").next().is_none());
    }

    #[test]
    fn file_exposes_the_loaded_list_without_re_reading_the_path() {
        let home = TempHome::with_config("mimeapps-list-accessor");
        let path = home.config_home().join("mimeapps.list");
        write(
            &path,
            b"[Default Applications]\ntext/html=firefox.desktop;chromium.desktop;\n",
        );

        let file = MimeAppsFile::load(&path).unwrap();

        assert_eq!(
            file.list().default_for("text/html"),
            Some("firefox.desktop")
        );
        assert_eq!(
            file.list().default_tokens("text/html").collect::<Vec<_>>(),
            vec!["firefox.desktop", "chromium.desktop"]
        );
    }

    #[test]
    fn set_default_updates_an_existing_line_in_place() {
        let mut list = parsed(
            b"# Defaults\n\
[Default Applications]\n\
# web\n\
text/html=old.desktop;\n\
# files\n\
inode/directory=files.desktop\n",
        );
        set_default_ok(&mut list, "text/html", "new.desktop");
        assert_renders(
            &list,
            "# Defaults\n\
[Default Applications]\n\
# web\n\
text/html=new.desktop;\n\
# files\n\
inode/directory=files.desktop\n",
        );
    }

    #[test]
    fn set_default_updates_the_default_group_after_an_unknown_group() {
        let mut list = parsed(
            b"[X-Custom]\n\
text/html=evil.desktop;\n\
\n\
[Default Applications]\n\
text/html=old.desktop;\n",
        );
        set_default_ok(&mut list, "text/html", "new.desktop");
        assert_renders(
            &list,
            "[X-Custom]\n\
text/html=evil.desktop;\n\
\n\
[Default Applications]\n\
text/html=new.desktop;\n",
        );
    }

    #[test]
    fn set_default_keeps_an_existing_trailing_semicolon() {
        let mut list = parsed(b"[Default Applications]\ntext/html=old.desktop;\n");
        set_default_ok(&mut list, "text/html", "new.desktop");
        assert_renders(&list, "[Default Applications]\ntext/html=new.desktop;\n");
    }

    #[test]
    fn set_default_does_not_add_a_missing_trailing_semicolon() {
        let mut list = parsed(b"[Default Applications]\ntext/html=old.desktop\n");
        set_default_ok(&mut list, "text/html", "new.desktop");
        assert_renders(&list, "[Default Applications]\ntext/html=new.desktop\n");
    }

    #[test]
    fn set_default_prepends_a_new_id_and_preserves_fallbacks() {
        let mut list = parsed(b"[Default Applications]\ntext/html=first.desktop;second.desktop;\n");
        set_default_ok(&mut list, "text/html", "chosen.desktop");
        assert_renders(
            &list,
            "[Default Applications]\ntext/html=chosen.desktop;first.desktop;second.desktop;\n",
        );
    }

    #[test]
    fn set_default_moves_an_existing_id_to_the_front_without_dropping_fallbacks() {
        let mut list =
            parsed(b"[Default Applications]\ntext/html=firefox.desktop;chromium.desktop;\n");
        set_default_ok(&mut list, "text/html", "chromium.desktop");
        assert_renders(
            &list,
            "[Default Applications]\ntext/html=chromium.desktop;firefox.desktop;\n",
        );
    }

    #[test]
    fn set_default_preserves_an_inline_trailing_comment() {
        let mut list = parsed(b"[Default Applications]\ntext/html=firefox.desktop # keep\n");
        assert_eq!(list.default_for("text/html"), Some("firefox.desktop"));
        assert_eq!(
            list.default_tokens("text/html").collect::<Vec<_>>(),
            vec!["firefox.desktop"]
        );
        set_default_ok(&mut list, "text/html", "chromium.desktop");
        assert_renders(
            &list,
            "[Default Applications]\ntext/html=chromium.desktop # keep\n",
        );
    }

    #[test]
    fn set_default_inserts_a_missing_key_at_the_end_of_the_group() {
        let mut list = parsed(
            b"[Default Applications]\n\
text/html=browser.desktop;\n\
\n\
[Added Associations]\n\
text/html=other.desktop;\n",
        );
        set_default_ok(&mut list, "application/pdf", "pdf.desktop");
        assert_renders(
            &list,
            "[Default Applications]\n\
text/html=browser.desktop;\n\
application/pdf=pdf.desktop\n\
\n\
[Added Associations]\n\
text/html=other.desktop;\n",
        );
    }

    #[test]
    fn set_default_creates_the_group_at_the_end_when_absent() {
        let mut list = parsed(
            b"# header\n\
[Added Associations]\n\
text/html=other.desktop;\n",
        );
        set_default_ok(&mut list, "text/html", "browser.desktop");
        assert_renders(
            &list,
            "# header\n\
[Added Associations]\n\
text/html=other.desktop;\n\
\n\
[Default Applications]\n\
text/html=browser.desktop\n",
        );
    }

    #[test]
    fn set_default_does_not_duplicate_a_key_or_reorder_other_keys() {
        let mut list = parsed(
            b"[Default Applications]\n\
text/html=old.desktop;\n\
application/pdf=pdf.desktop;\n",
        );
        set_default_ok(&mut list, "text/html", "first.desktop");
        set_default_ok(&mut list, "text/html", "second.desktop");
        assert_renders(
            &list,
            "[Default Applications]\n\
text/html=second.desktop;\n\
application/pdf=pdf.desktop;\n",
        );
    }

    #[test]
    fn set_default_leaves_added_associations_and_unknown_groups_untouched() {
        let mut list = parsed(
            b"[Default Applications]\n\
text/html=old.desktop;\n\
\n\
[Added Associations]\n\
text/html=other.desktop;third.desktop;\n\
\n\
[X-Custom]\n\
weird = 'kept'\n",
        );
        set_default_ok(&mut list, "text/html", "new.desktop");
        assert_renders(
            &list,
            "[Default Applications]\n\
text/html=new.desktop;\n\
\n\
[Added Associations]\n\
text/html=other.desktop;third.desktop;\n\
\n\
[X-Custom]\n\
weird = 'kept'\n",
        );
    }

    #[test]
    fn set_default_removes_the_chosen_app_from_removed_associations() {
        let mut list = parsed(
            b"[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=evince.desktop;okular.desktop;xpdf.desktop;\n",
        );
        set_default_ok(&mut list, "application/pdf", "okular.desktop");
        assert_renders(
            &list,
            "[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=evince.desktop;xpdf.desktop;\n",
        );
    }

    #[test]
    fn set_default_keeps_an_empty_removed_association_line() {
        let mut list = parsed(
            b"[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=okular.desktop;\n",
        );
        set_default_ok(&mut list, "application/pdf", "okular.desktop");
        assert_renders(
            &list,
            "[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=\n",
        );
    }

    #[test]
    fn set_default_preserves_crlf_when_updating_a_line() {
        let mut list = parsed(b"[Default Applications]\r\ntext/html=old.desktop;\r\n");
        set_default_ok(&mut list, "text/html", "new.desktop");
        assert_renders(
            &list,
            "[Default Applications]\r\ntext/html=new.desktop;\r\n",
        );
    }

    #[test]
    fn set_default_preserves_crlf_when_inserting_a_line() {
        let mut list = parsed(b"[Default Applications]\r\ntext/html=old.desktop;\r\n");
        set_default_ok(&mut list, "application/pdf", "pdf.desktop");
        assert_renders(
            &list,
            "[Default Applications]\r\n\
text/html=old.desktop;\r\n\
application/pdf=pdf.desktop\r\n",
        );
    }

    #[test]
    fn set_default_rejects_invalid_mime_types_without_mutating_the_list() {
        let mut list = parsed(b"[Default Applications]\ntext/html=firefox.desktop;\n");
        let before = list.render();
        for mime in [
            "",
            "text",
            "text/",
            "/html",
            "text/html/extra",
            "text /html",
            "text/ht ml",
            "text/\thtml",
            "text/html;",
            "text/html=",
            "text/\u{7f}html",
            "text/html\n",
        ] {
            let message = set_default_error(&mut list, mime, "firefox.desktop").to_lowercase();
            assert!(
                message.contains("mime"),
                "unexpected error for {mime:?}: {message}"
            );
            assert_eq!(
                list.render(),
                before,
                "rejecting {mime:?} must not mutate the list"
            );
        }
    }

    #[test]
    fn set_default_rejects_invalid_desktop_ids_without_mutating_the_list() {
        let mut list = parsed(b"[Default Applications]\ntext/html=firefox.desktop;\n");
        let before = list.render();
        for desktop_id in [
            "",
            ".desktop",
            "firefox",
            " firefox.desktop",
            "firefox.desktop ",
            "firefox.desktop\n",
            "firefox\t.desktop",
            "firefox\u{7f}.desktop",
            "firefox;.desktop",
            "evil/desktop.desktop",
            "../evil.desktop",
            "evil..desktop",
            "a..b.desktop",
        ] {
            let message = set_default_error(&mut list, "text/html", desktop_id).to_lowercase();
            assert!(
                message.contains("desktop"),
                "unexpected error for {desktop_id:?}: {message}"
            );
            assert_eq!(
                list.render(),
                before,
                "rejecting {desktop_id:?} must not mutate the list"
            );
        }
    }

    #[test]
    fn set_default_rejects_conservative_desktop_id_shapes_without_writing() {
        let hostile = [
            "foo # bar.desktop",
            "foo#bar.desktop",
            " foo.desktop",
            "foo .desktop",
            "..foo.desktop",
            "foo..desktop",
            "foo;bar.desktop",
            "control\u{7f}.desktop",
            "evil\ntext.desktop",
        ];
        let home = TempHome::with_config("mimeapps-hostile-desktop-ids");
        let path = home.config_home().join("mimeapps.list");
        let original = b"[Default Applications]\ntext/html=firefox.desktop;\n";
        write(&path, original);

        let mut list = parsed(original);
        let before = list.render();
        for desktop_id in hostile {
            let message = set_default_error(&mut list, "text/html", desktop_id).to_lowercase();
            assert!(
                message.contains("desktop"),
                "unexpected error for {desktop_id:?}: {message}"
            );
            assert_eq!(
                list.render(),
                before,
                "rejecting {desktop_id:?} must not mutate the list"
            );
        }

        let mut file = MimeAppsFile::load(&path).unwrap();
        for desktop_id in hostile {
            let message = file_set_default_error(&mut file, "text/html", desktop_id).to_lowercase();
            assert!(
                message.contains("desktop"),
                "unexpected error for {desktop_id:?}: {message}"
            );
            assert_eq!(
                fs::read(&path).unwrap(),
                original.to_vec(),
                "rejecting {desktop_id:?} must not write"
            );
        }
    }

    #[test]
    fn set_default_accepts_valid_desktop_id_shapes() {
        for desktop_id in [
            "com.discordapp.Discord.desktop",
            "dev.noctalia.luciole.desktop",
        ] {
            let mut list = parsed(b"[Default Applications]\n");
            set_default_ok(&mut list, "text/html", desktop_id);
            assert_eq!(list.default_for("text/html"), Some(desktop_id));
        }
    }

    #[test]
    fn invalid_input_never_writes_or_mutates_a_loaded_file() {
        let home = TempHome::with_config("mimeapps-invalid-input");
        let path = home.config_home().join("mimeapps.list");
        let original = b"[Default Applications]\ntext/html=firefox.desktop;\n";
        write(&path, original);

        let mut file = MimeAppsFile::load(&path).unwrap();
        let before_list = file.list().render();
        assert!(
            !file_set_default_error(&mut file, "", "firefox.desktop").is_empty(),
            "an empty MIME must fail"
        );
        assert!(
            !file_set_default_error(&mut file, "text/html", "../evil.desktop").is_empty(),
            "a traversing desktop ID must fail"
        );

        assert_eq!(fs::read(&path).unwrap(), original.to_vec());
        assert_eq!(file.list().render(), before_list);
        assert_eq!(entry_names(home.config_home()), vec!["mimeapps.list"]);
    }

    #[test]
    fn set_default_refuses_duplicate_default_groups() {
        let bytes = b"[Default Applications]\n\
text/html=a.desktop;\n\
[Default Applications]\n\
image/png=b.desktop;\n";
        let mut list = parsed(bytes);
        let message = set_default_error(&mut list, "text/html", "c.desktop").to_lowercase();
        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(list.render(), bytes.to_vec());
        assert_eq!(
            count_occurrences(&list.render(), b"[Default Applications]"),
            2,
            "the refusal must not create another group"
        );
    }

    #[test]
    fn save_refuses_duplicate_default_groups() {
        let home = TempHome::with_config("mimeapps-duplicate-groups");
        let path = home.config_home().join("mimeapps.list");
        let bytes = b"[Default Applications]\n\
text/html=a.desktop;\n\
[Default Applications]\n\
image/png=b.desktop;\n";
        write(&path, bytes);

        let mut file = MimeAppsFile::load(&path).unwrap();
        let message = save_error(&mut file).to_lowercase();

        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(fs::read(&path).unwrap(), bytes.to_vec());
    }

    #[test]
    fn set_default_refuses_a_duplicate_target_key() {
        let bytes = b"[Default Applications]\n\
text/html=a.desktop;\n\
text/html=b.desktop;\n";
        let mut list = parsed(bytes);
        let message = set_default_error(&mut list, "text/html", "c.desktop").to_lowercase();
        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(list.render(), bytes.to_vec());
    }

    #[test]
    fn save_refuses_a_duplicate_target_key() {
        let home = TempHome::with_config("mimeapps-duplicate-key");
        let path = home.config_home().join("mimeapps.list");
        let bytes = b"[Default Applications]\n\
text/html=a.desktop;\n\
text/html=b.desktop;\n";
        write(&path, bytes);

        let mut file = MimeAppsFile::load(&path).unwrap();
        let message = save_error(&mut file).to_lowercase();

        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(fs::read(&path).unwrap(), bytes.to_vec());
    }

    #[test]
    fn bom_files_fail_closed_without_duplicating_the_group_or_key() {
        let home = TempHome::with_config("mimeapps-bom");
        let path = home.config_home().join("mimeapps.list");
        let bytes = b"\xef\xbb\xbf[Default Applications]\ntext/html=firefox.desktop;\n";
        write(&path, bytes);

        let mut list = parsed(bytes);
        assert_eq!(list.render(), bytes.to_vec(), "parse must keep the BOM");
        let message = set_default_error(&mut list, "text/html", "chromium.desktop").to_lowercase();
        assert!(
            message.contains("bom") || message.contains("byte"),
            "unexpected error: {message}"
        );
        let rendered = list.render();
        assert_eq!(rendered, bytes.to_vec());
        assert_eq!(count_occurrences(&rendered, b"[Default Applications]"), 1);
        assert_eq!(count_occurrences(&rendered, b"text/html"), 1);

        let mut file = MimeAppsFile::load(&path).unwrap();
        let message = save_error(&mut file).to_lowercase();
        assert!(
            message.contains("bom") || message.contains("byte"),
            "unexpected error: {message}"
        );
        assert_eq!(fs::read(&path).unwrap(), bytes.to_vec());
    }

    #[test]
    fn non_utf8_bytes_fail_closed_for_set_default_and_save() {
        let home = TempHome::with_config("mimeapps-non-utf8");
        let path = home.config_home().join("mimeapps.list");
        let bytes = b"[Default Applications]\ntext/html=\xff\xfe;\n";
        write(&path, bytes);

        let mut list = parsed(bytes);
        assert_eq!(list.render(), bytes.to_vec(), "parse must keep the bytes");
        let message = set_default_error(&mut list, "text/html", "firefox.desktop").to_lowercase();
        assert!(message.contains("utf"), "unexpected error: {message}");
        assert_eq!(list.render(), bytes.to_vec());

        let mut file = MimeAppsFile::load(&path).unwrap();
        let message = save_error(&mut file).to_lowercase();
        assert!(message.contains("utf"), "unexpected error: {message}");
        assert_eq!(fs::read(&path).unwrap(), bytes.to_vec());
    }

    #[test]
    fn set_default_refuses_duplicate_removed_association_entries() {
        let bytes = b"[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=evince.desktop;\n\
application/pdf=xpdf.desktop;\n";
        let mut list = parsed(bytes);
        let message =
            set_default_error(&mut list, "application/pdf", "okular.desktop").to_lowercase();
        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(list.render(), bytes.to_vec());
    }

    #[test]
    fn save_refuses_duplicate_removed_association_targets() {
        let home = TempHome::with_config("mimeapps-duplicate-removed");
        let path = home.config_home().join("mimeapps.list");
        let bytes = b"[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=evince.desktop;\n\
application/pdf=xpdf.desktop;\n";
        write(&path, bytes);

        let mut file = MimeAppsFile::load(&path).unwrap();
        let message = save_error(&mut file).to_lowercase();

        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(fs::read(&path).unwrap(), bytes.to_vec());
    }

    #[test]
    fn set_default_refuses_a_removed_association_listed_twice() {
        let bytes = b"[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=okular.desktop;okular.desktop;\n";
        let mut list = parsed(bytes);
        let message =
            set_default_error(&mut list, "application/pdf", "okular.desktop").to_lowercase();
        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(list.render(), bytes.to_vec());
    }

    #[test]
    fn save_refuses_a_removed_association_listed_twice() {
        let home = TempHome::with_config("mimeapps-save-removed-twice");
        let path = home.config_home().join("mimeapps.list");
        let bytes = b"[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=okular.desktop;okular.desktop;\n";
        write(&path, bytes);

        let mut file = MimeAppsFile::load(&path).unwrap();
        let message = save_error(&mut file).to_lowercase();

        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(fs::read(&path).unwrap(), bytes.to_vec());
    }

    #[test]
    fn set_default_refuses_duplicate_removed_association_groups() {
        let bytes = b"[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
text/html=firefox.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=okular.desktop;\n";
        let mut list = parsed(bytes);
        let message =
            set_default_error(&mut list, "application/pdf", "okular.desktop").to_lowercase();
        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(list.render(), bytes.to_vec());
        assert_eq!(
            count_occurrences(&list.render(), b"[Removed Associations]"),
            2,
            "the refusal must keep both existing groups"
        );
    }

    #[test]
    fn file_set_default_refuses_duplicate_removed_association_groups() {
        let home = TempHome::with_config("mimeapps-file-duplicate-removed-groups");
        let path = home.config_home().join("mimeapps.list");
        let bytes = b"[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
text/html=firefox.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=okular.desktop;\n";
        write(&path, bytes);

        let mut file = MimeAppsFile::load(&path).unwrap();
        let message =
            file_set_default_error(&mut file, "application/pdf", "okular.desktop").to_lowercase();

        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(fs::read(&path).unwrap(), bytes.to_vec());
    }

    #[test]
    fn save_refuses_duplicate_removed_association_groups() {
        let home = TempHome::with_config("mimeapps-save-duplicate-removed-groups");
        let path = home.config_home().join("mimeapps.list");
        let bytes = b"[Default Applications]\n\
application/pdf=okular.desktop;\n\
\n\
[Removed Associations]\n\
text/html=firefox.desktop;\n\
\n\
[Removed Associations]\n\
application/pdf=okular.desktop;\n";
        write(&path, bytes);

        let mut file = MimeAppsFile::load(&path).unwrap();
        let message = save_error(&mut file).to_lowercase();

        assert!(message.contains("duplicate"), "unexpected error: {message}");
        assert_eq!(fs::read(&path).unwrap(), bytes.to_vec());
    }

    #[test]
    fn save_replaces_the_target_atomically_and_preserves_its_mode() {
        let home = TempHome::with_config("mimeapps-save-mode");
        let path = home.config_home().join("mimeapps.list");
        write(&path, b"[Default Applications]\ntext/html=old.desktop;\n");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        let mut file = MimeAppsFile::load(&path).unwrap();
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        file.save().unwrap();

        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[Default Applications]\ntext/html=new.desktop;\n"
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_eq!(entry_names(home.config_home()), vec!["mimeapps.list"]);
    }

    #[test]
    fn save_creates_a_missing_list_with_the_default_section() {
        let home = TempHome::with_config("mimeapps-create");
        let path = home.config_home().join("mimeapps.list");

        let mut file = MimeAppsFile::load(&path).unwrap();
        assert!(!file.exists(), "the list does not exist yet");
        file_set_default_ok(&mut file, "text/html", "firefox.desktop");
        file.save().unwrap();

        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[Default Applications]\ntext/html=firefox.desktop\n"
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644,
            "a new user list must be created 0644"
        );
        assert_eq!(entry_names(home.config_home()), vec!["mimeapps.list"]);
    }

    #[test]
    fn save_refuses_when_the_file_changed_after_load() {
        let home = TempHome::with_config("mimeapps-freshness");
        let path = home.config_home().join("mimeapps.list");
        write(&path, b"[Default Applications]\ntext/html=old.desktop;\n");

        let mut file = MimeAppsFile::load(&path).unwrap();
        write(&path, b"# changed by someone else\n");
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        let error = match file.save() {
            Ok(_) => panic!("save must refuse a file that changed after load"),
            Err(error) => error,
        };

        let message = format!("{error}");
        assert!(message.contains("changed"), "unexpected error: {message}");
        assert_eq!(
            fs::read(&path).unwrap(),
            b"# changed by someone else\n".to_vec()
        );
        assert_eq!(entry_names(home.config_home()), vec!["mimeapps.list"]);
    }

    #[test]
    fn save_refuses_a_read_only_target_without_touching_it() {
        let home = TempHome::with_config("mimeapps-read-only");
        let path = home.config_home().join("mimeapps.list");
        let original = b"[Default Applications]\ntext/html=old.desktop;\n";
        write(&path, original);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();

        let mut file = MimeAppsFile::load(&path).unwrap();
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        assert!(file.save().is_err(), "a read-only target must fail cleanly");

        assert_eq!(fs::read(&path).unwrap(), original.to_vec());
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o444
        );
        assert_eq!(entry_names(home.config_home()), vec!["mimeapps.list"]);
    }

    #[test]
    fn save_follows_a_symlinked_target_and_keeps_the_link() {
        let home = TempHome::with_config("mimeapps-symlink");
        let real = home.path("real").join("mimeapps.list");
        write(&real, b"[Default Applications]\ntext/html=old.desktop;\n");
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        let link = home.config_home().join("mimeapps.list");
        symlink(&real, &link).unwrap();

        let mut file = MimeAppsFile::load(&link).unwrap();
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        file.save().unwrap();

        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "the symlink must be kept"
        );
        assert_eq!(
            fs::read_to_string(&real).unwrap(),
            "[Default Applications]\ntext/html=new.desktop;\n"
        );
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_eq!(entry_names(home.config_home()), vec!["mimeapps.list"]);
    }

    #[test]
    fn load_rejects_a_dangling_symlink() {
        let home = TempHome::with_config("mimeapps-dangling-symlink");
        let target = home.config_home().join("missing-target.list");
        let link = home.config_home().join("mimeapps.list");
        symlink(&target, &link).unwrap();

        let error = match MimeAppsFile::load(&link) {
            Ok(_) => panic!("a dangling symlink must fail closed"),
            Err(error) => format!("{error}"),
        };

        assert!(!error.is_empty(), "load must explain the rejection");
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "the dangling link must be untouched"
        );
        assert!(!target.exists(), "load must not create the missing target");
    }

    #[test]
    fn load_rejects_a_symlink_loop() {
        let home = TempHome::with_config("mimeapps-symlink-loop");
        let first = home.config_home().join("a.list");
        let second = home.config_home().join("b.list");
        symlink(&second, &first).unwrap();
        symlink(&first, &second).unwrap();

        let error = match MimeAppsFile::load(&first) {
            Ok(_) => panic!("a symlink loop must fail closed"),
            Err(error) => format!("{error}"),
        };

        assert!(!error.is_empty(), "load must explain the rejection");
        assert!(
            fs::symlink_metadata(&first)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(
            fs::symlink_metadata(&second)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn load_rejects_a_fifo_before_reading_and_does_not_block() {
        let home = TempHome::with_config("mimeapps-fifo");
        let fifo = home.config_home().join("mimeapps.list");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo must be available for the FIFO safety test");
        assert!(status.success(), "mkfifo failed");
        assert!(fs::symlink_metadata(&fifo).unwrap().file_type().is_fifo());

        let path = fifo.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let rejected = MimeAppsFile::load(&path).is_err();
            let _ = sender.send(rejected);
        });
        match receiver.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(rejected) => assert!(rejected, "a FIFO target must be rejected"),
            Err(_) => panic!("MimeAppsFile::load blocked on a FIFO"),
        }
        drop(handle);

        assert!(
            fs::symlink_metadata(&fifo).unwrap().file_type().is_fifo(),
            "the FIFO must be untouched"
        );
    }

    #[test]
    fn save_backs_up_the_original_bytes_privately_before_replacing() {
        let home = TempHome::with_config("mimeapps-backup");
        let path = home.config_home().join("mimeapps.list");
        let original = b"# keep me\n[Default Applications]\ntext/html=old.desktop;\n";
        write(&path, original);

        let mut file = MimeAppsFile::load(&path).unwrap();
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        file.save().unwrap();

        let backups = backup_files(home.state());
        assert_eq!(backups.len(), 1, "expected one backup, got {backups:?}");
        assert_eq!(fs::read(&backups[0]).unwrap(), original.to_vec());
        assert_eq!(
            fs::metadata(&backups[0]).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn save_aborts_before_replacing_when_the_backup_cannot_be_written() {
        let home = TempHome::with_config("mimeapps-backup-failure");
        let path = home.config_home().join("mimeapps.list");
        let original = b"[Default Applications]\ntext/html=old.desktop;\n";
        write(&path, original);
        let state = home.state().join("vespera");
        fs::create_dir_all(&state).unwrap();
        write(&state.join("backups"), b"not a directory");

        let mut file = MimeAppsFile::load(&path).unwrap();
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        assert!(file.save().is_err(), "a failed backup must abort the save");

        assert_eq!(fs::read(&path).unwrap(), original.to_vec());
        assert_eq!(entry_names(home.config_home()), vec!["mimeapps.list"]);
    }

    #[test]
    fn consecutive_saves_compare_against_the_last_write() {
        let home = TempHome::with_config("mimeapps-consecutive-saves");
        let path = home.config_home().join("mimeapps.list");
        write(&path, b"[Default Applications]\ntext/html=first.desktop;\n");

        let mut file = MimeAppsFile::load(&path).unwrap();
        file_set_default_ok(&mut file, "text/html", "second.desktop");
        file.save().unwrap();
        file_set_default_ok(&mut file, "text/html", "third.desktop");
        file.save().unwrap();

        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[Default Applications]\ntext/html=third.desktop;\n"
        );
    }

    #[test]
    fn undo_restores_the_previous_bytes_with_another_backup() {
        let home = TempHome::with_config("mimeapps-undo");
        let path = home.config_home().join("mimeapps.list");
        let original = b"[Default Applications]\ntext/html=old.desktop;\n";
        let saved = b"[Default Applications]\ntext/html=new.desktop;\n";
        write(&path, original);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        let mut file = MimeAppsFile::load(&path).unwrap();
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        let undo = file.save().unwrap();

        assert_eq!(undo.previous_bytes(), &original[..]);
        assert_eq!(fs::read(&path).unwrap(), saved.to_vec());

        undo.restore().unwrap();

        assert_eq!(fs::read(&path).unwrap(), original.to_vec());
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        let backups: HashSet<Vec<u8>> = backup_files(home.state())
            .into_iter()
            .map(|backup| fs::read(backup).unwrap())
            .collect();
        assert_eq!(
            backups.len(),
            2,
            "expected a backup before save and before undo, got {backups:?}"
        );
        assert!(
            backups.contains(&original[..]),
            "missing the pre-save backup"
        );
        assert!(backups.contains(&saved[..]), "missing the pre-undo backup");
    }

    #[test]
    fn undo_refuses_after_an_external_change_without_touching_the_target() {
        let home = TempHome::with_config("mimeapps-undo-external");
        let path = home.config_home().join("mimeapps.list");
        write(&path, b"[Default Applications]\ntext/html=old.desktop;\n");

        let mut file = MimeAppsFile::load(&path).unwrap();
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        let undo = file.save().unwrap();
        write(&path, b"# changed externally\n");

        let error = match undo.restore() {
            Ok(()) => panic!("undo must refuse after an external change"),
            Err(error) => format!("{error}"),
        };

        assert!(
            error.to_lowercase().contains("changed"),
            "unexpected error: {error}"
        );
        assert_eq!(fs::read(&path).unwrap(), b"# changed externally\n".to_vec());
    }

    #[test]
    fn undo_removes_a_created_file_and_backs_up_the_saved_bytes() {
        let home = TempHome::with_config("mimeapps-undo-created");
        let path = home.config_home().join("mimeapps.list");
        let saved = b"[Default Applications]\ntext/html=new.desktop\n";

        let mut file = MimeAppsFile::load(&path).unwrap();
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        let undo = file.save().unwrap();
        assert!(path.exists());

        undo.restore().unwrap();

        assert!(!path.exists(), "undo must remove the file it created");
        let backups: Vec<Vec<u8>> = backup_files(home.state())
            .into_iter()
            .map(|backup| fs::read(backup).unwrap())
            .collect();
        assert!(
            backups.contains(&saved.to_vec()),
            "missing the saved-bytes backup"
        );

        file.reload().unwrap();
        assert!(!file.exists(), "reload must observe the removal");
        assert_eq!(file.default_for("text/html"), None);

        file_set_default_ok(&mut file, "text/html", "again.desktop");
        file.save().unwrap();
        assert!(path.exists(), "a post-undo save must create the file again");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[Default Applications]\ntext/html=again.desktop\n"
        );
    }

    #[test]
    fn reload_after_undo_shows_the_previous_default_and_allows_a_new_save() {
        let home = TempHome::with_config("mimeapps-reload-after-undo");
        let path = home.config_home().join("mimeapps.list");
        write(&path, b"[Default Applications]\ntext/html=old.desktop;\n");

        let mut file = MimeAppsFile::load(&path).unwrap();
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        let undo = file.save().unwrap();
        undo.restore().unwrap();
        file.reload().unwrap();

        assert!(file.exists());
        assert_eq!(file.default_for("text/html"), Some("old.desktop"));

        file_set_default_ok(&mut file, "text/html", "third.desktop");
        file.save().unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[Default Applications]\ntext/html=third.desktop;\n"
        );
    }

    #[test]
    fn undo_refuses_a_read_only_target_it_would_replace() {
        let home = TempHome::with_config("mimeapps-undo-read-only");
        let path = home.config_home().join("mimeapps.list");
        let saved = b"[Default Applications]\ntext/html=new.desktop;\n";
        write(&path, b"[Default Applications]\ntext/html=old.desktop;\n");

        let mut file = MimeAppsFile::load(&path).unwrap();
        file_set_default_ok(&mut file, "text/html", "new.desktop");
        let undo = file.save().unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();

        match undo.restore() {
            Ok(()) => panic!("undo must refuse a read-only target"),
            Err(error) => {
                let message = format!("{error}").to_lowercase();
                assert!(
                    message.contains("read-only")
                        || message.contains("writable")
                        || message.contains("permission"),
                    "unexpected error: {error}"
                );
            }
        }

        assert_eq!(fs::read(&path).unwrap(), saved.to_vec());
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o444
        );
    }

    #[test]
    fn user_list_path_prefers_the_lowercase_desktop_specific_file() {
        let mut home = TempHome::with_config("mimeapps-user-path-desktop");
        home.set_env("XDG_CURRENT_DESKTOP", Some("GNOME".into()));
        let desktop_specific = home.config_home().join("gnome-mimeapps.list");
        write(&desktop_specific, b"[Default Applications]\n");

        assert_eq!(user_list_path().unwrap(), desktop_specific);
    }

    #[test]
    fn user_list_path_uses_the_first_desktop_component() {
        let mut home = TempHome::with_config("mimeapps-user-path-components");
        home.set_env("XDG_CURRENT_DESKTOP", Some("GNOME:Unity".into()));
        let gnome = home.config_home().join("gnome-mimeapps.list");
        let unity = home.config_home().join("unity-mimeapps.list");
        write(&gnome, b"[Default Applications]\n");
        write(&unity, b"[Default Applications]\n");

        assert_eq!(user_list_path().unwrap(), gnome);
    }

    #[test]
    fn user_list_path_does_not_fall_through_to_the_second_desktop_component() {
        let mut home = TempHome::with_config("mimeapps-user-path-second-component");
        home.set_env("XDG_CURRENT_DESKTOP", Some("GNOME:Unity".into()));
        write(
            &home.config_home().join("unity-mimeapps.list"),
            b"[Default Applications]\n",
        );

        assert_eq!(
            user_list_path().unwrap(),
            home.config_home().join("mimeapps.list")
        );
    }

    #[test]
    fn user_list_path_never_escapes_config_home_for_unsafe_desktop_values() {
        let mut home = TempHome::with_config("mimeapps-user-path-unsafe");
        for desktop in ["../../evil", "GNOME/../../evil", "..", "GNOME\\..\\evil"] {
            home.set_env("XDG_CURRENT_DESKTOP", Some(desktop.into()));
            let path = user_list_path().unwrap();
            assert_eq!(
                path.parent(),
                Some(home.config_home()),
                "unsafe desktop value {desktop:?} escaped the config home"
            );
            assert_eq!(
                path.file_name().and_then(|name| name.to_str()),
                Some("mimeapps.list"),
                "unsafe desktop value {desktop:?} was used as a candidate"
            );
        }
    }

    #[test]
    fn user_list_path_falls_back_when_the_desktop_specific_file_is_missing() {
        let mut home = TempHome::with_config("mimeapps-user-path-fallback");
        home.set_env("XDG_CURRENT_DESKTOP", Some("GNOME".into()));

        assert_eq!(
            user_list_path().unwrap(),
            home.config_home().join("mimeapps.list")
        );
    }

    #[test]
    fn user_list_path_uses_mimeapps_list_without_xdg_current_desktop() {
        let mut home = TempHome::with_config("mimeapps-user-path-unset");
        home.set_env("XDG_CURRENT_DESKTOP", None);

        assert_eq!(
            user_list_path().unwrap(),
            home.config_home().join("mimeapps.list")
        );
    }

    #[test]
    fn load_user_reads_the_desktop_specific_file_when_present() {
        let mut home = TempHome::with_config("mimeapps-load-user");
        home.set_env("XDG_CURRENT_DESKTOP", Some("KDE".into()));
        let desktop_specific = home.config_home().join("kde-mimeapps.list");
        write(
            &desktop_specific,
            b"[Default Applications]\ntext/html=kde-browser.desktop;\n",
        );
        write(
            &home.config_home().join("mimeapps.list"),
            b"[Default Applications]\ntext/html=generic.desktop;\n",
        );

        let file = MimeAppsFile::load_user().unwrap();
        assert_eq!(file.path(), desktop_specific.as_path());
        assert_eq!(file.default_for("text/html"), Some("kde-browser.desktop"));
    }

    #[test]
    fn set_default_keeping_previous_keeps_a_lone_default_as_a_fallback() {
        let home = TempHome::with_config("mimeapps-keep-previous-lone");
        let path = home.config_home().join("mimeapps.list");
        write(&path, b"[Default Applications]\ntext/html=zen.desktop;\n");
        let mut file = MimeAppsFile::load(&path).unwrap();

        file_set_default_keeping_previous_ok(&mut file, "text/html", "firefox.desktop");

        assert_renders(
            file.list(),
            "[Default Applications]\ntext/html=firefox.desktop;zen.desktop;\n",
        );
    }

    #[test]
    fn set_default_keeping_previous_preserves_comment_whitespace_crlf_and_semicolon_style() {
        let home = TempHome::with_config("mimeapps-keep-previous-format");
        let cases = [
            (
                "semicolon",
                "# keep this comment\n[Default Applications]\n  text/html = zen.desktop; # keep\n",
                "# keep this comment\n[Default Applications]\n  text/html = firefox.desktop;zen.desktop; # keep\n",
            ),
            (
                "no-semicolon",
                "[Default Applications]\ntext/html=zen.desktop # keep\n",
                "[Default Applications]\ntext/html=firefox.desktop;zen.desktop # keep\n",
            ),
            (
                "crlf",
                "[Default Applications]\r\n\ttext/html = zen.desktop;\t# keep\r\n",
                "[Default Applications]\r\n\ttext/html = firefox.desktop;zen.desktop;\t# keep\r\n",
            ),
        ];

        for (name, original, expected) in cases {
            let path = home.config_home().join(format!("{name}.list"));
            write(&path, original.as_bytes());
            let mut file = MimeAppsFile::load(&path).unwrap();

            file_set_default_keeping_previous_ok(&mut file, "text/html", "firefox.desktop");

            assert_renders(file.list(), expected);
            assert_eq!(
                std::fs::read(&path).unwrap(),
                original.as_bytes(),
                "{name}: selecting in memory must not write the file"
            );
        }
    }

    #[test]
    fn set_default_keeping_previous_moves_the_chosen_id_to_the_front_without_duplicates() {
        let home = TempHome::with_config("mimeapps-keep-previous-multi");
        let path = home.config_home().join("mimeapps.list");
        write(
            &path,
            b"[Default Applications]\ntext/html=zen.desktop;chromium.desktop;firefox.desktop; # keep\n",
        );
        let mut file = MimeAppsFile::load(&path).unwrap();

        file_set_default_keeping_previous_ok(&mut file, "text/html", "firefox.desktop");

        assert_renders(
            file.list(),
            "[Default Applications]\ntext/html=firefox.desktop;zen.desktop;chromium.desktop; # keep\n",
        );
        assert_eq!(
            count_occurrences(file.list().render().as_slice(), b"firefox.desktop"),
            1,
            "the chosen ID must not be duplicated"
        );
    }

    #[test]
    fn set_default_keeping_previous_rejects_an_invalid_chosen_id_without_mutating() {
        let home = TempHome::with_config("mimeapps-keep-previous-invalid-chosen");
        let path = home.config_home().join("mimeapps.list");
        let original = b"[Default Applications]\ntext/html=zen.desktop; # keep\n";
        write(&path, original);
        let mut file = MimeAppsFile::load(&path).unwrap();
        let before = file.list().render();

        for desktop_id in ["foo;bar.desktop", "foo bar.desktop", "", "foo"] {
            let message =
                file_set_default_keeping_previous_error(&mut file, "text/html", desktop_id)
                    .to_lowercase();
            assert!(
                message.contains("desktop"),
                "unexpected error for {desktop_id:?}: {message}"
            );
            assert_eq!(
                file.list().render(),
                before,
                "rejecting {desktop_id:?} must not mutate the list"
            );
            assert_eq!(
                std::fs::read(&path).unwrap(),
                original.to_vec(),
                "rejecting {desktop_id:?} must not write the file"
            );
        }
    }

    #[test]
    fn set_default_keeping_previous_skips_an_invalid_previous_token() {
        let home = TempHome::with_config("mimeapps-keep-previous-invalid-previous");
        let cases = [
            (
                "no-suffix",
                "[Default Applications]\ntext/html=firefox\n",
                "[Default Applications]\ntext/html=zen.desktop\n",
            ),
            (
                "space",
                "[Default Applications]\ntext/html=Some App.desktop;\n",
                "[Default Applications]\ntext/html=zen.desktop;\n",
            ),
        ];

        for (name, original, expected) in cases {
            let path = home.config_home().join(format!("{name}.list"));
            write(&path, original.as_bytes());
            let mut file = MimeAppsFile::load(&path).unwrap();

            file_set_default_keeping_previous_ok(&mut file, "text/html", "zen.desktop");

            assert_eq!(
                String::from_utf8(file.list().render()).unwrap(),
                expected,
                "{name}: an invalid previous token must be skipped, not appended"
            );
            file.save().unwrap();
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                expected,
                "{name}: the valid chosen default must still save"
            );
        }
    }

    #[test]
    fn set_default_keeping_previous_rejects_two_invalid_ids_without_mutating() {
        let home = TempHome::with_config("mimeapps-keep-previous-two-invalid");
        let path = home.config_home().join("mimeapps.list");
        let original = b"[Default Applications]\ntext/html=Some App.desktop;\n";
        write(&path, original);
        let mut file = MimeAppsFile::load(&path).unwrap();
        let before = file.list().render();

        for desktop_id in ["foo;bar.desktop", "foo bar.desktop", "", "foo"] {
            let message =
                file_set_default_keeping_previous_error(&mut file, "text/html", desktop_id)
                    .to_lowercase();
            assert!(
                message.contains("desktop"),
                "unexpected error for {desktop_id:?}: {message}"
            );
            assert_eq!(
                file.list().render(),
                before,
                "rejecting {desktop_id:?} must not mutate the invalid previous entry"
            );
            assert_eq!(
                std::fs::read(&path).unwrap(),
                original.to_vec(),
                "rejecting {desktop_id:?} must not write the file"
            );
        }
    }
}
