//! hypridle — SigmaOS idle daemon config tool.
//!
//! Usage:
//!   hypridle parse <file>     Parse and validate a hypridle.conf
//!   hypridle list <file>      Show listeners (timeout + actions)
//!   hypridle render <file>    Round-trip render the config
//!
//! Default file: $XDG_CONFIG_HOME/hypr/hypridle.conf or
//! ~/.config/hypr/hypridle.conf.

use sigmaos_hypridle::idle;
use std::path::PathBuf;
use std::process::ExitCode;

fn default_path() -> PathBuf {
    if let Ok(x) = std::env::var("XDG_CONFIG_HOME") {
        return PathBuf::from(x).join("hypr/hypridle.conf");
    }
    if let Ok(h) = std::env::var("HOME") {
        return PathBuf::from(h).join(".config/hypr/hypridle.conf");
    }
    PathBuf::from("hypridle.conf")
}

fn usage() -> ! {
    eprintln!("usage: hypridle parse|list|render [file]");
    std::process::exit(2);
}

fn load_arg(args: &[String]) -> PathBuf {
    args.get(2).map(PathBuf::from).unwrap_or_else(default_path)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { usage() };
    let path = load_arg(&args);

    match cmd.as_str() {
        "parse" => match idle::load(&path) {
            Ok(cfg) => {
                println!("ok: {} listener(s)", cfg.listeners.len());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("hypridle: {e}");
                ExitCode::FAILURE
            }
        },
        "list" => match idle::load(&path) {
            Ok(cfg) => {
                let g = &cfg.general;
                if g.lock_cmd.is_some() || g.suspend_cmd.is_some() {
                    println!("general:");
                    for (k, v) in [
                        ("lock_cmd", &g.lock_cmd),
                        ("suspend_cmd", &g.suspend_cmd),
                        ("before_sleep_cmd", &g.before_sleep_cmd),
                        ("after_sleep_cmd", &g.after_sleep_cmd),
                    ] {
                        if let Some(c) = v {
                            println!("  {k} = {c}");
                        }
                    }
                }
                for (i, l) in cfg.listeners.iter().enumerate() {
                    println!(
                        "listener {}{}: timeout={}s on-timeout={:?} on-resume={:?}",
                        i + 1,
                        if l.v2 { " (v2)" } else { "" },
                        l.timeout
                            .map(|t| t.to_string())
                            .unwrap_or_else(|| "-".into()),
                        l.on_timeout,
                        l.on_resume
                    );
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("hypridle: {e}");
                ExitCode::FAILURE
            }
        },
        "render" => match idle::load(&path) {
            Ok(cfg) => {
                print!("{}", idle::render(&cfg));
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("hypridle: {e}");
                ExitCode::FAILURE
            }
        },
        _ => usage(),
    }
}
