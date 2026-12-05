//! Packaging consistency checks for the Debian, RPM, and AppImage artifacts.
//!
//! These read the repository metadata, packaging scripts, release and CI
//! workflows, and shipped files only: no network, no process spawning, and no
//! installed packaging tools. The artifacts themselves are checked by
//! `tools/verify-packages.sh`.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use regex::Regex;
use toml::Value;

const BINARY_SOURCE: &str = "target/dist/vespera";
const BINARY_DEST: &str = "usr/bin/vespera";
const DESKTOP_NAME: &str = "dev.vespera.Vespera.desktop";
const ICON_NAME: &str = "dev.vespera.Vespera.svg";

/// Pinned AppImage tooling downloads; the release workflow checks both against
/// the digests in its own `SHA256SUMS` heredoc before building anything.
const APPIMAGETOOL_URL: &str =
    "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage";
const RUNTIME_URL: &str =
    "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64";

/// Marker that the version read is scoped to `[package]` rather than matching
/// the first `version =` anywhere in the manifest.
const PACKAGE_SCOPE_MARKER: &str = "^\\[package\\]$";

const NOTICE_NOCTALIA: &str = "LICENSES/Noctalia-MIT.txt";
const NOTICE_UMBRIEL: &str = "LICENSES/Umbriel-MIT.txt";

/// MPL-2.0 notice for the statically linked `freedesktop-desktop-entry` crate.
/// Unlike the MIT notices, the pinned paths keep it beside `CREDITS.md` in the
/// `.deb` and AppImage and directly in the RPM licence directory, so each
/// artifact name is pinned separately and must match the metadata, the
/// AppImage script, and the verifier allowlist.
const NOTICE_DESKTOP_ENTRY: &str = "LICENSES/freedesktop-desktop-entry-MPL-2.0.txt";
const NOTICE_DESKTOP_ENTRY_DEB: &str =
    "usr/share/doc/vespera/freedesktop-desktop-entry-MPL-2.0.txt";
const NOTICE_DESKTOP_ENTRY_RPM: &str =
    "usr/share/licenses/vespera/freedesktop-desktop-entry-MPL-2.0.txt";
const NOTICE_DESKTOP_ENTRY_APPIMAGE: &str =
    "usr/share/doc/vespera/freedesktop-desktop-entry-MPL-2.0.txt";

/// Exact independence disclaimer in `README.md`; the About page pins the same
/// sentence. Keep the wording in step with `ui/app.slint`.
const INDEPENDENCE_DISCLAIMER: &str = "Vespera is an unofficial, community-built project. It is not part of, affiliated with, or endorsed by the Noctalia or Umbriel projects.";

/// README phrasings that present Vespera as official, endorsed by, maintained
/// by, or a member of Noctalia or Umbriel. Every pattern ties the claim to a
/// project name, so nominative uses ("configures Umbriel", "Noctalia palette",
/// "part of the chord", "official upstream documentation") still pass.
const INDEPENDENCE_CLAIM_PATTERNS: [(&str, &str); 6] = [
    (
        "maintained by a project",
        r"\b(?:maintained|owned|governed|operated) by (?:the )?(?:noctalia|umbriel)\b",
    ),
    (
        "membership in a project",
        r"\b(?:member|part) of (?:the )?(?:noctalia|umbriel)\b",
    ),
    // "the official app of the Noctalia project" and wordings like it.
    (
        "official app of a project",
        r"\bofficial\b.{0,40}\b(?:app|application|settings|gui|client|tool|project|product|companion|frontend)\b.{0,40}\b(?:noctalia|umbriel)\b",
    ),
    // "the official Noctalia settings app" and wordings like it.
    (
        "official project app",
        r"\bofficial (?:noctalia|umbriel)(?: project)?(?: [a-z-]+){0,2} (?:app|application|settings|gui|client|tool|project|product|companion|frontend)\b",
    ),
    // "Noctalia's official app" and wordings like it.
    (
        "official project association",
        r"\b(?:noctalia|umbriel)(?: project)?(?:'s)? official(?: [a-z-]+){0,2} (?:app|application|settings|gui|client|tool|project|product|companion|frontend)\b",
    ),
    // "Vespera is the official app" / "the official Vespera app".
    (
        "official status for Vespera",
        r"\b(?:vespera\b.{0,40}\bofficial|official\b.{0,40}\bvespera)\b",
    ),
];

/// Third-party notices each artifact must install beside its credits. The MIT
/// notices cover the design language and the descriptions compiled into the
/// binary from `assets/metadata.generated.json`, and the MPL notice covers the
/// statically linked `freedesktop-desktop-entry` crate, so dropping any of them
/// is a licence regression, not a documentation tidy-up.
const DEB_NOTICES: [&str; 4] = [
    "usr/share/doc/vespera/CREDITS.md",
    "usr/share/doc/vespera/LICENSES/Noctalia-MIT.txt",
    "usr/share/doc/vespera/LICENSES/Umbriel-MIT.txt",
    NOTICE_DESKTOP_ENTRY_DEB,
];
const RPM_NOTICES: [&str; 4] = [
    "usr/share/licenses/vespera/CREDITS.md",
    "usr/share/licenses/vespera/LICENSES/Noctalia-MIT.txt",
    "usr/share/licenses/vespera/LICENSES/Umbriel-MIT.txt",
    NOTICE_DESKTOP_ENTRY_RPM,
];

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn cargo_manifest() -> Value {
    let path = manifest_dir().join("Cargo.toml");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    toml::from_str(&text).unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

fn text(relative: &str) -> String {
    let path = manifest_dir().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn table<'a>(value: &'a Value, key: &str) -> &'a Value {
    value
        .get(key)
        .unwrap_or_else(|| panic!("missing table `{key}`"))
}

fn as_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing string field `{key}`"))
}

fn assets(value: &Value) -> Vec<Asset> {
    value
        .get("assets")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("metadata has no `assets` array"))
        .iter()
        .map(Asset::from_entry)
        .collect()
}

struct Asset {
    source: String,
    dest: String,
    mode: String,
}

impl Asset {
    fn from_entry(entry: &Value) -> Self {
        if let Some(fields) = entry.as_array() {
            assert_eq!(
                fields.len(),
                3,
                "deb asset must be [source, dest, mode]: {entry}"
            );
            return Self {
                source: fields[0]
                    .as_str()
                    .expect("deb asset source is a string")
                    .to_owned(),
                dest: fields[1]
                    .as_str()
                    .expect("deb asset dest is a string")
                    .to_owned(),
                mode: fields[2]
                    .as_str()
                    .expect("deb asset mode is a string")
                    .to_owned(),
            };
        }
        Self {
            source: as_str(entry, "source").to_owned(),
            dest: as_str(entry, "dest").to_owned(),
            mode: as_str(entry, "mode").to_owned(),
        }
    }

    /// The path the asset ends up at inside the package. Debian metadata may
    /// name a directory, in which case the source file's name is appended.
    fn installed_path(&self) -> String {
        let installed = if self.dest.ends_with('/') {
            let name = Path::new(&self.source)
                .file_name()
                .unwrap_or_else(|| panic!("asset source has no file name: {}", self.source))
                .to_string_lossy();
            format!("{}/{}", self.dest.trim_end_matches('/'), name)
        } else {
            self.dest.clone()
        };
        format!("/{}", installed.trim_start_matches('/'))
    }
}

fn assert_install_path(dest: &str) {
    assert!(
        !dest.contains(".."),
        "destination {dest} contains a parent component"
    );
    let path = dest.strip_prefix('/').unwrap_or(dest);
    assert!(
        path.starts_with("usr/"),
        "destination {dest} is not under usr/"
    );
    let trimmed = path.trim_end_matches('/');
    assert!(!trimmed.is_empty(), "destination {dest} is empty");
    assert!(
        !trimmed.split('/').any(str::is_empty),
        "destination {dest} has an empty component"
    );
}

/// Asserts a `[package.metadata.*]` asset entry ships `source` at `installed`
/// with the shared `644` documentation mode. The source is pinned too, so a
/// differently named copy cannot stand in for the upstream notice.
fn assert_notice_asset(metadata_key: &str, source: &str, installed: &str) {
    let manifest = cargo_manifest();
    let metadata = table(&manifest, "package");
    let metadata = table(metadata, "metadata");
    let entries = assets(table(metadata, metadata_key));
    let entry = entries
        .iter()
        .find(|asset| asset.source == source)
        .unwrap_or_else(|| {
            let sources: Vec<&str> = entries.iter().map(|asset| asset.source.as_str()).collect();
            panic!("{metadata_key} assets do not ship {source}: {sources:?}")
        });
    assert_eq!(
        entry.installed_path(),
        format!("/{installed}"),
        "{metadata_key} must install {source} at /{installed}"
    );
    assert_eq!(
        entry.mode, "644",
        "{metadata_key} notice {source} must be mode 644 like the other documentation"
    );
}

/// A shell function body from its `name() {` line through its closing `}`.
/// Functions in the packaging scripts are top-level, so an unindented `}` ends
/// the body and nothing nested can be mistaken for it.
fn shell_function<'a>(body: &'a str, name: &str) -> &'a str {
    let header = format!("{name}()");
    let opening = format!("{header} {{");
    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let start = lines
        .iter()
        .position(|line| {
            let trimmed = line.trim_end();
            trimmed == header.as_str() || trimmed.starts_with(opening.as_str())
        })
        .unwrap_or_else(|| panic!("no shell function `{name}`"));
    let closing = lines[start + 1..]
        .iter()
        .position(|line| line.trim_end() == "}")
        .map(|offset| start + 1 + offset)
        .unwrap_or_else(|| panic!("shell function `{name}` is not closed"));

    let start_offset: usize = lines[..start].iter().map(|line| line.len()).sum();
    let end_offset = start_offset
        + lines[start..=closing]
            .iter()
            .map(|line| line.len())
            .sum::<usize>();
    &body[start_offset..end_offset]
}

/// The body of a here-document whose opening line mentions `marker`, plus the
/// index of the terminator line. Used to read the release workflow's pinned
/// `SHA256SUMS` without matching digests elsewhere in the file.
fn heredoc<'a>(body: &'a str, marker: &str) -> (Vec<&'a str>, usize) {
    let lines: Vec<&'a str> = body.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        if !line.contains(marker) || !line.contains("<<") {
            continue;
        }
        let delimiter = line
            .split_once("<<")
            .map(|(_, rest)| rest)
            .expect("heredoc start line contains `<<`");
        let delimiter = delimiter
            .trim()
            .trim_start_matches('-')
            .trim_matches(|character| character == '\'' || character == '"');
        assert!(
            !delimiter.is_empty(),
            "heredoc after {marker} has an empty delimiter"
        );

        let mut content = Vec::new();
        for (offset, cursor) in lines[index + 1..].iter().enumerate() {
            if cursor.trim() == delimiter {
                return (content, index + 1 + offset);
            }
            content.push(*cursor);
        }
        panic!("heredoc after {marker} is not closed by `{delimiter}`");
    }
    panic!("no heredoc after {marker}");
}

/// Whitespace- and quoting-insensitive shell words: splits a command line on
/// whitespace, operators, and quotes so a bare command name can be compared
/// without matching substrings such as `licence` or `.ssh`.
fn shell_words(line: &str) -> Vec<&str> {
    line.split(|character: char| {
        character.is_whitespace()
            || matches!(
                character,
                ';' | '|' | '&' | '(' | ')' | '`' | '<' | '>' | '"' | '\''
            )
    })
    .filter(|word| !word.is_empty())
    .collect()
}

/// Command names invoked by a script, with paths reduced to their basename and
/// full-line comments ignored.
fn script_commands(body: &str) -> Vec<&str> {
    body.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(shell_words)
        .map(|word| word.rsplit('/').next().unwrap_or(word))
        .collect()
}

/// Whether `body` spells an artifact as `<prefix><variable><suffix>`, so a
/// shell-variable form is accepted without pinning the variable's name.
fn names_artifact(body: &str, prefix: &str, suffix: &str, variable: &str) -> bool {
    body.contains(&format!("{prefix}{variable}{suffix}"))
}

