use super::*;
use egui::{Align, Rect, pos2, vec2};
const ROW_HEIGHT: f32 = 44.;
const SELECT_WIDTH: f32 = 36.;
const SCROLL_GUTTER: f32 = 10.;
const COLUMN_MIN_WIDTHS: [f32; 6] = [158., 100., 76., 76., 96., 111.];
pub(super) const COLUMN_WEIGHTS: [f32; 6] = [0.51, 0.25, 0.1, 0.04, 0.05, 0.05];

#[derive(Clone, Copy, Debug)]
struct TableLayout {
    width: f32,
    columns: [f32; 6],
    can_resize: bool,
}

impl TableLayout {
    fn new(width: f32, item_spacing: f32, weights: [f32; 6]) -> Self {
        let available = (width - SELECT_WIDTH - SCROLL_GUTTER - item_spacing * 6.0).max(0.0);
        let minimum: f32 = COLUMN_MIN_WIDTHS.iter().sum();
        let extra = available - minimum;
        Self {
            width,
            columns: std::array::from_fn(|index| {
                if extra >= 0.0 {
                    COLUMN_MIN_WIDTHS[index] + extra * weights[index]
                } else {
                    COLUMN_MIN_WIDTHS[index] * (available / minimum)
                }
            }),
            can_resize: extra > 0.0,
        }
    }
}

