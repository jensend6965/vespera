use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};

use crate::config::ConfigModel;
use crate::edit;
use crate::routing;

pub struct ExportResult {
    pub directory: PathBuf,
    pub files: usize,
}

/// Copy the main config, every `config.loaded` file, the routing sidecar, and
/// `discovered.json` into a fresh `$XDG_STATE_HOME/vespera/exports/<stamp>/`
/// directory. Files keep their path relative to the config folder; files
/// outside it go under `external/<index>-<basename>`. Sources are only read,
/// and any failure removes the partial export directory.
///
/// This is the fallback used when exporting without a destination the user
/// picked; [`export_configs_to`] exports into a chosen folder instead.
pub fn export_configs(config: &ConfigModel) -> Result<ExportResult> {
    let state = edit::state_dir().context("Could not resolve the Vespera state directory.")?;
    export_to_exports_root(config, &state)
}

/// Copy the config into a unique `vespera-export-<utc-stamp>` subdirectory of
/// `destination`, never overwriting anything (a `-0`..`-9` suffix is used on
/// a name collision). The same copy plan as [`export_configs`] runs there:
/// files keep their path relative to the config folder, files outside it go
/// under `external/<index>-<basename>`, and sources are only read. Any failure
/// removes the partial export directory.
pub fn export_configs_to(config: &ConfigModel, destination: &Path) -> Result<ExportResult> {
    let (root, base) = export_base(config)?;
    let state = edit::state_dir().unwrap_or_else(|| destination.to_path_buf());
    fs::create_dir_all(destination)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let directory = create_export_directory(
        destination,
        &format!("vespera-export-{}", utc_timestamp(stamp)),
    )
    .context("Could not create an export directory.")?;
    finish_export(directory, &root, &base, config, &state, stamp)
}

fn export_to_exports_root(config: &ConfigModel, state: &Path) -> Result<ExportResult> {
    let (root, base) = export_base(config)?;
    let exports_root = state.join("vespera").join("exports");
    fs::create_dir_all(&exports_root)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let directory = create_export_directory(&exports_root, &stamp.to_string())
        .context("Could not create an export directory.")?;
    finish_export(directory, &root, &base, config, state, stamp)
}

fn export_base(config: &ConfigModel) -> Result<(PathBuf, PathBuf)> {
    let root = fs::canonicalize(&config.root).unwrap_or_else(|_| config.root.clone());
    let base = root
        .parent()
        .filter(|base| base.is_dir())
        .context("the configuration has no folder to export from")?;
    let base = fs::canonicalize(base)?;
    Ok((root, base))
}

fn create_export_directory(parent: &Path, base: &str) -> Option<PathBuf> {
    std::iter::once(base.to_string())
        .chain((0..10).map(|suffix| format!("{base}-{suffix}")))
        .find_map(|name| {
            let candidate = parent.join(name);
            if fs::create_dir(&candidate).is_ok() {
                Some(candidate)
            } else {
                None
            }
        })
}

fn finish_export(
    directory: PathBuf,
    root: &Path,
    base: &Path,
    config: &ConfigModel,
    state: &Path,
    stamp: u64,
) -> Result<ExportResult> {
    match write_export(&directory, root, base, config, state, stamp) {
        Ok(files) => Ok(ExportResult { directory, files }),
        Err(error) => {
            let _ = fs::remove_dir_all(&directory);
            Err(error)
        }
    }
}

fn write_export(
    directory: &Path,
    root: &Path,
    base: &Path,
    config: &ConfigModel,
    state: &Path,
    stamp: u64,
) -> Result<usize> {
    let plan = copy_plan(root, base, config, state);
    let mut manifest = format!("# vespera export {}\n", utc_timestamp(stamp));
    for (source, relative) in &plan {
        let target = directory.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Could not create {}", parent.display()))?;
        }
        fs::copy(source, &target).with_context(|| {
            format!(
                "Could not copy {} to {}",
                source.display(),
                target.display()
            )
        })?;
        manifest.push_str(&format!("{}\t{}\n", source.display(), relative.display()));
    }
    fs::write(directory.join("manifest.txt"), manifest)?;
    Ok(plan.len())
}

