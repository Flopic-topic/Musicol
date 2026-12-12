//! Интерфейс: шапка, разделы библиотеки, список треков и транспорт.

use std::path::PathBuf;

use egui::{Align, Color32, Layout, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::app::{App, View};
use crate::columns;
use crate::model::{format_duration, Track};
use crate::theme::{self, px, Palette};

/// Значки транспорта и панелей. Рисуются кодом, без картинок.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Glyph {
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
    Note,
}

pub fn draw(app: &mut App, ui: &mut Ui) {
    let palette = theme::palette();
    ui.painter().rect_filled(ui.max_rect(), 0.0, palette.bg);

    egui::Panel::top("musicol-top")
        .frame(egui::Frame::NONE)
        .exact_size(px(56.0))
        .show_inside(ui, |ui| top_bar(app, ui, &palette));

    egui::Panel::bottom("musicol-bottom")
        .frame(egui::Frame::NONE)
        .exact_size(px(76.0))
        .show_inside(ui, |ui| transport(app, ui, &palette));

    egui::Panel::left("musicol-nav")
        .frame(egui::Frame::NONE)
        .exact_size(px(theme::settings().sidebar_width))
        .resizable(false)
        .show_inside(ui, |ui| sidebar(app, ui, &palette));

    egui::CentralPanel::no_frame().show_inside(ui, |ui| content(app, ui, &palette));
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

        let width = px(280.0);
        ui.allocate_ui(Vec2::new(width, px(32.0)), |ui| {
            let field = egui::TextEdit::singleline(&mut app.search)
                .hint_text("Поиск по названию, исполнителю, альбому")
                .desired_width(width);
            ui.add(field);
        });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(px(16.0));
            if icon_button(ui, Glyph::Settings, px(18.0), app.view == View::Settings, palette)
                .clicked()
            {
                app.view = if app.view == View::Settings {
                    View::Songs
                } else {
                    View::Settings
                };
            }
            if icon_button(ui, Glyph::Plus, px(18.0), false, palette).clicked() {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    app.add_folder(folder);
                }
            }
            if !app.status.is_empty() {
                ui.label(
                    egui::RichText::new(&app.status)
                        .size(px(11.0))
                        .color(palette.muted),
                );
            }
        });
    });
}

fn sidebar(app: &mut App, ui: &mut Ui, palette: &Palette) {
    ui.add_space(px(8.0));
    let items: [(View, Glyph, &str); 7] = [
        (View::Queue, Glyph::Note, "Очередь"),
        (View::Songs, Glyph::Note, "Все треки"),
        (View::Favorites, Glyph::Heart, "Избранное"),
        (View::Folders, Glyph::Folder, "Папки"),
        (View::Albums, Glyph::Note, "Альбомы"),
        (View::Artists, Glyph::Note, "Исполнители"),
        (View::Playlists, Glyph::Plus, "Плейлисты"),
    ];
    for (view, glyph, label) in items {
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
}

fn nav_item(ui: &mut Ui, glyph: Glyph, label: &str, active: bool, palette: &Palette) -> Response {
    let height = px(38.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let background = if active {
        palette.card
    } else if response.hovered() {
        palette.card.gamma_multiply(0.6)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect.shrink2(Vec2::new(px(8.0), 0.0)), px(8.0), background);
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
    match app.view.clone() {
        View::Folders => folders_view(app, ui, palette),
        View::Albums => albums_view(app, ui, palette),
        View::Artists => artists_view(app, ui, palette),
        View::Playlists => playlists_view(app, ui, palette),
        View::Settings => settings_view(app, ui, palette),
        _ => tracks_view(app, ui, palette),
    }
}

fn page_header(app: &App, ui: &mut Ui, palette: &Palette) {
    ui.add_space(px(8.0));
    ui.horizontal(|ui| {
        ui.add_space(px(16.0));
        ui.label(
            egui::RichText::new(app.view.title())
                .size(px(22.0))
                .strong()
                .color(palette.text),
        );
        let count = app.visible_tracks().len();
        if count > 0 {
            ui.label(
                egui::RichText::new(format!("{count}"))
                    .size(px(12.0))
                    .color(palette.muted),
            );
        }
    });
    ui.add_space(px(6.0));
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
    let row_height = px(settings.row_height.max(28.0));
    let available = (ui.available_width() - px(24.0)).max(px(120.0));
    let layout = columns::layout(available, &settings.columns);

    let mut play: Option<i64> = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, row_height, tracks.len(), |ui, range| {
            for index in range {
                let track = &tracks[index];
                let playing = app.playing == Some(track.id);
                if track_row(ui, track, &layout, row_height, playing, palette) {
                    play = Some(track.id);
                }
            }
        });
    if let Some(track_id) = play {
        app.play_track(track_id, &ids);
    }
}

/// Одна строка списка. `true`, если по ней кликнули для запуска.
fn track_row(
    ui: &mut Ui,
    track: &Track,
    layout: &columns::Layout,
    row_height: f32,
    playing: bool,
    palette: &Palette,
) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, row_height), Sense::click());
    if playing {
        ui.painter().rect_filled(
            rect.shrink2(Vec2::new(px(8.0), 0.0)),
            px(6.0),
            palette.card,
        );
    } else if response.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(Vec2::new(px(8.0), 0.0)),
            px(6.0),
            palette.card.gamma_multiply(0.5),
        );
    }

    let text_color = if playing { palette.accent } else { palette.text };
    let font = egui::FontId::proportional(px(13.0));

    if let Some(left) = layout.left_of("cover") {
        let center = Pos2::new(rect.left() + left + px(16.0), rect.center().y);
        draw_glyph(ui.painter(), center, px(14.0), Glyph::Note, palette.muted);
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
        ui.painter().text(
            Pos2::new(rect.left() + left, rect.center().y),
            egui::Align2::LEFT_CENTER,
            ellipsize(&value, width - px(12.0), 13.0),
            font.clone(),
            color,
        );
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
            Some(bitrate) => format!("{bitrate} кбит/с"),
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
    response.clicked()
}

