use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::thread;

use crate::installed_app::InstalledApp;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug)]
pub struct UninstallTarget {
    pub app_id: String,
    pub name: String,
    pub raw_command: String,
    pub command: String,
    pub launch_mode: CommandLaunchMode,
    pub assessment: UninstallAssessment,
    pub restricted: bool,
    pub install_location: Option<String>,
    pub system_component: bool,
    direct: Option<Direct>,
}

impl UninstallTarget {
    pub fn program(&self) -> Option<&Path> {
        self.direct.as_ref().map(|d| d.program.as_path())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UninstallAssessment {
    pub status: UninstallReadiness,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UninstallReadiness {
    Verified,
    Recovered,
    NeedsShell,
    Unsupported,
}

impl UninstallAssessment {
    pub fn is_selectable(&self) -> bool {
        !matches!(self.status, UninstallReadiness::Unsupported)
    }

    pub fn label(&self) -> &'static str {
        match self.status {
            UninstallReadiness::Verified => "제거기 확인",
            UninstallReadiness::NeedsShell => "셸 확인 필요",
            UninstallReadiness::Recovered => "경로 복구",
            UninstallReadiness::Unsupported => "제거기 없음",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandLaunchMode {
    Direct,
    Shell,
}

impl CommandLaunchMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Direct => "직접 실행",
            Self::Shell => "셸 실행",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UninstallAttemptMode {
    Default,
    Direct,
    Shell,
    ElevatedDirect,
    ElevatedShell,
}

impl UninstallAttemptMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "기본 실행",
            Self::Direct => "직접 실행",
            Self::Shell => "셸 실행",
            Self::ElevatedDirect => "관리자 직접",
            Self::ElevatedShell => "관리자 셸",
        }
    }
}
#[derive(Clone, Debug)]
struct Direct {
    program: PathBuf,
    args: String,
}

#[derive(Debug, Clone)]
pub struct PreparedCommand {
    command: String,
    direct: Option<Direct>,
    pub assessment: UninstallAssessment,
}

impl PreparedCommand {
    pub(crate) fn program(&self) -> Option<&Path> {
        self.direct.as_ref().map(|d| d.program.as_path())
    }

    pub(crate) fn web_app(&self) -> Option<(&Path, &str, &str)> {
        let direct = self.direct.as_ref()?;
        let (profile, id) = web_app_args(&direct.args)?;
        let browser = &direct.program;
        if !known_browser(browser.parent()?, browser)
            && web_app_launcher(browser, &direct.args).is_none()
        {
            return None;
        }
        Some((browser, profile, id))
    }

    pub fn new(raw: &str) -> Self {
        let raw = raw.trim();
        let shell = requires_shell(raw);
        let mut command = raw.to_owned();
        let mut recovered = false;
        let direct = if shell {
            None
        } else {
            parse_direct(raw).and_then(|(program, args)| {
                let path = resolve_program(program).or_else(|| {
                    let candidate = web_app_launcher(Path::new(program), args)?;
                    recovered = candidate.is_file();
                    recovered.then_some(candidate)
                })?;
                let mut args = args.to_owned();
                if is_msiexec_program(program) {
                    convert_msi_flag(&mut args);
                }
                let path_text = path.to_string_lossy();
                command = if path_text.contains(' ') {
                    format!("\"{path_text}\"")
                } else {
                    path_text.into_owned()
                };
                if !args.is_empty() {
                    command.push(' ');
                    command.push_str(&args);
                }
                Some(Direct {
                    program: path,
                    args,
                })
            })
        };
        let (status, detail) = if shell {
            (
                UninstallReadiness::NeedsShell,
                "환경 변수나 셸 연산자가 있습니다. 실행할 명령을 확인하세요.",
            )
        } else if recovered {
            (
                UninstallReadiness::Recovered,
                "이전 브라우저 경로가 사라졌습니다. 현재 브라우저로 같은 프로필의 웹앱 제거를 요청합니다.",
            )
        } else if direct.is_some() {
            (
                UninstallReadiness::Verified,
                "등록된 제거 프로그램을 찾았습니다. 앱을 열려면 별도의 열기 버튼을 사용하세요.",
            )
        } else {
            (
                UninstallReadiness::Unsupported,
                "실행 파일을 찾지 못했거나 경로가 올바르지 않습니다.",
            )
        };
        Self {
            command,
            direct,
            assessment: UninstallAssessment {
                status,
                detail: detail.into(),
            },
        }
    }
}

// Chromium web app registrations can outlive a version-specific browser folder.
// Never substitute a generic setup.exe, another profile or an arbitrary argument.
fn web_app_args(args: &str) -> Option<(&str, &str)> {
    let (profile, id) = args
        .strip_prefix("--profile-directory=")?
        .split_once(" --uninstall-app-id=")?;
    let profile = profile
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(profile);
    if !(profile == "Default"
        || profile
            .strip_prefix("Profile ")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())))
        || id.len() != 32
        || !id.bytes().all(|c| matches!(c, b'a'..=b'p'))
    {
        return None;
    }
    Some((profile, id))
}

