use crate::uninstaller::{UninstallAttemptMode, UninstallEvent, UninstallTarget};
use std::time::{Duration, Instant};

const MAX_CHECKS: u32 = 12;
const INTERVAL: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Launching,
    Running,
    Verifying,
    Failed,
    Removed,
    Unlisted,
    StillListed,
    Unknown,
}
impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Launching => "실행 준비",
            Self::Running => "실행 중",
            Self::Verifying => "확인 중",
            Self::Failed => "실행 실패",
            Self::Removed => "제거 확인",
            Self::Unlisted => "등록만 정리",
            Self::StillListed => "목록에 남음",
            Self::Unknown => "확인 불가",
        }
    }
    pub fn active(self) -> bool {
        matches!(self, Self::Launching | Self::Running | Self::Verifying)
    }
}

#[derive(Debug)]
pub struct Job {
    pub target: UninstallTarget,
    pub phase: Phase,
    pub status: String,
    pub next: Option<Instant>,
    attempts: Vec<UninstallAttemptMode>,
    pid: Option<u32>,
    code: Option<i32>,
    checks: u32,
}

impl Job {
    pub fn diagnostic(&self) -> String {
        let t = &self.target;
        format!(
            "{} · {}\n{}\n{}\nPID {:?} · 종료 코드 {:?} · 확인 {}회\n시도 {:?}\n등록 명령 {}\n실행 명령 {}",
            t.name,
            self.phase.label(),
            self.status,
            t.app_id,
            self.pid,
            self.code,
            self.checks,
            self.attempts,
            t.raw_command,
            t.command
        )
    }

    pub fn verify(&mut self, scan_started: Instant, listed: Option<bool>) {
        if self.phase == Phase::StillListed || self.phase == Phase::Unknown {
            if listed == Some(false) {
                self.removed();
            }
            return;
        }
        if self.next.is_none_or(|due| scan_started < due) {
            return;
        }
        self.checks += 1;
        if listed == Some(false) {
            self.removed();
            return;
        }
        if self.checks >= MAX_CHECKS {
            self.next = None;
            (self.phase, self.status) = if listed.is_some() {
                (
                    Phase::StillListed,
                    "Windows에 아직 등록되어 있습니다.".into(),
                )
            } else {
                (
                    Phase::Unknown,
                    "등록 정보를 읽지 못했습니다. 새로고침으로 다시 확인하세요.".into(),
                )
            };
        } else {
            self.next = Some(Instant::now() + INTERVAL);
            self.status = format!(
                "{} · 재확인 {}/{MAX_CHECKS}",
                if listed.is_some() {
                    "목록에 남아 있음"
                } else {
                    "등록 정보 읽기 실패"
                },
                self.checks
            );
        }
    }
    fn removed(&mut self) {
        self.phase = Phase::Removed;
        self.next = None;
        self.status = "Windows 목록에서 사라졌습니다.".into();
    }
}

#[derive(Default)]
pub struct Jobs {
    pub entries: Vec<Job>,
    pub running: bool,
}

impl Jobs {
    pub fn mark_unlisted(&mut self, id: &str) {
        if let Some(job) = self.find(id) {
            job.phase = Phase::Unlisted;
            job.next = None;
            job.status = "등록 정보만 정리했습니다. 프로그램 파일은 그대로 남습니다.".into();
        }
    }
    pub fn busy(&self) -> bool {
        self.running || self.entries.iter().any(|j| j.phase.active())
    }
    pub fn handle(&mut self, event: UninstallEvent) {
        use UninstallEvent::*;
        match event {
            Launching {
                target,
                index,
                total,
                mode,
            } => {
                let mut attempts = self
                    .entries
                    .iter()
                    .position(|j| j.target.app_id == target.app_id)
                    .map(|i| self.entries.remove(i).attempts)
                    .unwrap_or_default();
                attempts.push(mode);
                self.entries.push(Job {
                    target: *target,
                    phase: Phase::Launching,
                    status: format!("{index} / {total} · {}", mode.label()),
                    attempts,
                    pid: None,
                    code: None,
                    next: None,
                    checks: 0,
                });
            }
            Launched { app_id, pid } => {
                if let Some(job) = self.find(&app_id) {
                    job.pid = Some(pid);
                    job.phase = Phase::Running;
                    job.status = format!("제거 프로그램 실행 중 · PID {pid}");
                }
            }
            Exited { app_id, code } => {
                if let Some(job) = self.find(&app_id) {
                    job.code = code;
                    job.phase = Phase::Verifying;
                    job.next = Some(Instant::now());
                    job.status = format!(
                        "종료 코드 {} · Windows 목록 확인 중",
                        code.map_or_else(|| "-".into(), |c| c.to_string())
                    );
                }
            }
            Failed {
                app_id,
                message,
                elevation_required,
            } => {
                if let Some(job) = self.find(&app_id) {
                    job.phase = Phase::Failed;
                    job.status = if elevation_required {
                        format!("관리자 권한 필요 · {message}")
                    } else {
                        message
                    };
                }
            }
            Done => self.running = false,
        }
    }
    fn find(&mut self, id: &str) -> Option<&mut Job> {
        self.entries
            .iter_mut()
            .rev()
            .find(|j| j.target.app_id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed_app::InstalledApp;
    #[test]
    fn preserves_large_batches_and_ignores_stale_or_incomplete_scans() {
        let mut jobs = Jobs::default();
        let before = Instant::now();
        for index in 1..=20 {
            let app = InstalledApp::new(
                index.to_string(),
                "Demo".into(),
                None,
                None,
                None,
                None,
                None,
                "msiexec.exe /X{demo}".into(),
                String::new(),
                false,
                false,
            );
            jobs.handle(UninstallEvent::Launching {
                target: Box::new((&app).into()),
                index,
                total: 20,
                mode: UninstallAttemptMode::Default,
            });
            jobs.handle(UninstallEvent::Exited {
                app_id: app.id,
                code: Some(1),
            });
        }
        assert_eq!(jobs.entries.len(), 20);
        let job = &mut jobs.entries[0];
        job.verify(before - Duration::from_secs(1), Some(false));
        assert_eq!(job.checks, 0);
        job.verify(Instant::now(), None);
        assert_eq!(job.phase, Phase::Verifying);
        job.verify(job.next.unwrap(), Some(false));
        assert_eq!(job.phase, Phase::Removed);
        assert!(job.next.is_none());
    }
}
