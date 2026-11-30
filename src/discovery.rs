use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use toml::Value;

use crate::config::{self, ConfigModel};
use crate::edit;

#[derive(Debug, Clone)]
pub struct UnloadedRules {
    pub path: PathBuf,
    pub relative: String,
    pub kinds: Vec<(String, usize)>,
    pub sections: usize,
    pub settings: usize,
    pub problem: Option<String>,
    original: Vec<u8>,
}

impl UnloadedRules {
    pub fn summary(&self) -> String {
        if let Some(problem) = &self.problem {
            return format!("Cannot load: {problem}");
        }
        let mut parts: Vec<String> = Vec::new();
        if self.sections > 0 {
            parts.push(format!(
                "{} {}",
                self.sections,
                if self.sections == 1 {
                    "section"
                } else {
                    "sections"
                }
            ));
        }
        if self.settings > 0 {
            parts.push(format!(
                "{} {}",
                self.settings,
                if self.settings == 1 {
                    "setting"
                } else {
                    "settings"
                }
            ));
        }
        parts.extend(self.kinds.iter().map(|(kind, count)| {
            format!(
                "{count} {}{}",
                kind.replace('_', " "),
                if *count == 1 { "" } else { "s" }
            )
        }));
        parts.join(" · ")
    }

    pub fn unchanged(&self) -> Result<()> {
        if fs::symlink_metadata(&self.path)?.file_type().is_symlink()
            || fs::read(&self.path)? != self.original
        {
            bail!(
                "{} changed since discovery. Refresh before loading or backing it up.",
                self.path.display()
            );
        }
        Ok(())
    }
}

pub fn find(config: &ConfigModel) -> Result<Vec<UnloadedRules>> {
    let ignored = load_ignored();
    find_with_ignored(config, &ignored)
}

fn find_with_ignored(
    config: &ConfigModel,
    ignored: &BTreeMap<String, String>,
) -> Result<Vec<UnloadedRules>> {
    if !config.root.is_file() || !config::is_user_config_path(&config.root) {
        return Ok(Vec::new());
    }
    let base = config.root.parent().unwrap_or_else(|| Path::new("."));
    let root = fs::canonicalize(&config.root)?;
    let mut found = Vec::new();
    for path in collect_paths(&root, config)? {
        let Some(relative) = path.strip_prefix(base)?.to_str() else {
            continue;
        };
        let relative = relative.to_string();
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if blank_or_comments_only(&text) {
            continue;
        }
        if ignored
            .get(&relative)
            .is_some_and(|stored| *stored == fnv1a64_hex(text.as_bytes()))
        {
            continue;
        }
        let summary = summarize(&text);
        found.push(UnloadedRules {
            path,
            relative,
            kinds: summary.kinds,
            sections: summary.sections,
            settings: summary.settings,
            problem: summary.problem,
            original: text.into_bytes(),
        });
    }
    Ok(found)
}

struct FileSummary {
    kinds: Vec<(String, usize)>,
    sections: usize,
    settings: usize,
    problem: Option<String>,
    invalid: bool,
}

/// Section/settings/rule counts for a file's text, plus a problem string when
/// the file does not offer anything loadable. `invalid` marks read or parse
/// failures; the "no valid rule entries" case is a parse success.
fn summarize(text: &str) -> FileSummary {
    let parsed = toml::from_str::<Value>(text);
    let invalid = parsed.is_err();
    let kinds = match &parsed {
        Ok(Value::Table(table)) => table
            .iter()
            .filter(|(kind, _)| config::is_rule_kind(kind))
            .filter_map(|(kind, value)| {
                let count = value
                    .as_array()?
                    .iter()
                    .filter(|entry| entry.is_table())
                    .count();
                (count > 0).then(|| (kind.to_string(), count))
            })
            .collect(),
        _ => Vec::new(),
    };
    let (sections, settings) = match &parsed {
        Ok(Value::Table(table)) => table
            .iter()
            .filter(|(kind, value)| !(config::is_rule_kind(kind) && value.as_array().is_some()))
            .fold((0usize, 0usize), |(sections, settings), (_, value)| {
                if value.is_table() {
                    (sections + 1, settings)
                } else {
                    (sections, settings + 1)
                }
            }),
        _ => (0, 0),
    };
    let problem = match parsed {
        Err(error) => Some(format!("invalid TOML: {error}")),
        Ok(_) if kinds.is_empty() && sections == 0 && settings == 0 => {
            Some("no valid rule entries".to_string())
        }
        _ => None,
    };
    FileSummary {
        kinds,
        sections,
        settings,
        problem,
        invalid,
    }
}

