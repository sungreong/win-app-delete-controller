mod dialogs;
mod maintenance_panel;
mod style;
mod table;
#[cfg(test)]
mod tests;

use crate::{
    app_sort::SortKey,
    catalog::{Catalog, FILTERS},
    installed_app::format_size,
    jobs::{Jobs, Phase},
    launch::Open,
    scanner::scan_installed_apps,
    settings::AppSettings,
    uninstaller::{
        UninstallAttemptMode, UninstallEvent, UninstallReadiness, UninstallTarget,
        spawn_uninstall_queue,
    },
};
use eframe::egui::{self, Color32, Label, RichText, ScrollArea, Vec2};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};
pub use style::configure_visuals;
use style::*;

struct ScanResult {
    catalog: Catalog,
    registered: std::collections::HashSet<String>,
    unreadable: usize,
}
struct PendingScan {
    started: Instant,
    rx: Receiver<Result<ScanResult, String>>,
}
struct Review {
    targets: Vec<UninstallTarget>,
    mode: UninstallAttemptMode,
    off_page: usize,
}

pub struct DeleteControllerApp {
    catalog: Catalog,
    settings: AppSettings,
    saved: AppSettings,
    save_at: Option<Instant>,
    settings_error: Option<String>,
    scan: Option<PendingScan>,
    tx: Sender<UninstallEvent>,
    rx: Receiver<UninstallEvent>,
    review: Option<Review>,
    maintenance: Option<maintenance_panel::Panel>,
    status: String,
    open_notice: Option<(String, Color32, Instant)>,
    jobs: Jobs,
    show_jobs: bool,
    page_index: usize,
    column_weights: [f32; 6],
    scroll_to_top: bool,
}

