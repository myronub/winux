//! Reader for Winux's config file (`winux.conf`).
//!
//! The format is made to be edited by hand, in the style of Hyprland's config:
//!
//! ```text
//! $mod = SUPER                  # a variable
//! general {                     # a group (groups can contain groups)
//!     gap = 8                   # a setting
//! }
//! bind = $mod, Q, close         # lines that repeat are all kept, in order
//! ```
//!
//! There are no dependencies: the parser is small enough to read in one sitting. Every error
//! says which line is wrong, so a typo in the file never needs guesswork.

use std::collections::HashMap;
use std::fmt;

/// A problem in the config file, with the 1-based line number it happened on.
#[derive(Debug, PartialEq, Eq)]
pub struct ConfigError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "config line {}: {}", self.line, self.message)
    }
}
impl std::error::Error for ConfigError {}

/// One `{ ... }` group (the top level of the file is also a group, with no name).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Section {
    /// `key = value` lines in file order. The same key may appear several times.
    entries: Vec<(String, String)>,
    /// Nested groups in file order.
    sections: Vec<(String, Section)>,
}

/// A parsed config file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Config {
    root: Section,
}

impl Config {
    /// Parse the text of a config file.
    pub fn parse(text: &str) -> Result<Config, ConfigError> {
        let mut vars: HashMap<String, String> = HashMap::new();
        // Stack of groups we are currently inside. Index 0 is the top level.
        // When a group closes we pop it and attach it to its parent.
        let mut stack: Vec<(String, Section)> = vec![(String::new(), Section::default())];
        let mut open_lines: Vec<usize> = vec![0]; // line where each open group started

        for (i, raw) in text.lines().enumerate() {
            let line_no = i + 1;
            let err = |message: String| ConfigError { line: line_no, message };
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }

            if line == "}" {
                if stack.len() == 1 {
                    return Err(err("found '}' without a matching '{'".into()));
                }
                let (name, section) = stack.pop().unwrap();
                open_lines.pop();
                stack.last_mut().unwrap().1.sections.push((name, section));
            } else if let Some(name) = line.strip_suffix('{') {
                let name = name.trim();
                if name.is_empty() || name.contains(char::is_whitespace) || name.contains('=') {
                    return Err(err(format!("bad group name '{name}' (use one word, e.g. 'general {{')")));
                }
                stack.push((name.to_string(), Section::default()));
                open_lines.push(line_no);
            } else if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                if key.is_empty() {
                    return Err(err("missing name before '='".into()));
                }
                let value = substitute(value.trim(), &vars).map_err(|v| err(format!("unknown variable '${v}' (define it earlier with '${v} = ...')")))?;
                if let Some(var) = key.strip_prefix('$') {
                    if var.is_empty() {
                        return Err(err("a variable needs a name after '$'".into()));
                    }
                    vars.insert(var.to_string(), value);
                } else {
                    stack.last_mut().unwrap().1.entries.push((key.to_string(), value));
                }
            } else {
                return Err(err(format!("don't understand '{line}' (expected 'key = value', 'name {{' or '}}')")));
            }
        }

        if stack.len() > 1 {
            let name = &stack.last().unwrap().0;
            return Err(ConfigError {
                line: *open_lines.last().unwrap(),
                message: format!("group '{name}' is never closed (missing '}}')"),
            });
        }
        Ok(Config { root: stack.pop().unwrap().1 })
    }

    /// The LAST value of a setting, e.g. `get("general.gap")`. Later lines win.
    pub fn get(&self, path: &str) -> Option<&str> {
        self.get_all(path).last().copied()
    }

    /// Every value of a setting, in file order (for lines that repeat, like `bind`).
    pub fn get_all(&self, path: &str) -> Vec<&str> {
        let mut parts: Vec<&str> = path.split('.').collect();
        let key = parts.pop().unwrap_or("");
        // Several groups may share a name; look in all of them.
        let mut sections: Vec<&Section> = vec![&self.root];
        for name in parts {
            sections = sections
                .iter()
                .flat_map(|s| s.sections.iter().filter(move |(n, _)| n == name).map(|(_, s)| s))
                .collect();
        }
        sections
            .iter()
            .flat_map(|s| s.entries.iter().filter(|(k, _)| k == key).map(|(_, v)| v.as_str()))
            .collect()
    }

    /// A whole number setting, or `default` if it is missing. A present-but-wrong value is an error.
    pub fn get_int(&self, path: &str, default: i64) -> Result<i64, String> {
        match self.get(path) {
            None => Ok(default),
            Some(v) => v.parse().map_err(|_| format!("{path}: '{v}' is not a whole number")),
        }
    }

    /// A true/false setting. Accepts true/false, yes/no, on/off, 1/0.
    pub fn get_bool(&self, path: &str, default: bool) -> Result<bool, String> {
        match self.get(path).map(|v| v.to_ascii_lowercase()) {
            None => Ok(default),
            Some(v) => match v.as_str() {
                "true" | "yes" | "on" | "1" => Ok(true),
                "false" | "no" | "off" | "0" => Ok(false),
                _ => Err(format!("{path}: '{v}' is not true/false")),
            },
        }
    }
}

