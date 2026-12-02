use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use toml::Value;
use toml_edit::DocumentMut;

use crate::config::{self, ConfigModel};
use crate::{edit, umbriel};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Routing {
    destinations: BTreeMap<String, String>,
}

impl Routing {
    pub fn load(root: &Path) -> Result<Self> {
        let path = sidecar(root);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => {
                return Err(error).with_context(|| format!("could not read {}", path.display()));
            }
        };
        let value: Value =
            toml::from_str(&text).with_context(|| format!("could not parse {}", path.display()))?;
        let mut destinations = BTreeMap::new();
        if let Some(routes) = value.get("routes").and_then(Value::as_table) {
            for (section, value) in routes {
                let relative = value.as_str().with_context(|| {
                    format!("routing destination for {section} must be a string")
                })?;
                validate_destination(root, section, relative)?;
                destinations.insert(section.clone(), relative.to_string());
            }
        }
        Ok(Self { destinations })
    }

    pub fn get(&self, section: &str) -> Option<&str> {
        self.destinations.get(section).map(String::as_str)
    }

    /// Number of sections routed to a file, matching its inventory `relative`.
    pub fn section_count(&self, relative: &str) -> usize {
        self.destinations
            .values()
            .filter(|destination| destination.as_str() == relative)
            .count()
    }

    pub fn destination(&self, root: &Path, section: &str) -> Result<Option<(PathBuf, String)>> {
        let Some(relative) = self.get(section) else {
            return Ok(None);
        };
        let target = validate_destination(root, section, relative)?;
        Ok(Some((target, relative.to_string())))
    }

    pub fn set(&mut self, root: &Path, section: &str, relative: &str) -> Result<()> {
        Self::load(root)?;
        let relative = relative.trim();
        if !relative.is_empty() {
            validate_destination(root, section, relative)?;
        } else if !valid_section(section) {
            bail!("cannot route {section}");
        }
        let path = sidecar(root);
        let original = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                return Err(error).with_context(|| format!("could not read {}", path.display()));
            }
        };
        let mut document: DocumentMut = original
            .parse()
            .with_context(|| format!("could not parse {}", path.display()))?;
        let key = format!("routes.{section}");
        let value = (!relative.is_empty()).then(|| Value::String(relative.to_string()));
        config::set_document_path(&mut document, &key, value.as_ref())?;
        if value.is_some() {
            config::mark_document_path(&mut document, &key, &key)?;
        }
        let candidate = document.to_string();
        if candidate != original {
            if !original.is_empty() {
                let backup = path.with_file_name(format!(
                    "{}.bak",
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("routes")
                ));
                // The backup holds the user's routing values, so it is private
                // even though the sidecar itself keeps its own mode.
                edit::write_private_file(&backup, original.as_bytes())
                    .with_context(|| format!("could not back up {}", path.display()))?;
            }
            let tmp = path.with_file_name(format!(
                ".{}.vespera-{}.tmp",
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("routes"),
                std::process::id()
            ));
            fs::write(&tmp, candidate)
                .with_context(|| format!("could not write {}", tmp.display()))?;
            if let Ok(metadata) = fs::metadata(&path) {
                let _ = fs::set_permissions(&tmp, metadata.permissions());
            }
            if let Err(error) = fs::rename(&tmp, &path) {
                let _ = fs::remove_file(&tmp);
                return Err(error).with_context(|| format!("could not replace {}", path.display()));
            }
        }
        *self = Self::load(root)?;
        Ok(())
    }

    pub fn set_with_include(
        &mut self,
        config: &ConfigModel,
        binary: &Path,
        section: &str,
        relative: &str,
    ) -> Result<bool> {
        let root = &config.root;
        if *self != Self::load(root)? {
            bail!("File routing changed on disk. Refresh and try again.");
        }
        let relative = relative.trim();
        let target = if relative.is_empty() {
            None
        } else {
            Some(validate_destination(root, section, relative)?)
        };
        if relative.is_empty() || is_main_relative(root, relative) {
            self.set(root, section, relative)?;
            return Ok(false);
        }
        let Some(target) = target.filter(|target| target.is_file()) else {
            self.set(root, section, relative)?;
            return Ok(false);
        };

        let change = include_existing_change(config, binary, relative, &target)?;
        if let Err(error) = self.set(root, section, relative) {
            if let Some(change) = &change {
                rollback_include(
                    &change.path,
                    &change.candidate,
                    &change.original,
                    &error.to_string(),
                )?;
            }
            return Err(error);
        }
        Ok(change.is_some())
    }
}