/// Text of the command lines in `section` that mention `needle`, including
/// backslash continuations. Comments and `failed` diagnostics are ignored so a
/// word in an error message cannot stand in for an actual invocation.
fn shell_command_text(section: &str, needle: &str) -> String {
    let mut command = String::new();
    let mut collecting = false;
    for line in section.lines() {
        let trimmed = line.trim_end();
        if collecting {
            command.push(' ');
            command.push_str(trimmed.trim_end_matches('\\'));
            collecting = trimmed.ends_with('\\');
            continue;
        }
        let start = line.trim_start();
        if start.starts_with('#') || start.starts_with("failed ") || !line.contains(needle) {
            continue;
        }
        command.push(' ');
        command.push_str(trimmed.trim_end_matches('\\'));
        collecting = trimmed.ends_with('\\');
    }
    command
}

/// A named step from the release workflow, from its `- name:` line to the next
/// step. Used to check that the copy and checksum steps agree on basenames.
fn workflow_step<'a>(workflow: &'a str, name: &str) -> &'a str {
    let marker = format!("- name: {name}");
    let lines: Vec<&str> = workflow.split_inclusive('\n').collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with(&marker))
        .unwrap_or_else(|| panic!("release.yml has no step named `{name}`"));
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.trim_start().starts_with("- name:"))
        .map(|offset| start + 1 + offset)
        .unwrap_or(lines.len());

    let start_offset: usize = lines[..start].iter().map(|line| line.len()).sum();
    let end_offset = start_offset
        + lines[start..end]
            .iter()
            .map(|line| line.len())
            .sum::<usize>();
    &workflow[start_offset..end_offset]
}

/// The trimmed lines of a shell `if` guard through its closing `fi`, so a
/// workflow guard is pinned to print its diagnostic and exit non-zero instead of
/// continuing to create a release.
fn assert_guard_fails(lines: &[&str], guard: usize, message: &str, label: &str) {
    let block: Vec<&str> = lines[guard..]
        .iter()
        .take_while(|line| **line != "fi")
        .copied()
        .collect();
    assert!(
        block
            .iter()
            .any(|line| line.contains("echo") && line.contains(message)),
        "the {label} guard does not print `{message}`: {block:?}"
    );
    assert!(
        block.contains(&"exit 1"),
        "the {label} guard does not exit non-zero: {block:?}"
    );
}

/// Leading spaces of a YAML line; the workflows indent with spaces only.
fn indent_width(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// A mapping entry `key:` at exactly `indent`, from its header line through the
/// last more-indented line before the next entry. Returns `None` when the key is
/// absent, so a trigger filter can be asserted absent instead of grepped.
fn yaml_entry<'a>(block: &[&'a str], indent: usize, key: &str) -> Option<Vec<&'a str>> {
    let header = format!("{key}:");
    let start = block.iter().position(|line| {
        indent_width(line) == indent && {
            let trimmed = line.trim_start();
            trimmed == header || trimmed.starts_with(&format!("{header} "))
        }
    })?;
    let mut end = start + 1;
    while end < block.len() && (block[end].trim().is_empty() || indent_width(block[end]) > indent) {
        end += 1;
    }
    Some(block[start..end].to_vec())
}

/// Every mapping entry at exactly `indent`, so a job can be found by what it
/// runs rather than by a fixed name.
fn yaml_entries<'a>(block: &[&'a str], indent: usize) -> Vec<(String, Vec<&'a str>)> {
    let mut entries = Vec::new();
    let mut index = 0;
    while index < block.len() {
        let line = block[index];
        let trimmed = line.trim_start();
        if line.trim().is_empty() || indent_width(line) != indent || trimmed.starts_with('#') {
            index += 1;
            continue;
        }
        let Some((key, _)) = trimmed.split_once(':') else {
            index += 1;
            continue;
        };
        let mut end = index + 1;
        while end < block.len()
            && (block[end].trim().is_empty() || indent_width(block[end]) > indent)
        {
            end += 1;
        }
        entries.push((key.trim().to_owned(), block[index..end].to_vec()));
        index = end;
    }
    entries
}

/// The scalar after the `key:` in an entry header, with surrounding quotes
/// removed.
fn yaml_scalar(entry: &[&str]) -> String {
    let header = entry.first().unwrap_or_else(|| panic!("empty YAML entry"));
    let (_, value) = header
        .trim_start()
        .split_once(':')
        .unwrap_or_else(|| panic!("YAML header has no `:`: {header}"));
    value
        .trim()
        .trim_start_matches(['\'', '"'])
        .trim_end_matches(['\'', '"'])
        .trim()
        .to_owned()
}

/// Values of a scalar list entry, inline (`needs: [check]`) or block (`- check`).
fn yaml_list(entry: &[&str]) -> Vec<String> {
    let mut values = Vec::new();
    let header = entry
        .first()
        .unwrap_or_else(|| panic!("empty YAML list entry"));
    if let Some((_, inline)) = header.trim_start().split_once(':') {
        values.extend(
            inline
                .split(|character: char| {
                    character.is_whitespace() || matches!(character, ',' | '[' | ']' | '\'' | '"')
                })
                .filter(|word| !word.is_empty())
                .map(str::to_owned),
        );
    }
    for line in &entry[1..] {
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            values.push(item.trim().trim_matches(['\'', '"']).to_owned());
        }
    }
    values
}

/// Shell text of every `run:` step in a workflow block, including block-scalar
/// bodies, so a job's commands can be asserted against what it actually runs.
fn run_scripts(block: &[&str]) -> String {
    let mut scripts = String::new();
    let mut index = 0;
    while index < block.len() {
        let line = block[index];
        let trimmed = line.trim_start();
        let trimmed = trimmed.strip_prefix("- ").unwrap_or(trimmed);
        let Some(rest) = trimmed.strip_prefix("run:") else {
            index += 1;
            continue;
        };
        let indent = indent_width(line);
        scripts.push_str(rest.trim().trim_start_matches('|').trim());
        scripts.push('\n');
        index += 1;
        while index < block.len()
            && (block[index].trim().is_empty() || indent_width(block[index]) > indent)
        {
            if indent_width(block[index]) > indent {
                scripts.push_str(block[index].trim_start());
                scripts.push('\n');
            }
            index += 1;
        }
    }
    scripts
}

/// The CI job that builds the packages, found by what it runs rather than by
/// its name, so a renamed job still has to publish from the building job.
fn ci_package_job<'a>(lines: &[&'a str]) -> (String, Vec<&'a str>) {
    let jobs = yaml_entry(lines, 0, "jobs").expect("ci.yml has no `jobs:` section");
    yaml_entries(&jobs, 2)
        .into_iter()
        .find(|(_, job)| run_scripts(job).contains("tools/package-local.sh"))
        .unwrap_or_else(|| {
            panic!("ci.yml has no job that builds packages with tools/package-local.sh")
        })
}

/// One block per step in a job's `steps:` list, including a step's own fields.
fn ci_job_steps<'a>(job: &[&'a str]) -> Vec<Vec<&'a str>> {
    let steps =
        yaml_entry(job, 4, "steps").unwrap_or_else(|| panic!("CI job has no `steps:` list"));
    let indent = steps
        .iter()
        .find(|line| indent_width(line) > 4 && line.trim_start().starts_with("- "))
        .map(|line| indent_width(line))
        .unwrap_or_else(|| panic!("CI job `steps:` list is empty"));
    yaml_entries(&steps, indent)
        .into_iter()
        .map(|(_, step)| step)
        .collect()
}

/// The step that publishes with the `gh` CLI, which must live in the packaging
/// job so it can only run after the tests and package verification pass.
fn ci_publish_step<'a>(job: &[&'a str]) -> Vec<&'a str> {
    ci_job_steps(job)
        .into_iter()
        .find(|step| run_scripts(step).contains("gh release"))
        .unwrap_or_else(|| panic!("CI packaging job has no step that publishes with the `gh` CLI"))
}

/// Whether a CI step runs `uses: <prefix>...`, so a step is found by the action
/// it invokes rather than by a name a rename could move.
fn ci_step_uses(step: &[&str], prefix: &str) -> bool {
    step.iter().any(|line| {
        let trimmed = line.trim_start();
        trimmed
            .strip_prefix("- ")
            .unwrap_or(trimmed)
            .starts_with(prefix)
    })
}

/// A YAML scalar with whitespace and quotes folded away, so a workflow `if:`
/// expression compares independent of spacing and quoting.
fn yaml_expression(entry: &[&str]) -> String {
    yaml_scalar(entry)
        .chars()
        .filter(|character| !character.is_whitespace() && !matches!(character, '\'' | '"'))
        .collect()
}

/// Package names from every `apt-get install` command in a workflow, following
/// backslash continuations and dropping flags, so lists compare as names.
fn apt_packages(body: &str) -> Vec<String> {
    let mut packages = Vec::new();
    let mut installing = false;
    for line in body.lines() {
        let active = installing || line.contains("apt-get install");
        if active {
            packages.extend(
                line.trim_end_matches('\\')
                    .split_whitespace()
                    .filter(|word| !word.starts_with('-'))
                    .filter(|word| !matches!(*word, "sudo" | "apt-get" | "install"))
                    .map(str::to_owned),
            );
        }
        installing = active && line.trim_end().ends_with('\\');
    }
    packages
}

/// `case` arms whose pattern and `;;` sit on one line, which is the shape of
/// the payload allowlist in `tools/verify-packages.sh`.
fn case_arm_patterns(body: &str) -> Vec<&str> {
    body.lines()
        .filter_map(|line| {
            let arm = line.trim().strip_suffix(";;")?.trim();
            let (pattern, _) = arm.rsplit_once(')')?;
            Some(pattern.trim())
        })
        .collect()
}

/// The payload allowlist must name each shipped path; a wildcard arm would let
/// an unexpected file through verification.
fn assert_no_wildcard_payload_allowlist(body: &str) {
    let patterns = case_arm_patterns(body);
    assert!(
        !patterns.is_empty(),
        "tools/verify-packages.sh has no single-line `case` arms to inspect"
    );
    for pattern in patterns {
        for alternative in pattern.split('|') {
            let alternative = alternative.trim();
            let Some((kind, path)) = alternative.split_once(':') else {
                continue;
            };
            if !matches!(kind, "*" | "deb" | "rpm" | "appimage") {
                continue;
            }
            assert!(
                !path
                    .chars()
                    .any(|character| matches!(character, '*' | '?' | '[')),
                "tools/verify-packages.sh payload allowlist arm `{alternative}` accepts a wildcard; every shipped path must be named explicitly"
            );
        }
    }
}

#[test]
fn package_identity_matches_the_project() {
    let manifest = cargo_manifest();
    let package = table(&manifest, "package");

    assert_eq!(as_str(package, "name"), "vespera");
    assert_eq!(as_str(package, "license"), "GPL-3.0-or-later");
    assert_eq!(
        as_str(package, "repository"),
        "https://github.com/jensend6965/vespera-umbriel-gui-settings"
    );

    let version = as_str(package, "version");
    assert_eq!(
        version.split('.').count(),
        3,
        "version {version} does not have three parts"
    );
    assert!(
        version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())),
        "version {version} does not have three numeric parts"
    );
}

#[test]
fn deb_metadata_declares_admin_section_dependencies_and_disclaimer() {
    let manifest = cargo_manifest();
    let deb = table(table(&manifest, "package"), "metadata");
    let deb = table(deb, "deb");

    assert_eq!(
        as_str(deb, "maintainer"),
        "Vespera contributors <83905737+jensend6965@users.noreply.github.com>"
    );
    assert_eq!(as_str(deb, "section"), "admin");
    assert_eq!(as_str(deb, "priority"), "optional");

    // The artifacts target the glibc 2.35 baseline the release workflow builds
    // on (ubuntu-22.04); a bare `libc6` would let an older host install a
    // binary it cannot run.
    let depends = as_str(deb, "depends");
    for dependency in ["libc6 (>= 2.35)", "libfontconfig1", "libgcc-s1"] {
        assert!(
            depends.split(',').any(|entry| entry.trim() == dependency),
            "deb depends lacks `{dependency}`: {depends}"
        );
    }

    let description = as_str(deb, "extended-description");
    assert!(
        description.contains("Unofficial"),
        "deb extended description does not say Unofficial: {description}"
    );
    assert!(
        description.contains("Not affiliated with or endorsed by the Noctalia or Umbriel projects"),
        "deb extended description lost the no-affiliation disclaimer: {description}"
    );
}

