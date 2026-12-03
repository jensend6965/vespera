//! Discover installed desktop entries from the XDG data directories and map
//! curated default-app categories to MIME types.
//!
//! Discovery is best-effort: unreadable directories and malformed or hidden
//! entries are skipped rather than failing the whole scan. Data directories are
//! visited in precedence order, so the first entry with an ID wins; a
//! higher-priority `Hidden=true` entry masks a later one with the same ID.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use freedesktop_desktop_entry::DesktopEntry;

use crate::mimeapps::{MimeAppsList, desktop_id_problem};

const MAX_DIRECTORY_DEPTH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopApp {
    pub desktop_id: String,
    pub name: String,
    pub mime_types: Vec<String>,
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCategory {
    Web,
    Mail,
    Files,
    Terminal,
    TextEditor,
    Images,
    Video,
    Music,
    Calendar,
    Pdf,
}

impl AppCategory {
    pub fn mime_types(self) -> &'static [&'static str] {
        match self {
            Self::Web => &[
                "text/html",
                "application/xhtml+xml",
                "x-scheme-handler/http",
                "x-scheme-handler/https",
                "x-scheme-handler/chrome",
            ],
            Self::Mail => &["x-scheme-handler/mailto"],
            Self::Files => &["inode/directory"],
            Self::Terminal => &[
                "x-scheme-handler/terminal",
                "application/x-terminal-emulator",
                "text/x-terminal-emulator",
            ],
            Self::TextEditor => &["text/plain", "application/x-zerosize"],
            Self::Images => &[
                "image/png",
                "image/jpeg",
                "image/gif",
                "image/webp",
                "image/svg+xml",
            ],
            Self::Video => &["video/mp4", "video/x-matroska", "video/webm", "video/mpeg"],
            Self::Music => &["audio/mpeg", "audio/flac", "audio/ogg", "audio/wav"],
            Self::Calendar => &["text/calendar"],
            Self::Pdf => &["application/pdf"],
        }
    }
}

/// Every visible `Application` entry under the XDG data directories, sorted by
/// display name and then desktop ID.
pub fn installed_apps() -> Vec<DesktopApp> {
    let mut apps = Vec::new();
    let mut seen_ids = HashSet::new();
    for base in data_directories() {
        let applications = base.join("applications");
        collect_entries(&applications, &applications, 0, &mut seen_ids, &mut apps);
    }
    apps.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.desktop_id.cmp(&right.desktop_id))
    });
    apps
}

pub fn apps_for_mime<'a>(apps: &'a [DesktopApp], mime: &str) -> Vec<&'a DesktopApp> {
    let mime = mime.trim();
    apps.iter()
        .filter(|app| {
            app.mime_types
                .iter()
                .any(|advertised| advertised.trim().eq_ignore_ascii_case(mime))
        })
        .collect()
}

pub fn terminal_apps(apps: &[DesktopApp]) -> Vec<&DesktopApp> {
    apps.iter()
        .filter(|app| {
            app.categories
                .iter()
                .any(|category| category.trim() == "TerminalEmulator")
                || app.mime_types.iter().any(|mime| is_terminal_mime(mime))
        })
        .collect()
}

pub fn current_default<'a>(
    apps: &'a [DesktopApp],
    defaults: &MimeAppsList,
    category: AppCategory,
) -> Option<&'a DesktopApp> {
    for mime in category.mime_types() {
        for desktop_id in defaults.default_tokens(mime) {
            if let Some(app) = apps.iter().find(|app| app.desktop_id == desktop_id) {
                return Some(app);
            }
        }
    }
    None
}

fn is_terminal_mime(mime: &str) -> bool {
    matches!(
        mime.trim().to_ascii_lowercase().as_str(),
        "x-scheme-handler/terminal"
            | "application/x-terminal-emulator"
            | "text/x-terminal-emulator"
    )
}

