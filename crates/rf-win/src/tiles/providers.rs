//! The apps the Control Center tiles open: how to tell one is installed, how to start it, and where to get it.
//!
//! Table format (`PROVIDERS`, a plain static: nothing runs or allocates until a function below is called):
//!   `id`          short key the tile uses ("camera", "telegram", ...)
//!   `name`        the name shown to the user
//!   `detect`      list of `Detect` checks; installed = ANY of them is true
//!       `ExePath(p)`               a file exists at `p` (`%ENV%` variables are expanded)
//!       `AppxFamily(f)`            a Store app: `%LOCALAPPDATA%\Packages\<f>` exists (f = `Name_PublisherId`)
//!       `RegistryUninstallName(n)` an "Uninstall" entry (HKLM, HKLM Wow6432Node, HKCU) whose DisplayName contains `n`
//!       `OnPath(f)`                the file `f` is in a folder of PATH
//!   `launch`      list of `Launch` tries, in order; the first that works wins
//!       `Uri(u)`                   a `scheme:` address, tried only when installed
//!       `Shell(a)`                 `shell:AppsFolder\<AUMID>` target, tried only when installed
//!       `Exe(paths, args)`         the first existing file of `paths` (env-expanded), started with `args`
//!       `Fallback(u)`              a web or settings address, always allowed (so the tile still does something)
//!   `install_url` where `install()` sends the user (https page or `ms-windows-store:` link)
//!   `winget_id`   the winget package id when there is one (for a later "install" action; not run here)

use std::path::{Path, PathBuf};

use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

use super::util::shell_open;