impl TableLayout {
    fn cells(&self, row: Rect) -> [Rect; 6] {
        let mut x = row.left() + SELECT_WIDTH + 8.;
        self.columns.map(|width| {
            let cell = Rect::from_min_size(pos2(x, row.top()), vec2(width, row.height()));
            x += width + 8.;
            cell
        })
    }
}
impl DeleteControllerApp {
    pub(super) fn table(&mut self, ui: &mut egui::Ui, page: &[usize], height: f32) {
        let frame = egui::Frame::new()
            .fill(SURFACE)
            .stroke((1., LINE))
            .corner_radius(11);
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.visuals_mut().clip_rect_margin = 0.;
            {
                let widget = &mut ui.visuals_mut().widgets.inactive;
                widget.bg_stroke = (1., Color32::from_rgb(105, 127, 157)).into();
                widget.corner_radius = 4.into();
            }
            let layout = TableLayout::new(ui.available_width(), 8., self.column_weights);
            let (header, _) = ui.allocate_exact_size(vec2(layout.width, 40.), egui::Sense::hover());
            ui.painter().rect_filled(
                header,
                egui::CornerRadius {
                    nw: 10,
                    ne: 10,
                    sw: 0,
                    se: 0,
                },
                RAISED,
            );
            let (mut total, mut checked) = (0, 0);
            for &i in page {
                let a = &self.catalog.apps[i];
                if a.selectable() {
                    total += 1;
                    checked += usize::from(self.catalog.selected.contains(&a.id));
                }
            }
            let mut all = total != 0 && checked == total;
            let check =
                Rect::from_center_size(header.left_center() + vec2(22., 0.), vec2(28., 32.));
            let response = ui
                .scope_builder(egui::UiBuilder::new().max_rect(check), |ui| {
                    ui.add_enabled_ui(total > 0, |ui| {
                        ui.put(
                            check,
                            egui::Checkbox::without_text(&mut all)
                                .indeterminate(checked > 0 && checked < total),
                        )
                    })
                    .inner
                })
                .inner
                .on_hover_text("현재 페이지의 제거 가능한 앱 모두 선택 또는 해제");
            if response.changed() {
                for &i in page {
                    let a = &self.catalog.apps[i];
                    if all && a.selectable() {
                        self.catalog.selected.insert(a.id.clone());
                    } else {
                        self.catalog.selected.remove(&a.id);
                    }
                }
            }
            for (column, (key, rect)) in SortKey::ALL
                .into_iter()
                .zip(layout.cells(header))
                .enumerate()
            {
                let sort = self.settings.sort;
                let active = sort.key == key;
                let text = if active {
                    format!(
                        "{} {}",
                        key.label(),
                        if sort.descending { "↓" } else { "↑" }
                    )
                } else {
                    key.label().to_owned()
                };
                let response =
                    ui.interact(rect, ui.id().with(("sort", column)), egui::Sense::click());
                let color = if active {
                    ACCENT
                } else if response.hovered() {
                    TEXT
                } else {
                    MUTED
                };
                let anchor = match column {
                    0 | 1 => egui::Align2::LEFT_CENTER,
                    3 => egui::Align2::RIGHT_CENTER,
                    _ => egui::Align2::CENTER_CENTER,
                };
                ui.painter().text(
                    anchor.pos_in_rect(&rect),
                    anchor,
                    text,
                    egui::FontId::proportional(13.),
                    color,
                );
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("클릭하여 정렬 · 경계를 끌어 너비 조절")
                    .clicked()
                {
                    if active {
                        self.settings.sort.descending = !sort.descending;
                    } else {
                        self.settings.sort = key.default_sort();
                    }
                }
                if layout.can_resize && column < 5 {
                    ui.painter().vline(
                        rect.right() + 4.,
                        rect.top() + 13. ..=rect.bottom() - 13.,
                        (1., LINE),
                    );
                    self.column_resize_handle(ui, rect, layout, column);
                }
            }
            let body = height - 42.;
            if page.is_empty() {
                ui.allocate_ui_with_layout(
                    vec2(layout.width, body),
                    egui::Layout::top_down(Align::Center),
                    |ui| {
                        ui.set_min_height(body);
                        ui.add_space((body * 0.5 - 42.).max(0.));
                        if self.scan.is_some() {
                            ui.spinner();
                            ui.label("앱 목록을 불러오는 중입니다.");
                        } else {
                            ui.label(
                                RichText::new("조건에 맞는 앱이 없습니다")
                                    .size(17.)
                                    .strong(),
                            );
                            ui.add_space(9.);
                            if ui.button("검색어와 필터 초기화").clicked() {
                                self.reset_filters();
                            }
                        }
                    },
                );
                return;
            }
            let mut scroll = ScrollArea::vertical()
                .id_salt("apps")
                .max_height(body)
                .auto_shrink([false; 2]);
            if std::mem::take(&mut self.scroll_to_top) {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show_rows(ui, ROW_HEIGHT, page.len(), |ui, rows| {
                for i in rows {
                    self.app_row(ui, page[i], layout);
                }
            });
        });
    }
    fn app_row(&mut self, ui: &mut egui::Ui, index: usize, layout: TableLayout) {
        let app = &self.catalog.apps[index];
        let can = app.selectable();
        let mut selected = self.catalog.selected.contains(&app.id);
        let (row, _) = ui.allocate_exact_size(
            vec2(layout.width - SCROLL_GUTTER, ROW_HEIGHT),
            egui::Sense::hover(),
        );
        let hover = ui.rect_contains_pointer(row);
        if selected || hover {
            ui.painter()
                .rect_filled(row, 5., if selected { SELECTED } else { RAISED });
        }
        if selected {
            ui.painter().vline(
                row.left() + 1.5,
                row.top() + 7. ..=row.bottom() - 7.,
                (3., ACCENT),
            );
        }
        ui.painter().hline(
            row.left() + 12. ..=row.right(),
            row.bottom() - 0.5,
            (1., LINE),
        );
        let rect = Rect::from_center_size(row.left_center() + vec2(22., 0.), vec2(28., 32.));
        let changed = ui
            .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.add_enabled_ui(can, |ui| {
                    ui.put(rect, egui::Checkbox::without_text(&mut selected))
                })
                .inner
            })
            .inner
            .changed();
        let [mut name, publisher, version, size, date, state] = layout.cells(row);
        let color = [
            ACCENT,
            GREEN,
            AMBER,
            Color32::from_rgb(194, 163, 255),
            Color32::from_rgb(247, 158, 196),
        ][app
            .display_name
            .bytes()
            .fold(0usize, |n, b| (n + usize::from(b)) % 5)];
        let tile = Rect::from_center_size(name.left_center() + vec2(14., 0.), Vec2::splat(28.));
        ui.painter()
            .rect_filled(tile, 8., color.gamma_multiply(0.14));
        let letter = app
            .display_name
            .chars()
            .next()
            .unwrap_or('?')
            .to_ascii_uppercase();
        ui.painter().text(
            tile.center(),
            egui::Align2::CENTER_CENTER,
            letter,
            egui::FontId::proportional(16.),
            color,
        );
        name.min.x += 37.;
        let title = if app.is_system_component {
            format!("{} · 숨김", app.display_name)
        } else {
            app.display_name.clone()
        };
        let name_response = cell(
            ui,
            name,
            Align::LEFT,
            RichText::new(title).color(if can { TEXT } else { MUTED }),
            true,
        )
        .on_hover_ui(|ui| {
            ui.strong(&app.display_name);
            ui.label(app.location_text());
            ui.label(&app.registry_path);
            ui.monospace(&app.uninstall_string);
        });
        if name_response.clicked() && can {
            selected = !selected;
        }
        if changed || name_response.clicked() && can {
            if selected {
                self.catalog.selected.insert(app.id.clone());
            } else {
                self.catalog.selected.remove(&app.id);
            }
        }
        cell(
            ui,
            publisher,
            Align::LEFT,
            muted(app.publisher_text()),
            false,
        )
        .on_hover_text(app.publisher_text());
        cell(
            ui,
            version,
            Align::Center,
            muted(app.version_text()).size(13.),
            false,
        )
        .on_hover_text(app.version_text());
        cell(
            ui,
            size,
            Align::RIGHT,
            RichText::new(app.size_text()).size(13.),
            false,
        )
        .on_hover_ui(|ui| {
            ui.label(app.estimated_size_kb.map_or_else(
                || "등록된 크기 없음".to_owned(),
                |n| format!("예상 크기 {n} KB"),
            ));
        });
        cell(
            ui,
            date,
            Align::Center,
            muted(app.install_date_text()).size(13.),
            false,
        )
        .on_hover_ui(|ui| {
            ui.label(format!(
                "Windows 등록값 · {}",
                app.raw_install_date.as_deref().unwrap_or("-")
            ));
            ui.label("MSI 앱은 패치나 복구 날짜일 수 있습니다.");
        });
        let assessment = &app.prepared.assessment;
        let (label, color, hint) = if app.no_remove {
            (
                "제거 제한",
                AMBER,
                "Windows에 제거 제한으로 등록된 앱입니다.",
            )
        } else {
            let color = match assessment.status {
                UninstallReadiness::Verified => GREEN,
                UninstallReadiness::Recovered => ACCENT,
                UninstallReadiness::NeedsShell => AMBER,
                UninstallReadiness::Unsupported => RED,
            };
            (assessment.label(), color, assessment.detail.as_str())
        };
        let pill = Rect::from_center_size(
            state.center(),
            vec2(if label.chars().count() > 5 { 100. } else { 86. }, 24.),
        );
        ui.painter()
            .rect_filled(pill, 12., color.gamma_multiply(0.10));
        ui.painter()
            .circle_filled(pill.left_center() + vec2(12., 0.), 3., color);
        ui.painter().text(
            state.center() + vec2(6., 0.),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(13.),
            color,
        );
        let available = self.scan.is_none() && !self.jobs.busy();
        let clicked = ui
            .interact(state, ui.id().with(("state", index)), egui::Sense::click())
            .on_hover_cursor(if available {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::Wait
            })
            .on_hover_ui(|ui| {
                ui.label(hint);
                ui.colored_label(
                    ACCENT,
                    if available {
                        "클릭하여 진단 및 정리"
                    } else {
                        "작업이 끝나면 진단할 수 있습니다."
                    },
                );
            })
            .clicked();
        if available && (clicked || (!can && name_response.clicked())) {
            self.maintenance = Some(maintenance_panel::Panel::new(
                UninstallTarget::from(app),
                false,
            ));
        }
    }
    fn column_resize_handle(
        &mut self,
        ui: &mut egui::Ui,
        left_rect: egui::Rect,
        layout: TableLayout,
        column: usize,
    ) {
        let center = left_rect.right() + ui.spacing().item_spacing.x / 2.0;
        let handle_rect = egui::Rect::from_center_size(
            egui::pos2(center, left_rect.center().y),
            Vec2::new(ui.spacing().item_spacing.x, left_rect.height()),
        );
        let id = ui.make_persistent_id(("column_resize", column));
        let response = ui.interact(handle_rect, id, egui::Sense::drag());
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            ui.painter().vline(
                center,
                handle_rect.y_range(),
                egui::Stroke::new(1.0, ACCENT),
            );
        }
        if response.dragged() {
            let delta = ui.input(|input| input.pointer.delta().x);
            let mut widths = layout.columns;
            let left_extra = (widths[column] - COLUMN_MIN_WIDTHS[column]).max(0.0);
            let right_extra = (widths[column + 1] - COLUMN_MIN_WIDTHS[column + 1]).max(0.0);
            let applied = delta.clamp(-left_extra, right_extra);
            widths[column] += applied;
            widths[column + 1] -= applied;

            let minimum: f32 = COLUMN_MIN_WIDTHS.iter().sum();
            let extra = widths.iter().sum::<f32>() - minimum;
            if extra > 0.0 {
                self.column_weights = std::array::from_fn(|index| {
                    (widths[index] - COLUMN_MIN_WIDTHS[index]).max(0.0) / extra
                });
                ui.ctx().request_repaint();
            }
        }
    }
}
fn cell(
    ui: &mut egui::Ui,
    rect: Rect,
    align: Align,
    label: RichText,
    click: bool,
) -> egui::Response {
    let layout = match align {
        Align::LEFT => egui::Layout::left_to_right(Align::Center),
        Align::RIGHT => egui::Layout::right_to_left(Align::Center),
        _ => egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), |ui| {
        let sense = if click {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        ui.add(Label::new(label).truncate().sense(sense))
    })
    .inner
}
