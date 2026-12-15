//! Small helpers the tiles share.

use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, SW_SHOWNORMAL, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows::core::{PCWSTR, w};

use crate::wide::wide;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A PowerShell command with no window (the WMI and speech parts are the shortest in PowerShell, and WMI / System.Speech are not
/// among the workspace's `windows` features).
pub(crate) fn powershell_command(script: &str) -> Command {
    let mut c = Command::new("powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]).creation_flags(CREATE_NO_WINDOW);
    c
}

/// Runs a PowerShell script to the end and returns its standard output.
pub(crate) fn powershell(script: &str) -> anyhow::Result<String> {
    let out = powershell_command(script).stdin(Stdio::null()).stderr(Stdio::null()).output()?;
    anyhow::ensure!(out.status.success(), "powershell failed");
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Starts a PowerShell script that reads its text from standard input.
pub(crate) fn powershell_with_stdin(script: &str) -> std::io::Result<Child> {
    powershell_command(script).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

/// `ShellExecute` "open" of an address, a `scheme:` or an exe, with optional arguments.
pub(crate) fn shell_open(target: &str, args: Option<&str>) -> anyhow::Result<()> {
    let t = wide(target);
    let a = args.map(wide);
    let r = unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(t.as_ptr()), a.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr())), PCWSTR::null(), SW_SHOWNORMAL)
    };
    // (a value above 32 is success)
    anyhow::ensure!(r.0 as isize > 32, "could not open {target}");
    Ok(())
}

/// A hidden message-only window: the clipboard needs an owner window for `EmptyClipboard` + `SetClipboardData`.
pub(crate) struct Owner(pub HWND);

impl Owner {
    pub fn new() -> anyhow::Result<Owner> {
        let h = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None)? };
        Ok(Owner(h))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