/// The `UnloadedRules::summary()` text for a file: counts for valid files,
/// "Cannot load: {problem}" for files that parse badly or hold nothing loadable.
fn content_summary(canonical: &Path, relative: &str, text: &str) -> String {
    unloaded_summary(
        canonical.to_path_buf(),
        relative.to_string(),
        summarize(text),
    )
}

fn collect_paths(root: &Path, config: &ConfigModel) -> Result<Vec<PathBuf>> {
    Ok(list_toml(config)?
        .into_iter()
        .filter(|path| {
            let Ok(canonical) = fs::canonicalize(path) else {
                return false;
            };
            !config.loaded.contains(&canonical) && canonical != *root
        })
        .collect())
}

/// Every non-hidden `.toml` under the config folder, recursively. Vespera
/// sidecars (`.vespera-routes.toml`) never appear here.
pub(crate) fn list_toml(config: &ConfigModel) -> Result<Vec<PathBuf>> {
    if !config.root.is_file() || !config::is_user_config_path(&config.root) {
        return Ok(Vec::new());
    }
    let base = config.root.parent().unwrap_or_else(|| Path::new("."));
    let mut paths = Vec::new();
    let mut stack = vec![base.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                stack.push(entry.path());
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let name = name.to_string_lossy();
            if !name.ends_with(".toml") || name.contains(".vespera-routes.toml") {
                continue;
            }
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths)
}

/// One file in the File Routing "Config files" inventory.
#[derive(Debug, Clone)]
pub struct ConfigFileInfo {
    pub relative: String,
    pub status: String,
    pub summary: String,
    pub loaded: bool,
    pub ignored: bool,
    pub loadable: bool,
}

fn unloaded_summary(canonical: PathBuf, relative: String, summary: FileSummary) -> String {
    UnloadedRules {
        path: canonical,
        relative,
        kinds: summary.kinds,
        sections: summary.sections,
        settings: summary.settings,
        problem: summary.problem,
        original: Vec::new(),
    }
    .summary()
}

/// Every `.toml` under the config folder classified for the File Routing
/// inventory: main config, required and optional includes, ignored files, and
/// the rest. Order: main config, loaded required includes in `config.loaded`
/// order, optional includes, then the rest sorted by relative path. Blank or
/// comment-only files are omitted, matching `find`.
pub fn inventory(config: &ConfigModel) -> Result<Vec<ConfigFileInfo>> {
    inventory_with_ignored(config, &load_ignored())
}