fn copy_plan(
    root: &Path,
    base: &Path,
    config: &ConfigModel,
    state: &Path,
) -> Vec<(PathBuf, PathBuf)> {
    let mut plan = Vec::new();
    let mut seen = HashSet::new();
    let mut external_index = 0;
    if root.is_file() {
        add_source(
            &mut plan,
            &mut seen,
            &mut external_index,
            base,
            root.to_path_buf(),
        );
    }
    for file in &config.loaded {
        add_source(
            &mut plan,
            &mut seen,
            &mut external_index,
            base,
            file.clone(),
        );
    }
    add_source(
        &mut plan,
        &mut seen,
        &mut external_index,
        base,
        routing::sidecar(root),
    );
    add_source(
        &mut plan,
        &mut seen,
        &mut external_index,
        base,
        state.join("vespera").join("discovered.json"),
    );
    plan
}

fn add_source(
    plan: &mut Vec<(PathBuf, PathBuf)>,
    seen: &mut HashSet<PathBuf>,
    external_index: &mut usize,
    base: &Path,
    source: PathBuf,
) {
    if !source.is_file() {
        return;
    }
    let relative = match source.strip_prefix(base) {
        Ok(relative) => relative.to_path_buf(),
        Err(_) => {
            let name = sanitize_file_name(&source);
            let relative = PathBuf::from("external").join(format!("{external_index}-{name}"));
            *external_index += 1;
            relative
        }
    };
    if seen.insert(relative.clone()) {
        plan.push((source, relative));
    }
}

fn sanitize_file_name(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let cleaned: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "_".to_string()
    } else {
        cleaned
    }
}

