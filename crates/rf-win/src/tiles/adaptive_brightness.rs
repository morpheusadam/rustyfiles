//! Windows' adaptive (auto) brightness through `powercfg`: the ADAPTBRIGHT setting of the current power scheme, plugged in and on
//! battery. Blocks for a moment; call it off the UI thread. Nothing here runs unless the Control Center asks.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ADAPTBRIGHT: &str = "fbd9aa66-9553-4097-ba44-ed6e9d65eab8";

fn powercfg(args: &[&str]) -> Option<String> {
    let out = Command::new("powercfg.exe").args(args).creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether the machine has an ambient light sensor (without one the setting does nothing).
fn has_light_sensor() -> bool {
    let script = "(Get-PnpDevice -Class Sensor -PresentOnly -ErrorAction SilentlyContinue | Where-Object { $_.FriendlyName -match 'light' } | Measure-Object).Count";
    super::util::powershell(script).ok().and_then(|s| s.trim().parse::<u32>().ok()).is_some_and(|n| n > 0)
}

/// `Some(on)`, or `None` when there is no light sensor or the setting is not there (then the toggle is greyed).
pub fn read() -> Option<bool> {
    if !has_light_sensor() {
        return None;
    }
    let text = powercfg(&["/query", "SCHEME_CURRENT", "SUB_VIDEO", ADAPTBRIGHT])?;
    // The labels are translated; the two last hex values are always the AC and DC indexes.
    let vals: Vec<u32> = text
        .split_whitespace()
        .filter_map(|w| w.strip_prefix("0x"))
        .filter_map(|h| u32::from_str_radix(h, 16).ok())
        .collect();
    match vals.as_slice() {
        &[.., ac, dc] => Some(ac != 0 || dc != 0),
        _ => None,
    }
}

pub fn set(on: bool) -> anyhow::Result<()> {
    let v = if on { "1" } else { "0" };
    for flag in ["/setacvalueindex", "/setdcvalueindex"] {
        anyhow::ensure!(powercfg(&[flag, "SCHEME_CURRENT", "SUB_VIDEO", ADAPTBRIGHT, v]).is_some(), "powercfg {flag} failed");
    }
    anyhow::ensure!(powercfg(&["/setactive", "SCHEME_CURRENT"]).is_some(), "powercfg /setactive failed");
    Ok(())
}
