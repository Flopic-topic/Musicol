//! Интерфейс: шапка, разделы библиотеки, список треков и транспорт.

use std::path::PathBuf;

use egui::{Align, Color32, Layout, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::app::{App, View};
use crate::columns;
use crate::decor;
use crate::eq;
use crate::model::{format_duration, Track};
use crate::theme::{self, px, Palette};

/// Значки транспорта и панелей. Рисуются кодом, без картинок.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Glyph {
    Play,
    Pause,
    Prev,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    Heart,
    HeartFilled,
    Plus,
    Folder,
    Search,
    Settings,
    Download,
    Equalizer,
    Mini,
    Expand,
    Disc,
    Mic,
    List,
    User,
    Note,
    Speaker,
    Refresh,
    ArrowUp,
    ArrowDown,
    Close,
    Tray,
    Clip,
    ChevronDownLine,
}

impl Glyph {
    /// Все значки: по этому списку они загружаются при старте.
    pub(crate) const ALL: [Glyph; 30] = [
        Glyph::Play,
        Glyph::Pause,
        Glyph::Prev,
        Glyph::Next,
        Glyph::Shuffle,
        Glyph::Repeat,
        Glyph::RepeatOne,
        Glyph::Heart,
        Glyph::HeartFilled,
        Glyph::Plus,
        Glyph::Folder,
        Glyph::Search,
        Glyph::Settings,
        Glyph::Download,
        Glyph::Equalizer,
        Glyph::Mini,
        Glyph::Expand,
        Glyph::Disc,
        Glyph::Mic,
        Glyph::List,
        Glyph::User,
        Glyph::Note,
        Glyph::Speaker,
        Glyph::Refresh,
        Glyph::ArrowUp,
        Glyph::ArrowDown,
        Glyph::Close,
        Glyph::Tray,
        Glyph::Clip,
        Glyph::ChevronDownLine,
    ];
}

/// Остановки градиента: свои цвета или оттенок обложки, если он выбран.
fn gradient_stops_for(app: &mut App, settings: &theme::Settings) -> Vec<(Color32, f32)> {
    if settings.gradient_source == "Под обложку" {
        if let Some(color) = app.cover_gradient_color() {
            let bg = theme::palette().bg;
            return vec![
                (bg, 0.0),
                (bg.lerp_to_gamma(color, 0.55), 0.5),
                (color, 1.0),
            ];
        }
    }
    gradient_stops(settings)
}

/// Остановки градиента из настроек: цвета по порядку, позиции равномерно.
fn gradient_stops(settings: &theme::Settings) -> Vec<(Color32, f32)> {
    let colors = theme::gradient_colors(settings);
    let positions = decor::stop_positions(colors.len());
    colors
        .iter()
        .zip(positions)
        .map(|(hex, position)| (theme::parse_hex(hex), position))
        .collect()
}

/// Клавиши, которые работают, пока окно в фокусе и не набирается текст.
fn window_shortcuts(app: &mut App, ctx: &egui::Context) {
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    let (space, up, down, left, right) = ctx.input(|input| {
        (
            input.key_pressed(egui::Key::Space),
            input.key_pressed(egui::Key::ArrowUp),
            input.key_pressed(egui::Key::ArrowDown),
            input.key_pressed(egui::Key::ArrowLeft),
            input.key_pressed(egui::Key::ArrowRight),
        )
    });
    if space {
        app.toggle_pause();
    }
    if up {
        app.prev_track();
    }
    if down {
        app.next_track();
    }
    if left {
        app.set_volume((app.volume - 0.05).max(0.0));
    }
    if right {
        app.set_volume((app.volume + 0.05).min(1.0));
    }
}

/// Окно «Перенести плейлист»: ссылка или список, отметки, очередь скачивания.
/// Экран «О программе»: версия, автор, лицензия, данные и ссылка на репозиторий.
fn about_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    let mut open = app.about_open;
    egui::Window::new(crate::i18n::say("О программе"))
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .default_width(px(420.0))
        .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Musicol")
                        .size(px(22.0))
                        .strong()
                        .color(palette.accent),
                );
                ui.label(
                    egui::RichText::new(crate::app::VERSION)
                        .size(px(12.0))
                        .color(palette.muted),
                );
            });
            ui.label(
                egui::RichText::new(crate::i18n::say(
                    "локальный плеер для Windows: своя библиотека, тексты, пополнение",
                ))
                .size(px(11.5))
                .color(palette.muted),
            );
            ui.add_space(px(8.0));
            ui.separator();
            ui.add_space(px(6.0));
            let tracks = app.tracks.len();
            let playlists = app.playlists_snapshot().len();
            let rows = [
                (crate::i18n::say("Автор"), crate::app::AUTHOR.to_string()),
                (crate::i18n::say("Лицензия"), "MIT".to_string()),
                (
                    crate::i18n::say("Треков в библиотеке"),
                    format!("{tracks}"),
                ),
                (crate::i18n::say("Плейлистов"), format!("{playlists}")),
                (
                    crate::i18n::say("Данные"),
                    crate::app::data_dir().display().to_string(),
                ),
            ];
            for (label, value) in rows {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [px(150.0), px(18.0)],
                        egui::Label::new(
                            egui::RichText::new(label).size(px(11.5)).color(palette.muted),
                        ),
                    );
                    ui.label(egui::RichText::new(value).size(px(11.5)));
                });
            }
            ui.add_space(px(10.0));
            ui.horizontal(|ui| {
                if ui
                    .button(crate::i18n::say("Открыть папку данных"))
                    .clicked()
                {
                    let dir = crate::app::data_dir();
                    let _ = std::process::Command::new("explorer").arg(dir).spawn();
                }
                if ui
                    .button(crate::i18n::say("Скопировать версию"))
                    .on_hover_text(crate::i18n::say("пригодится, когда сообщаешь об ошибке"))
                    .clicked()
                {
                    ui.ctx().copy_text(format!("Musicol {}", crate::app::VERSION));
                    app.status = crate::i18n::say("версия скопирована").to_string();
                }
            });
        });
    app.about_open = open;
}

fn transfer_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    let mut open = app.transfer_open;
    egui::Window::new(crate::i18n::say("Перенести плейлист"))
        .open(&mut open)
        .resizable(true)
        .default_width(px(560.0))
        .show(ui.ctx(), |ui| {
            ui.label(
                egui::RichText::new(crate::i18n::say(
                    "ссылка на плейлист SoundCloud, YouTube, Яндекс.Музыки или список «исполнитель — название»",
                ))
                .size(px(11.0))
                .color(palette.muted),
            );
            ui.add(
                egui::TextEdit::multiline(&mut app.transfer_input)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .hint_text(crate::i18n::say("https://… или список построчно")),
            );
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::say("Разобрать")).clicked() {
                    app.transfer_parse();
                }
                if ui.button(crate::i18n::say("Отметить все")).clicked() {
                    for item in &mut app.transfer_items {
                        item.selected = !item.in_library;
                    }
                }
                if ui.button(crate::i18n::say("Снять все")).clicked() {
                    for item in &mut app.transfer_items {
                        item.selected = false;
                    }
                }
                if ui
                    .button(crate::i18n::say("Скачать выбранные"))
                    .clicked()
                {
                    app.transfer_enqueue();
                }
            });
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut app.transfer_make_playlist,
                    crate::i18n::say("создать плейлист с этим набором"),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut app.transfer_name)
                        .hint_text(crate::i18n::say("название плейлиста"))
                        .desired_width(px(220.0)),
                );
            });
            if !app.transfer_status.is_empty() {
                ui.label(
                    egui::RichText::new(app.transfer_status.clone())
                        .size(px(11.0))
                        .color(palette.muted),
                );
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(px(260.0))
                .show(ui, |ui| {
                    for item in app.transfer_items.iter_mut() {
                        ui.horizontal(|ui| {
                            ui.add_enabled(
                                !item.in_library,
                                egui::Checkbox::new(&mut item.selected, item.label.as_str()),
                            );
                            if item.in_library {
                                ui.label(
                                    egui::RichText::new(crate::i18n::say("уже в библиотеке"))
                                        .size(px(11.0))
                                        .color(palette.accent),
                                );
                            }
                        });
                    }
                });
        });
    app.transfer_open = open;
}

pub fn draw(app: &mut App, ui: &mut Ui) {
    window_shortcuts(app, ui.ctx());
    let palette = theme::palette();
    let settings = theme::settings();
    let area = ui.max_rect();
    if !settings.background_image.trim().is_empty() {
        draw_background_image(app, ui, &settings, &palette);
    } else {
        ui.painter().rect_filled(area, 0.0, palette.bg);
        {
            if settings.gradient_enabled {
                // Многоцветный градиент: свои цвета или под обложку.
                let stops = gradient_stops_for(app, &settings);
                decor::paint_gradient(
                    ui.painter(),
                    area,
                    &stops,
                    settings.gradient_angle,
                    settings.gradient_kind == "Радиальный",
                    settings.gradient_strength,
                );
            }
            if settings.waves_enabled {
                let scale = ui.ctx().pixels_per_point().max(1.0);
                let size = [
                    (area.width().max(1.0) * scale) as u32,
                    (area.height().max(1.0) * scale) as u32,
                ];
                let texture = app.waves_texture(ui.ctx(), size, &settings, &palette);
                if let Some(texture) = texture {
                    ui.painter().image(
                        texture,
                        area,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
        }
    }
    let time = ui.ctx().input(|input| input.time);
    let (month, day) = theme::today_month_day();
    if settings.decor_enabled {
        decor::paint(decor::kind_for(&settings.decor, month, day), ui.painter(), area, time);
    }

    if app.config.mode == "Mini" {
        crate::mini::draw(app, ui, &palette);
        return;
    }

    egui::Panel::top("musicol-top")
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .exact_size(px(56.0))
        .show(ui, |ui| top_bar(app, ui, &palette));

    let bottom = egui::Panel::bottom("musicol-bottom")
        .frame(egui::Frame::NONE)
        .resizable(true)
        .show_separator_line(false)
        // Содержимое плеера занимает около 130 точек: меньше — и низ обрезался.
        .default_size(px(settings.transport_height.max(120.0).clamp(120.0, 170.0)))
        .size_range(px(112.0)..=px(260.0))
        .show(ui, |ui| transport(app, ui, &palette));
    let transport_height = bottom.response.rect.height() / theme::zoom().max(0.1);
    if (transport_height - settings.transport_height).abs() > 1.0 {
        app.config.settings.transport_height = transport_height;
        app.mark_dirty();
    }

    if app.view != View::Settings {
        let right = egui::Panel::right("musicol-right")
                .frame(egui::Frame::NONE)
            .resizable(true)
            .show_separator_line(false)
            .default_size(px(settings.right_width.max(424.0)))
            .size_range(px(320.0)..=px(600.0))
            .show(ui, |ui| right_panel(app, ui, &palette));
        let right_width = right.response.rect.width() / theme::zoom().max(0.1);
        if (right_width - settings.right_width).abs() > 1.0 {
            app.config.settings.right_width = right_width;
            app.mark_dirty();
        }
    }

    if app.view != View::Settings {
        let left = egui::Panel::left("musicol-nav")
            .frame(egui::Frame::NONE)
            .resizable(true)
            .show_separator_line(false)
            .default_size(px(settings.sidebar_width))
            .size_range(px(150.0)..=px(360.0))
            .show(ui, |ui| sidebar(app, ui, &palette));
        let sidebar_width = left.response.rect.width() / theme::zoom().max(0.1);
        if (sidebar_width - settings.sidebar_width).abs() > 1.0 {
            app.config.settings.sidebar_width = sidebar_width;
            app.mark_dirty();
        }
    }

    egui::CentralPanel::no_frame().show(ui, |ui| content(app, ui, &palette));

    eq_window(app, ui, &palette);
    eq_target_window(app, ui, &palette);
    search_window(app, ui, &palette);
    queue_save_window(app, ui, &palette);
    similar_window(app, ui, &palette);
    playlist_matches_window(app, ui, &palette);
    download_window(app, ui, &palette);
    duplicates_window(app, ui, &palette);
    smart_rule_window(app, ui, &palette);
    tag_editor_window(app, ui, &palette);
}

/// Компактный вид: обложка, название и транспорт — без панелей.
fn mini_player(app: &mut App, ui: &mut Ui, palette: &Palette) {
    let area = ui.max_rect();
    ui.painter().rect_filled(area, px(10.0), palette.card);
    ui.add_space(px(10.0));

    let track = app.current_track().cloned();
    let key = track.as_ref().map(|track| crate::art::track_key(track.id));
    if let (Some(track), Some(key)) = (track.as_ref(), key.as_ref()) {
        app.art.ensure(key, Some(&track.path));
    }

    let side = px(64.0);
    ui.horizontal(|ui| {
        ui.add_space(px(12.0));
        let (cover_area, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        ui.painter().rect_filled(cover_area, px(8.0), palette.bg);
        if let Some(texture) = key.as_ref().and_then(|key| app.art.get(key)) {
            ui.painter().image(
                texture.id(),
                cover_area,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        ui.add_space(px(10.0));
        ui.vertical(|ui| {
            let title = track
                .as_ref()
                .map(|track| track.title.clone())
                .unwrap_or_else(|| crate::i18n::t("player.nothing").to_string());
            let artist = track
                .as_ref()
                .map(|track| track.artist_or_unknown().to_string())
                .unwrap_or_default();
            ui.label(
                egui::RichText::new(ellipsize(&title, px(150.0), 13.0))
                    .size(px(13.0))
                    .strong()
                    .color(palette.text),
            );
            ui.label(
                egui::RichText::new(ellipsize(&artist, px(150.0), 11.0))
                    .size(px(11.0))
                    .color(palette.muted),
            );
            ui.horizontal(|ui| {
                if icon_tip(ui, Glyph::Prev, px(14.0), false, palette, crate::i18n::say("Предыдущий трек"))
                    .clicked()
                {
                    app.prev_track();
                }
                let playing = app.is_playing();
                let glyph = if playing { Glyph::Pause } else { Glyph::Play };
                if icon_tip(
                    ui,
                    glyph,
                    px(18.0),
                    playing,
                    palette,
                    if playing { crate::i18n::say("Пауза (пробел)") } else { crate::i18n::say("Играть (пробел)") },
                )
                .clicked()
                {
                    app.toggle_pause();
                }
                if icon_tip(ui, Glyph::Next, px(14.0), false, palette, crate::i18n::say("Следующий трек"))
                    .clicked()
                {
                    app.next_track();
                }
            });
        });

        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.add_space(px(8.0));
            if icon_tip(ui, Glyph::Expand, px(14.0), false, palette, crate::i18n::say("Развернуть плеер"))
                .clicked()
            {
                app.config.mode = "Normal".to_string();
                app.mark_dirty();
            }
        });
    });

    let mut position = app.position_ms as f32 / 1000.0;
    let duration = (app.duration_ms as f32 / 1000.0).max(0.1);
    let slider = ui.add_sized(
        Vec2::new(ui.available_width() - px(24.0), px(16.0)),
        egui::Slider::new(&mut position, 0.0..=duration).show_value(false),
    );
    if slider.changed() {
        app.seek((position * 1000.0) as u64);
    }
}

/// Картинка фона с затемнением: держим одну текстуру и перечитываем по пути.
fn draw_background_image(app: &mut App, ui: &mut Ui, settings: &theme::Settings, palette: &Palette) {
    let path = settings.background_image.trim().to_string();
    let texture = app.background_texture(ui.ctx(), &path);
    let area = ui.max_rect();
    match texture {
        Some(texture) => {
            let size = texture.size_vec2();
            let scale = (area.width() / size.x).max(area.height() / size.y);
            let drawn = Rect::from_center_size(area.center(), size * scale);
            ui.painter().image(
                texture.id(),
                drawn,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            ui.painter().rect_filled(area, 0.0, palette.bg);
        }
    }
    let dim = (settings.background_dim / 100.0).clamp(0.0, 0.95);
    if dim > 0.0 {
        ui.painter().rect_filled(
            area,
            0.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, (dim * 255.0) as u8),
        );
    }
}

fn top_bar(app: &mut App, ui: &mut Ui, palette: &Palette) {
    ui.add_space(px(10.0));
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(
            egui::RichText::new("Musicol")
                .size(px(20.0))
                .strong()
                .color(palette.accent),
        );
        ui.label(
            egui::RichText::new(crate::app::VERSION)
                .size(px(11.0))
                .color(palette.muted),
        );
        ui.add_space(px(16.0));

        // Навигация как в браузере: назад и вперёд по истории разделов.
        let can_back = app.can_go_back();
        if ui
            .add_enabled(can_back, egui::Button::new("←"))
            .on_hover_text(crate::i18n::say("Назад"))
            .clicked()
        {
            app.go_back();
        }
        let can_forward = app.can_go_forward();
        if ui
            .add_enabled(can_forward, egui::Button::new("→"))
            .on_hover_text(crate::i18n::say("Вперёд"))
            .clicked()
        {
            app.go_forward();
        }
        ui.add_space(px(6.0));

        // Сначала оставляем место значкам, остальное отдаём поиску.
        // Поле поиска тянется на всю свободную ширину: раньше оно упиралось
        // в 460 точек, и между ним и значками оставалась пустая полоса.
        let room = ui.available_width();
        // Ширина как у обычного поискового поля: тянуть на всю шапку не нужно.
        let width = (room - px(420.0)).clamp(px(150.0), px(460.0));
        let (rect, pill) = ui.allocate_exact_size(Vec2::new(width, px(42.0)), Sense::click());
        if pill.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        ui.painter()
            .rect_filled(rect, px(theme::corner(21.0)), theme::translucent(255, 255, 255, 14));
        ui.painter().rect_stroke(
            rect,
            px(theme::corner(21.0)),
            egui::Stroke::new(1.0, theme::translucent(255, 255, 255, 18)),
            egui::StrokeKind::Inside,
        );
        draw_glyph(
            ui.painter(),
            Pos2::new(rect.left() + px(20.0), rect.center().y),
            px(15.0),
            Glyph::Search,
            palette.muted,
        );
        let field_rect = Rect::from_min_max(
            Pos2::new(rect.left() + px(38.0), rect.top() + px(3.0)),
            Pos2::new(rect.right() - px(34.0), rect.bottom() - px(3.0)),
        );
        let mut field_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(field_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        {
            // У поля нет своей рамки и подсветки фокуса: рисуем только пилюлю.
            let style = field_ui.style_mut();
            for widget in [
                &mut style.visuals.widgets.inactive,
                &mut style.visuals.widgets.hovered,
                &mut style.visuals.widgets.active,
            ] {
                widget.bg_stroke = egui::Stroke::NONE;
            }
            // Рамку фокуса рисует selection.stroke — у поиска её быть не должно.
            style.visuals.selection.stroke = egui::Stroke::NONE;
        }
        let field = field_ui.add(
            egui::TextEdit::singleline(&mut app.search)
                .hint_text(if matches!(app.view, View::Settings) {
                    crate::i18n::t("top.search_settings")
                } else {
                    crate::i18n::t("top.search")
                })
                .background_color(Color32::TRANSPARENT)
                .align(egui::Align2::LEFT_CENTER)
                .desired_width(field_rect.width()),
        );
        // Клик по любому месту пилюли ставит курсор в поле.
        if pill.clicked() || std::mem::take(&mut app.focus_search) {
            field.request_focus();
        }
        // Крестик: очищает поиск, чтобы не стирать текст руками.
        if !app.search.is_empty() {
            let clear_rect = Rect::from_center_size(
                Pos2::new(rect.right() - px(20.0), rect.center().y),
                Vec2::splat(px(22.0)),
            );
            let clear = ui.interact(clear_rect, egui::Id::new("search-clear"), Sense::click());
            draw_glyph(
                ui.painter(),
                clear_rect.center(),
                px(11.0),
                Glyph::Close,
                if clear.hovered() {
                    palette.text
                } else {
                    palette.muted
                },
            );
            if clear.clicked() {
                app.search.clear();
                field.request_focus();
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(px(16.0));
            let step = px(34.0);
            // В шапке остаются три кнопки: настройки и обновление справа,
            // скачивание — сразу справа от поля поиска.
            if icon_tip(
                ui,
                Glyph::Settings,
                px(19.0),
                app.view == View::Settings,
                palette,
                crate::i18n::say("Настройки"),
            )
            .clicked()
            {
                app.view = if app.view == View::Settings {
                    View::Songs
                } else {
                    View::Settings
                };
            }
            if icon_tip(ui, Glyph::Refresh, px(19.0), false, palette, crate::i18n::say("Обновить библиотеку"))
                .clicked()
            {
                app.scan_library();
            }
            // Пустое место между поиском и правыми кнопками: скачивание встаёт
            // вплотную к полю поиска.
            let rest = ui.available_width() - step;
            if rest > px(8.0) {
                ui.add_space(rest);
            }
            if icon_tip(
                ui,
                Glyph::Download,
                px(19.0),
                app.show_download,
                palette,
                crate::i18n::say("Скачать трек или чужой плейлист"),
            )
            .clicked()
            {
                app.show_download = !app.show_download;
            }
            let busy = app
                .scan_percent()
                .map(|percent| (crate::i18n::say("сканирование"), percent))
                .or_else(|| app.download_percent().map(|percent| (crate::i18n::say("скачивание"), percent)))
                .or_else(|| app.repair_percent().map(|percent| (crate::i18n::say("дооформление"), percent)));
            if let Some((what, percent)) = busy {
                // Только спиннер: подпись с процентами наезжала на поиск.
                ui.add(egui::Spinner::new().size(px(13.0)))
                    .on_hover_text(format!("{what} {percent}%"));
            }
        });
    });
}

/// Разделы левого меню: ключ в настройках, представление, значок и подпись.
const NAV_SECTIONS: [(&str, &str); 8] = [
    ("queue", "Очередь"),
    ("songs", "Все треки"),
    ("favorites", "Избранное"),
    ("folders", "Папки"),
    ("albums", "Альбомы"),
    ("artists", "Исполнители"),
    ("playlists", "Плейлисты"),
    ("stats", "Статистика"),
];

pub fn nav_label(key: &str) -> &'static str {
    let translated = crate::i18n::t(&format!("nav.{key}"));
    if !translated.is_empty() {
        return translated;
    }
    NAV_SECTIONS
        .iter()
        .find(|(id, _)| *id == key)
        .map(|(_, label)| *label)
        .unwrap_or(crate::i18n::t("nav.fallback"))
}

/// Порядок разделов: сначала из настроек, потом недостающие, без скрытых.
pub fn nav_order(order: &[String], hidden: &[String]) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    for key in order {
        if let Some((id, _)) = NAV_SECTIONS.iter().find(|(id, _)| id == key) {
            if !keys.contains(id) {
                keys.push(id);
            }
        }
    }
    for (id, _) in NAV_SECTIONS {
        if !keys.contains(&id) {
            keys.push(id);
        }
    }
    keys.into_iter()
        .filter(|key| !hidden.iter().any(|hidden_key| hidden_key == key))
        .collect()
}

fn nav_glyph(key: &str) -> Glyph {
    match key {
        "queue" => Glyph::List,
        "songs" => Glyph::Note,
        "favorites" => Glyph::Heart,
        "folders" => Glyph::Folder,
        "albums" => Glyph::Disc,
        "artists" => Glyph::User,
        "stats" => Glyph::Equalizer,
        _ => Glyph::Plus,
    }
}

fn nav_view(key: &str) -> View {
    match key {
        "queue" => View::Queue,
        "favorites" => View::Favorites,
        "folders" => View::Folders,
        "albums" => View::Albums,
        "artists" => View::Artists,
        "playlists" => View::Playlists,
        "stats" => View::Stats,
        _ => View::Songs,
    }
}

fn sidebar(app: &mut App, ui: &mut Ui, palette: &Palette) {
    // Меню — отдельная скруглённая панель, как и остальные.
    let rect = ui.max_rect().shrink2(Vec2::new(px(6.0), px(6.0)));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let radius = px(theme::settings().panel_radius).max(0.0) as u8;
    child.painter().rect_filled(
        rect,
        radius,
        theme::translucent(10, 18, 16, 150),
    );
    child.add_space(px(6.0));
    egui::ScrollArea::vertical()
        .id_salt("sidebar-scroll")
        .auto_shrink([false, false])
        .show(&mut child, |ui| sidebar_body(app, ui, palette));
}

fn sidebar_body(app: &mut App, ui: &mut Ui, palette: &Palette) {
    ui.add_space(px(2.0));
    let settings = theme::settings();
    let keys = nav_order(&settings.nav_order, &settings.nav_hidden);
    for key in keys {
        let view = nav_view(key);
        let glyph = nav_glyph(key);
        let label = nav_label(key);
        let active = app.view == view
            || match (&app.view, &view) {
                (View::AlbumDetail(_), View::Albums) => true,
                (View::ArtistDetail(_), View::Artists) => true,
                (View::FolderDetail(_), View::Folders) => true,
                (View::PlaylistDetail(_), View::Playlists) => true,
                _ => false,
            };
        if nav_item(ui, glyph, label, active, palette).clicked() {
            app.view = view;
        }
    }
    for (id, name) in app.plugin_ui_names() {
        let active = app.view == View::Plugin(id.clone());
        if nav_item(ui, Glyph::Plus, &name, active, palette).clicked() {
            app.open_plugin_ui(&id);
        }
    }
}

fn nav_item(ui: &mut Ui, glyph: Glyph, label: &str, active: bool, palette: &Palette) -> Response {
    let height = px(38.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(
        egui::Id::new(("nav-hover", label)),
        response.hovered(),
        0.12,
    );
    let background = if active {
        theme::translucent(255, 255, 255, 14)
    } else if hover > 0.01 {
        theme::translucent(255, 255, 255, (10.0 * hover) as u8)
    } else {
        Color32::TRANSPARENT
    };
    let pill = rect.shrink2(Vec2::new(px(2.0), px(3.0)));
    ui.painter().rect_filled(pill, px(theme::corner(12.0)), background);
    let color = if active { palette.accent } else { palette.text };
    let icon_center = Pos2::new(rect.left() + px(26.0), rect.center().y);
    draw_glyph(ui.painter(), icon_center, px(16.0), glyph, color);
    ui.painter().text(
        Pos2::new(rect.left() + px(46.0), rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(px(14.0)),
        color,
    );
    response
}

fn content(app: &mut App, ui: &mut Ui, palette: &Palette) {
    if app.transfer_open {
        transfer_window(app, ui, palette);
    }
    if app.about_open {
        about_window(app, ui, palette);
    }
    if app.karaoke {
        karaoke_view(app, ui, palette);
        return;
    }
    match app.view.clone() {
        View::Folders => folders_view(app, ui, palette),
        View::Albums => albums_view(app, ui, palette),
        View::Artists => artists_view(app, ui, palette),
        View::Playlists => playlists_view(app, ui, palette),
        View::Settings => settings_view(app, ui, palette),
        View::Stats => stats_view(app, ui, palette),
        View::Plugin(_) => plugin_ui_view(app, ui, palette),
        _ => tracks_view(app, ui, palette),
    }
}

fn page_header(app: &mut App, ui: &mut Ui, palette: &Palette) {
    ui.add_space(px(8.0));
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(
            egui::RichText::new(app.view.title())
                .size(px(23.0))
                .strong()
                .color(palette.text),
        );
        let count = app.visible_count();
        if count > 0 {
            // Счётчик — маленькая пилюля рядом с заголовком.
            let text = format!("{count}");
            let galley = ui
                .painter()
                .layout_no_wrap(text, egui::FontId::proportional(px(11.5)), palette.muted);
            let size = Vec2::new(galley.size().x + px(16.0), px(24.0));
            let (chip, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter()
                .rect_filled(chip, px(12.0), theme::translucent(255, 255, 255, 16));
            ui.painter().galley(
                chip.center() - galley.size() / 2.0,
                galley,
                palette.muted,
            );

            let sortable = matches!(
                app.view,
                View::Songs
                    | View::Favorites
                    | View::FolderDetail(_)
                    | View::ArtistDetail(_)
                    | View::AlbumDetail(_)
                    | View::PlaylistDetail(_)
            );
            ui.add_space(px(10.0));
            if app.view == View::Queue {
                // Это разовое действие, а не режим: не подсвечиваем его, даже если
                // в плеере включено случайное воспроизведение.
                if pill_button(ui, crate::i18n::t("header.shuffle"), false, palette)
                    .on_hover_text(crate::i18n::t("header.shuffle.hint"))
                    .clicked()
                {
                    app.shuffle_queue_once();
                }
                if pill_button(ui, crate::i18n::t("header.to_playlist"), false, palette)
                    .on_hover_text(crate::i18n::t("header.to_playlist.hint"))
                    .clicked()
                {
                    app.queue_save_name = Some(default_queue_name());
                }
            }
            if pill_button(ui, crate::i18n::t("header.duplicates"), app.show_duplicates, palette).clicked() {
                app.show_duplicates = true;
            }
            if pill_button(ui, crate::i18n::t("header.names"), false, palette)
                .on_hover_text(crate::i18n::t("header.names.hint"))
                .clicked()
            {
                app.reparse_names();
            }
            if sortable {
                ui.add_space(px(10.0));
                let current = app.sort_key();
                let descending = app.config.sort_desc;
                ui.scope(|ui| {
                    let style = ui.style_mut();
                    style.spacing.interact_size.y = px(26.0);
                    style.spacing.button_padding = egui::vec2(px(12.0), px(5.0));
                    style.visuals.widgets.inactive.weak_bg_fill = theme::translucent(255, 255, 255, 14);
                    style.visuals.widgets.inactive.bg_fill = theme::translucent(255, 255, 255, 14);
                    style.visuals.widgets.hovered.weak_bg_fill = theme::translucent(255, 255, 255, 24);
                    style.visuals.widgets.hovered.bg_fill = theme::translucent(255, 255, 255, 24);

                    let mut chosen = current;
                    egui::ComboBox::from_id_salt("sort-key")
                        .selected_text(
                            egui::RichText::new(crate::i18n::say(current.name()))
                            .size(px(11.5))
                            .color(palette.text),
                        )
                        .show_ui(ui, |ui| {
                            for key in crate::model::SortKey::ALL {
                                ui.selectable_value(&mut chosen, key, crate::i18n::say(key.name()));
                            }
                        });
                    if chosen != current {
                        app.set_sort(chosen, descending);
                    }
                    let arrow = if descending {
                        Glyph::ArrowDown
                    } else {
                        Glyph::ArrowUp
                    };
                    if mini_button(ui, arrow, true, palette)
                        .on_hover_text(if descending {
                            crate::i18n::say("по убыванию — нажмите для возрастания")
                        } else {
                            crate::i18n::say("по возрастанию — нажмите для убывания")
                        })
                        .clicked()
                    {
                        app.set_sort(current, !descending);
                    }
                });
            }
        }
    });
    ui.add_space(px(6.0));
}

/// Что делает строка списка по клику или через контекстное меню.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TrackAction {
    Play,
    Favorite,
    Search,
    Share,
    ShowInFolder,
    Eq,
    Delete,
    AddTo(i64),
    Detach(i64),
    MoveUp,
    MoveDown,
    DragStart,
}

fn tracks_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    page_header(app, ui, palette);
    let tracks = app.visible_tracks();
    if tracks.is_empty() {
        empty_state(app, ui, palette);
        return;
    }
    let ids: Vec<i64> = tracks.iter().map(|track| track.id).collect();
    let settings = theme::settings();
    let row_height = px(settings.row_height.max(28.0) * if settings.list_compact { 0.78 } else { 1.0 });
    // В очередях справа стоят стрелки перемещения — оставляем им место.
    let move_gutter = matches!(app.view, View::Queue | View::PlaylistDetail(_));
    let available = (ui.available_width() - px(24.0) - if move_gutter { px(34.0) } else { 0.0 })
        .max(px(120.0));
    let keys = columns::active_keys(&settings.columns);
    let layout = columns::layout(available, &keys);
    let playlists = app.playlists_snapshot();
    let current_playlist = match app.view {
        View::PlaylistDetail(id) => Some(id),
        _ => None,
    };

    let mut play: Option<i64> = None;
    let mut pending: Option<(i64, TrackAction)> = None;
    let playing_id = app.playing;
    let allow_move = matches!(app.view, View::Queue | View::PlaylistDetail(_));
    let sources = app.track_sources.clone();
    let art = &mut app.art;
    let mut rows_top: Option<f32> = None;
    let mut rows_start = 0usize;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, row_height, tracks.len(), |ui, range| {
            rows_start = range.start;
            rows_top = Some(ui.cursor().min.y);
            for index in range {
                let track = &tracks[index];
                let key = crate::art::track_key(track.id);
                if settings.show_covers {
                    art.ensure(&key, Some(&track.path));
                }
                let cover = if settings.show_covers { art.get(&key) } else { None };
                let playing = playing_id == Some(track.id);
                let source = sources.get(&track.path).map(|value| value.as_str());
                // Новый трек зазвучал — подводим строку в центр списка.
                if playing_id == Some(track.id) && app.centered_track != Some(track.id) {
                    let row_rect = Rect::from_min_size(
                        ui.cursor().min,
                        Vec2::new(ui.available_width(), row_height),
                    );
                    ui.scroll_to_rect(row_rect, Some(Align::Center));
                    app.centered_track = Some(track.id);
                }
                let delete_wait = app
                    .pending_delete
                    .map(|id| (id, app.delete_armed_at));
                match track_row(
                    ui,
                    track,
                    &layout,
                    row_height,
                    playing,
                    cover,
                    &playlists,
                    current_playlist,
                    source,
                    allow_move,
                    delete_wait,
                    palette,
                ) {
                    Some(TrackAction::Play) => play = Some(track.id),
                    Some(action) => pending = Some((track.id, action)),
                    None => {}
                }
            }
        });

    // Перетаскивание: пока кнопка зажата, трек едет туда, где курсор.
    if let Some(track_id) = app.dragging_track {
        let held = ui.ctx().input(|input| input.pointer.primary_down());
        if !held {
            app.dragging_track = None;
        } else if let (Some(top), Some(pointer)) = (rows_top, ui.ctx().pointer_interact_pos()) {
            let relative = ((pointer.y - top) / row_height).floor();
            if relative >= 0.0 {
                let target = rows_start + relative as usize;
                app.move_track_to(track_id, target.min(tracks.len().saturating_sub(1)));
            }
        }
    }

    if let Some((track_id, action)) = pending {
        match action {
            TrackAction::Favorite => app.toggle_favorite(track_id),
            TrackAction::ShowInFolder => app.show_in_explorer(track_id),
            TrackAction::AddTo(playlist) => app.add_to_playlist(track_id, playlist),
            TrackAction::Detach(playlist) => app.remove_from_playlist(playlist, track_id),
            TrackAction::Play => app.play_track(track_id, &ids),
            TrackAction::Eq => app.open_eq_target(crate::app::EqTarget::Track(track_id)),
            TrackAction::Search => app.search_for_track(track_id),
            TrackAction::Share => app.share_track(track_id),
            TrackAction::Delete => {
                if app.pending_delete == Some(track_id)
                    && app.delete_armed_at.elapsed() >= std::time::Duration::from_secs(3)
                {
                    app.delete_track_file(track_id);
                    app.pending_delete = None;
                } else {
                    app.ask_delete(track_id);
                }
            }
            TrackAction::DragStart => app.dragging_track = Some(track_id),
            TrackAction::MoveUp | TrackAction::MoveDown => {
                let delta = if matches!(action, TrackAction::MoveUp) { -1 } else { 1 };
                match app.view {
                    View::Queue => app.move_in_queue(track_id, delta),
                    View::PlaylistDetail(playlist) => app.move_in_playlist(playlist, track_id, delta),
                    _ => {}
                }
            }
        }
    } else if let Some(track_id) = play {
        app.play_track(track_id, &ids);
    }
}

