use std::collections::HashSet;
use std::io::ErrorKind;

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::{HKEY, RegKey};

use crate::installed_app::InstalledApp;

struct RegistryRoot {
    hive: HKEY,
    hive_label: &'static str,
    path: &'static str,
}

const UNINSTALL_ROOTS: &[RegistryRoot] = &[
    RegistryRoot {
        hive: HKEY_LOCAL_MACHINE,
        hive_label: "HKLM",
        path: r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
    },
    RegistryRoot {
        hive: HKEY_LOCAL_MACHINE,
        hive_label: "HKLM",
        path: r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    },
    RegistryRoot {
        hive: HKEY_CURRENT_USER,
        hive_label: "HKCU",
        path: r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
    },
    RegistryRoot {
        hive: HKEY_CURRENT_USER,
        hive_label: "HKCU",
        path: r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    },
];

#[derive(Default)]
pub struct Scan {
    pub apps: Vec<InstalledApp>,
    // Record registration even when metadata is unreadable or the row is a duplicate.
    pub registered: HashSet<String>,
    pub unreadable: usize,
}

pub fn scan_installed_apps() -> Result<Scan, String> {
    let mut scan = Scan::default();
    let mut seen = HashSet::new();
    let mut opened = 0;
    for root in UNINSTALL_ROOTS {
        let hive = RegKey::predef(root.hive);
        let uninstall_key = match hive.open_subkey_with_flags(root.path, KEY_READ) {
            Ok(key) => key,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(_) => {
                scan.unreadable += 1;
                continue;
            }
        };
        opened += 1;
        for name in uninstall_key.enum_keys() {
            let Ok(name) = name else {
                scan.unreadable += 1;
                break;
            };
            let registry_path = format!(r"{}\{}\{}", root.hive_label, root.path, name);
            let id = registry_path.to_lowercase();
            scan.registered.insert(id.clone());
            let Ok(app_key) = uninstall_key.open_subkey_with_flags(&name, KEY_READ) else {
                scan.unreadable += 1;
                continue;
            };
            let Some(display_name) = get_string(&app_key, "DisplayName") else {
                continue;
            };
            let no_remove = flag(&app_key, "NoRemove");
            let uninstall_string = get_string(&app_key, "UninstallString").unwrap_or_default();
            if uninstall_string.is_empty() && !no_remove {
                continue;
            }
            let system = flag(&app_key, "SystemComponent");
            if !seen.insert((
                display_name.to_lowercase(),
                uninstall_string.to_lowercase(),
                no_remove,
                system,
            )) {
                continue;
            }
            let mut app = InstalledApp::new(
                id,
                display_name,
                get_string(&app_key, "Publisher"),
                get_string(&app_key, "DisplayVersion"),
                get_string(&app_key, "InstallLocation"),
                get_dword(&app_key, "EstimatedSize"),
                get_string(&app_key, "InstallDate"),
                uninstall_string,
                registry_path,
                system,
                no_remove,
            );
            app.launch = crate::launch::LaunchInfo::discover(
                &app,
                get_string(&app_key, "DisplayIcon").as_deref(),
            );
            scan.apps.push(app);
        }
    }
    if opened == 0 {
        return Err("Windows 앱 등록 정보를 읽을 수 없습니다.".into());
    }
    Ok(scan)
}

// A batch can stay open for minutes. Never run a stale registration after
// another uninstaller changed or removed it.
pub fn check_registration(target: &crate::uninstaller::UninstallTarget) -> std::io::Result<RegKey> {
    let (hive, path) = target
        .app_id
        .split_once('\\')
        .ok_or_else(|| std::io::Error::other("등록 경로가 없습니다."))?;
    let hive = match hive {
        "hklm" => HKEY_LOCAL_MACHINE,
        "hkcu" => HKEY_CURRENT_USER,
        _ => return Err(std::io::Error::other("등록 위치가 올바르지 않습니다.")),
    };
    let key = RegKey::predef(hive).open_subkey_with_flags(path, KEY_READ)?;
    if get_string(&key, "DisplayName").as_ref() != Some(&target.name)
        || get_string(&key, "UninstallString").as_ref() != Some(&target.raw_command)
        || flag(&key, "NoRemove") != target.restricted
        || flag(&key, "SystemComponent") != target.system_component
        || get_string(&key, "InstallLocation") != target.install_location
    {
        return Err(std::io::Error::other(
            "앱 등록 정보가 바뀌었습니다. 새로고침 후 다시 확인하세요.",
        ));
    }
    if target.restricted && protected(&key) {
        return Err(std::io::Error::other(
            "보호된 Windows 구성 요소이거나 MSI 항목입니다. 제한 설정을 유지합니다.",
        ));
    }
    Ok(key)
}

pub fn protected(key: &RegKey) -> bool {
    flag(key, "WindowsInstaller")
        || flag(key, "SystemComponent")
        || get_string(key, "ParentKeyName").is_some()
        || get_string(key, "ReleaseType").is_some()
}

fn flag(key: &RegKey, name: &str) -> bool {
    get_dword(key, name)
        .map(|v| v != 0)
        .unwrap_or_else(|| get_string(key, name).is_some_and(|s| s != "0"))
}

fn get_string(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn get_dword(key: &RegKey, name: &str) -> Option<u32> {
    key.get_value::<u32, _>(name).ok()
}
