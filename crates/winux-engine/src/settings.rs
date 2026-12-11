//! Turn a parsed config file (winux_core::Config) into the settings the engine uses.

use crate::bind::{Bind, parse_bind};
use winux_core::Config;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowRule {
    pub match_field: WindowMatchField,
    pub pattern: String,
    pub float: bool,
    pub borderless: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowMatchField {
    Class,
    Title,
}

impl WindowRule {
    pub fn matches(&self, class: &str, title: &str) -> bool {
        match self.match_field {
            WindowMatchField::Class => class.eq_ignore_ascii_case(&self.pattern),
            WindowMatchField::Title => title.to_lowercase().contains(&self.pattern.to_lowercase()),
        }
    }
}

fn parse_window_rule(text: &str) -> Result<WindowRule, String> {
    let (action, selector) = text
        .split_once(',')
        .ok_or("expected 'action, class:Name' or 'action, title:Text'")?;
    let (field, pattern) = selector
        .trim()
        .split_once(':')
        .ok_or("expected a class: or title: selector")?;
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return Err("window rule selector cannot be empty".into());
    }
    let match_field = match field.trim().to_ascii_lowercase().as_str() {
        "class" => WindowMatchField::Class,
        "title" => WindowMatchField::Title,
        _ => return Err("window rule selector must start with class: or title:".into()),
    };
    let (float, borderless) = match action.trim().to_ascii_lowercase().as_str() {
        "float" => (true, false),
        "borderless" => (false, true),
        _ => return Err("window rule action must be float or borderless".into()),
    };
    Ok(WindowRule {
        match_field,
        pattern: pattern.into(),
        float,
        borderless,
    })
}

/// Windows stores colors as 0x00BBGGRR (blue first!), so we convert from the usual #rrggbb.
pub fn parse_color(text: &str) -> Result<u32, String> {
    let hex = text.trim().strip_prefix('#').ok_or_else(|| format!("color '{text}' must look like #rrggbb"))?;
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("color '{text}' must look like #rrggbb"));
    }
    let n = u32::from_str_radix(hex, 16).unwrap();
    let (r, g, b) = ((n >> 16) & 0xFF, (n >> 8) & 0xFF, n & 0xFF);
    Ok((b << 16) | (g << 8) | r)
}

#[derive(Debug, PartialEq, Eq)]
pub struct EngineSettings {
    /// Space in pixels around the screen edge and between windows.
    pub gap: i32,
    /// Border colors (Windows format). `None` = leave the border alone.
    pub active_border: Option<u32>,
    pub inactive_border: Option<u32>,
    pub binds: Vec<Bind>,
    pub window_rules: Vec<WindowRule>,
    pub style_titlebars: bool,
    pub animate_tiling: bool,
    /// Things in the file that this version does not do yet (shown to the user, not an error).
    pub notes: Vec<String>,
}

