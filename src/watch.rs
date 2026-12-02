use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::config::{self, ConfigModel};
use crate::routing;

#[derive(Clone, Debug, PartialEq, Eq)]
enum FileContents {
    Bytes(Vec<u8>),
    Missing,
    Unreadable(ErrorKind),
}

impl FileContents {
    fn read(path: &Path) -> Self {
        match fs::read(path) {
            Ok(bytes) => Self::Bytes(bytes),
            Err(error) if error.kind() == ErrorKind::NotFound => Self::Missing,
            Err(error) => Self::Unreadable(error.kind()),
        }
    }
}

#[derive(Debug)]
pub struct ConfigWatch {
    baseline: BTreeMap<PathBuf, FileContents>,
    /// The preferred user config to watch while a non-user root is selected, so
    /// creating it raises the external-change banner. `after_write` keeps it.
    preferred_user: Option<PathBuf>,
}

impl ConfigWatch {
    pub fn new(config: &ConfigModel, preferred_user: Option<PathBuf>) -> Self {
        let mut paths = BTreeSet::from([config.root.clone(), routing::sidecar(&config.root)]);
        if let Some(preferred) = &preferred_user {
            paths.insert(preferred.clone());
        }
        for file in &config.loaded {
            paths.insert(file.clone());
            let Ok(text) = fs::read_to_string(file) else {
                continue;
            };
            let Ok(value) = toml::from_str::<toml::Value>(&text) else {
                continue;
            };
            let Some(include) = value.get("include").and_then(toml::Value::as_table) else {
                continue;
            };
            let base = file.parent().unwrap_or_else(|| Path::new("."));
            let mut add_files = |files: Option<&toml::Value>| {
                if let Some(files) = files.and_then(toml::Value::as_array) {
                    for file in files.iter().filter_map(toml::Value::as_str) {
                        paths.insert(config::expand_path(file, base));
                    }
                }
            };
            add_files(include.get("files"));
            add_files(
                include
                    .get("optional")
                    .and_then(toml::Value::as_table)
                    .and_then(|optional| optional.get("files")),
            );
        }
        let baseline = paths
            .into_iter()
            .map(|path| {
                let contents = FileContents::read(&path);
                (path, contents)
            })
            .collect();
        Self {
            baseline,
            preferred_user,
        }
    }

    pub fn changes(&self) -> Vec<PathBuf> {
        self.baseline
            .iter()
            .filter(|(path, contents)| &FileContents::read(path) != *contents)
            .map(|(path, _)| path.clone())
            .collect()
    }

    pub fn after_write(&self, config: &ConfigModel, written: &[PathBuf]) -> Self {
        let mut updated = Self::new(config, self.preferred_user.clone());
        for (path, contents) in &mut updated.baseline {
            let authored = written.iter().any(|written| {
                path == written || fs::canonicalize(path).ok().as_deref() == Some(written.as_path())
            });
            if !authored && let Some(previous) = self.baseline.get(path) {
                *contents = previous.clone();
            }
        }
        updated
    }

    pub fn acknowledge(&mut self, path: &Path) {
        self.baseline
            .insert(path.to_path_buf(), FileContents::read(path));
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn detects_main_includes_missing_optional_and_sidecar() {
        let temp = std::env::temp_dir();
        let home = temp.join(format!(
            "vespera-watch-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&home).unwrap();
        let root = home.join("config.toml");
        let included = home.join("appearance.toml");
        let optional = home.join("optional.toml");
        let original = "[include]\nfiles = [\"appearance.toml\"]\n[include.optional]\nfiles = [\"optional.toml\"]\n";
        fs::write(&root, original).unwrap();
        fs::write(
            &included,
            "[include.optional]\nfiles = [\"nested.toml\"]\n[appearance]\ncorner_radius = 8\n",
        )
        .unwrap();
        let watch = ConfigWatch::new(&ConfigModel::load(&root), None);
        assert!(watch.changes().is_empty());

        let nested = home.join("nested.toml");
        fs::write(&nested, "[appearance]\nblur = true\n").unwrap();
        assert_eq!(watch.changes(), vec![nested.clone()]);
        fs::remove_file(&nested).unwrap();

        fs::write(
            &included,
            "[include.optional]\nfiles = [\"nested.toml\"]\n[appearance]\ncorner_radius = 12\n",
        )
        .unwrap();
        assert_eq!(watch.changes(), vec![included.clone()]);
        fs::write(
            &included,
            "[include.optional]\nfiles = [\"nested.toml\"]\n[appearance]\ncorner_radius = 8\n",
        )
        .unwrap();
        assert!(watch.changes().is_empty());

        let replacement = home.join("replacement.toml");
        fs::write(&replacement, "[appearance]\ncorner_radius = 16\n").unwrap();
        fs::rename(&replacement, &included).unwrap();
        assert_eq!(watch.changes(), vec![included.clone()]);
        fs::write(
            &included,
            "[include.optional]\nfiles = [\"nested.toml\"]\n[appearance]\ncorner_radius = 8\n",
        )
        .unwrap();

        fs::write(&optional, "[general]\nmod_key = \"Super\"\n").unwrap();
        assert_eq!(watch.changes(), vec![optional.clone()]);
        fs::remove_file(&optional).unwrap();

        fs::write(&replacement, "# changed\n".to_string() + original).unwrap();
        fs::rename(&replacement, &root).unwrap();
        assert_eq!(watch.changes(), vec![root.clone()]);
        fs::write(&root, original).unwrap();

        let sidecar = routing::sidecar(&root);
        fs::write(&sidecar, "[routes]\nappearance = \"appearance.toml\"\n").unwrap();
        assert_eq!(watch.changes(), vec![sidecar.clone()]);
        let mut watch = watch;
        watch.acknowledge(&sidecar);
        fs::write(&replacement, "[routes]\nappearance = \"another.toml\"\n").unwrap();
        fs::rename(&replacement, &sidecar).unwrap();
        assert_eq!(watch.changes(), vec![sidecar.clone()]);
        fs::remove_file(&sidecar).unwrap();
        assert_eq!(watch.changes(), vec![sidecar.clone()]);
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn acknowledging_a_save_preserves_other_files_baselines() {
        let temp = std::env::temp_dir();
        let home = temp.join(format!(
            "vespera-watch-rebase-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&home).unwrap();
        let root = home.join("config.toml");
        let included = home.join("appearance.toml");
        let sidecar = routing::sidecar(&root);
        fs::write(&root, "[include]\nfiles = [\"appearance.toml\"]\n").unwrap();
        fs::write(&included, "[appearance]\ncorner_radius = 8\n").unwrap();
        let watch = ConfigWatch::new(&ConfigModel::load(&root), None);

        fs::write(&root, "[include]\nfiles = [\"appearance.toml\"]\n# saved\n").unwrap();
        fs::write(&included, "[appearance]\ncorner_radius = 12\n").unwrap();
        fs::write(&sidecar, "[routes]\nappearance = \"settings.toml\"\n").unwrap();
        let mut watch = watch.after_write(&ConfigModel::load(&root), std::slice::from_ref(&root));
        assert_eq!(watch.changes(), vec![sidecar.clone(), included.clone()]);

        watch.acknowledge(&sidecar);
        assert_eq!(watch.changes(), vec![included.clone()]);
        fs::remove_dir_all(&home).unwrap();
    }
}
