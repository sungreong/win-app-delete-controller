use super::*;
use crate::installed_app::InstalledApp;

fn fixture() -> DeleteControllerApp {
    let mut app = DeleteControllerApp::empty(AppSettings::default());
    app.catalog = Catalog::new(
        (0..60)
            .map(|i| {
                InstalledApp::new(
                    format!("id{i}"),
                    format!("Example application with a long name {i:02}"),
                    Some("Example Publisher".into()),
                    Some("1.0".into()),
                    None,
                    Some(u32::MAX),
                    Some("20240229".into()),
                    "msiexec.exe /I{demo}".into(),
                    String::new(),
                    false,
                    false,
                )
            })
            .collect(),
    );
    app
}

#[test]
fn renders_minimum_window_and_preserves_selection_across_filters() {
    let ctx = egui::Context::default();
    configure_visuals(&ctx);
    crate::fonts::configure_korean_fonts(&ctx);
    let mut app = fixture();
    app.catalog.selected.insert("id55".into());
    app.page_index = 1;
    for (query, details) in [("", false), ("example", true), ("missing", false)] {
        app.settings.query = query.into();
        app.settings.show_details = details;
        app.saved = app.settings.clone();
        for _ in 0..2 {
            let size = egui::vec2(860., 520.);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                app.screen(ui);
                assert!(ui.min_rect().right() <= size.x + 1., "{:?}", ui.min_rect());
                assert!(ui.min_rect().bottom() <= size.y + 1., "{:?}", ui.min_rect());
            });
            assert!(!out.shapes.is_empty());
        }
        assert_eq!(app.catalog.targets().len(), 1);
        assert_eq!(app.page_index, usize::from(query.is_empty()));
    }
}

#[test]
fn scan_worker_disconnect_recovers_without_discarding_last_catalog() {
    let mut app = fixture();
    let (tx, rx) = mpsc::channel();
    app.scan = Some(PendingScan {
        started: Instant::now(),
        rx,
    });
    drop(tx);
    app.poll(&egui::Context::default());
    assert!(app.scan.is_none());
    assert_eq!(app.catalog.apps.len(), 60);
    assert!(!app.status.is_empty());
}