pub enum Detect {
    ExePath(&'static str),
    AppxFamily(&'static str),
    RegistryUninstallName(&'static str),
    OnPath(&'static str),
}

pub enum Launch {
    Uri(&'static str),
    Shell(&'static str),
    Exe(&'static [&'static str], Option<&'static str>),
    Fallback(&'static str),
}

pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub detect: &'static [Detect],
    pub launch: &'static [Launch],
    pub install_url: &'static str,
    pub winget_id: Option<&'static str>,
}

use Detect::*;
use Launch::*;

pub static PROVIDERS: &[Provider] = &[
    Provider {
        id: "camera",
        name: "Camera",
        detect: &[AppxFamily("Microsoft.WindowsCamera_8wekyb3d8bbwe")],
        launch: &[Uri("microsoft.windows.camera:")],
        install_url: "ms-windows-store://pdp/?productid=9WZDNCRFJBBG",
        winget_id: None,
    },
    Provider {
        id: "telegram",
        name: "Telegram",
        detect: &[
            ExePath("%APPDATA%\\Telegram Desktop\\Telegram.exe"),
            AppxFamily("TelegramMessengerLLP.TelegramDesktop_t4vj0pshhgkwm"),
            RegistryUninstallName("Telegram Desktop"),
        ],
        launch: &[Uri("tg:"), Exe(&["%APPDATA%\\Telegram Desktop\\Telegram.exe"], None)],
        install_url: "https://desktop.telegram.org/",
        winget_id: Some("Telegram.TelegramDesktop"),
    },
    Provider {
        id: "whatsapp",
        name: "WhatsApp",
        detect: &[AppxFamily("5319275A.WhatsAppDesktop_cv1g1gvanyjgm"), ExePath("%LOCALAPPDATA%\\WhatsApp\\WhatsApp.exe")],
        launch: &[Uri("whatsapp:"), Exe(&["%LOCALAPPDATA%\\WhatsApp\\WhatsApp.exe"], None)],
        install_url: "https://www.whatsapp.com/download",
        winget_id: Some("WhatsApp.WhatsApp"),
    },
    Provider {
        id: "v2rayn",
        name: "v2rayN",
        detect: &[
            ExePath("%ProgramFiles%\\v2rayN\\v2rayN.exe"),
            ExePath("%LOCALAPPDATA%\\Programs\\v2rayN\\v2rayN.exe"),
            ExePath("C:\\Tools\\v2rayN\\v2rayN.exe"),
            ExePath("C:\\v2rayN\\v2rayN.exe"),
            OnPath("v2rayN.exe"),
        ],
        launch: &[Exe(
            &[
                "%ProgramFiles%\\v2rayN\\v2rayN.exe",
                "%LOCALAPPDATA%\\Programs\\v2rayN\\v2rayN.exe",
                "C:\\Tools\\v2rayN\\v2rayN.exe",
                "C:\\v2rayN\\v2rayN.exe",
                "v2rayN.exe",
            ],
            None,
        )],
        install_url: "https://github.com/2dust/v2rayN/releases",
        winget_id: None,
    },
    Provider {
        id: "kdeconnect",
        name: "KDE Connect",
        detect: &[
            ExePath("%ProgramFiles%\\KDE Connect\\bin\\kdeconnect-app.exe"),
            ExePath("%LOCALAPPDATA%\\Programs\\KDE Connect\\bin\\kdeconnect-app.exe"),
            OnPath("kdeconnect-app.exe"),
            OnPath("kdeconnect-cli.exe"),
        ],
        launch: &[Exe(
            &[
                "%ProgramFiles%\\KDE Connect\\bin\\kdeconnect-app.exe",
                "%LOCALAPPDATA%\\Programs\\KDE Connect\\bin\\kdeconnect-app.exe",
                "kdeconnect-app.exe",
            ],
            None,
        )],
        install_url: "https://kdeconnect.kde.org/download.html",
        winget_id: Some("KDE.KDEConnect"),
    },
    Provider {
        id: "phonelink",
        name: "Phone Link",
        detect: &[AppxFamily("Microsoft.YourPhone_8wekyb3d8bbwe")],
        launch: &[Uri("ms-phone:")],
        install_url: "ms-windows-store://pdp/?productid=9NMPJ99VJBWV",
        winget_id: None,
    },
    Provider {
        id: "quickshare",
        name: "Quick Share",
        detect: &[
            ExePath("%ProgramFiles%\\Google\\QuickShare\\GoogleQuickShare.exe"),
            ExePath("%ProgramFiles%\\Google\\Nearby Share\\nearby_share.exe"),
            RegistryUninstallName("Quick Share"),
        ],
        launch: &[
            Exe(&["%ProgramFiles%\\Google\\QuickShare\\GoogleQuickShare.exe", "%ProgramFiles%\\Google\\Nearby Share\\nearby_share.exe"], None),
            Fallback("ms-settings:crossdevice"),
        ],
        install_url: "https://www.android.com/better-together/quick-share-app/",
        winget_id: None,
    },
    Provider {
        id: "wallet",
        name: "Wallet",
        detect: &[
            ExePath("%ProgramFiles(x86)%\\Microsoft\\Edge\\Application\\msedge.exe"),
            ExePath("%ProgramFiles%\\Microsoft\\Edge\\Application\\msedge.exe"),
            AppxFamily("Microsoft.Wallet_8wekyb3d8bbwe"),
        ],
        launch: &[
            Exe(&["%ProgramFiles(x86)%\\Microsoft\\Edge\\Application\\msedge.exe", "%ProgramFiles%\\Microsoft\\Edge\\Application\\msedge.exe"], Some("edge://wallet")),
            Fallback("https://wallet.microsoft.com"),
        ],
        install_url: "https://www.microsoft.com/edge",
        winget_id: Some("Microsoft.Edge"),
    },
    Provider {
        id: "scan",
        name: "Windows Scan",
        detect: &[AppxFamily("Microsoft.WindowsScan_8wekyb3d8bbwe")],
        launch: &[Shell("Microsoft.WindowsScan_8wekyb3d8bbwe!App")],
        install_url: "ms-windows-store://pdp/?productid=9WZDNCRFJ3PV",
        winget_id: None,
    },
    Provider {
        id: "legion",
        name: "Legion Toolkit",
        detect: &[
            ExePath("%LOCALAPPDATA%\\Programs\\LenovoLegionToolkit\\Lenovo Legion Toolkit.exe"),
            RegistryUninstallName("Lenovo Legion Toolkit"),
            AppxFamily("E046963F.LenovoCompanion_k1h2ywk1493x8"),
        ],
        launch: &[
            Exe(&["%LOCALAPPDATA%\\Programs\\LenovoLegionToolkit\\Lenovo Legion Toolkit.exe"], None),
            Shell("E046963F.LenovoCompanion_k1h2ywk1493x8!App"),
        ],
        install_url: "https://github.com/BartoszCichecki/LenovoLegionToolkit/releases",
        winget_id: Some("BartoszCichecki.LenovoLegionToolkit"),
    },
    Provider {
        id: "chatgpt",
        name: "ChatGPT",
        detect: &[AppxFamily("OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0"), RegistryUninstallName("ChatGPT")],
        launch: &[Shell("OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0!App"), Fallback("https://chatgpt.com")],
        install_url: "https://chatgpt.com/download",
        winget_id: Some("OpenAI.ChatGPT"),
    },
    Provider {
        id: "deepseek",
        name: "DeepSeek",
        detect: &[ExePath("%LOCALAPPDATA%\\Programs\\DeepSeek\\DeepSeek.exe"), RegistryUninstallName("DeepSeek")],
        launch: &[Exe(&["%LOCALAPPDATA%\\Programs\\DeepSeek\\DeepSeek.exe"], None), Fallback("https://chat.deepseek.com")],
        install_url: "https://chat.deepseek.com",
        winget_id: None,
    },
];

pub fn all() -> &'static [Provider] {
    PROVIDERS
}

pub fn find(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

/// Replaces `%NAME%` with the value `lookup` gives. An unknown name makes the whole text `None` (a path with a hole is useless).
pub fn expand_env(s: &str, lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let j = after.find('%')?;
        out.push_str(&lookup(&after[..j])?);
        rest = &after[j + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn expand(s: &str) -> Option<String> {
    expand_env(s, |n| std::env::var(n).ok())
}

fn exists(s: &str) -> bool {
    expand(s).is_some_and(|p| Path::new(&p).exists())
}

fn on_path(file: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).map(|d| d.join(file)).find(|p| p.is_file())
}

fn registry_has(name: &str) -> bool {
    let lower = name.to_lowercase();
    let roots = [
        (LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        (LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        (CURRENT_USER, "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
    ];
    for (hive, path) in roots {
        let Ok(key) = hive.open(path) else { continue };
        let Ok(subs) = key.keys() else { continue };
        for sub in subs {
            if let Ok(k) = key.open(&sub) {
                if k.get_string("DisplayName").is_ok_and(|n| n.to_lowercase().contains(&lower)) {
                    return true;
                }
            }
        }
    }
    false
}

fn detected(d: &Detect) -> bool {
    match d {
        Detect::ExePath(p) => exists(p),
        Detect::AppxFamily(f) => std::env::var("LOCALAPPDATA").is_ok_and(|l| Path::new(&l).join("Packages").join(f).exists()),
        Detect::RegistryUninstallName(n) => registry_has(n),
        Detect::OnPath(f) => on_path(f).is_some(),
    }
}

/// Is the app on this PC? False for an unknown id.
pub fn is_installed(id: &str) -> bool {
    find(id).is_some_and(|p| p.detect.iter().any(detected))
}

/// Starts the app (or its web fallback). Errors when the id is unknown or nothing could be started.
pub fn launch(id: &str) -> anyhow::Result<()> {
    let p = find(id).ok_or_else(|| anyhow::anyhow!("unknown tile app {id}"))?;
    let installed = is_installed(id);
    for l in p.launch {
        let r = match l {
            Launch::Uri(u) if installed => shell_open(u, None),
            Launch::Shell(a) if installed => shell_open(&format!("shell:AppsFolder\\{a}"), None),
            Launch::Exe(paths, args) => {
                let found = paths.iter().find_map(|c| expand(c).filter(|e| Path::new(e).exists() || (!e.contains('\\') && on_path(e).is_some())));
                match found {
                    Some(exe) => shell_open(&exe, *args),
                    None => continue,
                }
            }
            Launch::Fallback(u) => shell_open(u, None),
            _ => continue,
        };
        if r.is_ok() {
            return Ok(());
        }
    }
    anyhow::bail!("{} is not installed and has no fallback", p.name)
}

/// Opens the page where the app is installed from.
pub fn install(id: &str) -> anyhow::Result<()> {
    let p = find(id).ok_or_else(|| anyhow::anyhow!("unknown tile app {id}"))?;
    shell_open(p.install_url, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDS: [&str; 12] =
        ["camera", "telegram", "whatsapp", "v2rayn", "kdeconnect", "phonelink", "quickshare", "wallet", "scan", "legion", "chatgpt", "deepseek"];

    #[test]
    fn all_twelve_providers_exist_with_unique_ids() {
        assert_eq!(PROVIDERS.len(), 12);
        for id in IDS {
            assert!(find(id).is_some(), "missing {id}");
        }
        let mut ids: Vec<_> = PROVIDERS.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 12);
    }

    #[test]
    fn every_provider_can_be_detected_launched_and_installed() {
        for p in PROVIDERS {
            assert!(!p.name.is_empty());
            assert!(!p.detect.is_empty(), "{} has no detect", p.id);
            assert!(!p.launch.is_empty(), "{} has no launch", p.id);
            let ok = ["https://", "ms-windows-store:"].iter().any(|s| p.install_url.starts_with(s));
            assert!(ok, "{} install_url", p.id);
            if let Some(w) = p.winget_id {
                assert!(w.contains('.'), "{} winget id", p.id);
            }
        }
    }

    #[test]
    fn env_variables_are_expanded_and_a_missing_one_refuses() {
        let look = |n: &str| (n == "A").then(|| "C:\\a".to_string());
        assert_eq!(expand_env("%A%\\x.exe", look).as_deref(), Some("C:\\a\\x.exe"));
        assert_eq!(expand_env("plain", look).as_deref(), Some("plain"));
        assert_eq!(expand_env("%B%\\x", look), None);
        assert_eq!(expand_env("100%", look), None);
    }

    #[test]
    fn an_unknown_id_is_not_installed_and_cannot_launch() {
        assert!(!is_installed("nope"));
        assert!(launch("nope").is_err());
        assert!(install("nope").is_err());
    }
}