fn inventory_with_ignored(
    config: &ConfigModel,
    ignored: &BTreeMap<String, String>,
) -> Result<Vec<ConfigFileInfo>> {
    if !config.root.is_file() || !config::is_user_config_path(&config.root) {
        return Ok(Vec::new());
    }
    let base = config.root.parent().unwrap_or_else(|| Path::new("."));
    let root = fs::canonicalize(&config.root)?;
    let optional = optional_include_canonicals(config);

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut entries: Vec<ConfigFileInfo> = Vec::new();
    let mut optional_entries: Vec<ConfigFileInfo> = Vec::new();

    // 1. The main config comes first.
    let main_relative = root
        .strip_prefix(base)
        .ok()
        .and_then(Path::to_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            root.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("config.toml")
                .to_string()
        });
    seen.insert(root.clone());
    let main_text = fs::read_to_string(&root).unwrap_or_default();
    entries.push(ConfigFileInfo {
        summary: content_summary(&root, &main_relative, &main_text),
        relative: main_relative,
        status: "Main config".to_string(),
        loaded: true,
        ignored: false,
        loadable: false,
    });

    // 2. Loaded includes in config.loaded order. Optional includes defer to
    //    their own group after every required include. Blank files are
    //    omitted, matching `find`.
    for file in &config.loaded {
        if *file == root || !seen.insert(file.clone()) {
            continue;
        }
        let Some(relative) = file.strip_prefix(base).ok().and_then(Path::to_str) else {
            continue;
        };
        let relative = relative.to_string();
        let text = fs::read_to_string(file);
        if text.as_deref().is_ok_and(blank_or_comments_only) {
            continue;
        }
        let text = text.unwrap_or_default();
        let summary_input = summarize(&text);
        let invalid = summary_input.invalid;
        let summary = unloaded_summary(file.clone(), relative.clone(), summary_input);
        let is_optional = optional.contains(file);
        let info = ConfigFileInfo {
            relative,
            status: if is_optional {
                "Optional include"
            } else {
                "Included"
            }
            .to_string(),
            summary,
            loaded: true,
            ignored: false,
            loadable: !invalid,
        };
        if is_optional {
            optional_entries.push(info);
        } else {
            entries.push(info);
        }
    }

    // 3. Everything else the walk finds, sorted by relative path.
    let mut rest: Vec<ConfigFileInfo> = Vec::new();
    for path in list_toml(config)? {
        let canonical = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen.contains(&canonical) {
            continue;
        }
        seen.insert(canonical.clone());
        let Some(relative) = path.strip_prefix(base).ok().and_then(Path::to_str) else {
            continue;
        };
        let relative = relative.to_string();
        let (text, read_failed) = match fs::read_to_string(&path) {
            Ok(text) => (text, false),
            Err(_) => (String::new(), true),
        };
        if !read_failed && blank_or_comments_only(&text) {
            continue;
        }
        let summary_input = summarize(&text);
        let invalid = summary_input.invalid;
        let summary = unloaded_summary(canonical.clone(), relative.clone(), summary_input);
        let hash_matches = ignored
            .get(&relative)
            .is_some_and(|stored| *stored == fnv1a64_hex(text.as_bytes()));
        let status = if hash_matches {
            "Ignored"
        } else if invalid || read_failed {
            "Invalid"
        } else {
            "Not loaded"
        };
        rest.push(ConfigFileInfo {
            relative,
            status: status.to_string(),
            summary,
            loaded: false,
            ignored: hash_matches,
            loadable: !invalid && !read_failed,
        });
    }
    rest.sort_by(|a, b| a.relative.cmp(&b.relative));
    entries.extend(optional_entries);
    entries.extend(rest);
    Ok(entries)
}

