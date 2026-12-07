//! hypridle.conf parser — idle-daemon configuration.
//!
//! Format (brace blocks, `key = value`, `#` comments):
//!
//! ```text
//! general {
//!     lock_cmd = pidof hyprlock || hyprlock
//!     suspend_cmd = systemctl suspend
//!     before_sleep_cmd = ...
//!     after_sleep_cmd = ...
//! }
//!
//! listener {
//!     timeout = 300
//!     on-timeout = loginctl lock-session
//!     on-resume = hyprctl dispatch dpms on
//! }
//! ```
//!
//! `listener` may appear multiple times; each is an idle rule. There is also
//! `listener_v2` with `timeout`/`on-timeout`/`on-resume`/`inhibit_timeout`.

/// Errors parsing or validating hypridle.conf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdleError {
    /// Unbalanced `{`/`}` or missing block header
    BadBlock(String),
    /// `key = value` line malformed
    BadLine(String),
    /// listener without timeout or any on-* action
    BadListener(String),
    /// Non-numeric timeout
    BadTimeout(String),
    /// general key not recognized
    BadGeneralKey(String),
}

impl std::fmt::Display for IdleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadBlock(m) => write!(f, "bad block: {m}"),
            Self::BadLine(m) => write!(f, "bad line: {m}"),
            Self::BadListener(m) => write!(f, "bad listener: {m}"),
            Self::BadTimeout(m) => write!(f, "bad timeout: {m}"),
            Self::BadGeneralKey(m) => write!(f, "unknown general key: {m}"),
        }
    }
}

impl std::error::Error for IdleError {}

/// `general { }` settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct General {
    pub lock_cmd: Option<String>,
    pub suspend_cmd: Option<String>,
    pub before_sleep_cmd: Option<String>,
    pub after_sleep_cmd: Option<String>,
    /// inhibit_sleep = true/false
    pub inhibit_sleep: Option<bool>,
    /// ignore_dbus_inhibit = true/false
    pub ignore_dbus_inhibit: Option<bool>,
}

/// One idle listener rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Listener {
    /// Idle seconds before firing; None = immediate.
    pub timeout: Option<u64>,
    /// on-timeout command (fires when idle time reached).
    pub on_timeout: Option<String>,
    /// on-resume command (fires when user returns).
    pub on_resume: Option<String>,
    /// listener_v2: inhibit_timeout (seconds an inhibitor may delay).
    pub inhibit_timeout: Option<u64>,
    /// True for `listener_v2` blocks.
    pub v2: bool,
}

/// Parsed hypridle.conf.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HypridleConfig {
    pub general: General,
    pub listeners: Vec<Listener>,
}

fn strip_comment(line: &str) -> &str {
    // hypridle.conf has no quoted strings needing '#' inside values in
    // practice, but be safe: only strip when '#' starts the line or follows
    // whitespace.
    match line.find('#') {
        Some(i) if i == 0 || line.as_bytes()[i - 1].is_ascii_whitespace() => &line[..i],
        _ => line,
    }
}

fn bool_val(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

fn parse_bool_key(map: &[(String, String)], key: &str) -> Result<Option<bool>, IdleError> {
    match map.iter().find(|(k, _)| k == key) {
        Some((_, v)) => bool_val(v)
            .map(Some)
            .ok_or_else(|| IdleError::BadLine(format!("{key}: '{v}' not boolean"))),
        None => Ok(None),
    }
}

fn parse_u64_key(map: &[(String, String)], key: &str) -> Result<Option<u64>, IdleError> {
    match map.iter().find(|(k, _)| k == key) {
        Some((_, v)) => v
            .trim()
            .parse::<u64>()
            .map(Some)
            .map_err(|_| IdleError::BadTimeout(format!("{key}: '{}'", v.trim()))),
        None => Ok(None),
    }
}

fn str_key<'a>(map: &'a [(String, String)], key: &str) -> Option<&'a str> {
    map.iter().find(|(k, _)| k == key).map(|(_, v)| v.trim())
}

