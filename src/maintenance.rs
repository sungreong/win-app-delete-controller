//! Explicit, one-entry maintenance. Never recurse over a vendor directory or registry tree.
use crate::scanner::{check_registration, protected, scan_installed_apps};
use crate::uninstaller::{UninstallReadiness, UninstallTarget, parse_direct};
use std::env;
use std::fs;
use std::io::{self, Error, ErrorKind};
use std::os::windows::{fs::MetadataExt, process::CommandExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Vendor,
    Orphan,
    Quarantine(PathBuf),
    Cache(PathBuf),
}

pub struct Report {
    pub actions: Vec<Action>,
    pub note: String,
}

fn under(path: &Path, root: &Path) -> bool {
    let path = path.to_string_lossy().to_ascii_lowercase();
    let root = root.to_string_lossy().to_ascii_lowercase();
    path == root
        || path
            .strip_prefix(&root)
            .is_some_and(|tail| tail.starts_with('\\'))
}

fn user_programs() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Programs"))
}

pub fn vendor_allowed(t: &UninstallTarget) -> bool {
    let Some(path) = t.program() else {
        return false;
    };
    let Some(file) = path.file_name().and_then(|v| v.to_str()) else {
        return false;
    };
    let file = file.to_ascii_lowercase();
    t.restricted
        && !t.system_component
        && t.assessment.status == UninstallReadiness::Verified
        && file.starts_with("unins")
        && file.ends_with(".exe")
        && path
            .components()
            .all(|c| !matches!(c, Component::ParentDir))
        && [
            env::var_os("ProgramFiles").map(PathBuf::from),
            env::var_os("ProgramFiles(x86)").map(PathBuf::from),
            user_programs(),
        ]
        .into_iter()
        .flatten()
        .any(|root| root.is_absolute() && under(path, &root))
}

fn registration(id: &str) -> Option<(RegKey, &'static str, &str)> {
    let (prefix, path) = id.split_once('\\')?;
    let (hive, label) = match prefix {
        "hkcu" => (HKEY_CURRENT_USER, "HKCU"),
        "hklm" => (HKEY_LOCAL_MACHINE, "HKLM"),
        _ => return None,
    };
    let (base, name) = path.rsplit_once('\\')?;
    (matches!(
        base,
        r"software\microsoft\windows\currentversion\uninstall"
            | r"software\wow6432node\microsoft\windows\currentversion\uninstall"
    ) && !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || "{} _.-".contains(c)))
    .then(|| (RegKey::predef(hive), label, path))
}

fn can_remove_registration(id: &str) -> bool {
    // Ask Windows for DELETE access without deleting anything or raising privileges.
    const DELETE_ACCESS: u32 = 0x0001_0000;
    registration(id)
        .is_some_and(|(root, _, path)| root.open_subkey_with_flags(path, DELETE_ACCESS).is_ok())
}

fn missing_exe(t: &UninstallTarget) -> Option<&Path> {
    if t.assessment.status != UninstallReadiness::Unsupported {
        return None;
    }
    let path = Path::new(parse_direct(&t.raw_command)?.0);
    if !path.is_absolute()
        || !path.extension()?.eq_ignore_ascii_case("exe")
        || !matches!(path.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),std::path::Prefix::Disk(_)))
        || !path.ancestors().last()?.is_dir()
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    matches!(fs::symlink_metadata(path),Err(e) if e.kind()==ErrorKind::NotFound).then_some(path)
}

fn plain_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}

fn app_name(name: &str) -> bool {
    name.len() >= 3
        && !name.ends_with(['.', ' '])
        && !name.starts_with(['.', ' '])
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " _.-()".contains(c))
        && ![
            "Microsoft",
            "Windows",
            "Programs",
            "Packages",
            "Temp",
            "Common Files",
            "AppRemovalManager",
            "Google",
            "Naver",
            "Shared",
            "System",
            "Application Data",
        ]
        .iter()
        .any(|reserved| name.eq_ignore_ascii_case(reserved))
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

fn folder_actions(
    t: &UninstallTarget,
    removed: bool,
    apps: &[crate::installed_app::InstalledApp],
) -> Vec<Action> {
    let mut out = Vec::new();
    if !app_name(&t.name) || t.raw_command.contains("--uninstall-app-id") {
        return out;
    }
    let shared = |path: &Path| {
        apps.iter()
            .filter(|other| other.id != t.app_id)
            .any(|other| {
                other.display_name.eq_ignore_ascii_case(&t.name)
                    || other
                        .install_location
                        .as_deref()
                        .is_some_and(|s| under(Path::new(s), path))
                    || parse_direct(&other.uninstall_string)
                        .is_some_and(|(p, _)| under(Path::new(p), path))
            })
    };
    if let (Some(root), Some(location)) = (user_programs(), t.install_location.as_deref()) {
        let dir = root.join(&t.name);
        if same_path(Path::new(location.trim_end_matches('\\')), &dir)
            && plain_folder(&root)
            && plain_folder(&dir)
            && !shared(&dir)
            && (removed
                || missing_exe(t)
                    .and_then(Path::parent)
                    .is_some_and(|p| same_path(p, &dir)))
        {
            out.push(Action::Quarantine(dir));
        }
    }
    // Only after verified removal. Never suggest the whole user data directory.
    if removed {
        for root in ["LOCALAPPDATA", "APPDATA"]
            .into_iter()
            .filter_map(env::var_os)
            .map(PathBuf::from)
        {
            let data = root.join(&t.name);
            if !root.is_absolute() || !plain_folder(&root) || !plain_folder(&data) || shared(&data)
            {
                continue;
            }
            for leaf in ["Cache", "Code Cache", "GPUCache"] {
                let path = data.join(leaf);
                if plain_folder(&path) {
                    out.push(Action::Cache(path));
                }
            }
        }
    }
    out
}

