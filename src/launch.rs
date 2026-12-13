//! Opening an application is independent of running its registered uninstaller.
use crate::installed_app::InstalledApp;
use crate::uninstaller::UninstallReadiness;
use std::env;
use std::io::{self, Error};
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct LaunchInfo {
    program: Option<PathBuf>,
    web: Option<(String, String)>,
    folder: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Open {
    App,
    Folder,
}

fn local(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        && !path.components().any(|c| matches!(c, Component::ParentDir))
        && !path.to_string_lossy().contains(['"', '\n', '\r'])
}

fn icon_path(raw: &str) -> &Path {
    let raw = raw.trim();
    let file = raw
        .rsplit_once(',')
        .filter(|(_, index)| index.trim().parse::<i32>().is_ok())
        .map_or(raw, |(file, _)| file);
    Path::new(file.trim().trim_matches('"'))
}

fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

fn approved_exe(path: &Path, uninstaller: Option<&Path>) -> bool {
    if !local(path)
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return false;
    }
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let name = stem.to_ascii_lowercase();
    if [
        "unins",
        "unwise",
        "remove",
        "setup",
        "install",
        "update",
        "repair",
        "helper",
        "bootstrap",
        "maintenance",
        "crashpad",
    ]
    .iter()
    .any(|s| name.contains(s))
        || matches!(
            name.as_str(),
            "msiexec"
                | "cmd"
                | "powershell"
                | "pwsh"
                | "rundll32"
                | "regsvr32"
                | "wscript"
                | "cscript"
                | "mshta"
        )
        || uninstaller.is_some_and(|u| same(path, u))
    {
        return false;
    }
    if env::var_os("SystemRoot").is_some_and(|root| {
        path.to_string_lossy()
            .to_lowercase()
            .starts_with(&format!("{}\\", root.to_string_lossy().to_lowercase()))
    }) {
        return false;
    }
    path.is_file()
}

fn in_folder(path: &Path, dir: &Path) -> bool {
    path.ancestors().skip(1).any(|parent| same(parent, dir))
}