/// Parse hypridle.conf text.
pub fn parse(text: &str) -> Result<HypridleConfig, IdleError> {
    let mut cfg = HypridleConfig::default();
    // Stack of open blocks: (name, collected kvs)
    let mut stack: Vec<(String, Vec<(String, String)>)> = Vec::new();

    for (lineno, raw) in text.lines().enumerate() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(header) = line.strip_suffix('{') {
            let name = header.trim().to_string();
            if !matches!(name.as_str(), "general" | "listener" | "listener_v2") {
                return Err(IdleError::BadBlock(format!(
                    "line {}: unknown block '{name}'",
                    lineno + 1
                )));
            }
            stack.push((name, Vec::new()));
            continue;
        }
        if line == "}" {
            let Some((name, kvs)) = stack.pop() else {
                return Err(IdleError::BadBlock(format!(
                    "line {}: unmatched '}}'",
                    lineno + 1
                )));
            };
            match name.as_str() {
                "general" => {
                    for (k, _) in &kvs {
                        if !matches!(
                            k.as_str(),
                            "lock_cmd"
                                | "suspend_cmd"
                                | "before_sleep_cmd"
                                | "after_sleep_cmd"
                                | "inhibit_sleep"
                                | "ignore_dbus_inhibit"
                        ) {
                            return Err(IdleError::BadGeneralKey(k.clone()));
                        }
                    }
                    cfg.general = General {
                        lock_cmd: str_key(&kvs, "lock_cmd").map(str::to_string),
                        suspend_cmd: str_key(&kvs, "suspend_cmd").map(str::to_string),
                        before_sleep_cmd: str_key(&kvs, "before_sleep_cmd").map(str::to_string),
                        after_sleep_cmd: str_key(&kvs, "after_sleep_cmd").map(str::to_string),
                        inhibit_sleep: parse_bool_key(&kvs, "inhibit_sleep")?,
                        ignore_dbus_inhibit: parse_bool_key(&kvs, "ignore_dbus_inhibit")?,
                    };
                }
                "listener" | "listener_v2" => {
                    let v2 = name == "listener_v2";
                    let timeout = parse_u64_key(&kvs, "timeout")?;
                    let on_timeout = str_key(&kvs, "on-timeout").map(str::to_string);
                    let on_resume = str_key(&kvs, "on-resume").map(str::to_string);
                    let inhibit_timeout = parse_u64_key(&kvs, "inhibit_timeout")?;
                    if on_timeout.is_none() && on_resume.is_none() {
                        return Err(IdleError::BadListener(format!(
                            "line {}: listener has no on-timeout/on-resume",
                            lineno + 1
                        )));
                    }
                    cfg.listeners.push(Listener {
                        timeout,
                        on_timeout,
                        on_resume,
                        inhibit_timeout,
                        v2,
                    });
                }
                other => {
                    return Err(IdleError::BadBlock(format!(
                        "line {}: unknown block '{other}'",
                        lineno + 1
                    )))
                }
            }
            continue;
        }
        // key = value inside a block
        let Some((k, v)) = line.split_once('=') else {
            return Err(IdleError::BadLine(format!("line {}: '{line}'", lineno + 1)));
        };
        let Some(top) = stack.last_mut() else {
            return Err(IdleError::BadLine(format!(
                "line {}: key outside block",
                lineno + 1
            )));
        };
        top.1.push((k.trim().to_string(), v.trim().to_string()));
    }
    if !stack.is_empty() {
        return Err(IdleError::BadBlock(format!(
            "unclosed block '{}'",
            stack.last().unwrap().0
        )));
    }
    Ok(cfg)
}

/// Validate a parsed config (semantic checks beyond syntax).
pub fn validate(cfg: &HypridleConfig) -> Result<(), IdleError> {
    for l in &cfg.listeners {
        if l.timeout.is_none() && l.on_timeout.is_some() {
            // hypridle allows timeout-less listeners (fire immediately); ok
        }
        if l.inhibit_timeout.is_some() && !l.v2 {
            return Err(IdleError::BadListener(
                "inhibit_timeout requires listener_v2".into(),
            ));
        }
    }
    Ok(())
}