/// Имя нового плейлиста из очереди: дата и время, чтобы не думать.
fn default_queue_name() -> String {
    let now = crate::app::now_text();
    let date = now.get(0..16).unwrap_or(crate::i18n::say("Очередь")).to_string();
    crate::i18n::fill("Очередь {}", &[&date])
}

/// Одна строка списка.
fn track_row(
    ui: &mut Ui,
    track: &Track,
    layout: &columns::Layout,
    row_height: f32,
    playing: bool,
    cover: Option<&egui::TextureHandle>,
    playlists: &[(i64, String, usize)],
    current_playlist: Option<i64>,
    source: Option<&str>,
    allow_move: bool,
    delete_wait: Option<(i64, std::time::Instant)>,
    palette: &Palette,
) -> Option<TrackAction> {
    let width = ui.available_width();
    // click_and_drag: строку можно зажать и тащить вверх-вниз.
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, row_height), Sense::click_and_drag());
    let card = rect.shrink2(Vec2::new(px(6.0), px(3.0)));
    let hover = ui.ctx().animate_bool_with_time(
        egui::Id::new(("row-hover", track.id)),
        response.hovered(),
        0.15,
    );
    if playing {
        ui.painter()
            .rect_filled(card, px(theme::corner(16.0)), palette.accent.gamma_multiply(0.16));
        ui.painter().rect_stroke(
            card,
            px(theme::corner(16.0)),
            egui::Stroke::new(1.0, palette.accent.gamma_multiply(0.5)),
            egui::StrokeKind::Inside,
        );
    } else {
        let base = 0.06 + 0.12 * hover;
        ui.painter().rect_filled(
            card,
            px(theme::corner(16.0)),
            theme::translucent(255, 255, 255, (base * 255.0) as u8),
        );
    }

    let text_color = if playing { palette.accent } else { palette.text };
    let font = egui::FontId::proportional(px(13.0));

    if let Some(left) = layout.left_of("cover") {
        let _ = left;
        let side = (row_height * 0.52).clamp(px(16.0), px(28.0));
        // Превью стоит внутри карточки с отступом и ровно по её центру по высоте.
        let cover_rect = Rect::from_center_size(
            Pos2::new(card.left() + px(9.0) + side * 0.5, card.center().y),
            Vec2::splat(side),
        );
        match cover {
            Some(texture) => {
                rounded_cover(ui.painter(), cover_rect, px(4.0), texture);
            }
            None => {
                draw_glyph(ui.painter(), cover_rect.center(), px(14.0), Glyph::Note, palette.muted)
            }
        }
    }
    for key in ["title", "artist", "album", "folder"] {
        let (Some(left), Some(width)) = (layout.left_of(key), layout.width_of(key)) else {
            continue;
        };
        let value = match key {
            "title" => track.title.clone(),
            "artist" => track.artist_or_unknown().to_string(),
            "album" => track.album_or_unknown().to_string(),
            _ => track
                .path
                .parent()
                .map(|parent| parent.to_string_lossy().to_string())
                .unwrap_or_default(),
        };
        let color = if key == "title" { text_color } else { palette.muted };
        if key == "title" {
            if let Some(source) = source {
                // Источник показываем серым сразу после названия.
                let small = egui::FontId::proportional(px(11.0));
                let tag = ui
                    .painter()
                    .layout_no_wrap(source.to_string(), small.clone(), palette.muted);
                let reserve = tag.size().x + px(8.0);
                let title = ellipsize(&value, width - px(12.0) - reserve, 13.0);
                let galley = ui.painter().layout_no_wrap(title, font.clone(), color);
                let origin = Pos2::new(rect.left() + left, rect.center().y - galley.size().y * 0.5);
                ui.painter().galley(origin, galley.clone(), color);
                ui.painter().galley(
                    Pos2::new(
                        origin.x + galley.size().x + px(8.0),
                        rect.center().y - tag.size().y * 0.5,
                    ),
                    tag,
                    palette.muted,
                );
            } else {
                ui.painter().text(
                    Pos2::new(rect.left() + left, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    ellipsize(&value, width - px(12.0), 13.0),
                    font.clone(),
                    color,
                );
            }
        } else {
            ui.painter().text(
                Pos2::new(rect.left() + left, rect.center().y),
                egui::Align2::LEFT_CENTER,
                ellipsize(&value, width - px(12.0), 13.0),
                font.clone(),
                color,
            );
        }
    }
    if let (Some(left), Some(width)) = (layout.left_of("duration"), layout.width_of("duration")) {
        ui.painter().text(
            Pos2::new(rect.left() + left + width - px(6.0), rect.center().y),
            egui::Align2::RIGHT_CENTER,
            format_duration(track.duration_ms),
            font.clone(),
            palette.muted,
        );
    }
    if let (Some(left), Some(width)) = (layout.left_of("quality"), layout.width_of("quality")) {
        let text = match track.bitrate {
            Some(bitrate) => crate::i18n::fill("{} кбит/с", &[&bitrate]),
            None => String::new(),
        };
        ui.painter().text(
            Pos2::new(rect.left() + left + width - px(6.0), rect.center().y),
            egui::Align2::RIGHT_CENTER,
            text,
            font,
            palette.muted,
        );
    }

    let mut action = None;
    egui::Popup::context_menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
        if ui.button(crate::i18n::say("Играть")).clicked() {
            action = Some(TrackAction::Play);
            ui.close();
        }
        let favorite = if track.favorite {
            crate::i18n::say("Убрать из избранного")
        } else {
            crate::i18n::say("В избранное")
        };
        if ui.button(favorite).clicked() {
            action = Some(TrackAction::Favorite);
            ui.close();
        }
        ui.menu_button(crate::i18n::say("Добавить в плейлист"), |ui| {
            if playlists.is_empty() {
                ui.label(crate::i18n::say("Плейлистов пока нет"));
                return;
            }
            for (id, name, _) in playlists {
                if ui.button(name).clicked() {
                    action = Some(TrackAction::AddTo(*id));
                    ui.close();
                }
            }
        });
        if ui.button(crate::i18n::say("Найти трек")).clicked() {
            action = Some(TrackAction::Search);
            ui.close();
        }
        if ui.button(crate::i18n::say("Поделиться файлом")).clicked() {
            action = Some(TrackAction::Share);
            ui.close();
        }
        if ui.button(crate::i18n::say("Эквалайзер и скорость…")).clicked() {
            action = Some(TrackAction::Eq);
            ui.close();
        }
        let deleting_this = matches!(delete_wait, Some((id, _)) if id == track.id);
        if deleting_this {
            let since = delete_wait.map(|(_, at)| at).unwrap_or_else(std::time::Instant::now);
            let left = (3.0 - since.elapsed().as_secs_f32()).max(0.0);
            let label = if left > 0.05 {
                crate::i18n::fill("Удалить трек через ({} с)", &[&(left.ceil() as u32)])
            } else {
                crate::i18n::say("Нажмите ещё раз — удалить трек").to_string()
            };
            if ui.button(label).clicked() {
                action = Some(TrackAction::Delete);
                if left <= 0.05 {
                    ui.close();
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        } else if ui.button(crate::i18n::say("Удалить с устройства…")).clicked() {
            action = Some(TrackAction::Delete);
        }
        if ui.button(crate::i18n::say("Показать файл в папке")).clicked() {
            action = Some(TrackAction::ShowInFolder);
            ui.close();
        }
        if let Some(playlist) = current_playlist {
            if ui.button(crate::i18n::say("Убрать из этого плейлиста")).clicked() {
                action = Some(TrackAction::Detach(playlist));
                ui.close();
            }
        }
    });

    if action.is_some() {
        return action;
    }
    if allow_move {
        // Стрелки перемещения — в правом краю строки.
        let side = px(20.0);
        let up_rect = Rect::from_center_size(
            Pos2::new(rect.right() - side * 1.4, rect.center().y - row_height * 0.18),
            Vec2::splat(side),
        );
        let down_rect = Rect::from_center_size(
            Pos2::new(rect.right() - side * 1.4, rect.center().y + row_height * 0.18),
            Vec2::splat(side),
        );
        let up = ui.interact(
            up_rect,
            egui::Id::new(("move-up", track.id)),
            Sense::click(),
        );
        let down = ui.interact(
            down_rect,
            egui::Id::new(("move-down", track.id)),
            Sense::click(),
        );
        for (hit, glyph, rect) in [
            (up.clone(), Glyph::ArrowUp, up_rect),
            (down.clone(), Glyph::ArrowDown, down_rect),
        ] {
            draw_glyph(
                ui.painter(),
                rect.center(),
                px(11.0),
                glyph,
                if hit.hovered() {
                    palette.text
                } else {
                    palette.muted
                },
            );
        }
        if up.clicked() {
            return Some(TrackAction::MoveUp);
        }
        if down.clicked() {
            return Some(TrackAction::MoveDown);
        }
        // Начало перетаскивания: саму перестановку делает список по позиции курсора.
        if response.drag_started() {
            return Some(TrackAction::DragStart);
        }
        if let Some(pointer) = ui.ctx().pointer_hover_pos() {
            // Рука — только у правого края, где живут стрелки.
            if pointer.x > rect.right() - px(44.0) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
        }
    }
    if response.clicked() {
        return Some(TrackAction::Play);
    }
    None
}

/// Крупный текст песни на весь экран с подсветкой текущей строки.
fn karaoke_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    let raw = app
        .current_track()
        .and_then(|track| track.lyrics.clone())
        .unwrap_or_default();
    if raw.trim().is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(px(80.0));
            let text = if app.playing.is_some() {
                crate::i18n::say("Текст ищется сам — или найдите его вручную")
            } else {
                crate::i18n::say("Включите трек, чтобы увидеть текст")
            };
            ui.label(egui::RichText::new(text).size(px(14.0)).color(palette.muted));
            ui.add_space(px(10.0));
            if ui.button(crate::i18n::say("Найти текст")).clicked() {
                app.search_for_current();
            }
        });
        return;
    }
    let doc = crate::lyrics::LyricsDoc::parse(&raw);
    let offset = app.lyrics_offset();
    let shifted = (app.position_ms as i64 - offset).max(0) as u64;
    let current = doc.line_at(shifted);
    let size = px(theme::settings().lyrics_size.max(18.0) * 1.6);
    let mut seek_to: Option<u64> = None;
    let mut close_karaoke = false;
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        if ui.button("−0.5").on_hover_text(crate::i18n::say("текст позже на 0.5 с")).clicked() {
            app.shift_lyrics(-500);
        }
        ui.label(
            egui::RichText::new(format!("{:+} мс", offset))
                .size(px(11.0))
                .color(palette.muted),
        );
        if ui.button("+0.5").on_hover_text(crate::i18n::say("текст раньше на 0.5 с")).clicked() {
            app.shift_lyrics(500);
        }
        if ui.button(crate::i18n::say("Сохранить .lrc рядом")).clicked() {
            app.save_lyrics_lrc();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(px(16.0));
            if ui
                .button("✕")
                .on_hover_text(crate::i18n::say("Закрыть караоке"))
                .clicked()
            {
                close_karaoke = true;
            }
        });
    });
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(px(40.0));
            ui.vertical_centered(|ui| {
                if doc.is_synced() {
                    for (index, (time, text)) in doc.synced.iter().enumerate() {
                        let active = current == Some(index);
                        let response = if active {
                            let next_time = doc
                                .synced
                                .get(index + 1)
                                .map(|(next, _)| *next)
                                .unwrap_or(*time + 4_000);
                            let span = next_time.saturating_sub(*time).max(1);
                            let progress = ((shifted.saturating_sub(*time)) as f32 / span as f32)
                                .clamp(0.0, 1.0);
                            let words: Vec<&str> = text.split_inclusive(' ').collect();
                            let lit = ((progress * words.len() as f32).ceil() as usize)
                                .min(words.len());
                            let mut job = egui::text::LayoutJob::default();
                            job.wrap.max_width = ui.available_width();
                            for (word_index, word) in words.iter().enumerate() {
                                job.append(
                                    word,
                                    0.0,
                                    egui::text::TextFormat {
                                        font_id: egui::FontId::proportional(size * 1.15),
                                        color: if word_index < lit {
                                            palette.accent
                                        } else {
                                            palette.muted
                                        },
                                        ..Default::default()
                                    },
                                );
                            }
                            ui.add(egui::Label::new(job).sense(Sense::click()))
                        } else {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(text).size(size).color(palette.muted),
                                )
                                .sense(Sense::click()),
                            )
                        };
                        // Прокручиваем только при смене строки, чтобы не выдёргивать текст из рук.
                        if active && app.karaoke_line != Some(index) {
                            response.scroll_to_me(Some(Align::Center));
                        }
                        if response.clicked() {
                            seek_to = Some((*time as i64 + offset).max(0) as u64);
                        }
                        ui.add_space(px(6.0));
                    }
                } else {
                    for line in doc.plain.lines() {
                        ui.label(egui::RichText::new(line).size(size).color(palette.text));
                        ui.add_space(px(6.0));
                    }
                    ui.add_space(px(16.0));
                    ui.label(
                        egui::RichText::new(crate::i18n::say("текст без таймкодов — подсветка строки недоступна"))
                            .size(px(11.0))
                            .color(palette.muted),
                    );
                }
            });
            ui.add_space(px(120.0));
        });
    app.karaoke_line = current;
    if close_karaoke {
        app.karaoke = false;
    }
    if let Some(position) = seek_to {
        app.seek(position);
    }
}

/// Растворение края: полоса из ступенек прозрачности от фона к тексту.

fn empty_state(app: &App, ui: &mut Ui, palette: &Palette) {
    ui.add_space(px(40.0));
    ui.vertical_centered(|ui| {
        let text = if app.folders().is_empty() {
            crate::i18n::say("Библиотека пуста. Кнопка «+» в шапке добавит папку с музыкой.")
        } else if app.scan_running() {
            crate::i18n::say("Идёт сканирование…")
        } else {
            crate::i18n::say("Ничего не найдено.")
        };
        ui.label(egui::RichText::new(text).size(px(14.0)).color(palette.muted));
    });
}

fn folders_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    page_header(app, ui, palette);
    let folders = app.folders();
    if folders.is_empty() {
        empty_state(app, ui, palette);
        return;
    }
    for folder in folders {
        let path = folder.path.clone();
        let label = path.to_string_lossy().to_string();
        let height = px(36.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        if response.hovered() {
            ui.painter()
                .rect_filled(rect.shrink2(Vec2::new(px(8.0), 0.0)), px(6.0), palette.card);
        }
        draw_glyph(
            ui.painter(),
            Pos2::new(rect.left() + px(20.0), rect.center().y),
            px(14.0),
            Glyph::Folder,
            palette.muted,
        );
        ui.painter().text(
            Pos2::new(rect.left() + px(40.0), rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(px(13.0)),
            palette.text,
        );
        response.context_menu(|ui| {
            if ui.button(crate::i18n::say("Открыть")).clicked() {
                app.view = View::FolderDetail(folder.id);
                ui.close();
            }
            if ui.button(crate::i18n::say("Обновить папку")).clicked() {
                app.scan_library();
                ui.close();
            }
            if ui
                .button(crate::i18n::say("Убрать из библиотеки (файлы остаются)"))
                .clicked()
            {
                app.remove_folder(folder.id);
                ui.close();
            }
        });
        if response.clicked() {
            app.view = View::FolderDetail(folder.id);
        }
    }
}

fn albums_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    page_header(app, ui, palette);
    let albums: Vec<(String, String, String, usize, Option<std::path::PathBuf>)> = app
        .albums
        .iter()
        .map(|album| {
            let source = album
                .track_ids
                .first()
                .and_then(|id| app.track_index.get(id))
                .map(|track| track.path.clone());
            (
                album.key.clone(),
                album.title.clone(),
                album.artist.clone(),
                album.track_ids.len(),
                source,
            )
        })
        .collect();
    if albums.is_empty() {
        empty_state(app, ui, palette);
        return;
    }

    let tile = px(150.0);
    let columns = ((ui.available_width() - px(24.0)) / (tile + px(12.0))).max(1.0) as usize;
    let mut open: Option<String> = None;
    let art = &mut app.art;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(px(4.0));
            for row in albums.chunks(columns) {
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    for (key, title, artist, count, source) in row {
                        ui.vertical(|ui| {
                            let art_key = crate::art::album_key(key);
                            if let Some(path) = source {
                                art.ensure(&art_key, Some(path));
                            }
                            let (cover_rect, response) = ui.allocate_exact_size(
                                Vec2::splat(tile),
                                Sense::click(),
                            );
                            ui.painter().rect_filled(cover_rect, px(8.0), palette.card);
                            if let Some(texture) = art.get(&art_key) {
                                rounded_cover(ui.painter(), cover_rect, px(8.0), texture);
                            } else {
                                draw_glyph(
                                    ui.painter(),
                                    cover_rect.center(),
                                    px(36.0),
                                    Glyph::Disc,
                                    palette.muted,
                                );
                            }
                            if response.hovered() {
                                ui.painter().rect_stroke(
                                    cover_rect,
                                    px(8.0),
                                    Stroke::new(1.0, palette.accent),
                                    StrokeKind::Inside,
                                );
                            }
                            if response.clicked() {
                                open = Some(key.clone());
                            }
                            ui.label(
                                egui::RichText::new(ellipsize(title, tile, 12.0))
                                    .size(px(12.0))
                                    .color(palette.text),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} · {count}",
                                    ellipsize(artist, tile, 10.0)
                                ))
                                .size(px(10.0))
                                .color(palette.muted),
                            );
                        });
                        ui.add_space(px(12.0));
                    }
                });
                ui.add_space(px(10.0));
            }
        });

    if let Some(key) = open {
        app.view = View::AlbumDetail(key);
    }
}

