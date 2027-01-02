use std::sync::{OnceLock, RwLock};

use egui::Color32;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub accent: String,
    pub bg: String,
    pub card: String,
    pub text: String,
    pub muted: String,
    pub font: String,
    pub lyrics_size: f32,
    pub row_height: f32,
    pub radius: u8,
    pub close_to_tray: bool,
    pub fade_ms: u32,
    pub spotify_id: String,
    pub spotify_secret: String,
    /// Id расширения, через которое скачиваем; пусто — встроенный загрузчик.
    pub plugin_download: String,
    /// Язык интерфейса: `ru` или `en`.
    pub lang: String,
    /// Ставить следующий трек в очередь заранее: без щели между треками.
    pub gapless: bool,
    /// Устройство вывода звука; пусто — системное по умолчанию.
    pub output_device: String,
    /// WASAPI exclusive: звук напрямую в устройство, мимо микшера Windows.
    pub wasapi_exclusive: bool,
    /// Большой буфер для медленных носителей: HDD, сетевая папка.
    pub big_buffer: bool,
    /// Токен ListenBrainz: открытый скробблинг без платного ключа.
    pub listenbrainz_token: String,
    /// Отправлять прослушивания в ListenBrainz.
    pub listenbrainz_enabled: bool,
    /// Язык интерфейса: `ru` или `en`.
    pub zoom: f32,
    pub sidebar_width: f32,
    pub transport_height: f32,
    pub right_width: f32,
    /// Пользовательские умные плейлисты (правила условий).
    #[serde(default)]
    pub smart_rules: Vec<crate::smart::SmartRule>,
    /// Сдвиг таймкодов караоке по пути к треку, миллисекунды.
    #[serde(default)]
    pub lyrics_offset_ms: std::collections::BTreeMap<String, i64>,
    pub nav_order: Vec<String>,
    pub nav_hidden: Vec<String>,
    pub columns: Vec<String>,
    pub show_rg: bool,
    pub show_eq_button: bool,
    pub show_play_count: bool,
    /// Обложки в списке треков.
    pub show_covers: bool,
    /// Мини-плеер держится поверх остальных окон.
    #[serde(default)]
    pub mini_on_top: bool,
    /// Компактный список: строки ниже, шрифт мельче.
    pub list_compact: bool,
    pub show_path: bool,
    pub gradient_enabled: bool,
    pub gradient_color: String,
    pub gradient_strength: f32,
    pub gradient_length: f32,
    pub gradient_hue: f32,
    pub gradient_contrast: f32,
    pub gradient_targets: Vec<String>,
    /// Градиент по диагонали, а не только сверху вниз.
    pub gradient_diagonal: bool,
    /// Общий масштаб текста поверх масштаба интерфейса.
    pub text_scale: f32,
    /// Искать текст песни автоматически при старте трека.
    pub auto_lyrics: bool,
    /// Когда очередь кончилась, продолжать похожими из библиотеки.
    pub smart_queue: bool,
    /// Кроссфейд между треками, мс: 0 — выключен.
    pub crossfade_ms: u32,
    /// Скругление панелей в пикселях.
    pub panel_radius: f32,
    /// Цвета градиента фона по порядку: от первого к последнему.
    pub gradient_colors: Vec<String>,
    /// Угол линейного градиента в градусах: 0 — сверху вниз.
    pub gradient_angle: f32,
    /// Вид градиента: «Линейный» или «Радиальный».
    pub gradient_kind: String,
    /// Откуда брать цвета: «Свои цвета» или «Под обложку».
    pub gradient_source: String,
    /// Волны на фоне.
    pub waves_enabled: bool,
    /// Сколько лент рисовать.
    pub waves_count: u8,
    /// Толщина лент, проценты от базовой.
    pub waves_thickness: u16,
    /// Прозрачность лент, проценты.
    pub waves_opacity: u8,
    /// Скорость движения, 0 — стоят на месте.
    pub waves_speed: u8,
    /// Цвет волн.
    pub waves_color: String,
    /// Сглаживание волн, 0–100: сколько слоёв размытия рисовать.
    pub waves_smooth: u8,
    /// Яркость волн, 0–200 %.
    pub waves_strength: u16,
    /// Свечение у нижнего края окна.
    pub glow_enabled: bool,
    pub click_plays: bool,
    pub bg_fps_limit: u32,
    pub fps_limit: u32,
    pub gpu_mode: String,
    pub search_threads: u32,
    pub duration_tolerance_s: u32,
    pub search_delay_ms: u32,
    pub list_font: f32,
    pub panel_opacity: u8,
    pub style: String,
    pub start_in_tray: bool,
    pub start_in_background: bool,
    pub autostart: bool,
    pub eq_preset: String,
    /// Буфер звука, мс: меньше — отзывчивее, больше — устойчивее к нагрузке.
    pub audio_buffer_ms: u32,
    /// Приоритет процесса: 0 обычный, 1 ниже, 2 выше.
    pub priority: u8,
    pub seasonal_always: bool,
    pub decor: String,
    /// Показывать сезонные украшения (снег, паутина, салют, сердца).
    #[serde(default = "default_true")]
    pub decor_enabled: bool,
    pub show_cover_source: bool,
    pub src_yandex: bool,
    pub src_ytdlp: bool,
    pub src_musicbrainz: bool,
    pub src_deezer: bool,
    pub src_itunes: bool,
    pub hotkeys: std::collections::BTreeMap<String, String>,
    pub hotkeys_bg: std::collections::BTreeMap<String, String>,
    /// Показывать трек в Discord Rich Presence.
    #[serde(default = "default_true")]
    pub discord_presence: bool,
    /// Проверять новую версию на GitHub при запуске.
    #[serde(default = "default_true")]
    pub auto_update_check: bool,
    /// Глобальные сочетания, работающие из любого приложения.
    #[serde(default)]
    pub hotkeys_global: std::collections::BTreeMap<String, String>,
    pub track_eq: Vec<crate::eq::TrackEq>,
    pub stored_presets: Vec<crate::eq::StoredPreset>,
    pub playlist_speed: Vec<(i64, f32)>,
    /// Скорость, сохранённая за отдельным треком.
    pub track_speed: Vec<(i64, f32)>,
    pub playlist_eq: Vec<(i64, [f32; 10])>,
    pub background_image: String,
    pub background_blur: f32,
    pub background_dim: f32,
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: "#24D98A".to_string(),
            bg: "#080D0C".to_string(),
            card: "#0D1714".to_string(),
            text: "#F2F5F3".to_string(),
            muted: "#A9B7B1".to_string(),
            font: DEFAULT_FONT.to_string(),
            lyrics_size: 16.0,
            row_height: 48.0,
            radius: 12,
            close_to_tray: true,
            fade_ms: 220,
            spotify_id: String::new(),
            spotify_secret: String::new(),
            plugin_download: String::new(),
            lang: "ru".to_string(),
            gapless: true,
            output_device: String::new(),
            wasapi_exclusive: false,
            big_buffer: false,
            listenbrainz_token: String::new(),
            listenbrainz_enabled: false,
            zoom: 1.0,
            sidebar_width: 230.0,
            transport_height: 88.0,
            right_width: 400.0,
            smart_rules: Vec::new(),
            lyrics_offset_ms: std::collections::BTreeMap::new(),
            nav_order: Vec::new(),
            nav_hidden: Vec::new(),
            columns: Vec::new(),
            show_rg: true,
            show_eq_button: true,
            show_play_count: true,
            show_covers: true,
            mini_on_top: false,
            list_compact: false,
            show_path: false,
            gradient_enabled: true,
            gradient_color: "#24D98A".to_string(),
            gradient_strength: 0.45,
            gradient_length: 320.0,
            gradient_hue: 0.0,
            gradient_contrast: 1.0,
            gradient_targets: Vec::new(),
            gradient_diagonal: false,
            text_scale: 1.0,
            auto_lyrics: default_true(),
            smart_queue: false,
            crossfade_ms: 0,
            panel_radius: 16.0,
            gradient_colors: vec!["#080D0C".to_string(), "#24D98A".to_string()],
            gradient_angle: 0.0,
            gradient_kind: "Линейный".to_string(),
            gradient_source: "Свои цвета".to_string(),
            waves_enabled: true,
            waves_count: 7,
            waves_thickness: 100,
            waves_opacity: 100,
            waves_speed: 0,
            waves_color: String::new(),
            waves_smooth: 70,
            waves_strength: 100,
            glow_enabled: true,
            click_plays: default_true(),
            bg_fps_limit: 15,
            fps_limit: 0,
            gpu_mode: "Полный".to_string(),
            search_threads: 2,
            duration_tolerance_s: 12,
            search_delay_ms: 600,
            list_font: 14.0,
            panel_opacity: 240,
            
            style: "Изумруд".to_string(),
            start_in_tray: false,
            start_in_background: false,
            autostart: false,
            eq_preset: "Плоский".to_string(),
            audio_buffer_ms: 80,
            priority: 2,
            seasonal_always: false,
            decor: "Авто".to_string(),
            decor_enabled: true,
            show_cover_source: false,
            src_yandex: true,
            src_ytdlp: true,
            src_musicbrainz: true,
            src_deezer: true,
            src_itunes: true,
            hotkeys: Default::default(),
            hotkeys_bg: Default::default(),
            discord_presence: true,
            auto_update_check: true,
            hotkeys_global: Default::default(),
            track_eq: Vec::new(),
            stored_presets: Vec::new(),
            playlist_speed: Vec::new(),
            track_speed: Vec::new(),
            playlist_eq: Vec::new(),
            background_image: String::new(),
            background_blur: 12.0,
            background_dim: 40.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub accent: Color32,
    pub bg: Color32,
    pub card: Color32,
    pub text: Color32,
    pub muted: Color32,
}