/// Render config back to hypridle.conf text.
pub fn render(cfg: &HypridleConfig) -> String {
    let mut out = String::new();
    let g = &cfg.general;
    let mut gkvs: Vec<(&str, String)> = Vec::new();
    if let Some(v) = &g.lock_cmd {
        gkvs.push(("lock_cmd", v.clone()));
    }
    if let Some(v) = &g.suspend_cmd {
        gkvs.push(("suspend_cmd", v.clone()));
    }
    if let Some(v) = &g.before_sleep_cmd {
        gkvs.push(("before_sleep_cmd", v.clone()));
    }
    if let Some(v) = &g.after_sleep_cmd {
        gkvs.push(("after_sleep_cmd", v.clone()));
    }
    if let Some(v) = g.inhibit_sleep {
        gkvs.push(("inhibit_sleep", v.to_string()));
    }
    if let Some(v) = g.ignore_dbus_inhibit {
        gkvs.push(("ignore_dbus_inhibit", v.to_string()));
    }
    if !gkvs.is_empty() {
        out.push_str("general {\n");
        for (k, v) in gkvs {
            out.push_str(&format!("    {k} = {v}\n"));
        }
        out.push_str("}\n\n");
    }
    for l in &cfg.listeners {
        out.push_str(if l.v2 {
            "listener_v2 {\n"
        } else {
            "listener {\n"
        });
        if let Some(t) = l.timeout {
            out.push_str(&format!("    timeout = {t}\n"));
        }
        if let Some(c) = &l.on_timeout {
            out.push_str(&format!("    on-timeout = {c}\n"));
        }
        if let Some(c) = &l.on_resume {
            out.push_str(&format!("    on-resume = {c}\n"));
        }
        if let Some(t) = l.inhibit_timeout {
            out.push_str(&format!("    inhibit_timeout = {t}\n"));
        }
        out.push_str("}\n\n");
    }
    out
}

/// Read and parse a hypridle.conf file.
pub fn load(path: &std::path::Path) -> Result<HypridleConfig, IdleError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| IdleError::BadLine(format!("{}: {e}", path.display())))?;
    let cfg = parse(&text)?;
    validate(&cfg)?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
# hypridle config
general {
    lock_cmd = pidof hyprlock || hyprlock
    suspend_cmd = systemctl suspend
    before_sleep_cmd = echo sleep
    inhibit_sleep = false
}

listener {
    timeout = 300
    on-timeout = loginctl lock-session
    on-resume = hyprctl dispatch dpms on
}

listener_v2 {
    timeout = 30
    on-timeout = notify-send idle
    inhibit_timeout = 5
}
"#;

    #[test]
    fn parses_sample() {
        let cfg = parse(SAMPLE).unwrap();
        assert_eq!(
            cfg.general.lock_cmd.as_deref(),
            Some("pidof hyprlock || hyprlock")
        );
        assert_eq!(cfg.general.inhibit_sleep, Some(false));
        assert_eq!(cfg.listeners.len(), 2);
        assert_eq!(cfg.listeners[0].timeout, Some(300));
        assert_eq!(
            cfg.listeners[0].on_timeout.as_deref(),
            Some("loginctl lock-session")
        );
        assert!(cfg.listeners[1].v2);
        assert_eq!(cfg.listeners[1].inhibit_timeout, Some(5));
        validate(&cfg).unwrap();
    }

    #[test]
    fn render_roundtrip() {
        let cfg = parse(SAMPLE).unwrap();
        let text = render(&cfg);
        let cfg2 = parse(&text).unwrap();
        assert_eq!(cfg, cfg2);
    }

    #[test]
    fn rejects_bad_block() {
        assert!(parse("foo {\n}\n").is_err());
        assert!(parse("listener {\n timeout = 5\n}\n").is_err()); // no on-*
        assert!(parse("listener {\n timeout = x\n on-timeout = y\n}\n").is_err());
        assert!(parse("general {\n bogus = 1\n}\n").is_err());
        let bad_v1 = parse("listener {\n timeout = 5\n inhibit_timeout = 2\n on-timeout = y\n}\n")
            .expect("v1 inhibit_timeout is a validate() error, not parse()");
        assert!(validate(&bad_v1).is_err());
    }

    #[test]
    fn comments_and_blanks() {
        let cfg = parse("# hi\n\ngeneral {\n # inner\n lock_cmd = x # trail\n}\n").unwrap();
        assert_eq!(cfg.general.lock_cmd.as_deref(), Some("x"));
    }
}