impl DeleteControllerApp {
    pub fn new() -> Self {
        let mut app = Self::empty(AppSettings::load());
        app.start_scan();
        app
    }
    fn empty(settings: AppSettings) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            saved: settings.clone(),
            settings,
            save_at: None,
            settings_error: None,
            tx,
            rx,
            scan: None,
            catalog: Catalog::default(),
            review: None,
            maintenance: None,
            status: String::new(),
            open_notice: None,
            jobs: Jobs::default(),
            show_jobs: false,
            page_index: 0,
            column_weights: table::COLUMN_WEIGHTS,
            scroll_to_top: false,
        }
    }

    fn start_scan(&mut self) {
        if self.scan.is_some() || self.review.is_some() || self.maintenance.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.scan = Some(PendingScan {
            started: Instant::now(),
            rx,
        });
        std::thread::spawn(move || {
            let result = scan_installed_apps().map(|scan| ScanResult {
                catalog: Catalog::new(scan.apps),
                registered: scan.registered,
                unreadable: scan.unreadable,
            });
            let _ = tx.send(result);
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some((_, _, until)) = &self.open_notice {
            if Instant::now() >= *until {
                self.open_notice = None;
            } else {
                ctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
            }
        }
        while let Ok(event) = self.rx.try_recv() {
            self.jobs.handle(event);
        }
        if let Some(scan) = &self.scan {
            let started = scan.started;
            let result = match scan.rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Err(TryRecvError::Disconnected) => Err("목록을 읽는 작업이 중단되었습니다.".into()),
                Ok(result) => result,
            };
            self.scan = None;
            for job in &mut self.jobs.entries {
                let listed = result.as_ref().ok().and_then(|scan| {
                    if scan.registered.contains(&job.target.app_id) {
                        Some(true)
                    } else if scan.unreadable == 0 {
                        Some(false)
                    } else {
                        None
                    }
                });
                job.verify(started, listed);
            }
            match result {
                Ok(result) => {
                    self.status = if result.unreadable > 0 {
                        format!("등록 정보 {}건을 읽지 못했습니다.", result.unreadable)
                    } else {
                        String::new()
                    };
                    self.catalog.replace(result.catalog, &mut self.settings);
                }
                Err(err) => self.status = err,
            }
        }
        if self.jobs.running {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        if let Some(next) = self.jobs.entries.iter().filter_map(|j| j.next).min() {
            if next <= Instant::now() {
                self.start_scan();
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(next.saturating_duration_since(Instant::now()));
            }
        }
    }

    fn save(&mut self) {
        self.save_at = None;
        if self.settings == self.saved {
            return;
        }
        match self.settings.save() {
            Ok(()) => {
                self.saved = self.settings.clone();
                self.settings_error = None;
            }
            Err(error) => self.settings_error = Some(format!("설정 저장 실패 · {error}")),
        }
    }

    fn reset_filters(&mut self) {
        self.settings.query.clear();
        self.settings.publisher_filter.clear();
        self.settings.uninstall_filter = "selectable".into();
        self.settings.include_system_components = false;
        self.settings.show_no_remove = true;
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let scanning = self.scan.is_some();
        ui.horizontal(|ui| {
            ui.set_height(38.0);
            brand(ui);
            ui.label(RichText::new("설치된 앱").size(24.0).strong());
            ui.add_space(5.);
            ui.label(muted(format!(
                "전체 {}개   ·   제거 가능 {}개   ·   숨김 {}개",
                self.catalog.apps.len(),
                self.catalog.removable_count,
                self.catalog.hidden_count
            )))
            .on_hover_text("전체 등록 항목 기준이며 숨김 앱도 포함합니다.");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("보기 옵션", |ui| {
                    ui.checkbox(&mut self.settings.include_system_components, "숨김 앱 포함");
                    ui.checkbox(
                        &mut self.settings.show_no_remove,
                        "전체 목록에 제거 제한 앱 표시",
                    );
                    ui.checkbox(&mut self.settings.show_details, "선택 상세 펼치기");
                    ui.separator();
                    ui.label(muted("페이지당 앱 수"));
                    for size in [25, 50, 100, 200] {
                        if ui
                            .selectable_value(
                                &mut self.settings.page_size,
                                size,
                                format!("{size}개"),
                            )
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("열 너비 초기화").clicked() {
                        self.column_weights = table::COLUMN_WEIGHTS;
                        ui.close();
                    }
                });
                let refresh = ui
                    .add_enabled(
                        !scanning,
                        egui::Button::new(if scanning {
                            "불러오는 중"
                        } else {
                            "새로고침"
                        }),
                    )
                    .on_hover_text("F5");
                if refresh.clicked()
                    || (self.review.is_none()
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F5)))
                {
                    self.start_scan();
                }
                if scanning {
                    ui.spinner();
                }
            });
        });
        ui.add_space(9.);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 472.).max(180.);
            let id = ui.make_persistent_id("search");
            let focus = self.review.is_none()
                && self.maintenance.is_none()
                && !self.show_jobs
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F));
            let active = ui.memory(|m| m.has_focus(id));
            egui::Frame::new()
                .fill(SURFACE)
                .stroke((1., if active { ACCENT } else { LINE }))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 0))
                .show(ui, |ui| {
                    ui.set_width(width - 22.);
                    search_icon(ui);
                    let response = ui.add_sized(
                        [width - 110., 34.],
                        egui::TextEdit::singleline(&mut self.settings.query)
                            .id(id)
                            .frame(egui::Frame::NONE)
                            .vertical_align(egui::Align::Center)
                            .hint_text("앱 이름, 게시자, 경로로 검색"),
                    );
                    if focus {
                        response.request_focus();
                    }
                    if self.settings.query.is_empty() {
                        ui.label(muted("Ctrl+F").size(12.));
                    } else if ui.small_button("지우기").clicked()
                        || (active && ui.input(|i| i.key_pressed(egui::Key::Escape)))
                    {
                        self.settings.query.clear();
                        response.request_focus();
                    }
                });
            let publisher = &mut self.settings.publisher_filter;
            egui::ComboBox::from_id_salt("publisher")
                .width(150.)
                .truncate()
                .selected_text(if publisher.is_empty() {
                    "모든 게시자"
                } else {
                    publisher.as_str()
                })
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(publisher.is_empty(), "모든 게시자")
                        .clicked()
                    {
                        publisher.clear();
                    }
                    for p in &self.catalog.publishers {
                        if ui
                            .selectable_label(p.eq_ignore_ascii_case(publisher), p)
                            .clicked()
                        {
                            publisher.clone_from(p);
                        }
                    }
                })
                .response
                .on_hover_text("게시자 필터");
            let filter = &mut self.settings.uninstall_filter;
            egui::ComboBox::from_id_salt("filter")
                .width(108.)
                .selected_text(
                    FILTERS
                        .iter()
                        .find(|(v, _)| v == filter)
                        .unwrap_or(&FILTERS[0])
                        .1,
                )
                .show_ui(ui, |ui| {
                    for (value, label) in FILTERS {
                        ui.selectable_value(filter, value.to_owned(), label);
                    }
                })
                .response
                .on_hover_text("제거 상태 필터");
            let sort = &mut self.settings.sort;
            let arrow = if sort.descending { "↓" } else { "↑" };
            egui::ComboBox::from_id_salt("sort")
                .width(102.)
                .selected_text(format!("{} {arrow}", sort.key.label()))
                .show_ui(ui, |ui| {
                    for key in SortKey::ALL {
                        if ui.selectable_label(sort.key == key, key.label()).clicked() {
                            *sort = key.default_sort();
                        }
                    }
                    ui.separator();
                    if ui
                        .button(format!("{} · 방향 전환", sort.direction_label()))
                        .clicked()
                    {
                        sort.descending = !sort.descending;
                    }
                })
                .response
                .on_hover_text("정렬 기준과 방향");
            if ui
                .add_sized(
                    [ui.available_width().max(64.), 32.],
                    egui::Button::new("초기화"),
                )
                .on_hover_text("검색어와 필터 초기화")
                .clicked()
            {
                self.reset_filters();
            }
        });
    }

    fn footer(&mut self, ui: &mut egui::Ui, page: &[usize], total: usize) {
        let size = self.settings.page_size;
        let pages = total.div_ceil(size).max(1);
        let old = self.page_index;
        ui.horizontal(|ui| {
            ui.set_height(34.);
            let start = size * old;
            if let Some((message, color, _)) = &self.open_notice {
                ui.add_sized(
                    [ui.available_width().min(460.), 26.],
                    Label::new(RichText::new(message).color(*color)).truncate(),
                )
                .on_hover_text(message);
            } else if let Some(error) = self
                .settings_error
                .as_ref()
                .or_else(|| (!self.status.is_empty()).then_some(&self.status))
            {
                ui.add_sized(
                    [ui.available_width().min(350.), 26.],
                    Label::new(RichText::new(error).color(AMBER)).truncate(),
                )
                .on_hover_text(error);
            } else {
                ui.label(muted(if total == 0 {
                    "검색 결과 없음".into()
                } else {
                    format!("{}–{} / {total}개", start + 1, start + page.len())
                }));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (label, index) in [
                    ("끝", pages - 1),
                    ("다음", (old + 1).min(pages - 1)),
                    ("이전", old.saturating_sub(1)),
                    ("처음", 0),
                ] {
                    if label == "이전" {
                        ui.label(format!("{} / {pages}", old + 1));
                    }
                    if ui
                        .add_enabled(index != old, egui::Button::new(label))
                        .clicked()
                    {
                        self.page_index = index;
                    }
                }
            });
        });
        if old != self.page_index {
            self.scroll_to_top = true;
            ui.ctx().request_repaint();
        }
        let count = self.catalog.selected.len();
        let outside = count
            - page
                .iter()
                .filter(|&&i| self.catalog.selected.contains(&self.catalog.apps[i].id))
                .count();
        let mut kb = 0u64;
        let mut unknown = 0;
        for app in self.catalog.selected_apps() {
            if let Some(n) = app.estimated_size_kb {
                kb += u64::from(n);
            } else {
                unknown += 1;
            }
        }
        egui::Frame::new()
            .fill(SURFACE)
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(36.);
                    if count == 0 {
                        ui.label(muted("앱을 선택하거나 오른쪽 상태를 눌러 진단하세요."));
                    } else {
                        ui.label(
                            RichText::new(format!("{count}개 선택"))
                                .color(ACCENT)
                                .strong(),
                        );
                        if outside > 0 {
                            ui.colored_label(AMBER, format!("화면 밖 {outside}개"));
                        }
                        if unknown < count {
                            ui.label(muted(format!(
                                "약 {}{}",
                                format_size(kb),
                                if unknown > 0 { "+" } else { "" }
                            )))
                            .on_hover_text(
                                "등록된 예상 크기의 합계입니다. 크기를 알 수 없는 앱은 제외합니다.",
                            );
                        }
                        if ui
                            .selectable_label(self.settings.show_details, "상세")
                            .clicked()
                        {
                            self.settings.show_details = !self.settings.show_details;
                        }
                        if ui.button("선택 해제").clicked() {
                            self.catalog.selected.clear();
                        }
                        if count == 1
                            && outside == 0
                            && !self.settings.show_details
                            && let Some(app) = self.catalog.selected_apps().next()
                        {
                            let folder = ui.available_width() > 480.;
                            open_controls(
                                ui,
                                app,
                                folder,
                                !self.jobs.busy() && self.scan.is_none(),
                                &mut self.open_notice,
                            );
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ready = !self.catalog.selected.is_empty()
                            && !self.jobs.busy()
                            && self.scan.is_none();
                        let review = egui::Button::new(
                            RichText::new("제거 대상 검토")
                                .color(if ready { INK } else { MUTED })
                                .strong(),
                        )
                        .fill(if ready { ACCENT } else { RAISED })
                        .min_size(Vec2::new(136., 36.));
                        if ui.add_enabled(ready, review).clicked() {
                            self.review = Some(Review {
                                targets: self.catalog.targets(),
                                mode: UninstallAttemptMode::Default,
                                off_page: outside,
                            });
                        }
                        if !self.jobs.entries.is_empty()
                            && ui
                                .button(format!("작업 {}건", self.jobs.entries.len()))
                                .clicked()
                        {
                            self.show_jobs = true;
                        }
                    });
                });
            });
    }

    fn screen(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        let before = self.settings.clone();
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(20, 16))
            .show(ui, |ui| {
                self.toolbar(ui);
                ui.add_space(8.);
                let (visible, reset) = self.catalog.results(&self.settings);
                let size = self.settings.page_size;
                let old = self.page_index;
                self.page_index = if reset {
                    0
                } else {
                    old.min(visible.len().saturating_sub(1) / size)
                };
                self.scroll_to_top |= reset || old != self.page_index;
                let start = self.page_index * size;
                let page = &visible[start..(start + size).min(visible.len())];
                let details = self.settings.show_details && !self.catalog.selected.is_empty();
                let height =
                    (ui.available_height() - 102. - if details { 84. } else { 0. }).max(100.);
                self.table(ui, page, height);
                if details {
                    self.details(ui);
                }
                self.footer(ui, page, visible.len());
            });
        self.dialogs(&ctx);
        if before != self.settings
            || (self.saved != self.settings
                && self.save_at.is_none()
                && self.settings_error.is_none())
        {
            self.save_at = Some(Instant::now() + Duration::from_millis(400));
        }
        if let Some(at) = self.save_at {
            if at <= Instant::now() {
                self.save();
            } else {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            }
        }
    }
}
fn open_controls(
    ui: &mut egui::Ui,
    app: &crate::installed_app::InstalledApp,
    folder: bool,
    enabled: bool,
    notice: &mut Option<(String, Color32, Instant)>,
) {
    let info = &app.launch;
    for kind in [Open::App, Open::Folder] {
        if kind == Open::Folder && (!folder || info.path(kind).is_none()) {
            continue;
        }
        let label = if kind == Open::App {
            info.label()
        } else {
            "폴더 열기"
        };
        let button = egui::Button::new(RichText::new(label).color(if kind == Open::App {
            ACCENT
        } else {
            TEXT
        }));
        let available = info.path(kind).is_some();
        let response = ui.add_enabled(enabled && available, button);
        let response = if enabled && available {
            response.on_hover_ui(|ui| {
                ui.strong(&app.display_name);
                ui.label(info.hint(kind));
            })
        } else {
            response.on_disabled_hover_text(if enabled {
                info.hint(kind)
            } else {
                "현재 작업이 끝나면 열 수 있습니다.".into()
            })
        };
        if response.clicked() {
            let (msg, color) = match info.open(kind) {
                Ok(()) => (
                    format!("{} · {label} 요청을 보냈습니다.", app.display_name),
                    GREEN,
                ),
                Err(error) => (format!("{label} 실패 · {error}"), RED),
            };
            *notice = Some((msg, color, Instant::now() + Duration::from_secs(5)));
            ui.ctx().request_repaint();
        }
    }
}

impl eframe::App for DeleteControllerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.screen(ui);
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save();
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        INK.to_normalized_gamma_f32()
    }
}