fn artists_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    page_header(app, ui, palette);
    let artists: Vec<(String, usize, usize)> = app
        .artists
        .iter()
        .map(|artist| (artist.name.clone(), artist.track_ids.len(), artist.album_count))
        .collect();
    if artists.is_empty() {
        empty_state(app, ui, palette);
        return;
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
    for (name, tracks, albums) in artists {
        let height = px(52.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        if response.hovered() {
            ui.painter()
                .rect_filled(rect.shrink2(Vec2::new(px(8.0), 0.0)), px(6.0), palette.card);
        }
        // Иконка исполнителя: аватар с площадки, а пока его нет — человечек.
        let icon_side = px(44.0);
        let icon_center = Pos2::new(
            rect.left() + px(16.0) + icon_side / 2.0,
            rect.center().y,
        );
        ui.painter()
            .circle_filled(icon_center, icon_side / 2.0, palette.card);
        let avatar = if ui.is_rect_visible(rect) {
            app.artist_icon(ui.ctx(), &name)
        } else {
            None
        };
        match avatar {
            Some(texture) => rounded_image(
                ui.painter(),
                Rect::from_center_size(icon_center, Vec2::splat(icon_side)),
                icon_side / 2.0,
                texture,
            ),
            None => draw_glyph(ui.painter(), icon_center, px(18.0), Glyph::User, palette.muted),
        }
        ui.painter().text(
            Pos2::new(rect.left() + px(16.0) + icon_side + px(10.0), rect.center().y),
            egui::Align2::LEFT_CENTER,
            name.clone(),
            egui::FontId::proportional(px(14.0)),
            palette.text,
        );
        ui.painter().text(
            Pos2::new(rect.right() - px(16.0), rect.center().y),
            egui::Align2::RIGHT_CENTER,
            crate::i18n::fill("{} / {} альб.", &[&tracks, &albums]),
            egui::FontId::proportional(px(12.0)),
            palette.muted,
        );
        if response.clicked() {
            app.view = View::ArtistDetail(name);
        }
    }
        });
}

fn plugin_ui_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    page_header(app, ui, palette);
    let Some(screen) = app.plugin_ui.as_ref() else {
        return;
    };
    if let Some(error) = screen.error.clone() {
        ui.vertical_centered(|ui| {
            ui.add_space(px(60.0));
            ui.label(egui::RichText::new(error).size(px(14.0)).color(palette.muted));
            ui.add_space(px(10.0));
            if ui.button(crate::i18n::say("Перезапустить")).clicked() {
                if let Some(screen) = app.plugin_ui.as_mut() {
                    screen.restart();
                }
            }
        });
        return;
    }
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(px(100.0)), ui.available_height().max(px(100.0))),
        Sense::hover(),
    );
    let origin = rect.min + Vec2::new(px(16.0), px(8.0));
    for item in &screen.items {
        match item {
            crate::app::plugin_ui::UiItem::Rect { x, y, w, h, r, fill } => {
                let color = if fill.trim().is_empty() {
                    palette.accent
                } else {
                    theme::parse_hex(fill)
                };
                ui.painter().rect_filled(
                    Rect::from_min_size(origin + Vec2::new(*x, *y), Vec2::new(*w, *h)),
                    px(*r),
                    color,
                );
            }
            crate::app::plugin_ui::UiItem::Text { x, y, text, size, color } => {
                let color = if color.trim().is_empty() {
                    palette.text
                } else {
                    theme::parse_hex(color)
                };
                ui.painter().text(
                    origin + Vec2::new(*x, *y),
                    egui::Align2::LEFT_TOP,
                    text,
                    egui::FontId::proportional(px(*size)),
                    color,
                );
            }
        }
    }
}

fn stats_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    page_header(app, ui, palette);
    let stats = app.stats(30);
    let hours = stats.total_ms as f64 / 3_600_000.0;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                for (value, label) in [
                    (format!("{hours:.1}"), crate::i18n::say("часов за 30 дней")),
                    (format!("{}", stats.tracks), crate::i18n::say("треков слушали")),
                    (format!("{}", stats.top_artists.len()), crate::i18n::say("исполнителей в топе")),
                ] {
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(value)
                                .size(px(23.0))
                                .strong()
                                .color(palette.text),
                        );
                        ui.label(
                            egui::RichText::new(label)
                                .size(px(11.5))
                                .color(palette.muted),
                        );
                    });
                    ui.add_space(px(24.0));
                }
            });
            ui.add_space(px(12.0));
            let max_artist = stats.top_artists.iter().map(|(_, count)| *count).max().unwrap_or(1).max(1);
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                ui.label(egui::RichText::new(crate::i18n::say("Топ исполнителей")).strong().color(palette.text));
            });
            for (name, count) in stats.top_artists.iter().take(10) {
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    ui.add_sized([px(180.0), px(18.0)], egui::Label::new(name.clone()));
                    let width = ui.available_width().max(px(80.0)) - px(60.0);
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, px(14.0)), Sense::hover());
                    let filled = width * (*count as f32 / max_artist as f32);
                    ui.painter().rect_filled(rect, px(2.0), theme::translucent(255, 255, 255, 14));
                    ui.painter().rect_filled(
                        Rect::from_min_size(rect.min, Vec2::new(filled.max(px(2.0)), rect.height())),
                        px(2.0),
                        palette.accent.gamma_multiply(0.8),
                    );
                    ui.label(egui::RichText::new(format!("{count}")).size(px(11.0)).color(palette.muted));
                });
            }
            ui.add_space(px(10.0));
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                ui.label(egui::RichText::new(crate::i18n::say("Топ треков")).strong().color(palette.text));
            });
            for (index, (name, count)) in stats.top_tracks.iter().take(10).enumerate() {
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    ui.label(
                        egui::RichText::new(format!("{}. {name} — {count}", index + 1))
                            .size(px(12.0))
                            .color(palette.text),
                    );
                });
            }
            if !stats.by_day.is_empty() {
                ui.add_space(px(10.0));
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    ui.label(egui::RichText::new(crate::i18n::say("По дням")).strong().color(palette.text));
                });
                let max_day = stats.by_day.iter().map(|(_, ms)| *ms).max().unwrap_or(1).max(1);
                let chart = (ui.available_width() - px(32.0)).max(px(120.0));
                let (rect, _) = ui.allocate_exact_size(Vec2::new(chart, px(80.0)), Sense::hover());
                let bar = rect.width() / stats.by_day.len().max(1) as f32;
                for (index, (_, ms)) in stats.by_day.iter().enumerate() {
                    let height = rect.height() * (*ms as f32 / max_day as f32);
                    let bar_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + bar * index as f32 + px(1.0), rect.bottom() - height),
                        Vec2::new((bar - px(2.0)).max(px(2.0)), height.max(px(2.0))),
                    );
                    ui.painter().rect_filled(bar_rect, px(2.0), palette.accent.gamma_multiply(0.75));
                }
            }
        });
}

fn playlists_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    page_header(app, ui, palette);
    let playlists = app.playlists_snapshot();

    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        if ui.button(crate::i18n::t("playlists.new")).clicked() {
            app.create_playlist(crate::i18n::t("playlists.new"));
        }
        if ui.button(crate::i18n::t("playlists.import")).clicked() {
            app.import_playlist_file();
        }
        if ui.button(crate::i18n::t("playlists.export")).clicked() {
            app.export_library_file();
        }
        if ui
            .button(crate::i18n::say("Открыть .cue"))
            .on_hover_text(crate::i18n::say("альбом одним файлом: треки из разметки пойдут в очередь"))
            .clicked()
        {
            app.open_cue_file();
        }
        if ui
            .button(crate::i18n::say("Перенести плейлист"))
            .on_hover_text(crate::i18n::say(
                "чужой плейлист по ссылке или списком: скачаем и заведём свой",
            ))
            .clicked()
        {
            app.open_transfer();
        }
    });
    ui.add_space(px(6.0));
    // Умные плейлисты: считаются по правилу, хранить их не нужно.
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(
            egui::RichText::new(crate::i18n::t("smart.caption"))
                .size(px(11.0))
                .color(palette.muted),
        );
        for rule in crate::app::SmartList::all() {
            let active = app.view == View::Smart(rule);
            if ui
                .add(egui::Button::new(rule.title()).selected(active))
                .on_hover_text(rule.hint())
                .clicked()
            {
                app.view = View::Smart(rule);
            }
        }
        let custom: Vec<String> = app
            .config
            .settings
            .smart_rules
            .iter()
            .map(|rule| rule.name.clone())
            .collect();
        let mut remove_rule: Option<String> = None;
        for name in custom {
            let active = app.view == View::SmartRule(name.clone());
            if ui
                .add(egui::Button::new(name.clone()).selected(active))
                .clicked()
            {
                app.view = View::SmartRule(name.clone());
            }
            if ui
                .small_button("×")
                .on_hover_text(crate::i18n::say("Удалить правило"))
                .clicked()
            {
                remove_rule = Some(name);
            }
        }
        if let Some(name) = remove_rule {
            app.config.settings.smart_rules.retain(|rule| rule.name != name);
            if app.view == View::SmartRule(name) {
                app.view = View::Playlists;
            }
            app.mark_dirty();
        }
        if ui.button(crate::i18n::say("Новое правило…")).clicked() {
            app.smart_draft = crate::smart::SmartRule::new("");
            app.show_smart_editor = true;
        }
    });
    ui.add_space(px(6.0));

    if playlists.is_empty() {
        ui.add_space(px(12.0));
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            ui.label(
                egui::RichText::new(crate::i18n::t("playlists.empty"))
                    .size(px(12.0))
                    .color(palette.muted),
            );
        });
        return;
    }

    let mut deleted = None;
    let mut renamed: Option<(i64, String)> = None;
    for (id, name, count) in playlists {
        let height = px(38.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        if response.hovered() {
            ui.painter()
                .rect_filled(rect.shrink2(Vec2::new(px(8.0), 0.0)), px(6.0), palette.card);
        }
        let renaming = matches!(&app.playlist_rename, Some((current, _)) if *current == id);
        if renaming {
            let mut value = app
                .playlist_rename
                .as_ref()
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            let field = ui.put(
                Rect::from_min_size(
                    Pos2::new(rect.left() + px(16.0), rect.center().y - px(10.0)),
                    Vec2::new(px(240.0), px(22.0)),
                ),
                egui::TextEdit::singleline(&mut value),
            );
            if field.changed() {
                app.playlist_rename = Some((id, value.clone()));
            }
            if field.lost_focus() || ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                renamed = Some((id, value));
            }
        } else {
            let side = px(28.0);
            let center = Pos2::new(rect.left() + px(16.0) + side / 2.0, rect.center().y);
            ui.painter().rect_filled(
                Rect::from_center_size(center, Vec2::splat(side)),
                px(6.0),
                palette.card,
            );
            match app.playlist_cover(id) {
                Some(texture) => rounded_image(
                    ui.painter(),
                    Rect::from_center_size(center, Vec2::splat(side)),
                    px(6.0),
                    texture,
                ),
                None => draw_glyph(ui.painter(), center, px(12.0), Glyph::Note, palette.muted),
            }
            ui.painter().text(
                Pos2::new(rect.left() + px(16.0) + side + px(10.0), rect.center().y),
                egui::Align2::LEFT_CENTER,
                ellipsize(&name, px(300.0), 14.0),
                egui::FontId::proportional(px(14.0)),
                palette.text,
            );
            ui.painter().text(
                Pos2::new(rect.right() - px(16.0), rect.center().y),
                egui::Align2::RIGHT_CENTER,
                format!("{count}"),
                egui::FontId::proportional(px(12.0)),
                palette.muted,
            );
        }

        response.context_menu(|ui| {
            if ui.button(crate::i18n::say("Открыть")).clicked() {
                app.view = View::PlaylistDetail(id);
                ui.close();
            }
            if ui.button(crate::i18n::say("Переименовать")).clicked() {
                app.playlist_rename = Some((id, name.clone()));
                ui.close();
            }
            if ui.button(crate::i18n::say("Эквалайзер и скорость…")).clicked() {
                app.open_eq_target(crate::app::EqTarget::Playlist(id));
                ui.close();
            }
            if ui
                .button(crate::i18n::say("Добавить очередь сюда"))
                .on_hover_text(crate::i18n::say("все треки из очереди встанут в конец плейлиста"))
                .clicked()
            {
                app.add_queue_to_playlist(id);
                ui.close();
            }
            if ui.button(crate::i18n::say("Экспорт в .m3u")).clicked() {
                app.export_playlist_file(id);
                ui.close();
            }
            // Удаление плейлиста — с отсчётом три секунды.
            let armed = app
                .playlist_delete_armed
                .filter(|(armed_id, _)| *armed_id == id)
                .map(|(_, at)| at.elapsed());
            match armed {
                Some(waited) if waited < std::time::Duration::from_secs(3) => {
                    let left = 3u64.saturating_sub(waited.as_secs());
                    if ui
                        .add_enabled(false, egui::Button::new(crate::i18n::fill("Подождите {} с…", &[&left])))
                        .clicked()
                    {}
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(200));
                }
                Some(_) => {
                    if ui
                        .button(egui::RichText::new(crate::i18n::say("Точно удалить")).color(palette.accent))
                        .clicked()
                    {
                        deleted = Some(id);
                        app.playlist_delete_armed = None;
                        ui.close();
                    }
                }
                None => {
                    if ui.button(crate::i18n::say("Удалить плейлист")).clicked() {
                        app.playlist_delete_armed = Some((id, std::time::Instant::now()));
                    }
                }
            }
        });
        if response.clicked() && !renaming {
            app.view = View::PlaylistDetail(id);
        }
    }

    if let Some(id) = deleted {
        app.delete_playlist(id);
    }
    if let Some((id, name)) = renamed {
        app.rename_playlist(id, &name);
        app.playlist_rename = None;
    }
}

/// Верхние разделы настроек; у «Оформления» и «Системы» есть подстраницы.
/// Процессы, которые должны идти через VPN: сам плеер, загрузчик и конвертер.
/// Список копируется кнопкой в аккаунтах и лежит в `docs/VPN.md`.
const VPN_PROCESSES: &str = "Musicol.exe\nyt-dlp.exe\nffmpeg.exe\nffprobe.exe\ndownloader.exe";

const SETTINGS_TABS: [&str; 4] = ["Оформление", "Плеер", "Источники", "Система"];

/// Подписи подстраниц; у разделов без подстраниц — одна запись.
const SETTINGS_PAGES: [&[&str]; 4] = [
    &["Стили", "Фон", "Эффекты", "Шрифты", "Треки", "Панели"],
    &["Звук", "Переходы"],
    &["Сервисы", "Загрузки", "Тексты"],
    &["Общие", "Клавиши", "Аккаунты", "Расширения"],
];

/// Слова для поиска в шапке: по ним открывается нужная подстраница.
const SETTINGS_KEYWORDS: [&[&[&str]]; 4] = [
    &[
        &["стил", "схем", "палитр", "цвет", "акцент", "праздник", "новый год", "хэллоуин", "мая", "влюблён"],
        &["фон", "градиент", "размытие", "затемнение", "картин"],
        &["волн", "эффект", "свечен", "прозрачн"],
        &["шрифт", "размер шрифта", "текст песни"],
        &["строка", "список", "плотност", "обложк", "колонк", "треки", "имена"],
        &["панел", "навигац", "карточк", "масштаб интерфейса", "разделы слева", "скруглен"],
    ],
    &[
        &["буфер", "replaygain", "скорость", "плеер", "клик", "звук", "похож"],
        &["переход", "кроссфейд", "затухан", "плавн"],
    ],
    &[
        &["источник", "itunes", "deezer", "musicbrainz", "spotify", "сервис"],
        &["скачив", "допуск", "папк", "загруз", "дооформ"],
        &["текст", "лирик", "авто"],
    ],
    &[
        &["трей", "автозапуск", "дубликат", "систем", "данные", "крестик"],
        &["клавиш", "сочетани", "горяч"],
        &["аккаунт", "вход", "браузер", "токен", "яндекс", "soundcloud"],
        &["расширен", "плагин", "plugin", "установк", "внешн"],
    ],
];

/// Подходит ли подстраница под поисковый запрос (уже в нижнем регистре).
fn settings_matches(tab: usize, page: usize, query: &str) -> bool {
    SETTINGS_KEYWORDS[tab][page]
        .iter()
        .any(|word| word.contains(query) || query.contains(word))
}

/// Согласует раздел и подстраницу: устаревшие номера сбрасываются, а поисковый
/// запрос открывает первую подходящую подстраницу.
fn settings_target(tab: usize, page: usize, search: &str) -> (usize, usize) {
    let tab = if tab < SETTINGS_TABS.len() { tab } else { 0 };
    let page = if page < SETTINGS_PAGES[tab].len() {
        page
    } else {
        0
    };
    let query = search.trim().to_lowercase();
    if query.is_empty() || settings_matches(tab, page, &query) {
        return (tab, page);
    }
    for (index, pages) in SETTINGS_PAGES.iter().enumerate() {
        for candidate in 0..pages.len() {
            if settings_matches(index, candidate, &query) {
                return (index, candidate);
            }
        }
    }
    (tab, page)
}

/// Название вкладки настроек: по ключу, если перевод есть.
fn tab_title(index: usize) -> String {
    let translated = crate::i18n::t(&format!("tab.{index}"));
    if !translated.is_empty() {
        return translated.to_string();
    }
    SETTINGS_TABS.get(index).copied().unwrap_or("").to_string()
}

/// Название подстраницы настроек: по ключу, если перевод есть.
fn page_title(tab: usize, page: usize) -> String {
    let translated = crate::i18n::t(&format!("page.{tab}.{page}"));
    if !translated.is_empty() {
        return translated.to_string();
    }
    SETTINGS_PAGES
        .get(tab)
        .and_then(|pages| pages.get(page))
        .copied()
        .unwrap_or("")
        .to_string()
}

fn settings_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    let mut settings = theme::settings();
    let mut changed = false;

    let (tab, page) = settings_target(app.settings_tab, app.settings_page, &app.search);
    app.settings_tab = tab;
    app.settings_page = page;

    let query = app.search.trim().to_lowercase();
    let matches = |tab: usize, page: usize| query.is_empty() || settings_matches(tab, page, &query);
    let tab_visible = |tab: usize| (0..SETTINGS_PAGES[tab].len()).any(|page| matches(tab, page));

    let area = ui.available_rect_before_wrap();
    // В узком окне отдаём больше места содержимому.
    let nav_width = if area.width() < px(760.0) {
        px(150.0)
    } else {
        px(210.0)
    };
    let nav_rect = Rect::from_min_size(
        area.min + Vec2::new(px(14.0), px(12.0)),
        Vec2::new(nav_width, area.height() - px(24.0)),
    );
    let body_rect = Rect::from_min_max(
        Pos2::new(nav_rect.right() + px(14.0), nav_rect.top()),
        Pos2::new(area.right() - px(14.0), nav_rect.bottom()),
    );
    let radius = px(theme::settings().panel_radius).max(2.0);

    // ---------- Слева: разделы ----------
    let mut nav = ui.new_child(egui::UiBuilder::new().max_rect(nav_rect));
    nav.painter().rect_filled(
        nav_rect,
        radius as u8,
        theme::translucent(255, 255, 255, 10),
    );
    nav.painter().rect_stroke(
        nav_rect,
        radius as u8,
        egui::Stroke::new(1.0, theme::translucent(255, 255, 255, 18)),
        egui::StrokeKind::Inside,
    );
    nav.add_space(px(8.0));
    for (index, _) in SETTINGS_TABS.iter().enumerate() {
        if !tab_visible(index) {
            continue;
        }
        let name = tab_title(index);
        let selected = app.settings_tab == index;
        let height = px(40.0);
        let (rect, response) = nav.allocate_exact_size(
            Vec2::new(nav.available_width() - px(12.0), height),
            Sense::click(),
        );
        let hover = nav
            .ctx()
            .animate_bool_with_time(egui::Id::new(("settings-tab", index)), response.hovered(), 0.12);
        if selected {
            nav.painter().rect_filled(
                rect,
                px(theme::corner(12.0)),
                theme::translucent(255, 255, 255, 16),
            );
            // Линия стоит по центру между краем плашки и текстом.
            let line = Rect::from_min_size(
                Pos2::new(rect.left() + px(8.0), rect.top() + px(8.0)),
                Vec2::new(px(3.0), rect.height() - px(16.0)),
            );
            nav.painter().rect_filled(line, px(2.0), palette.accent);
        } else if hover > 0.01 {
            nav.painter().rect_filled(
                rect,
                px(theme::corner(12.0)),
                theme::translucent(255, 255, 255, (10.0 * hover) as u8),
            );
        }
        nav.painter().text(
            Pos2::new(rect.left() + px(18.0), rect.center().y),
            egui::Align2::LEFT_CENTER,
            &name,
            egui::FontId::proportional(px(14.5)),
            if selected { palette.accent } else { palette.text },
        );
        if response.clicked() && app.settings_tab != index {
            app.settings_tab = index;
            app.settings_page = 0;
        }
    }

    // ---------- Справа: подразделы и содержимое ----------
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(body_rect));
    body.horizontal(|ui| {
        ui.label(
            egui::RichText::new(tab_title(app.settings_tab))
                .size(px(22.0))
                .strong()
                .color(palette.text),
        );
        ui.add_space(px(14.0));
        let pages = SETTINGS_PAGES[app.settings_tab];
        for (index, _name) in pages.iter().enumerate() {
            let name = page_title(app.settings_tab, index);
            if !matches(app.settings_tab, index) {
                continue;
            }
            let selected = app.settings_page == index;
            if pill_button(ui, &name, selected, palette).clicked() {
                app.settings_page = index;
            }
        }
    });
    body.add_space(px(10.0));

    let card_rect = body.available_rect_before_wrap();
    body.painter().rect_filled(
        card_rect,
        radius as u8,
        theme::translucent(12, 22, 19, 214),
    );
    body.painter().rect_stroke(
        card_rect,
        radius as u8,
        egui::Stroke::new(1.0, theme::translucent(255, 255, 255, 16)),
        egui::StrokeKind::Inside,
    );
    let inner = card_rect.shrink(px(18.0));
    let mut card = body.new_child(egui::UiBuilder::new().max_rect(inner));
    egui::ScrollArea::vertical()
        .id_salt("settings-scroll")
        .auto_shrink([false, false])
        .show(&mut card, |ui| match app.settings_tab {
            0 => {
                if app.settings_page >= 3 {
                    // «Шрифты», «Треки» и «Панели» — бывший раздел «Интерфейс».
                    let page = app.settings_page - 2;
                    section_interface(app, ui, palette, page, &mut settings, &mut changed);
                } else {
                    section_appearance(app, ui, palette, app.settings_page, &mut settings, &mut changed);
                }
            }
            1 => section_player(app, ui, palette, app.settings_page, &mut settings, &mut changed),
            2 => section_library(app, ui, palette, app.settings_page, &mut settings, &mut changed),
            _ => section_system(app, ui, palette, app.settings_page, &mut settings, &mut changed),
        });

    if changed {
        theme::apply(&settings);
        app.config.settings = settings;
        app.mark_dirty();
    }
}

