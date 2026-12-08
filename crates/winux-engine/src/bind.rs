//! Key binds: turn a config line like `bind = ALT, Q, close` into something we can register.

/// Modifier bits. These are the SAME numbers Windows uses for hotkeys, so no translation is needed.
pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Arrange all normal windows in the tiled layout.
    Tile,
    /// Put every window back where it was before we moved it.
    Untile,
    /// Close the focused window.
    Close,
    /// Start a program, e.g. `exec, wt.exe`.
    Exec(String),
    /// Stop winuxd (and undo everything).
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bind {
    pub mods: u32,
    /// Windows virtual-key code.
    pub vk: u32,
    pub action: Action,
}

/// Parse the value of a `bind = ...` line: `modifiers, key, action[, argument]`.
/// Modifiers are separated by `+` or spaces: `ALT`, `SUPER SHIFT`, `CTRL+ALT`.
pub fn parse_bind(text: &str) -> Result<Bind, String> {
    let mut parts = text.splitn(3, ',');
    let mods_text = parts.next().unwrap_or("").trim();
    let key_text = parts.next().ok_or("expected 'modifiers, key, action'")?.trim();
    let action_text = parts.next().ok_or("expected 'modifiers, key, action' (action is missing)")?.trim();

    let mods = parse_mods(mods_text)?;
    let vk = parse_key(key_text)?;
    let action = parse_action(action_text)?;
    Ok(Bind { mods, vk, action })
}

fn parse_mods(text: &str) -> Result<u32, String> {
    let mut mods = 0;
    for word in text.split(|c: char| c == '+' || c.is_whitespace()).filter(|w| !w.is_empty()) {
        mods |= match word.to_ascii_uppercase().as_str() {
            "SUPER" | "WIN" | "LWIN" | "META" => MOD_WIN,
            "ALT" => MOD_ALT,
            "CTRL" | "CONTROL" => MOD_CONTROL,
            "SHIFT" => MOD_SHIFT,
            other => return Err(format!("unknown modifier '{other}' (use SUPER, ALT, CTRL, SHIFT)")),
        };
    }
    // Safety: a bind with no modifier would steal a normal key (like 'Q') from every program.
    if mods == 0 {
        return Err("a bind needs at least one modifier (SUPER, ALT, CTRL or SHIFT)".into());
    }
    Ok(mods)
}

fn parse_key(text: &str) -> Result<u32, String> {
    let up = text.to_ascii_uppercase();
    let b = up.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_uppercase() || b[0].is_ascii_digit()) {
        return Ok(b[0] as u32); // virtual-key codes for A-Z and 0-9 equal their ASCII codes
    }
    if let Some(n) = up.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=12).contains(&n) {
            return Ok(0x70 + n - 1);
        }
    }
    Ok(match up.as_str() {
        "RETURN" | "ENTER" => 0x0D,
        "SPACE" => 0x20,
        "TAB" => 0x09,
        "ESCAPE" | "ESC" => 0x1B,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "MINUS" => 0xBD,
        "EQUAL" | "PLUS" => 0xBB,
        "COMMA" => 0xBC,
        "PERIOD" => 0xBE,
        _ => return Err(format!("unknown key '{text}' (use A-Z, 0-9, F1-F12, Return, Space, Tab, Escape, arrows)")),
    })
}

fn parse_action(text: &str) -> Result<Action, String> {
    // The argument (if any) is everything after the first comma, so commands may contain commas.
    let (name, arg) = match text.split_once(',') {
        Some((n, a)) => (n.trim(), Some(a.trim())),
        None => (text.trim(), None),
    };
    let no_arg = |a: Action| match arg {
        None => Ok(a),
        Some(_) => Err(format!("'{name}' does not take an argument")),
    };
    match name.to_ascii_lowercase().as_str() {
        "tile" => no_arg(Action::Tile),
        "untile" => no_arg(Action::Untile),
        "close" => no_arg(Action::Close),
        "quit" => no_arg(Action::Quit),
        "exec" => match arg {
            Some(a) if !a.is_empty() => Ok(Action::Exec(a.to_string())),
            _ => Err("'exec' needs a program, e.g. 'exec, wt.exe'".into()),
        },
        other => Err(format!("unknown action '{other}' (use tile, untile, close, exec, quit)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_bind() {
        assert_eq!(
            parse_bind("ALT, Q, close").unwrap(),
            Bind { mods: MOD_ALT, vk: b'Q' as u32, action: Action::Close }
        );
    }

    #[test]
    fn several_modifiers_with_plus_or_space_and_any_case() {
        let a = parse_bind("super+shift, t, untile").unwrap();
        let b = parse_bind("SUPER SHIFT, T, untile").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.mods, MOD_WIN | MOD_SHIFT);
    }

    #[test]
    fn exec_keeps_the_whole_command_even_with_commas() {
        let b = parse_bind("ALT, Return, exec, wt.exe -d C:\\a,b").unwrap();
        assert_eq!(b.action, Action::Exec("wt.exe -d C:\\a,b".into()));
        assert_eq!(b.vk, 0x0D);
    }

    #[test]
    fn named_keys() {
        assert_eq!(parse_bind("ALT, F1, tile").unwrap().vk, 0x70);
        assert_eq!(parse_bind("ALT, f12, tile").unwrap().vk, 0x7B);
        assert_eq!(parse_bind("ALT, Space, tile").unwrap().vk, 0x20);
        assert_eq!(parse_bind("ALT, left, tile").unwrap().vk, 0x25);
        assert_eq!(parse_bind("ALT, 5, tile").unwrap().vk, b'5' as u32);
    }

    #[test]
    fn a_bind_without_a_modifier_is_refused() {
        assert!(parse_bind(", Q, close").unwrap_err().contains("modifier"));
    }

    #[test]
    fn helpful_errors() {
        assert!(parse_bind("ALT, Q").unwrap_err().contains("action"));
        assert!(parse_bind("ALTT, Q, close").unwrap_err().contains("ALTT"));
        assert!(parse_bind("ALT, ???, close").unwrap_err().contains("unknown key"));
        assert!(parse_bind("ALT, Q, explode").unwrap_err().contains("explode"));
        assert!(parse_bind("ALT, Q, exec").unwrap_err().contains("exec"));
        assert!(parse_bind("ALT, Q, close, now").unwrap_err().contains("argument"));
        assert!(parse_bind("ALT, F13, tile").is_err());
    }
}