pub fn include_existing(
    config: &ConfigModel,
    binary: &Path,
    section: &str,
    relative: &str,
) -> Result<bool> {
    if !valid_section(section) {
        bail!("cannot route {section}; include and DRM settings stay in the main config");
    }
    let target = validate_file_destination(&config.root, relative)?;
    if !target.is_file() {
        bail!(
            "{} is no longer a file. Refresh and try again.",
            target.display()
        );
    }
    Ok(include_existing_change(config, binary, relative, &target)?.is_some())
}

pub fn include_file(config: &ConfigModel, binary: &Path, relative: &str) -> Result<bool> {
    let target = validate_file_destination(&config.root, relative)?;
    if !target.is_file() {
        bail!(
            "{} is no longer a config file. Refresh and try again.",
            target.display()
        );
    }
    Ok(include_existing_change(config, binary, relative, &target)?.is_some())
}

struct IncludeChange {
    path: PathBuf,
    original: String,
    candidate: String,
}

fn include_existing_change(
    config: &ConfigModel,
    binary: &Path,
    relative: &str,
    target: &Path,
) -> Result<Option<IncludeChange>> {
    let root = &config.root;
    let target_before = fs::read(target)?;
    let root_file =
        fs::canonicalize(root).with_context(|| format!("could not resolve {}", root.display()))?;
    let original = fs::read_to_string(&root_file)
        .with_context(|| format!("could not read {}", root_file.display()))?;
    if config
        .hashes
        .get(&root_file)
        .is_some_and(|expected| *expected != config::hash_text(&original))
    {
        bail!("{} changed on disk. Refresh and try again.", root.display());
    }
    let mut document: DocumentMut = original
        .parse()
        .with_context(|| format!("could not parse {}", root.display()))?;
    if config.loaded.contains(&fs::canonicalize(target)?) {
        return Ok(None);
    }
    edit::add_include(&mut document, root, relative)?;
    let candidate = document.to_string();
    if candidate == original {
        return Ok(None);
    }

    if let Some(backups) = edit::backup_root() {
        edit::write_private_file(
            &backups.join("route-include-config.toml"),
            original.as_bytes(),
        )
        .with_context(|| format!("could not back up {}", root.display()))?;
    } else {
        bail!(
            "Could not create a backup before changing {}.",
            root.display()
        );
    }
    if fs::read(&root_file)? != original.as_bytes() || fs::read(target)? != target_before {
        bail!("Config files changed on disk. Refresh and try again.");
    }
    atomic_replace(&root_file, candidate.as_bytes())?;
    let validated = umbriel::validate(binary, Some(root));
    let validation_error = match validated {
        Err(error) => Some(format!("Could not validate the new include: {error}")),
        Ok(report) => edit::blocking_diagnostics(&report).map(|diagnostics| {
            diagnostics.first().map_or_else(
                || "Umbriel rejected the new include.".to_string(),
                |diagnostic| {
                    format!(
                        "{}:{}:{}: {}",
                        diagnostic
                            .file
                            .as_deref()
                            .unwrap_or_else(|| root.to_str().unwrap_or("config.toml")),
                        diagnostic.line.unwrap_or(0),
                        diagnostic.column.unwrap_or(0),
                        diagnostic.message
                    )
                },
            )
        }),
    };
    if let Some(error) = validation_error {
        rollback_include(&root_file, &candidate, &original, &error)?;
        bail!("{error}");
    }

    if fs::read(&root_file)? != candidate.as_bytes() || fs::read(target)? != target_before {
        rollback_include(
            &root_file,
            &candidate,
            &original,
            "Config files changed during validation",
        )?;
        bail!("Config files changed during validation. Refresh and try again.");
    }
    Ok(Some(IncludeChange {
        path: root_file,
        original,
        candidate,
    }))
}

