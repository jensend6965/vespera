use regex::Regex;
use slint::{Color, ComponentHandle, SharedString};
use std::path::PathBuf;
use std::process::Command;

use crate::{AppWindow, Theme};

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub primary: Color,
    pub on_primary: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,
    pub secondary: Color,
    pub on_secondary: Color,
    pub secondary_container: Color,
    pub on_secondary_container: Color,
    pub error: Color,
    pub on_error: Color,
    pub error_container: Color,
    pub on_error_container: Color,
    pub surface: Color,
    pub surface_container_lowest: Color,
    pub surface_container_low: Color,
    pub surface_container: Color,
    pub surface_container_high: Color,
    pub on_surface: Color,
    pub on_surface_variant: Color,
    pub outline: Color,
    pub outline_variant: Color,
    pub shadow: Color,
    pub scrim: Color,
    pub hover: Color,
    pub on_hover: Color,
}

impl Default for Palette {
    fn default() -> Self {
        Palette {
            primary: hex("#7aa2f7").unwrap(),
            on_primary: hex("#16161e").unwrap(),
            primary_container: hex("#2a3a5f").unwrap(),
            on_primary_container: hex("#d7e3ff").unwrap(),
            secondary: hex("#bb9af7").unwrap(),
            on_secondary: hex("#16161e").unwrap(),
            secondary_container: hex("#3b2f55").unwrap(),
            on_secondary_container: hex("#e8ddff").unwrap(),
            error: hex("#f7768e").unwrap(),
            on_error: hex("#16161e").unwrap(),
            error_container: hex("#5a2a3a").unwrap(),
            on_error_container: hex("#ffd9df").unwrap(),
            surface: hex("#1a1b26").unwrap(),
            surface_container_lowest: hex("#16161e").unwrap(),
            surface_container_low: hex("#1e2030").unwrap(),
            surface_container: hex("#24283b").unwrap(),
            surface_container_high: hex("#2f3549").unwrap(),
            on_surface: hex("#c0caf5").unwrap(),
            on_surface_variant: hex("#9aa5ce").unwrap(),
            outline: hex("#4a5272").unwrap(),
            outline_variant: hex("#353d57").unwrap(),
            shadow: hex("#15161e").unwrap(),
            scrim: with_alpha(hex("#000000").unwrap(), 0.5),
            hover: with_alpha(hex("#7aa2f7").unwrap(), 0.12),
            on_hover: hex("#c0caf5").unwrap(),
        }
    }
}

impl Palette {
    pub fn load() -> Self {
        let mut palette = Palette::default();
        if let Some(css) = read_gtk_css() {
            let surface = parse_define(&css, "window_bg_color").unwrap_or(palette.surface);
            let container = parse_define(&css, "popover_bg_color")
                .or_else(|| parse_define(&css, "card_bg_color"))
                .unwrap_or(palette.surface_container);
            let on_surface = parse_define(&css, "window_fg_color").unwrap_or(palette.on_surface);
            let primary = parse_define(&css, "accent_color")
                .or_else(|| parse_define(&css, "accent_bg_color"))
                .unwrap_or(palette.primary);
            let on_primary = parse_define(&css, "accent_fg_color").unwrap_or(palette.on_primary);
            let error = parse_define(&css, "destructive_bg_color")
                .or_else(|| parse_define(&css, "error_bg_color"))
                .unwrap_or(palette.error);

            palette.surface = surface;
            palette.surface_container_low = mix(surface, container, 0.35);
            palette.surface_container = container;
            palette.surface_container_high = lighten(container, 0.08);
            palette.on_surface = on_surface;
            palette.on_surface_variant = mix(on_surface, surface, 0.38);
            palette.outline_variant = mix(surface, on_surface, 0.16);
            palette.primary = primary;
            palette.on_primary = on_primary;
            palette.error = error;
            derive_roles(&mut palette, container, on_surface, on_primary);
            palette.shadow = darken(surface, 0.45);
            palette.hover = with_alpha(primary, 0.12);
            palette.on_hover = on_surface;
        } else if let Some(qt) = read_qt_colors() {
            palette.surface = qt.window;
            palette.surface_container = qt.alternate_base;
            palette.surface_container_low = mix(qt.window, qt.alternate_base, 0.35);
            palette.surface_container_high = lighten(qt.alternate_base, 0.08);
            palette.on_surface = qt.window_text;
            palette.on_surface_variant = mix(qt.window_text, qt.window, 0.38);
            palette.outline_variant = mix(qt.window, qt.window_text, 0.16);
            palette.primary = qt.accent;
            palette.on_primary = qt.highlighted_text;
            palette.secondary = qt.link_visited;
            palette.error = qt.error.unwrap_or(palette.error);
            derive_roles(
                &mut palette,
                qt.alternate_base,
                qt.window_text,
                qt.highlighted_text,
            );
            palette.shadow = darken(qt.window, 0.45);
            palette.hover = with_alpha(qt.accent, 0.12);
            palette.on_hover = qt.window_text;
        }
        palette
    }