fn optional_include_canonicals(config: &ConfigModel) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    for file in &config.loaded {
        let Ok(text) = fs::read_to_string(file) else {
            continue;
        };
        let Ok(Value::Table(table)) = toml::from_str::<Value>(&text) else {
            continue;
        };
        let Some(files) = table
            .get("include")
            .and_then(Value::as_table)
            .and_then(|include| include.get("optional"))
            .and_then(Value::as_table)
            .and_then(|optional| optional.get("files"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        let base_dir = file.parent().unwrap_or_else(|| Path::new("."));
        for entry in files {
            let Some(raw) = entry.as_str() else {
                continue;
            };
            let target = config::expand_path(raw, base_dir);
            if let Ok(canonical) = fs::canonicalize(&target) {
                out.insert(canonical);
            }
        }
    }
    out
}

fn blank_or_comments_only(text: &str) -> bool {
    text.lines().all(|line| {
        let line = line.trim_start();
        line.is_empty() || line.starts_with('#')
    })
}

pub fn backup(files: &[UnloadedRules]) -> Result<PathBuf> {
    for file in files {
        file.unchanged()?;
    }
    let root = edit::backup_root().context("Could not create a backup directory.")?;
    for file in files {
        file.unchanged()?;
        let target = root.join(&file.relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&target)
            .with_context(|| format!("Could not create {}", target.display()))?;
        if let Err(error) = output
            .write_all(&file.original)
            .and_then(|()| output.sync_all())
        {
            let _ = fs::remove_file(&target);
            return Err(error)
                .with_context(|| format!("Could not back up {}", file.path.display()));
        }
    }
    Ok(root)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct IgnoreManifest {
    version: u32,
    #[serde(default)]
    ignored: BTreeMap<String, String>,
}

fn manifest_path() -> Option<PathBuf> {
    edit::state_dir().map(|dir| dir.join("vespera").join("discovered.json"))
}

fn load_ignored_at(path: &Path) -> BTreeMap<String, String> {
    let Ok(text) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    serde_json::from_str::<IgnoreManifest>(&text)
        .map(|manifest| manifest.ignored)
        .unwrap_or_default()
}

pub fn load_ignored() -> BTreeMap<String, String> {
    manifest_path()
        .as_deref()
        .map(load_ignored_at)
        .unwrap_or_default()
}

pub fn ignore(config: &ConfigModel, files: &[UnloadedRules]) -> Result<()> {
    let Some(path) = manifest_path() else {
        return Ok(());
    };
    if files.is_empty() {
        return Ok(());
    }
    let mut ignored = load_ignored_at(&path);
    for file in files {
        ignored.insert(file.relative.clone(), fnv1a64_hex(&file.original));
    }
    save_ignored(config, &path, &ignored)
}

pub fn forget_loaded(config: &ConfigModel, relative: &str) -> Result<()> {
    forget_ignored(config, relative)
}

/// Remove a relative path from the ignore manifest, whether the entry came
/// from `ignore` or was hand-entered.
pub fn forget_ignored(config: &ConfigModel, relative: &str) -> Result<()> {
    let Some(path) = manifest_path() else {
        return Ok(());
    };
    let mut ignored = load_ignored_at(&path);
    ignored.remove(relative);
    save_ignored(config, &path, &ignored)
}

fn save_ignored(
    config: &ConfigModel,
    path: &Path,
    ignored: &BTreeMap<String, String>,
) -> Result<()> {
    let base = config.root.parent().unwrap_or_else(|| Path::new("."));
    let ignored = ignored
        .iter()
        .filter(|(relative, _)| base.join(relative).exists())
        .map(|(relative, hash)| (relative.clone(), hash.clone()))
        .collect::<BTreeMap<_, _>>();
    let manifest = IgnoreManifest {
        version: 1,
        ignored,
    };
    // The manifest lives in Vespera's state directory, so it must be private:
    // `ensure_state_dir` creates (or tightens) `$XDG_STATE_HOME/vespera` to
    // 0700 and `write_private_atomic` publishes the manifest at 0600.
    edit::ensure_state_dir()?;
    let text = serde_json::to_string(&manifest)?;
    edit::write_private_atomic(path, text.as_bytes())
}

fn fnv1a64_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn discovery_dir(name: &str) -> PathBuf {
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!(
                "vespera-discover-test-{name}-{}",
                std::process::id()
            ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file_names(files: &[UnloadedRules]) -> Vec<String> {
        files.iter().map(|file| file.relative.clone()).collect()
    }

    #[test]
    fn settings_only_files_are_discovered() {
        let dir = discovery_dir("settings-only");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(dir.join("settings.toml"), "blur = true\n").unwrap();
        fs::write(dir.join("table.toml"), "[appearance]\ncorner_radius = 8\n").unwrap();
        let files = find_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        assert_eq!(
            file_names(&files),
            ["settings.toml".to_string(), "table.toml".to_string()]
        );
        assert_eq!(files[0].settings, 1);
        assert_eq!(files[0].sections, 0);
        assert!(files[0].kinds.is_empty());
        assert!(files[0].problem.is_none());
        assert_eq!(files[0].summary(), "1 setting");
        assert_eq!(files[1].sections, 1);
        assert_eq!(files[1].settings, 0);
        assert_eq!(files[1].summary(), "1 section");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_empty_and_comment_only_files_are_skipped() {
        let dir = discovery_dir("skipped");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(dir.join(".hidden.toml"), "blur = true\n").unwrap();
        fs::write(dir.join("empty.toml"), "").unwrap();
        fs::write(dir.join("whitespace.toml"), "   \n\t\n").unwrap();
        fs::write(dir.join("comments.toml"), "# a comment\n\n  # another\n").unwrap();
        fs::write(dir.join("kept.toml"), "blur = true\n").unwrap();
        let files = find_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        assert_eq!(file_names(&files), ["kept.toml".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignored_files_are_suppressed_while_unchanged() {
        let dir = discovery_dir("ignored-stable");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(dir.join("settings.toml"), "blur = true\n").unwrap();
        let ignored =
            BTreeMap::from([("settings.toml".to_string(), fnv1a64_hex(b"blur = true\n"))]);
        let files = find_with_ignored(&ConfigModel::load(&root), &ignored).unwrap();
        assert!(files.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn changed_ignored_files_are_listed_again() {
        let dir = discovery_dir("ignored-changed");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(dir.join("settings.toml"), "blur = true\n").unwrap();
        let ignored =
            BTreeMap::from([("settings.toml".to_string(), fnv1a64_hex(b"blur = true\n"))]);
        fs::write(dir.join("settings.toml"), "blur = true\nsmooth = true\n").unwrap();
        let files = find_with_ignored(&ConfigModel::load(&root), &ignored).unwrap();
        assert_eq!(file_names(&files), ["settings.toml".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_manifests_are_tolerated() {
        let dir = discovery_dir("malformed-manifest");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(dir.join("settings.toml"), "blur = true\n").unwrap();
        let manifest = dir.join("discovered.json");
        fs::write(&manifest, "{not json").unwrap();
        assert!(load_ignored_at(&manifest).is_empty());
        let ignored = load_ignored_at(&manifest);
        let files = find_with_ignored(&ConfigModel::load(&root), &ignored).unwrap();
        assert_eq!(file_names(&files), ["settings.toml".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn summaries_pluralize_rule_kinds() {
        let rules = UnloadedRules {
            path: PathBuf::from("/tmp/mixed.toml"),
            relative: "mixed.toml".to_string(),
            kinds: vec![
                ("window_rule".to_string(), 2),
                ("layer_rule".to_string(), 1),
            ],
            sections: 0,
            settings: 0,
            problem: None,
            original: Vec::new(),
        };
        assert_eq!(rules.summary(), "2 window rules · 1 layer rule");
    }

    #[test]
    fn summaries_count_sections_settings_and_rules() {
        let dir = discovery_dir("summary");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(
            dir.join("mixed.toml"),
            "blur = true\nother = 1\n[appearance]\ncorner_radius = 8\n[[window_rule]]\nmatch.app_id = \"x\"\n",
        )
        .unwrap();
        fs::write(dir.join("broken.toml"), "[[workspace]]\ninvalid = [\n").unwrap();
        let files = find_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        let mixed = files
            .iter()
            .find(|file| file.relative == "mixed.toml")
            .unwrap();
        assert_eq!(mixed.sections, 1);
        assert_eq!(mixed.settings, 2);
        assert_eq!(mixed.kinds, vec![("window_rule".to_string(), 1)]);
        assert_eq!(mixed.summary(), "1 section · 2 settings · 1 window rule");
        let broken = files
            .iter()
            .find(|file| file.relative == "broken.toml")
            .unwrap();
        assert!(broken.problem.is_some());
        assert!(broken.summary().starts_with("Cannot load: invalid TOML:"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_discovered() {
        let dir = discovery_dir("symlink");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(dir.join("target.toml"), "blur = true\n").unwrap();
        std::os::unix::fs::symlink(dir.join("target.toml"), dir.join("linked.toml")).unwrap();
        let files = find_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        assert_eq!(file_names(&files), ["target.toml".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_loaded_through_includes_are_not_discovered() {
        let dir = discovery_dir("loaded");
        let root = dir.join("config.toml");
        fs::write(&root, "[include]\nfiles = [\"extra.toml\"]\n").unwrap();
        fs::write(dir.join("extra.toml"), "[[window_rule]]\nblur = true\n").unwrap();
        fs::write(dir.join("settings.toml"), "blur = true\n").unwrap();
        let files = find_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        assert_eq!(file_names(&files), ["settings.toml".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    fn inventory_names(files: &[ConfigFileInfo]) -> Vec<String> {
        files.iter().map(|file| file.relative.clone()).collect()
    }

    fn inventory_entry<'a>(files: &'a [ConfigFileInfo], relative: &str) -> &'a ConfigFileInfo {
        files.iter().find(|file| file.relative == relative).unwrap()
    }

    #[test]
    fn inventory_includes_main_loaded_and_unloaded_files() {
        let dir = discovery_dir("inventory-basic");
        let root = dir.join("config.toml");
        fs::write(&root, "[include]\nfiles = [\"extra.toml\"]\n").unwrap();
        fs::write(dir.join("extra.toml"), "[[window_rule]]\nblur = true\n").unwrap();
        fs::write(dir.join("settings.toml"), "corner_radius = 8\n").unwrap();
        let files = inventory_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        assert_eq!(
            inventory_names(&files),
            [
                "config.toml".to_string(),
                "extra.toml".to_string(),
                "settings.toml".to_string()
            ]
        );
        let main = inventory_entry(&files, "config.toml");
        assert_eq!(main.status, "Main config");
        assert!(main.loaded);
        assert!(!main.loadable);
        let loaded = inventory_entry(&files, "extra.toml");
        assert_eq!(loaded.status, "Included");
        assert!(loaded.loaded);
        assert_eq!(loaded.summary, "1 window rule");
        let settings = inventory_entry(&files, "settings.toml");
        assert_eq!(settings.status, "Not loaded");
        assert!(!settings.loaded);
        assert!(settings.loadable);
        assert_eq!(settings.summary, "1 setting");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inventory_orders_main_config_first() {
        let dir = discovery_dir("inventory-order");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(dir.join("aaa.toml"), "x = 1\n").unwrap();
        fs::write(dir.join("zzz.toml"), "y = 2\n").unwrap();
        let files = inventory_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        let names = inventory_names(&files);
        assert_eq!(names.first().map(String::as_str), Some("config.toml"));
        assert_eq!(names[1], "aaa.toml");
        assert_eq!(names[2], "zzz.toml");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inventory_skips_blank_files() {
        let dir = discovery_dir("inventory-blank");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(dir.join("empty.toml"), "").unwrap();
        fs::write(dir.join("whitespace.toml"), "   \n\t\n").unwrap();
        fs::write(
            dir.join("comments.toml"),
            "# only comments\n\n  # and blank lines\n",
        )
        .unwrap();
        fs::write(dir.join("settings.toml"), "blur = true\n").unwrap();
        let files = inventory_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        let names = inventory_names(&files);
        assert!(!names.contains(&"empty.toml".to_string()));
        assert!(!names.contains(&"whitespace.toml".to_string()));
        assert!(!names.contains(&"comments.toml".to_string()));
        assert!(names.contains(&"settings.toml".to_string()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inventory_marks_invalid_files() {
        let dir = discovery_dir("inventory-invalid");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(dir.join("broken.toml"), "[[workspace]]\ninvalid = [\n").unwrap();
        let files = inventory_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        let broken = inventory_entry(&files, "broken.toml");
        assert_eq!(broken.status, "Invalid");
        assert!(!broken.loaded);
        assert!(!broken.loadable);
        assert!(broken.summary.starts_with("Cannot load: invalid TOML:"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inventory_classifies_optional_includes() {
        let dir = discovery_dir("inventory-optional");
        let root = dir.join("config.toml");
        fs::write(&root, "[include]\noptional.files = [\"extra.toml\"]\n").unwrap();
        fs::write(dir.join("extra.toml"), "[[window_rule]]\nblur = true\n").unwrap();
        let files = inventory_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        assert_eq!(
            inventory_names(&files),
            ["config.toml".to_string(), "extra.toml".to_string()]
        );
        assert_eq!(
            inventory_entry(&files, "extra.toml").status,
            "Optional include"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn changed_ignored_files_reclassify_as_not_loaded() {
        let dir = discovery_dir("inventory-ignored");
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::write(dir.join("settings.toml"), "blur = true\n").unwrap();
        let text = fs::read_to_string(dir.join("settings.toml")).unwrap();
        let ignored = BTreeMap::from([("settings.toml".to_string(), fnv1a64_hex(text.as_bytes()))]);
        let model = ConfigModel::load(&root);
        let files = inventory_with_ignored(&model, &ignored).unwrap();
        assert_eq!(inventory_entry(&files, "settings.toml").status, "Ignored");
        assert!(inventory_entry(&files, "settings.toml").ignored);
        fs::write(dir.join("settings.toml"), "blur = true\nsmooth = true\n").unwrap();
        let files = inventory_with_ignored(&model, &ignored).unwrap();
        assert_eq!(
            inventory_entry(&files, "settings.toml").status,
            "Not loaded"
        );
        assert!(!inventory_entry(&files, "settings.toml").ignored);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_ignores_do_not_read_the_state_manifest() {
        let home = crate::test_support::TempHome::new("discovery-explicit-ignores");
        let dir = home.path("config");
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        let text = "blur = true\n";
        fs::write(dir.join("settings.toml"), text).unwrap();
        let state = home.state().join("vespera");
        fs::create_dir_all(&state).unwrap();
        fs::write(
            state.join("discovered.json"),
            format!(
                "{{\"version\":1,\"ignored\":{{\"settings.toml\":\"{}\"}}}}",
                fnv1a64_hex(text.as_bytes())
            ),
        )
        .unwrap();

        let files = find_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        assert_eq!(file_names(&files), ["settings.toml".to_string()]);
        let files = inventory_with_ignored(&ConfigModel::load(&root), &BTreeMap::new()).unwrap();
        assert_eq!(
            inventory_entry(&files, "settings.toml").status,
            "Not loaded"
        );
    }

    #[cfg(unix)]
    #[test]
    fn ignore_manifest_and_state_directory_are_private() {
        use std::os::unix::fs::PermissionsExt;

        let home = crate::test_support::TempHome::new("discovery-manifest-perms");
        let dir = home.path("config");
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        let text = "blur = true\n";
        fs::write(dir.join("settings.toml"), text).unwrap();
        // A pre-existing state directory with a conventional umask mode is
        // tightened in place; a pre-existing manifest is replaced at 0600.
        let state = home.state().join("vespera");
        fs::create_dir_all(&state).unwrap();
        fs::set_permissions(&state, fs::Permissions::from_mode(0o755)).unwrap();
        let path = state.join("discovered.json");
        fs::write(&path, "{\"version\":1,\"ignored\":{\"stale.toml\":\"0\"}}").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        let ignored = BTreeMap::from([("settings.toml".to_string(), fnv1a64_hex(text.as_bytes()))]);
        save_ignored(&ConfigModel::load(&root), &path, &ignored).unwrap();

        assert_eq!(
            fs::metadata(&state).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(load_ignored_at(&path), ignored);
        let manifest = fs::read_to_string(&path).unwrap();
        assert_eq!(
            serde_json::from_str::<IgnoreManifest>(&manifest)
                .unwrap()
                .version,
            1
        );
        assert!(!manifest.contains("stale.toml"));
    }

    #[test]
    fn ignore_manifest_reports_a_state_directory_failure() {
        let home = crate::test_support::TempHome::new("discovery-manifest-failure");
        let dir = home.path("config");
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        let text = "blur = true\n";
        fs::write(dir.join("settings.toml"), text).unwrap();
        // A regular file where the state directory belongs makes creation fail.
        let state = home.state().join("vespera");
        fs::write(&state, "not a directory").unwrap();
        let ignored = BTreeMap::from([("settings.toml".to_string(), fnv1a64_hex(text.as_bytes()))]);

        let error = save_ignored(
            &ConfigModel::load(&root),
            &state.join("discovered.json"),
            &ignored,
        )
        .unwrap_err();

        assert!(error.to_string().contains("vespera"), "{error}");
        assert!(state.is_file(), "the conflicting path must be left alone");
    }
}