/// Оформление: «Цвета» — готовые стили и палитра, «Фон» — градиент, картинка и украшения.
fn section_appearance(
    app: &mut App,
    ui: &mut Ui,
    palette: &Palette,
    page: usize,
    settings: &mut theme::Settings,
    changed: &mut bool,
) {
    // Первая подстраница — «Стили»: схема задаёт и цвета, и украшения сразу.
    if page == 0 {
        style_picker(ui, settings, changed, palette);
        ui.add_space(px(8.0));
        color_row(ui, crate::i18n::say("Акцент"), &mut settings.accent, changed);
        color_row(ui, crate::i18n::say("Фон"), &mut settings.bg, changed);
        color_row(ui, crate::i18n::say("Карточки"), &mut settings.card, changed);
        color_row(ui, crate::i18n::say("Текст"), &mut settings.text, changed);
        color_row(ui, crate::i18n::say("Второй план"), &mut settings.muted, changed);
        caption(
            ui,
            crate::i18n::say("праздничные схемы включают свои украшения: снег, паутину, салют или сердца — отдельно их не выбрать"),
            palette,
        );
        return;
    }
    // Дальше идут «Фон» и «Эффекты» — их номера сдвинулись на единицу.
    let page = page - 1;

    if page == 0 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        *changed |= ui
            .checkbox(&mut settings.gradient_enabled, crate::i18n::say("Градиент на фоне"))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Источник цвета"));
        let mut source = settings.gradient_source.clone();
        egui::ComboBox::from_id_salt("gradient-source")
            .selected_text(source.clone())
            .show_ui(ui, |ui| {
                for name in [crate::i18n::say("Свои цвета"), crate::i18n::say("Под обложку")] {
                    if ui.selectable_value(&mut source, name.to_string(), name).clicked() {
                        *changed = true;
                    }
                }
            });
        settings.gradient_source = source;
        if settings.gradient_source == "Под обложку" {
            let color = app.cover_gradient_color();
            match color {
                Some(color) => {
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::splat(px(16.0)), Sense::hover());
                    ui.painter().rect_filled(rect, px(4.0), color);
                }
                None => {
                    ui.label(
                        egui::RichText::new(crate::i18n::say("у обложки нет яркого цвета"))
                            .size(px(10.5))
                            .color(palette.muted),
                    );
                }
            }
        }
    });
    caption(
        ui,
        crate::i18n::say("«Под обложку» берёт самый насыщенный цвет обложки играющего трека"),
        palette,
    );
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Вид"));
        let mut kind = settings.gradient_kind.clone();
        egui::ComboBox::from_id_salt("gradient-kind")
            .selected_text(kind.clone())
            .show_ui(ui, |ui| {
                for name in [crate::i18n::say("Линейный"), crate::i18n::say("Радиальный")] {
                    if ui.selectable_value(&mut kind, name.to_string(), name).clicked() {
                        *changed = true;
                    }
                }
            });
        settings.gradient_kind = kind;
        if settings.gradient_kind != "Радиальный" {
            ui.add_space(px(10.0));
            ui.label(crate::i18n::say("Угол, °"));
            *changed |= ui
                .add(egui::Slider::new(&mut settings.gradient_angle, 0.0..=360.0).suffix("°"))
                .changed();
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Сила"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.gradient_strength, 0.0..=1.0))
            .changed();
    });
    caption(
        ui,
        crate::i18n::say("0 — фон однотонный, 1 — цвета такие, как выбраны"),
        palette,
    );

    // Цвета градиента: порядок, добавление и удаление.
    let mut colors = theme::gradient_colors(settings);
    let mut remove: Option<usize> = None;
    let mut shift: Option<(usize, usize)> = None;
    for index in 0..colors.len() {
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            if mini_button(ui, Glyph::ArrowUp, index > 0, palette)
                .on_hover_text(crate::i18n::say("выше"))
                .clicked()
                && index > 0
            {
                shift = Some((index, index - 1));
            }
            if mini_button(ui, Glyph::ArrowDown, index + 1 < colors.len(), palette)
                .on_hover_text(crate::i18n::say("ниже"))
                .clicked()
                && index + 1 < colors.len()
            {
                shift = Some((index, index + 1));
            }
            let mut rgb = theme::parse_hex(&colors[index]);
            let mut channels = [rgb.r(), rgb.g(), rgb.b()];
            if ui.color_edit_button_srgb(&mut channels).changed() {
                rgb = Color32::from_rgb(channels[0], channels[1], channels[2]);
                colors[index] = theme::to_hex(rgb);
                *changed = true;
            }
            ui.label(
                egui::RichText::new(colors[index].clone())
                    .size(px(10.0))
                    .color(palette.muted),
            );
            if colors.len() > 2
                && mini_button(ui, Glyph::Close, true, palette)
                    .on_hover_text(crate::i18n::say("убрать цвет"))
                    .clicked()
            {
                remove = Some(index);
            }
        });
    }
    if let Some((from, to)) = shift {
        colors.swap(from, to);
        *changed = true;
    }
    if let Some(index) = remove {
        colors.remove(index);
        *changed = true;
    }
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        if ui
            .add_enabled(colors.len() < 5, egui::Button::new(crate::i18n::say("+ Добавить цвет")))
            .clicked()
        {
            let last = colors.last().cloned().unwrap_or_else(|| "#080D0C".to_string());
            colors.push(last);
            *changed = true;
        }
        if ui.button(crate::i18n::say("Сбросить")).clicked() {
            colors = vec![settings.accent.clone(), settings.bg.clone()];
            settings.gradient_angle = 180.0;
            *changed = true;
        }
    });
    if *changed {
        settings.gradient_colors = colors;
    }

    // Предпросмотр прямо здесь: картинка со скруглением, как будет на фоне.
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        let width = (ui.available_width() - px(24.0)).max(px(120.0));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, px(56.0)), Sense::hover());
        ui.painter()
            .rect_filled(rect, px(theme::corner(10.0)), palette.bg);
        let stops: Vec<(Color32, f32)> = gradient_stops_for(app, settings)
            .into_iter()
            .map(|(color, position)| {
                (
                    palette
                        .bg
                        .lerp_to_gamma(color, settings.gradient_strength.max(0.35)),
                    position,
                )
            })
            .collect();
        let scale = ui.ctx().pixels_per_point().max(1.0);
        let size = [
            (rect.width() * scale) as u32,
            (rect.height() * scale) as u32,
        ];
        let texture = app.gradient_preview(
            ui.ctx(),
            size,
            &stops,
            settings.gradient_angle,
            settings.gradient_kind == "Радиальный",
            settings.gradient_strength,
        );
        if let Some(texture) = texture {
            let shape = egui::epaint::RectShape::new(
                rect,
                px(10.0),
                Color32::WHITE,
                egui::Stroke::NONE,
                egui::StrokeKind::Inside,
            )
            .with_texture(texture, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
            ui.painter().add(egui::Shape::Rect(shape));
        }
    });    }

    if page == 1 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        *changed |= ui
            .checkbox(&mut settings.decor_enabled, crate::i18n::say("Сезонные украшения (снег, паутина, салют, сердца)"))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Прозрачность панелей"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.panel_opacity, 40..=255))
            .changed();
    });    }

    if page == 0 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        if ui.button(crate::i18n::say("Выбрать картинку фона")).clicked() {
            if let Some(file) = rfd::FileDialog::new()
                .add_filter(crate::i18n::say("картинки"), &["png", "jpg", "jpeg", "webp", "bmp"])
                .pick_file()
            {
                settings.background_image = file.to_string_lossy().to_string();
                *changed = true;
            }
        }
        if !settings.background_image.is_empty() && ui.button(crate::i18n::say("Убрать")).clicked() {
            settings.background_image.clear();
            *changed = true;
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Размытие фона"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.background_blur, 0.0..=40.0))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Затемнение фона"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.background_dim, 0.0..=90.0))
            .changed();
    });    }

    if page == 1 {
    ui.add_space(px(8.0));
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        *changed |= ui
            .checkbox(&mut settings.waves_enabled, crate::i18n::say("Волны на фоне"))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Количество волн"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.waves_count, 3..=12))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Толщина, %"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.waves_thickness, 40..=200))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Яркость, %"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.waves_strength, 30..=200))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Прозрачность, %"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.waves_opacity, 0..=100))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Скорость"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.waves_speed, 0..=100))
            .changed();
    });
    caption(ui, crate::i18n::say("0 — волны стоят на месте"), palette);
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Мягкость, %"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.waves_smooth, 0..=100))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Цвет волн"));
        let mut color = if settings.waves_color.trim().is_empty() {
            palette.accent
        } else {
            theme::parse_hex(&settings.waves_color)
        };
        let mut channels = [color.r(), color.g(), color.b()];
        if ui.color_edit_button_srgb(&mut channels).changed() {
            color = Color32::from_rgb(channels[0], channels[1], channels[2]);
            settings.waves_color = theme::to_hex(color);
            *changed = true;
        }
        if ui.button(crate::i18n::say("Как акцент")).clicked() {
            settings.waves_color.clear();
            *changed = true;
        }
    });

    // Предпросмотр волн: небольшая полоса с текущими параметрами.
    ui.add_space(px(6.0));
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        let width = (ui.available_width() - px(24.0)).max(px(120.0));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, px(64.0)), Sense::hover());
        ui.painter()
            .rect_filled(rect, px(theme::corner(10.0)), palette.bg);
        let scale = ui.ctx().pixels_per_point().max(1.0);
        let texture = app.waves_preview(
            ui.ctx(),
            [
                (rect.width() * scale) as u32,
                (rect.height() * scale) as u32,
            ],
            settings,
            palette,
        );
        if let Some(texture) = texture {
            let shape = egui::epaint::RectShape::new(
                rect,
                px(10.0),
                Color32::WHITE,
                egui::Stroke::NONE,
                egui::StrokeKind::Inside,
            )
            .with_texture(texture, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
            ui.painter().add(egui::Shape::Rect(shape));
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Скругление панелей, px"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.panel_radius, 0.0..=32.0))
            .changed();
    });
    };

}

/// Плеер: буфер звука, ReplayGain, скорость и поведение по клику.
fn section_player(
    app: &mut App,
    ui: &mut Ui,
    palette: &Palette,
    page: usize,
    settings: &mut theme::Settings,
    changed: &mut bool,
) {
    if page == 0 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Буфер звука, мс"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.audio_buffer_ms, 20..=400))
            .changed();
    });
    caption(
        ui,
        crate::i18n::say("меньше — отзывчивее, больше — устойчивее при нагрузке"),
        palette,
    );
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label("ReplayGain");
        let mut rg = app.config.rg.clone();
        egui::ComboBox::from_id_salt("rg-mode")
            .selected_text(rg_name(&rg))
            .show_ui(ui, |ui| {
                for (value, name) in [
                    ("Off", crate::i18n::say("Выключен")),
                    ("Track", crate::i18n::say("По треку")),
                    ("Album", crate::i18n::say("По альбому")),
                ] {
                    if ui.selectable_value(&mut rg, value.to_string(), name).clicked() {
                        *changed = true;
                    }
                }
            });
        if app.config.rg != rg {
            app.config.rg = rg;
            app.mark_dirty();
            app.restart_throttled();
        }
        let mut chosen_device = settings.output_device.clone();
        let devices = crate::audio::output_devices();
        let shown = if chosen_device.is_empty() {
            crate::i18n::say("по умолчанию").to_string()
        } else {
            chosen_device.clone()
        };
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            ui.label(crate::i18n::say("Устройство вывода"));
            egui::ComboBox::from_id_salt("output-device")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen_device, String::new(), crate::i18n::say("по умолчанию"));
                    for name in &devices {
                        ui.selectable_value(&mut chosen_device, name.clone(), name.clone());
                    }
                });
        });
        if chosen_device != settings.output_device {
            // Пишем сразу в настройки: перезапуск звука читает их, а не копию в окне.
            settings.output_device = chosen_device.clone();
            app.config.settings.output_device = chosen_device;
            app.mark_dirty();
            app.restart_audio();
            *changed = true;
        }
        let mut big = settings.big_buffer;
        if ui
            .checkbox(&mut big, crate::i18n::say("Большой буфер (HDD и сеть)"))
            .on_hover_text(
                crate::i18n::say("вдвое больше запаса звука и буфер вывода 200 мс: для медленных дисков и сетевых папок. Перемотка станет чуть менее отзывчивой"),
            )
            .changed()
        {
            settings.big_buffer = big;
            settings.audio_buffer_ms = if big { 200 } else { 80 };
            app.config.settings.big_buffer = big;
            app.config.settings.audio_buffer_ms = settings.audio_buffer_ms;
            crate::audio::set_big_buffer(big);
            app.mark_dirty();
            app.restart_audio();
            *changed = true;
        }
        let mut exclusive = settings.wasapi_exclusive;
        if ui
            .checkbox(&mut exclusive, crate::i18n::say("Эксклюзивный режим (WASAPI)"))
            .on_hover_text(
                crate::i18n::say("звук идёт прямо в устройство, мимо микшера Windows: другие программы в это время звука не получат. Кроссфейд и мэшап в этом режиме не работают; при ошибке плеер вернётся к обычному выходу"),
            )
            .changed()
        {
            settings.wasapi_exclusive = exclusive;
            app.config.settings.wasapi_exclusive = exclusive;
            app.mark_dirty();
            app.restart_audio();
            *changed = true;
        }
        *changed |= ui
            .checkbox(&mut settings.gapless, crate::i18n::say("Без паузы между треками"))
            .on_hover_text(crate::i18n::say("следующий трек встаёт в очередь плеера заранее"))
            .changed();
        let busy = !app.gain_queue.is_empty();
        let label = if busy { crate::i18n::say("Остановить подсчёт") } else { crate::i18n::say("Посчитать громкость") };
        if ui
            .button(label)
            .on_hover_text(crate::i18n::say("измерить треки без ReplayGain: усиление и пик пишутся в базу"))
            .clicked()
        {
            app.start_gain_scan();
        }
        if busy {
            ui.label(
                egui::RichText::new(format!("{} / {}", app.gain_done, app.gain_total))
                    .size(px(11.0))
                    .color(palette.muted),
            );
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Скорость"));
        if ui
            .add(egui::Slider::new(&mut app.config.playback_speed, 0.5..=2.0).suffix("x"))
            .drag_stopped()
        {
            app.restart_current();
            app.mark_dirty();
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        *changed |= ui
            .checkbox(&mut settings.click_plays, crate::i18n::say("Клик по строке запускает трек"))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Плавное начало и конец, мс"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.fade_ms, 0..=2000))
            .changed();
    });
    caption(ui, crate::i18n::say("0 — без сглаживания, 200–400 мс убирает щелчки на стыке треков"), palette);    }

    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        *changed |= ui
            .checkbox(
                &mut settings.smart_queue,
                crate::i18n::say("Когда очередь кончилась — продолжать похожими из библиотеки"),
            )
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Кроссфейд между треками, мс"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.crossfade_ms, 0..=8000))
            .changed();
    });
    caption(
        ui,
        crate::i18n::say("0 — обычная смена, 3000–6000 — следующий трек входит до конца предыдущего"),
        palette,
    );
}

/// Интерфейс: строки списка, панели и масштаб.
fn section_interface(
    app: &mut App,
    ui: &mut Ui,
    palette: &Palette,
    page: usize,
    settings: &mut theme::Settings,
    changed: &mut bool,
) {
    // Подстраница «Цвета»: готовые схемы и ручная палитра.
    if page == 0 {
        style_picker(ui, settings, changed, palette);
        ui.add_space(px(6.0));
        color_row(ui, crate::i18n::say("Акцент"), &mut settings.accent, changed);
        color_row(ui, crate::i18n::say("Фон"), &mut settings.bg, changed);
        color_row(ui, crate::i18n::say("Карточки"), &mut settings.card, changed);
        color_row(ui, crate::i18n::say("Текст"), &mut settings.text, changed);
        color_row(ui, crate::i18n::say("Второй план"), &mut settings.muted, changed);
    }

    if page == 1 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Шрифт"));
        let current = if settings.font.trim().is_empty() {
            theme::DEFAULT_FONT.to_string()
        } else {
            settings.font.clone()
        };
        let mut chosen = current.clone();
        egui::ComboBox::from_id_salt("ui-font")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for name in theme::font_names() {
                    if ui.selectable_value(&mut chosen, name.to_string(), name).clicked() {
                        *changed = true;
                    }
                }
            });
        if chosen != settings.font {
            settings.font = chosen;
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(
            egui::RichText::new(crate::i18n::say("Съешь ещё этих мягких французских булок — 0123456789 ABCdef"))
                .size(px(13.0))
                .color(palette.text),
        );
    });
    caption(ui, crate::i18n::say("шрифт применяется ко всему интерфейсу"), palette);
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Размер шрифта, %"));
        let mut percent = (settings.text_scale * 100.0).round();
        let response = ui.add(egui::Slider::new(&mut percent, 85.0..=135.0).suffix("%"));
        // Применяем только когда отпустили ползунок: на каждом пикселе вся
        // раскладка пересчитывалась, и окно дёргалось.
        if response.drag_stopped() || (response.changed() && !response.dragged()) {
            settings.text_scale = percent / 100.0;
            *changed = true;
        }
    });
    caption(
        ui,
        crate::i18n::say("масштаб действует на весь интерфейс: списки, панели, кнопки, настройки"),
        palette,
    );
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Размер текста песни"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.lyrics_size, 12.0..=28.0))
            .changed();
    });    }

    if page == 2 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        if ui
            .button(crate::i18n::say("Названия по-русски"))
            .on_hover_text(crate::i18n::say("перевести латинские названия, похожие на транслит, в кириллицу"))
            .clicked()
        {
            app.transliterate_titles();
        }
        ui.label(
            egui::RichText::new(crate::i18n::say("dinastija → династия; английские слова не трогаются"))
                .size(px(11.0))
                .color(palette.muted),
        );
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Высота строки"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.row_height, 28.0..=72.0))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        *changed |= ui.checkbox(&mut settings.show_covers, crate::i18n::say("Обложки в списке")).changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Плотность списка"));
        for (name, height, compact) in [
            (crate::i18n::say("Просторно"), 64.0f32, false),
            (crate::i18n::say("Обычно"), 48.0f32, false),
            (crate::i18n::say("Компактно"), 36.0f32, true),
        ] {
            let selected = (settings.row_height - height).abs() < 0.5
                && settings.list_compact == compact;
            if ui.selectable_label(selected, name).clicked() {
                settings.row_height = height;
                settings.list_compact = compact;
                *changed = true;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Размер шрифта списка"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.list_font, 11.0..=18.0))
            .changed();
    });    }

    if page == 3 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Ширина навигации"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.sidebar_width, 160.0..=320.0))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Ширина карточки"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.right_width, 240.0..=480.0))
            .changed();
    });    }



    ui.add_space(px(10.0));
    if page == 2 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(
            egui::RichText::new(crate::i18n::say("Колонки списка"))
                .size(px(11.0))
                .strong()
                .color(palette.muted),
        );
    });
    let mut keys = columns::active_keys(&settings.columns);
    for index in 0..keys.len() {
        let mut shown = true;
        let mut up = false;
        let mut down = false;
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            up = ui
                .add_enabled(index > 0, egui::Button::new("↑"))
                .clicked();
            down = ui
                .add_enabled(index + 1 < keys.len(), egui::Button::new("↓"))
                .clicked();
            ui.checkbox(&mut shown, columns::label(&keys[index]));
        });
        if up {
            keys.swap(index, index - 1);
            *changed = true;
        }
        if down {
            keys.swap(index, index + 1);
            *changed = true;
        }
        if !shown {
            keys.remove(index);
            *changed = true;
        }
    }
    let missing: Vec<&str> = columns::ALL
        .iter()
        .map(|(key, _)| *key)
        .filter(|key| !keys.iter().any(|existing| existing == key))
        .collect();
    if !missing.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(px(16.0));
            ui.label(
                egui::RichText::new(crate::i18n::say("добавить:"))
                    .size(px(11.0))
                    .color(palette.muted),
            );
            for key in missing {
                if ui.small_button(columns::label(key)).clicked() {
                    keys.push(key.to_string());
                    *changed = true;
                }
            }
        });
    }
    if *changed {
        settings.columns = keys;
    }    }


    ui.add_space(px(10.0));
    if page == 3 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        let mut rounded = settings.radius > 0 || settings.panel_radius > 0.0;
        if ui
            .checkbox(&mut rounded, crate::i18n::say("Скругления"))
            .on_hover_text(crate::i18n::say("если выключить — все углы станут прямыми"))
            .changed()
        {
            if rounded {
                settings.radius = 12;
                settings.panel_radius = 14.0;
            } else {
                settings.radius = 0;
                settings.panel_radius = 0.0;
            }
            *changed = true;
        }
        if rounded {
            ui.add_space(px(10.0));
            ui.label(crate::i18n::say("Степень, px"));
            let mut degree = settings.radius as f32;
            let response = ui.add(egui::Slider::new(&mut degree, 2.0..=32.0).show_value(true));
            if response.drag_stopped() || (response.changed() && !response.dragged()) {
                settings.radius = degree.round() as u8;
                settings.panel_radius = degree + 2.0;
                *changed = true;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(
            egui::RichText::new(crate::i18n::say("Разделы слева"))
                .size(px(11.0))
                .strong()
                .color(palette.muted),
        );
    });
    let hidden = settings.nav_hidden.clone();
    let ordered = nav_order(&settings.nav_order, &[]);
    for index in 0..ordered.len() {
        let key = ordered[index];
        let mut shown = !hidden.iter().any(|hidden_key| hidden_key == key);
        let mut up = false;
        let mut down = false;
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            up = ui
                .add_enabled(index > 0, egui::Button::new("↑"))
                .clicked();
            down = ui
                .add_enabled(index + 1 < ordered.len(), egui::Button::new("↓"))
                .clicked();
            ui.checkbox(&mut shown, nav_label(key));
        });
        if up {
            settings.nav_order = ordered.iter().map(|key| key.to_string()).collect();
            settings.nav_order.swap(index, index - 1);
            *changed = true;
        }
        if down {
            settings.nav_order = ordered.iter().map(|key| key.to_string()).collect();
            settings.nav_order.swap(index, index + 1);
            *changed = true;
        }
        if shown && settings.nav_hidden.iter().any(|hidden_key| hidden_key == key) {
            settings.nav_hidden.retain(|hidden_key| hidden_key != key);
            *changed = true;
        }
        if !shown && !settings.nav_hidden.iter().any(|hidden_key| hidden_key == key) {
            settings.nav_hidden.push(key.to_string());
            *changed = true;
        }
    }    }

}

/// Источники: включение сервисов, ключи Spotify, допуск длительности и папка загрузок.
fn section_library(
    app: &mut App,
    ui: &mut Ui,
    palette: &Palette,
    page: usize,
    settings: &mut theme::Settings,
    changed: &mut bool,
) {
    if page == 0 {
    for (label, value) in [
        (crate::i18n::say("Яндекс.Музыка"), &mut settings.src_yandex),
        (crate::i18n::say("yt-dlp (SoundCloud и видео)"), &mut settings.src_ytdlp),
        ("MusicBrainz", &mut settings.src_musicbrainz),
        ("Deezer", &mut settings.src_deezer),
        ("iTunes", &mut settings.src_itunes),
    ] {
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            *changed |= ui.checkbox(value, label).changed();
        });
    }
    ui.add_space(px(8.0));
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label("Spotify Client ID");
        *changed |= ui
            .add(egui::TextEdit::singleline(&mut settings.spotify_id).desired_width(px(220.0)))
            .changed();
    });
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label("Spotify Secret");
        *changed |= ui
            .add(
                egui::TextEdit::singleline(&mut settings.spotify_secret)
                    .password(true)
                    .desired_width(px(220.0)),
            )
            .changed();
    });    }

    if page == 1 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Допуск длительности, с"));
        *changed |= ui
            .add(egui::Slider::new(&mut settings.duration_tolerance_s, 1..=30))
            .changed();
    });
    caption(
        ui,
        crate::i18n::say("если скачанный трек длиннее или короче — он отклоняется"),
        palette,
    );    }

    ui.add_space(px(8.0));
    if page == 2 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        *changed |= ui
            .checkbox(
                &mut settings.auto_lyrics,
                crate::i18n::say("Искать текст песни сам при старте трека"),
            )
            .changed();
    });    }

    ui.add_space(px(8.0));
    if page == 1 {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        let busy = app.repairing;
        if ui
            .add_enabled(!busy, egui::Button::new(crate::i18n::say("Дооформить треки")))
            .clicked()
        {
            app.start_repair();
        }
        if busy && ui.button(crate::i18n::say("Остановить")).clicked() {
            app.stop_repair();
        }
    });
    caption(
        ui,
        crate::i18n::say("для треков без обложки и автора: ищет сведения на площадках и пишет в теги"),
        palette,
    );
    if app.repairing || app.repair_done > 0 {
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            let done = if app.repair_total == 0 {
                0.0
            } else {
                app.repair_done as f32 / app.repair_total as f32
            };
            ui.add(
                egui::ProgressBar::new(done)
                    .show_percentage()
                    .desired_width(px(260.0)),
            );
            ui.label(
                egui::RichText::new(crate::i18n::fill("{} из {}", &[&app.repair_done, &app.repair_total]))
                    .size(px(11.0))
                    .color(palette.muted),
            );
        });
    }
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(crate::i18n::say("Папка загрузок"));
        *changed |= ui
            .add(
                egui::TextEdit::singleline(&mut app.config.download_dir)
                    .hint_text(crate::i18n::say("по умолчанию папка Музыка/Musicol"))
                    .desired_width(px(240.0)),
            )
            .changed();
        if icon_tip(
            ui,
            Glyph::Folder,
            px(16.0),
            false,
            palette,
            crate::i18n::say("Выбрать папку загрузок"),
        )
        .clicked()
        {
            if let Some(folder) = rfd::FileDialog::new()
                .set_title(crate::i18n::say("Папка для скачанной музыки"))
                .pick_folder()
            {
                app.config.download_dir = folder.to_string_lossy().to_string();
                app.mark_dirty();
            }
        }
    });    }

}

