use eframe::egui::{self, Color32, RichText, Vec2, vec2};

pub const INK: Color32 = Color32::from_rgb(14, 19, 29);
pub const SURFACE: Color32 = Color32::from_rgb(24, 31, 45);
pub const RAISED: Color32 = Color32::from_rgb(35, 45, 63);
pub const LINE: Color32 = Color32::from_rgb(49, 61, 80);
pub const ACCENT: Color32 = Color32::from_rgb(125, 192, 255);
pub const MUTED: Color32 = Color32::from_rgb(166, 181, 204);
pub const TEXT: Color32 = Color32::from_rgb(236, 241, 252);
pub const GREEN: Color32 = Color32::from_rgb(105, 220, 183);
pub const AMBER: Color32 = Color32::from_rgb(251, 196, 113);
pub const RED: Color32 = Color32::from_rgb(255, 146, 154);
pub const SELECTED: Color32 = Color32::from_rgb(31, 57, 86);
pub fn muted(label: impl Into<String>) -> RichText {
    RichText::new(label).color(MUTED)
}

pub fn configure_visuals(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = INK;
    v.window_fill = SURFACE;
    v.window_stroke = (1., LINE).into();
    v.window_corner_radius = 12.into();
    v.extreme_bg_color = INK;
    v.faint_bg_color = SURFACE;
    v.widgets.noninteractive.bg_stroke = (1., LINE).into();
    v.widgets.noninteractive.fg_stroke.color = TEXT;
    v.weak_text_color = Some(MUTED);
    for (w, fill) in [
        (&mut v.widgets.inactive, RAISED),
        (&mut v.widgets.hovered, LINE),
        (&mut v.widgets.active, SELECTED),
        (&mut v.widgets.open, SELECTED),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = 7.into();
        w.fg_stroke.color = TEXT;
        w.bg_stroke = egui::Stroke::NONE;
        w.expansion = 0.;
    }
    v.selection.bg_fill = SELECTED;
    v.selection.stroke = (1.6, ACCENT).into();
    ctx.set_visuals(v);
    let mut s = (*ctx.global_style()).clone();
    s.spacing.item_spacing = vec2(8., 5.);
    s.spacing.button_padding = vec2(10., 5.);
    s.spacing.interact_size = vec2(32., 32.);
    s.spacing.icon_width = 17.;
    for key in [egui::TextStyle::Body, egui::TextStyle::Button] {
        s.text_styles.insert(key, egui::FontId::proportional(14.));
    }
    ctx.set_global_style(s);
}

pub fn brand(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(34.), egui::Sense::hover());
    ui.painter().rect_filled(r, 10., SELECTED);
    for (i, color) in [ACCENT, ACCENT, ACCENT, GREEN].into_iter().enumerate() {
        let p = r.min + vec2(7. + 11. * (i % 2) as f32, 7. + 11. * (i / 2) as f32);
        let tile = egui::Rect::from_min_size(p, Vec2::splat(8.5));
        if i == 3 {
            ui.painter().circle_filled(tile.center(), 4.4, color);
        } else {
            ui.painter().rect_filled(tile, 2., color);
        }
    }
}
pub fn search_icon(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(17.), egui::Sense::hover());
    let c = r.center() - Vec2::splat(1.5);
    ui.painter().circle_stroke(c, 5.5, (1.6, MUTED));
    ui.painter()
        .line_segment([c + Vec2::splat(4.), r.max - Vec2::splat(1.)], (1.6, MUTED));
}