    pub fn apply(self, ui: &AppWindow) {
        let theme = ui.global::<Theme>();
        theme.set_primary(self.primary);
        theme.set_on_primary(self.on_primary);
        theme.set_primary_container(self.primary_container);
        theme.set_on_primary_container(self.on_primary_container);
        theme.set_secondary(self.secondary);
        theme.set_on_secondary(self.on_secondary);
        theme.set_secondary_container(self.secondary_container);
        theme.set_on_secondary_container(self.on_secondary_container);
        theme.set_error(self.error);
        theme.set_on_error(self.on_error);
        theme.set_error_container(self.error_container);
        theme.set_on_error_container(self.on_error_container);
        theme.set_surface(self.surface);
        theme.set_surface_container_lowest(self.surface_container_lowest);
        theme.set_surface_container_low(self.surface_container_low);
        theme.set_surface_container(self.surface_container);
        theme.set_surface_container_high(self.surface_container_high);
        theme.set_on_surface(self.on_surface);
        theme.set_on_surface_variant(self.on_surface_variant);
        theme.set_outline(self.outline);
        theme.set_outline_variant(self.outline_variant);
        theme.set_shadow(self.shadow);
        theme.set_scrim(self.scrim);
        theme.set_hover(self.hover);
        theme.set_on_hover(self.on_hover);
    }
}

fn derive_roles(palette: &mut Palette, container: Color, on_surface: Color, on_primary: Color) {
    palette.surface_container_lowest = darken(palette.surface, 0.10);
    palette.outline = mix(palette.surface, on_surface, 0.32);
    palette.primary_container = mix(container, palette.primary, 0.24);
    palette.on_primary_container = mix(palette.primary, on_surface, 0.55);
    palette.secondary_container = mix(container, palette.secondary, 0.24);
    palette.on_secondary_container = mix(palette.secondary, on_surface, 0.60);
    palette.error_container = mix(container, palette.error, 0.24);
    palette.on_error_container = mix(palette.error, on_surface, 0.55);
    palette.on_error = foreground(palette.error, on_surface, on_primary);
    palette.on_secondary = foreground(palette.secondary, on_surface, on_primary);
}

pub fn apply_fonts(ui: &AppWindow) {
    let theme = ui.global::<Theme>();
    theme.set_font_family(SharedString::from(ui_font()));
    theme.set_font_mono(SharedString::from(mono_font()));
}

pub fn apply_window_radius(ui: &AppWindow, radius: f32) {
    let theme = ui.global::<Theme>();
    let radius = radius.clamp(0.0, 20.0);
    theme.set_radius_xl(radius * 1.2);
    theme.set_radius_lg(radius * 0.9);
    theme.set_radius_md(radius * 0.6);
    theme.set_radius_sm(radius * 0.3);
}

fn ui_font() -> String {
    let candidate = gsettings_font("font-name").or_else(gtk_settings_font);
    resolve_ui_font(candidate, font_spacing)
}

fn resolve_ui_font(candidate: Option<String>, spacing: impl Fn(&str) -> Option<i32>) -> String {
    candidate
        .filter(|family| accepts_ui_font(spacing(family)))
        .unwrap_or_else(|| "Sans".to_string())
}

fn accepts_ui_font(spacing: Option<i32>) -> bool {
    spacing != Some(100)
}