fn empty_state(app: &App, ui: &mut Ui, palette: &Palette) {
    ui.add_space(px(40.0));
    ui.vertical_centered(|ui| {
        let text = if app.folders().is_empty() {
            "Библиотека пуста. Кнопка «+» в шапке добавит папку с музыкой."
        } else if crate::sync::lock(&app.scan).found > 0 {
            "Идёт сканирование…"
        } else {
            "Ничего не найдено."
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
        if response.clicked() {
            app.view = View::FolderDetail(folder.id);
        }
    }
}

fn albums_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    page_header(app, ui, palette);
    let albums: Vec<(String, String, String, usize)> = app
        .albums
        .iter()
        .map(|album| {
            (
                album.key.clone(),
                album.title.clone(),
                album.artist.clone(),
                album.track_ids.len(),
            )
        })
        .collect();
    if albums.is_empty() {
        empty_state(app, ui, palette);
        return;
    }
    for (key, title, artist, count) in albums {
        let height = px(40.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        if response.hovered() {
            ui.painter()
                .rect_filled(rect.shrink2(Vec2::new(px(8.0), 0.0)), px(6.0), palette.card);
        }
        ui.painter().text(
            Pos2::new(rect.left() + px(16.0), rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(px(14.0)),
            palette.text,
        );
        ui.painter().text(
            Pos2::new(rect.center().x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            artist,
            egui::FontId::proportional(px(12.0)),
            palette.muted,
        );
        ui.painter().text(
            Pos2::new(rect.right() - px(16.0), rect.center().y),
            egui::Align2::RIGHT_CENTER,
            format!("{count}"),
            egui::FontId::proportional(px(12.0)),
            palette.muted,
        );
        if response.clicked() {
            app.view = View::AlbumDetail(key);
        }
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
    for (name, tracks, albums) in artists {
        let height = px(38.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        if response.hovered() {
            ui.painter()
                .rect_filled(rect.shrink2(Vec2::new(px(8.0), 0.0)), px(6.0), palette.card);
        }
        ui.painter().text(
            Pos2::new(rect.left() + px(16.0), rect.center().y),
            egui::Align2::LEFT_CENTER,
            name.clone(),
            egui::FontId::proportional(px(14.0)),
            palette.text,
        );
        ui.painter().text(
            Pos2::new(rect.right() - px(16.0), rect.center().y),
            egui::Align2::RIGHT_CENTER,
            format!("{tracks} / {albums} альб."),
            egui::FontId::proportional(px(12.0)),
            palette.muted,
        );
        if response.clicked() {
            app.view = View::ArtistDetail(name);
        }
    }
}

fn playlists_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    page_header(app, ui, palette);
    let playlists = app.playlists_snapshot();
    if playlists.is_empty() {
        ui.add_space(px(20.0));
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            if ui.button("Новый плейлист").clicked() {
                app.create_playlist("Новый плейлист");
            }
        });
        return;
    }
    for (id, name, count) in playlists {
        let height = px(38.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        if response.hovered() {
            ui.painter()
                .rect_filled(rect.shrink2(Vec2::new(px(8.0), 0.0)), px(6.0), palette.card);
        }
        ui.painter().text(
            Pos2::new(rect.left() + px(16.0), rect.center().y),
            egui::Align2::LEFT_CENTER,
            name,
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
        if response.clicked() {
            app.view = View::PlaylistDetail(id);
        }
    }
}

fn settings_view(app: &mut App, ui: &mut Ui, palette: &Palette) {
    page_header(app, ui, palette);
    let mut settings = theme::settings();
    let mut changed = false;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(px(8.0));
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            ui.label("Стиль");
            let mut style = settings.style.clone();
            egui::ComboBox::from_id_salt("style")
                .selected_text(style.clone())
                .show_ui(ui, |ui| {
                    for name in ["Изумруд", "Полночь", "Графит", "Вишня", "Песок"] {
                        if ui.selectable_value(&mut style, name.to_string(), name).clicked() {
                            changed = true;
                        }
                    }
                });
            settings.style = style;
        });
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            ui.label("Высота строки");
            changed |= ui
                .add(egui::Slider::new(&mut settings.row_height, 28.0..=72.0))
                .changed();
        });
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            ui.label("Буфер звука, мс");
            changed |= ui
                .add(egui::Slider::new(&mut settings.audio_buffer_ms, 20..=400))
                .changed();
        });
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            changed |= ui
                .checkbox(&mut settings.start_in_tray, "Свёрнутым в трей при запуске")
                .changed();
        });
        ui.add_space(px(12.0));
        ui.horizontal(|ui| {
            ui.add_space(px(16.0));
            ui.label(
                egui::RichText::new(format!("Файлы: {}", crate::app::data_dir().display()))
                    .size(px(11.0))
                    .color(palette.muted),
            );
        });
    });
    if changed {
        theme::apply(&settings);
        app.config.settings = settings;
        app.mark_dirty();
    }
}