/// Система: поведение окна и трея, горячие клавиши и вход в аккаунты.
fn section_system(
    app: &mut App,
    ui: &mut Ui,
    palette: &Palette,
    page: usize,
    settings: &mut theme::Settings,
    changed: &mut bool,
) {
    match page {
        // Подстраница «Клавиши»: у каждого действия своё сочетание.
        1 => {
            caption(
                ui,
                crate::i18n::say("в окне всегда работают: пробел — пауза, вверх/вниз — треки, влево/вправо — громкость"),
                palette,
            );
            let mut new_binding: Option<(String, String)> = None;
            for (action, label) in crate::keys::ACTIONS {
                let value = app
                    .config
                    .settings
                    .hotkeys_bg
                    .get(action)
                    .cloned()
                    .unwrap_or_else(|| {
                        crate::keys::defaults()
                            .get(action)
                            .cloned()
                            .unwrap_or_default()
                    });
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    ui.add_sized([px(170.0), px(20.0)], egui::Label::new(label));
                    let waiting = app.hotkey_capture.as_deref() == Some(action);
                    let text = if waiting {
                        crate::i18n::say("нажмите сочетание…").to_string()
                    } else if value.trim().is_empty() {
                        crate::i18n::say("не задано").to_string()
                    } else {
                        value.clone()
                    };
                    if ui
                        .add_sized(
                            [px(190.0), px(22.0)],
                            egui::Button::new(text).fill(if waiting {
                                palette.accent.gamma_multiply(0.25)
                            } else {
                                palette.card
                            }),
                        )
                        .on_hover_text(crate::i18n::say("нажмите и затем наберите сочетание клавиш"))
                        .clicked()
                    {
                        app.hotkey_capture = Some(action.to_string());
                        app.hotkey_capture_global = false;
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text(crate::i18n::say("Сбросить сочетание"))
                        .clicked()
                    {
                        app.clear_hotkey(action);
                    }
                    let global_value = app
                        .config
                        .settings
                        .hotkeys_global
                        .get(action)
                        .cloned()
                        .unwrap_or_default();
                    let waiting_global = app.hotkey_capture.as_deref() == Some(action)
                        && app.hotkey_capture_global;
                    let global_text = if waiting_global {
                        crate::i18n::say("нажмите сочетание…").to_string()
                    } else if global_value.trim().is_empty() {
                        format!("{}: {}", crate::i18n::say("везде"), crate::i18n::say("не задано"))
                    } else {
                        format!("{}: {}", crate::i18n::say("везде"), global_value)
                    };
                    if ui
                        .add_sized(
                            [px(190.0), px(22.0)],
                            egui::Button::new(global_text).fill(if waiting_global {
                                palette.accent.gamma_multiply(0.25)
                            } else {
                                palette.card
                            }),
                        )
                        .on_hover_text(crate::i18n::say("работает из любого приложения"))
                        .clicked()
                    {
                        app.hotkey_capture = Some(action.to_string());
                        app.hotkey_capture_global = true;
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text(crate::i18n::say("Сбросить сочетание"))
                        .clicked()
                    {
                        app.clear_global_hotkey(action);
                    }
                });
            }
            let _ = &mut new_binding;
        }
        // Подстраница «Аккаунты»: вход через браузер и токен вручную.
        2 => {
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                ui.label(
                    egui::RichText::new(crate::i18n::fill("Браузеры: {}", &[&crate::browser_login::summary()]))
                        .size(px(11.0))
                        .color(palette.muted),
                );
            });
            ui.add_space(px(4.0));
            // VPN «по программам»: без этих процессов музыка и загрузка идут мимо туннеля.
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                ui.label(
                    egui::RichText::new(
                        crate::i18n::say("VPN по программам: добавьте Musicol.exe, yt-dlp.exe, ffmpeg.exe, ffprobe.exe, downloader.exe"),
                    )
                    .size(px(11.0))
                    .color(palette.muted),
                );
                if ui
                    .button(crate::i18n::say("Скопировать список"))
                    .on_hover_text(crate::i18n::say("вставить в список программ VPN"))
                    .clicked()
                {
                    ui.ctx().copy_text(VPN_PROCESSES.to_string());
                    app.status = crate::i18n::say("список процессов для VPN скопирован").to_string();
                }
            });
            ui.add_space(px(6.0));
            for (engine, title) in [("yandex", crate::i18n::say("Яндекс.Музыка")), ("soundcloud", "SoundCloud")] {
                let engine_hint = if engine == "soundcloud" {
                    crate::i18n::say("SoundCloud в России блокируется: вход и поиск сработают только с системным VPN")
                } else {
                    crate::i18n::say("нужен вход в аккаунт: поиск, плейлисты и тексты идут через него")
                };
                let saved = crate::cookies::has_token(engine);
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    ui.add_sized([px(150.0), px(20.0)], egui::Label::new(title))
                        .on_hover_text(engine_hint);
                    ui.label(
                        egui::RichText::new(if saved { crate::i18n::say("вход сохранён") } else { crate::i18n::say("не сохранён") })
                            .size(px(11.0))
                            .color(if saved { palette.accent } else { palette.muted }),
                    );
                    if ui.button(crate::i18n::say("Войти в браузере")).clicked() {
                        if engine == "yandex" {
                            app.connect_yandex();
                        } else if !crate::cookies::has_token(engine) {
                            // SoundCloud: свой профиль Musicol, окно запоминается,
                            // чтобы закрыть его после удачного чтения cookie.
                            app.open_login_window(engine);
                        } else {
                            match crate::browser_login::open(
                                crate::accounts::login_url(engine),
                                engine,
                            ) {
                                Ok(name) => {
                                    app.status =
                                        crate::i18n::fill("открыл {}: войдите и вставьте токен ниже", &[&name])
                                }
                                Err(error) => app.status = error,
                            }
                        }
                    }
                });
                let mut field = app
                    .config
                    .settings
                    .hotkeys_bg
                    .get(&format!("token_{engine}"))
                    .cloned()
                    .unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut field)
                                .hint_text(crate::i18n::say("токен, cookie или адрес из браузера"))
                                .password(true)
                                .desired_width(px(220.0)),
                        )
                        .changed()
                    {
                        app.config
                            .settings
                            .hotkeys_bg
                            .insert(format!("token_{engine}"), field.clone());
                    }
                    if ui.button(crate::i18n::say("Сохранить")).clicked() && !field.trim().is_empty() {
                        let value = crate::accounts::extract_cookie(
                            &field,
                            crate::accounts::session_cookie_name(engine),
                        );
                        match crate::cookies::save_token(engine, &value) {
                            Ok(()) => app.status = crate::i18n::fill("{}: токен сохранён", &[&title]),
                            Err(error) => app.status = error,
                        }
                        app.mark_dirty();
                    }
                    if ui.button(crate::i18n::say("Прочитать из браузера")).clicked() {
                        let browser = crate::browser_login::preferred()
                            .map(|browser| browser.name.to_string())
                            .unwrap_or_else(|| "Chrome".to_string());
                        match crate::cookies::read_engine_cookie_any(
                            &browser,
                            engine,
                            crate::browser_login::DEBUG_PORT,
                        ) {
                            Ok(value) => match crate::cookies::save_token(engine, &value) {
                                Ok(()) => {
                                    app.status = crate::i18n::fill("{}: токен прочитан из {}", &[&title, &browser]);
                                    app.close_login_window();
                                }
                                Err(error) => app.status = error,
                            },
                            Err(error) => app.status = error,
                        }
                    }
                    if saved && ui.button(crate::i18n::say("Забыть")).clicked() {
                        crate::cookies::forget_token(engine);
                        app.status = crate::i18n::fill("{}: вход забыт", &[&title]);
                    }
                });
            }

            ui.add_space(px(10.0));
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                ui.label("ListenBrainz");
                ui.label(
                    egui::RichText::new(crate::i18n::say("бесплатный скробблинг, ключ не нужен"))
                        .size(px(11.0))
                        .color(palette.muted),
                );
            });
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                ui.add_sized(
                    [px(150.0), px(20.0)],
                    egui::Label::new(crate::i18n::say("Токен пользователя")),
                );
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut settings.listenbrainz_token)
                            .hint_text("listenbrainz token")
                            .password(true)
                            .desired_width(px(220.0)),
                    )
                    .changed()
                {
                    app.config.settings.listenbrainz_token = settings.listenbrainz_token.clone();
                    app.mark_dirty();
                }
                if ui
                    .button(crate::i18n::say("Подхватить из браузера"))
                    .on_hover_text(crate::i18n::say(
                        "откроет listenbrainz.org/settings и заберёт токен из поля #auth-token",
                    ))
                    .clicked()
                {
                    app.connect_listenbrainz();
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                if ui
                    .checkbox(
                        &mut settings.listenbrainz_enabled,
                        crate::i18n::say("Отправлять прослушивания"),
                    )
                    .on_hover_text(crate::i18n::say(
                        "токен берётся в профиле listenbrainz.org — подписка не нужна",
                    ))
                    .changed()
                {
                    app.config.settings.listenbrainz_enabled = settings.listenbrainz_enabled;
                    app.mark_dirty();
                }
            });

        }
        // Подстраница «Общие»: окно, трей, автозапуск и где лежат данные.
        3 => section_plugins(app, ui, palette, settings, changed),
        _ => {
            // Кнопки переносятся по строкам: в узком окне они не обрезаются.
            ui.horizontal_wrapped(|ui| {
                ui.add_space(px(16.0));
                if ui
                    .button(crate::i18n::say("Открыть журнал действий"))
                    .on_hover_text(crate::i18n::say("что нажимали и что записалось: теги, скачивание, поиск"))
                    .clicked()
                {
                    let log = crate::app::data_dir().join("actions.log");
                    let _ = std::process::Command::new("notepad").arg(&log).spawn();
                }
                if ui
                    .button(crate::i18n::say("Добавить папку с музыкой"))
                    .on_hover_text(crate::i18n::say("выбрать папку, которую Musicol будет слушать"))
                    .clicked()
                {
                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                        app.add_folder(folder);
                    }
                }
                if ui
                    .button(crate::i18n::say("Очистить журнал"))
                    .on_hover_text(crate::i18n::say("стереть записи журнала действий"))
                    .clicked()
                {
                    let log = crate::app::data_dir().join("actions.log");
                    let _ = std::fs::write(&log, "");
                    app.status = crate::i18n::say("журнал действий очищен").to_string();
                }
                if ui.button(crate::i18n::say("Показать дубликаты")).clicked() {
                    app.show_duplicates = true;
                }
                ui.label(
                    egui::RichText::new(crate::i18n::say("поиск одинаковых треков в разных папках"))
                        .size(px(11.0))
                        .color(palette.muted),
                );
            });
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                if ui
                    .checkbox(&mut settings.autostart, crate::i18n::say("Автозапуск с Windows"))
                    .changed()
                {
                    *changed = true;
                    if let Err(error) = crate::system::set_autostart(settings.autostart) {
                        app.status = crate::i18n::fill("автозапуск: {}", &[&error]);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                *changed |= ui
                    .checkbox(&mut settings.start_in_tray, crate::i18n::say("Запускаться свёрнутым в трей"))
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                *changed |= ui
                    .checkbox(&mut settings.discord_presence, crate::i18n::say("Показывать трек в Discord"))
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                *changed |= ui
                    .checkbox(&mut settings.close_to_tray, crate::i18n::say("Крестик сворачивает в трей"))
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                if ui
                    .checkbox(&mut settings.auto_update_check, crate::i18n::say("Проверять обновления при запуске"))
                    .changed()
                {
                    *changed = true;
                    if settings.auto_update_check {
                        app.check_updates_now();
                    }
                }
                if ui
                    .add_enabled(
                        !app.update_checking,
                        egui::Button::new(if app.update_checking {
                            crate::i18n::say("Смотрю обновления…")
                        } else {
                            crate::i18n::say("Проверить обновления")
                        }),
                    )
                    .clicked()
                {
                    app.check_updates_now();
                }
                if !app.update_status.is_empty() {
                    ui.label(
                        egui::RichText::new(&app.update_status)
                            .size(px(11.0))
                            .color(palette.muted),
                    );
                }
            });
            if let Some(tag) = app.update_available.clone() {
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    ui.label(
                        egui::RichText::new(crate::i18n::fill("Доступна новая версия: {}", &[&tag]))
                            .size(px(11.5))
                            .color(palette.accent),
                    );
                    if ui.button(crate::i18n::say("Открыть релиз")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(
                            "https://github.com/Flopic-topic/Musicol/releases/latest",
                        ));
                    }
                });
            }
            ui.add_space(px(10.0));
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                ui.label(
                    egui::RichText::new(crate::i18n::fill("Данные: {}", &[&crate::app::data_dir().display()]))
                        .size(px(11.0))
                        .color(palette.muted),
                );
            });
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                let mut daily = app.config.backup_daily;
                if ui
                    .checkbox(&mut daily, crate::i18n::say("Копировать базу раз в день"))
                    .on_hover_text(crate::i18n::say("снимок library.db в папке backup рядом с данными, хранятся 7 последних"))
                    .changed()
                {
                    app.config.backup_daily = daily;
                    app.mark_dirty();
                }
                if ui
                    .button(crate::i18n::say("О программе"))
                    .clicked()
                {
                    app.about_open = true;
                }
                if ui.button(crate::i18n::say("Открыть папку копий")).clicked() {
                    let dir = crate::paths::backup_dir();
                    let _ = std::process::Command::new("explorer").arg(dir).spawn();
                }
            });
            let backups = crate::db::list_backups(&crate::paths::backup_dir());
            if !backups.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    ui.label(
                        egui::RichText::new(crate::i18n::say("Восстановить из копии:"))
                            .size(px(11.0))
                            .color(palette.muted),
                    );
                    for (date, path) in backups.iter().take(5) {
                        if ui.button(date).clicked() {
                            app.restore_armed = Some(path.clone());
                        }
                    }
                });
            }
            if let Some(path) = app.restore_armed.clone() {
                let name = path
                    .file_name()
                    .map(|value| value.to_string_lossy().to_string())
                    .unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    ui.label(
                        egui::RichText::new(crate::i18n::fill("Заменить базу копией {}? Текущая уйдёт в library.old.db", &[&name]))
                            .size(px(11.0))
                            .color(Color32::from_rgb(255, 170, 90)),
                    );
                    if ui.button(crate::i18n::say("Да, восстановить")).clicked() {
                        app.restore_backup_at(path.clone());
                    }
                    if ui.button(crate::i18n::say("Отмена")).clicked() {
                        app.restore_armed = None;
                    }
                });
            }
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                ui.label(crate::i18n::t("settings.language"));
                for (code, name) in [("ru", "Русский"), ("en", "English"), ("zh", "中文")] {
                    let active = crate::i18n::lang().code() == code;
                    if ui
                        .add(egui::Button::new(name).selected(active))
                        .on_hover_text(crate::i18n::t("settings.language.hint"))
                        .clicked()
                    {
                        settings.lang = code.to_string();
                        app.config.settings.lang = code.to_string();
                        crate::i18n::set(crate::i18n::Lang::from_code(code));
                        *changed = true;
                        app.mark_dirty();
                    }
                }
            });
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                if ui
                    .button(crate::i18n::say("Экспорт библиотеки в .m3u"))
                    .on_hover_text(crate::i18n::say("весь список треков одним плейлистом — для переноса или резерва"))
                    .clicked()
                {
                    app.export_library_file();
                }
                if ui
                    .button(crate::i18n::say("Импорт .m3u"))
                    .on_hover_text(crate::i18n::say("добавить чужие плейлисты как новые"))
                    .clicked()
                {
                    app.import_playlist_file();
                }
            });
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                if ui.button(crate::i18n::say("Сохранить настройки в файл")).clicked() {
                    app.export_settings_file();
                }
                if ui.button(crate::i18n::say("Загрузить настройки из файла")).clicked() {
                    app.import_settings_file();
                }
                if ui
                    .button(crate::i18n::say("Портативный режим"))
                    .on_hover_text(crate::i18n::say("хранить данные рядом с exe; применится после перезапуска"))
                    .clicked()
                {
                    app.arm_portable_mode();
                }
            });
            if app.portable_armed {
                ui.horizontal(|ui| {
                    ui.add_space(px(16.0));
                    ui.label(
                        egui::RichText::new(crate::i18n::say("Переключить портативный режим? Данные переедут рядом с exe после перезапуска."))
                            .size(px(11.0))
                            .color(Color32::from_rgb(255, 170, 90)),
                    );
                    if ui.button(crate::i18n::say("Да, переключить")).clicked() {
                        app.apply_portable_mode();
                    }
                    if ui.button(crate::i18n::say("Отмена")).clicked() {
                        app.portable_armed = false;
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                if ui
                    .button(crate::i18n::say("Связать файлы"))
                    .on_hover_text(crate::i18n::say("открывать mp3, flac, m4a, wav, m3u и cue в Musicol"))
                    .clicked()
                {
                    match crate::system::set_file_association(true) {
                        Ok(_) => app.status = crate::i18n::say("файлы связаны с Musicol").to_string(),
                        Err(error) => app.status = crate::i18n::fill("не получилось: {}", &[&error]),
                    }
                }
            });
            ui.add_space(px(16.0));
            // Удаление приложения — отдельно внизу и красным: не для случайного клика.
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                if ui
                    .button(
                        egui::RichText::new(crate::i18n::say("Удалить приложение и все данные"))
                            .color(Color32::from_rgb(255, 110, 110)),
                    )
                    .on_hover_text(crate::i18n::say("настройки, база, кэш, автозапуск и сам файл Musicol.exe"))
                    .clicked()
                    && app.wipe_armed_at.is_none()
                {
                    app.wipe_armed_at = Some(std::time::Instant::now());
                }
                if let Some(armed) = app.wipe_armed_at {
                    let ready = armed.elapsed() >= std::time::Duration::from_secs(5);
                    let label = if ready {
                        crate::i18n::say("Точно удалить всё").to_string()
                    } else {
                        format!(
                            "Подождите {} с…",
                            5u64.saturating_sub(armed.elapsed().as_secs())
                        )
                    };
                    if ui
                        .add_enabled(
                            ready,
                            egui::Button::new(
                                egui::RichText::new(label)
                                    .color(Color32::from_rgb(255, 110, 110)),
                            ),
                        )
                        .clicked()
                    {
                        app.wipe_everything();
                    }
                    if !ready {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(200));
                    }
                }
            });
            ui.add_space(px(8.0));
        }
    }
}

fn color_row(ui: &mut Ui, label: &str, value: &mut String, changed: &mut bool) {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.add_sized([px(120.0), px(22.0)], egui::Label::new(label));
        let mut rgb = theme::parse_hex(value);
        if ui.color_edit_button_srgb(&mut [0, 0, 0]).changed() {
            let _ = &mut rgb;
        }
        let mut channels = [rgb.r(), rgb.g(), rgb.b()];
        if ui.color_edit_button_srgb(&mut channels).changed() {
            *value = theme::to_hex(egui::Color32::from_rgb(channels[0], channels[1], channels[2]));
            *changed = true;
        }
        ui.label(
            egui::RichText::new(value.clone())
                .size(px(10.0))
                .color(egui::Color32::from_gray(120)),
        );
    });
}

/// Готовые оформления: одна кнопка меняет всю палитру.
const STYLES: [(&str, &str, &str, &str, &str, &str); 10] = [
    ("Amethyst", "#8B5CF6", "#0F1014", "#191B22", "#EDEFF5", "#98A0B0"),
    ("Изумруд", "#1ED760", "#0D0D0D", "#161616", "#FFFFFF", "#9E9E9E"),
    ("Полночь", "#4F8CFF", "#0A1020", "#141C2E", "#E8EEFA", "#8FA0BE"),
    ("Графит", "#B9C0CC", "#111214", "#1C1E22", "#F1F3F6", "#9AA0A8"),
    ("Вишня", "#FF5C7A", "#170F13", "#241A20", "#FBEDF0", "#B595A0"),
    ("Песок", "#D9A441", "#141210", "#221F1B", "#F6F0E6", "#A99C86"),
    // Праздничные схемы: их можно включать в любой день, не только в сам праздник.
    ("Новый год", "#E23535", "#0B120F", "#14201B", "#F3F8F4", "#9DB4A5"),
    ("Хэллоуин", "#FF7A18", "#120E17", "#1E1726", "#F6EDFF", "#A995BD"),
    ("9 Мая", "#E3A33C", "#131110", "#201B15", "#F8F2E7", "#B3A28B"),
    ("Влюблённые", "#FF5C8A", "#170F14", "#251822", "#FDEDF3", "#C09AAB"),
];

fn style_picker(ui: &mut Ui, settings: &mut theme::Settings, changed: &mut bool, palette: &Palette) {
    ui.add_space(px(4.0));
    // Ряды ровные: считаем, сколько кружков влезает, и раскладываем одинаковыми ячейками.
    let cell = px(96.0);
    let per_row = (((ui.available_width() - px(32.0)) / cell).floor() as usize).max(1);
    for chunk in STYLES.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            for (name, accent, bg, card, text, muted) in chunk {
            let selected = settings.accent.eq_ignore_ascii_case(accent);
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(px(86.0), px(94.0)), Sense::click());
            let center = Pos2::new(rect.center().x, rect.top() + px(34.0));
            let accent_color = theme::parse_hex(accent);
            // Кружок залит цветом схемы — так сразу понятно, какой это стиль.
            ui.painter().circle_filled(center, px(26.0), accent_color);
            if selected {
                // Выбранную схему отмечаем тонким кольцом цвета текста.
                ui.painter().circle_stroke(
                    center,
                    px(31.0),
                    egui::Stroke::new(px(2.0), palette.text.gamma_multiply(0.75)),
                );
            }
            let _ = theme::parse_hex(bg);
            let _ = theme::parse_hex(card);
            ui.painter().text(
                Pos2::new(rect.center().x, rect.bottom() - px(16.0)),
                egui::Align2::CENTER_CENTER,
                name,
                egui::FontId::proportional(px(12.0)),
                if selected { accent_color } else { palette.text },
            );
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() {
                settings.accent = accent.to_string();
                settings.bg = bg.to_string();
                settings.card = card.to_string();
                settings.text = text.to_string();
                settings.muted = muted.to_string();
                settings.gradient_color = accent.to_string();
                settings.gradient_colors = vec![bg.to_string(), accent.to_string()];
                settings.gradient_source = crate::i18n::say("Свои цвета").to_string();
                // Праздничная схема сама включает подходящие украшения.
                // Обычная схема — украшения по календарю («Авто»).
                if !matches!(*name, "Новый год" | "Хэллоуин" | "9 Мая" | "Влюблённые") {
                    settings.decor = crate::i18n::say("Авто").to_string();
                }
                if let Some(decor) = match *name {
                    "Новый год" => Some("Снег"),
                    "Хэллоуин" => Some("Паутина"),
                    "9 Мая" => Some("Салют"),
                    "Влюблённые" => Some("Сердца"),
                    _ => None,
                } {
                    settings.decor = decor.to_string();
                }
                *changed = true;
            }
            }
        });
    }
}


fn rg_name(value: &str) -> &'static str {
    match value {
        "Track" => "По треку",
        "Album" => "По альбому",
        _ => "Выключен",
    }
}

/// Современная полоса: тонкий трек, зелёное заполнение и круглый бегунок.
fn sleek_slider(
    ui: &mut Ui,
    width: f32,
    value: f32,
    palette: &Palette,
    handle: f32,
) -> Option<f32> {
    sleek_slider_keyed(ui, width, value, palette, handle, "seek")
}

/// То же, но запоминает прямоугольник под своим ключом: по нему выравнивают
/// кнопки над полосой.
fn sleek_slider_keyed(
    ui: &mut Ui,
    width: f32,
    value: f32,
    palette: &Palette,
    handle: f32,
    key: &'static str,
) -> Option<f32> {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, px(18.0)), Sense::click_and_drag());
    let track = Rect::from_center_size(rect.center(), Vec2::new(width, px(3.5)));
    ui.painter()
        .rect_filled(track, px(2.0), theme::translucent(255, 255, 255, 30));
    let value = value.clamp(0.0, 1.0);
    if value > 0.0 {
        let filled = Rect::from_min_size(track.min, Vec2::new(track.width() * value, track.height()));
        ui.painter().rect_filled(filled, px(2.0), palette.accent);
    }
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new(("musicol-slider-rect", key)), rect);
    });
    let point = Pos2::new(track.left() + track.width() * value, rect.center().y);
    // Кружок ровно цвета оформления, без белой заливки и обводки.
    ui.painter().circle_filled(point, handle, palette.accent);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() || response.dragged() {
        if let Some(position) = response.interact_pointer_pos() {
            let fraction = ((position.x - track.left()) / track.width()).clamp(0.0, 1.0);
            return Some(fraction);
        }
    }
    None
}

/// Главная кнопка плеера: круг с зелёной обводкой и значком внутри.
fn play_button(ui: &mut Ui, playing: bool, palette: &Palette) -> Response {
    let side = px(56.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(egui::Id::new("play-button"), response.hovered(), 0.15);
    let center = rect.center();
    ui.painter()
        .circle_filled(center, side * 0.5, theme::translucent(255, 255, 255, 12));
    ui.painter().circle_stroke(
        center,
        side * 0.5 - px(1.5),
        egui::Stroke::new(
            px(1.6),
            palette.accent.gamma_multiply(0.7 + 0.3 * hover),
        ),
    );
    let glyph = if playing { Glyph::Pause } else { Glyph::Play };
    draw_glyph(ui.painter(), center, px(22.0), glyph, palette.accent);
    response
}

/// Мягкое зелёное свечение под панелью плеера.
fn glow(painter: &egui::Painter, rect: Rect, color: Color32) {
    for step in 0..2 {
        let spread = px(3.0 + 5.0 * step as f32);
        let alpha = 12u8.saturating_sub(step as u8 * 5);
        painter.rect_filled(
            rect.expand(spread),
            px(22.0 + spread * 0.4),
            color.gamma_multiply(1.0).linear_multiply(alpha as f32 / 255.0),
        );
    }
}

/// Маленькая кнопка со значком: стрелки и крестики в настройках.
fn mini_button(ui: &mut Ui, glyph: Glyph, enabled: bool, palette: &Palette) -> Response {
    let side = px(24.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("mini"),
        enabled && response.hovered(),
        0.12,
    );
    if hover > 0.01 {
        ui.painter().rect_filled(
            rect,
            px(6.0),
            theme::translucent(255, 255, 255, (26.0 * hover) as u8),
        );
    }
    let color = if enabled {
        palette.text
    } else {
        palette.muted.gamma_multiply(0.5)
    };
    draw_glyph(ui.painter(), rect.center(), px(11.0), glyph, color);
    if enabled {
        response
    } else {
        response.on_hover_text("")
    }
}

/// Небольшая кнопка-пилюля: полупрозрачная подложка, тонкая граница, зелёный акцент.
fn pill_button(ui: &mut Ui, text: &str, active: bool, palette: &Palette) -> Response {
    let font = egui::FontId::proportional(px(10.5));
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, Color32::WHITE);
    let size = Vec2::new(galley.size().x + px(14.0), px(26.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(egui::Id::new(("pill", text)), response.hovered(), 0.15);
    let fill = if active || hover > 0.5 {
        palette.accent.gamma_multiply(0.22)
    } else {
        theme::translucent(255, 255, 255, 14)
    };
    let stroke = if active {
        egui::Stroke::new(1.0, palette.accent)
    } else {
        egui::Stroke::new(1.0, theme::translucent(255, 255, 255, 24))
    };
    ui.painter()
        .rect_filled(rect, px(theme::corner(13.0)), fill);
    ui.painter().rect_stroke(
        rect,
        px(theme::corner(13.0)),
        stroke,
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        if active { palette.accent } else { palette.text },
    );
    response
}

/// Полупрозрачная карточка панели: скруглённые углы и тонкая граница.
fn panel_card(ui: &mut Ui, palette: &Palette, radius: f32, inset: f32, body: impl FnOnce(&mut Ui)) {
    panel_card_padded(ui, palette, radius, inset, inset, px(18.0), true, 120, 26, body);
}

#[allow(clippy::too_many_arguments)]
fn panel_card_padded(
    ui: &mut Ui,
    _palette: &Palette,
    radius: f32,
    inset: f32,
    inset_bottom: f32,
    padding: f32,
    shadow: bool,
    fill_alpha: u8,
    edge_alpha: u8,
    body: impl FnOnce(&mut Ui),
) {
    let rect = Rect::from_min_max(
        ui.max_rect().min + Vec2::splat(inset),
        ui.max_rect().max - Vec2::new(inset, inset_bottom),
    );
    let radius = px(theme::corner(radius / px(1.0)).max(0.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    // Стекло: полупрозрачная подложка и тонкая светлая граница.
    if shadow {
        for step in 0..2 {
            let spread = px(1.5 + 3.0 * step as f32);
            let alpha = 22u8.saturating_sub(step as u8 * 8);
            child.painter().rect_filled(
                rect.expand(spread),
                px(radius + spread * 0.4) as u8,
                Color32::from_black_alpha(alpha),
            );
        }
    }
    egui::Frame::NONE
        .fill(theme::translucent(14, 26, 22, fill_alpha))
        .corner_radius(px(radius) as u8)
        .stroke(egui::Stroke::new(1.0, theme::translucent(255, 255, 255, edge_alpha)))
        .inner_margin(egui::Margin {
            left: padding as i8,
            right: padding as i8,
            top: (padding * 0.85) as i8,
            bottom: (padding * 0.85) as i8,
        })
        .show(&mut child, |ui| body(ui));
}

fn right_panel(app: &mut App, ui: &mut Ui, palette: &Palette) {
    // Тонкая линия-разделитель, как в макете: панель отделена, а не «висит» карточкой.
    let area = ui.max_rect();
    ui.painter().rect_filled(
        Rect::from_min_size(
            Pos2::new(area.left(), area.top() + px(8.0)),
            Vec2::new(px(1.0), area.height() - px(16.0)),
        ),
        0.0,
        theme::translucent(255, 255, 255, 10),
    );
    let radius = px(theme::settings().panel_radius).max(0.0);
    panel_card_padded(ui, palette, radius, px(10.0), px(10.0), px(18.0), false, 70, 14, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("right-panel-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| right_panel_body(app, ui, palette));
    });
}

fn right_panel_body(app: &mut App, ui: &mut Ui, palette: &Palette) {
    ui.add_space(px(12.0));
    let Some(track) = app.current_track().cloned() else {
        ui.vertical_centered(|ui| {
            ui.add_space(px(60.0));
            ui.label(
                egui::RichText::new(crate::i18n::say("Трек не выбран"))
                    .size(px(13.0))
                    .color(palette.muted),
            );
        });
        return;
    };

    let key = crate::art::track_key(track.id);
    app.art.ensure(&key, Some(&track.path));
    let side = (ui.available_width() - px(8.0)).clamp(px(96.0), px(430.0));
    let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), side), Sense::hover());
    let cover_rect = Rect::from_center_size(area.center(), Vec2::splat(side));
    ui.painter().rect_filled(cover_rect, px(14.0), palette.card);
    if let Some(texture) = app.art.get(&key) {
        rounded_cover(ui.painter(), cover_rect, px(14.0), texture);
    } else {
        draw_glyph(ui.painter(), cover_rect.center(), px(40.0), Glyph::Note, palette.muted);
    }

    ui.add_space(px(12.0));
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.vertical(|ui| {
            ui.set_max_width(ui.available_width() - px(30.0));
            ui.label(
                egui::RichText::new(&track.title)
                    .size(px(20.0))
                    .strong()
                    .color(palette.text),
            );
            ui.label(
                egui::RichText::new(track.artist_or_unknown())
                    .size(px(15.0))
                    .color(palette.accent),
            );
            let mut line = track.album_or_unknown().to_string();
            if let Some(year) = track.year {
                line.push_str(&format!(" · {year}"));
            }
            ui.label(egui::RichText::new(line).size(px(13.0)).color(palette.muted));
            let format = crate::model::format_label(&track);
            if !format.is_empty() {
                ui.label(
                    egui::RichText::new(format)
                        .size(px(11.0))
                        .color(palette.muted)
                        .monospace(),
                );
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let glyph = if track.favorite {
                Glyph::HeartFilled
            } else {
                Glyph::Heart
            };
            if icon_tip(
                ui,
                glyph,
                px(15.0),
                track.favorite,
                palette,
                if track.favorite {
                    crate::i18n::say("Убрать из избранного")
                } else {
                    crate::i18n::say("В избранное")
                },
            )
            .clicked()
            {
                app.toggle_favorite(track.id);
            }
            ui.add_space(px(12.0));
        });
    });

    ui.add_space(px(8.0));
    ui.horizontal_wrapped(|ui| {
        ui.add_space(px(2.0));
        if pill_button(ui, crate::i18n::say("Найти трек"), false, palette).clicked() {
            app.search_for_current();
        }
        if pill_button(ui, crate::i18n::say("Похожие"), false, palette).clicked() {
            app.search_similar();
        }
        if pill_button(ui, crate::i18n::say("В каких плейлистах"), false, palette).clicked() {
            app.find_in_playlists();
        }
        ui.menu_button(
            egui::RichText::new(crate::i18n::say("В плейлист")).size(px(10.5)).color(palette.text),
            |ui| {
                let playlists = app.playlists_snapshot();
                if playlists.is_empty() {
                    ui.label(crate::i18n::say("Плейлистов пока нет"));
                }
                for (id, name, _) in playlists {
                    if ui.button(name).clicked() {
                        app.add_to_playlist(track.id, id);
                        ui.close();
                    }
                }
            },
        );
        if pill_button(ui, crate::i18n::say("Показать файл"), false, palette).clicked() {
            app.show_in_explorer(track.id);
        }
        if pill_button(ui, crate::i18n::say("Эквалайзер"), false, palette).clicked() {
            app.open_eq_target(crate::app::EqTarget::Track(track.id));
        }
        if pill_button(ui, crate::i18n::say("Теги"), false, palette).clicked() {
            app.open_tag_editor();
        }
    });

    ui.add_space(px(8.0));
    rounded_divider(ui, palette);
    ui.add_space(px(8.0));
    ui.horizontal_wrapped(|ui| {
        ui.add_space(px(2.0));
        let has_lyrics = track
            .lyrics
            .as_deref()
            .map(|text| !text.trim().is_empty())
            .unwrap_or(false);
        let label = if app.karaoke {
            crate::i18n::say("Скрыть текст")
        } else {
            crate::i18n::say("Текст песни")
        };
        if pill_button(ui, label, app.karaoke, palette).clicked() {
            app.karaoke = !app.karaoke;
        }
        if !has_lyrics {
            ui.label(
                egui::RichText::new(crate::i18n::say("текста пока нет"))
                    .size(px(11.0))
                    .color(palette.muted),
            );
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(px(6.0));
        ui.add(
            egui::Label::new(
                egui::RichText::new(crate::i18n::say("текст открывается на центральном экране"))
                    .size(px(10.5))
                    .color(palette.muted),
            )
            .wrap(),
        );
    });
}

fn caption(ui: &mut Ui, text: &str, palette: &Palette) {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(egui::RichText::new(text).size(px(11.0)).color(palette.muted));
    });
}

