//! Byte-preserving INI support for the XDG `mimeapps.list` Vespera edits.
//!
//! `mimeapps.rs` is the only reader today, and this module is the one place its
//! INI handling lives: the line model, the rule that `#` is value data, and the
//! publish path (a mode-preserving same-directory atomic rename, a private
//! backup of the replaced bytes, a freshness refusal, and an undo handle).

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

pub(crate) struct Line {
    pub(crate) content: Vec<u8>,
    eol: Eol,
}

impl Line {
    fn is_blank(&self) -> bool {
        self.content.iter().all(|byte| byte.is_ascii_whitespace())
    }
}

/// A line-preserving INI document. Parsing keeps every byte so an unchanged
/// document renders byte-identically; a change rewrites only its own lines.
pub(crate) struct IniDocument {
    pub(crate) lines: Vec<Line>,
    pub(crate) bom: bool,
    pub(crate) invalid_utf8: bool,
}

impl IniDocument {
    pub(crate) fn parse(bytes: &[u8]) -> Self {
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

    pub(crate) fn render(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for line in &self.lines {
            out.extend_from_slice(&line.content);
            out.extend_from_slice(line.eol.bytes());
        }
        out
    }

    /// The header index of `name` and the exclusive index where its body ends.
    pub(crate) fn group_range(&self, name: &str) -> Option<(usize, usize)> {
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

    pub(crate) fn insert_entry(&mut self, index: usize, content: String, group_start: usize) {
        let eol = self.detected_eol(group_start);
        self.insert_line(index, content.into_bytes(), eol);
    }

    pub(crate) fn append_group(&mut self, name: &str, entry: &str) {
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
pub(crate) fn group_name(content: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(content).ok()?.trim();
    let inner = text.strip_prefix('[')?.strip_suffix(']')?;
    Some(inner.to_string())
}

/// The trimmed key, the raw value, and the byte index of `=` for an entry line.
pub(crate) fn entry_parts(content: &[u8]) -> Option<(&str, &str, usize)> {
    let text = std::str::from_utf8(content).ok()?;
    let trimmed = text.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
        return None;
    }
    let eq = text.find('=')?;
    Some((text[..eq].trim(), &text[eq + 1..], eq))
}

/// The non-empty semicolon-separated tokens of a value, with whitespace trimmed.
///
/// GKeyFile has no inline comments: `#` only starts a comment on its own line,
/// so it stays part of a token and `value # note` is one value.
pub(crate) fn value_tokens(value: &str) -> Vec<&str> {
    value
        .split(';')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect()
}

pub(crate) fn insertion_index(lines: &[Line], start: usize, end: usize) -> usize {
    let mut index = end;
    while index > start + 1 && lines[index - 1].is_blank() {
        index -= 1;
    }
    index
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
pub(crate) fn inspect_target(path: &Path) -> Result<(PathBuf, Option<Vec<u8>>, u32)> {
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
        .unwrap_or("config.ini")
        .to_string()
}

/// A save refused because the file changed after Vespera loaded it. Callers
/// match on the type, never the message text, so a reworded error cannot
/// disable their reload-instead-of-overwrite path.
#[derive(Debug, thiserror::Error)]
#[error("{} changed on disk since Vespera loaded it; reload before saving.", path.display())]
struct StaleFileError {
    path: PathBuf,
}

/// Whether `error` is a freshness refusal from [`save_document`].
pub(crate) fn is_stale_error(error: &anyhow::Error) -> bool {
    error.downcast_ref::<StaleFileError>().is_some()
}

/// One successful publish, enough to undo it without re-reading the old value.
pub(crate) struct SaveRecord {
    /// `None` for a save whose rendered bytes already matched the published
    /// bytes: no file was touched, and undo is a no-op.
    target: Option<PathBuf>,
    previous: Vec<u8>,
    saved: Vec<u8>,
    mode: u32,
    created: bool,
}

impl SaveRecord {
    fn unchanged(bytes: Vec<u8>, mode: u32) -> Self {
        Self {
            target: None,
            previous: bytes.clone(),
            saved: bytes,
            mode,
            created: false,
        }
    }

    pub(crate) fn previous_bytes(&self) -> &[u8] {
        &self.previous
    }

    /// Whether the save matched the published bytes and touched no file.
    pub(crate) fn is_unchanged(&self) -> bool {
        self.target.is_none()
    }

    pub(crate) fn mode(&self) -> u32 {
        self.mode
    }

    /// Undo the save. After this succeeds, reload the owning file object before
    /// using it again; it still holds the saved bytes, so a stale save would be
    /// refused as changed. A no-op save has nothing to restore.
    pub(crate) fn restore(&self) -> Result<()> {
        let Some(target) = &self.target else {
            return Ok(());
        };
        let metadata = match fs::metadata(target) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("Could not inspect {}", target.display()));
            }
        };
        if let Some(metadata) = &metadata
            && !metadata.file_type().is_file()
        {
            bail!("{} is not a regular file.", target.display());
        }
        let current = match &metadata {
            Some(_) => Some(
                fs::read(target).with_context(|| format!("Could not read {}", target.display()))?,
            ),
            None => None,
        };
        if current.as_deref() != Some(self.saved.as_slice()) {
            bail!(
                "{} changed on disk since Vespera saved it; reload before undoing.",
                target.display()
            );
        }
        if let Some(metadata) = &metadata {
            let mode = metadata.permissions().mode() & 0o777;
            if mode & 0o222 == 0 {
                bail!("{} is read-only; undo cannot replace it.", target.display());
            }
            fs::OpenOptions::new()
                .write(true)
                .open(target)
                .with_context(|| format!("{} is not writable.", target.display()))?;
        }
        let backup = backup_root_result()?;
        write_private_file(&backup.join(backup_name(target)), &self.saved)?;
        if self.created {
            match fs::remove_file(target) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => {
                    Err(error).with_context(|| format!("Could not remove {}", target.display()))
                }
            }
        } else {
            atomic_replace_bytes(target, &self.previous, Some(self.mode))
        }
    }
}

/// Publish `rendered` over `path` once the caller has validated the document.
///
/// The previous bytes are backed up privately before the atomic rename; a
/// changed-on-disk file, a read-only target, or a backup failure aborts with
/// the target untouched.
pub(crate) fn save_document(
    path: &Path,
    published: &Option<Vec<u8>>,
    stored_mode: u32,
    rendered: &[u8],
) -> Result<SaveRecord> {
    let (target, current, _) = inspect_target(path)?;
    if current != *published {
        return Err(StaleFileError {
            path: path.to_path_buf(),
        }
        .into());
    }
    if current.as_deref() == Some(rendered) {
        return Ok(SaveRecord::unchanged(rendered.to_vec(), stored_mode));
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
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Could not create {}", parent.display()))?;
    }
    if existed {
        let backup = backup_root_result()?;
        write_private_file(&backup.join(backup_name(&target)), &previous)?;
    }
    atomic_replace_bytes(&target, rendered, Some(mode))?;
    Ok(SaveRecord {
        target: Some(target),
        previous,
        saved: rendered.to_vec(),
        mode,
        created: !existed,
    })
}
