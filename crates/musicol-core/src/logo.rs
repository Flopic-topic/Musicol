//! Иконка окна: PNG вшивается в бинарник, egui получает готовые пиксели.

const LOGO: &[u8] = include_bytes!("../../../assets/logo.png");

pub fn window_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(LOGO).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}