/// Подстраница «Расширения»: установка, проверка и выбор источника скачивания.
fn section_plugins(
    app: &mut App,
    ui: &mut Ui,
    palette: &Palette,
    _settings: &mut theme::Settings,
    _changed: &mut bool,
) {
    caption(
        ui,
        crate::i18n::say("Расширение — отдельная программа, которая общается с Musicol по протоколу из plugin.toml. Плеер работает и без них."),
        palette,
    );
    ui.add_space(px(8.0));
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        if ui.button(crate::i18n::say("Установить из папки или .zip")).clicked() {
            app.install_plugin_dialog();
        }
        if ui.button(crate::i18n::say("Открыть папку расширений")).clicked() {
            app.open_plugins_dir();
        }
        if ui.button(crate::i18n::say("Обновить список")).clicked() {
            app.reload_plugins();
        }
    });
    if !app.plugin_status.is_empty() {
        ui.add_space(px(6.0));
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            ui.label(
                egui::RichText::new(app.plugin_status.clone())
                    .size(px(11.0))
                    .color(palette.muted),
            );
        });
    }
    ui.add_space(px(10.0));
    if app.plugins.is_empty() {
        caption(
            ui,
            &format!(
                "Пока ничего не установлено. Папка расширений: {}",
                crate::plugins::plugins_dir().display()
            ),
            palette,
        );
        return;
    }
    let active = app.download_plugin().map(|plugin| plugin.manifest.id);
    let mut check: Option<String> = None;
    let mut remove: Option<String> = None;
    let mut choose: Option<String> = None;
    for plugin in app.plugins.clone() {
        let id = plugin.manifest.id.clone();
        settings_card(ui, palette, &plugin.title(), |ui| {
            if !plugin.manifest.description.trim().is_empty() {
                caption(ui, &plugin.manifest.description, palette);
            }
            let capabilities = if plugin.manifest.capabilities.is_empty() {
                crate::i18n::say("возможности не заявлены").to_string()
            } else {
                plugin.manifest.capabilities.join(", ")
            };
            caption(
                ui,
                &crate::i18n::fill("id: {} · протокол {} · {}", &[&id, &plugin.manifest.api, &capabilities]),
                palette,
            );
            ui.horizontal(|ui| {
                ui.add_space(px(16.0));
                if ui
                    .add_enabled(!app.plugin_busy, egui::Button::new(crate::i18n::say("Проверить")))
                    .on_hover_text(crate::i18n::say("запустить и спросить, что умеет"))
                    .clicked()
                {
                    check = Some(id.clone());
                }
                if plugin.has("download") {
                    let chosen = active.as_deref() == Some(id.as_str());
                    let label = if chosen { crate::i18n::say("Скачивает сейчас") } else { crate::i18n::say("Скачивать через него") };
                    if ui.add_enabled(!chosen, egui::Button::new(label)).clicked() {
                        choose = Some(id.clone());
                    }
                }
                if ui.button(crate::i18n::say("Удалить")).clicked() {
                    remove = Some(id.clone());
                }
            });
        });
    }
    if let Some(id) = check {
        app.check_plugin(&id);
    }
    if let Some(id) = choose {
        app.use_plugin_for_downloads(&id);
    }
    if let Some(id) = remove {
        app.remove_plugin(&id);
    }
}

fn settings_card(ui: &mut Ui, palette: &Palette, title: &str, body: impl FnOnce(&mut Ui)) {
    ui.add_space(px(10.0));
    egui::Frame::NONE
        .fill(palette.card.gamma_multiply(0.85))
        .corner_radius(px(theme::settings().radius as f32 + 2.0))
        .inner_margin(egui::Margin::symmetric(px(14.0) as i8, px(10.0) as i8))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(px(11.0))
                    .strong()
                    .color(palette.muted),
            );
            ui.add_space(px(6.0));
            body(ui);
        });
}

/// Тонкая шкала прогресса под информацией о треке.
fn progress_line(app: &App, ui: &mut Ui, palette: &Palette) {
    let width = ui.available_width() - px(32.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, px(10.0)), Sense::hover());
    let track_rect = Rect::from_center_size(rect.center(), Vec2::new(width, px(3.0)));
    ui.painter()
        .rect_filled(track_rect, px(2.0), palette.muted.gamma_multiply(0.25));
    let total = app.duration_ms.max(1) as f32;
    let played = (app.position_ms as f32 / total).clamp(0.0, 1.0);
    if played > 0.0 {
        let filled = Rect::from_min_size(
            track_rect.min,
            Vec2::new(track_rect.width() * played, track_rect.height()),
        );
        ui.painter().rect_filled(filled, px(2.0), palette.accent);
    }
}

fn rounded_divider(ui: &mut Ui, palette: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, px(6.0)), Sense::hover());
    let line = Rect::from_center_size(rect.center(), Vec2::new(width - px(8.0), px(2.0)));
    ui.painter()
        .rect_filled(line, px(1.0), palette.muted.gamma_multiply(0.25));
}

fn lyric_line(ui: &mut Ui, text: &str, active: bool, palette: &Palette) {
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(
            egui::RichText::new(text)
                .size(px(if active { 14.0 } else { 13.0 }))
                .color(if active { palette.accent } else { palette.muted }),
        );
    });
}

fn eq_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    if !app.show_eq {
        return;
    }
    let mut open = app.show_eq;
    let mut eq = app.config.eq.clone();
    let mut apply = false;
    let mut eq_name = String::new();
    let mut preset_speed: Option<f32> = None;
    let mut save_preset: Option<String> = None;
    let mut pin_track: Option<(i64, String)> = None;
    egui::Window::new(crate::i18n::say("Эквалайзер"))
        .open(&mut open)
        .resizable(true)
        .collapsible(false)
        .default_size(Vec2::new(px(400.0), px(720.0)))
        .min_size(Vec2::new(px(360.0), px(420.0)))
        .show(ui.ctx(), |ui| {
            // Ползунков много: если окно ниже, прокручиваем, а не обрезаем.
            egui::ScrollArea::vertical()
                .id_salt("eq-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
            if ui.checkbox(&mut eq.enabled, crate::i18n::say("Включён")).changed() {
                apply = true;
            }
            ui.add_space(px(4.0));
            let mut preset = eq::PRESETS
                .iter()
                .find(|preset| preset.bands == eq.bands)
                .map(|preset| preset.name.to_string())
                .unwrap_or_else(|| crate::i18n::say("Свои").to_string());
            egui::ComboBox::from_id_salt("eq-preset")
                .selected_text(preset.clone())
                .show_ui(ui, |ui| {
                    let mut all: Vec<(String, [f32; 10])> = eq::PRESETS
                        .iter()
                        .map(|item| (item.name.to_string(), item.bands))
                        .collect();
                    for stored in &app.config.settings.stored_presets {
                        all.push((stored.name.clone(), stored.bands));
                    }
                    for (name, bands) in all {
                        let preset_speed_value = eq::PRESETS
                            .iter()
                            .find(|item| item.name == name)
                            .map(|item| item.speed);
                        if ui.selectable_value(&mut preset, name.clone(), name).clicked() {
                            eq.bands = bands;
                            eq.enabled = true;
                            apply = true;
                            if let Some(found) = preset_speed_value {
                                if (found - 1.0).abs() > 0.001 {
                                    preset_speed = Some(found);
                                }
                            }
                        }
                    }
                });
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Предусиление"));
                if ui
                    .add(egui::Slider::new(&mut eq.preamp_db, -20.0..=20.0).suffix(crate::i18n::say(" дБ")))
                    .drag_stopped()
                {
                    apply = true;
                }
            });
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                let mut name = eq_name.clone();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut name)
                            .hint_text(crate::i18n::say("название пресета"))
                            .desired_width(px(140.0)),
                    )
                    .changed()
                {
                    eq_name = name;
                }
                if ui.button(crate::i18n::say("Сохранить пресет")).clicked() {
                    save_preset = Some(eq_name.clone());
                }
            });
            ui.horizontal(|ui| {
                let track = app.playing;
                let button = ui.add_enabled(
                    track.is_some(),
                    egui::Button::new(crate::i18n::say("Сохранить на трек")),
                );
                if button
                    .on_hover_text(crate::i18n::say("этот набор полос будет включаться с этим треком"))
                    .clicked()
                {
                    pin_track = track.map(|id| (id, preset.clone()));
                }
                if track.is_none() {
                    hint(ui, crate::i18n::say("у трека — когда что-то играет"), palette);
                }
            });
            for (index, label) in eq::BAND_LABELS.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized([px(40.0), px(18.0)], egui::Label::new(*label));
                    let slider = ui.add(
                        egui::Slider::new(&mut eq.bands[index], -20.0..=20.0).show_value(true),
                    );
                    if slider.changed() {
                        // Двинули полосу — эквалайзер включаем сам и слышим сразу.
                        eq.enabled = true;
                        apply = true;
                    }
                });
            }
            if !eq.enabled {
                ui.label(
                    egui::RichText::new(crate::i18n::say("эквалайзер выключен — поставьте галочку «Включён»"))
                        .size(px(11.0))
                        .color(palette.muted),
                );
            }
            let _ = palette;
                });
        });
    if apply {
        app.set_eq_settings(eq);
    }
    if let Some(speed) = preset_speed {
        app.set_playback_speed(speed);
    }
    if let Some((track_id, name)) = pin_track {
        app.pin_eq_to_track(track_id, &name);
        app.status = crate::i18n::fill("эквалайзер «{}» сохранён на трек", &[&name]);
    }
    app.show_eq = open;
}

fn eq_target_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    if !app.show_eq_target {
        return;
    }
    let Some(target) = app.eq_target else {
        return;
    };
    let mut open = true;
    let mut bands = app.eq_target_bands(target);
    let mut speed = app.eq_target_speed(target);
    let mut preamp = app.config.eq.preamp_db;
    let mut save = false;
    let mut clear = false;
    let mut changed = false;
    let title = match target {
        crate::app::EqTarget::Track(_) => "Эквалайзер и скорость трека",
        crate::app::EqTarget::Playlist(_) => "Эквалайзер и скорость плейлиста",
    };
    egui::Window::new(title)
        .open(&mut open)
        .resizable(true)
        .collapsible(false)
        .default_size(Vec2::new(px(420.0), px(620.0)))
        .min_size(Vec2::new(px(360.0), px(420.0)))
        .show(ui.ctx(), |ui| {
            ui.label(
                egui::RichText::new(crate::i18n::say("настройки запомнятся и применятся при следующем запуске"))
                    .size(px(11.0))
                    .color(palette.muted),
            );
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Предусиление"));
                if ui
                    .add(
                        egui::Slider::new(&mut preamp, -20.0..=20.0)
                            .show_value(true)
                            .suffix(crate::i18n::say(" дБ")),
                    )
                    .changed()
                {
                    changed = true;
                }
            });
            ui.add_space(px(4.0));
            for (index, label) in eq::BAND_LABELS.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized([px(46.0), px(18.0)], egui::Label::new(*label));
                    if ui
                        .add(
                            egui::Slider::new(&mut bands[index], -20.0..=20.0)
                                .show_value(true)
                                .suffix(crate::i18n::say(" дБ")),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
            }
            ui.add_space(px(4.0));
            ui.horizontal(|ui| {
                let preset_name = eq::PRESETS
                    .iter()
                    .find(|preset| preset.bands == bands)
                    .map(|preset| preset.name.to_string())
                    .unwrap_or_else(|| crate::i18n::say("Свои").to_string());
                egui::ComboBox::from_id_salt("eq-target-preset")
                    .selected_text(preset_name)
                    .show_ui(ui, |ui| {
                        for preset in eq::PRESETS {
                            if ui.button(preset.name).clicked() {
                                bands = preset.bands;
                                if (preset.speed - 1.0).abs() > 0.001 {
                                    speed = preset.speed;
                                }
                                changed = true;
                            }
                        }
                    });
                if ui.button(crate::i18n::say("Сбросить полосы")).clicked() {
                    bands = [0.0; 10];
                    changed = true;
                }
            });
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Скорость"));
                if ui
                    .add(egui::Slider::new(&mut speed, 0.5..=2.0).suffix("x"))
                    .changed()
                {
                    changed = true;
                }
            });
            ui.add_space(px(8.0));
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::say("Сохранить")).clicked() {
                    save = true;
                }
                if ui.button(crate::i18n::say("Снять сохранённое")).clicked() {
                    clear = true;
                }
            });
        });
    if changed || save {
        if (app.config.eq.preamp_db - preamp).abs() > 0.001 {
            app.config.eq.preamp_db = preamp;
            app.mark_dirty();
        }
        app.save_eq_target(target, bands, speed);
    }
    if clear {
        app.clear_eq_target(target);
    }
    app.show_eq_target = open && !save && !clear;
}

fn delete_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    let Some(track_id) = app.pending_delete else {
        return;
    };
    let path = app
        .track_index
        .get(&track_id)
        .map(|track| track.path.display().to_string())
        .unwrap_or_default();
    let mut open = true;
    let mut confirm = false;
    let mut cancel = false;
    egui::Window::new(crate::i18n::say("Удалить файл с устройства?"))
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .default_width(px(460.0))
        .show(ui.ctx(), |ui| {
            ui.label(
                egui::RichText::new(crate::i18n::say("Файл будет удалён с диска без корзины."))
                    .size(px(12.0))
                    .color(palette.text),
            );
            ui.add_space(px(4.0));
            ui.label(
                egui::RichText::new(ellipsize(&path, px(430.0), 11.0))
                    .size(px(11.0))
                    .color(palette.muted),
            );
            ui.add_space(px(8.0));
            // Три секунды на раздумье: файл удаляется с диска без корзины.
            let waited = app.delete_armed_at.elapsed().as_secs_f32();
            let left = (3.0 - waited).max(0.0);
            ui.horizontal(|ui| {
                let label = if left > 0.1 {
                    crate::i18n::fill("Удалить ({})", &[&(left.ceil() as u32)])
                } else {
                    crate::i18n::say("Удалить").to_string()
                };
                if ui
                    .add_enabled(left <= 0.1, egui::Button::new(label).fill(palette.card))
                    .clicked()
                {
                    confirm = true;
                }
                if ui.button(crate::i18n::say("Отмена")).clicked() {
                    cancel = true;
                }
            });
            if left > 0.1 {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(150));
            }
        });
    if confirm {
        app.delete_track_file(track_id);
    }
    if confirm || cancel || !open {
        app.pending_delete = None;
    }
}

/// Маленькое окно: имя плейлиста, куда сохраняется очередь.
fn queue_save_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    let Some(mut name) = app.queue_save_name.clone() else {
        return;
    };
    let mut open = true;
    let mut save = false;
    egui::Window::new(crate::i18n::say("Сохранить очередь"))
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .default_width(px(320.0))
        .show(ui.ctx(), |ui| {
            ui.label(
                egui::RichText::new(crate::i18n::say("Название плейлиста"))
                    .size(px(11.0))
                    .color(palette.muted),
            );
            let response = ui.add(
                egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY),
            );
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                save = true;
            }
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::say("Сохранить")).clicked() {
                    save = true;
                }
                if ui.button(crate::i18n::say("Отмена")).clicked() {
                    app.queue_save_name = None;
                }
            });
        });
    if save {
        app.save_queue_as_playlist(&name);
        app.queue_save_name = None;
        return;
    }
    if app.queue_save_name.is_some() {
        app.queue_save_name = Some(name);
    }
    if !open {
        app.queue_save_name = None;
    }
}

fn search_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    if !app.show_search {
        return;
    }
    let mut open = app.show_search;
    let mut apply_cover = None;
    let mut apply_lyrics = None;
    let mut apply_track = None;

    // Размер окна меняется кнопкой: у egui тянется только угол за заголовком,
    // и это не всегда попадается под курсор.
    let mut window = egui::Window::new(crate::i18n::say("Найти трек"))
        .open(&mut open)
        .collapsible(true)
        .resizable(!app.search_expanded);
    window = if app.search_expanded {
        let screen = ui.available_rect_before_wrap().size();
        window
            .fixed_size(Vec2::new(screen.x * 0.94, screen.y * 0.9))
            .current_pos(Pos2::new(screen.x * 0.03, screen.y * 0.05))
    } else {
        window
            .default_size(Vec2::new(px(900.0), px(560.0)))
            .min_size(Vec2::new(px(520.0), px(240.0)))
    };
    window.show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                let label = if app.search_expanded {
                    crate::i18n::say("Обычный размер")
                } else {
                    crate::i18n::say("Во весь экран")
                };
                if ui.button(label).clicked() {
                    app.search_expanded = !app.search_expanded;
                }
                if let Some(preset) = app.meta_error.clone() {
                    // Саму ошибку подробно пишем в actions.log, тут — коротко.
                    ui.label(
                        egui::RichText::new(crate::i18n::fill("ошибка записи: {}", &[&preset]))
                            .size(px(10.5))
                            .color(palette.muted),
                    );
                }
            });
            ui.add_space(px(4.0));
            // Вкладки: каждая — свой трек и свой поиск.
            if app.search_tabs.len() > 1 {
                let many = app.search_tabs.len() > 4;
                let tabs: Vec<(usize, String, bool)> = app
                    .search_tabs
                    .iter()
                    .enumerate()
                    .map(|(index, search)| {
                        let title = app
                            .track_index
                            .get(&search.track_id)
                            .map(|track| track.title.clone())
                            .unwrap_or_else(|| crate::i18n::fill("Поиск {}", &[&(index + 1)]));
                        let busy = !(search.tracks_done && search.covers_done && search.lyrics_done);
                        let label = if many {
                            {
                    let state = if busy {
                        crate::i18n::say("ищу")
                    } else {
                        crate::i18n::say("готово")
                    };
                    crate::i18n::fill("{} · {}", &[&(index + 1), &state])
                }
                        } else {
                            ellipsize(&title, px(140.0), 11.0)
                        };
                        (index, label, index == app.search_active)
                    })
                    .collect();
                let mut activate: Option<usize> = None;
                let mut close: Option<usize> = None;
                ui.horizontal_wrapped(|ui| {
                    for (index, label, selected) in tabs {
                        if ui.selectable_label(selected, label).clicked() {
                            activate = Some(index);
                        }
                        if ui
                            .small_button("×")
                            .on_hover_text(crate::i18n::say("закрыть вкладку"))
                            .clicked()
                        {
                            close = Some(index);
                        }
                        ui.add_space(px(4.0));
                    }
                });
                if let Some(index) = activate {
                    app.search_active = index;
                }
                if let Some(index) = close {
                    app.close_search_tab(index);
                }
                ui.add_space(px(4.0));
            }
            let Some(results) = app.found().cloned() else {
                ui.label(crate::i18n::say("ничего не ищу"));
                return;
            };
            ui.columns(3, |columns| {
                let info = &mut columns[0];
                info.label(
                    egui::RichText::new(crate::i18n::say("Трек: автор, название, альбом"))
                        .strong()
                        .color(palette.text),
                );
                if !results.tracks_done {
                    hint(info, crate::i18n::say("ищу…"), palette);
                } else if results.tracks.is_empty() {
                    hint(info, crate::i18n::say("не нашлось"), palette);
                }
                egui::ScrollArea::vertical()
                    .id_salt("tracks-list")
                    .max_height(px(360.0))
                    .show(info, |ui| {
                        for (index, candidate) in results.tracks.iter().enumerate() {
                            ui.group(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} · {}",
                                            candidate.source, candidate.artist
                                        ))
                                        .size(px(11.0))
                                        .color(palette.muted),
                                    );
                                    ui.label(
                                        egui::RichText::new(&candidate.title)
                                            .size(px(12.0))
                                            .color(palette.text),
                                    );
                                    let details = if candidate.album.is_empty() {
                                        format_duration(candidate.duration_ms)
                                    } else {
                                        format!(
                                            "{} · {}",
                                            candidate.album,
                                            format_duration(candidate.duration_ms)
                                        )
                                    };
                                    ui.label(
                                        egui::RichText::new(ellipsize(
                                            &details,
                                            px(220.0),
                                            10.0,
                                        ))
                                        .size(px(10.0))
                                        .color(palette.muted),
                                    );
                                    if ui.button(crate::i18n::say("Записать в теги")).clicked() {
                                        apply_track = Some(index);
                                    }
                                });
                            });
                            ui.add_space(px(4.0));
                        }
                    });

                let covers = &mut columns[1];
                covers.label(
                    egui::RichText::new(crate::i18n::say("Обложки"))
                        .strong()
                        .color(palette.text),
                );
                if !results.covers_done {
                    hint(covers, crate::i18n::say("ищу…"), palette);
                } else if results.covers.is_empty() {
                    hint(covers, crate::i18n::say("не нашлось"), palette);
                }
                egui::ScrollArea::vertical()
                    .id_salt("covers-list")
                    .max_height(px(360.0))
                    .show(covers, |ui| {
                        for (index, candidate) in results.covers.iter().enumerate() {
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    // Превью обложки: грузится в фоне.
                                    let side = px(44.0);
                                    let (area, _) =
                                        ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                                    ui.painter().rect_filled(area, px(8.0), palette.card);
                                    match app.thumbnail(ui.ctx(), &candidate.url) {
                                        Some(texture) => {
                                            rounded_image(ui.painter(), area, px(8.0), texture)
                                        }
                                        None => draw_glyph(
                                            ui.painter(),
                                            area.center(),
                                            px(14.0),
                                            Glyph::Disc,
                                            palette.muted,
                                        ),
                                    }
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} · {}",
                                            candidate.source, candidate.artist
                                        ))
                                        .size(px(11.0))
                                        .color(palette.muted),
                                    );
                                    ui.label(
                                        egui::RichText::new(&candidate.title)
                                            .size(px(12.0))
                                            .color(palette.text),
                                    );
                                    if !candidate.album.is_empty() {
                                        ui.label(
                                            egui::RichText::new(&candidate.album)
                                                .size(px(10.0))
                                                .color(palette.muted),
                                        );
                                    }
                                    if ui.button(crate::i18n::say("Поставить")).clicked() {
                                        apply_cover = Some(index);
                                    }
                                });
                                });
                            });
                            ui.add_space(px(4.0));
                        }
                    });

                let lyrics = &mut columns[2];
                lyrics.label(
                    egui::RichText::new(crate::i18n::say("Тексты"))
                        .strong()
                        .color(palette.text),
                );
                if !results.lyrics_done {
                    hint(lyrics, crate::i18n::say("ищу…"), palette);
                } else if results.lyrics.is_empty() {
                    hint(lyrics, crate::i18n::say("не нашлось"), palette);
                }
                egui::ScrollArea::vertical()
                    .id_salt("lyrics-list")
                    .max_height(px(360.0))
                    .show(lyrics, |ui| {
                        for (index, candidate) in results.lyrics.iter().enumerate() {
                            ui.group(|ui| {
                                ui.vertical(|ui| {
                                    let label = if candidate.synced {
                                        crate::i18n::fill("{} · синхронизированный", &[&candidate.source])
                                    } else {
                                        candidate.source.to_string()
                                    };
                                    ui.label(
                                        egui::RichText::new(label)
                                            .size(px(11.0))
                                            .color(palette.muted),
                                    );
                                    let preview: String = candidate
                                        .text
                                        .lines()
                                        .filter(|line| !line.trim_start().starts_with('['))
                                        .take(2)
                                        .collect::<Vec<_>>()
                                        .join(" / ");
                                    ui.label(
                                        egui::RichText::new(ellipsize(&preview, px(220.0), 11.0))
                                            .size(px(11.0))
                                            .color(palette.text),
                                    );
                                    if ui.button(crate::i18n::say("Сохранить")).clicked() {
                                        apply_lyrics = Some(index);
                                    }
                                });
                            });
                            ui.add_space(px(4.0));
                        }
                    });
            });
        });

    if let Some(index) = apply_track {
        app.apply_metadata(index);
    }
    if let Some(index) = apply_cover {
        app.apply_cover(index);
    }
    if let Some(index) = apply_lyrics {
        app.apply_lyrics(index);
    }
    app.show_search = open;
}