fn web_app_launcher(old: &Path, args: &str) -> Option<PathBuf> {
    web_app_args(args)?;
    let version = old.parent()?;
    let parts: Vec<_> = version.file_name()?.to_str()?.split('.').collect();
    if parts.len() != 4
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let base = version.parent()?;
    known_browser(base, old).then_some(base.join(old.file_name()?))
}

fn known_browser(base: &Path, old: &Path) -> bool {
    for root in ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(env::var_os)
    {
        for (dir, exe) in [
            (r"Naver\Naver Whale\Application", "whale.exe"),
            (r"Google\Chrome\Application", "chrome.exe"),
            (r"Microsoft\Edge\Application", "msedge.exe"),
        ] {
            let dir = PathBuf::from(&root).join(dir);
            if dir.is_absolute()
                && dir.as_os_str().eq_ignore_ascii_case(base.as_os_str())
                && old.file_name().is_some_and(|n| n.eq_ignore_ascii_case(exe))
            {
                return true;
            }
        }
    }
    false
}

impl From<&InstalledApp> for UninstallTarget {
    fn from(app: &InstalledApp) -> Self {
        let prepared = &app.prepared;
        Self {
            app_id: app.id.clone(),
            name: app.display_name.clone(),
            raw_command: app.uninstall_string.clone(),
            command: prepared.command.clone(),
            direct: prepared.direct.clone(),
            launch_mode: if prepared.direct.is_some() {
                CommandLaunchMode::Direct
            } else {
                CommandLaunchMode::Shell
            },
            assessment: prepared.assessment.clone(),
            restricted: app.no_remove,
            install_location: app.install_location.clone(),
            system_component: app.is_system_component,
        }
    }
}

#[derive(Debug)]
pub enum UninstallEvent {
    Launching {
        index: usize,
        total: usize,
        target: Box<UninstallTarget>,
        mode: UninstallAttemptMode,
    },
    Launched {
        app_id: String,
        pid: u32,
    },
    Exited {
        app_id: String,
        code: Option<i32>,
    },
    Failed {
        app_id: String,
        message: String,
        elevation_required: bool,
    },
    Done,
}

pub fn spawn_uninstall_queue(
    targets: Vec<UninstallTarget>,
    mode: UninstallAttemptMode,
    sender: Sender<UninstallEvent>,
) {
    thread::spawn(move || {
        let total = targets.len();
        for (index, target) in targets.into_iter().enumerate() {
            if sender
                .send(UninstallEvent::Launching {
                    index: index + 1,
                    total,
                    target: Box::new(target.clone()),
                    mode,
                })
                .is_err()
            {
                return;
            }
            let result = spawn_target_process(&target, mode).and_then(|mut child| {
                let _ = sender.send(UninstallEvent::Launched {
                    app_id: target.app_id.clone(),
                    pid: child.id(),
                });
                child.wait()
            });
            let app_id = target.app_id;
            let event = match result {
                Ok(status) => UninstallEvent::Exited {
                    app_id,
                    code: status.code(),
                },
                Err(error) => UninstallEvent::Failed {
                    app_id,
                    message: error.to_string(),
                    elevation_required: error.raw_os_error() == Some(740),
                },
            };
            if sender.send(event).is_err() {
                return;
            }
        }
        let _ = sender.send(UninstallEvent::Done);
    });
}