pub fn inspect(t: &UninstallTarget, removed: bool) -> io::Result<Report> {
    let mut report = Report {
        actions: vec![],
        note: String::new(),
    };
    if t.system_component || (removed && t.restricted) {
        report.note = "시스템 항목과 보호된 구성 요소는 수동 정리 대상에서 제외합니다.".into();
        return Ok(report);
    }
    if !removed {
        if t.raw_command.is_empty() {
            report.note="제작사가 제거 명령을 등록하지 않았습니다. 설치 관리자나 조직 관리자에게 문의하세요.".into();
            return Ok(report);
        }
        let key = check_registration(t)?;
        if t.restricted {
            if vendor_allowed(t) {
                report.actions.push(Action::Vendor);
                report.note="제거 제한이 설정되어 있습니다. 권한이 있는 경우에만 등록된 제작사 제거기를 개별 실행하세요. 제한 값은 변경하지 않습니다.".into();
            } else {
                report.note="일반 사용자 권한으로 실행할 수 있는 전용 제거기가 확인되지 않았습니다. 제작사 또는 조직 관리자에게 문의하세요.".into();
            }
            return Ok(report);
        }
        if missing_exe(t).is_none() {
            report.note = t.assessment.detail.clone();
            return Ok(report);
        }
        if protected(&key) {
            report.note =
                "Windows Installer 또는 보호된 구성 요소입니다. 제작사 복구 도구를 사용하세요."
                    .into();
            return Ok(report);
        }
        report.note="등록된 제거 파일이 없습니다. 같은 제품과 버전을 다시 설치하면 제거기가 복원될 수 있습니다. 다른 버전의 제거기는 자동 실행하지 않습니다.".into();
        if registration(&t.app_id).is_some() && key.enum_keys().next().is_none() {
            if t.app_id.starts_with("hklm\\") {
                report
                    .note
                    .push_str(" 모든 사용자에게 적용되는 등록 항목입니다.");
            }
            if can_remove_registration(&t.app_id) {
                report.actions.push(Action::Orphan);
            } else {
                report.note.push_str(" 현재 계정에 이 등록 키의 삭제 권한이 없습니다. 권한이 있는 경우 관리자 권한으로 앱을 다시 열어 확인하세요.");
            }
        }
    }
    let scan = scan_installed_apps().map_err(Error::other)?;
    if removed && scan.registered.contains(&t.app_id) {
        return Err(Error::other("앱이 다시 등록되어 정리를 중단했습니다."));
    }
    if scan.unreadable == 0 {
        report
            .actions
            .extend(folder_actions(t, removed, &scan.apps));
    } else {
        report
            .note
            .push_str(" 일부 등록 정보를 읽지 못해 폴더 정리를 생략했습니다.");
    }
    if removed && report.actions.is_empty() && report.note.is_empty() {
        report.note = "정리할 수 있는 전용 설치 폴더 또는 캐시가 없습니다.".into();
    }
    Ok(report)
}

pub fn backup_root() -> io::Result<PathBuf> {
    let root = PathBuf::from(
        env::var_os("LOCALAPPDATA")
            .ok_or_else(|| Error::other("사용자 폴더를 찾지 못했습니다."))?,
    );
    if !root.is_absolute() || !plain_folder(&root) {
        return Err(Error::other("사용자 폴더를 확인할 수 없습니다."));
    }
    Ok(root.join(r"AppRemovalManager\Backups"))
}

