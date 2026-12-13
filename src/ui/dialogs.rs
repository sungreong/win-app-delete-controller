use super::*;
impl DeleteControllerApp {
    pub(super) fn details(&mut self, ui: &mut egui::Ui) {
        ScrollArea::vertical()
            .id_salt("selected")
            .auto_shrink([false; 2])
            .max_height(79.)
            .show(ui, |ui| {
                for app in self.catalog.selected_apps() {
                    ui.horizontal(|ui| {
                        let w = ui.available_width() - 224.;
                        for (value, frac) in [
                            (&*app.display_name, 0.34),
                            (app.publisher_text(), 0.23),
                            (app.size_text(), 0.12),
                            (app.location_text(), 0.31),
                        ] {
                            ui.add_sized([w * frac, 22.], Label::new(value).truncate())
                                .on_hover_text(value);
                        }
                        open_controls(
                            ui,
                            app,
                            true,
                            !self.jobs.busy() && self.scan.is_none(),
                            &mut self.open_notice,
                        );
                    });
                }
            });
    }
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        if self.maintenance.is_some() {
            self.maintenance_dialog(ctx);
        } else if let Some(review) = &self.review {
            let mut launch = false;
            let mut cancel = false;
            let modal = egui::Modal::new("review".into())
                .frame(modal_frame())
                .show(ctx, |ui| {
                    ui.set_width((ctx.content_rect().width() - 90.).min(620.));
                    ui.heading(format!("앱 {}개를 제거할까요?", review.targets.len()));
                    ui.label(muted(
                        "Windows에 등록된 제거 프로그램을 순서대로 실행합니다.",
                    ));
                    if review.off_page > 0 {
                        ui.colored_label(
                            AMBER,
                            format!(
                                "현재 페이지 밖에서 선택한 앱 {}개가 포함됩니다.",
                                review.off_page
                            ),
                        );
                    }
                    if review.mode != UninstallAttemptMode::Default {
                        ui.colored_label(AMBER, format!("재시도 방식 · {}", review.mode.label()));
                    }
                    ui.separator();
                    ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 250.).clamp(80., 390.))
                        .show(ui, |ui| {
                            for t in &review.targets {
                                ui.label(RichText::new(&t.name).strong().size(16.));
                                if t.restricted{
                                    ui.colored_label(RED,"제거 제한 항목입니다. 추가 권한 요청 없이 제작사 제거기를 실행합니다.");
                                }
                                if matches!(t.assessment.status, UninstallReadiness::NeedsShell|UninstallReadiness::Recovered) {
                                    ui.colored_label(AMBER, &t.assessment.detail);
                                    if t.assessment.status==UninstallReadiness::Recovered{
                                        ui.label(muted("기존 등록 명령"));
                                        ui.monospace(&t.raw_command);
                                        ui.label(muted("이번에 실행할 명령"));
                                    }
                                } else {
                                    let mode = if review.mode == UninstallAttemptMode::Default {
                                        t.launch_mode.label()
                                    } else {
                                        review.mode.label()
                                    };
                                    ui.label(muted(mode));
                                }
                                ui.monospace(&t.command);
                                if t.command != t.raw_command && t.assessment.status!=UninstallReadiness::Recovered {
                                    egui::CollapsingHeader::new("변환 전 등록 명령")
                                        .id_salt(&t.app_id)
                                        .show(ui, |ui| {
                                            ui.monospace(&t.raw_command);
                                        });
                                }
                                ui.separator();
                            }
                        });
                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            launch = ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("제거 프로그램 실행").color(INK).strong(),
                                    )
                                    .fill(RED)
                                    .min_size(Vec2::new(150., 36.)),
                                )
                                .clicked();
                            cancel = ui.button("취소").clicked();
                        });
                    });
                });
            if cancel || modal.should_close() {
                self.review = None;
            } else if launch && !self.jobs.busy() && self.scan.is_none() {
                let review = self.review.take().unwrap();
                for t in &review.targets {
                    self.catalog.selected.remove(&t.app_id);
                }
                self.jobs.running = true;
                self.show_jobs = true;
                spawn_uninstall_queue(review.targets, review.mode, self.tx.clone());
                ctx.request_repaint();
            }
        } else if self.show_jobs {
            self.job_dialog(ctx);
        }
    }
    fn job_dialog(&mut self, ctx: &egui::Context) {
        let busy = self.jobs.busy() || self.scan.is_some();
        let modal = egui::Modal::new("jobs".into())
            .frame(modal_frame())
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 90.).min(720.));
                ui.horizontal(|ui| {
                    ui.heading("제거 작업");
                    if busy {
                        ui.spinner();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("닫기").clicked() {
                            self.show_jobs = false;
                        }
                        if ui.button("완료 항목 지우기").clicked() {
                            self.jobs.entries.retain(|j| j.phase.active());
                            self.show_jobs = !self.jobs.entries.is_empty() || self.jobs.running;
                        }
                    });
                });
                ui.separator();
                ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 160.).max(100.))
                    .show(ui, |ui| {
                        for job in self.jobs.entries.iter().rev() {
                            let t = &job.target;
                            let color = match job.phase {
                                Phase::Removed => GREEN,
                                Phase::Failed => RED,
                                Phase::StillListed | Phase::Unknown => AMBER,
                                _ => ACCENT,
                            };
                            ui.push_id(&t.app_id, |ui| {
                                ui.horizontal(|ui| {
                                    ui.colored_label(color, job.phase.label());
                                    ui.add_sized(
                                        [ui.available_width() - 110., 30.],
                                        Label::new(&t.name).truncate(),
                                    )
                                    .on_hover_text(&t.name);
                                    if ui.button("진단 복사").clicked() {
                                        ui.ctx().copy_text(job.diagnostic());
                                    }
                                });
                                ui.label(muted(&job.status));
                                if !busy
                                    && job.phase == Phase::Removed
                                    && !t.restricted
                                    && !t.system_component
                                    && ui.button("잔여 폴더 검사").clicked()
                                {
                                    self.maintenance =
                                        Some(maintenance_panel::Panel::new(t.clone(), true));
                                }
                                if !busy
                                    && matches!(job.phase, Phase::StillListed | Phase::Failed)
                                    && let Some(app) = self.catalog.get(&t.app_id)
                                    && ui.button("현재 등록 정보 진단").clicked()
                                {
                                    self.maintenance = Some(maintenance_panel::Panel::new(
                                        UninstallTarget::from(app),
                                        false,
                                    ));
                                }
                                if !busy
                                    && matches!(job.phase, Phase::Failed | Phase::StillListed)
                                    && let Some(app) = self.catalog.get(&t.app_id).filter(|a| {
                                        a.selectable()
                                            && a.uninstall_string == t.raw_command
                                            && a.display_name == t.name
                                    })
                                {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("다시 시도");
                                        use UninstallAttemptMode::*;
                                        for mode in [Direct, Shell, ElevatedDirect, ElevatedShell] {
                                            if app.prepared.assessment.status
                                                == UninstallReadiness::Recovered
                                                && mode != Direct
                                            {
                                                continue;
                                            }
                                            if matches!(mode, Direct | ElevatedDirect)
                                                && app.prepared.assessment.status
                                                    == UninstallReadiness::NeedsShell
                                            {
                                                continue;
                                            }
                                            if ui.button(mode.label()).clicked() {
                                                self.review = Some(Review {
                                                    targets: vec![UninstallTarget::from(app)],
                                                    mode,
                                                    off_page: 0,
                                                });
                                            }
                                        }
                                    });
                                }
                                ui.separator();
                            });
                        }
                    });
            });
        if modal.should_close() {
            self.show_jobs = false;
        }
    }
}
pub(super) fn modal_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .inner_margin(20)
        .corner_radius(14)
        .stroke((1., LINE))
}