impl EngineSettings {
    /// Read settings from a config. ALL problems are collected, so one run shows every typo.
    pub fn from_config(c: &Config) -> Result<EngineSettings, Vec<String>> {
        let mut errors = Vec::new();
        let mut notes = Vec::new();

        let gap = match c.get_int("general.gap", 8) {
            Ok(g) if (0..=200).contains(&g) => g as i32,
            Ok(g) => {
                errors.push(format!("general.gap: {g} is out of range (0 to 200)"));
                8
            }
            Err(e) => {
                errors.push(e);
                8
            }
        };

        let mut color = |path: &str| match c.get(path) {
            None => None,
            Some(v) => match parse_color(v) {
                Ok(col) => Some(col),
                Err(e) => {
                    errors.push(format!("{path}: {e}"));
                    None
                }
            },
        };
        let active_border = color("general.active_border");
        let inactive_border = color("general.inactive_border");
        let style_titlebars = match c.get_bool("general.titlebar_colors", true) {
            Ok(value) => value,
            Err(error) => {
                errors.push(error);
                true
            }
        };
        let animate_tiling = match c.get_bool("animations.enabled", false) {
            Ok(value) => value,
            Err(error) => {
                errors.push(error);
                false
            }
        };

        let mut binds = Vec::new();
        for line in c.get_all("bind") {
            match parse_bind(line) {
                Ok(b) => binds.push(b),
                Err(e) => errors.push(format!("bind = {line}: {e}")),
            }
        }
        let mut window_rules = Vec::new();
        for line in c.get_all("windowrule") {
            match parse_window_rule(line) {
                Ok(rule) => window_rules.push(rule),
                Err(error) => errors.push(format!("windowrule = {line}: {error}")),
            }
        }
        if binds.is_empty() && errors.is_empty() {
            notes.push("no 'bind' lines: winuxd will start but nothing can trigger it".into());
        }
        if c.get("general.border_size").is_some() {
            notes.push("'general.border_size' is read but not applied yet".into());
        }
        if c.get("general.rounded_corners").is_some() {
            notes.push("'general.rounded_corners' is not implemented yet".into());
        }
        if c.get("animations.open").is_some() || c.get("animations.close").is_some() {
            notes.push("open/close animation styles are not supported; tiling moves can be animated".into());
        }

        if errors.is_empty() {
            Ok(EngineSettings {
                gap,
                active_border,
                inactive_border,
                binds,
                window_rules,
                style_titlebars,
                animate_tiling,
                notes,
            })
        } else {
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind::{Action, MOD_ALT};

    fn load(text: &str) -> Result<EngineSettings, Vec<String>> {
        EngineSettings::from_config(&Config::parse(text).unwrap())
    }

    #[test]
    fn color_is_converted_to_windows_order() {
        assert_eq!(parse_color("#33ccff"), Ok(0x00FFCC33)); // r=33 g=cc b=ff -> 0x00 BB GG RR
        assert_eq!(parse_color("#000000"), Ok(0));
        assert_eq!(parse_color("#FFFFFF"), Ok(0x00FFFFFF));
    }

    #[test]
    fn bad_colors_are_errors() {
        for bad in ["33ccff", "#33cc", "#33ccfg", "red", "#33ccff00"] {
            assert!(parse_color(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn defaults_when_file_is_nearly_empty() {
        let s = load("bind = ALT, Q, close\n").unwrap();
        assert_eq!(s.gap, 8);
        assert_eq!(s.active_border, None);
        assert_eq!(s.binds, vec![Bind { mods: MOD_ALT, vk: b'Q' as u32, action: Action::Close }]);
    }

    #[test]
    fn reads_values_from_groups() {
        let s = load("general {\n gap = 12\n active_border = #33ccff\n inactive_border = #444444\n}\n$m = ALT\nbind = $m, T, tile\n").unwrap();
        assert_eq!(s.gap, 12);
        assert_eq!(s.active_border, Some(0x00FFCC33));
        assert_eq!(s.inactive_border, Some(0x00444444));
        assert_eq!(s.binds.len(), 1);
    }

    #[test]
    fn every_problem_is_reported_not_just_the_first() {
        let errs = load("general {\n gap = lots\n active_border = blue\n}\nbind = ALT, Q, explode\nbind = Q, W, close\n").unwrap_err();
        assert_eq!(errs.len(), 4, "{errs:?}");
    }

    #[test]
    fn gap_out_of_range_is_an_error() {
        assert!(load("general {\n gap = 5000\n}\nbind = ALT, Q, close\n").is_err());
        assert!(load("general {\n gap = -1\n}\nbind = ALT, Q, close\n").is_err());
    }

    #[test]
    fn implemented_rules_and_animations_are_not_reported_as_placeholders() {
        let s = load("windowrule = float, class:X\nanimations {\n enabled = true\n open = smoke, 300\n}\nbind = ALT, Q, close\n").unwrap();
        assert_eq!(s.notes.len(), 1, "{:?}", s.notes);
        assert_eq!(s.window_rules.len(), 1);
        assert!(s.animate_tiling);
    }

    #[test]
    fn window_rules_match_class_exactly_and_title_case_insensitively() {
        let class_rule = parse_window_rule("float, class:Calculator").unwrap();
        assert!(class_rule.matches("calculator", "Untitled"));
        assert!(!class_rule.matches("CalculatorWindow", "Calculator"));

        let title_rule = parse_window_rule("borderless, title:Spotify").unwrap();
        assert!(title_rule.matches("ApplicationFrameWindow", "Spotify Premium"));
        assert!(!title_rule.matches("ApplicationFrameWindow", "Settings"));
    }

    #[test]
    fn invalid_window_rules_are_reported() {
        assert!(parse_window_rule("float, class:").is_err());
        assert!(parse_window_rule("tile, class:App").is_err());
        assert!(parse_window_rule("float, process:App").is_err());
    }

    #[test]
    fn the_shipped_example_config_is_valid_for_the_engine() {
        let s = load(include_str!("../../../config/winux.example.conf")).unwrap();
        assert!(s.binds.len() >= 4);
        assert_eq!(s.gap, 8);
        assert!(s.notes.iter().any(|note| note.contains("border_size")));
    }
}