fn rollback_include(path: &Path, candidate: &str, original: &str, error: &str) -> Result<()> {
    if fs::read(path)? != candidate.as_bytes() {
        bail!(
            "{error}; {} changed during validation and was not overwritten. Refresh before saving again.",
            path.display()
        );
    }
    atomic_replace(path, original.as_bytes())
        .with_context(|| format!("{error}; could not restore {}", path.display()))
}

fn atomic_replace(path: &Path, content: &[u8]) -> Result<()> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    let tmp = path.with_file_name(format!(".{name}.vespera-route-{}.tmp", std::process::id()));
    if let Err(error) = fs::write(&tmp, content) {
        let _ = fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("could not write {}", tmp.display()));
    }
    if let Ok(metadata) = fs::metadata(path) {
        let _ = fs::set_permissions(&tmp, metadata.permissions());
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("could not replace {}", path.display()));
    }
    Ok(())
}

pub fn sidecar(root: &Path) -> PathBuf {
    let filename = root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    root.with_file_name(format!(".{filename}.vespera-routes.toml"))
}

pub fn selected_relative(root: &Path, section: &str, selected: &Path) -> Result<String> {
    let base = root
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let base =
        fs::canonicalize(base).with_context(|| format!("could not resolve {}", base.display()))?;
    let selected = fs::canonicalize(selected)
        .with_context(|| format!("could not resolve {}", selected.display()))?;
    let relative = selected.strip_prefix(&base).with_context(|| {
        format!(
            "Choose a .toml file inside {}. Other locations cannot be included.",
            base.display()
        )
    })?;
    let relative = relative
        .to_str()
        .context("The selected file path is not valid UTF-8.")?;
    validate_destination(root, section, relative)?;
    Ok(relative.to_string())
}

fn valid_section(section: &str) -> bool {
    !matches!(
        section,
        "include" | "drm" | "dashboard" | "diagnostics" | "raw" | "routing"
    ) && !section.is_empty()
        && section
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn validate_destination(root: &Path, section: &str, relative: &str) -> Result<PathBuf> {
    if !valid_section(section) {
        bail!("cannot route {section}; include and DRM settings stay in the main config");
    }
    validate_file_destination_inner(root, relative, true)
}

fn validate_file_destination(root: &Path, relative: &str) -> Result<PathBuf> {
    validate_file_destination_inner(root, relative, false)
}

fn is_main_relative(root: &Path, relative: &str) -> bool {
    root.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == relative)
}