fn parse_font_spacing(output: &str) -> Option<i32> {
    output.trim().parse().ok()
}

fn font_spacing(family: &str) -> Option<i32> {
    let output = Command::new("fc-match")
        .args(["-f", "%{spacing}", family])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout))
        .and_then(|stdout| parse_font_spacing(&stdout))
}

fn mono_font() -> String {
    if let Some(font) = gsettings_font("monospace-font-name") {
        return font;
    }
    "Monospace".to_string()
}

fn gsettings_font(key: &str) -> Option<String> {
    let output = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", key])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let family = strip_font_size(raw.trim_matches('\'').trim());
    (!family.is_empty()).then_some(family)
}

fn gtk_settings_font() -> Option<String> {
    let config = config_home()?;
    for relative in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
        let Ok(text) = std::fs::read_to_string(config.join(relative)) else {
            continue;
        };
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("gtk-font-name=")
                && let Some(family) = gtk_font_family(value)
            {
                return Some(family);
            }
        }
    }
    None
}

fn gtk_font_family(value: &str) -> Option<String> {
    let family = strip_font_size(value.trim().trim_matches('"').trim_matches('\''));
    (!family.is_empty()).then_some(family)
}

fn strip_font_size(value: &str) -> String {
    let mut parts = value.rsplitn(2, ' ');
    let last = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("");
    if last.parse::<f32>().is_ok() && !rest.trim().is_empty() {
        rest.trim().trim_end_matches(',').trim().to_string()
    } else {
        value.to_string()
    }
}

fn read_gtk_css() -> Option<String> {
    let config = config_home()?;
    for relative in ["gtk-4.0/noctalia.css", "gtk-3.0/noctalia.css"] {
        let path = config.join(relative);
        if let Ok(text) = std::fs::read_to_string(path) {
            return Some(text);
        }
    }
    None
}

#[derive(Clone, Copy)]
struct QtColors {
    window_text: Color,
    window: Color,
    alternate_base: Color,
    accent: Color,
    highlighted_text: Color,
    link_visited: Color,
    error: Option<Color>,
}

fn read_qt_colors() -> Option<QtColors> {
    let config = config_home()?;
    for relative in ["qt6ct/colors/noctalia.conf", "qt5ct/colors/noctalia.conf"] {
        let path = config.join(relative);
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        for line in text.lines() {
            let Some(value) = line.strip_prefix("active_colors=") else {
                continue;
            };
            let colors: Vec<&str> = value
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect();
            if colors.len() < 21 {
                return None;
            }
            return Some(QtColors {
                window_text: hex(colors[0])?,
                window: hex(colors[10])?,
                alternate_base: hex(colors[16])?,
                accent: hex(colors[20])?,
                highlighted_text: hex(colors[13])?,
                link_visited: hex(colors[15])?,
                error: None,
            });
        }
    }
    None
}

fn parse_define(css: &str, name: &str) -> Option<Color> {
    let pattern = format!(
        r"@define-color\s+{}\s+(#[0-9a-fA-F]{{6}})",
        regex::escape(name)
    );
    let regex = Regex::new(&pattern).ok()?;
    let captures = regex.captures(css)?;
    hex(captures.get(1)?.as_str())
}