fn state() -> &'static RwLock<Settings> {
    static STATE: OnceLock<RwLock<Settings>> = OnceLock::new();
    STATE.get_or_init(|| RwLock::new(Settings::default()))
}

pub fn settings() -> Settings {
    crate::sync::read(state()).clone()
}

pub fn zoom() -> f32 {
    crate::sync::read(state()).zoom.clamp(0.75, 2.0)
}

pub fn px(value: f32) -> f32 {
    value * zoom() * crate::sync::read(state()).text_scale.clamp(0.85, 1.35)
}

pub fn palette() -> Palette {
    let settings = settings();
    Palette {
        accent: parse_hex(&settings.accent),
        bg: parse_hex(&settings.bg),
        card: parse_hex(&settings.card),
        text: parse_hex(&settings.text),
        muted: parse_hex(&settings.muted),
    }
}

/// Шрифты интерфейса: подпись для настроек и файл в папке шрифтов Windows.
pub const FONTS: [(&str, &str); 8] = [
    ("Segoe UI", "segoeui.ttf"),
    ("Arial", "arial.ttf"),
    ("Times New Roman", "times.ttf"),
    ("Georgia", "georgia.ttf"),
    ("Verdana", "verdana.ttf"),
    ("Tahoma", "tahoma.ttf"),
    ("Calibri", "calibri.ttf"),
    ("Courier New", "cour.ttf"),
];