#[test]
fn deb_metadata_omits_the_debian_revision_so_the_package_basename_is_stable() {
    // cargo-deb appends `-<revision>` to the emitted .deb name when a revision
    // is set, so a non-empty revision would emit `vespera_<version>-1_amd64.deb`
    // while the workflow distributes and verify-packages.sh expects
    // `vespera_<version>_amd64.deb`. Keeping the field empty is what makes the
    // published basename equal the emitted one.
    let manifest = cargo_manifest();
    let deb = table(table(&manifest, "package"), "metadata");
    let deb = table(deb, "deb");

    assert_eq!(
        as_str(deb, "name"),
        "vespera",
        "the .deb name must stay the package name so the basename is `vespera_<version>_amd64.deb`"
    );
    assert_eq!(
        as_str(deb, "revision"),
        "",
        "a non-empty `revision` makes cargo-deb emit `vespera_<version>-<revision>_amd64.deb`, drifting from the distributed name"
    );
}

#[test]
fn rpm_metadata_pins_runtime_libraries_and_disables_automatic_requires() {
    let manifest = cargo_manifest();
    let rpm = table(table(&manifest, "package"), "metadata");
    let rpm = table(rpm, "generate-rpm");

    assert_eq!(as_str(rpm, "license"), "GPL-3.0-or-later");
    assert!(
        as_str(rpm, "summary").contains("Unofficial"),
        "rpm summary does not say Unofficial: {}",
        as_str(rpm, "summary")
    );
    assert_eq!(
        as_str(rpm, "auto-req"),
        "no",
        "auto-req must stay disabled so host library versions do not leak into the package"
    );

    // The glibc floor matches the ubuntu-22.04 build host and the .deb pin.
    let requires = table(rpm, "requires");
    assert_eq!(
        requires.get("glibc").and_then(Value::as_str),
        Some(">= 2.35"),
        "rpm requires glibc must pin the 2.35 baseline"
    );
    for dependency in ["fontconfig", "libgcc"] {
        assert_eq!(
            requires.get(dependency).and_then(Value::as_str),
            Some("*"),
            "rpm requires {dependency} without a version wildcard"
        );
    }
}

#[test]
fn packaged_assets_are_repository_files_installed_inside_the_package() {
    let manifest = cargo_manifest();
    let metadata = table(&manifest, "package");
    let metadata = table(metadata, "metadata");
    let mut packaged = assets(table(metadata, "deb"));
    packaged.extend(assets(table(metadata, "generate-rpm")));
    assert!(!packaged.is_empty(), "no packaging assets are declared");

    let root = manifest_dir();
    let canonical_root = root
        .canonicalize()
        .unwrap_or_else(|error| panic!("canonicalize {}: {error}", root.display()));
    for asset in &packaged {
        assert_install_path(&asset.dest);
        assert!(
            asset.mode.len() == 3 && asset.mode.bytes().all(|byte| (b'0'..=b'7').contains(&byte)),
            "asset mode {} is not three octal digits for {}",
            asset.mode,
            asset.source
        );

        let source = Path::new(&asset.source);
        assert!(
            source.is_relative(),
            "asset source {} must be relative to the repository",
            asset.source
        );
        assert!(
            source
                .components()
                .all(|component| !matches!(component, Component::ParentDir)),
            "asset source {} escapes the repository",
            asset.source
        );
        for forbidden in ["src", "tests", ".github", ".git"] {
            assert!(
                !source.starts_with(forbidden),
                "asset source {} comes from {forbidden}/",
                asset.source
            );
        }
        assert_ne!(
            source,
            Path::new("assets/metadata.generated.json"),
            "generated metadata must not be packaged as a user-facing asset"
        );

        if source == Path::new(BINARY_SOURCE) {
            // cargo produces the release binary after the test target runs, so it
            // may not exist on a clean checkout; every other source is checked now.
            let binary = root.join(source);
            if binary.exists() {
                assert!(
                    fs::metadata(&binary)
                        .unwrap_or_else(|error| panic!("stat {}: {error}", binary.display()))
                        .is_file(),
                    "asset source {} is not a regular file",
                    asset.source
                );
            }
            continue;
        }

        let path = root.join(source);
        let metadata = fs::metadata(&path)
            .unwrap_or_else(|error| panic!("asset source {} is missing: {error}", asset.source));
        assert!(
            metadata.is_file(),
            "asset source {} is not a regular file",
            asset.source
        );
        let canonical = path
            .canonicalize()
            .unwrap_or_else(|error| panic!("canonicalize {}: {error}", path.display()));
        assert!(
            canonical.starts_with(&canonical_root),
            "asset source {} resolves outside the repository",
            asset.source
        );
    }
}

#[test]
fn desktop_entry_and_icon_identify_the_application() {
    let desktop = text(&format!("data/{DESKTOP_NAME}"));
    let fields: BTreeMap<&str, &str> = desktop
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
        .collect();

    assert_eq!(fields.get("Exec").copied(), Some("vespera"));
    assert_eq!(fields.get("Icon").copied(), Some("dev.vespera.Vespera"));
    assert_eq!(
        fields.get("StartupWMClass").copied(),
        Some("dev.vespera.Vespera")
    );
    assert_eq!(fields.get("Terminal").copied(), Some("false"));
    let categories = fields.get("Categories").copied().unwrap_or_else(|| {
        panic!("desktop entry has no Categories");
    });
    assert!(!categories.is_empty(), "desktop entry has empty Categories");
    assert!(
        categories.ends_with(';'),
        "desktop entry Categories must be semicolon-terminated: {categories}"
    );

    let icon_path = manifest_dir().join(format!("data/{ICON_NAME}"));
    let metadata = fs::metadata(&icon_path)
        .unwrap_or_else(|error| panic!("read {}: {error}", icon_path.display()));
    assert!(metadata.len() > 0, "icon {} is empty", icon_path.display());
    let icon = text(&format!("data/{ICON_NAME}"));
    assert!(
        icon.trim_start().starts_with("<svg"),
        "icon {} is not SVG",
        icon_path.display()
    );
}

/// Returns the first claim in `readme` that presents Vespera as official,
/// endorsed by, maintained by, or a member of Noctalia or Umbriel, or `None`
/// when the names appear only as the projects Vespera configures or draws from.
fn independence_violation(readme: &str) -> Option<String> {
    // The pinned disclaimer carries the negations; accept equivalent denials
    // elsewhere too, so a reworded disclaimer is not a false positive.
    let mut remainder = readme.replace(INDEPENDENCE_DISCLAIMER, "").to_lowercase();
    for negation in [
        "unofficial",
        "not maintained by",
        "not owned by",
        "not governed by",
        "not operated by",
        "not a member of",
        "not part of",
        "not an official",
        "not the official",
        "not official",
        "not endorsed",
        "not affiliated",
        "not approved by",
        "not backed by",
        "not an endorsement",
        "no endorsement",
    ] {
        remainder = remainder.replace(negation, "");
    }
    // Prose wraps, so match against collapsed whitespace.
    let claims = remainder.split_whitespace().collect::<Vec<_>>().join(" ");

    for term in ["endorse", "affiliat"] {
        if claims.contains(term) {
            return Some(term.to_owned());
        }
    }
    for (claim, pattern) in INDEPENDENCE_CLAIM_PATTERNS {
        let pattern = Regex::new(pattern).expect("valid independence claim pattern");
        if let Some(matched) = pattern.find(&claims) {
            return Some(format!("`{claim}`: {:?}", matched.as_str()));
        }
    }
    None
}

#[test]
fn license_and_readme_state_the_gpl_terms_and_independence() {
    let license = text("LICENSE");
    assert!(
        license.contains("GNU GENERAL PUBLIC LICENSE"),
        "LICENSE is not the GNU General Public License"
    );
    assert!(
        license.contains("Version 3"),
        "LICENSE is not version 3 of the GNU General Public License"
    );

    let readme = text("README.md");
    assert!(
        readme.contains(INDEPENDENCE_DISCLAIMER),
        "README.md no longer carries the exact independence disclaimer: {INDEPENDENCE_DISCLAIMER:?}"
    );

    // A project may be named as the thing Vespera configures or takes design
    // cues from; it may not be presented as Vespera's owner, maintainer,
    // endorser, or project home.
    if let Some(claim) = independence_violation(&readme) {
        panic!("README.md claims outside the independence disclaimer: {claim}");
    }
}

#[test]
fn third_party_mit_notices_carry_the_upstream_permission_grant() {
    for notice in [NOTICE_NOCTALIA, NOTICE_UMBRIEL] {
        let path = manifest_dir().join(notice);
        let metadata = fs::metadata(&path).unwrap_or_else(|error| panic!("read {notice}: {error}"));
        assert!(metadata.is_file(), "{notice} is not a regular file");
        assert!(
            metadata.len() > 0,
            "{notice} is empty; a placeholder must not pass"
        );

        let body = text(notice);
        for clause in [
            "MIT License",
            "Permission is hereby granted",
            "THE SOFTWARE IS PROVIDED \"AS IS\"",
        ] {
            assert!(
                body.contains(clause),
                "{notice} lost `{clause}`; the packaged MIT notice must be the upstream grant, not a placeholder"
            );
        }
    }
}

#[test]
fn credits_reference_the_packaged_mit_notices_and_appimage_runtime() {
    let credits = text("CREDITS.md");
    for notice in [NOTICE_NOCTALIA, NOTICE_UMBRIEL] {
        assert!(
            credits.contains(notice),
            "CREDITS.md no longer references {notice}; the packaged copy would be unreferenced"
        );
    }
    assert!(
        credits.contains("AppImage type-2 runtime"),
        "CREDITS.md no longer carries the AppImage type-2 runtime notice"
    );
    assert!(
        credits.contains("https://github.com/AppImage/type2-runtime"),
        "CREDITS.md no longer names the AppImage type-2 runtime source"
    );
}

#[test]
fn deb_metadata_installs_the_desktop_entry_mpl_notice() {
    assert_notice_asset("deb", NOTICE_DESKTOP_ENTRY, NOTICE_DESKTOP_ENTRY_DEB);
}

#[test]
fn rpm_metadata_installs_the_desktop_entry_mpl_notice() {
    assert_notice_asset(
        "generate-rpm",
        NOTICE_DESKTOP_ENTRY,
        NOTICE_DESKTOP_ENTRY_RPM,
    );
}

#[test]
fn appimage_script_installs_the_desktop_entry_mpl_notice() {
    let body = text("tools/package-appimage.sh");
    let source = format!("$root/{NOTICE_DESKTOP_ENTRY}");
    let destination = format!("\"$appdir/{NOTICE_DESKTOP_ENTRY_APPIMAGE}\"");
    assert!(
        body.lines().any(|line| {
            let line = line.trim_start();
            line.starts_with("install ")
                && line.contains(&format!("\"{source}\""))
                && line.contains(&destination)
        }),
        "tools/package-appimage.sh does not install `{source}` to `{destination}` in the AppDir"
    );
}