impl LaunchInfo {
    pub fn discover(app: &InstalledApp, icon: Option<&str>) -> Self {
        if let Some((browser, profile, id)) = app.prepared.web_app() {
            return Self {
                program: Some(browser.to_owned()),
                web: Some((profile.into(), id.into())),
                folder: None,
            };
        }
        if app.uninstall_string.contains("--uninstall-app-id") {
            return Self::default();
        }
        let mut folder = app
            .install_location
            .as_deref()
            .map(|s| PathBuf::from(s.trim_matches('"').trim_end_matches(['\\', '/'])))
            .filter(|p| local(p) && p.file_name().is_some() && p.is_dir());
        if app.is_system_component
            || app.prepared.assessment.status == UninstallReadiness::Unsupported
        {
            return Self {
                folder,
                ..Default::default()
            };
        }
        let uninstaller = app.prepared.program();
        // Only the icon executable or a matching executable in the installation
        // directory. Never run an icon index, command tail or arbitrary first .exe.
        let program = icon
            .map(icon_path)
            .filter(|path| {
                approved_exe(path, uninstaller)
                    && match &folder {
                        Some(dir) => in_folder(path, dir),
                        None => uninstaller
                            .and_then(Path::parent)
                            .is_some_and(|dir| in_folder(path, dir)),
                    }
            })
            .map(Path::to_owned)
            .or_else(|| {
                let dir = folder.as_ref()?;
                let leaf = dir.file_name()?.to_str()?;
                [app.display_name.as_str(), leaf]
                    .into_iter()
                    .filter(|name| {
                        !name.is_empty()
                            && !name.contains(['\\', '/', ':', '"'])
                            && (name == &app.display_name
                                || app
                                    .display_name
                                    .to_lowercase()
                                    .starts_with(&leaf.to_lowercase()))
                    })
                    .map(|name| dir.join(format!("{name}.exe")))
                    .find(|p| approved_exe(p, uninstaller))
            });
        if folder.is_none() {
            folder = program
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_owned);
        }
        Self {
            program,
            folder,
            web: None,
        }
    }

    pub fn label(&self) -> &'static str {
        if self.web.is_some() {
            "웹앱 열기"
        } else {
            "앱 열기"
        }
    }

    pub fn path(&self, kind: Open) -> Option<&Path> {
        match kind {
            Open::App => self.program.as_deref(),
            Open::Folder => self.folder.as_deref(),
        }
    }

    pub fn hint(&self, kind: Open) -> String {
        match (kind, self.path(kind), &self.web) {
            (Open::App, Some(p), Some((profile, _))) => format!("{} · {profile}", p.display()),
            (_, Some(p), _) => p.display().to_string(),
            (Open::Folder, None, Some(_)) => "웹앱은 브라우저 프로필에서 열립니다.".into(),
            (Open::Folder, None, _) => "등록된 설치 폴더가 없습니다.".into(),
            _ => "앱 본체의 실행 경로를 확인하지 못했습니다.".into(),
        }
    }

    fn command(&self, kind: Open) -> io::Result<Command> {
        let path = self
            .path(kind)
            .ok_or_else(|| Error::other(self.hint(kind)))?;
        if !local(path) {
            return Err(Error::other("로컬 경로가 아닙니다."));
        }
        match kind {
            Open::Folder if path.is_dir() => {
                let root =
                    env::var_os("SystemRoot").ok_or_else(|| Error::other("Windows 폴더 없음"))?;
                let mut cmd = Command::new(PathBuf::from(root).join("explorer.exe"));
                cmd.arg(path);
                Ok(cmd)
            }
            Open::App if path.is_file() => {
                let mut cmd = Command::new(path);
                if let Some((profile, id)) = &self.web {
                    // Generate only launch arguments. Do not pass the removal command through.
                    cmd.arg(format!("--profile-directory={profile}"))
                        .arg(format!("--app-id={id}"));
                }
                Ok(cmd)
            }
            _ => Err(Error::other("경로가 사라졌습니다. 목록을 새로고침하세요.")),
        }
    }

    pub fn open(&self, kind: Open) -> io::Result<()> {
        self.command(kind)?.spawn().map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(command: &str, dir: Option<String>) -> InstalledApp {
        InstalledApp::new(
            "id".into(),
            "Example App".into(),
            None,
            None,
            dir,
            None,
            None,
            command.into(),
            String::new(),
            false,
            false,
        )
    }

    #[test]
    fn desktop_launch_excludes_icon_index_and_uninstaller() {
        let dir = env::temp_dir().join(format!("arm-open-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let app = dir.join("Example App.exe");
        let uninstall = dir.join("unins000.exe");
        for file in [&app, &uninstall] {
            std::fs::write(file, []).unwrap();
        }
        let entry = fixture(
            &format!(r#""{}" /remove"#, uninstall.display()),
            Some(format!("{}\\", dir.display())),
        );
        let info = LaunchInfo::discover(&entry, Some(&format!(r#""{}",-1"#, app.display())));
        let cmd = info.command(Open::App).unwrap();
        assert_eq!(cmd.get_program(), app.as_os_str());
        assert_eq!(cmd.get_args().count(), 0);
        assert!(info.command(Open::Folder).is_ok());
        assert!(!approved_exe(&uninstall, None));
        assert!(!approved_exe(&app, Some(&app)));
        assert!(!approved_exe(Path::new(r"\\server\share\app.exe"), None));
        std::fs::remove_file(&app).unwrap();
        assert!(info.command(Open::App).is_err());
        assert!(
            LaunchInfo::discover(&entry, Some(uninstall.to_str().unwrap()))
                .program
                .is_none()
        );
        std::fs::remove_file(&uninstall).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn web_app_launch_never_reuses_removal_arguments() {
        let info = LaunchInfo {
            program: Some(env::current_exe().unwrap()),
            web: Some((
                "Profile 1".into(),
                "abcdefghijklmnopabcdefghijklmnop".into(),
            )),
            folder: None,
        };
        let cmd = info.command(Open::App).unwrap();
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "--profile-directory=Profile 1",
                "--app-id=abcdefghijklmnopabcdefghijklmnop"
            ]
        );
        assert!(info.command(Open::Folder).is_err());
    }

    #[test]
    #[ignore = "local read-only launcher inspection"]
    fn inspect_local_launchers() {
        let scan = crate::scanner::scan_installed_apps().unwrap();
        let mut web = 0;
        let mut native = 0;
        for app in scan.apps {
            let info = app.launch;
            if let Some(path) = info.program.as_deref() {
                let command = info.command(Open::App).unwrap();
                assert!(
                    command
                        .get_args()
                        .all(|s| !s.to_string_lossy().contains("uninstall"))
                );
                if info.web.is_some() {
                    web += 1;
                } else {
                    native += 1;
                }
                if app.display_name == "배우고 나누고 성장하세요" {
                    assert!(info.web.is_some());
                    println!("Selected Chrome web app: {:?}", command);
                } else if app.display_name.starts_with("Postman")
                    || app.display_name == "카카오톡"
                    || app.display_name == "Cursor"
                {
                    println!("Desktop launch: {}", path.display());
                }
            }
        }
        println!("web {web}, desktop {native}");
    }
}
