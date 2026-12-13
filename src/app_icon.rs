use eframe::egui;

pub const APP_NAME: &str = "앱 제거 관리자";

pub fn window_icon() -> egui::IconData {
    egui::IconData {
        rgba: include_bytes!("../assets/app_icon_256.rgba").to_vec(),
        width: 256,
        height: 256,
    }
}
