use super::*;
use crate::maintenance::{self, Action, Report};
use std::{io, path::PathBuf, process::Command};

enum State {
    Inspect(Receiver<io::Result<Report>>),
    Ready(Report),
    Confirm(Action),
    Running(Receiver<io::Result<PathBuf>>),
    Done(PathBuf),
    Failed(String),
}

pub(super) struct Panel {
    target: UninstallTarget,
    list_only: bool,
    removed: bool,
    state: State,
}

fn worker<T: Send + 'static>(
    task: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Receiver<io::Result<T>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(task());
    });
    rx
}

impl Panel {
    pub(super) fn new(target: UninstallTarget, removed: bool) -> Self {
        let copy = target.clone();
        Self {
            target,
            list_only: false,
            removed,
            state: State::Inspect(worker(move || maintenance::inspect(&copy, removed))),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let next = match &self.state {
            State::Inspect(rx) => rx.try_recv().map(|r| r.map(State::Ready)),
            State::Running(rx) => rx.try_recv().map(|r| r.map(State::Done)),
            _ => return,
        };
        match next {
            Ok(Ok(s)) => self.state = s,
            Ok(Err(e)) => self.state = State::Failed(e.to_string()),
            Err(TryRecvError::Disconnected) => {
                self.state = State::Failed("작업이 중단되었습니다. 목록을 새로고침하세요.".into())
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(80)),
        }
    }
}

fn describe(action: &Action) -> (&'static str, &'static str) {
    match action {
        Action::Vendor => (
            "제작사 제거기 검토",
            "일괄 실행과 관리자 재시도에서 제외됩니다.",
        ),
        Action::Orphan => (
            "목록에서만 정리",
            "등록 키를 .reg 파일로 백업한 뒤 목록에서 지웁니다. 앱과 파일은 그대로 남습니다.",
        ),
        Action::Quarantine(_) => (
            "설치 폴더 격리",
            "앱 전용 폴더 전체를 백업 위치로 옮깁니다. 앱을 실행할 수 없게 되며 이 폴더의 사용자 파일도 함께 이동합니다. 서비스와 바로가기는 남을 수 있습니다.",
        ),
        Action::Cache(_) => (
            "캐시 격리",
            "이 폴더만 백업 위치로 옮깁니다. 다른 앱도 사용 중인지 경로를 확인하세요.",
        ),
    }
}

impl DeleteControllerApp {
    pub(super) fn maintenance_dialog(&mut self, ctx: &egui::Context) {
        let Some(panel) = &mut self.maintenance else {
            return;
        };
        panel.poll(ctx);
        let t = &panel.target;
        let mut close = false;
        let mut review = false;
        let mut choose = None;
        let mut run = false;
        let mut back = false;
        let running = matches!(panel.state, State::Running(_));
        let modal=egui::Modal::new("maintenance".into()).frame(super::dialogs::modal_frame()).show(ctx,|ui|{
            ui.set_width((ctx.content_rect().width()-90.).min(640.));
            ui.horizontal(|ui|{
                ui.heading(if panel.removed{"잔여 폴더 검사"}else{"진단 및 정리"});
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    close=ui.add_enabled(!running,egui::Button::new("닫기")).clicked();
                });
            });
            ui.add(Label::new(RichText::new(&t.name).strong().size(16.).color(ACCENT)).truncate()).on_hover_text(&t.name);
            ui.separator();
            ScrollArea::vertical().id_salt("maintenance-body").max_height((ctx.content_rect().height()-196.).max(100.)).show(ui,|ui|{
                match &panel.state{
                    State::Ready(report)=>{
                        if !report.note.is_empty(){ui.label(&report.note);}
                        if !panel.removed{
                            if let Some(app)=self.catalog.get(&t.app_id){
                                ui.horizontal(|ui|{
                                    open_controls(ui,app,true,!self.jobs.busy() && self.scan.is_none(),&mut self.open_notice);
                                });
                                if let Some((msg,color,_))=&self.open_notice{ui.colored_label(*color,msg);}
                            }
                            ui.label(muted("등록된 제거 명령"));
                            ui.monospace(if t.raw_command.is_empty(){"등록된 명령 없음"}else{&t.raw_command});
                            if t.assessment.status==UninstallReadiness::Recovered{
                                ui.colored_label(GREEN,"복구된 실행 경로 · 등록 정보 변경 없음");
                                ui.monospace(&t.command);
                            }
                            ui.label(muted("Windows 등록 위치"));
                            ui.monospace(&t.app_id);
                            if ui.button("진단 정보 복사").clicked(){
                                ctx.copy_text(format!("{}\n{}\n{}\n{}\n{}",t.name,report.note,t.app_id,t.raw_command,t.command));
                            }
                        }
                        for action in &report.actions{
                            ui.separator();
                            let (title,detail)=describe(action);
                            if let Action::Cache(path)|Action::Quarantine(path)=action{ui.monospace(path.display().to_string());}
                            ui.label(muted(detail));
                            if ui.button(title).clicked(){choose=Some(action.clone());}
                        }
                        if !panel.removed && t.assessment.is_selectable() && !t.restricted{
                            ui.separator();
                            review=ui.button("이 앱만 제거 검토").clicked();
                        }
                        if !panel.removed && report.actions.is_empty() && (!t.assessment.is_selectable()||t.restricted){
                            ui.label(muted("이 항목에 적용할 수 있는 자동 정리 작업이 없습니다."));
                        }
                    }
                    State::Confirm(action)=>{
                        let (title,detail)=describe(action);
                        ui.colored_label(AMBER,title);
                        ui.label(detail);
                        match action{
                            Action::Orphan=>{if t.app_id.starts_with("hklm\\"){ui.colored_label(RED,"이 PC의 모든 사용자 목록에서 사라집니다.");}ui.monospace(&t.app_id);ui.label("이미 제거된 항목인지 확인하세요. 복원하려면 백업된 registration.reg를 검토한 뒤 가져오세요.");}
                            Action::Cache(path)|Action::Quarantine(path)=>{
                                ui.monospace(path.display().to_string());
                                ui.label("앱을 종료한 뒤 진행하세요. 백업에 보관되므로 디스크 공간은 바로 늘어나지 않습니다.");
                            }
                            Action::Vendor=>{}
                        }
                        if let Ok(path)=maintenance::backup_root(){ui.label(muted(format!("백업 위치 · {}",path.display())));}
                    }
                    State::Done(dest)=>{
                        ui.colored_label(GREEN,"정리 완료 · 백업을 보관했습니다.");
                        ui.monospace(dest.display().to_string());
                        ui.label("폴더는 original-path.txt에 적힌 원래 위치로 되돌릴 수 있습니다. 등록 정보는 registration.reg를 검토한 뒤 가져오세요.");
                        if ui.button("백업 폴더 열기").clicked(){
                            let explorer=PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join("explorer.exe");
                            if Command::new(explorer).arg(dest).spawn().is_err(){ctx.copy_text(dest.display().to_string());}
                        }
                        if ui.button("백업 경로 복사").clicked(){ctx.copy_text(dest.display().to_string());}
                    }
                    State::Failed(msg)=>{ui.colored_label(RED,msg);}
                    State::Inspect(_)|State::Running(_)=>{ui.spinner();ui.label(if running{"백업 및 정리 중…"}else{"등록 정보와 폴더 확인 중…"});}
                }
            });
            if matches!(panel.state,State::Confirm(_)){
                ui.separator();
                ui.horizontal(|ui|{
                    back=ui.button("취소").clicked();
                    run=ui.add(egui::Button::new(RichText::new("백업 후 정리").color(INK).strong()).fill(RED)).clicked();
                });
            }
        });
        if (close || modal.should_close()) && !running {
            let refresh = matches!(panel.state, State::Done(_) | State::Failed(_));
            if panel.list_only && matches!(panel.state, State::Done(_)) {
                self.jobs.mark_unlisted(&t.app_id);
            }
            self.maintenance = None;
            if refresh {
                self.start_scan();
            }
        } else if review || choose == Some(Action::Vendor) {
            self.review = Some(Review {
                targets: vec![t.clone()],
                mode: if t.restricted {
                    UninstallAttemptMode::Direct
                } else {
                    UninstallAttemptMode::Default
                },
                off_page: 0,
            });
            self.maintenance = None;
        } else if let Some(action) = choose {
            panel.state = State::Confirm(action);
        } else if back {
            *panel = Panel::new(t.clone(), panel.removed);
        } else if run && let State::Confirm(action) = &panel.state {
            panel.list_only = *action == Action::Orphan;
            let (t, removed, action) = (t.clone(), panel.removed, action.clone());
            panel.state = State::Running(worker(move || maintenance::apply(&t, removed, &action)));
        }
    }
}