#[test]
fn desktop_entry_mpl_notice_carries_the_upstream_license_text() {
    let path = manifest_dir().join(NOTICE_DESKTOP_ENTRY);
    let metadata =
        fs::metadata(&path).unwrap_or_else(|error| panic!("read {NOTICE_DESKTOP_ENTRY}: {error}"));
    assert!(
        metadata.is_file(),
        "{NOTICE_DESKTOP_ENTRY} is not a regular file"
    );
    assert!(
        metadata.len() > 0,
        "{NOTICE_DESKTOP_ENTRY} is empty; a placeholder must not pass"
    );

    let body = text(NOTICE_DESKTOP_ENTRY);
    for clause in [
        "Mozilla Public License Version 2.0",
        "This Source Code Form is subject to the terms of the Mozilla Public",
        "MPL",
    ] {
        assert!(
            body.contains(clause),
            "{NOTICE_DESKTOP_ENTRY} lost `{clause}`; the packaged MPL notice must be the upstream text, not a placeholder"
        );
    }
    assert!(
        body.contains("Exhibit A") && body.contains("Exhibit B"),
        "{NOTICE_DESKTOP_ENTRY} is not the complete MPL-2.0 text with both exhibits"
    );
}

#[test]
fn credits_and_plan_record_the_desktop_entry_mpl_dependency() {
    let credits = text("CREDITS.md");
    for required in [
        "freedesktop-desktop-entry",
        "0.8.4",
        "MPL-2.0",
        NOTICE_DESKTOP_ENTRY,
    ] {
        assert!(
            credits.contains(required),
            "CREDITS.md does not name `{required}`; the packaged MPL notice would be unreferenced"
        );
    }

    let plan = text("PLAN.md");
    let row = plan
        .lines()
        .find(|line| line.contains("freedesktop-desktop-entry") && line.contains("MPL-2.0"))
        .unwrap_or_else(|| {
            panic!("PLAN.md has no freedesktop-desktop-entry MPL-2.0 row in its dependency table")
        });
    assert!(
        row.contains("0.8.4"),
        "PLAN.md's MPL row does not pin the dependency version: {row}"
    );
}

#[test]
fn packaging_scripts_are_executable_and_offline() {
    let scripts = [
        "tools/package-appimage.sh",
        "tools/package-local.sh",
        "tools/verify-packages.sh",
    ];
    for script in scripts {
        let path = manifest_dir().join(script);
        let metadata = fs::metadata(&path).unwrap_or_else(|error| panic!("read {script}: {error}"));
        assert!(metadata.is_file(), "{script} is not a regular file");
        let mode = metadata.permissions().mode();
        assert_ne!(
            mode & 0o111,
            0o000,
            "{script} is not executable (mode {:o})",
            mode & 0o777
        );
    }

    for script in scripts {
        let body = text(script);
        let commands = script_commands(&body);
        // `git log` is fine for SOURCE_DATE_EPOCH; no other external command may
        // reach the network, another host, or a privilege boundary.
        for forbidden in ["sudo", "curl", "wget", "ssh", "scp", "rsync", "nc"] {
            assert!(
                !commands.contains(&forbidden),
                "{script} invokes `{forbidden}`; packaging stays offline and unprivileged"
            );
        }
    }
}

#[test]
fn packages_install_the_binary_desktop_licence_and_notices() {
    let manifest = cargo_manifest();
    let metadata = table(&manifest, "package");
    let metadata = table(metadata, "metadata");
    let deb: Vec<String> = assets(table(metadata, "deb"))
        .iter()
        .map(Asset::installed_path)
        .collect();
    let rpm: Vec<String> = assets(table(metadata, "generate-rpm"))
        .iter()
        .map(Asset::installed_path)
        .collect();

    let binary = format!("/{BINARY_DEST}");
    let desktop = format!("/usr/share/applications/{DESKTOP_NAME}");
    let icon = format!("/usr/share/icons/hicolor/scalable/apps/{ICON_NAME}");
    let expected = [
        binary.as_str(),
        desktop.as_str(),
        icon.as_str(),
        "/usr/share/doc/vespera/README.md",
        "/usr/share/doc/vespera/CHANGELOG.md",
    ];
    for (label, installed) in [("deb", &deb), ("rpm", &rpm)] {
        for path in expected {
            assert!(
                installed.iter().any(|installed| installed == path),
                "{label} does not install {path}: {installed:?}"
            );
        }
    }
    assert!(
        deb.iter()
            .any(|path| path == "/usr/share/doc/vespera/copyright"),
        "deb does not install the licence as /usr/share/doc/vespera/copyright: {deb:?}"
    );
    assert!(
        rpm.iter()
            .any(|path| path == "/usr/share/licenses/vespera/LICENSE"),
        "rpm does not install the licence under /usr/share/licenses: {rpm:?}"
    );

    // `CREDITS.md` references `LICENSES/*.txt` relative to itself, so each
    // artifact must install the credits and both notices under the same root.
    // These are the exact paths `tools/verify-packages.sh` expects to find.
    for (label, installed, notices) in [("deb", &deb, DEB_NOTICES), ("rpm", &rpm, RPM_NOTICES)] {
        for notice in notices {
            let path = format!("/{notice}");
            assert!(
                installed.iter().any(|installed| installed == &path),
                "{label} does not install the third-party notice {path}: {installed:?}"
            );
        }
        let root = notices[0]
            .rsplit_once('/')
            .map(|(root, _)| root)
            .unwrap_or_else(|| panic!("notice {} has no directory", notices[0]));
        for reference in [NOTICE_NOCTALIA, NOTICE_UMBRIEL] {
            let resolved = format!("/{root}/{reference}");
            assert!(
                installed.iter().any(|installed| installed == &resolved),
                "{label} does not install {resolved}, so CREDITS.md's reference to {reference} dangles"
            );
        }
    }
}

#[test]
fn appimage_script_installs_the_licence_credits_and_mit_notices() {
    let body = text("tools/package-appimage.sh");
    let installs = [
        ("$root/LICENSE", "usr/share/licenses/vespera/LICENSE"),
        ("$root/CREDITS.md", "usr/share/doc/vespera/CREDITS.md"),
        (
            "$root/LICENSES/Noctalia-MIT.txt",
            "usr/share/doc/vespera/LICENSES/Noctalia-MIT.txt",
        ),
        (
            "$root/LICENSES/Umbriel-MIT.txt",
            "usr/share/doc/vespera/LICENSES/Umbriel-MIT.txt",
        ),
    ];
    for (source, target) in installs {
        let destination = format!("\"$appdir/{target}\"");
        assert!(
            body.lines().any(|line| {
                let line = line.trim_start();
                line.starts_with("install ")
                    && line.contains(&format!("\"{source}\""))
                    && line.contains(&destination)
            }),
            "tools/package-appimage.sh does not install `{source}` to `{destination}` in the AppDir"
        );
    }
    assert!(
        body.contains("\"$appdir/usr/share/doc/vespera/LICENSES\""),
        "tools/package-appimage.sh does not create the LICENSES directory the notices need"
    );
}

#[test]
fn verify_script_requires_the_documentation_and_notice_paths_per_artifact() {
    let body = text("tools/verify-packages.sh");
    for (function, notices) in [
        ("verify_deb", DEB_NOTICES),
        ("verify_rpm", RPM_NOTICES),
        ("verify_appimage", DEB_NOTICES),
    ] {
        let section = shell_function(&body, function);
        for notice in notices {
            assert!(
                section.lines().any(|line| {
                    let mut words = line.split_whitespace();
                    let command = words.next();
                    let _archive = words.next();
                    let path = words.next();
                    command == Some("expect_path") && path == Some(notice)
                }),
                "tools/verify-packages.sh::{function} does not require {notice} with `expect_path`"
            );
        }
    }

    // The payload allowlist must name the notices rather than accept a wildcard
    // documentation branch.
    for (kind, notices) in [
        ("deb", DEB_NOTICES),
        ("rpm", RPM_NOTICES),
        ("appimage", DEB_NOTICES),
    ] {
        for notice in notices {
            let arm = format!("{kind}:{notice}");
            assert!(
                body.contains(&arm),
                "tools/verify-packages.sh payload allowlist has no `{arm}` arm, so the notice would fail verification"
            );
        }
    }
    assert_no_wildcard_payload_allowlist(&body);
}

#[test]
fn verify_script_checks_package_identity_and_requires() {
    let body = text("tools/verify-packages.sh");

    let deb = shell_function(&body, "verify_deb");
    let deb_command = shell_command_text(deb, "dpkg-deb -f");
    assert!(
        !deb_command.trim().is_empty(),
        "tools/verify-packages.sh no longer reads .deb control metadata with dpkg-deb -f"
    );
    let deb_words = shell_words(&deb_command);
    for field in ["Package", "Version", "Depends"] {
        assert!(
            deb_words.contains(&field),
            "tools/verify-packages.sh no longer asks dpkg-deb -f for {field}: {deb_command}"
        );
    }
    // Keep the script's floor in step with the manifest pins above.
    assert!(
        deb.contains("libc6 (>= 2.35)"),
        "tools/verify-packages.sh no longer checks the libc6 2.35 dependency"
    );

    let rpm = shell_function(&body, "verify_rpm");
    let rpm_identity = shell_command_text(rpm, "rpm -qp --qf");
    assert!(
        !rpm_identity.trim().is_empty(),
        "tools/verify-packages.sh no longer queries .rpm name/version with rpm -qp --qf"
    );
    for marker in ["%{NAME}", "%{VERSION}"] {
        assert!(
            rpm_identity.contains(marker),
            "tools/verify-packages.sh no longer checks `{marker}` for the .rpm: {rpm_identity}"
        );
    }
    assert!(
        !shell_command_text(rpm, "rpm -qp --requires")
            .trim()
            .is_empty(),
        "tools/verify-packages.sh no longer checks .rpm requires with rpm -qp --requires"
    );
    assert!(
        rpm.contains("glibc >= 2.35"),
        "tools/verify-packages.sh no longer checks the glibc 2.35 requirement"
    );
    for requirement in ["fontconfig", "libgcc"] {
        assert!(
            rpm.contains(requirement),
            "tools/verify-packages.sh no longer checks the {requirement} requirement"
        );
    }
    assert!(
        body.contains("command -v rpm2archive"),
        "tools/verify-packages.sh no longer fails when rpm2archive is missing"
    );
    assert!(
        body.contains("apt-get install rpm2cpio"),
        "tools/verify-packages.sh no longer names the package that provides rpm2archive"
    );

    // The payload is read as the `rpm2archive` tar stream; identity and requires
    // above must keep coming from `rpm -qp`.
    assert!(
        rpm.contains("tar -tf \"$payload\""),
        "tools/verify-packages.sh no longer lists the rpm2archive stream with `tar -tf \"$payload\"`"
    );
    assert!(
        rpm.contains("tar -xf \"$payload\" -C \"$extract\""),
        "tools/verify-packages.sh no longer extracts the rpm2archive stream with `tar -xf \"$payload\" -C \"$extract\"`"
    );
}

#[test]
fn verify_script_streams_the_rpm_payload_through_rpm2archive() {
    let body = text("tools/verify-packages.sh");
    let rpm = shell_function(&body, "verify_rpm");

    // The `-` is mandatory: with a path argument rpm2archive writes
    // `<artifact>.tgz` beside the artifact, exits 0, and leaves stdout empty.
    assert!(
        rpm.contains("rpm2archive - < \"$artifact\""),
        "tools/verify-packages.sh no longer streams the .rpm into rpm2archive on stdin"
    );
    // The old path is what failed on packages that omit RPMTAG_LONGARCHIVESIZE:
    // rpm2cpio exits 1 with empty stderr while writing a complete payload.
    for forbidden in ["rpm2cpio \"$artifact\"", "cpio -it"] {
        assert!(
            !body.contains(forbidden),
            "tools/verify-packages.sh still uses `{forbidden}` for the RPM payload"
        );
    }
}

#[test]
fn verify_script_rejects_an_empty_rpm2archive_payload() {
    let body = text("tools/verify-packages.sh");
    let rpm = shell_function(&body, "verify_rpm");

    // A zero-status run that wrote nothing must fail before tar can treat the
    // empty stream as an empty archive.
    assert!(
        rpm.contains("! -s \"$payload\""),
        "tools/verify-packages.sh no longer checks that rpm2archive wrote a payload"
    );
    assert!(
        rpm.lines().any(|line| {
            let line = line.trim_start();
            line.starts_with("failed ") && line.contains("rpm2archive wrote no payload")
        }),
        "tools/verify-packages.sh no longer fails an empty payload with `rpm2archive wrote no payload`"
    );
}

