//! winuxd - the Winux background program.
//!
//!   winuxd                 run, using %APPDATA%\Winux\winux.conf  (Windows only)
//!   winuxd path\to.conf    run with a specific config file       (Windows only)
//!   winuxd --check [file]  just read the config and report problems (works everywhere)

use std::path::PathBuf;
use winux_engine::settings::EngineSettings;

fn default_config_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Winux")
        .join("winux.conf")
}

/// Read and validate a config file, printing every problem. None = not usable.
fn load(path: &PathBuf) -> Option<EngineSettings> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Cannot read {}: {e}", path.display());
            eprintln!("Tip: copy config/winux.example.conf there and edit it.");
            return None;
        }
    };
    let config = match winux_core::Config::parse(&text) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}: {e}", path.display());
            return None;
        }
    };
    match EngineSettings::from_config(&config) {
        Ok(s) => Some(s),
        Err(errors) => {
            eprintln!("{} has {} problem(s):", path.display(), errors.len());
            for e in errors {
                eprintln!("  - {e}");
            }
            None
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let check = args.first().map(|a| a == "--check").unwrap_or(false);
    let file_arg = if check { args.get(1) } else { args.first() };
    let path = file_arg.map(PathBuf::from).unwrap_or_else(default_config_path);

    let Some(settings) = load(&path) else { std::process::exit(2) };

    for n in &settings.notes {
        println!("note: {n}");
    }
    if check {
        println!("OK: {} - gap {}, {} bind(s)", path.display(), settings.gap, settings.binds.len());
        return;
    }

    #[cfg(windows)]
    winux_engine::win::run(settings);
    #[cfg(not(windows))]
    {
        eprintln!("winuxd only runs on Windows. Use 'winuxd --check <file>' to validate a config here.");
        std::process::exit(1);
    }
}
