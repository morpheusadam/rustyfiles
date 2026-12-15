//! `%APPDATA%\rustyfiles\topbar.json`: the launcher buttons on the left of the top bar and the date style.
//!
//! ```json
//! {"persian_date": true,
//!  "left": [{"label": "Screenshot", "glyph": "\uE722", "cmd": "wscript.exe", "args": ["C:\\Scripts\\Screenshot\\shot.vbs"]}]}
//! ```
//!
//! A missing or broken file means no buttons and the Gregorian date; the bar never fails because of it.

use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Button {
    pub label: String,
    pub glyph: String,
    pub cmd: String,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    pub left: Vec<Button>,
    pub persian_date: bool,
}

pub fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("rustyfiles").join("topbar.json"))
}

/// When the file last changed (None: no file); the bar reads the file again when this differs.
pub fn stamp() -> Option<SystemTime> {
    std::fs::metadata(path()?).ok()?.modified().ok()
}

pub fn load() -> Config {
    let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) else { return Config::default() };
    parse(&text)
}

pub fn parse(text: &str) -> Config {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')) else { return Config::default() };
    let text_of = |b: &serde_json::Value, k: &str| b.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let left = v
        .get("left")
        .and_then(|l| l.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|b| {
                    let cmd = text_of(b, "cmd");
                    if cmd.is_empty() {
                        return None;
                    }
                    let args = b.get("args").and_then(|x| x.as_array()).map(|x| x.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default();
                    Some(Button { label: text_of(b, "label"), glyph: text_of(b, "glyph"), cmd, args })
                })
                .collect()
        })
        .unwrap_or_default();
    Config { left, persian_date: v.get("persian_date").and_then(|x| x.as_bool()).unwrap_or(false) }
}

/// The buttons written in Settings, in one line: `label|glyph|command|arguments`, buttons separated by `;`. The glyph is a character
/// or `\uE722`; arguments are split at spaces (double quotes keep a path with spaces together). A button without a command is skipped.
pub fn parse_launchers(text: &str) -> Vec<Button> {
    text.split(';')
        .filter_map(|item| {
            let mut f = item.splitn(4, '|').map(str::trim);
            let (label, glyph, cmd, args) = (f.next()?, f.next().unwrap_or(""), f.next().unwrap_or(""), f.next().unwrap_or(""));
            if cmd.is_empty() {
                return None;
            }
            Some(Button { label: label.to_string(), glyph: glyph_of(glyph), cmd: cmd.to_string(), args: split_args(args) })
        })
        .collect()
}

/// `\uE722` or `U+E722` to the character; anything else as it is.
fn glyph_of(text: &str) -> String {
    let hex = text.strip_prefix("\\u").or_else(|| text.strip_prefix("U+")).unwrap_or("");
    match u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) {
        Some(c) if !hex.is_empty() => c.to_string(),
        _ => text.to_string(),
    }
}

fn split_args(text: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

/// Starts a program with no console window; a failure is only logged.
pub fn launch(cmd: &str, args: &[String]) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let r = std::process::Command::new(cmd)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn();
    if let Err(e) = r {
        log::warn!("topbar: cannot start {cmd}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_file_gives_an_empty_config() {
        assert_eq!(parse("not json"), Config::default());
        assert_eq!(parse("{}"), Config::default());
    }

    #[test]
    fn the_one_line_list_is_read() {
        let v = parse_launchers(r#"Shot|\uE722|wscript.exe|"C:\a b\s.vbs" -x; no command|x|; Plain||notepad.exe"#);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].glyph, "\u{e722}");
        assert_eq!(v[0].args, vec!["C:\\a b\\s.vbs".to_string(), "-x".to_string()]);
        assert_eq!(v[1].label, "Plain");
        assert!(parse_launchers("").is_empty());
    }

    #[test]
    fn buttons_and_the_date_style_are_read() {
        let c = parse(r#"{"persian_date":true,"left":[{"label":"Shot","glyph":"\uE722","cmd":"wscript.exe","args":["a.vbs"]},{"label":"no cmd"}]}"#);
        assert!(c.persian_date);
        assert_eq!(c.left.len(), 1);
        assert_eq!(c.left[0].args, vec!["a.vbs".to_string()]);
    }
}