#[test]
fn verify_script_reports_rpm2archive_status_and_payload_bytes() {
    let body = text("tools/verify-packages.sh");
    let rpm = shell_function(&body, "verify_rpm");

    // rpm2cpio/rpm2archive 4.14-4.18 can exit non-zero with empty stderr, so the
    // diagnostic carries the status and stdout size instead of trusting stderr.
    assert!(
        rpm.contains("|| status=$?"),
        "tools/verify-packages.sh no longer captures rpm2archive's exit status"
    );
    assert!(
        rpm.lines().any(|line| {
            let line = line.trim_start();
            line.starts_with("failed ") && line.contains("rpm2archive failed with status")
        }),
        "tools/verify-packages.sh no longer reports the rpm2archive exit status"
    );
    assert!(
        rpm.contains("$bytes payload bytes"),
        "tools/verify-packages.sh no longer reports how many payload bytes rpm2archive wrote"
    );
    assert!(
        rpm.contains("[ -s \"$work/rpm.err\" ]"),
        "tools/verify-packages.sh no longer distinguishes empty stderr from a useful one"
    );
    assert!(
        rpm.contains("stdout and no stderr"),
        "tools/verify-packages.sh no longer explains an empty-stderr failure"
    );
}

#[test]
fn release_workflow_downloads_pinned_appimage_tooling_and_verifies_digests() {
    let workflow = text(".github/workflows/release.yml");
    for (label, url) in [
        ("appimagetool 1.9.1", APPIMAGETOOL_URL),
        ("type2 runtime 20251108", RUNTIME_URL),
    ] {
        assert!(
            workflow.contains(url),
            "release.yml does not download the pinned {label} from {url}"
        );
    }

    let (checks, end) = heredoc(&workflow, "SHA256SUMS");
    let mut names: Vec<&str> = Vec::new();
    for line in checks {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(
            fields.len(),
            2,
            "SHA256SUMS line is not `<digest> <file>`: `{line}`"
        );
        let digest = fields[0];
        assert_eq!(
            digest.len(),
            64,
            "SHA256SUMS digest is not 64 characters: `{line}`"
        );
        assert!(
            digest
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
            "SHA256SUMS digest is not lowercase hex: `{line}`"
        );
        assert!(
            digest.bytes().any(|byte| byte != b'0'),
            "SHA256SUMS digest is all zeroes: `{line}`"
        );
        names.push(fields[1]);
    }
    assert_eq!(
        names.len(),
        2,
        "SHA256SUMS must hold exactly two digests, got {names:?}"
    );
    for expected in ["appimagetool", "runtime-x86_64"] {
        assert_eq!(
            names.iter().filter(|name| **name == expected).count(),
            1,
            "SHA256SUMS does not checksum `{expected}` exactly once: {names:?}"
        );
    }

    assert!(
        workflow
            .lines()
            .skip(end + 1)
            .filter(|line| !line.trim_start().starts_with('#'))
            .any(|line| line.contains("sha256sum -c") && line.contains("SHA256SUMS")),
        "release.yml no longer verifies the AppImage tooling with `sha256sum -c SHA256SUMS`"
    );
}

#[test]
fn release_workflow_installs_rpm2cpio_for_rpm_payload_checks() {
    let workflow = text(".github/workflows/release.yml");
    let packages = apt_packages(&workflow);

    // Ubuntu 22.04 (jammy) ships `rpm2cpio` as its own binary package, and that
    // package provides `rpm2archive`, which tools/verify-packages.sh requires to
    // stream the RPM payload into tar. `rpm2cpio` itself is never invoked: it
    // exits 1 with empty stderr on packages that omit RPMTAG_LONGARCHIVESIZE,
    // and the payload is unpacked with `tar` now, so the separate `cpio` package
    // must not be installed.
    for package in ["rpm", "rpm2cpio"] {
        assert!(
            packages
                .iter()
                .any(|installed| installed.as_str() == package),
            "release.yml does not install `{package}`: {packages:?}"
        );
    }
    assert!(
        !packages.iter().any(|installed| installed == "cpio"),
        "release.yml installs `cpio`, but the RPM payload is unpacked with tar: {packages:?}"
    );

    // The dependency change must leave the pinned downloads, checksum manifest,
    // and collected artifact names alone.
    for url in [APPIMAGETOOL_URL, RUNTIME_URL] {
        assert!(
            workflow.contains(url),
            "release.yml no longer downloads the pinned tool from {url}"
        );
    }
    assert!(
        workflow.contains("sha256sum -c SHA256SUMS"),
        "release.yml no longer verifies the pinned AppImage tooling with sha256sum -c"
    );
    for artifact in [
        "vespera-${version}-x86_64.AppImage",
        "vespera_${version}_amd64.deb",
        "vespera-${version}-1.x86_64.rpm",
    ] {
        assert!(
            workflow.contains(artifact),
            "release.yml no longer collects `{artifact}`"
        );
    }
}

#[test]
fn ci_workflow_tests_every_branch_and_builds_packages_on_push() {
    let ci = text(".github/workflows/ci.yml");
    let release = text(".github/workflows/release.yml");
    let lines: Vec<&str> = ci.lines().collect();

    // Parse the `on:` block itself: grepping the whole file would let the
    // `pull_request` trigger or a job name answer for the `push` trigger.
    let on = yaml_entry(&lines, 0, "on").expect("ci.yml has no top-level `on:` section");
    let push = yaml_entry(&on, 2, "push")
        .expect("ci.yml has no `push:` trigger, so pushes would not run the tests");
    for filter in ["branches", "branches-ignore"] {
        assert!(
            yaml_entry(&push, 4, filter).is_none(),
            "ci.yml `on.push` still has a `{filter}:` filter; every branch push must run the tests"
        );
    }
    assert!(
        yaml_entry(&on, 2, "pull_request").is_some(),
        "ci.yml `on` no longer lists `pull_request`, so pull requests would not run the tests"
    );

    let jobs = yaml_entry(&lines, 0, "jobs").expect("ci.yml has no `jobs:` section");
    let jobs = yaml_entries(&jobs, 2);
    assert!(
        jobs.iter().any(|(name, _)| name == "check"),
        "ci.yml has no `check` job: {:?}",
        jobs.iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
    );
    let (package_name, package) = jobs
        .iter()
        .find(|(_, job)| run_scripts(job).contains("tools/package-local.sh"))
        .unwrap_or_else(|| {
            panic!("ci.yml has no job that builds packages with tools/package-local.sh")
        });

    let scripts = run_scripts(package);
    assert!(
        scripts.contains("tools/package-local.sh --no-build"),
        "ci.yml job `{package_name}` does not build the packages with `tools/package-local.sh --no-build`: {scripts}"
    );
    assert!(
        scripts
            .lines()
            .any(|line| line.trim_start().starts_with("tools/verify-packages.sh")),
        "ci.yml job `{package_name}` does not verify the packages with `tools/verify-packages.sh`: {scripts}"
    );

    let needs = yaml_entry(package, 4, "needs").unwrap_or_else(|| {
        panic!("ci.yml job `{package_name}` has no `needs:`, so it could build packages before the tests pass")
    });
    assert!(
        yaml_list(&needs).iter().any(|need| need == "check"),
        "ci.yml job `{package_name}` does not `need: check`: {:?}",
        yaml_list(&needs)
    );

    let runs_on = yaml_entry(package, 4, "runs-on")
        .unwrap_or_else(|| panic!("ci.yml job `{package_name}` has no `runs-on:`"));
    assert_eq!(
        yaml_scalar(&runs_on),
        "ubuntu-22.04",
        "ci.yml job `{package_name}` must run on ubuntu-22.04, the glibc 2.35 baseline the artifacts advertise"
    );

    // Pull-request runs may test but must not spend time on packages.
    let gate = yaml_entry(package, 4, "if").unwrap_or_else(|| {
        panic!(
            "ci.yml job `{package_name}` has no `if:`, so pull requests would also build packages"
        )
    });
    let gate: String = yaml_scalar(&gate)
        .chars()
        .filter(|character| !character.is_whitespace() && !matches!(character, '\'' | '"'))
        .collect();
    assert!(
        gate.contains("github.event_name==push")
            || gate.contains("github.event_name!=pull_request"),
        "ci.yml job `{package_name}` must gate on pushes and not pull requests; its `if:` normalizes to `{gate}`"
    );

    let uses = package
        .iter()
        .position(|line| {
            let trimmed = line.trim_start();
            trimmed
                .strip_prefix("- ")
                .unwrap_or(trimmed)
                .starts_with("uses: actions/upload-artifact")
        })
        .unwrap_or_else(|| {
            panic!("ci.yml job `{package_name}` does not upload the packages with actions/upload-artifact")
        });
    let field_indent = if package[uses].trim_start().starts_with("- ") {
        indent_width(package[uses]) + 2
    } else {
        indent_width(package[uses])
    };
    let mut end = uses + 1;
    while end < package.len()
        && (package[end].trim().is_empty() || indent_width(package[end]) >= field_indent)
    {
        end += 1;
    }
    let upload = &package[uses..end];
    let with = yaml_entry(upload, field_indent, "with")
        .unwrap_or_else(|| panic!("ci.yml `actions/upload-artifact` step has no `with:` block"));
    let artifact = yaml_entry(&with, field_indent + 2, "name")
        .unwrap_or_else(|| panic!("ci.yml artifact upload has no `name:`"));
    assert_eq!(
        yaml_scalar(&artifact),
        "vespera-x86_64",
        "ci.yml artifact must be named `vespera-x86_64` so it matches the release workflow"
    );
    let retention = yaml_entry(&with, field_indent + 2, "retention-days").unwrap_or_else(|| {
        panic!("ci.yml artifact upload has no `retention-days:`, so push artifacts would be kept for the default of 90 days")
    });
    let value = yaml_scalar(&retention);
    let days: u32 = value.parse().unwrap_or_else(|_| {
        panic!("ci.yml artifact `retention-days` is not an integer: `{value}`")
    });
    assert_eq!(
        days, 3,
        "ci.yml artifact retention is {days} days; push artifacts must be kept 3 days to limit storage"
    );

    // The pinned AppImage tooling must match release.yml exactly: read the
    // digests from release.yml's manifest instead of restating new literals.
    let (checks, _) = heredoc(&release, "SHA256SUMS");
    let mut digests: BTreeMap<&str, &str> = BTreeMap::new();
    for line in checks {
        let fields: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(
            fields.len(),
            2,
            "release.yml SHA256SUMS line is not `<digest> <file>`: `{line}`"
        );
        digests.insert(fields[1], fields[0]);
    }
    let appimagetool_digest = digests
        .get("appimagetool")
        .unwrap_or_else(|| panic!("release.yml SHA256SUMS has no appimagetool digest"));
    let runtime_digest = digests
        .get("runtime-x86_64")
        .unwrap_or_else(|| panic!("release.yml SHA256SUMS has no runtime-x86_64 digest"));

    let package_text = package.join("\n");
    for (label, url) in [
        ("appimagetool 1.9.1", APPIMAGETOOL_URL),
        ("type2 runtime 20251108", RUNTIME_URL),
    ] {
        assert!(
            release.contains(url),
            "release.yml no longer downloads the pinned {label} from {url}; update the shared constant and both workflows together"
        );
        assert!(
            package_text.contains(url),
            "ci.yml packaging job does not download the pinned {label} from {url}"
        );
    }
    for (label, digest) in [
        ("appimagetool", *appimagetool_digest),
        ("type2 runtime", *runtime_digest),
    ] {
        assert!(
            package_text.contains(digest),
            "ci.yml packaging job does not verify the {label} SHA-256 {digest} pinned by release.yml"
        );
    }

    // Same system packages as release.yml: this job builds the binary and then
    // runs the same packaging and verification scripts.
    let release_packages = apt_packages(&release);
    let ci_packages = apt_packages(&package_text);
    assert!(
        !release_packages.is_empty(),
        "release.yml installs no system packages; the comparison would pass vacuously"
    );
    for needed in &release_packages {
        assert!(
            ci_packages.contains(needed),
            "ci.yml packaging job does not install `{needed}`, which release.yml installs to build and verify the artifacts: {ci_packages:?}"
        );
    }

    // release.yml keeps a publishing gate: a tag push publishes, a manual
    // dispatch and a branch push do not.
    let release_lines: Vec<&str> = release.lines().collect();
    let release_on =
        yaml_entry(&release_lines, 0, "on").expect("release.yml has no top-level `on:` section");
    assert!(
        yaml_entry(&release_on, 2, "workflow_dispatch").is_some(),
        "release.yml no longer lists `workflow_dispatch`, so a manual build without publishing is impossible"
    );
    let release_push =
        yaml_entry(&release_on, 2, "push").expect("release.yml no longer triggers on a tag push");
    let tags = yaml_entry(&release_push, 4, "tags").unwrap_or_else(|| {
        panic!(
            "release.yml `on.push` has no `tags:` filter, so a branch push could publish a release"
        )
    });
    assert!(
        yaml_scalar(&tags).contains("v*"),
        "release.yml `on.push.tags` no longer selects `v*` tags: {}",
        yaml_scalar(&tags)
    );

    let release_jobs =
        yaml_entry(&release_lines, 0, "jobs").expect("release.yml has no `jobs:` section");
    let publish = yaml_entries(&release_jobs, 2)
        .into_iter()
        .find(|(name, _)| name == "publish")
        .unwrap_or_else(|| panic!("release.yml has no `publish` job"));
    let publish_gate = yaml_entry(&publish.1, 4, "if").unwrap_or_else(|| {
        panic!(
            "release.yml's `publish` job has no `if:`, so a manual dispatch could publish a release"
        )
    });
    let publish_gate: String = yaml_scalar(&publish_gate)
        .chars()
        .filter(|character| !character.is_whitespace() && !matches!(character, '\'' | '"'))
        .collect();
    assert!(
        publish_gate.contains("github.event_name==push")
            && publish_gate.contains("github.ref_type==tag"),
        "release.yml's `publish` job must publish only for a tag push, never a dispatch; its `if:` normalizes to `{publish_gate}`"
    );
}