fn collect_entries(
    applications_root: &Path,
    directory: &Path,
    depth: usize,
    seen_ids: &mut HashSet<String>,
    apps: &mut Vec<DesktopApp>,
) {
    if depth > MAX_DIRECTORY_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for path in paths {
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            collect_entries(applications_root, &path, depth + 1, seen_ids, apps);
            continue;
        }
        if !metadata.is_file() {
            continue;
        }
        let Some(desktop_id) = desktop_id(applications_root, &path) else {
            continue;
        };
        // Precedence is by ID, so a Hidden or NoDisplay entry still claims it.
        if !seen_ids.insert(desktop_id.clone()) {
            continue;
        }
        let Ok(entry) = DesktopEntry::from_path(&path, None::<&[&str]>) else {
            continue;
        };
        if entry.type_() != Some("Application") || entry.hidden() || entry.no_display() {
            continue;
        }
        let Some(name) = entry
            .name::<&str>(&[])
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        apps.push(DesktopApp {
            desktop_id,
            name,
            mime_types: split_list(entry.mime_type()),
            categories: split_list(entry.categories()),
        });
    }
}

/// The desktop file ID: the path below `applications/` with `/` replaced by
/// `-`, so nested entries do not collide with flat ones.
fn desktop_id(applications_root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(applications_root).ok()?;
    if !relative.file_name()?.to_str()?.ends_with(".desktop") {
        return None;
    }
    let id = relative.to_str()?.replace('/', "-");
    desktop_id_problem(&id).is_none().then_some(id)
}

fn split_list(values: Option<Vec<&str>>) -> Vec<String> {
    values
        .unwrap_or_default()
        .into_iter()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect()
}