/// Мелкая подпись под заголовком колонки.
fn hint(ui: &mut Ui, text: &str, palette: &Palette) {
    ui.label(
        egui::RichText::new(text)
            .size(px(11.0))
            .color(palette.muted),
    );
}

fn playlist_matches_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    if !app.show_playlist_matches {
        return;
    }
    let mut open = app.show_playlist_matches;
    egui::Window::new(crate::i18n::say("В каких плейлистах"))
        .open(&mut open)
        .resizable(true)
        .default_size(Vec2::new(px(420.0), px(300.0)))
        .show(ui.ctx(), |ui| {
            if !app.playlist_matches_done {
                hint(ui, crate::i18n::say("смотрю плейлисты аккаунта…"), palette);
                return;
            }
            if app.playlist_matches.is_empty() {
                hint(ui, crate::i18n::say("трек не нашёлся ни в одном плейлисте"), palette);
                return;
            }
            for name in &app.playlist_matches {
                ui.label(
                    egui::RichText::new(name)
                        .size(px(12.0))
                        .color(palette.text),
                );
            }
        });
    app.show_playlist_matches = open;
}

fn similar_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    if !app.show_similar {
        return;
    }
    let mut open = app.show_similar;
    let mut download_at: Option<usize> = None;
    egui::Window::new(crate::i18n::say("Похожие треки"))
        .open(&mut open)
        .resizable(true)
        .collapsible(true)
        .default_size(Vec2::new(px(560.0), px(420.0)))
        .min_size(Vec2::new(px(520.0), px(360.0)))
        .show(ui.ctx(), |ui| {
            if !app.similar_done {
                hint(ui, crate::i18n::say("ищу…"), palette);
            } else if app.similar.is_empty() {
                hint(
                    ui,
                    crate::i18n::say("не нашлось — проверьте исполнителя и вход в аккаунты"),
                    palette,
                );
            }
            egui::ScrollArea::vertical()
                .id_salt("similar-list")
                .max_height(px(360.0))
                .show(ui, |ui| {
                    for (index, candidate) in app.similar.iter().enumerate() {
                        ui.group(|ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} · {}",
                                            candidate.source, candidate.artist
                                        ))
                                        .size(px(11.0))
                                        .color(palette.muted),
                                    );
                                    ui.label(
                                        egui::RichText::new(&candidate.title)
                                            .size(px(12.0))
                                            .color(palette.text),
                                    );
                                    let details = if candidate.album.is_empty() {
                                        format_duration(candidate.duration_ms)
                                    } else {
                                        format!(
                                            "{} · {}",
                                            candidate.album,
                                            format_duration(candidate.duration_ms)
                                        )
                                    };
                                    ui.label(
                                        egui::RichText::new(ellipsize(&details, px(330.0), 10.0))
                                            .size(px(10.0))
                                            .color(palette.muted),
                                    );
                                });
                                if ui.button(crate::i18n::say("Скачать")).clicked() {
                                    download_at = Some(index);
                                }
                            });
                        });
                        ui.add_space(px(4.0));
                    }
                });
        });
    if let Some(index) = download_at {
        if let Some(candidate) = app.similar.get(index) {
            app.download_target = format!("{} {}", candidate.artist, candidate.title);
            app.download_options.clear();
            app.show_download = true;
            app.search_download_options();
        }
    }
    app.show_similar = open;
}

/// Общая подсказка про заблокированные площадки.
const BLOCKED_HINT: &str = "SoundCloud в России блокируется: нужен VPN. Браузерный не помогает — приложению нужен либо системный VPN, либо режим «только для программ», где в списке не только Musicol, но и yt-dlp.exe и ffmpeg.exe: скачивание идёт через них отдельными процессами.";

fn tag_editor_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    if app.tag_editor.is_none() {
        return;
    }
    let mut save = false;
    let mut cancel = false;
    egui::Window::new(crate::i18n::say("Теги"))
        .resizable(true)
        .collapsible(false)
        .default_size(Vec2::new(px(520.0), px(380.0)))
        .show(ui.ctx(), |ui| {
            let Some(editor) = app.tag_editor.as_mut() else {
                return;
            };
            let mut row = |ui: &mut Ui, label: &str, value: &mut String| {
                ui.horizontal(|ui| {
                    ui.add_sized([px(150.0), px(22.0)], egui::Label::new(label));
                    ui.add(egui::TextEdit::singleline(value).desired_width(px(300.0)));
                });
            };
            row(ui, crate::i18n::say("Название"), &mut editor.title);
            row(ui, crate::i18n::say("Исполнитель"), &mut editor.artist);
            row(ui, crate::i18n::say("Альбом"), &mut editor.album);
            row(ui, crate::i18n::say("Исполнитель альбома"), &mut editor.album_artist);
            row(ui, crate::i18n::say("Год"), &mut editor.year);
            row(ui, crate::i18n::say("Жанр"), &mut editor.genre);
            ui.add_space(px(8.0));
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::say("Сохранить")).clicked() {
                    save = true;
                }
                if ui.button(crate::i18n::say("Отмена")).clicked() {
                    cancel = true;
                }
            });
        });
    if save {
        app.save_tag_editor();
    } else if cancel {
        app.tag_editor = None;
    }
    let _ = palette;
}

fn smart_condition_row(ui: &mut Ui, condition: &mut crate::smart::Condition, palette: &Palette) {
    use crate::smart::Condition;
    match condition {
        Condition::Genre { value, exclude } => {
            ui.label(crate::i18n::say("Жанр"));
            ui.add(egui::TextEdit::singleline(value).desired_width(px(150.0)));
            ui.checkbox(exclude, crate::i18n::say("исключить"));
        }
        Condition::Year { from, to } => {
            ui.label(crate::i18n::say("Год"));
            ui.add(egui::DragValue::new(from).range(0..=2100));
            ui.label("—");
            ui.add(egui::DragValue::new(to).range(0..=2100));
            ui.label(
                egui::RichText::new(crate::i18n::say("0 — без границы"))
                    .size(px(10.5))
                    .color(palette.muted),
            );
        }
        Condition::Duration { min_s, max_s } => {
            ui.label(crate::i18n::say("Длительность, с"));
            ui.add(egui::DragValue::new(min_s).range(0..=100_000));
            ui.label("—");
            ui.add(egui::DragValue::new(max_s).range(0..=100_000));
        }
        Condition::Added { days } => {
            ui.label(crate::i18n::say("Добавлено за дней"));
            ui.add(egui::DragValue::new(days).range(1..=3650));
        }
        Condition::Played { min, max } => {
            ui.label(crate::i18n::say("Прослушиваний"));
            ui.add(egui::DragValue::new(min).range(0..=100_000));
            ui.label("—");
            ui.add(egui::DragValue::new(max).range(0..=100_000));
        }
        Condition::Favorite => {
            ui.label(crate::i18n::say("Избранное"));
        }
        Condition::Artist { value } => {
            ui.label(crate::i18n::say("Исполнитель"));
            ui.add(egui::TextEdit::singleline(value).desired_width(px(170.0)));
        }
        Condition::MissingIsFine => {
            ui.label(crate::i18n::say("Поле может отсутствовать"));
        }
    }
}

fn smart_rule_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    use crate::smart::Condition;
    if !app.show_smart_editor {
        return;
    }
    let mut open = app.show_smart_editor;
    let mut save = false;
    let mut cancel = false;
    let now = crate::model::now_secs();
    egui::Window::new(crate::i18n::say("Умный плейлист"))
        .open(&mut open)
        .resizable(true)
        .collapsible(false)
        .default_size(Vec2::new(px(640.0), px(460.0)))
        .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Название"));
                ui.add(egui::TextEdit::singleline(&mut app.smart_draft.name).desired_width(px(260.0)));
            });
            ui.add_space(px(4.0));
            ui.label(
                egui::RichText::new(crate::i18n::say("Условия"))
                    .strong()
                    .color(palette.text),
            );
            let mut remove: Option<usize> = None;
            for (index, condition) in app.smart_draft.all.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("×").clicked() {
                        remove = Some(index);
                    }
                    smart_condition_row(ui, condition, palette);
                });
            }
            if let Some(index) = remove {
                app.smart_draft.all.remove(index);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("+ {}", crate::i18n::say("Жанр"))).clicked() {
                    app.smart_draft.all.push(Condition::Genre { value: String::new(), exclude: false });
                }
                if ui.button(format!("+ {}", crate::i18n::say("Год"))).clicked() {
                    app.smart_draft.all.push(Condition::Year { from: 0, to: 0 });
                }
                if ui.button(format!("+ {}", crate::i18n::say("Длительность"))).clicked() {
                    app.smart_draft.all.push(Condition::Duration { min_s: 0, max_s: 0 });
                }
                if ui.button(format!("+ {}", crate::i18n::say("Добавлено"))).clicked() {
                    app.smart_draft.all.push(Condition::Added { days: 30 });
                }
                if ui.button(format!("+ {}", crate::i18n::say("Прослушивания"))).clicked() {
                    app.smart_draft.all.push(Condition::Played { min: 1, max: 0 });
                }
                if ui.button(format!("+ {}", crate::i18n::say("Избранное"))).clicked() {
                    app.smart_draft.all.push(Condition::Favorite);
                }
                if ui.button(format!("+ {}", crate::i18n::say("Исполнитель"))).clicked() {
                    app.smart_draft.all.push(Condition::Artist { value: String::new() });
                }
            });
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Сортировка"));
                let order_label = |order: &str| match order {
                    "played" => crate::i18n::say("Прослушивания"),
                    "title" => crate::i18n::say("Название"),
                    "duration" => crate::i18n::say("Длительность"),
                    _ => crate::i18n::say("Добавлено"),
                };
                egui::ComboBox::from_id_salt("smart-order")
                    .selected_text(order_label(&app.smart_draft.order))
                    .show_ui(ui, |ui| {
                        for order in ["added", "played", "title", "duration"] {
                            ui.selectable_value(
                                &mut app.smart_draft.order,
                                order.to_string(),
                                order_label(order),
                            );
                        }
                    });
                ui.checkbox(&mut app.smart_draft.descending, crate::i18n::say("по убыванию"));
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Не больше треков"));
                let mut limit = app.smart_draft.limit.unwrap_or(0) as u32;
                if ui.add(egui::DragValue::new(&mut limit).range(0..=100_000)).changed() {
                    app.smart_draft.limit = (limit > 0).then_some(limit as usize);
                }
            });
            let preview = crate::smart::apply(&app.tracks, &app.smart_draft, now).len();
            ui.label(
                egui::RichText::new(crate::i18n::fill("Подходит треков: {}", &[&preview]))
                    .size(px(11.5))
                    .color(palette.muted),
            );
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::say("Сохранить")).clicked() {
                    save = true;
                }
                if ui.button(crate::i18n::say("Отмена")).clicked() {
                    cancel = true;
                }
            });
        });
    if save {
        let name = app.smart_draft.name.trim().to_string();
        if !name.is_empty() {
            let mut rule = app.smart_draft.clone();
            rule.name = name;
            if let Some(existing) = app
                .config
                .settings
                .smart_rules
                .iter_mut()
                .find(|item| item.name == rule.name)
            {
                *existing = rule.clone();
            } else {
                app.config.settings.smart_rules.push(rule.clone());
            }
            app.view = View::SmartRule(rule.name.clone());
            app.mark_dirty();
        }
        app.show_smart_editor = false;
    } else if cancel || !open {
        app.show_smart_editor = false;
    }
}

fn download_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    if !app.show_download {
        return;
    }
    let mut open = app.show_download;
    let mut start = false;
    let mut search = false;
    let mut load_playlist = false;
    let mut download_picked = false;
    let mut pick: Option<usize> = None;
    // Заголовок рисуем сами: стандартный прижимает подпись влево.
    let mut close_window = false;
    let mut window = egui::Window::new(crate::i18n::say("Скачать трек"))
        .open(&mut open)
        .resizable(true)
        .collapsible(false)
        .title_bar(false)
        .resizable(false)
        .fixed_size(Vec2::new(px(680.0), px(620.0)));
    window
        .show(ui.ctx(), |ui| {
            // Свой заголовок: подпись по центру, крестик справа.
            ui.horizontal(|ui| {
                let width = ui.available_width();
                let galley = ui.painter().layout_no_wrap(
                    crate::i18n::say("Скачать трек").to_string(),
                    egui::FontId::proportional(px(14.0)),
                    palette.text,
                );
                ui.add_space(((width - galley.size().x) / 2.0 - px(16.0)).max(px(0.0)));
                ui.label(
                    egui::RichText::new(crate::i18n::say("Скачать трек"))
                        .size(px(14.0))
                        .color(palette.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("✕").clicked() {
                        close_window = true;
                    }
                });
            });
            ui.add_space(px(4.0));
            egui::ScrollArea::vertical()
                .id_salt("download-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
            ui.label(
                egui::RichText::new(crate::i18n::say("Ссылка или «исполнитель — название»: варианты ищутся сразу на YouTube и SoundCloud"))
                    .size(px(11.0))
                    .color(palette.muted),
            )
            .on_hover_text(BLOCKED_HINT);
            ui.add(
                egui::TextEdit::singleline(&mut app.download_target)
                    .hint_text(crate::i18n::say("https://youtu.be/… или 5opka & MellSher VPN"))
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(px(6.0));
            ui.horizontal(|ui| {
                let busy = app.downloading || app.download_searching;
                // Ссылку не ищем: её сразу качаем. Иначе поиск уходил в YouTube
                // с текстом ссылки и приносил случайный ролик.
                let link = crate::net::is_link(app.download_target.trim());
                if ui
                    .add_enabled(!busy && !link, egui::Button::new(crate::i18n::say("Найти")))
                    .on_disabled_hover_text(crate::i18n::say("это ссылка — нажмите «Скачать»"))
                    .clicked()
                {
                    search = true;
                }
                let download_label = if link { crate::i18n::say("Скачать") } else { crate::i18n::say("Скачать по ссылке") };
                // «Скачать» работает и во время загрузки: ссылка встаёт в очередь.
                let can_queue = !app.download_target.trim().is_empty();
                if ui
                    .add_enabled(can_queue, egui::Button::new(download_label))
                    .on_hover_text(if app.downloading {
                        crate::i18n::say("поставит ссылку в очередь")
                    } else {
                        crate::i18n::say("скачает эту ссылку или лучший вариант по названию")
                    })
                    .clicked()
                {
                    start = true;
                }
                ui.label(
                    egui::RichText::new(app.download_dir().display().to_string())
                        .size(px(10.0))
                        .color(palette.muted),
                );
            });
            if let Some(percent) = app.download_percent() {
                ui.add_space(px(6.0));
                ui.add(
                    egui::ProgressBar::new(percent as f32 / 100.0)
                        .show_percentage()
                        .desired_width(px(300.0)),
                );
            } else if app.download_searching || app.playlist_loading {
                ui.add_space(px(6.0));
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(px(12.0)));
                    ui.label(
                        egui::RichText::new(crate::i18n::say("ищу…"))
                            .size(px(11.0))
                            .color(palette.muted),
                    );
                });
            }
            if !app.download_status.is_empty() {
                ui.add_space(px(4.0));
                ui.label(
                    egui::RichText::new(&app.download_status)
                        .size(px(11.5))
                        .color(palette.muted),
                );
            }
            if !app.download_note.is_empty() {
                ui.label(
                    egui::RichText::new(&app.download_note)
                        .size(px(11.0))
                        .color(palette.accent.gamma_multiply(0.8)),
                );
            }
            if app.downloading || !app.download_log.is_empty() {
                ui.add_space(px(6.0));
                ui.label(
                    egui::RichText::new(crate::i18n::say("Очередь"))
                        .strong()
                        .size(px(12.5))
                        .color(palette.text),
                );
                if let Some(current) = &app.download_current {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(px(12.0)));
                        ui.label(
                            egui::RichText::new(ellipsize(current, px(420.0), 11.5))
                                .size(px(11.5))
                                .color(palette.text),
                        );
                    });
                }
                if !app.download_queue.is_empty() {
                    ui.label(
                        egui::RichText::new(format!(
                            "ждёт своей очереди: {}",
                            app.download_queue.len()
                        ))
                        .size(px(11.5))
                        .color(palette.muted),
                    );
                }
                for (name, ok) in app.download_log.iter().rev().take(5) {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(if *ok { crate::i18n::say("готово") } else { crate::i18n::say("ошибка") })
                                .size(px(11.0))
                                .color(if *ok { palette.muted } else { palette.accent }),
                        );
                        ui.label(
                            egui::RichText::new(ellipsize(name, px(380.0), 11.0))
                                .size(px(11.0))
                                .color(palette.muted),
                        );
                    });
                }
            }
            ui.add_space(px(10.0));
            ui.separator();
            ui.label(
                egui::RichText::new(crate::i18n::say("Чужой плейлист"))
                    .strong()
                    .color(palette.text),
            );
            ui.label(
                egui::RichText::new(crate::i18n::say("Ссылка на плейлист SoundCloud, YouTube или Яндекс.Музыки: отметьте нужные треки"))
                    .size(px(11.0))
                    .color(palette.muted),
            )
            .on_hover_text(BLOCKED_HINT);
            ui.add(
                egui::TextEdit::singleline(&mut app.playlist_url)
                    .hint_text(crate::i18n::say("https://soundcloud.com/…/sets/… или ссылка на плейлист"))
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!app.playlist_loading, egui::Button::new(crate::i18n::say("Показать треки")))
                    .clicked()
                {
                    load_playlist = true;
                }
                if ui
                    .add_enabled(
                        !app.downloading && !app.playlist_selected.is_empty(),
                        egui::Button::new(crate::i18n::say("Скачать отмеченные")),
                    )
                    .clicked()
                {
                    download_picked = true;
                }
                if ui.button(crate::i18n::say("Отметить все")).clicked() {
                    for selected in app.playlist_selected.iter_mut() {
                        *selected = true;
                    }
                }
            });
            if !app.playlist_status.is_empty() {
                hint(ui, &app.playlist_status.clone(), palette);
            }
            if !app.playlist_options.is_empty() {
                egui::ScrollArea::vertical()
                    .id_salt("playlist-options")
                    .max_height(px(200.0))
                    .show(ui, |ui| {
                        for index in 0..app.playlist_options.len() {
                            let title = ellipsize(
                                &app.playlist_options[index].title,
                                px(400.0),
                                11.0,
                            );
                            let time = format_duration(
                                (app.playlist_options[index].duration_s * 1000.0) as u64,
                            );
                            if let Some(selected) = app.playlist_selected.get_mut(index) {
                                ui.horizontal(|ui| {
                                    ui.checkbox(selected, title);
                                    ui.label(
                                        egui::RichText::new(time)
                                            .size(px(10.0))
                                            .color(palette.muted),
                                    );
                                });
                            }
                        }
                    });
            }

            if app.download_options.is_empty() {
                return;
            }
            ui.add_space(px(8.0));
            let list_height = ui.available_height().max(px(160.0));
            egui::ScrollArea::vertical()
                .id_salt("download-options")
                .max_height(list_height)
                .show(ui, |ui| {
                    for index in 0..app.download_options.len() {
                        let title = app.download_options[index].title.clone();
                        let uploader = app.download_options[index].uploader.clone();
                        let date = app.download_options[index].date.clone();
                        let platform = app.download_options[index].platform;
                        let duration = app.download_options[index].duration_s;
                        let thumbnail = app.download_options[index].thumbnail.clone();
                        ui.horizontal(|ui| {
                            // Превью площадки: грузится в фоне, до этого — знак ноты.
                            let side = px(40.0);
                            let (area, _) =
                                ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                            ui.painter().rect_filled(area, px(8.0), palette.card);
                            let texture = thumbnail
                                .as_deref()
                                .and_then(|url| app.thumbnail(ui.ctx(), url));
                            match texture {
                                Some(texture) => {
                                    rounded_image(ui.painter(), area, px(8.0), texture)
                                }
                                None => draw_glyph(
                                    ui.painter(),
                                    area.center(),
                                    px(14.0),
                                    Glyph::Note,
                                    palette.muted,
                                ),
                            }
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(ellipsize(&title, px(300.0), 12.5))
                                        .size(px(12.5))
                                        .color(palette.text),
                                );
                                let mut parts = vec![platform.name().to_string()];
                                if !uploader.trim().is_empty() {
                                    parts.push(uploader);
                                }
                                if !date.trim().is_empty() {
                                    parts.push(date);
                                }
                                parts.push(format_duration((duration * 1000.0) as u64));
                                let details = parts.join(" · ");
                                let details = ui.label(
                                    egui::RichText::new(ellipsize(&details, px(300.0), 10.5))
                                        .size(px(10.5))
                                        .color(palette.muted),
                                );
                                if platform == crate::net::Platform::Soundcloud {
                                    details.on_hover_text(
                                        crate::i18n::say("SoundCloud в России блокируется: сработает только с системным VPN"),
                                    );
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let yandex = platform == crate::net::Platform::Yandex;
                                let button = if yandex { crate::i18n::say("Найти") } else { crate::i18n::say("Скачать") };
                                if ui
                                    .add_enabled(true, egui::Button::new(button))
                                    .on_hover_text(if yandex {
                                        crate::i18n::say("С Яндекс.Музыки не скачать — ищем этот трек на площадках")
                                    } else {
                                        crate::i18n::say("Скачать этот вариант")
                                    })
                                    .clicked()
                                {
                                    pick = Some(index);
                                }
                            });
                        });
                        ui.add_space(px(2.0));
                        ui.separator();
                    }
                });
                });
        });
    if load_playlist {
        app.load_playlist();
    }
    if download_picked {
        app.download_selected();
    }
    if search {
        app.search_download_options();
    }
    if let Some(index) = pick {
        let yandex = app
            .download_options
            .get(index)
            .map(|option| option.platform == crate::net::Platform::Yandex)
            .unwrap_or(false);
        if yandex {
            if let Some(option) = app.download_options.get(index) {
                app.download_target = format!("{} {}", option.uploader, option.title);
            }
            app.download_options.clear();
            app.search_download_options();
        } else {
            app.download_option(index);
        }
    }
    if start {
        app.start_download();
    }
    if close_window {
        open = false;
    }
    app.show_download = open;
}

fn duplicates_window(app: &mut App, ui: &mut Ui, palette: &Palette) {
    if !app.show_duplicates {
        return;
    }
    let mut open = app.show_duplicates;
    let groups = app.duplicate_groups();
    let mut arm_duplicate: Option<i64> = None;
    let mut delete_duplicate: Option<i64> = None;
    egui::Window::new(crate::i18n::say("Дубликаты"))
        .open(&mut open)
        .default_size(Vec2::new(px(620.0), px(380.0)))
        .show(ui.ctx(), |ui| {
            if groups.is_empty() {
                ui.label(
                    egui::RichText::new(crate::i18n::say("Одинаковых треков не нашлось"))
                        .size(px(12.0))
                        .color(palette.muted),
                );
                return;
            }
            ui.label(
                egui::RichText::new(crate::i18n::fill("групп: {}", &[&groups.len()]))
                    .size(px(11.0))
                    .color(palette.muted),
            );
            if !app.dupes_note.is_empty() {
                ui.label(
                    egui::RichText::new(app.dupes_note.clone())
                        .size(px(11.0))
                        .color(palette.text.gamma_multiply(0.85)),
                );
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for group in &groups {
                        ui.group(|ui| {
                            ui.vertical(|ui| {
                                for (track_id, label, path) in group {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                egui::RichText::new(label)
                                                    .size(px(12.0))
                                                    .color(palette.text),
                                            );
                                            ui.label(
                                                egui::RichText::new(ellipsize(path, px(430.0), 10.0))
                                                    .size(px(10.0))
                                                    .color(palette.muted),
                                            );
                                        });
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if app.playing == Some(*track_id) {
                                                    ui.add_enabled(
                                                        false,
                                                        egui::Button::new(crate::i18n::say("Играет")),
                                                    )
                                                    .on_disabled_hover_text(
                                                        crate::i18n::say("этот трек играет: переключите и удалите"),
                                                    );
                                                    return;
                                                }
                                                let armed = app
                                                    .dupes_delete
                                                    .filter(|(id, _)| id == track_id)
                                                    .map(|(_, at)| at.elapsed().as_secs_f32());
                                                match armed {
                                                    Some(waited) if waited < 3.0 => {
                                                        let left = (3.0 - waited).ceil() as u32;
                                                        if ui
                                                            .add_enabled(
                                                                false,
                                                                egui::Button::new(format!(
                                                                    "Удалить ({left})"
                                                                )),
                                                            )
                                                            .clicked()
                                                        {}
                                                        ui.ctx().request_repaint_after(
                                                            std::time::Duration::from_millis(150),
                                                        );
                                                    }
                                                    Some(_) => {
                                                        if ui
                                                            .add(
                                                                egui::Button::new(crate::i18n::say("Удалить"))
                                                                    .fill(palette.card),
                                                            )
                                                            .clicked()
                                                        {
                                                            delete_duplicate = Some(*track_id);
                                                        }
                                                    }
                                                    None => {
                                                        if ui.button(crate::i18n::say("Удалить")).clicked() {
                                                            arm_duplicate = Some(*track_id);
                                                        }
                                                    }
                                                }
                                            },
                                        );
                                    });
                                }
                            });
                        });
                    }
                });
        });
    if let Some(id) = arm_duplicate {
        app.ask_delete_from_duplicates(id);
    }
    if let Some(id) = delete_duplicate {
        app.confirm_duplicates_delete(id);
    }
    app.show_duplicates = open;
}