/// Remove a trailing comment. `#` starts a comment only at the start of the line, or when it has
/// whitespace before AND after it - so `color = #ff3366` keeps its value, `gap = 8 # tight` loses the note.
fn strip_comment(line: &str) -> &str {
    let b = line.as_bytes();
    for i in 0..b.len() {
        if b[i] == b'#' {
            let before_ok = i == 0 || b[i - 1].is_ascii_whitespace();
            let after_ok = i + 1 == b.len() || b[i + 1].is_ascii_whitespace();
            if i == 0 || (before_ok && after_ok) {
                return &line[..i];
            }
        }
    }
    line
}

/// Replace `$name` in a value with the variable's text. Err(name) if it was never defined.
fn substitute(value: &str, vars: &HashMap<String, String>) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = value.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        let mut name = String::new();
        while let Some(&(_, n)) = chars.peek() {
            if n.is_alphanumeric() || n == '_' {
                name.push(n);
                chars.next();
            } else {
                break;
            }
        }
        if name.is_empty() {
            out.push('$'); // a lone '$' is just a dollar sign
        } else {
            out.push_str(vars.get(&name).ok_or(name)?);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(text: &str) -> Config {
        Config::parse(text).unwrap()
    }

    #[test]
    fn reads_settings_and_nested_groups() {
        let c = p("top = 1\ngeneral {\n gap = 8\n colors {\n  a = red\n }\n}\n");
        assert_eq!(c.get("top"), Some("1"));
        assert_eq!(c.get("general.gap"), Some("8"));
        assert_eq!(c.get("general.colors.a"), Some("red"));
        assert_eq!(c.get("general.nothing"), None);
    }

    #[test]
    fn repeated_lines_are_all_kept_in_order_and_last_wins_for_get() {
        let c = p("bind = a\nbind = b\nbind = c\n");
        assert_eq!(c.get_all("bind"), vec!["a", "b", "c"]);
        assert_eq!(c.get("bind"), Some("c"));
    }

    #[test]
    fn same_group_name_twice_is_merged() {
        let c = p("g {\n a = 1\n}\ng {\n b = 2\n}\n");
        assert_eq!(c.get("g.a"), Some("1"));
        assert_eq!(c.get("g.b"), Some("2"));
    }

    #[test]
    fn variables_are_substituted() {
        let c = p("$mod = SUPER\n$full = $mod+SHIFT\nbind = $mod, Q, close\nk = $full\n");
        assert_eq!(c.get("bind"), Some("SUPER, Q, close"));
        assert_eq!(c.get("k"), Some("SUPER+SHIFT"));
    }

    #[test]
    fn unknown_variable_names_the_line() {
        let e = Config::parse("a = 1\nb = $nope\n").unwrap_err();
        assert_eq!(e.line, 2);
        assert!(e.message.contains("$nope"), "{e}");
    }

    #[test]
    fn comments_work_but_hex_colors_survive() {
        let c = p("# whole line\ngap = 8 # tight\ncolor = #ff3366\nc2 = #ff3366 # note\n");
        assert_eq!(c.get("gap"), Some("8"));
        assert_eq!(c.get("color"), Some("#ff3366"));
        assert_eq!(c.get("c2"), Some("#ff3366"));
    }

    #[test]
    fn values_may_contain_equals_and_commas() {
        let c = p("windowrule = float, class:Calc=ulator\n");
        assert_eq!(c.get("windowrule"), Some("float, class:Calc=ulator"));
    }

    #[test]
    fn blank_lines_and_indentation_are_fine() {
        let c = p("\n\n   a   =   1   \n\n");
        assert_eq!(c.get("a"), Some("1"));
    }

    #[test]
    fn stray_close_brace_is_an_error_with_line() {
        let e = Config::parse("a = 1\n}\n").unwrap_err();
        assert_eq!(e.line, 2);
    }

    #[test]
    fn unclosed_group_points_at_where_it_opened() {
        let e = Config::parse("a = 1\ngeneral {\n gap = 8\n").unwrap_err();
        assert_eq!(e.line, 2);
        assert!(e.message.contains("general"), "{e}");
    }

    #[test]
    fn garbage_line_is_an_error() {
        let e = Config::parse("a = 1\nthis is nonsense\n").unwrap_err();
        assert_eq!(e.line, 2);
    }

    #[test]
    fn typed_getters() {
        let c = p("n = 12\nb = yes\nbad = x\n");
        assert_eq!(c.get_int("n", 0), Ok(12));
        assert_eq!(c.get_int("missing", 5), Ok(5));
        assert!(c.get_int("bad", 0).is_err());
        assert_eq!(c.get_bool("b", false), Ok(true));
        assert_eq!(c.get_bool("missing", true), Ok(true));
        assert!(c.get_bool("bad", false).is_err());
    }

    #[test]
    fn the_shipped_example_file_parses_and_has_expected_values() {
        let c = p(include_str!("../../../config/winux.example.conf"));
        assert_eq!(c.get_int("general.gap", 0), Ok(8));
        assert_eq!(c.get("general.active_border"), Some("#33ccff"));
        assert_eq!(c.get_bool("general.rounded_corners", false), Ok(true));
        assert_eq!(c.get("animations.open"), Some("smoke, 300"));
        assert_eq!(c.get_all("bind").len(), 3);
        assert_eq!(c.get_all("bind")[0], "SUPER, Q, close");
        assert_eq!(c.get_all("windowrule").len(), 2);
    }
}
