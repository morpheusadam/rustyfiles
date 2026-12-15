//! What the top bar's system widgets read: the network (Wi-Fi name and signal, Ethernet), Bluetooth (on or off, the connected
//! devices) and the name of the program in front; and the small menu of the user button (lock, sign out, sleep, restart, shut down).
//!
//! The readings are taken by two worker threads of their own, started on the first [`want`] and working only for the widgets that
//! are switched on (`want` says which): the program in front twice a second (a cheap Win32 read), the network and Bluetooth every
//! 3 s (they use `sysstatus`, which blocks). The bar's once-a-second tick only copies [`snapshot`], so its UI thread never waits.
//!
//! Nothing here changes a setting. The one action is [`show_user_menu`], and only the user's click on a menu item runs a power
//! call (restart and shut down need a second click on the same item first).

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::dock::power::{self, Action};

/// What the machine is connected through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Net {
    #[default]
    None,
    Ethernet,
    Wifi,
}

/// The widgets whose readings are wanted (bits of the mask given to [`want`]).
pub const WIFI: u32 = 1;
pub const BLUETOOTH: u32 = 2;
pub const APP: u32 = 4;

/// Everything the bar's system widgets show.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Snapshot {
    pub net: Net,
    /// The Wi-Fi network's name (empty off Wi-Fi).
    pub ssid: String,
    /// The Wi-Fi signal, 0 to 100.
    pub signal: u8,
    /// `None`: this machine has no Bluetooth radio; `Some(on)` otherwise.
    pub bt: Option<bool>,
    /// The connected Bluetooth devices' names.
    pub bt_devices: Vec<String>,
    /// The program in front, short; empty when nothing fits (the desktop).
    pub app: String,
}

static WANTED: AtomicU32 = AtomicU32::new(0);
static STATE: OnceLock<Mutex<Snapshot>> = OnceLock::new();
static STARTED: std::sync::Once = std::sync::Once::new();

fn state() -> &'static Mutex<Snapshot> {
    STATE.get_or_init(|| Mutex::new(Snapshot::default()))
}

fn update(f: impl FnOnce(&mut Snapshot)) {
    f(&mut state().lock().unwrap_or_else(|p| p.into_inner()));
}

/// The latest readings (a copy; never waits for Windows).
pub fn snapshot() -> Snapshot {
    state().lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// Says which readings are wanted (a mask of [`WIFI`], [`BLUETOOTH`], [`APP`]); the worker threads start with the first non-empty
/// mask and idle while it is 0.
pub fn want(mask: u32) {
    WANTED.store(mask, Ordering::Relaxed);
    if mask != 0 {
        STARTED.call_once(|| {
            let _ = std::thread::Builder::new().name("topbar-sys-app".into()).spawn(app_loop);
            let _ = std::thread::Builder::new().name("topbar-sys-net".into()).spawn(net_loop);
        });
    }
}

// ------------------------------------------------------------------ the network and Bluetooth

fn net_loop() {
    loop {
        let mask = WANTED.load(Ordering::Relaxed);
        if mask & WIFI != 0 {
            let link = crate::sysstatus::network::read_once().link;
            let (net, ssid, signal) = match link {
                crate::sysstatus::network::Link::Disconnected => (Net::None, String::new(), 0),
                crate::sysstatus::network::Link::WiFi { name, bars } => {
                    // (the exact percentage from Native Wifi; five bars of the network API when it does not answer)
                    let signal = wifi_quality().map(|(_, q)| q).unwrap_or(bars.min(5) * 20);
                    (Net::Wifi, name, signal)
                }
                _ => (Net::Ethernet, String::new(), 0),
            };
            update(|s| {
                s.net = net;
                s.ssid = ssid;
                s.signal = signal;
            });
        }
        if mask & BLUETOOTH != 0 {
            let b = crate::sysstatus::bluetooth::read_once();
            let on = crate::sysstatus::radio::Power::On == b.power;
            update(|s| {
                s.bt = b.available.then_some(on);
                s.bt_devices = if on { b.connected } else { Vec::new() };
            });
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

/// The connected Wi-Fi network's name and signal quality (0 to 100) from Native Wifi.
fn wifi_quality() -> Option<(String, u8)> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::NetworkManagement::WiFi::{
        WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
        wlan_interface_state_connected, wlan_intf_opcode_current_connection,
    };
    let (mut version, mut handle) = (0u32, HANDLE::default());
    if unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) } != 0 {
        return None;
    }
    let mut found = None;
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    if unsafe { WlanEnumInterfaces(handle, None, &mut list) } == 0 && !list.is_null() {
        // SAFETY: Windows wrote `dwNumberOfItems` entries after the header; the block is ours until it is freed below
        let items: &[WLAN_INTERFACE_INFO] = unsafe { std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), (*list).dwNumberOfItems as usize) };
        for item in items.iter().filter(|i| i.isState == wlan_interface_state_connected) {
            let (mut size, mut data): (u32, *mut c_void) = (0, std::ptr::null_mut());
            let code = unsafe { WlanQueryInterface(handle, &item.InterfaceGuid, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None) };
            if code == 0 && !data.is_null() {
                // SAFETY: for this opcode Windows hands back one WLAN_CONNECTION_ATTRIBUTES, ours until it is freed below
                let (ssid, quality) = unsafe {
                    let a = &(*(data as *const WLAN_CONNECTION_ATTRIBUTES)).wlanAssociationAttributes;
                    let n = (a.dot11Ssid.uSSIDLength as usize).min(32);
                    (String::from_utf8_lossy(&a.dot11Ssid.ucSSID[..n]).into_owned(), a.wlanSignalQuality.min(100) as u8)
                };
                unsafe { WlanFreeMemory(data as *const c_void) };
                found = Some((ssid, quality));
                break;
            }
        }
        unsafe { WlanFreeMemory(list as *const c_void) };
    }
    unsafe { WlanCloseHandle(handle, None) };
    found
}