/// Шрифт по умолчанию, если в настройках пусто.
pub const DEFAULT_FONT: &str = "Segoe UI";

pub fn font_names() -> Vec<&'static str> {
    FONTS.iter().map(|(name, _)| *name).collect()
}

/// Файл шрифта для подписи из настроек; пусто и незнакомое имя — встроенный шрифт.
fn font_file(name: &str) -> Option<&'static str> {
    let name = if name.trim().is_empty() {
        DEFAULT_FONT
    } else {
        name.trim()
    };
    FONTS
        .iter()
        .find(|(label, _)| label.eq_ignore_ascii_case(name))
        .map(|(_, file)| *file)
}

fn read_system_font(file: &str) -> Option<Vec<u8>> {
    let root = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows"));
    std::fs::read(root.join("Fonts").join(file)).ok()
}

/// Ставит выбранный шрифт в egui. Если файла нет, остаётся встроенный:
/// он уходит в конец списка запасным, чтобы ни один символ не пропал.
pub fn install_fonts(ctx: &egui::Context, font: &str) {
    let mut definitions = egui::FontDefinitions::default();
    let wanted = font_file(font);
    if wanted.is_some() && read_system_font(wanted.unwrap_or_default()).is_none() {
        crate::paths::log_line(&format!(
            "шрифт «{font}»: файла нет, остаётся встроенный"
        ));
    }
    if let Some(bytes) = wanted.and_then(read_system_font) {
        definitions.font_data.insert(
            "musicol-ui".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        definitions
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "musicol-ui".to_owned());
        definitions
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("musicol-ui".to_owned());
    }
    ctx.set_fonts(definitions);
}

/// Закреплённые за плейлистом настройки: скорость и, если есть, эквалайзер.
pub fn playlist_pin(settings: &Settings, playlists: &[i64]) -> Option<(f32, Option<[f32; 10]>)> {
    for playlist in playlists {
        let speed = settings
            .playlist_speed
            .iter()
            .find(|(id, _)| id == playlist)
            .map(|(_, speed)| *speed);
        let eq = settings
            .playlist_eq
            .iter()
            .find(|(id, _)| id == playlist)
            .map(|(_, bands)| *bands);
        if speed.is_some() || eq.is_some() {
            return speed.map(|speed| (speed, eq)).or(Some((1.0, eq)));
        }
    }
    None
}