fn spawn_target_process(
    target: &UninstallTarget,
    mode: UninstallAttemptMode,
) -> std::io::Result<std::process::Child> {
    crate::scanner::check_registration(target)?;
    let current = PreparedCommand::new(&target.raw_command);
    if !current.assessment.is_selectable()
        || current.command != target.command
        || current.assessment.status != target.assessment.status
    {
        return Err(std::io::Error::other(
            "제거 경로가 변경되었습니다. 새로고침 후 다시 검토하세요.",
        ));
    }
    if target.restricted
        && (!crate::maintenance::vendor_allowed(target) || mode != UninstallAttemptMode::Direct)
    {
        return Err(std::io::Error::other(
            "제거 제한 항목은 개별 검토 후 제작사 제거기만 사용할 수 있습니다.",
        ));
    }
    let mut command = build_command(target, mode)?;
    command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    command.spawn()
}

fn system_dir() -> PathBuf {
    PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join("System32")
}

fn build_command(target: &UninstallTarget, mode: UninstallAttemptMode) -> std::io::Result<Command> {
    use UninstallAttemptMode::*;
    let shell = matches!(mode, Shell | ElevatedShell)
        || (mode == Default && target.launch_mode == CommandLaunchMode::Shell);
    let (program, args) = if shell && target.assessment.is_selectable() {
        (
            system_dir().join("cmd.exe"),
            format!("/D /S /C \"{}\"", target.command),
        )
    } else {
        let direct = target
            .direct
            .as_ref()
            .ok_or_else(|| std::io::Error::other("직접 실행 경로가 없습니다."))?;
        (direct.program.clone(), direct.args.clone())
    };
    if matches!(mode, ElevatedDirect | ElevatedShell) {
        // Pass values as data. Keep the original Windows argument quoting intact.
        let mut command = Command::new(system_dir().join(r"WindowsPowerShell\v1.0\powershell.exe"));
        command.env("ARM_PROGRAM", program).env("ARM_ARGS", args);
        command.args(["-NoProfile","-NonInteractive","-Command",
            "$ErrorActionPreference='Stop'; $opts=@{FilePath=$env:ARM_PROGRAM; Verb='RunAs'; Wait=$true; PassThru=$true}; if($env:ARM_ARGS){$opts.ArgumentList=$env:ARM_ARGS}; $p=Start-Process @opts; exit $p.ExitCode"]);
        Ok(command)
    } else {
        let mut command = Command::new(program);
        if !args.is_empty() {
            command.raw_arg(args);
        }
        Ok(command)
    }
}

fn requires_shell(line: &str) -> bool {
    let mut quoted = false;
    for ch in line.chars() {
        match ch {
            '"' => quoted = !quoted,
            '%' => return true,
            '&' | '|' | '<' | '>' if !quoted => return true,
            _ => {}
        }
    }
    false
}

// Split only at the program boundary. Empty arguments and nested quotes belong to the vendor.
pub(crate) fn parse_direct(line: &str) -> Option<(&str, &str)> {
    if let Some(quoted) = line.strip_prefix('"') {
        let (program, rest) = quoted.split_once('"')?;
        return Some((program, rest.trim_start()));
    }
    let end = line.find(char::is_whitespace).unwrap_or(line.len());
    let first = &line[..end];
    if Path::new(first).is_absolute() && !first.to_ascii_lowercase().ends_with(".exe") {
        let lower = line.to_ascii_lowercase();
        if let Some((offset, _)) = lower.match_indices(".exe").find(|(pos, _)| {
            let rest = &line[pos + 4..];
            rest.is_empty() || rest.starts_with(char::is_whitespace)
        }) {
            let end = offset + 4;
            return Some((&line[..end], line[end..].trim_start()));
        }
    }
    (!first.is_empty()).then(|| (first, line[end..].trim_start()))
}

