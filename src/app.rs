use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::theme::Settings;

pub const VERSION: &str = "0.2-1.0";
pub const TITLE: &str = "Musicol v0.2-1.0";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub settings: Settings,
    pub volume: f32,
    pub muted: bool,
    pub main_window: Option<[f32; 2]>,
    pub library_dirs: Vec<PathBuf>,
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Musicol")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn log_path() -> PathBuf {
    data_dir().join("musicol.log")
}

fn log_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub fn log_line(message: &str) {
    let _guard = crate::sync::lock(log_lock());
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(meta) = std::fs::metadata(log_path()) {
        if meta.len() > 2 * 1024 * 1024 {
            rotate_log();
        }
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        use std::io::Write;
        let _ = writeln!(file, "{} {}", crate::model::now_secs(), message);
    }
}

pub fn rotate_log() {
    let path = log_path();
    if path.exists() {
        let old = path.with_file_name("musicol.old.log");
        let _ = std::fs::rename(&path, old);
    }
}

pub fn write_crash_log(text: &str) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("crash.log"), text);
}

pub fn apply_priority_once() {}

pub fn load_config() -> Config {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_config(config: &Config) -> std::io::Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    let text = serde_json::to_string_pretty(config).unwrap_or_default();
    std::fs::write(config_path(), text)
}

pub struct App {
    config: Config,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = load_config();
        crate::theme::apply(&config.settings);
        let palette = crate::theme::palette();
        cc.egui_ctx.set_visuals(egui::Visuals {
            panel_fill: palette.bg,
            window_fill: palette.card,
            extreme_bg_color: palette.card,
            override_text_color: Some(palette.text),
            ..egui::Visuals::dark()
        });
        log_line(&format!("запуск {TITLE}"));
        Self { config }
    }

    pub fn plain_path(path: &Path) -> PathBuf {
        let text = path.to_string_lossy();
        PathBuf::from(text.trim_start_matches(r"\\?\").to_string())
    }
}

impl eframe::App for App {
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        let _ = save_config(&self.config);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let palette = crate::theme::palette();
        egui::Frame::central_panel(ui.style()).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.heading(
                    egui::RichText::new("Musicol")
                        .size(34.0)
                        .color(palette.accent),
                );
                ui.label(format!("сборка заново, версия {VERSION}"));
                ui.add_space(18.0);
                ui.label("Каркас собран: уцелевшие модули на месте, потерянные ждут восстановления.");
                ui.add_space(6.0);
                ui.label(format!("данные: {}", data_dir().display()));
            });
        });
    }
}