fn data_directories() -> Vec<PathBuf> {
    let mut directories = Vec::new();
    match std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        Some(value) => directories.push(PathBuf::from(value)),
        None => {
            if let Some(home) = std::env::var_os("HOME") {
                directories.push(PathBuf::from(home).join(".local").join("share"));
            }
        }
    }
    match std::env::var_os("XDG_DATA_DIRS").filter(|value| !value.is_empty()) {
        Some(value) => directories
            .extend(std::env::split_paths(&value).filter(|path| !path.as_os_str().is_empty())),
        None => directories.extend([
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ]),
    }
    directories
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{
        AppCategory, DesktopApp, apps_for_mime, current_default, installed_apps, terminal_apps,
    };
    use crate::mimeapps::MimeAppsList;
    use crate::test_support::TempHome;

    fn parsed(bytes: &[u8]) -> MimeAppsList {
        MimeAppsList::parse(bytes)
    }

    fn app(desktop_id: &str, name: &str, mime_types: &[&str], categories: &[&str]) -> DesktopApp {
        DesktopApp {
            desktop_id: desktop_id.to_string(),
            name: name.to_string(),
            mime_types: mime_types.iter().map(|mime| (*mime).to_string()).collect(),
            categories: categories
                .iter()
                .map(|category| (*category).to_string())
                .collect(),
        }
    }

    fn app_ids(apps: &[DesktopApp]) -> Vec<&str> {
        apps.iter().map(|app| app.desktop_id.as_str()).collect()
    }

    fn ref_ids<'a>(apps: &[&'a DesktopApp]) -> Vec<&'a str> {
        apps.iter().map(|app| app.desktop_id.as_str()).collect()
    }

    fn write_desktop(share_root: &Path, relative: &str, contents: &str) {
        let path = share_root.join("applications").join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn desktop_entry(name: &str, mime_types: &[&str]) -> String {
        let mime_line = if mime_types.is_empty() {
            String::new()
        } else {
            format!("MimeType={};\n", mime_types.join(";"))
        };
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n{mime_line}")
    }

    fn set_data_env(home: &mut TempHome, data_home: &Path, data_dirs: &[&Path]) {
        home.set_env("XDG_DATA_HOME", Some(data_home.as_os_str().to_os_string()));
        let joined = std::env::join_paths(data_dirs.iter().map(|dir| dir.as_os_str())).unwrap();
        home.set_env("XDG_DATA_DIRS", Some(joined));
    }

    fn data_home(home: &TempHome) -> std::path::PathBuf {
        let path = home.path("data-home");
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn data_dir(home: &TempHome, name: &str) -> std::path::PathBuf {
        let path = home.path(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn installed_apps_are_sorted_by_display_name_and_stable_for_equal_names() {
        let mut home = TempHome::with_config("desktop-entries-sorted");
        let home_dir = data_home(&home);
        let dir = data_dir(&home, "data-dir");
        set_data_env(&mut home, &home_dir, &[&dir]);
        write_desktop(&home_dir, "z.desktop", &desktop_entry("Zed", &[]));
        write_desktop(&home_dir, "a.desktop", &desktop_entry("alacritty", &[]));
        write_desktop(&home_dir, "b.desktop", &desktop_entry("Beta", &[]));
        write_desktop(&home_dir, "same-b.desktop", &desktop_entry("Same", &[]));
        write_desktop(&home_dir, "same-a.desktop", &desktop_entry("Same", &[]));

        let apps = installed_apps();

        let names = apps.iter().map(|app| app.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names, vec!["alacritty", "Beta", "Same", "Same", "Zed"]);
        let same = apps
            .iter()
            .filter(|app| app.name == "Same")
            .map(|app| app.desktop_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(same, vec!["same-a.desktop", "same-b.desktop"]);
    }

    #[test]
    fn installed_apps_prefers_the_first_data_directory_for_duplicate_ids() {
        let mut home = TempHome::with_config("desktop-entries-precedence");
        let home_dir = data_home(&home);
        let dir_one = data_dir(&home, "data-one");
        let dir_two = data_dir(&home, "data-two");
        set_data_env(&mut home, &home_dir, &[&dir_one, &dir_two]);

        let home_id = "org.example.Home.desktop";
        write_desktop(&home_dir, home_id, &desktop_entry("Home copy", &[]));
        write_desktop(&dir_one, home_id, &desktop_entry("Dir one copy", &[]));
        write_desktop(&dir_two, home_id, &desktop_entry("Dir two copy", &[]));

        let dirs_id = "org.example.Dirs.desktop";
        write_desktop(&dir_one, dirs_id, &desktop_entry("Dir one wins", &[]));
        write_desktop(&dir_two, dirs_id, &desktop_entry("Dir two loses", &[]));

        let apps = installed_apps();

        assert_eq!(app_ids(&apps).len(), 2, "duplicate IDs must collapse");
        let home_entry = apps
            .iter()
            .find(|app| app.desktop_id == home_id)
            .expect("the data-home entry");
        assert_eq!(home_entry.name, "Home copy");
        let dirs_entry = apps
            .iter()
            .find(|app| app.desktop_id == dirs_id)
            .expect("the first data-dir entry");
        assert_eq!(dirs_entry.name, "Dir one wins");
    }

    #[test]
    fn installed_apps_lets_a_hidden_duplicate_mask_a_later_visible_entry() {
        let mut home = TempHome::with_config("desktop-entries-hidden-mask");
        let home_dir = data_home(&home);
        let dir = data_dir(&home, "data-dir");
        set_data_env(&mut home, &home_dir, &[&dir]);
        let id = "org.example.Masked.desktop";
        write_desktop(
            &home_dir,
            id,
            "[Desktop Entry]\nType=Application\nName=Masked\nExec=true\nHidden=true\n",
        );
        write_desktop(&dir, id, &desktop_entry("Visible Later", &[]));

        let apps = installed_apps();

        assert!(
            apps.is_empty(),
            "a Hidden=true duplicate must mask the later entry"
        );
    }

    #[test]
    fn installed_apps_filters_hostile_desktop_filenames() {
        let mut home = TempHome::with_config("desktop-entries-hostile-names");
        let home_dir = data_home(&home);
        let dir = data_dir(&home, "data-dir");
        set_data_env(&mut home, &home_dir, &[&dir]);
        write_desktop(
            &home_dir,
            "evil\ntext/html=x.desktop",
            &desktop_entry("Evil Newline", &[]),
        );
        write_desktop(
            &home_dir,
            "evil\ntext.desktop",
            &desktop_entry("Evil Flat Newline", &[]),
        );
        write_desktop(
            &home_dir,
            "x;y.desktop",
            &desktop_entry("Evil Semicolon", &[]),
        );
        write_desktop(
            &home_dir,
            "control\u{7f}.desktop",
            &desktop_entry("Evil Control", &[]),
        );
        write_desktop(&home_dir, "safe.desktop", &desktop_entry("Safe", &[]));

        let apps = installed_apps();

        assert_eq!(app_ids(&apps), vec!["safe.desktop"]);
        let mut list = parsed(b"[Default Applications]\n");
        let before = list.render();
        for hostile_id in [
            "evil\ntext-html=x.desktop",
            "evil\ntext.desktop",
            "x;y.desktop",
            "control\u{7f}.desktop",
        ] {
            assert!(
                list.set_default("text/html", hostile_id).is_err(),
                "the writer accepted hostile ID {hostile_id:?}"
            );
            assert_eq!(list.render(), before);
        }
    }

    #[test]
    fn installed_apps_filters_conservative_desktop_ids() {
        let mut home = TempHome::with_config("desktop-entries-conservative-ids");
        let home_dir = data_home(&home);
        let dir = data_dir(&home, "data-dir");
        set_data_env(&mut home, &home_dir, &[&dir]);
        for (index, id) in [
            "foo # bar.desktop",
            "foo#bar.desktop",
            " foo.desktop",
            "foo .desktop",
            "..foo.desktop",
            "foo..desktop",
            "foo;bar.desktop",
            "control\u{7f}.desktop",
            "evil\ntext.desktop",
        ]
        .into_iter()
        .enumerate()
        {
            write_desktop(
                &home_dir,
                id,
                &desktop_entry(&format!("Hostile {index}"), &[]),
            );
        }
        write_desktop(
            &home_dir,
            "com.discordapp.Discord.desktop",
            &desktop_entry("Discord", &[]),
        );
        write_desktop(
            &home_dir,
            "dev.noctalia.luciole.desktop",
            &desktop_entry("Luciole", &[]),
        );

        let apps = installed_apps();

        assert_eq!(
            app_ids(&apps),
            vec![
                "com.discordapp.Discord.desktop",
                "dev.noctalia.luciole.desktop"
            ]
        );
    }

    #[test]
    fn discovery_and_writer_agree_on_conservative_desktop_ids() {
        let mut home = TempHome::with_config("desktop-entries-shared-id-predicate");
        let home_dir = data_home(&home);
        let dir = data_dir(&home, "data-dir");
        set_data_env(&mut home, &home_dir, &[&dir]);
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
        for (index, id) in hostile.into_iter().enumerate() {
            write_desktop(
                &home_dir,
                id,
                &desktop_entry(&format!("Hostile {index}"), &[]),
            );
        }
        write_desktop(
            &home_dir,
            "com.discordapp.Discord.desktop",
            &desktop_entry("Discord", &[]),
        );
        write_desktop(
            &home_dir,
            "dev.noctalia.luciole.desktop",
            &desktop_entry("Luciole", &[]),
        );

        let apps = installed_apps();
        let installed = app_ids(&apps);
        let mut list = parsed(b"[Default Applications]\n");
        for id in hostile {
            assert!(
                !installed.contains(&id),
                "discovery accepted {id:?} but the writer must reject it"
            );
            assert!(
                list.set_default("text/html", id).is_err(),
                "the writer accepted {id:?} but discovery filters it"
            );
        }
        for id in [
            "com.discordapp.Discord.desktop",
            "dev.noctalia.luciole.desktop",
        ] {
            assert!(
                installed.contains(&id),
                "discovery rejected valid ID {id:?}"
            );
            list.set_default("text/html", id).unwrap();
        }
    }

    #[test]
    fn installed_apps_reads_a_flatpak_exports_share_tree() {
        let mut home = TempHome::with_config("desktop-entries-flatpak");
        let home_dir = data_home(&home);
        let exports = home.path("flatpak-exports").join("share");
        fs::create_dir_all(&exports).unwrap();
        set_data_env(&mut home, &home_dir, &[&exports]);
        write_desktop(
            &exports,
            "org.example.Flatpak.desktop",
            &desktop_entry("Flatpak App", &[]),
        );

        let apps = installed_apps();

        assert_eq!(app_ids(&apps), vec!["org.example.Flatpak.desktop"]);
        assert_eq!(apps[0].name, "Flatpak App");
    }

    #[test]
    fn installed_apps_skips_nodisplay_hidden_and_non_application_entries() {
        let mut home = TempHome::with_config("desktop-entries-filter");
        let home_dir = data_home(&home);
        let dir = data_dir(&home, "data-dir");
        set_data_env(&mut home, &home_dir, &[&dir]);
        write_desktop(
            &home_dir,
            "no-display.desktop",
            "[Desktop Entry]\nType=Application\nName=No Display\nExec=true\nNoDisplay=true\n",
        );
        write_desktop(
            &home_dir,
            "hidden.desktop",
            "[Desktop Entry]\nType=Application\nName=Hidden\nExec=true\nHidden=true\n",
        );
        write_desktop(
            &home_dir,
            "link.desktop",
            "[Desktop Entry]\nType=Link\nName=Link\nURL=https://example.invalid/\n",
        );
        write_desktop(&home_dir, "visible.desktop", &desktop_entry("Visible", &[]));

        let apps = installed_apps();

        assert_eq!(app_ids(&apps), vec!["visible.desktop"]);
    }

    #[test]
    fn installed_apps_skips_malformed_desktop_files() {
        let mut home = TempHome::with_config("desktop-entries-malformed");
        let home_dir = data_home(&home);
        let dir = data_dir(&home, "data-dir");
        set_data_env(&mut home, &home_dir, &[&dir]);
        fs::create_dir_all(home_dir.join("applications")).unwrap();
        fs::write(
            home_dir.join("applications").join("invalid.desktop"),
            [0xff, 0xfe, 0x00],
        )
        .unwrap();
        write_desktop(
            &home_dir,
            "no-name.desktop",
            "[Desktop Entry]\nType=Application\nExec=true\n",
        );
        write_desktop(
            &home_dir,
            "no-type.desktop",
            "[Desktop Entry]\nName=No Type\nExec=true\n",
        );
        write_desktop(&home_dir, "garbage.desktop", "not a desktop entry\n");
        write_desktop(&home_dir, "visible.desktop", &desktop_entry("Visible", &[]));

        let apps = installed_apps();

        assert_eq!(app_ids(&apps), vec!["visible.desktop"]);
    }

    #[test]
    fn installed_apps_uses_the_relative_path_for_nested_desktop_ids() {
        let mut home = TempHome::with_config("desktop-entries-nested");
        let home_dir = data_home(&home);
        let dir = data_dir(&home, "data-dir");
        set_data_env(&mut home, &home_dir, &[&dir]);
        write_desktop(
            &home_dir,
            "vendor/org.example.Nested.desktop",
            &desktop_entry("Nested", &[]),
        );

        let apps = installed_apps();

        assert_eq!(app_ids(&apps), vec!["vendor-org.example.Nested.desktop"]);
    }

    #[test]
    fn apps_for_mime_matches_whole_mime_types_case_insensitively_and_trims_whitespace() {
        let apps = vec![
            app(
                "browser.desktop",
                "Browser",
                &[" APPLICATION/PDF ", "text/HTML"],
                &[],
            ),
            app("other.desktop", "Other", &["text/htmlx"], &[]),
        ];

        assert_eq!(
            ref_ids(&apps_for_mime(&apps, "application/pdf")),
            vec!["browser.desktop"]
        );
        assert_eq!(
            ref_ids(&apps_for_mime(&apps, "TEXT/HTML")),
            vec!["browser.desktop"]
        );
        assert!(apps_for_mime(&apps, "text/htm").is_empty());
    }

    #[test]
    fn apps_for_mime_returns_matches_in_the_order_they_are_given() {
        let apps = vec![
            app("z.desktop", "Z", &["application/pdf"], &[]),
            app("a.desktop", "A", &["application/pdf"], &[]),
        ];

        assert_eq!(
            ref_ids(&apps_for_mime(&apps, "application/pdf")),
            vec!["z.desktop", "a.desktop"]
        );
    }

    #[test]
    fn terminal_apps_includes_the_terminal_emulator_category_and_terminal_mime_types() {
        let apps = vec![
            app(
                "category.desktop",
                "Category",
                &[],
                &["System", "TerminalEmulator"],
            ),
            app("mime.desktop", "Mime", &["x-scheme-handler/terminal"], &[]),
            app(
                "mime-two.desktop",
                "Mime Two",
                &["application/x-terminal-emulator"],
                &[],
            ),
            app(
                "mime-three.desktop",
                "Mime Three",
                &["text/x-terminal-emulator"],
                &[],
            ),
            app("firefox.desktop", "Firefox", &["text/html"], &["Network"]),
        ];

        assert_eq!(
            ref_ids(&terminal_apps(&apps)),
            vec![
                "category.desktop",
                "mime.desktop",
                "mime-two.desktop",
                "mime-three.desktop",
            ]
        );
    }

    #[test]
    fn terminal_apps_excludes_an_application_that_only_sets_terminal_true() {
        let mut home = TempHome::with_config("desktop-entries-terminal-flag");
        let home_dir = data_home(&home);
        let dir = data_dir(&home, "data-dir");
        set_data_env(&mut home, &home_dir, &[&dir]);
        write_desktop(
            &home_dir,
            "htop.desktop",
            "[Desktop Entry]\nType=Application\nName=htop\nExec=htop\nTerminal=true\nCategories=System;\n",
        );
        write_desktop(
            &home_dir,
            "gnome-terminal.desktop",
            "[Desktop Entry]\nType=Application\nName=GNOME Terminal\nExec=gnome-terminal\nCategories=System;TerminalEmulator;\n",
        );

        let apps = installed_apps();

        assert!(
            app_ids(&apps).contains(&"htop.desktop"),
            "the Terminal=true fixture must be discovered"
        );
        assert_eq!(
            ref_ids(&terminal_apps(&apps)),
            vec!["gnome-terminal.desktop"]
        );
        assert!(
            !ref_ids(&terminal_apps(&apps)).contains(&"htop.desktop"),
            "Terminal=true is not a terminal emulator"
        );
    }

    #[test]
    fn category_mime_types_are_pinned() {
        assert_eq!(
            AppCategory::Web.mime_types(),
            &[
                "text/html",
                "application/xhtml+xml",
                "x-scheme-handler/http",
                "x-scheme-handler/https",
                "x-scheme-handler/chrome",
            ]
        );
        assert_eq!(AppCategory::Mail.mime_types(), &["x-scheme-handler/mailto"]);
        assert_eq!(AppCategory::Files.mime_types(), &["inode/directory"]);
        assert_eq!(
            AppCategory::Terminal.mime_types(),
            &[
                "x-scheme-handler/terminal",
                "application/x-terminal-emulator",
                "text/x-terminal-emulator",
            ]
        );
        assert_eq!(
            AppCategory::TextEditor.mime_types(),
            &["text/plain", "application/x-zerosize"]
        );
        assert_eq!(
            AppCategory::Images.mime_types(),
            &[
                "image/png",
                "image/jpeg",
                "image/gif",
                "image/webp",
                "image/svg+xml",
            ]
        );
        assert_eq!(
            AppCategory::Video.mime_types(),
            &["video/mp4", "video/x-matroska", "video/webm", "video/mpeg"]
        );
        assert_eq!(
            AppCategory::Music.mime_types(),
            &["audio/mpeg", "audio/flac", "audio/ogg", "audio/wav"]
        );
        assert_eq!(AppCategory::Calendar.mime_types(), &["text/calendar"]);
        assert_eq!(AppCategory::Pdf.mime_types(), &["application/pdf"]);
    }

    #[test]
    fn current_default_walks_the_category_mime_types_in_order() {
        let apps = vec![
            app("firefox.desktop", "Firefox", &["text/html"], &["Network"]),
            app(
                "epiphany.desktop",
                "Epiphany",
                &["application/xhtml+xml"],
                &["Network"],
            ),
        ];
        let defaults = parsed(b"[Default Applications]\napplication/xhtml+xml=epiphany.desktop;\n");

        let selected = current_default(&apps, &defaults, AppCategory::Web).unwrap();

        assert_eq!(selected.desktop_id, "epiphany.desktop");
    }

    #[test]
    fn current_default_skips_an_uninstalled_default_and_keeps_looking() {
        let apps = vec![app(
            "firefox.desktop",
            "Firefox",
            &["text/html", "application/xhtml+xml"],
            &["Network"],
        )];
        let defaults = parsed(
            b"[Default Applications]\n\
text/html=missing.desktop;\n\
application/xhtml+xml=firefox.desktop;\n",
        );

        let selected = current_default(&apps, &defaults, AppCategory::Web).unwrap();

        assert_eq!(selected.desktop_id, "firefox.desktop");
    }

    #[test]
    fn current_default_scans_every_default_token_for_an_installed_app() {
        let apps = vec![app("zen.desktop", "Zen", &["text/html"], &["Network"])];
        let defaults =
            parsed(b"[Default Applications]\ntext/html=uninstalled.desktop;zen.desktop;\n");

        let selected = current_default(&apps, &defaults, AppCategory::Web).unwrap();

        assert_eq!(selected.desktop_id, "zen.desktop");
    }

    #[test]
    fn current_default_returns_none_when_no_category_mime_resolves() {
        let apps = vec![app(
            "firefox.desktop",
            "Firefox",
            &["text/html"],
            &["Network"],
        )];
        let defaults = parsed(b"[Default Applications]\ntext/html=missing.desktop;\n");

        assert!(current_default(&apps, &defaults, AppCategory::Web).is_none());
    }
}
