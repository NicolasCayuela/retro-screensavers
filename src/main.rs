#![windows_subsystem = "windows"]

use win_screensavers::{config, lock, runner, savers, settings::Settings, system};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};

const USAGE: &str = "Usage:
  --apply <name>|none [minutes]   choose a screensaver, 1 to 60 minutes
  --lock <hours>|none             show it on Win+L, 1 to 12 hours";

fn main() {
    // Windows may use the short file name, such as STARFI~1.SCR.
    let path = std::env::current_exe().map(|p| std::fs::canonicalize(&p).unwrap_or(p)).unwrap_or_default();
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(saver) = savers::find(&name) {
        return runner::main_entry(&savers::SAVERS[saver]);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    let done = match args[..] {
        ["--watch-lock"] => lock::watch().map_err(|e| e.message()),
        ["--apply", id] => choose(id, system::current_minutes()),
        ["--apply", id, minutes] => number(minutes, 60).and_then(|m| choose(id, m)),
        ["--lock", hours] if off(hours) => lock::enable(false).map_err(|e| e.message()),
        ["--lock", hours] => number(hours, 12).and_then(|h| {
            let mut s = Settings::load();
            s.set("lock_most", &h.to_string());
            s.save().map_err(|e| e.to_string())?;
            lock::enable(true).map_err(|e| e.message())
        }),
        ["--apply" | "--lock" | "--help" | "-h" | "/?", ..] => Err(USAGE.into()),
        _ => {
            config::show(None);
            Ok(())
        }
    };
    if let Err(e) = done {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn off(text: &str) -> bool {
    ["none", "off"].iter().any(|t| t.eq_ignore_ascii_case(text))
}

fn number(text: &str, max: u32) -> Result<u32, String> {
    text.parse().ok().filter(|n| (1..=max).contains(n)).ok_or(USAGE.into())
}

fn choose(id: &str, minutes: u32) -> Result<(), String> {
    let id = match savers::find(id) {
        Some(saver) => savers::SAVERS[saver].id,
        None if off(id) => "none",
        None => return Err(USAGE.into()),
    };
    system::apply(id, minutes).map_err(|e| e.message())
}