fn transport(app: &mut App, ui: &mut Ui, palette: &Palette) {
    // Скругления панели подчиняются настройке: выключили — углы прямые.
    let settings = theme::settings();
    let radius = if settings.radius == 0 && settings.panel_radius <= 0.0 {
        0.0
    } else {
        px(settings.panel_radius.max(16.0))
    };
    // Плотная подложка: фон окна не просвечивает полосами через панель.
    // Панель плеера достаёт до низа окна: полоски фона под ней больше нет.
    panel_card_padded(ui, palette, radius, px(6.0), px(3.0), px(10.0), false, 150, 30, |ui| {
        transport_body(app, ui, palette);
    });
    // Ничего не дорисовываем: под панелью остаются 2 точки фона до края окна,
    // список просвечивает через полупрозрачную подложку.
}

/// Скорость в человеческом виде: «1×», «1.5×».
fn format_speed(value: f32) -> String {
    if (value - value.round()).abs() < 0.01 {
        format!("{}×", value.round() as i32)
    } else {
        format!("{value:.1}×")
    }
}

fn transport_body(app: &mut App, ui: &mut Ui, palette: &Palette) {
    let palette = *palette;
    let item = app.queue.current().cloned();
    let position = app.position_ms as f32 / 1000.0;
    let duration = (app.duration_ms as f32 / 1000.0).max(0.1);
    let full = ui.available_width();
    let cover = px(60.0);
    // В узком окне текст короче, а управление — только три кнопки.
    let compact = full < px(860.0);
    let text_width = if compact { px(112.0) } else { px(196.0) };
    let controls_width = if compact { px(146.0) } else { px(190.0) };

    // Центр полосы считаем по раскладке нижнего ряда: 12 отступ + время,
    // справа 268 точек под «2:33», скорость и громкость.
    let seek_center_x = ui.max_rect().left() + full / 2.0 - px(108.0);

    // Верхний ряд: обложка и текст слева, значки справа.
    ui.add_space(px(4.0));
    let row_top = ui.cursor().top();
    let left_top = ui.cursor().left();
    ui.horizontal(|ui| {
        ui.add_space(px(10.0));
        transport_cover(app, ui, &item, &palette);
        ui.add_space(px(10.0));
        ui.allocate_ui(Vec2::new(text_width, cover), |ui| {
            ui.vertical(|ui| {
                ui.add_space(px(4.0));
                let title = item
                    .as_ref()
                    .map(|item| item.title.clone())
                    .unwrap_or_else(|| crate::i18n::say("Ничего не играет").to_string());
                let artist = item
                    .as_ref()
                    .map(|item| item.artist.clone())
                    .unwrap_or_default();
                ui.label(
                    egui::RichText::new(ellipsize(&title, text_width - px(8.0), 13.0))
                        .size(px(13.0))
                        .strong()
                        .color(if item.is_some() {
                            palette.text
                        } else {
                            palette.text.gamma_multiply(0.65)
                        }),
                );
                ui.label(
                    egui::RichText::new(ellipsize(&artist, text_width - px(8.0), 11.0))
                        .size(px(11.0))
                        .color(palette.text.gamma_multiply(0.7)),
                );
                let eq_label = {
                    let own = app.playing.and_then(|id| {
                        app.config
                            .settings
                            .track_eq
                            .iter()
                            .find(|preset| preset.track_id == id)
                    });
                    match own {
                        Some(preset) => Some(
                            eq::PRESETS
                                .iter()
                                .find(|item| item.bands == preset.bands)
                                .map(|item| item.name.to_string())
                                .unwrap_or_else(|| preset.name.clone()),
                        ),
                        None if app.config.eq.enabled => Some(
                            crate::eq::PRESETS
                                .iter()
                                .find(|preset| preset.bands == app.config.eq.bands)
                                .map(|preset| preset.name.to_string())
                                .unwrap_or_else(|| crate::i18n::t("player.custom").to_string()),
                        ),
                        None => None,
                    }
                };
                if let Some(preset) = eq_label {
                    ui.label(
                        egui::RichText::new(crate::i18n::t("player.eq_preset").replace("{}", &preset))
                            .size(px(10.0))
                            .color(palette.text.gamma_multiply(0.85)),
                    );
                }
            });
        });

        // Значки: слева направо — трей, мини-плеер, текст, эквалайзер.
        // В узком окне оставляем только самые нужные, иначе наезжают.
        let mut actions: Vec<(Glyph, bool, &str)> = vec![
            (Glyph::ChevronDownLine, false, crate::i18n::t("player.to_tray")),
            (Glyph::Mini, false, crate::i18n::t("player.mini")),
            (Glyph::Mic, app.karaoke, crate::i18n::t("player.karaoke")),
            (Glyph::Equalizer, app.show_eq, crate::i18n::t("player.eq")),
        ];
        if full < px(560.0) {
            actions.clear();
        } else if full < px(760.0) {
            actions.drain(0..2);
        }
        actions.reverse();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(px(12.0));
            for (glyph, active, tip) in actions {
                if !icon_tip(ui, glyph, px(15.0), active, &palette, tip).clicked() {
                    continue;
                }
                match glyph {
                    Glyph::Equalizer => app.show_eq = !app.show_eq,
                    Glyph::Mic => app.karaoke = !app.karaoke,
                    Glyph::Mini => {
                        app.config.mode = "Mini".to_string();
                        app.mark_dirty();
                    }
                    _ => app.hide_to_tray(),
                }
            }
        });
    });

    // Кнопки — над серединой полосы, но не залезая на текст слева и значки
    // справа: при узком окне сдвигаем их в свободный промежуток.
    let left_limit = ui.max_rect().left() + px(10.0) + cover + px(10.0) + text_width + px(10.0);
    let right_limit = ui.max_rect().right() - px(12.0) - px(4.0 * 34.0) - px(10.0);
    let min_center = left_limit + controls_width / 2.0;
    let max_center = (right_limit - controls_width / 2.0).max(min_center);
    let center_x = seek_center_x.clamp(min_center, max_center);
    let centered = Rect::from_center_size(
        Pos2::new(center_x, row_top + px(30.0)),
        Vec2::new(controls_width, px(58.0)),
    );
    let _ = left_top;
    {
        let mut controls_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(centered)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let ui = &mut controls_ui;
        ui.add_space(((ui.available_width() - controls_width + px(14.0)) * 0.5).max(0.0));
        if !compact
            && icon_tip(
            ui,
            Glyph::Shuffle,
            px(16.0),
            app.queue.shuffle,
            &palette,
            crate::i18n::t("player.shuffle"),
        )
        .clicked()
        {
            app.toggle_shuffle();
        }
        if icon_tip(
            ui,
            Glyph::Prev,
            px(16.0),
            false,
            &palette,
            crate::i18n::t("player.prev"),
        )
        .clicked()
        {
            app.prev_track();
        }
        let playing = app.is_playing();
        let tip = if playing {
            crate::i18n::t("player.pause")
        } else {
            crate::i18n::t("player.play")
        };
        if play_button(ui, playing, &palette).on_hover_text(tip).clicked() {
            app.toggle_pause();
        }
        if icon_tip(
            ui,
            Glyph::Next,
            px(16.0),
            false,
            &palette,
            crate::i18n::t("player.next"),
        )
        .clicked()
        {
            app.next_track();
        }
        let repeat_glyph = if app.config.repeat == crate::model::RepeatMode::One {
            Glyph::RepeatOne
        } else {
            Glyph::Repeat
        };
        if !compact
            && icon_tip(
            ui,
            repeat_glyph,
            px(15.0),
            app.config.repeat != crate::model::RepeatMode::Off,
            &palette,
            crate::i18n::t("player.repeat"),
        )
        .clicked()
        {
            app.cycle_repeat();
        }
    }

    // Нижний ряд: слева «0:05», дальше полоса, «2:33», скорость
    // и в самом правом углу громкость. Прямоугольник полосы запоминаем —
    // по нему выравниваем кнопки.
    ui.add_space(px(2.0));
    ui.horizontal(|ui| {
        ui.add_space(px(12.0));
        ui.label(
            egui::RichText::new(format_duration(app.position_ms))
                .size(px(10.5))
                .color(palette.text.gamma_multiply(0.75)),
        );
        let right = px(268.0);
        let width = (full - px(36.0) - right).max(px(120.0));
        let shown = app.smooth_ms.max(0.0) / 1000.0;
        let fraction = if duration > 0.0 {
            (shown / duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Some(value) = sleek_slider(ui, width, fraction, &palette, px(8.0)) {
            app.seek((value * duration * 1000.0) as u64);
        }
        ui.label(
            egui::RichText::new(format_duration(app.duration_ms))
                .size(px(10.5))
                .color(palette.text.gamma_multiply(0.75)),
        );
        ui.add_space(px(8.0));
        let current = app.config.playback_speed;
        ui.scope(|ui| {
            let style = ui.style_mut();
            style.spacing.interact_size.y = px(22.0);
            style.spacing.button_padding = egui::vec2(px(10.0), px(3.0));
            style.visuals.widgets.inactive.weak_bg_fill = theme::translucent(255, 255, 255, 14);
            style.visuals.widgets.inactive.bg_fill = theme::translucent(255, 255, 255, 14);
            style.visuals.widgets.hovered.weak_bg_fill = theme::translucent(255, 255, 255, 24);
            style.visuals.widgets.hovered.bg_fill = theme::translucent(255, 255, 255, 24);
            egui::ComboBox::from_id_salt("playback-speed")
                .width(px(58.0))
                .selected_text(
                    egui::RichText::new(format_speed(current))
                        .size(px(11.0))
                        .color(palette.text),
                )
                .show_ui(ui, |ui| {
                    for value in [0.5f32, 1.0, 1.5, 2.0] {
                        let label = format_speed(value);
                        if ui
                            .selectable_label((current - value).abs() < 0.01, label)
                            .clicked()
                            && (current - value).abs() > 0.01
                        {
                            app.set_playback_speed(value);
                        }
                    }
                });
        });
        // Громкость прижата к правому краю с отступом, иначе обрезалась.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(px(12.0));
            ui.label(
                egui::RichText::new(format!("{}%", (app.volume * 100.0).round() as i32))
                    .size(px(10.5))
                    .color(palette.text.gamma_multiply(0.75)),
            );
            if let Some(value) = sleek_slider_keyed(ui, px(96.0), app.volume, &palette, px(7.5), "volume") {
                app.set_volume(value);
            }
            ui.add_space(px(0.0));
            let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(px(16.0)), Sense::hover());
            draw_glyph(
                ui.painter(),
                icon_rect.center(),
                px(13.0),
                Glyph::Speaker,
                palette.text.gamma_multiply(0.75),
            );
        });
    });

}



/// Обложка играющего трека в нижней панели.
fn transport_cover(
    app: &mut App,
    ui: &mut Ui,
    item: &Option<crate::model::QueueItem>,
    palette: &Palette,
) {
    let side = px(60.0);
    let (area, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    ui.painter().rect_filled(area, px(10.0), palette.card);
    let Some(item) = item else {
        return;
    };
    let key = crate::art::track_key(item.track_id);
    app.art.ensure(&key, Some(&item.path));
    if let Some(texture) = app.art.get(&key) {
        rounded_cover(ui.painter(), area, px(10.0), texture);
    }
}

/// Кнопка-значок с подсказкой: что именно она делает.
pub(crate) fn icon_tip(
    ui: &mut Ui,
    glyph: Glyph,
    size: f32,
    active: bool,
    palette: &Palette,
    tip: &str,
) -> Response {
    icon_button(ui, glyph, size, active, palette).on_hover_text(tip)
}

pub(crate) fn icon_button(ui: &mut Ui, glyph: Glyph, size: f32, active: bool, palette: &Palette) -> Response {
    let side = px(32.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(side, side), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    if hover > 0.01 {
        ui.painter().rect_filled(
            rect.shrink(px(3.0)),
            px(10.0),
            theme::translucent(255, 255, 255, (26.0 * hover) as u8),
        );
    }
    let color = if active { palette.accent } else { palette.text };
    draw_glyph(ui.painter(), rect.center(), size, glyph, color);
    response
}

/// Картинка по идентификатору текстуры со скруглением.
pub(crate) fn rounded_image(painter: &egui::Painter, rect: Rect, radius: f32, texture: egui::TextureId) {
    let shape = egui::epaint::RectShape::new(
        rect,
        radius,
        Color32::WHITE,
        egui::Stroke::NONE,
        egui::StrokeKind::Inside,
    )
    .with_texture(texture, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
    painter.add(egui::Shape::Rect(shape));
}

/// Обложка со скруглёнными углами: картинка рисуется как скруглённый прямоугольник.
pub(crate) fn rounded_cover(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    texture: &egui::TextureHandle,
) {
    let radius = px(theme::corner(radius / px(1.0)).max(0.0));
    let shape = egui::epaint::RectShape::new(
        rect,
        radius,
        Color32::WHITE,
        Stroke::NONE,
        StrokeKind::Inside,
    )
    .with_texture(texture.id(), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
    painter.add(egui::Shape::Rect(shape));
}

fn draw_glyph(painter: &egui::Painter, center: Pos2, size: f32, glyph: Glyph, color: Color32) {
    // Готовые иконки из assets/icons: белые PNG, цвет задаётся затемнением.
    if let Some(texture) = crate::icons::texture_id(glyph) {
        let side = size * 1.7;
        let rect = Rect::from_center_size(center, Vec2::splat(side));
        painter.image(
            texture,
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            color,
        );
        return;
    }
    let half = size * 0.5;
    let stroke = Stroke::new((size * 0.14).clamp(1.2, 3.0), color);
    match glyph {
        Glyph::Play => {
            let points = vec![
                Pos2::new(center.x - half * 0.7, center.y - half),
                Pos2::new(center.x + half * 0.85, center.y),
                Pos2::new(center.x - half * 0.7, center.y + half),
            ];
            painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Glyph::Pause => {
            let width = size * 0.24;
            for offset in [-1.0, 1.0] {
                let x = center.x + offset * size * 0.22;
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(x - width * 0.5, center.y - half),
                        Pos2::new(x + width * 0.5, center.y + half),
                    ),
                    1.0,
                    color,
                );
            }
        }
        Glyph::ArrowUp
        | Glyph::ArrowDown
        | Glyph::Close
        | Glyph::Tray
        | Glyph::Clip
        | Glyph::ChevronDownLine => {
            // Эти три всегда приходят картинками из assets/icons; сюда попадать не должны.
            let len = half * 0.9;
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y - len),
                    Pos2::new(center.x, center.y + len),
                ],
                stroke,
            );
        }
        Glyph::Refresh => {
            let radius = half * 0.85;
            let mut points = Vec::new();
            for step in 0..=22 {
                let angle = -1.1 + 4.6 * step as f32 / 22.0;
                points.push(Pos2::new(
                    center.x + radius * angle.cos(),
                    center.y + radius * angle.sin(),
                ));
            }
            painter.add(egui::Shape::line(points, stroke));
            let tip = Pos2::new(center.x + radius * 0.85, center.y - radius * 0.55);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    tip,
                    Pos2::new(tip.x - half * 0.55, tip.y - half * 0.1),
                    Pos2::new(tip.x - half * 0.1, tip.y + half * 0.55),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Glyph::Speaker => {
            let body = vec![
                Pos2::new(center.x - half * 0.85, center.y - half * 0.32),
                Pos2::new(center.x - half * 0.35, center.y - half * 0.32),
                Pos2::new(center.x + half * 0.1, center.y - half * 0.85),
                Pos2::new(center.x + half * 0.1, center.y + half * 0.85),
                Pos2::new(center.x - half * 0.35, center.y + half * 0.32),
                Pos2::new(center.x - half * 0.85, center.y + half * 0.32),
            ];
            painter.add(egui::Shape::convex_polygon(body, color, Stroke::NONE));
            for wave in [0.5f32, 0.85] {
                let radius = half * wave;
                let mut points = Vec::new();
                for step in 0..=10 {
                    let angle = -0.7 + 1.4 * step as f32 / 10.0;
                    points.push(Pos2::new(
                        center.x + half * 0.15 + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    ));
                }
                painter.add(egui::Shape::line(points, Stroke::new(stroke.width * 0.8, color)));
            }
        }
        Glyph::Prev | Glyph::Next => {
            // Треугольник смотрит в сторону перехода, полоска стоит за ним.
            let direction = if glyph == Glyph::Next { 1.0 } else { -1.0 };
            let apex = center.x + direction * half * 0.85;
            let base = center.x - direction * half * 0.75;
            let points = vec![
                Pos2::new(base, center.y - half),
                Pos2::new(base, center.y + half),
                Pos2::new(apex, center.y),
            ];
            painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
            let bar = center.x + direction * half * 0.98;
            painter.line_segment(
                [
                    Pos2::new(bar, center.y - half),
                    Pos2::new(bar, center.y + half),
                ],
                stroke,
            );
        }
        Glyph::Shuffle => {
            painter.line_segment(
                [
                    Pos2::new(center.x - half, center.y - half * 0.6),
                    Pos2::new(center.x + half, center.y + half * 0.6),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - half, center.y + half * 0.6),
                    Pos2::new(center.x + half, center.y - half * 0.6),
                ],
                stroke,
            );
        }
        Glyph::Repeat | Glyph::RepeatOne => {
            painter.circle_stroke(center, half * 0.8, stroke);
            if glyph == Glyph::RepeatOne {
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    "1",
                    egui::FontId::proportional(size * 0.6),
                    color,
                );
            }
        }
        Glyph::Heart | Glyph::HeartFilled => {
            let points = vec![
                Pos2::new(center.x, center.y + half * 0.8),
                Pos2::new(center.x - half, center.y - half * 0.1),
                Pos2::new(center.x - half * 0.45, center.y - half * 0.7),
                Pos2::new(center.x, center.y - half * 0.25),
                Pos2::new(center.x + half * 0.45, center.y - half * 0.7),
                Pos2::new(center.x + half, center.y - half * 0.1),
            ];
            if glyph == Glyph::HeartFilled {
                painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
            } else {
                painter.add(egui::Shape::closed_line(points, stroke));
            }
        }
        Glyph::Plus => {
            painter.line_segment(
                [
                    Pos2::new(center.x - half, center.y),
                    Pos2::new(center.x + half, center.y),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y - half),
                    Pos2::new(center.x, center.y + half),
                ],
                stroke,
            );
        }
        Glyph::Folder => {
            let rect = Rect::from_center_size(center, Vec2::new(size, size * 0.78));
            painter.rect_stroke(rect, 2.0, stroke, StrokeKind::Inside);
        }
        Glyph::Search => {
            painter.circle_stroke(
                Pos2::new(center.x - half * 0.2, center.y - half * 0.2),
                half * 0.6,
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + half * 0.25, center.y + half * 0.25),
                    Pos2::new(center.x + half, center.y + half),
                ],
                stroke,
            );
        }
        Glyph::Settings => {
            // Шестерёнка: кольцо, точка в центре и зубцы — не путается с микрофоном.
            painter.circle_stroke(center, half * 0.52, stroke);
            painter.circle_filled(center, half * 0.16, color);
            for step in 0..8 {
                let angle = step as f32 / 8.0 * std::f32::consts::TAU;
                painter.line_segment(
                    [
                        Pos2::new(
                            center.x + angle.cos() * half * 0.72,
                            center.y + angle.sin() * half * 0.72,
                        ),
                        Pos2::new(
                            center.x + angle.cos() * half * 0.98,
                            center.y + angle.sin() * half * 0.98,
                        ),
                    ],
                    Stroke::new(stroke.width * 0.9, color),
                );
            }
        }
        Glyph::List => {
            for index in 0..3 {
                let y = center.y - half * 0.6 + index as f32 * half * 0.6;
                painter.circle_filled(Pos2::new(center.x - half * 0.75, y), size * 0.09, color);
                painter.line_segment(
                    [
                        Pos2::new(center.x - half * 0.45, y),
                        Pos2::new(center.x + half * 0.85, y),
                    ],
                    Stroke::new(stroke.width * 0.8, color),
                );
            }
        }
        Glyph::User => {
            painter.circle_stroke(
                Pos2::new(center.x, center.y - half * 0.35),
                half * 0.42,
                stroke,
            );
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(center.x - half * 0.75, center.y + half * 0.85),
                    Pos2::new(center.x - half * 0.35, center.y + half * 0.2),
                    Pos2::new(center.x + half * 0.35, center.y + half * 0.2),
                    Pos2::new(center.x + half * 0.75, center.y + half * 0.85),
                ],
                stroke,
            ));
        }
        Glyph::Mic => {
            // Капсула микрофона, дужка и ножка — силуэт не похож на шестерёнку.
            let body = Rect::from_center_size(
                Pos2::new(center.x, center.y - half * 0.35),
                Vec2::new(half * 0.62, half * 1.05),
            );
            painter.rect_filled(body, half * 0.32, color);
            let mut arc = Vec::new();
            for step in 0..=12 {
                let angle = std::f32::consts::PI * step as f32 / 12.0;
                arc.push(Pos2::new(
                    center.x - angle.cos() * half * 0.62,
                    center.y - half * 0.1 + angle.sin() * half * 0.55,
                ));
            }
            painter.add(egui::Shape::line(arc, stroke));
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y + half * 0.45),
                    Pos2::new(center.x, center.y + half * 0.9),
                ],
                stroke,
            );
        }
        Glyph::Disc => {
            painter.circle_stroke(center, half * 0.95, stroke);
            painter.circle_stroke(center, half * 0.3, Stroke::new(stroke.width * 0.7, color));
        }
        Glyph::Mini => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::new(size, size * 0.7)),
                2.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - half * 0.2, center.y + half * 0.35),
                    Pos2::new(center.x - half * 0.2, center.y - half * 0.35),
                ],
                stroke,
            );
        }
        Glyph::Expand => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::splat(size * 0.75)),
                2.0,
                stroke,
                StrokeKind::Inside,
            );
        }
        Glyph::Download => {
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y - half),
                    Pos2::new(center.x, center.y + half * 0.35),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - half * 0.6, center.y - half * 0.2),
                    Pos2::new(center.x, center.y + half * 0.4),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + half * 0.6, center.y - half * 0.2),
                    Pos2::new(center.x, center.y + half * 0.4),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - half * 0.8, center.y + half),
                    Pos2::new(center.x + half * 0.8, center.y + half),
                ],
                stroke,
            );
        }
        Glyph::Equalizer => {
            for index in 0..4 {
                let x = center.x - half + size * 0.28 * index as f32;
                let top = center.y - half * (0.9 - 0.35 * (index as f32 % 2.0));
                painter.line_segment(
                    [Pos2::new(x, top), Pos2::new(x, center.y + half * 0.5)],
                    stroke,
                );
            }
        }
        Glyph::Note => {
            painter.circle_filled(
                Pos2::new(center.x - half * 0.35, center.y + half * 0.55),
                size * 0.2,
                color,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - half * 0.15, center.y + half * 0.55),
                    Pos2::new(center.x - half * 0.15, center.y - half * 0.7),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - half * 0.15, center.y - half * 0.7),
                    Pos2::new(center.x + half * 0.6, center.y - half * 0.45),
                ],
                stroke,
            );
        }
    }
}

/// Обрезает текст, чтобы он не наезжал на соседнюю колонку.
pub(crate) fn ellipsize(text: &str, width: f32, size: f32) -> String {
    let limit = (width / (size * 0.55)).max(3.0) as usize;
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let kept: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// Кнопка добавления папки — вынесена, чтобы её могла позвать и шапка, и пустое состояние.
#[allow(dead_code)]
pub fn pick_folder() -> Option<PathBuf> {
    rfd::FileDialog::new().pick_folder()
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn у_каждой_подстраницы_есть_слова_для_поиска() {
        for (tab, pages) in SETTINGS_PAGES.iter().enumerate() {
            assert_eq!(SETTINGS_KEYWORDS[tab].len(), pages.len());
        }
    }

    #[test]
    fn поиск_открывает_подстраницу_фона() {
        assert_eq!(settings_target(1, 0, "градиент"), (0, 1));
        assert_eq!(settings_target(4, 2, "размытие"), (0, 1));
        assert_eq!(settings_target(0, 0, "9 мая"), (0, 0));
    }

    #[test]
    fn поиск_открывает_клавиши_и_аккаунты() {
        assert_eq!(settings_target(0, 0, "клавиши"), (3, 1));
        assert_eq!(settings_target(0, 0, "soundcloud"), (3, 2));
    }

    #[test]
    fn разделы_идут_по_настройкам_и_без_скрытых() {
        let order = vec!["playlists".to_string(), "songs".to_string()];
        let hidden = vec!["albums".to_string()];
        let keys = nav_order(&order, &hidden);
        assert_eq!(keys.first(), Some(&"playlists"));
        assert_eq!(keys.get(1), Some(&"songs"));
        assert!(!keys.contains(&"albums"));
        assert_eq!(keys.len(), 7);
        assert!(keys.contains(&"queue"));
    }

    #[test]
    fn устаревшие_номера_сбрасываются() {
        assert_eq!(settings_target(9, 9, ""), (0, 0));
        assert_eq!(settings_target(0, 1, ""), (0, 1));
        assert_eq!(settings_target(3, 7, ""), (3, 0));
        assert_eq!(settings_target(4, 7, ""), (0, 0));
    }

    #[test]
    fn посторонний_запрос_не_двигает_страницу() {
        assert_eq!(settings_target(1, 0, "zzz"), (1, 0));
    }
}