fn create_backup() -> io::Result<PathBuf> {
    let base = backup_root()?;
    for dir in [base.parent().unwrap(), &base] {
        if let Err(e) = fs::create_dir(dir)
            && e.kind() != ErrorKind::AlreadyExists
        {
            return Err(e);
        }
        if !plain_folder(dir) {
            return Err(Error::other("백업 경로가 일반 폴더가 아닙니다."));
        }
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(Error::other)?
        .as_nanos();
    let dest = base.join(format!("{stamp}-{}", std::process::id()));
    fs::create_dir(&dest)?;
    Ok(dest)
}

fn export_and_remove(t: &UninstallTarget, dest: &Path) -> io::Result<()> {
    let (root, label, path) =
        registration(&t.app_id).ok_or_else(|| Error::other("정리할 수 없는 등록 위치입니다."))?;
    let file = dest.join("registration.reg");
    let reg =
        PathBuf::from(env::var_os("SystemRoot").ok_or_else(|| Error::other("Windows 폴더 없음"))?)
            .join(r"System32\reg.exe");
    let ok = Command::new(reg)
        .args(["export", &format!("{label}\\{path}")])
        .arg(&file)
        .creation_flags(0x08000000)
        .status()?
        .success();
    if !ok || fs::metadata(&file)?.len() < 64 {
        return Err(Error::other("등록 정보 백업 실패. 원본을 보존했습니다."));
    }
    let key = check_registration(t)?;
    if protected(&key) || key.enum_keys().next().is_some() || missing_exe(t).is_none() {
        return Err(Error::other("등록 상태가 바뀌어 정리를 중단했습니다."));
    }
    // RegDeleteKey refuses keys with children. Never use delete_subkey_all here.
    root.delete_subkey(path)
}

fn hold_folder(src: &Path, dest: &Path) -> io::Result<()> {
    let name = src
        .file_name()
        .ok_or_else(|| Error::other("폴더 이름이 없습니다."))?;
    let saved = dest.join(name);
    if !plain_folder(src) || saved.try_exists()? {
        return Err(Error::other("원본 또는 백업 경로를 확인하세요."));
    }
    fs::write(
        dest.join("original-path.txt"),
        src.to_string_lossy().as_bytes(),
    )?;
    fs::rename(src, saved)
}

pub fn apply(t: &UninstallTarget, removed: bool, action: &Action) -> io::Result<PathBuf> {
    if !inspect(t, removed)?.actions.contains(action) || *action == Action::Vendor {
        return Err(Error::other("대상이 변경되었습니다. 다시 검사하세요."));
    }
    let dest = create_backup()?;
    match action {
        Action::Orphan => export_and_remove(t, &dest)?,
        Action::Cache(src) | Action::Quarantine(src) => hold_folder(src, &dest)?,
        Action::Vendor => unreachable!(),
    }
    Ok(dest)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restrict_registry_cleanup_to_a_single_uninstall_entry() {
        let key = r"hkcu\software\microsoft\windows\currentversion\uninstall\{guid-1}";
        assert_eq!(registration(key).unwrap().1, "HKCU");
        assert_eq!(
            registration(&key.replace("hkcu", "hklm")).unwrap().1,
            "HKLM"
        );
        assert!(registration(&key.replace("hkcu", "hkcr")).is_none());
        assert!(registration(&format!("{key}\\child")).is_none());
        assert!(registration(r"hkcu\software\other\tool").is_none());
        assert!(registration(&key.replace("{guid-1}", "")).is_none());
    }

    #[test]
    fn never_match_sibling_prefixes_or_shared_roots() {
        for name in [
            "..",
            "App/Other",
            r"App\Other",
            "C:",
            "App.",
            "Windows",
            "Microsoft",
            "Temp",
            "AppRemovalManager",
        ] {
            assert!(!app_name(name));
        }
        assert!(app_name("예제 도구"));
        assert!(under(
            Path::new(r"C:\Programs\Tool\unins000.exe"),
            Path::new(r"c:\programs\tool")
        ));
        assert!(!under(
            Path::new(r"C:\Programs\Toolbox\unins000.exe"),
            Path::new(r"c:\programs\tool")
        ));
    }

    #[test]
    fn moves_only_the_chosen_fixture_and_keeps_restore_path() {
        let root = env::temp_dir().join(format!(
            "arm-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let src = root.join("Cache");
        let dest = root.join("backup");
        fs::create_dir(&src).unwrap();
        fs::create_dir(&dest).unwrap();
        fs::write(src.join("marker"), "fixture").unwrap();
        hold_folder(&src, &dest).unwrap();
        let saved = dest.join("Cache");
        assert_eq!(fs::read_to_string(saved.join("marker")).unwrap(), "fixture");
        assert_eq!(
            fs::read_to_string(dest.join("original-path.txt")).unwrap(),
            src.to_string_lossy()
        );
        fs::create_dir(&src).unwrap();
        assert!(hold_folder(&src, &dest).is_err());
        fs::remove_file(saved.join("marker")).unwrap();
        fs::remove_file(dest.join("original-path.txt")).unwrap();
        for dir in [src, saved, dest, root] {
            fs::remove_dir(dir).unwrap();
        }
    }

    #[test]
    #[ignore = "reads this machine's uninstall entries without launching any commands"]
    fn local_diagnostics() {
        let scan = scan_installed_apps().unwrap();
        for app in &scan.apps {
            if !app.is_system_component
                && (app.no_remove
                    || matches!(
                        app.prepared.assessment.status,
                        UninstallReadiness::Recovered | UninstallReadiness::Unsupported
                    ))
            {
                let t = UninstallTarget::from(app);
                let report = inspect(&t, false);
                println!(
                    "{} / {} / {:?}",
                    app.display_name,
                    t.assessment.label(),
                    report.as_ref().map(|r| (&r.actions, &r.note))
                );
                if t.assessment.status == UninstallReadiness::Recovered {
                    assert!(t.program().unwrap().is_file());
                    assert_eq!(
                        parse_direct(&t.raw_command).unwrap().1,
                        parse_direct(&t.command).unwrap().1
                    );
                }
            }
        }
    }
}