fn resolve_program(program: &str) -> Option<PathBuf> {
    let path = Path::new(program);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_owned());
    }
    if program.is_empty() || program.contains(['\\', '/', ':']) {
        return None;
    }
    let name = if path.extension().is_none() {
        format!("{program}.exe")
    } else {
        program.to_owned()
    };
    let system = system_dir().join(&name);
    if system.is_file() {
        return Some(system);
    }
    env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(&name))
        .find(|p| p.is_file())
}

fn convert_msi_flag(args: &mut String) {
    let mut start = None;
    let mut quoted = false;
    let mut flag = None;
    for (i, ch) in args
        .char_indices()
        .chain(std::iter::once((args.len(), ' ')))
    {
        if ch.is_whitespace() && !quoted {
            if let Some(pos) = start.take() {
                let token = &args[pos..i];
                let arg = token.trim_matches('"');
                if is_msi_uninstall_arg(arg) {
                    return;
                }
                if flag.is_none() && is_msi_install_arg(arg) {
                    flag = Some(pos + usize::from(token.starts_with('"')) + 1);
                }
            }
        } else {
            start.get_or_insert(i);
            if ch == '"' {
                quoted = !quoted;
            }
        }
    }
    if let Some(pos) = flag {
        args.replace_range(pos..pos + 1, "X");
    }
}
fn is_msiexec_program(program: &str) -> bool {
    let lower = program.replace('/', "\\").to_ascii_lowercase();
    let file_name = lower.rsplit('\\').next().unwrap_or(&lower);
    matches!(file_name, "msiexec" | "msiexec.exe")
}

fn is_msi_install_arg(arg: &str) -> bool {
    let lower = arg.to_ascii_lowercase();
    lower == "/i" || lower == "-i" || lower.starts_with("/i{") || lower.starts_with("-i{")
}