/// Шкала текста: одинаковые размеры у одинаковых по роли надписей.
pub fn apply_text_styles(ctx: &egui::Context) {
    use egui::{FontFamily, FontId, TextStyle};
    let scale = zoom() * crate::sync::read(state()).text_scale.clamp(0.85, 1.35);
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::new(22.0 * scale, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.5 * scale, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(13.5 * scale, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.0 * scale, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0 * scale, FontFamily::Monospace)),
    ]
    .into();
    ctx.set_style_of(egui::Theme::Dark, style);
}

/// Общий вид приложения: тёмная основа, скругления и полупрозрачные элементы.
/// Радиус с учётом настройки «Скругления»: выключено — углы прямые.
pub fn corner(value: f32) -> f32 {
    let settings = crate::sync::read(state());
    if settings.radius == 0 && settings.panel_radius <= 0.0 {
        0.0
    } else {
        value
    }
}

pub fn design_visuals(palette: &Palette) -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    // Выключенные скругления дают прямые углы везде: у окон, меню, кнопок,
    // списков и полей.
    let settings = crate::sync::read(state());
    let rounding = if settings.radius == 0 && settings.panel_radius <= 0.0 {
        0
    } else {
        settings.radius.max(10) as u8
    };
    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.card;
    visuals.extreme_bg_color = palette.card;
    visuals.override_text_color = Some(palette.text);
    visuals.faint_bg_color = palette.card.gamma_multiply(0.6);
    visuals.selection.bg_fill = palette.accent.gamma_multiply(0.35);
    visuals.selection.stroke = egui::Stroke::new(1.0, palette.accent);
    visuals.hyperlink_color = palette.accent;
    visuals.window_corner_radius = egui::CornerRadius::same(rounding.saturating_add(4));
    visuals.window_stroke = egui::Stroke::new(1.0, translucent(255, 255, 255, 20));
    visuals.widgets.noninteractive.bg_stroke =
        egui::Stroke::new(1.0, translucent(255, 255, 255, 14));
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(rounding);
    visuals.widgets.inactive.weak_bg_fill = translucent(255, 255, 255, 12);
    visuals.widgets.inactive.bg_fill = translucent(255, 255, 255, 12);
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, translucent(255, 255, 255, 20));
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(rounding);
    visuals.widgets.hovered.weak_bg_fill = translucent(255, 255, 255, 24);
    visuals.widgets.hovered.bg_fill = translucent(255, 255, 255, 24);
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, palette.accent.gamma_multiply(0.7));
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(rounding);
    visuals.widgets.active.weak_bg_fill = palette.accent.gamma_multiply(0.28);
    visuals.widgets.active.bg_fill = palette.accent.gamma_multiply(0.28);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, palette.accent);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(rounding);
    visuals.widgets.open.weak_bg_fill = translucent(255, 255, 255, 18);
    visuals.widgets.open.bg_fill = translucent(255, 255, 255, 18);
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(rounding);
    // Ползунки и числовые поля: тёмная дорожка, зелёное заполнение, светлый бегунок.
    visuals.extreme_bg_color = translucent(255, 255, 255, 10);
    visuals.widgets.inactive.fg_stroke.color = palette.text;
    visuals.widgets.hovered.fg_stroke.color = palette.accent;
    visuals.widgets.active.fg_stroke.color = palette.accent;
    visuals.selection.bg_fill = palette.accent.gamma_multiply(0.35);
    visuals
}

/// Полупрозрачный белый: границы и подложки поверх тёмного фона.
pub fn translucent(red: u8, green: u8, blue: u8, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(red, green, blue, alpha)
}

/// Цвета градиента из настроек; пусто — из старого одиночного цвета.
pub fn gradient_colors(settings: &Settings) -> Vec<String> {
    if settings.gradient_colors.len() >= 2 {
        settings.gradient_colors.clone()
    } else {
        vec![settings.gradient_color.clone(), settings.bg.clone()]
    }
}

pub fn apply(settings: &Settings) {
    *crate::sync::write(state()) = settings.clone();
}