// ------------------------------------------------------------------ the program in front

fn app_loop() {
    let me = std::env::current_exe().ok();
    let mut names: std::collections::HashMap<PathBuf, String> = std::collections::HashMap::new();
    loop {
        if WANTED.load(Ordering::Relaxed) & APP != 0 {
            if let Some(name) = foreground_app(me.as_deref(), &mut names) {
                update(|s| {
                    if s.app != name {
                        s.app = name;
                    }
                });
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// At most `max` characters, with an ellipsis where it was cut.
pub fn short(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{}\u{2026}", cut.trim_end())
}

/// The name shown for a program: the description its file declares, else the file's name without `.exe`.
fn name_of_exe(path: &Path, cache: &mut std::collections::HashMap<PathBuf, String>) -> String {
    if let Some(n) = cache.get(path) {
        return n.clone();
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = crate::pe::info(path).and_then(|i| i.description).filter(|d| !d.trim().is_empty()).unwrap_or(stem);
    if cache.len() > 200 {
        cache.clear();
    }
    cache.insert(path.to_path_buf(), name.clone());
    name
}

/// Whether a window of this program is the bar, the dock or one of their popups (borderless pop-ups, tool windows) rather than the
/// file manager, which is an ordinary captioned window.
fn is_own_chrome(style: u32, ex_style: u32) -> bool {
    const WS_CAPTION: u32 = 0x00C0_0000;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    ex_style & WS_EX_TOOLWINDOW != 0 || style & WS_CAPTION != WS_CAPTION
}

/// The name of the program with the keyboard focus. `None`: keep what was shown (the window is the bar, the dock or a popup of theirs, or
/// Windows is between two windows); `Some("")`: the desktop or the taskbar, nothing to show.
fn foreground_app(me: Option<&Path>, cache: &mut std::collections::HashMap<PathBuf, String>) -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut class) }.max(0) as usize;
    let class = String::from_utf16_lossy(&class[..n.min(class.len())]);
    if matches!(class.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW" | "NotifyIconOverflowWindow") {
        return Some(String::new());
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    let exe = crate::switcher::source::exe_of(pid)?;
    // the bar, the dock, their popups and the file manager are all this one program: only the first three are skipped, the file
    // manager is an ordinary window and shows as "Rufy"
    if me.is_some_and(|m| m.to_string_lossy().eq_ignore_ascii_case(&exe.to_string_lossy())) {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_EXSTYLE, GWL_STYLE};
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
        let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        return if is_own_chrome(style, ex_style) { None } else { Some(String::from("Rufy")) };
    }
    let file = exe.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = if file == "applicationframehost.exe" {
        // a Store program is drawn by this host: its window's title is the best name
        let mut title = [0u16; 128];
        let n = unsafe { GetWindowTextW(hwnd, &mut title) }.max(0) as usize;
        let t = String::from_utf16_lossy(&title[..n.min(title.len())]);
        if t.trim().is_empty() { name_of_exe(&exe, cache) } else { t }
    } else {
        name_of_exe(&exe, cache)
    };
    Some(short(&name, 30))
}

// ------------------------------------------------------------------ the user menu

/// The words of the user menu (the interface's own language), and what is added to Restart or Shut down on the question.
#[derive(Clone, Debug)]
pub struct MenuLabels {
    pub lock: String,
    pub sign_out: String,
    pub sleep: String,
    pub restart: String,
    pub shutdown: String,
    /// "click again to confirm": shown after the name of Restart or Shut down once it has been chosen.
    pub confirm: String,
}

/// What a choice in the menu leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuStep {
    /// Make the call.
    Run(Action),
    /// Show the menu again with this item asking for its second click.
    Ask(Action),
    /// The menu was dismissed.
    Stop,
}

/// The decision after the menu closed: `chosen` is the item clicked (none: dismissed), `asked` the item that was asking for its
/// confirmation (if any), `shown_ms` how long that menu was open. A second click on the asking item counts only after the grace
/// time (`power::yes_counts`), so a double click on Restart cannot answer a question nobody has read.
pub fn menu_step(chosen: Option<Action>, asked: Option<Action>, shown_ms: u64) -> MenuStep {
    match chosen {
        None => MenuStep::Stop,
        Some(a) if !a.needs_confirmation() => MenuStep::Run(a),
        Some(a) if asked == Some(a) && power::yes_counts(shown_ms) => MenuStep::Run(a),
        Some(a) => MenuStep::Ask(a),
    }
}

static MENU_OPEN: AtomicBool = AtomicBool::new(false);

/// Opens the user menu at the pointer (on a thread of its own, so the caller's UI is not held by the menu's message loop) and runs
/// the chosen action. Does nothing when the menu is already open.
pub fn show_user_menu(labels: MenuLabels) {
    if MENU_OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new().name("topbar-user-menu".into()).spawn(move || {
        run_user_menu(&labels);
        MENU_OPEN.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        MENU_OPEN.store(false, Ordering::SeqCst);
    }
}

const ITEMS: [Action; 5] = [Action::Lock, Action::SignOut, Action::Sleep, Action::Restart, Action::Shutdown];

fn run_user_menu(labels: &MenuLabels) {
    use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow, GetCursorPos, MF_SEPARATOR, MF_STRING, PostMessageW, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        TrackPopupMenuEx, WM_NULL, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::{PCWSTR, w};
    // an invisible window of this thread owns the menu: the bar's window belongs to the UI thread, whose loop the menu must not share
    let Ok(owner) = (unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None) }) else {
        return;
    };
    let mut asked: Option<Action> = None;
    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    let step = loop {
        let label = |a: Action| -> String {
            let base = match a {
                Action::Lock => &labels.lock,
                Action::SignOut => &labels.sign_out,
                Action::Sleep => &labels.sleep,
                Action::Restart => &labels.restart,
                _ => &labels.shutdown,
            };
            if asked == Some(a) { format!("{base} ({})", labels.confirm) } else { base.clone() }
        };
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else { break MenuStep::Stop };
        for (i, a) in ITEMS.iter().enumerate() {
            if *a == Action::Restart {
                let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
            }
            let text = crate::wide::wide(label(*a));
            let _ = unsafe { AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(text.as_ptr())) };
        }
        let shown = Instant::now();
        let id = unsafe {
            let _ = SetForegroundWindow(owner);
            crate::menu_theme::apply();
            let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, pt.x, pt.y, owner, None);
            let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            cmd.0 as usize
        };
        let chosen = id.checked_sub(1).and_then(|i| ITEMS.get(i)).copied();
        match menu_step(chosen, asked, shown.elapsed().as_millis() as u64) {
            MenuStep::Ask(a) => asked = Some(a),
            done => break done,
        }
    };
    let _ = unsafe { DestroyWindow(owner) };
    if let MenuStep::Run(a) = step {
        if let Err(e) = power::perform(a) {
            log::warn!("topbar user menu: {a:?} failed: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_are_cut_with_an_ellipsis() {
        assert_eq!(short("Notepad", 30), "Notepad");
        let long = "A".repeat(40);
        let cut = short(&long, 30);
        assert_eq!(cut.chars().count(), 30);
        assert!(cut.ends_with('\u{2026}'));
    }

    #[test]
    fn own_popups_are_skipped_but_the_file_manager_is_not() {
        assert!(is_own_chrome(0x8000_0000, 0x0000_0080), "a tool window");
        assert!(is_own_chrome(0x9000_0000, 0), "a borderless pop-up");
        assert!(!is_own_chrome(0x14CF_0000, 0), "an overlapped window with a caption");
    }

    #[test]
    fn restart_and_shutdown_need_a_second_click_after_the_grace() {
        assert_eq!(menu_step(None, None, 0), MenuStep::Stop);
        assert_eq!(menu_step(Some(Action::Lock), None, 0), MenuStep::Run(Action::Lock));
        assert_eq!(menu_step(Some(Action::Restart), None, 5000), MenuStep::Ask(Action::Restart));
        assert_eq!(menu_step(Some(Action::Restart), Some(Action::Restart), 100), MenuStep::Ask(Action::Restart));
        assert_eq!(menu_step(Some(Action::Restart), Some(Action::Restart), 5000), MenuStep::Run(Action::Restart));
        assert_eq!(menu_step(Some(Action::Shutdown), Some(Action::Restart), 5000), MenuStep::Ask(Action::Shutdown));
    }
}