fn is_msi_uninstall_arg(arg: &str) -> bool {
    let lower = arg.to_ascii_lowercase();
    lower == "/x" || lower == "-x" || lower.starts_with("/x{") || lower.starts_with("-x{")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn redirects_only_scoped_web_app_commands() {
        let root = std::path::PathBuf::from(env::var_os("ProgramFiles").unwrap())
            .join(r"Naver\Naver Whale\Application");
        let old = root.join(r"3.22.1.0\whale.exe");
        let args = r#"--profile-directory="Profile 1" --uninstall-app-id=abcdefghijklmnopabcdefghijklmnop"#;
        assert_eq!(web_app_launcher(&old, args), Some(root.join("whale.exe")));
        for bad in [
            format!("{args} --extra"),
            args.replace("Profile 1", ".."),
            args.replace("abcdefghijklmnop", "000"),
            args.replace("uninstall-app-id", "app-id"),
        ] {
            assert!(web_app_launcher(&old, &bad).is_none());
        }
        for bad in [
            root.join(r"3.22.1.0\uninstall.exe"),
            root.join(r"old\whale.exe"),
            PathBuf::from(r"C:\Temp\3.22.1.0\whale.exe"),
        ] {
            assert!(web_app_launcher(&bad, args).is_none());
        }
    }

    fn make_uninstall_command(raw: &str) -> String {
        PreparedCommand::new(raw).command
    }
    fn assess_uninstall_command(raw: &str) -> UninstallAssessment {
        PreparedCommand::new(raw).assessment
    }
    #[test]
    fn converts_msiexec_install_to_uninstall() {
        let command = make_uninstall_command("MsiExec.exe /I{ABC-123}");
        assert!(
            command
                .to_ascii_lowercase()
                .ends_with("msiexec.exe /x{abc-123}")
        );
    }

    #[test]
    fn keeps_existing_uninstall_command() {
        let command = make_uninstall_command(r#""C:\App\uninstall.exe" /remove"#);
        assert_eq!(command, r#""C:\App\uninstall.exe" /remove"#);
    }

    #[test]
    fn converts_quoted_msiexec_install_argument() {
        let command = make_uninstall_command(r#""C:\Windows\System32\msiexec.exe" /I {ABC-123}"#);
        assert_eq!(command, r#"C:\Windows\System32\msiexec.exe /X {ABC-123}"#);
    }

    #[test]
    fn keeps_non_msiexec_install_flags() {
        let command = make_uninstall_command(r#""C:\App\setup.exe" /install"#);
        assert_eq!(command, r#""C:\App\setup.exe" /install"#);
    }

    #[test]
    fn uses_direct_launch_for_plain_executables() {
        assert!(!requires_shell(r#""C:\App\uninstall.exe" /remove"#));
    }

    #[test]
    fn recovers_unquoted_program_files_path() {
        let program_path = std::env::temp_dir()
            .join("wadc split path test")
            .join("Nested App")
            .join("uninstall tool.exe");
        fs::create_dir_all(program_path.parent().expect("program should have parent"))
            .expect("test dir should be created");
        fs::write(&program_path, []).expect("test executable marker should be created");

        let command = format!("{} -Uninstall", program_path.display());
        let (program, args) = parse_direct(&command).expect("command should split");

        assert_eq!(program, program_path.display().to_string());
        assert_eq!(args, "-Uninstall");

        let _ = fs::remove_file(&program_path);
        let _ = fs::remove_dir(
            std::env::temp_dir()
                .join("wadc split path test")
                .join("Nested App"),
        );
    }

    #[test]
    fn quotes_recovered_unquoted_program_path() {
        let program_path = std::env::temp_dir()
            .join("wadc command normalize test")
            .join("Nested App")
            .join("uninstall tool.exe");
        fs::create_dir_all(program_path.parent().expect("program should have parent"))
            .expect("test dir should be created");
        fs::write(&program_path, []).expect("test executable marker should be created");

        let command = format!("{} -Uninstall", program_path.display());
        assert_eq!(
            make_uninstall_command(&command),
            format!(r#""{}" -Uninstall"#, program_path.display())
        );

        let _ = fs::remove_file(&program_path);
        let _ = fs::remove_dir(
            std::env::temp_dir()
                .join("wadc command normalize test")
                .join("Nested App"),
        );
    }

    #[test]
    fn falls_back_to_shell_for_environment_expansion() {
        assert!(requires_shell(
            r#"%ProgramFiles%\App\uninstall.exe /remove"#
        ));
    }

    #[test]
    fn marks_missing_direct_program_as_unsupported() {
        let assessment =
            assess_uninstall_command(r#""C:\DefinitelyMissingApp\uninstall.exe" /remove"#);
        assert_eq!(assessment.status, UninstallReadiness::Unsupported);
    }

    #[test]
    fn marks_shell_commands_as_limited_verification() {
        let assessment = assess_uninstall_command(r#"%ProgramFiles%\App\uninstall.exe /remove"#);
        assert_eq!(assessment.status, UninstallReadiness::NeedsShell);
    }

    #[test]
    fn quoted_paths_and_vendor_arguments_survive() {
        let raw = r#""C:\A & B\tool.exe" /remove "" "a \"b\"" "#;
        assert!(!requires_shell(raw));
        assert_eq!(
            parse_direct(raw),
            Some((r"C:\A & B\tool.exe", r#"/remove "" "a \"b\"" "#))
        );
        assert!(requires_shell("one.exe & two.exe"));
        assert!(parse_direct("\"unclosed").is_none());
        assert!(resolve_program(r"C:\Windows").is_none());
    }
    #[test]
    fn only_change_the_msi_action() {
        let mut line = r#"/I{TEST} NAME="a /i b" """#.to_owned();
        convert_msi_flag(&mut line);
        assert_eq!(line, r#"/X{TEST} NAME="a /i b" """#);
        let mut line = "/I /X{TEST}".to_owned();
        convert_msi_flag(&mut line);
        assert_eq!(line, "/I /X{TEST}");
    }
}