pub fn parse_hex(value: &str) -> Color32 {
    // Режем по символам, а не по байтам: в строке может оказаться кириллица,
    // и срез по байтам паникует.
    let raw: Vec<char> = value.trim().trim_start_matches('#').chars().collect();
    let digits: Vec<char> = if raw.len() == 3 {
        raw.iter().flat_map(|symbol| [*symbol, *symbol]).collect()
    } else {
        raw
    };
    if digits.len() < 6 || !digits.iter().take(6).all(|symbol| symbol.is_ascii_hexdigit()) {
        return Color32::from_rgb(0x1E, 0xD7, 0x60);
    }
    let channel = |from: usize| {
        let text: String = digits[from..from + 2].iter().collect();
        u8::from_str_radix(&text, 16).unwrap_or(0)
    };
    Color32::from_rgb(channel(0), channel(2), channel(4))
}

pub fn to_hex(color: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

pub fn analog_color(base: Color32, hue: f32, shift: f32) -> Color32 {
    let turn = (hue / 360.0).fract();
    let amount = shift.clamp(-100.0, 100.0) / 100.0;
    let mix = |left: u8, right: u8| -> u8 {
        (left as f32 * (1.0 - amount.abs()) + right as f32 * amount.abs()).round() as u8
    };
    let rotated = Color32::from_rgb(
        mix(base.r(), base.g()),
        mix(base.g(), base.b()),
        mix(base.b(), base.r()),
    );
    if turn <= 0.0 {
        rotated
    } else {
        Color32::from_rgba_unmultiplied(rotated.r(), rotated.g(), rotated.b(), base.a())
    }
}

/// Сегодняшние месяц и день по местному времени — для сезонных украшений.
pub fn today_month_day() -> (u32, u32) {
    #[cfg(windows)]
    unsafe {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        extern "system" {
            fn GetLocalTime(time: *mut SystemTime);
        }
        let mut time = SystemTime {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        GetLocalTime(&mut time);
        (time.month as u32, time.day as u32)
    }
    #[cfg(not(windows))]
    {
        (1, 1)
    }
}

pub fn gradient_length() -> f32 {
    crate::sync::read(state()).gradient_length.clamp(80.0, 1200.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn закрепление_плейлиста_берётся_по_первому_совпадению() {
        let mut settings = Settings::default();
        settings.playlist_speed.push((7, 1.25));
        settings.playlist_eq.push((7, [0.5; 10]));
        let pin = playlist_pin(&settings, &[3, 7]).expect("закрепление есть");
        assert_eq!(pin.0, 1.25);
        assert_eq!(pin.1, Some([0.5; 10]));
        assert!(playlist_pin(&settings, &[3]).is_none());
        assert!(playlist_pin(&Settings::default(), &[7]).is_none());
    }

    #[test]
    fn цвета_градиента_берутся_из_настроек() {
        let mut settings = Settings::default();
        settings.gradient_color = "#112233".to_string();
        settings.bg = "#445566".to_string();
        assert_eq!(gradient_colors(&settings).len(), 2);
        settings.gradient_colors = vec!["#a".into(), "#b".into(), "#c".into()];
        assert_eq!(gradient_colors(&settings).len(), 3);
    }

    #[test]
    fn font_names_map_to_system_files() {
        assert_eq!(font_file("Arial"), Some("arial.ttf"));
        assert_eq!(font_file("times new roman"), Some("times.ttf"));
        assert_eq!(font_file(""), Some("segoeui.ttf"));
        assert_eq!(font_file("шрифт из ниоткуда"), None);
        assert!(font_names().contains(&"Georgia"));
    }

    #[test]
    fn hex_parses() {
        let color = parse_hex("#1ED760");
        assert_eq!((color.r(), color.g(), color.b()), (0x1E, 0xD7, 0x60));
    }

    #[test]
    fn short_hex_expands() {
        let color = parse_hex("#0f0");
        assert_eq!((color.r(), color.g(), color.b()), (0x00, 0xFF, 0x00));
    }

    #[test]
    fn broken_hex_does_not_panic() {
        let color = parse_hex("не цвет");
        assert!(color.a() > 0);
    }

    #[test]
    fn gradient_length_is_bounded() {
        let length = gradient_length();
        assert!((80.0..=1200.0).contains(&length), "{length}");
    }

    #[test]
    fn default_settings_are_sane() {
        let defaults = Settings::default();
        assert!(defaults.gradient_enabled);
        assert!((11.0..=17.0).contains(&defaults.list_font));
        assert!(defaults.panel_opacity >= 120);
        assert!(defaults.click_plays);
        assert!(!defaults.eq_preset.trim().is_empty());
    }
}