fn hex(value: &str) -> Option<Color> {
    let value = value.trim().trim_start_matches('#');
    if value.len() != 6 {
        return None;
    }
    let red = u8::from_str_radix(&value[0..2], 16).ok()?;
    let green = u8::from_str_radix(&value[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&value[4..6], 16).ok()?;
    Some(Color::from_rgb_u8(red, green, blue))
}

fn with_alpha(color: Color, alpha: f32) -> Color {
    Color::from_argb_u8(
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        color.red(),
        color.green(),
        color.blue(),
    )
}

fn luminance(color: Color) -> f32 {
    let channel = |value: u8| {
        let value = value as f32 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.red()) + 0.7152 * channel(color.green()) + 0.0722 * channel(color.blue())
}

fn foreground(background: Color, light: Color, dark: Color) -> Color {
    let contrast = |candidate: Color| {
        let a = luminance(candidate);
        let b = luminance(background);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    };
    if contrast(light) >= contrast(dark) {
        light
    } else {
        dark
    }
}

fn mix(first: Color, second: Color, amount: f32) -> Color {
    let amount = amount.clamp(0.0, 1.0);
    let lerp = |a: u8, b: u8| {
        (a as f32 + (b as f32 - a as f32) * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::from_rgb_u8(
        lerp(first.red(), second.red()),
        lerp(first.green(), second.green()),
        lerp(first.blue(), second.blue()),
    )
}

fn lighten(color: Color, amount: f32) -> Color {
    mix(color, Color::from_rgb_u8(255, 255, 255), amount)
}

fn darken(color: Color, amount: f32) -> Color {
    mix(color, Color::from_rgb_u8(0, 0, 0), amount)
}

pub(crate) fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        // The XDG spec treats an empty value as an unset one; a relative path
        // would land the settings file in the working directory.
        .filter(|config| !config.as_os_str().is_empty())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(red: u8, green: u8, blue: u8) -> Color {
        Color::from_rgb_u8(red, green, blue)
    }

    #[test]
    fn hex_parses_rgb() {
        assert_eq!(hex("#1a1b26"), Some(rgb(0x1a, 0x1b, 0x26)));
        assert_eq!(hex("1A1B26"), Some(rgb(0x1a, 0x1b, 0x26)));
    }

    #[test]
    fn hex_rejects_malformed() {
        assert_eq!(hex("#12345"), None);
        assert_eq!(hex("#1234567"), None);
        assert_eq!(hex("#gggggg"), None);
        assert_eq!(hex(""), None);
    }

    #[test]
    fn mix_hits_endpoints_and_midpoint() {
        let black = rgb(0, 0, 0);
        let white = rgb(255, 255, 255);
        assert_eq!(mix(black, white, 0.0), black);
        assert_eq!(mix(black, white, 1.0), white);
        assert_eq!(mix(black, white, 0.5), rgb(128, 128, 128));
        assert_eq!(mix(black, white, -1.0), black);
        assert_eq!(mix(black, white, 2.0), white);
    }

    #[test]
    fn lighten_and_darken_clamp() {
        let black = rgb(0, 0, 0);
        let white = rgb(255, 255, 255);
        assert_eq!(lighten(black, 0.5), rgb(128, 128, 128));
        assert_eq!(darken(white, 0.5), rgb(128, 128, 128));
        assert_eq!(lighten(white, 0.5), white);
        assert_eq!(darken(black, 0.5), black);
    }

    #[test]
    fn with_alpha_rounds() {
        let color = rgb(10, 20, 30);
        assert_eq!(with_alpha(color, 0.0).alpha(), 0);
        assert_eq!(with_alpha(color, 0.12).alpha(), 31);
        assert_eq!(with_alpha(color, 0.5).alpha(), 128);
        assert_eq!(with_alpha(color, 1.0).alpha(), 255);
        assert_eq!(with_alpha(color, 2.0).alpha(), 255);
        assert_eq!(with_alpha(color, -1.0).alpha(), 0);
    }

    #[test]
    fn luminance_spans_black_to_white() {
        assert!(luminance(rgb(0, 0, 0)) < 0.001);
        assert!(luminance(rgb(255, 255, 255)) > 0.999);
        assert!(luminance(rgb(255, 0, 0)) < luminance(rgb(0, 255, 0)));
    }

    #[test]
    fn foreground_picks_contrast() {
        let black = rgb(0, 0, 0);
        let white = rgb(255, 255, 255);
        assert_eq!(foreground(black, white, black), white);
        assert_eq!(foreground(white, white, black), black);

        let palette = Palette::default();
        assert_eq!(
            foreground(palette.error, palette.on_surface, palette.on_primary),
            palette.on_primary
        );
    }

    #[test]
    fn strip_font_size_handles_common_font_forms() {
        assert_eq!(
            strip_font_size("Maple Mono Normal, 11"),
            "Maple Mono Normal"
        );
        assert_eq!(strip_font_size("Maple Mono Normal 11"), "Maple Mono Normal");
        assert_eq!(strip_font_size("Noto Sans 11.5"), "Noto Sans");
        assert_eq!(strip_font_size("Sans"), "Sans");
    }

    #[test]
    fn gtk_font_family_unquotes_values() {
        assert_eq!(
            gtk_font_family("\"Maple Mono Normal, 11\"").as_deref(),
            Some("Maple Mono Normal")
        );
        assert_eq!(
            gtk_font_family("'Noto Sans 11'").as_deref(),
            Some("Noto Sans")
        );
        assert_eq!(gtk_font_family("Sans").as_deref(), Some("Sans"));
        assert_eq!(gtk_font_family("   "), None);
    }

    // ---- UI font guard -------------------------------------------------
    // The helpers above are resolved against fontconfig; these tests stay pure.

    #[test]
    fn parse_font_spacing_reads_fontconfig_output() {
        assert_eq!(parse_font_spacing("100"), Some(100));
        assert_eq!(parse_font_spacing("0"), Some(0));
        assert_eq!(parse_font_spacing(" 90 "), Some(90));
        assert_eq!(parse_font_spacing(""), None);
        assert_eq!(parse_font_spacing("   "), None);
        assert_eq!(parse_font_spacing("abc"), None);
        // Negative values never come from fc-match, but the parser is
        // syntax-only: the monospace policy lives in accepts_ui_font, and
        // -1 is not 100, so it parses and is accepted as unknown spacing.
        assert_eq!(parse_font_spacing("-1"), Some(-1));
    }

    #[test]
    fn accepts_ui_font_rejects_monospace_only() {
        // Unknown spacing must not discard a valid font when fontconfig is
        // unavailable, so it is accepted.
        assert!(accepts_ui_font(None));
        assert!(accepts_ui_font(Some(0)));
        assert!(accepts_ui_font(Some(90)));
        assert!(accepts_ui_font(Some(110)));
        // Only fontconfig spacing 100 is monospaced.
        assert!(!accepts_ui_font(Some(100)));
        // Every other value is not 100, so it is accepted: the rule is
        // complete with 100 as the sole rejection.
        assert!(accepts_ui_font(Some(120)));
        assert!(accepts_ui_font(Some(-1)));
        assert!(accepts_ui_font(Some(i32::MAX)));
    }

    #[test]
    fn resolve_ui_font_keeps_a_proportional_family() {
        assert_eq!(
            resolve_ui_font(Some("Noto Sans".to_string()), |_| Some(0)),
            "Noto Sans"
        );
        // A failed probe is not evidence of monospace.
        assert_eq!(
            resolve_ui_font(Some("Noto Sans".to_string()), |_| None),
            "Noto Sans"
        );
    }

    #[test]
    fn resolve_ui_font_falls_back_for_a_monospace_family() {
        let candidate = "JetBrainsMonoNL Nerd Font Mono";
        assert_eq!(
            resolve_ui_font(Some(candidate.to_string()), |family| {
                assert_eq!(family, candidate);
                Some(100)
            }),
            "Sans"
        );
    }

    #[test]
    fn resolve_ui_font_falls_back_when_no_candidate() {
        assert_eq!(resolve_ui_font(None, |_| Some(0)), "Sans");
        assert_eq!(resolve_ui_font(None, |_| Some(100)), "Sans");
    }

    // ---- end UI font guard ---------------------------------------------

    #[test]
    fn defaults_match_theme_tokens() {
        let palette = Palette::default();
        assert_eq!(palette.primary_container, hex("#2a3a5f").unwrap());
        assert_eq!(palette.on_primary_container, hex("#d7e3ff").unwrap());
        assert_eq!(palette.on_secondary, hex("#16161e").unwrap());
        assert_eq!(palette.secondary_container, hex("#3b2f55").unwrap());
        assert_eq!(palette.on_secondary_container, hex("#e8ddff").unwrap());
        assert_eq!(palette.on_error, hex("#16161e").unwrap());
        assert_eq!(palette.error_container, hex("#5a2a3a").unwrap());
        assert_eq!(palette.on_error_container, hex("#ffd9df").unwrap());
        assert_eq!(palette.surface_container_lowest, hex("#16161e").unwrap());
        assert_eq!(palette.outline, hex("#4a5272").unwrap());
        assert_eq!(palette.scrim.alpha(), 0x80);
        assert_eq!(palette.hover.alpha(), 0x1f);
    }
}