fn transport(app: &mut App, ui: &mut Ui, palette: &Palette) {
    ui.add_space(px(6.0));
    let palette = *palette;
    let settings = theme::settings();

    let mut position = app.position_ms as f32 / 1000.0;
    let duration = (app.duration_ms as f32 / 1000.0).max(0.1);

    ui.horizontal(|ui| {
        ui.add_space(px(20.0));

        let title = app
            .queue
            .current()
            .map(|item| format!("{} — {}", item.artist, item.title))
            .unwrap_or_else(|| "Ничего не играет".to_string());
        ui.allocate_ui(Vec2::new(px(220.0), px(52.0)), |ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(ellipsize(&title, px(210.0), 12.0))
                        .size(px(12.0))
                        .color(if app.playing.is_some() {
                            palette.text
                        } else {
                            palette.muted
                        }),
                );
                ui.label(
                    egui::RichText::new(format_duration(app.position_ms))
                        .size(px(11.0))
                        .color(palette.muted),
                );
            });
        });

        if icon_button(ui, Glyph::Prev, px(16.0), false, &palette).clicked() {
            app.prev_track();
        }
        let playing = app.is_playing();
        let glyph = if playing { Glyph::Pause } else { Glyph::Play };
        if icon_button(ui, glyph, px(22.0), playing, &palette).clicked() {
            app.toggle_pause();
        }
        if icon_button(ui, Glyph::Next, px(16.0), false, &palette).clicked() {
            app.next_track();
        }
        if icon_button(
            ui,
            Glyph::Shuffle,
            px(15.0),
            app.queue.shuffle,
            &palette,
        )
        .clicked()
        {
            app.toggle_shuffle();
        }
        let repeat_glyph = if app.config.repeat == crate::model::RepeatMode::One {
            Glyph::RepeatOne
        } else {
            Glyph::Repeat
        };
        if icon_button(
            ui,
            repeat_glyph,
            px(15.0),
            app.config.repeat != crate::model::RepeatMode::Off,
            &palette,
        )
        .clicked()
        {
            app.cycle_repeat();
        }

        ui.add_space(px(10.0));
        let seek = ui.add_sized(
            Vec2::new((ui.available_width() - px(200.0)).max(px(120.0)), px(20.0)),
            egui::Slider::new(&mut position, 0.0..=duration).show_value(false),
        );
        if seek.changed() {
            app.seek((position * 1000.0) as u64);
        }
        ui.label(
            egui::RichText::new(format!(
                "{} / {}",
                format_duration(app.position_ms),
                format_duration(app.duration_ms)
            ))
            .size(px(11.0))
            .color(palette.muted),
        );

        ui.add_space(px(8.0));
        let mut volume = app.volume;
        let slider = ui.add_sized(
            Vec2::new(px(90.0), px(20.0)),
            egui::Slider::new(&mut volume, 0.0..=1.0).show_value(false),
        );
        if slider.changed() {
            app.set_volume(volume);
        }
        let _ = settings;
    });
}

fn icon_button(ui: &mut Ui, glyph: Glyph, size: f32, active: bool, palette: &Palette) -> Response {
    let side = px(30.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(side, side), Sense::click());
    if response.hovered() {
        ui.painter().circle_filled(
            rect.center(),
            side * 0.42,
            palette.card.gamma_multiply(0.8),
        );
    }
    let color = if active { palette.accent } else { palette.text };
    draw_glyph(ui.painter(), rect.center(), size, glyph, color);
    response
}

fn draw_glyph(painter: &egui::Painter, center: Pos2, size: f32, glyph: Glyph, color: Color32) {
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
        Glyph::Prev | Glyph::Next => {
            let direction = if glyph == Glyph::Next { 1.0 } else { -1.0 };
            let points = vec![
                Pos2::new(center.x + direction * half * 0.8, center.y - half),
                Pos2::new(center.x + direction * half * 0.8, center.y + half),
                Pos2::new(center.x - direction * half * 0.7, center.y),
            ];
            painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
            painter.line_segment(
                [
                    Pos2::new(center.x + direction * half, center.y - half),
                    Pos2::new(center.x + direction * half, center.y + half),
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
            painter.circle_stroke(center, half * 0.55, stroke);
            painter.circle_stroke(center, half * 0.95, Stroke::new(stroke.width * 0.6, color));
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
fn ellipsize(text: &str, width: f32, size: f32) -> String {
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