fn validate_file_destination_inner(
    root: &Path,
    relative: &str,
    allow_main: bool,
) -> Result<PathBuf> {
    let path = Path::new(relative);
    if path.components().next().is_none()
        || !path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
    {
        bail!("Use a relative file path without . or .. for the config file.");
    }
    if path.extension().is_none_or(|extension| extension != "toml") {
        bail!("The destination must be a .toml file.");
    }
    let base = root
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canonical_base =
        fs::canonicalize(base).with_context(|| format!("could not resolve {}", base.display()))?;
    if !config::is_user_config_path(&canonical_base) {
        bail!("Refusing to route the config file outside the user configuration.");
    }
    let target = canonical_base.join(path);
    let main_target = allow_main && is_main_relative(root, relative);
    if !allow_main && is_main_relative(root, relative) {
        bail!("Refusing to route the config file outside the user configuration.");
    }
    let sidecar_target = sidecar(root)
        .file_name()
        .map(|name| canonical_base.join(name));
    if !main_target
        && (sidecar_target.as_deref() == Some(target.as_path())
            || !config::is_user_config_path(&target))
    {
        bail!("Refusing to route the config file outside the user configuration.");
    }
    let mut current = canonical_base.clone();
    for component in path.components() {
        current.push(component);
        if main_target && current == target {
            continue;
        }
        if fs::symlink_metadata(&current).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            bail!(
                "Refusing to route the config file through a symlink at {}.",
                current.display()
            );
        }
    }
    if target.exists() {
        if !target.is_file() {
            bail!("{} is not a config file.", target.display());
        }
        let canonical_target = fs::canonicalize(&target)
            .with_context(|| format!("could not resolve {}", target.display()))?;
        if !config::is_user_config_path(&canonical_target) {
            bail!("Refusing to route the config file outside the user configuration.");
        }
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempHome;
    use std::sync::Mutex;

    static CWD_LOCK: Mutex<()> = Mutex::new(());

    struct CwdGuard {
        previous: PathBuf,
    }

    impl CwdGuard {
        fn enter(path: &Path) -> Self {
            let previous = std::env::current_dir().unwrap();
            std::env::set_current_dir(path).unwrap();
            Self { previous }
        }
    }

    impl Drop for CwdGuard {
        fn drop(&mut self) {
            std::env::set_current_dir(&self.previous).unwrap();
        }
    }

    #[test]
    fn routes_persist_outside_umbriels_config_and_reject_unsafe_paths() {
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!("vespera-routes-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "[appearance]\ncorner_radius = 8\n").unwrap();
        let mut routing = Routing::default();
        routing
            .set(&root, "appearance", "themes/appearance.toml")
            .unwrap();
        assert_eq!(
            Routing::load(&root).unwrap().get("appearance"),
            Some("themes/appearance.toml")
        );
        assert!(
            fs::read_to_string(sidecar(&root))
                .unwrap()
                .contains("# Vespera:")
        );
        assert_eq!(
            fs::read_to_string(&root).unwrap(),
            "[appearance]\ncorner_radius = 8\n"
        );
        fs::write(
            sidecar(&root),
            format!(
                "{}\n# keep this hand-written note\n[other]\nmessage = \"hello\"\n",
                fs::read_to_string(sidecar(&root)).unwrap()
            ),
        )
        .unwrap();
        routing
            .set(&root, "window_rule", "rules/window-rules.toml")
            .unwrap();
        assert!(
            fs::read_to_string(sidecar(&root))
                .unwrap()
                .contains("# keep this hand-written note")
        );
        for path in ["/tmp/appearance.toml", "../appearance.toml", "bad.txt"] {
            assert!(routing.set(&root, "appearance", path).is_err(), "{path}");
        }
        routing.set(&root, "appearance", "").unwrap();
        assert_eq!(Routing::load(&root).unwrap().get("appearance"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn sidecar_backup_is_private_and_keeps_the_pre_edit_bytes() {
        use std::os::unix::fs::PermissionsExt;

        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!("vespera-routes-backup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "[appearance]\ncorner_radius = 8\n").unwrap();
        let mut routing = Routing::default();
        routing
            .set(&root, "appearance", "themes/appearance.toml")
            .unwrap();
        let path = sidecar(&root);
        let original = fs::read_to_string(&path).unwrap();
        // Keep a distinctive mode: the sidecar lives beside the user's config
        // and must keep its own permissions.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

        routing
            .set(&root, "window_rule", "rules/window-rules.toml")
            .unwrap();

        let name = path.file_name().and_then(|name| name.to_str()).unwrap();
        let backup = path.with_file_name(format!("{name}.bak"));
        assert_eq!(fs::read_to_string(&backup).unwrap(), original);
        assert_eq!(
            fs::metadata(&backup).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("rules/window-rules.toml")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn main_config_is_a_valid_rule_destination_but_not_an_include() {
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!("vespera-routes-main-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        let mut routing = Routing::default();
        routing.set(&root, "window_rule", "config.toml").unwrap();
        assert_eq!(
            Routing::load(&root).unwrap().get("window_rule"),
            Some("config.toml")
        );
        let (target, relative) = routing.destination(&root, "window_rule").unwrap().unwrap();
        assert_eq!(target, root);
        assert_eq!(relative, "config.toml");

        let sidecar_before = fs::read_to_string(sidecar(&root)).unwrap();
        let config = ConfigModel {
            root: root.clone(),
            ..ConfigModel::default()
        };
        assert!(
            !routing
                .set_with_include(&config, Path::new("umbriel"), "window_rule", "config.toml")
                .unwrap()
        );
        assert_eq!(fs::read_to_string(sidecar(&root)).unwrap(), sidecar_before);
        assert_eq!(
            fs::read_to_string(&root).unwrap(),
            "",
            "the main config must not include itself"
        );
        assert!(include_file(&config, Path::new("umbriel"), "config.toml").is_err());
        assert!(
            include_existing(&config, Path::new("umbriel"), "window_rule", "config.toml").is_err()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn relative_root_main_route_round_trips_and_rejects_outside_destinations() {
        let _cwd = CWD_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let home = TempHome::new("route-relative-main");
        let cwd = home.path("cwd");
        fs::create_dir_all(&cwd).unwrap();
        let _guard = CwdGuard::enter(&cwd);
        let root = Path::new("config.toml");
        fs::write(root, "").unwrap();

        let mut routing = Routing::default();
        routing.set(root, "window_rule", "config.toml").unwrap();
        assert_eq!(
            Routing::load(root).unwrap().get("window_rule"),
            Some("config.toml")
        );
        let (target, relative) = routing.destination(root, "window_rule").unwrap().unwrap();
        assert_eq!(relative, "config.toml");
        assert_eq!(target, fs::canonicalize(&cwd).unwrap().join("config.toml"));

        let config = ConfigModel {
            root: root.to_path_buf(),
            ..ConfigModel::default()
        };
        assert!(
            !routing
                .set_with_include(&config, Path::new("umbriel"), "window_rule", "config.toml")
                .unwrap()
        );
        assert!(!fs::read_to_string(root).unwrap().contains("include"));
        assert!(routing.set(root, "window_rule", "../outside.toml").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn main_config_may_be_a_symlink_but_other_destinations_may_not() {
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!(
                "vespera-routes-main-symlink-test-{}",
                std::process::id()
            ));
        fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real-config.toml");
        fs::write(&real, "").unwrap();
        let root = dir.join("config.toml");
        std::os::unix::fs::symlink(&real, &root).unwrap();
        let mut routing = Routing::default();
        routing.set(&root, "window_rule", "config.toml").unwrap();
        assert_eq!(
            routing
                .destination(&root, "window_rule")
                .unwrap()
                .unwrap()
                .0,
            root
        );
        let link = dir.join("linked-rules.toml");
        std::os::unix::fs::symlink(dir.join("real-rules.toml"), &link).unwrap();
        assert!(
            routing
                .set(&root, "window_rule", "linked-rules.toml")
                .is_err()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn relative_root_and_custom_main_filename_are_supported() {
        let _cwd = CWD_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // A relative root is resolved against the process cwd, which must be
        // under the user config for the destination to be writable. Pin the
        // cwd under a temp home instead of assuming where the checkout lives.
        let home = TempHome::new("route-custom-main");
        let cwd = home.path("cwd");
        fs::create_dir_all(&cwd).unwrap();
        let _guard = CwdGuard::enter(&cwd);
        let target = validate_file_destination(Path::new("config.toml"), "rules.toml").unwrap();
        assert_eq!(target, fs::canonicalize(&cwd).unwrap().join("rules.toml"));

        let dir = home.path("custom");
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("my-umbriel.toml");
        fs::write(&root, "").unwrap();
        let mut routing = Routing::default();
        routing
            .set(&root, "window_rule", "my-umbriel.toml")
            .unwrap();
        assert_eq!(
            routing.destination(&root, "window_rule").unwrap().unwrap(),
            (root, "my-umbriel.toml".to_string())
        );
    }

    #[cfg(unix)]
    #[test]
    fn refuses_routing_through_a_symlink() {
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!(
                "vespera-routes-symlink-test-{}",
                std::process::id()
            ));
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        std::os::unix::fs::symlink(&dir, dir.join("linked")).unwrap();
        assert!(
            Routing::default()
                .set(&root, "appearance", "linked/appearance.toml")
                .is_err()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn selected_file_must_be_inside_the_config_folder() {
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!("vespera-route-picker-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("rules")).unwrap();
        let root = dir.join("config.toml");
        let selected = dir.join("rules/workspace rules.toml");
        fs::write(&root, "").unwrap();
        fs::write(&selected, "").unwrap();
        assert_eq!(
            selected_relative(&root, "workspace_rule", &selected).unwrap(),
            "rules/workspace rules.toml"
        );
        assert_eq!(
            selected_relative(&root, "workspace_rule", &root).unwrap(),
            "config.toml"
        );
        let other = dir.join("rules/other.txt");
        fs::write(&other, "").unwrap();
        assert!(selected_relative(&root, "workspace_rule", &other).is_err());
        let outside = dir.with_file_name(format!(
            "vespera-route-picker-outside-{}.toml",
            std::process::id()
        ));
        fs::write(&outside, "").unwrap();
        assert!(selected_relative(&root, "workspace_rule", &outside).is_err());
        fs::remove_file(outside).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_validation_never_restores_over_a_newer_external_edit() {
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!(
                "vespera-route-rollback-test-{}",
                std::process::id()
            ));
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "# external change\n").unwrap();
        let error = rollback_include(&root, "# candidate\n", "# original\n", "invalid")
            .unwrap_err()
            .to_string();
        assert!(error.contains("was not overwritten"));
        assert_eq!(fs::read_to_string(&root).unwrap(), "# external change\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn validate_file_destination_accepts_nested_settings_files() {
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!("vespera-file-dest-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("themes")).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        let target = dir.join("themes/appearance.toml");
        fs::write(&target, "blur = true\n").unwrap();
        assert_eq!(
            validate_file_destination(&root, "themes/appearance.toml").unwrap(),
            target
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn validate_file_destination_rejects_unsafe_paths() {
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!(
                "vespera-file-dest-reject-test-{}",
                std::process::id()
            ));
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        fs::create_dir_all(dir.join("dir.toml")).unwrap();
        let sidecar_name = sidecar(&root)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap()
            .to_string();
        for relative in [
            "/tmp/vespera-file-dest-outside.toml",
            "../appearance.toml",
            "settings.txt",
            "config.toml",
            sidecar_name.as_str(),
            "dir.toml",
        ] {
            assert!(
                validate_file_destination(&root, relative).is_err(),
                "{relative}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn validate_file_destination_rejects_symlinked_components() {
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".cache")
            .join(format!(
                "vespera-file-dest-symlink-test-{}",
                std::process::id()
            ));
        fs::create_dir_all(&dir).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "").unwrap();
        std::os::unix::fs::symlink(&dir, dir.join("linked")).unwrap();
        assert!(validate_file_destination(&root, "linked/appearance.toml").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn validate_file_destination_rejects_paths_outside_the_user_config() {
        let dir = outside_home_dir("file-dest-outside");
        fs::create_dir_all(&dir).unwrap();
        assert!(
            !config::is_user_config_path(&dir),
            "the test needs a directory outside the user configuration, got {}",
            dir.display()
        );
        let root = dir.join("config.toml");
        let error = validate_file_destination(&root, "settings.toml")
            .unwrap_err()
            .to_string();
        assert!(error.contains("outside the user configuration"), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A fixture directory outside `$HOME` and `$XDG_CONFIG_HOME`. `TMPDIR` may
    /// be user-managed, so fall back to `/var/tmp` and fail loudly rather than
    /// silently testing a writable directory.
    fn outside_home_dir(label: &str) -> PathBuf {
        let name = format!("vespera-{label}-{}", std::process::id());
        for base in [std::env::temp_dir(), PathBuf::from("/var/tmp")] {
            let base = fs::canonicalize(&base).unwrap_or(base);
            let dir = base.join(&name);
            let roots = ["HOME", "XDG_CONFIG_HOME"]
                .into_iter()
                .filter_map(std::env::var_os)
                .map(PathBuf::from);
            if roots.into_iter().all(|root| {
                let root = fs::canonicalize(&root).unwrap_or(root);
                !dir.starts_with(root)
            }) {
                return dir;
            }
        }
        panic!("no temporary directory outside the user configuration is available for {label}");
    }

    #[cfg(unix)]
    #[test]
    fn include_file_includes_a_settings_file_into_the_main_config() {
        use std::os::unix::fs::PermissionsExt;
        let home = crate::test_support::TempHome::new("include-file");
        let dir = home.path("config");
        fs::create_dir_all(dir.join("themes")).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "[appearance]\ncorner_radius = 8\n").unwrap();
        let settings = dir.join("themes/appearance.toml");
        fs::write(&settings, "blur = true\n").unwrap();
        let fake = dir.join("umbriel");
        fs::write(
            &fake,
            "#!/bin/sh\nprintf '%s\\n' '{\"valid\":true,\"diagnostics\":[]}'\n",
        )
        .unwrap();
        let mut permissions = fs::metadata(&fake).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&fake, permissions).unwrap();

        let config = ConfigModel::load(&root);
        assert!(include_file(&config, &fake, "themes/appearance.toml").unwrap());
        let root_text = fs::read_to_string(&root).unwrap();
        assert!(root_text.contains("[include]"), "{root_text}");
        assert!(root_text.contains("themes/appearance.toml"), "{root_text}");

        let reloaded = ConfigModel::load(&root);
        assert!(
            reloaded
                .loaded
                .contains(&fs::canonicalize(&settings).unwrap())
        );
        assert!(!include_file(&reloaded, &fake, "themes/appearance.toml").unwrap());
    }

    /// Install `themes/appearance.toml` as an include while the fake validator
    /// answers with `report`. Returns the guard, the main config path, and the
    /// result so each test can assert what happened to the main config.
    #[cfg(unix)]
    fn include_install_with_report(
        label: &str,
        report: &str,
    ) -> (crate::test_support::TempHome, PathBuf, Result<bool>) {
        use std::os::unix::fs::PermissionsExt;
        let home = crate::test_support::TempHome::new(label);
        let dir = home.path("config");
        fs::create_dir_all(dir.join("themes")).unwrap();
        let root = dir.join("config.toml");
        fs::write(&root, "[appearance]\ncorner_radius = 8\n").unwrap();
        let settings = dir.join("themes/appearance.toml");
        fs::write(&settings, "blur = true\n").unwrap();
        let fake = dir.join("umbriel");
        fs::write(
            &fake,
            format!("#!/bin/sh\nprintf '%s\\n' '{report}'\nexit 0\n"),
        )
        .unwrap();
        let mut permissions = fs::metadata(&fake).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&fake, permissions).unwrap();

        let config = ConfigModel::load(&root);
        let result = include_file(&config, &fake, "themes/appearance.toml");
        (home, root, result)
    }

    #[cfg(unix)]
    #[test]
    fn warning_only_validation_does_not_block_an_include_install() {
        let (_home, root, result) = include_install_with_report(
            "route-include-warning-only",
            "{\"valid\":false,\"diagnostics\":[{\"severity\":\"warning\",\"message\":\"include not found: later.toml\"}]}",
        );

        assert_eq!(
            result.as_ref().err().map(ToString::to_string),
            None,
            "a warning-only report must not block an include install: {result:?}"
        );
        let root_text = fs::read_to_string(&root).unwrap();
        assert!(
            root_text.contains("themes/appearance.toml"),
            "the include must stay installed after a warning-only report: {root_text}"
        );
        assert!(
            ConfigModel::load(&root).loaded.iter().any(|loaded| loaded
                == &fs::canonicalize(root.with_file_name("themes/appearance.toml")).unwrap()),
            "the installed include must load, not just appear in the text"
        );
    }

    #[cfg(unix)]
    #[test]
    fn error_severity_rolls_back_the_include_install() {
        let original = "[appearance]\ncorner_radius = 8\n";
        let (_home, root, result) = include_install_with_report(
            "route-include-error-severity",
            "{\"valid\":false,\"diagnostics\":[{\"severity\":\"error\",\"message\":\"bad include\",\"file\":\"config.toml\",\"line\":1,\"column\":2}]}",
        );

        let error = match result {
            Ok(installed) => panic!("an error-severity report must block the include: {installed}"),
            Err(error) => error.to_string(),
        };
        assert!(
            error.contains("bad include"),
            "the refusal must name the blocking diagnostic: {error}"
        );
        assert!(
            error.contains("config.toml:1:2"),
            "the refusal must keep the diagnostic file, line, and column: {error}"
        );
        assert_eq!(
            fs::read_to_string(&root).unwrap(),
            original,
            "a refused include install must restore the original main config"
        );
    }

    #[cfg(unix)]
    #[test]
    fn unknown_severity_rolls_back_the_include_install() {
        let original = "[appearance]\ncorner_radius = 8\n";
        let (_home, root, result) = include_install_with_report(
            "route-include-unknown-severity",
            "{\"valid\":false,\"diagnostics\":[{\"severity\":\"fatal\",\"message\":\"future severity\"}]}",
        );

        let error = match result {
            Ok(installed) => panic!("an unknown severity must block the include: {installed}"),
            Err(error) => error.to_string(),
        };
        assert!(
            error.contains("future severity"),
            "the refusal must name the blocking diagnostic: {error}"
        );
        assert_eq!(
            fs::read_to_string(&root).unwrap(),
            original,
            "an unknown severity must restore the original main config"
        );
    }
}