/// Stable release notes are curated in CHANGELOG.md. The publish step extracts
/// the version section into a notes file and fails before touching a release
/// when that section is missing or empty, instead of publishing generated notes.
#[test]
fn release_workflow_publishes_curated_changelog_notes_for_stable_releases() {
    let workflow = text(".github/workflows/release.yml");
    let step = workflow_step(&workflow, "Publish release");
    let lines: Vec<&str> = step.lines().map(str::trim).collect();

    assert!(
        !step.contains("--generate-notes"),
        "release.yml still asks gh for generated stable notes; CHANGELOG.md owns them: {step}"
    );

    let missing = lines
        .iter()
        .position(|line| line.contains(r#"grep -Fq "$heading" CHANGELOG.md"#))
        .unwrap_or_else(|| {
            panic!("release.yml does not check CHANGELOG.md for the release heading: {step}")
        });
    assert_guard_fails(
        &lines,
        missing,
        "has no $heading section",
        "missing-section",
    );

    let empty = lines
        .iter()
        .position(|line| line.contains(r#"grep -q '[^[:space:]]' "$notes""#))
        .unwrap_or_else(|| {
            panic!("release.yml does not reject an empty extracted notes file: {step}")
        });
    assert_guard_fails(&lines, empty, "section is empty", "empty-section");

    assert!(
        lines
            .iter()
            .any(|line| line.contains(r#"notes="$RUNNER_TEMP/"#)),
        "release.yml does not extract the notes into a file under RUNNER_TEMP: {step}"
    );
    assert!(
        step.contains(r#"awk -v heading="$heading""#)
            && step.contains(r#"CHANGELOG.md > "$notes""#),
        "release.yml does not extract the version section from CHANGELOG.md into the notes file: {step}"
    );

    let create = shell_command_text(step, "gh release create");
    assert!(
        create.contains(r#"--notes-file "$notes""#),
        "the stable release must publish the curated CHANGELOG notes with --notes-file \"$notes\": {create}"
    );

    let commands = shell_command_text(step, "gh release");
    let view_at = commands.find("gh release view").unwrap_or_else(|| {
        panic!("the stable release is not probed with `gh release view` before creation: {step}")
    });
    let create_at = commands
        .find("gh release create")
        .expect("`gh release create` disappeared after it was found");
    assert!(
        view_at < create_at,
        "the stable release must be probed with `gh release view` before `gh release create`: {commands}"
    );

    // A tag push starts with no checkout, so `CHANGELOG.md` is absent unless the
    // publish job fetches it. The checkout must run before the notes extraction
    // and must not persist the write-scoped token.
    let workflow_lines: Vec<&str> = workflow.lines().collect();
    let jobs = yaml_entry(&workflow_lines, 0, "jobs").expect("release.yml has no `jobs:` section");
    let (_, publish) = yaml_entries(&jobs, 2)
        .into_iter()
        .find(|(name, _)| name == "publish")
        .unwrap_or_else(|| panic!("release.yml has no `publish` job"));
    let steps = ci_job_steps(&publish);
    let checkout_at = steps
        .iter()
        .position(|step| ci_step_uses(step, "uses: actions/checkout"))
        .unwrap_or_else(|| {
            panic!(
                "release.yml's `publish` job has no `actions/checkout` step, so a tag push cannot read CHANGELOG.md: {publish:#?}"
            )
        });
    let publish_at = steps
        .iter()
        .position(|step| yaml_scalar(step) == "Publish release")
        .unwrap_or_else(|| panic!("release.yml's `publish` job has no `Publish release` step"));
    assert!(
        checkout_at < publish_at,
        "the `actions/checkout` step must run before `Publish release` reads CHANGELOG.md; checkout is step {checkout_at}, publish is step {publish_at}"
    );

    let checkout = &steps[checkout_at];
    let checkout_first = checkout.first().expect("checkout step is empty");
    let checkout_indent = indent_width(checkout_first);
    let checkout_with = yaml_entry(checkout, checkout_indent + 2, "with").unwrap_or_else(|| {
        panic!(
            "the `actions/checkout` step in the `publish` job has no `with:` block, so it cannot disable persisted credentials"
        )
    });
    let persist = yaml_entry(&checkout_with, checkout_indent + 4, "persist-credentials")
        .unwrap_or_else(|| {
            panic!(
                "the `actions/checkout` step in the `publish` job does not set `with.persist-credentials`, so the write-scoped job token is stored in the workspace"
            )
        });
    assert_eq!(
        yaml_scalar(&persist),
        "false",
        "the `actions/checkout` step in the `publish` job must set `persist-credentials: false`"
    );
}

#[test]
fn ci_package_job_publishes_the_continuous_prerelease_only_from_main() {
    let ci = text(".github/workflows/ci.yml");
    let lines: Vec<&str> = ci.lines().collect();

    // Publishing is the only job that needs write access; the workflow default
    // must stay read-only so a new job cannot publish by accident.
    let permissions =
        yaml_entry(&lines, 0, "permissions").expect("ci.yml has no top-level `permissions:` block");
    let contents = yaml_entry(&permissions, 2, "contents")
        .expect("ci.yml top-level `permissions` does not set `contents:`");
    assert_eq!(
        yaml_scalar(&contents),
        "read",
        "ci.yml top-level permissions must stay `contents: read`; only the packaging job may write a release"
    );

    let (package_name, package) = ci_package_job(&lines);
    let job_permissions = yaml_entry(&package, 4, "permissions").unwrap_or_else(|| {
        panic!(
            "ci.yml job `{package_name}` has no job-level `permissions:`, so `gh` cannot create or update the continuous release"
        )
    });
    let job_contents = yaml_entry(&job_permissions, 6, "contents").unwrap_or_else(|| {
        panic!(
            "ci.yml job `{package_name}` does not set `contents:` under its job-level `permissions:`"
        )
    });
    assert_eq!(
        yaml_scalar(&job_contents),
        "write",
        "ci.yml job `{package_name}` must grant `contents: write`; the top-level `contents: read` would otherwise block publishing"
    );

    // The write-scoped job token must not stay in the workspace's git config,
    // where a build script could read it: the checkout in this job disables it.
    let checkout = ci_job_steps(&package)
        .into_iter()
        .find(|step| ci_step_uses(step, "uses: actions/checkout"))
        .unwrap_or_else(|| {
            panic!(
                "ci.yml job `{package_name}` has no `actions/checkout` step, so the build has no source"
            )
        });
    let checkout_first = checkout.first().expect("checkout step is empty");
    let checkout_indent = indent_width(checkout_first);
    let checkout_with = yaml_entry(&checkout, checkout_indent + 2, "with").unwrap_or_else(|| {
        panic!(
            "the `actions/checkout` step in ci.yml job `{package_name}` has no `with:` block, so it cannot disable persisted credentials"
        )
    });
    let persist = yaml_entry(&checkout_with, checkout_indent + 4, "persist-credentials")
        .unwrap_or_else(|| {
            panic!(
                "the `actions/checkout` step in ci.yml job `{package_name}` does not set `with.persist-credentials`, so the write-scoped job token is stored in the workspace"
            )
        });
    assert_eq!(
        yaml_scalar(&persist),
        "false",
        "the `actions/checkout` step in ci.yml job `{package_name}` must set `persist-credentials: false`; otherwise the write-scoped token is stored in the workspace before the build runs"
    );

    // Publishing must come after verification, so an unverified build can never
    // refresh the assets.
    let steps = ci_job_steps(&package);
    let verify_at = steps
        .iter()
        .position(|step| yaml_scalar(step) == "Verify packages")
        .unwrap_or_else(|| {
            panic!("ci.yml job `{package_name}` has no step named `Verify packages`")
        });
    let publish_at = steps
        .iter()
        .position(|step| run_scripts(step).contains("gh release"))
        .unwrap_or_else(|| {
            panic!("ci.yml packaging job has no step that publishes with the `gh` CLI")
        });
    assert!(
        verify_at < publish_at,
        "the continuous-release publish step must run after `Verify packages`, but `Verify packages` is position {verify_at} and publishing is position {publish_at}"
    );

    let publish = ci_publish_step(&package);
    let gate = yaml_entry(&publish, 8, "if").unwrap_or_else(|| {
        panic!(
            "the continuous-release step has no `if:` gate, so every push, including a branch push, would publish"
        )
    });
    let expected_gate = yaml_expression(&["if: github.ref == 'refs/heads/main'"]);
    let gate = yaml_expression(&gate);
    assert_eq!(
        gate, expected_gate,
        "the continuous-release step must gate on `github.ref == 'refs/heads/main'`; its `if:` normalizes to `{gate}`"
    );

    let env = yaml_entry(&publish, 8, "env")
        .unwrap_or_else(|| panic!("the continuous-release step has no `env:` block"));
    let token = yaml_entry(&env, 10, "GH_TOKEN").unwrap_or_else(|| {
        panic!(
            "the continuous-release step does not set `GH_TOKEN`, so the preinstalled `gh` cannot authenticate"
        )
    });
    assert_eq!(
        yaml_scalar(&token),
        "${{ github.token }}",
        "the continuous-release step must authenticate as `GH_TOKEN: ${{{{ github.token }}}}`"
    );

    let script = run_scripts(&publish);
    let create = shell_command_text(&script, "gh release create");
    assert!(
        !create.trim().is_empty(),
        "the continuous-release step never creates a release with `gh release create`: {script}"
    );
    for required in ["continuous", "--prerelease", "Continuous build"] {
        assert!(
            create.contains(required),
            "the continuous release must carry `{required}`: {create}"
        );
    }

    // `gh release create` fails once the tag exists, so a main push that finds
    // the release must update it instead of creating a second one.
    let commands = shell_command_text(&script, "gh release");
    let view_at = commands.find("gh release view").unwrap_or_else(|| {
        panic!(
            "the continuous release is created without first checking whether it exists: {script}"
        )
    });
    let create_at = commands
        .find("gh release create")
        .expect("`gh release create` disappeared after it was found");
    assert!(
        view_at < create_at,
        "the continuous release must be probed with `gh release view` before `gh release create`: {script}"
    );
}

#[test]
fn ci_continuous_prerelease_refreshes_the_same_assets_with_checksums() {
    let ci = text(".github/workflows/ci.yml");
    let lines: Vec<&str> = ci.lines().collect();
    let (package_name, package) = ci_package_job(&lines);
    let job_scripts = run_scripts(&package);

    let checksums = shell_command_text(&job_scripts, "sha256sum");
    assert!(
        checksums.contains("SHA256SUMS"),
        "ci.yml job `{package_name}` never writes a SHA256SUMS manifest for the release assets: {job_scripts}"
    );
    for artifact in ["*-x86_64.AppImage", "*_amd64.deb", "*-1.x86_64.rpm"] {
        assert!(
            checksums.contains(artifact),
            "the continuous release checksum step does not hash `{artifact}`: {checksums}"
        );
    }
    assert!(
        checksums.contains("target/package")
            || job_scripts
                .lines()
                .any(|line| line.contains("cd target/package")),
        "the continuous release checksums must be generated from the artifacts inside `target/package`: {checksums}"
    );

    let publish = ci_publish_step(&package);
    let script = run_scripts(&publish);
    let upload = shell_command_text(&script, "gh release upload");
    assert!(
        !upload.trim().is_empty(),
        "the continuous-release step never uploads assets with `gh release upload`: {script}"
    );
    for required in [
        "continuous",
        "SHA256SUMS",
        "*-x86_64.AppImage",
        "*_amd64.deb",
        "*-1.x86_64.rpm",
        "--clobber",
    ] {
        assert!(
            upload.contains(required),
            "the continuous release upload must include `{required}`: {upload}"
        );
    }

    // A canceled upload must never leave a fresh manifest beside stale assets,
    // so `SHA256SUMS` goes last, after every artifact glob.
    let upload_words = shell_words(&upload);
    let artifacts = ["*-x86_64.AppImage", "*_amd64.deb", "*-1.x86_64.rpm"];
    let upload_position = |needle: &str| {
        upload_words
            .iter()
            .position(|word| *word == needle)
            .unwrap_or_else(|| {
                panic!("the continuous release upload does not name `{needle}`: {upload}")
            })
    };
    let manifest_at = upload_position("SHA256SUMS");
    for artifact in artifacts {
        assert!(
            upload_position(artifact) < manifest_at,
            "the continuous release upload must send `SHA256SUMS` after `{artifact}`, so a canceled upload never leaves a fresh manifest ahead of older assets: {upload}"
        );
    }
    assert!(
        upload_words[manifest_at + 1..]
            .iter()
            .all(|word| !artifacts.contains(word)),
        "`SHA256SUMS` must be the last asset in the continuous release upload, after every artifact glob: {upload}"
    );

    // Stale assets from an earlier build must go, and the notes must refresh on
    // every run, so a tag left behind by a renamed artifact cannot linger.
    let view = shell_command_text(&script, "gh release view");
    assert!(
        view.contains("--json") && view.contains("assets"),
        "the continuous-release step must read the existing assets with `gh release view continuous --json assets` before deleting stale ones: {script}"
    );

    let delete_asset = shell_command_text(&script, "gh release delete-asset");
    assert!(
        delete_asset.contains("continuous") && delete_asset.contains("--yes"),
        "the continuous-release step must delete stale assets with `gh release delete-asset continuous <name> --yes`: {script}"
    );

    let edit = shell_command_text(&script, "gh release edit");
    assert!(
        edit.contains("continuous") && edit.contains("--notes"),
        "the continuous-release step must refresh the release notes on every run with `gh release edit continuous --notes ...`: {script}"
    );

    let upload_artifact = ci_job_steps(&package).iter().any(|step| {
        step.iter().any(|line| {
            let trimmed = line.trim_start();
            trimmed
                .strip_prefix("- ")
                .unwrap_or(trimmed)
                .starts_with("uses: actions/upload-artifact")
        })
    });
    assert!(
        upload_artifact,
        "ci.yml job `{package_name}` no longer keeps the `actions/upload-artifact` push artifact; publishing must not replace it"
    );
}

#[test]
fn artifact_basenames_match_between_the_packaging_script_and_the_workflow() {
    let local = text("tools/package-local.sh");
    let workflow = text(".github/workflows/release.yml");
    let verify = text("tools/verify-packages.sh");
    let copy_step = workflow_step(&workflow, "Collect artifacts");
    let checksum_step = workflow_step(&workflow, "Write checksums");
    let verify_one = shell_function(&verify, "verify_one");

    for (label, prefix, suffix) in [
        ("deb", "vespera_", "_amd64.deb"),
        ("rpm", "vespera-", "-1.x86_64.rpm"),
        ("appimage", "vespera-", "-x86_64.AppImage"),
    ] {
        // `package-local.sh` and `verify-packages.sh` define `version`, so they
        // must spell the artifact with that variable; the workflow re-exports it
        // as VESPERA_VERSION, so the checksum step uses that name.
        let output = format!("$outdir/{prefix}${{version}}{suffix}");
        assert!(
            local.lines().any(|line| line.contains(&output)),
            "tools/package-local.sh does not publish the {label} artifact as `{output}`"
        );
        assert!(
            names_artifact(verify_one, prefix, suffix, "${version}"),
            "tools/verify-packages.sh::verify_one does not expect the {label} artifact as `{prefix}${{version}}{suffix}`"
        );
        assert!(
            names_artifact(copy_step, prefix, suffix, "${version}"),
            "the release workflow's `Collect artifacts` step does not copy the {label} artifact as `{prefix}${{version}}{suffix}`"
        );
        assert!(
            names_artifact(checksum_step, prefix, suffix, "${VESPERA_VERSION}"),
            "the release workflow's `Write checksums` step does not hash the {label} artifact as `{prefix}${{VESPERA_VERSION}}{suffix}`"
        );
    }
}

#[test]
fn packaging_scripts_require_x86_64_and_a_package_scoped_version() {
    for script in ["tools/package-appimage.sh", "tools/package-local.sh"] {
        let body = text(script);
        assert!(
            body.contains("$(uname -m)"),
            "{script} no longer invokes `uname -m` to check the host architecture"
        );
        assert!(
            body.contains("!= x86_64") || body.contains("!= \"x86_64\""),
            "{script} no longer refuses a non-x86_64 host; the artifact basenames are x86_64-only"
        );
        assert!(
            body.contains(PACKAGE_SCOPE_MARKER),
            "{script} no longer scopes the version read to `[package]`, so a dependency version could be picked up"
        );
        let words = shell_words(&body);
        assert!(
            words
                .windows(2)
                .any(|pair| pair[0] == "in_package" && pair[1].starts_with("/^version")),
            "{script} parses `version` without the `in_package &&` scope guard"
        );
        assert!(
            body.contains("Cargo.toml"),
            "{script} no longer reads the version from Cargo.toml"
        );
    }

    let workflow = text(".github/workflows/release.yml");
    assert!(
        workflow.contains(PACKAGE_SCOPE_MARKER),
        "release.yml no longer scopes the version read to `[package]`"
    );
}

/// A YAML scalar with surrounding quotes and whitespace removed, so a
/// workflow-level, job-level, and step-level binding compares the same.
fn unquote(value: &str) -> &str {
    let value = value.trim();
    let value = value
        .strip_prefix('"')
        .or_else(|| value.strip_prefix('\''))
        .unwrap_or(value);
    let value = value
        .strip_suffix('"')
        .or_else(|| value.strip_suffix('\''))
        .unwrap_or(value);
    value.trim()
}

/// Every uncommented `key: value` assignment in a workflow, at any indentation,
/// so a job- or step-level override is collected instead of being hidden behind
/// the workflow-level value the way a first-match lookup would.
fn workflow_assignments<'a>(workflow: &'a str, key: &str) -> Vec<&'a str> {
    workflow
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                return None;
            }
            let trimmed = trimmed.strip_prefix("- ").unwrap_or(trimmed);
            let (name, value) = trimmed.split_once(':')?;
            if name.trim() != key {
                return None;
            }
            Some(unquote(value))
        })
        .collect()
}

/// The value a workflow assigns inside its top-level `env:` block. Job- and
/// step-level `env:` overrides are deliberately not consulted; they are caught
/// as a second assignment by `assert_single_assignment` instead.
fn workflow_env_value<'a>(workflow: &'a str, key: &str) -> Option<&'a str> {
    let lines: Vec<&str> = workflow.lines().collect();
    let env = yaml_entry(&lines, 0, "env")?;
    let child = env
        .iter()
        .skip(1)
        .find(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .map(|line| indent_width(line))?;
    env.iter().skip(1).find_map(|line| {
        if indent_width(line) != child {
            return None;
        }
        let (name, value) = line.trim_start().split_once(':')?;
        (name.trim() == key).then(|| unquote(value))
    })
}

/// Asserts `key` is assigned exactly once in the whole workflow, so a job- or
/// step-level override of a workflow-level `env:` pin fails loudly instead of
/// hiding behind the first match.
fn assert_single_assignment(workflow: &str, body: &str, key: &str) {
    let assignments = workflow_assignments(body, key);
    assert_eq!(
        assignments.len(),
        1,
        "{workflow} must assign `{key}` exactly once, in the workflow-level `env:` block, but found {} assignment(s): {assignments:?}; a job- or step-level override would let the shared build flags diverge",
        assignments.len()
    );
}

/// The `uses:` action of a workflow step, so an action is found by the ref it
/// invokes rather than by a step name a rename could move.
fn step_uses(step: &[&str]) -> Option<String> {
    step.iter().find_map(|line| {
        let trimmed = line.trim_start();
        let trimmed = trimmed.strip_prefix("- ").unwrap_or(trimmed);
        trimmed
            .strip_prefix("uses:")
            .map(|rest| rest.trim().to_owned())
    })
}

/// The job that builds the packaged binary, found by the profile it builds, so a
/// renamed job still has to carry the cache and linker setup.
fn workflow_dist_job<'a>(lines: &[&'a str], workflow: &str) -> (String, Vec<&'a str>) {
    let jobs =
        yaml_entry(lines, 0, "jobs").unwrap_or_else(|| panic!("{workflow} has no `jobs:` section"));
    yaml_entries(&jobs, 2)
        .into_iter()
        .find(|(_, job)| run_scripts(job).contains("--profile dist"))
        .unwrap_or_else(|| {
            panic!(
                "{workflow} has no job that builds `--profile dist`, so packaged artifacts still pay for the slow `release` profile"
            )
        })
}

/// The `cargo build` command line in a script or workflow body, so a build is
/// checked by what it actually runs rather than by a step name.
fn cargo_build_line(body: &str) -> Option<&str> {
    body.lines().find(|line| {
        line.split(|character: char| character.is_whitespace() || matches!(character, '"' | '\''))
            .any(|word| word == "build")
    })
}

/// The expensive codegen settings must live in a separate `dist` profile so the
/// everyday `release` build (used by `tools/install-local.sh`) stays fast.
#[test]
fn dist_profile_owns_the_expensive_codegen_settings() {
    let manifest = cargo_manifest();
    let profile = manifest
        .get("profile")
        .unwrap_or_else(|| panic!("Cargo.toml has no `[profile]` table"));
    let dist = profile.get("dist").unwrap_or_else(|| {
        panic!(
            "Cargo.toml has no `[profile.dist]` section; the LTO and codegen settings must move off the `release` profile into a packaged-artifact profile"
        )
    });

    assert_eq!(
        dist.get("inherits").and_then(Value::as_str),
        Some("release"),
        "[profile.dist] must `inherits = \"release\"` so packaged artifacts keep the release flags"
    );
    assert_eq!(
        dist.get("lto").and_then(Value::as_str),
        Some("thin"),
        "[profile.dist] must set `lto = \"thin\"` for packaged artifacts"
    );
    assert_eq!(
        dist.get("codegen-units").and_then(Value::as_integer),
        Some(1),
        "[profile.dist] must set `codegen-units = 1` for packaged artifacts"
    );
    assert_eq!(
        dist.get("strip").and_then(Value::as_str),
        Some("debuginfo"),
        "[profile.dist] must set `strip = \"debuginfo\"` for packaged artifacts"
    );
}

/// `[profile.dist]` inherits `[profile.release]`, so release must stay on the
/// compiled-in defaults: a stray `opt-level`, `debug`, `panic`, `lto`, or
/// `codegen-units` there would be inherited by packaged artifacts, while
/// `tools/install-local.sh` would silently pay for it too. `dist` pins its own
/// `opt-level`, so a release default drift cannot ship an unoptimized binary
/// that no other packaging gate measures.
#[test]
fn release_profile_keeps_compiled_in_defaults_and_dist_pins_optimization() {
    let manifest = cargo_manifest();
    let profile = manifest
        .get("profile")
        .unwrap_or_else(|| panic!("Cargo.toml has no `[profile]` table"));
    let dist = profile.get("dist").unwrap_or_else(|| {
        panic!(
            "Cargo.toml has no `[profile.dist]` section; the packaged-artifact profile must pin its optimization level"
        )
    });

    assert_eq!(
        dist.get("opt-level").and_then(Value::as_integer),
        Some(3),
        "[profile.dist] must set `opt-level = 3`; without it an inherited or default `opt-level = 0` would ship an unoptimized binary that no other packaging gate catches"
    );

    let release = profile.get("release").unwrap_or_else(|| {
        panic!("Cargo.toml has no `[profile.release]` section; `tools/install-local.sh` builds it")
    });
    for key in ["opt-level", "debug", "panic", "lto", "codegen-units"] {
        assert!(
            release.get(key).is_none(),
            "[profile.release] sets `{key}`; it must stay on the compiled-in defaults so `tools/install-local.sh` stays fast, and `[profile.dist] inherits = \"release\"` would silently inherit an override"
        );
    }
}

/// Both package formats must reference the `dist` profile's output directory; a
/// stale `target/release` source would ship the wrong binary or none at all.
#[test]
fn packaging_metadata_reads_the_dist_binary() {
    let manifest = cargo_manifest();
    let metadata = table(table(&manifest, "package"), "metadata");
    let dist_binary = "target/dist/vespera";

    for key in ["deb", "generate-rpm"] {
        let entries = assets(table(metadata, key));
        let binary = entries
            .iter()
            .find(|asset| asset.installed_path() == format!("/{BINARY_DEST}"))
            .unwrap_or_else(|| panic!("[{key}] assets do not install /{BINARY_DEST}"));
        assert_eq!(
            binary.source, dist_binary,
            "[{key}] must package the `dist` profile binary at `{dist_binary}`, not the fast `release` build"
        );
    }

    for relative in [
        "Cargo.toml",
        "tools/package-local.sh",
        "tools/package-appimage.sh",
    ] {
        assert!(
            !text(relative).contains("target/release/vespera"),
            "{relative} still names `target/release/vespera`; packaged artifacts come from the `dist` profile"
        );
    }

    // This file's own asset-source constant must track the manifest, or the
    // asset check above silently stops exempting the built binary.
    assert_eq!(
        BINARY_SOURCE, dist_binary,
        "tests/packaging.rs's BINARY_SOURCE const still points at the fast `release` build; packaged artifacts come from `target/dist/vespera`"
    );
}

/// Packaged artifacts are built with the slow `dist` profile, and the AppImage
/// script keeps taking the binary as its first argument.
#[test]
fn packaging_scripts_build_the_dist_profile() {
    let local = text("tools/package-local.sh");
    let build = cargo_build_line(&local).unwrap_or_else(|| {
        panic!("tools/package-local.sh has no `cargo build` command to inspect")
    });
    assert!(
        build.contains("--profile dist"),
        "tools/package-local.sh does not build the packaged binary with `--profile dist`: `{}`",
        build.trim()
    );
    assert!(
        build.contains("--locked"),
        "tools/package-local.sh no longer builds the packaged binary `--locked`: `{}`",
        build.trim()
    );
    assert!(
        !build.contains("--release"),
        "tools/package-local.sh still builds `--release`, which is the fast profile: `{}`",
        build.trim()
    );

    assert!(
        local.contains("-x \"$root/target/dist/vespera\""),
        "tools/package-local.sh does not check that the `dist` profile binary exists with `[ ! -x \"$root/target/dist/vespera\" ]`"
    );
    assert!(
        local.contains("target/dist/vespera is missing"),
        "tools/package-local.sh's missing-binary error still names the `release` path instead of `target/dist/vespera`"
    );

    let appimage_call = local
        .lines()
        .find(|line| line.contains("tools/package-appimage.sh"))
        .unwrap_or_else(|| {
            panic!("tools/package-local.sh no longer invokes tools/package-appimage.sh")
        });
    assert!(
        appimage_call.contains("\"$root/target/dist/vespera\""),
        "tools/package-local.sh does not hand the `dist` profile binary to tools/package-appimage.sh: `{}`",
        appimage_call.trim()
    );

    // Only the path may change: the AppImage script still takes the binary as
    // its first argument and the artifact as its second.
    let appimage = text("tools/package-appimage.sh");
    for unchanged in [
        "if [ \"$#\" -ne 2 ]; then",
        "usage: %s <binary> <output.AppImage>",
        "binary=$1",
    ] {
        assert!(
            appimage.contains(unchanged),
            "tools/package-appimage.sh changed its binary argument handling; expected `{unchanged}`"
        );
    }
}

/// A source install must stay on the fast `release` profile: it is a local build
/// for one user, not a distributed artifact, so it must not pay for LTO.
#[test]
fn install_local_uses_the_fast_release_profile() {
    let body = text("tools/install-local.sh");
    let build = cargo_build_line(&body).unwrap_or_else(|| {
        panic!("tools/install-local.sh has no `cargo build` command to inspect")
    });
    assert!(
        build.contains("--release"),
        "tools/install-local.sh no longer builds `--release`, the fast profile: `{}`",
        build.trim()
    );
    assert!(
        !build.contains("--profile"),
        "tools/install-local.sh builds a named profile; a source install must stay on the fast `release` profile: `{}`",
        build.trim()
    );
    assert!(
        body.contains("\"$root/target/release/vespera\""),
        "tools/install-local.sh does not install the fast `release` binary from `target/release/vespera`"
    );
}

/// CI and release builds share a cached, lld-linked `dist` build so packaging
/// does not repeat expensive codegen on every run.
#[test]
fn ci_builds_the_dist_profile_and_uses_sccache() {
    let mut flags: Vec<(&str, String)> = Vec::new();

    for workflow in [".github/workflows/ci.yml", ".github/workflows/release.yml"] {
        let body = text(workflow);
        let lines: Vec<&str> = body.lines().collect();

        let scripts = run_scripts(&lines);
        for line in scripts.lines() {
            assert!(
                !line.contains("--release"),
                "{workflow} still runs a `--release` build; packaged binaries must be built with `--profile dist`: `{}`",
                line.trim()
            );
        }
        assert!(
            scripts.lines().any(|line| line.contains("--profile dist")),
            "{workflow} never builds `--profile dist`, so packaged artifacts still use the slow `release` profile"
        );

        let (job_name, job) = workflow_dist_job(&lines, workflow);
        let job_scripts = run_scripts(&job);

        for (key, expected, why) in [
            (
                "RUSTC_WRAPPER",
                "sccache",
                "compiler output is never cached",
            ),
            (
                "SCCACHE_GHA_ENABLED",
                "true",
                "sccache does not use the GitHub Actions cache",
            ),
            (
                "CARGO_INCREMENTAL",
                "0",
                "incremental artifacts would be written and never reused",
            ),
        ] {
            assert_single_assignment(workflow, &body, key);
            assert_eq!(
                workflow_env_value(&body, key),
                Some(expected),
                "{workflow} does not set `{key}: {expected}` in the workflow-level `env:` block, so {why}"
            );
        }

        let action = ci_job_steps(&job)
            .into_iter()
            .filter_map(|step| step_uses(&step))
            .find(|uses| uses.contains("sccache"))
            .unwrap_or_else(|| {
                panic!(
                    "{workflow} job `{job_name}` does not run an sccache setup action, so the build never restores or saves the cache"
                )
            });
        let reference = action
            .rsplit_once('@')
            .map(|(_, reference)| reference)
            .unwrap_or_else(|| {
                panic!(
                    "{workflow} sccache action `{action}` has no `@` version ref, so it floats on a branch"
                )
            });
        assert!(
            !matches!(reference, "main" | "master" | "latest" | "HEAD"),
            "{workflow} sccache action `{action}` follows the moving `{reference}` branch; pin it like the other actions (`@vN`)"
        );
        assert!(
            reference
                .chars()
                .any(|character| character.is_ascii_digit()),
            "{workflow} sccache action `{action}` is not version-pinned; use a `@vN` ref like the other actions"
        );

        let packages = apt_packages(&job_scripts);
        assert!(
            packages.iter().any(|package| package == "lld"),
            "{workflow} job `{job_name}` does not install `lld`, so `-fuse-ld=lld` cannot link: {packages:?}"
        );

        assert_single_assignment(workflow, &body, "RUSTFLAGS");
        let rustflags = workflow_env_value(&body, "RUSTFLAGS").unwrap_or_else(|| {
            panic!(
                "{workflow} does not set `RUSTFLAGS` in the workflow-level `env:` block, so the build still links with the default linker"
            )
        });
        assert!(
            rustflags.contains("-C link-arg=-fuse-ld=lld"),
            "{workflow} `RUSTFLAGS` does not pass `-C link-arg=-fuse-ld=lld` to the linker: `{rustflags}`"
        );
        flags.push((workflow, rustflags.to_owned()));
    }

    assert_eq!(
        flags[0].1, flags[1].1,
        "{} sets `RUSTFLAGS={}` while {} sets `RUSTFLAGS={}`; both workflows must pass identical flags so the shared compile cache stays valid",
        flags[0].0, flags[0].1, flags[1].0, flags[1].1
    );
}

/// `RUSTFLAGS` carries `-C link-arg=-fuse-ld=lld` at workflow level, so every
/// job that compiles or links anything needs `lld`, not just the job that builds
/// `--profile dist`. Jobs are found by the commands they run, including
/// `cargo install`/`cargo run`/`cargo bench`, so a renamed job, a new compiling
/// job, or a moved test step is held to the same rule instead of relying on a
/// fixed job name.
#[test]
fn every_compiling_job_installs_lld() {
    for workflow in [".github/workflows/ci.yml", ".github/workflows/release.yml"] {
        let body = text(workflow);
        let lines: Vec<&str> = body.lines().collect();
        let jobs = yaml_entry(&lines, 0, "jobs")
            .unwrap_or_else(|| panic!("{workflow} has no `jobs:` section"));

        let mut compiling_jobs = 0;
        for (job_name, job) in yaml_entries(&jobs, 2) {
            let scripts = run_scripts(&job);
            let compiles = [
                "cargo build",
                "cargo test",
                "cargo clippy",
                "cargo install",
                "cargo run",
                "cargo bench",
            ]
            .iter()
            .any(|command| scripts.contains(command));
            if !compiles {
                continue;
            }
            compiling_jobs += 1;

            let packages = apt_packages(&scripts);
            assert!(
                packages.iter().any(|package| package == "lld"),
                "{workflow} job `{job_name}` compiles but does not install lld, so the workflow-level `-C link-arg=-fuse-ld=lld` cannot link: {packages:?}"
            );
        }

        assert!(
            compiling_jobs > 0,
            "{workflow} has no job that runs `cargo build`, `cargo test`, `cargo clippy`, `cargo install`, `cargo run`, or `cargo bench`, so this guard would check nothing"
        );
    }
}