fn utc_timestamp(seconds: u64) -> String {
    let time_of_day = seconds % 86_400;
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time_of_day / 3600,
        (time_of_day % 3600) / 60,
        time_of_day % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempHome;

    struct TempEnv {
        _home: TempHome,
        dir: PathBuf,
        config: PathBuf,
        state: PathBuf,
    }

    impl TempEnv {
        fn new(name: &str) -> Self {
            let home = TempHome::new(&format!("export-{name}"));
            let dir = home.root().to_path_buf();
            let config = home.path("config");
            fs::create_dir_all(&config).unwrap();
            let state = home.state().to_path_buf();
            TempEnv {
                _home: home,
                dir,
                config,
                state,
            }
        }
    }

    fn manifest_names(directory: &Path) -> (Vec<String>, Vec<String>) {
        let manifest = fs::read_to_string(directory.join("manifest.txt")).unwrap();
        let lines: Vec<&str> = manifest.lines().collect();
        let sources = lines[1..]
            .iter()
            .map(|line| line.split_once('\t').unwrap().0.to_string())
            .collect();
        let destinations = lines[1..]
            .iter()
            .map(|line| line.rsplit('\t').next().unwrap().to_string())
            .collect();
        (sources, destinations)
    }

    fn now_seconds() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0)
    }

    /// Export names are stamped from `SystemTime::now()` inside the code under
    /// test. Claiming only the current second silently skips the collision
    /// branch when the clock ticks between the claim and the call, so claim a
    /// window and prove the produced name is one of those names plus a suffix.
    fn stamp_window() -> Vec<u64> {
        let now = now_seconds();
        (now.saturating_sub(2)..=now + 60).collect()
    }

    fn claim_directories(
        parent: &Path,
        stamps: &[u64],
        name: impl Fn(u64) -> String,
    ) -> Vec<(u64, PathBuf)> {
        stamps
            .iter()
            .map(|stamp| {
                let directory = parent.join(name(*stamp));
                fs::create_dir(&directory).unwrap();
                fs::write(directory.join("keep.txt"), format!("keep {stamp}")).unwrap();
                (*stamp, directory)
            })
            .collect()
    }

    fn split_collision_suffix(directory: &Path) -> Option<(String, usize)> {
        let name = directory.file_name()?.to_str()?;
        let (base, suffix) = name.rsplit_once('-')?;
        Some((base.to_string(), suffix.parse().ok()?))
    }

    fn assert_claims_untouched(claimed: &[(u64, PathBuf)]) {
        for (stamp, directory) in claimed {
            assert_eq!(
                fs::read_dir(directory)
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .collect::<Vec<_>>(),
                vec!["keep.txt".to_string()],
                "{} was written into",
                directory.display()
            );
            assert_eq!(
                fs::read_to_string(directory.join("keep.txt")).unwrap(),
                format!("keep {stamp}"),
                "{} lost its contents",
                directory.display()
            );
        }
    }

    #[test]
    fn exports_main_includes_and_sidecar_with_relative_paths() {
        let env = TempEnv::new("basic");
        let root = env.config.join("config.toml");
        fs::write(
            &root,
            "# main\n[include]\nfiles = [\"window-rules.toml\", \"parts/nested.toml\"]\n[appearance]\ncorner_radius = 8\n",
        )
        .unwrap();
        fs::write(
            env.config.join("window-rules.toml"),
            "[[window_rule]]\nmatch.app_id = \"a\"\n",
        )
        .unwrap();
        let nested = env.config.join("parts").join("nested.toml");
        fs::create_dir_all(nested.parent().unwrap()).unwrap();
        fs::write(&nested, "[appearance]\nborder_width = 2\n").unwrap();
        fs::write(
            routing::sidecar(&root),
            "[routes]\nappearance = \"parts/nested.toml\"\n",
        )
        .unwrap();
        let main_text = fs::read_to_string(&root).unwrap();
        let rules_text = fs::read_to_string(env.config.join("window-rules.toml")).unwrap();
        let nested_text = fs::read_to_string(&nested).unwrap();

        let config = ConfigModel::load(&root);
        assert_eq!(config.loaded.len(), 3);
        let result = export_to_exports_root(&config, &env.state).unwrap();

        assert!(result.directory.is_dir());
        let (sources, destinations) = manifest_names(&result.directory);
        assert_eq!(sources.len(), result.files);
        for name in [
            "config.toml",
            "window-rules.toml",
            "parts/nested.toml",
            ".config.toml.vespera-routes.toml",
        ] {
            assert!(destinations.contains(&name.to_string()), "missing {name}");
        }
        for (source, destination) in sources.iter().zip(destinations.iter()) {
            assert!(Path::new(source).is_absolute());
            assert!(
                result.directory.join(destination).is_file(),
                "{destination} was not copied"
            );
        }
        let manifest = fs::read_to_string(result.directory.join("manifest.txt")).unwrap();
        assert!(
            manifest
                .lines()
                .next()
                .unwrap()
                .starts_with("# vespera export ")
        );
        assert_eq!(manifest.lines().count(), result.files + 1);
        assert_eq!(
            fs::read_to_string(result.directory.join("config.toml")).unwrap(),
            main_text
        );
        assert_eq!(
            fs::read_to_string(result.directory.join("window-rules.toml")).unwrap(),
            rules_text
        );
        assert_eq!(
            fs::read_to_string(result.directory.join("parts/nested.toml")).unwrap(),
            nested_text
        );
        assert_eq!(fs::read_to_string(&root).unwrap(), main_text);
    }

    #[test]
    fn discovered_json_goes_under_external_and_missing_optional_is_skipped() {
        let env = TempEnv::new("external");
        let root = env.config.join("config.toml");
        fs::write(
            &root,
            "[appearance]\ncorner_radius = 8\n[include.optional]\nfiles = [\"missing.toml\"]\n",
        )
        .unwrap();
        fs::create_dir_all(env.state.join("vespera")).unwrap();
        fs::write(env.state.join("vespera/discovered.json"), "{\"files\": []}").unwrap();

        let config = ConfigModel::load(&root);
        assert_eq!(config.loaded.len(), 1);
        let result = export_to_exports_root(&config, &env.state).unwrap();

        let discovered = result.directory.join("external/0-discovered.json");
        assert!(discovered.is_file());
        assert_eq!(fs::read_to_string(&discovered).unwrap(), "{\"files\": []}");
        assert_eq!(result.files, 2);
        assert!(!result.directory.join("missing.toml").exists());
    }

    #[test]
    fn second_export_gets_a_unique_directory() {
        let env = TempEnv::new("unique");
        let root = env.config.join("config.toml");
        fs::write(&root, "[appearance]\ncorner_radius = 8\n").unwrap();
        let config = ConfigModel::load(&root);
        let exports = env.state.join("vespera").join("exports");
        fs::create_dir_all(&exports).unwrap();
        let stamps = stamp_window();
        let claimed = claim_directories(&exports, &stamps, |stamp| stamp.to_string());

        let first = export_to_exports_root(&config, &env.state).unwrap();
        let (first_base, first_suffix) =
            split_collision_suffix(&first.directory).unwrap_or_else(|| {
                panic!(
                    "{} has no collision suffix; the claimed-name collision was skipped",
                    first.directory.display()
                )
            });
        let first_stamp: u64 = first_base.parse().expect("numeric export directory");
        assert!(
            stamps.contains(&first_stamp),
            "the export skipped the claimed names: {}",
            first.directory.display()
        );
        assert_eq!(
            first_suffix, 0,
            "the first export did not take the first free suffix"
        );

        let second = export_to_exports_root(&config, &env.state).unwrap();
        let (second_base, second_suffix) = split_collision_suffix(&second.directory)
            .unwrap_or_else(|| {
                panic!(
                    "{} has no collision suffix; the claimed-name collision was skipped",
                    second.directory.display()
                )
            });
        let second_stamp: u64 = second_base.parse().expect("numeric export directory");
        assert!(stamps.contains(&second_stamp));
        if second_base == first_base {
            assert_eq!(
                second_suffix, 1,
                "a same-second export reused a claimed name"
            );
        } else {
            assert_eq!(second_suffix, 0);
        }

        assert_ne!(first.directory, second.directory);
        assert!(first.directory.is_dir());
        assert!(second.directory.is_dir());
        assert_eq!(first.files, second.files);
        assert_claims_untouched(&claimed);
    }

    #[test]
    fn no_config_folder_is_an_error() {
        let env = TempEnv::new("none");
        let config = ConfigModel::default();
        assert!(export_to_exports_root(&config, &env.state).is_err());
    }

    #[test]
    fn export_configs_to_creates_unique_dir_inside_destination() {
        let env = TempEnv::new("portal-basic");
        let root = env.config.join("config.toml");
        fs::write(&root, "# main\n[appearance]\ncorner_radius = 8\n").unwrap();
        let config = ConfigModel::load(&root);
        let main_text = fs::read_to_string(&root).unwrap();
        let destination = env.dir.join("portal-export");
        fs::create_dir_all(&destination).unwrap();

        let result = export_configs_to(&config, &destination).unwrap();

        assert_eq!(result.directory.parent(), Some(destination.as_path()));
        assert!(
            result
                .directory
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("vespera-export-")
        );
        assert!(result.directory.is_dir());
        assert_eq!(result.files, 1);
        assert!(result.directory.join("config.toml").is_file());
        let (sources, destinations) = manifest_names(&result.directory);
        assert_eq!(sources.len(), result.files);
        assert!(destinations.contains(&"config.toml".to_string()));
        let manifest = fs::read_to_string(result.directory.join("manifest.txt")).unwrap();
        assert!(
            manifest
                .lines()
                .next()
                .unwrap()
                .starts_with("# vespera export ")
        );
        assert_eq!(manifest.lines().count(), result.files + 1);
        assert_eq!(
            fs::read_to_string(result.directory.join("config.toml")).unwrap(),
            main_text
        );
        assert_eq!(fs::read_to_string(&root).unwrap(), main_text);
    }

    #[test]
    fn export_configs_to_second_export_gets_a_unique_directory() {
        let env = TempEnv::new("portal-unique");
        let root = env.config.join("config.toml");
        fs::write(&root, "[appearance]\ncorner_radius = 8\n").unwrap();
        let config = ConfigModel::load(&root);
        let destination = env.dir.join("portal-export");
        fs::create_dir_all(&destination).unwrap();
        let stamps = stamp_window();
        let names: Vec<String> = stamps
            .iter()
            .map(|stamp| format!("vespera-export-{}", utc_timestamp(*stamp)))
            .collect();
        let claimed = claim_directories(&destination, &stamps, |stamp| {
            format!("vespera-export-{}", utc_timestamp(stamp))
        });

        let first = export_configs_to(&config, &destination).unwrap();
        let (first_base, first_suffix) =
            split_collision_suffix(&first.directory).unwrap_or_else(|| {
                panic!(
                    "{} has no collision suffix; the claimed-name collision was skipped",
                    first.directory.display()
                )
            });
        assert!(
            names.contains(&first_base),
            "the export skipped the claimed names: {}",
            first.directory.display()
        );
        assert_eq!(
            first_suffix, 0,
            "the first export did not take the first free suffix"
        );

        let second = export_configs_to(&config, &destination).unwrap();
        let (second_base, second_suffix) = split_collision_suffix(&second.directory)
            .unwrap_or_else(|| {
                panic!(
                    "{} has no collision suffix; the claimed-name collision was skipped",
                    second.directory.display()
                )
            });
        assert!(names.contains(&second_base));
        if second_base == first_base {
            assert_eq!(
                second_suffix, 1,
                "a same-second export reused a claimed name"
            );
        } else {
            assert_eq!(second_suffix, 0);
        }

        assert_ne!(first.directory, second.directory);
        assert!(first.directory.is_dir());
        assert!(second.directory.is_dir());
        assert_eq!(first.files, second.files);
        assert_claims_untouched(&claimed);
    }

    #[test]
    fn export_configs_to_collision_suffix_does_not_overwrite() {
        let env = TempEnv::new("portal-collision");
        let root = env.config.join("config.toml");
        fs::write(&root, "[appearance]\ncorner_radius = 8\n").unwrap();
        let config = ConfigModel::load(&root);
        let destination = env.dir.join("portal-export");
        fs::create_dir_all(&destination).unwrap();
        let stamps = stamp_window();
        let names: Vec<String> = stamps
            .iter()
            .map(|stamp| format!("vespera-export-{}", utc_timestamp(*stamp)))
            .collect();
        let claimed = claim_directories(&destination, &stamps, |stamp| {
            format!("vespera-export-{}", utc_timestamp(stamp))
        });

        let result = export_configs_to(&config, &destination).unwrap();

        let (base, suffix) = split_collision_suffix(&result.directory).unwrap_or_else(|| {
            panic!(
                "{} has no collision suffix; the claimed-name collision was skipped",
                result.directory.display()
            )
        });
        assert!(
            names.contains(&base),
            "the export skipped the claimed names: {}",
            result.directory.display()
        );
        assert_eq!(suffix, 0, "the export did not take the first free suffix");
        assert_eq!(result.directory.parent(), Some(destination.as_path()));
        assert!(result.directory.is_dir());
        assert_claims_untouched(&claimed);
    }

    #[test]
    fn create_export_directory_uses_the_first_free_suffix() {
        let env = TempEnv::new("suffix-order");
        let parent = env.dir.join("claims");
        fs::create_dir_all(&parent).unwrap();
        fs::create_dir(parent.join("vespera-export-x")).unwrap();
        fs::write(parent.join("vespera-export-x/keep.txt"), "keep").unwrap();

        assert_eq!(
            create_export_directory(&parent, "vespera-export-x").unwrap(),
            parent.join("vespera-export-x-0")
        );
        for suffix in 1..10 {
            fs::create_dir(parent.join(format!("vespera-export-x-{suffix}"))).unwrap();
        }
        assert!(create_export_directory(&parent, "vespera-export-x").is_none());
        assert_eq!(
            fs::read_to_string(parent.join("vespera-export-x/keep.txt")).unwrap(),
            "keep"
        );
    }

    #[test]
    fn utc_timestamp_formats_epoch_seconds() {
        assert_eq!(utc_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_timestamp(1_762_000_000), "2025-11-01T12:26:40Z");
    }
}
