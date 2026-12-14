//! Мини-плеер: узкое окно с обложкой, названием и управлением воспроизведением.

use egui::{Align, Layout, Rect, Sense, Ui, Vec2};

use crate::app::{App, View};
use crate::model::{format_duration, Track};
use crate::theme::{px, Palette};
use crate::ui::{ellipsize, icon_button, Glyph};

/// Размер окна в режиме мини-плеера.
pub const SIZE: [f32; 2] = [360.0, 132.0];

/// Возвращает окно к обычному виду.
fn expand(app: &mut App) {
    app.config.mode = "Normal".to_string();
    app.view = View::Songs;
    app.mark_dirty();
}

pub fn draw(app: &mut App, ui: &mut Ui, palette: &Palette) {
    let Some(track) = app.current_track().cloned() else {
        ui.vertical_centered(|ui| {
            ui.add_space(px(50.0));
            ui.label(
                egui::RichText::new("Трек не выбран")
                    .size(px(12.0))
                    .color(palette.muted),
            );
            ui.add_space(px(8.0));
            if ui.button("Развернуть").clicked() {
                expand(app);
            }
        });
        return;
    };

    ui.add_space(px(2.0));
    ui.horizontal(|ui| {
        ui.add_space(px(12.0));
        cover(app, ui, &track, palette);
        ui.add_space(px(10.0));
        ui.vertical(|ui| {
            ui.set_max_width(ui.available_width() - px(30.0));
            ui.label(
                egui::RichText::new(ellipsize(&track.title, px(220.0), 13.0))
                    .size(px(13.0))
                    .strong()
                    .color(palette.text),
            );
            ui.label(
                egui::RichText::new(ellipsize(track.artist_or_unknown(), px(220.0), 11.0))
                    .size(px(11.0))
                    .color(palette.muted),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if icon_button(ui, Glyph::Expand, px(13.0), false, palette).clicked() {
                expand(app);
            }
            // «Закрепить»: мини-плеер остаётся поверх других окон.
            if icon_button(
                ui,
                Glyph::Clip,
                px(13.0),
                app.config.settings.mini_on_top,
                palette,
            )
            .on_hover_text(if app.config.settings.mini_on_top {
                "не держать поверх окон"
            } else {
                "держать поверх окон"
            })
            .clicked()
            {
                app.config.settings.mini_on_top = !app.config.settings.mini_on_top;
                app.mark_dirty();
            }
        });
    });

    // Одна строка: время слева, кнопки по центру, время справа — под ними полоса.
    transport(app, ui, palette);
    progress(app, ui, palette);
}

fn cover(app: &mut App, ui: &mut Ui, track: &Track, palette: &Palette) {
    let key = crate::art::track_key(track.id);
    if track.has_art {
        app.art.ensure(&key, Some(&track.path));
    }
    let side = px(56.0);
    let (area, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    ui.painter().rect_filled(area, px(8.0), palette.card);
    if let Some(texture) = app.art.get(&key) {
        crate::ui::rounded_cover(ui.painter(), area, px(8.0), texture);
    } else {
        ui.painter()
            .circle_filled(area.center(), px(14.0), palette.muted.gamma_multiply(0.3));
    }
}


fn progress(app: &mut App, ui: &mut Ui, palette: &Palette) {
    ui.horizontal(|ui| {
        ui.add_space(px(12.0));
        let width = ui.available_width() - px(12.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, px(14.0)), Sense::click_and_drag());
        let line = Rect::from_center_size(rect.center(), Vec2::new(width, px(4.0)));
        ui.painter()
            .rect_filled(line, px(2.0), palette.muted.gamma_multiply(0.25));
        let total = app.duration_ms.max(1) as f32;
        let played = (app.position_ms as f32 / total).clamp(0.0, 1.0);
        if played > 0.0 {
            let filled = Rect::from_min_size(
                line.min,
                Vec2::new(line.width() * played, line.height()),
            );
            ui.painter().rect_filled(filled, px(2.0), palette.accent);
        }
        if response.clicked() || response.dragged() {
            if let Some(position) = response.interact_pointer_pos() {
                let fraction = ((position.x - line.left()) / line.width()).clamp(0.0, 1.0);
                app.seek((fraction * total) as u64);
            }
        }
    });
}

fn transport(app: &mut App, ui: &mut Ui, palette: &Palette) {
    // Одна строка: «0:05» у левого края, кнопки по центру, «2:33» у правого.
    ui.horizontal(|ui| {
        ui.add_space(px(12.0));
        // Подпись времени выравниваем по центру строки кнопок, иначе она
        // стоит на пару пикселей выше.
        ui.allocate_ui_with_layout(
            Vec2::new(px(32.0), px(34.0)),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    egui::RichText::new(format_duration(app.position_ms))
                        .size(px(10.0))
                        .color(palette.muted),
                );
            },
        );
        let full = ui.available_width();
        let button = px(40.0);
        let controls = button * 3.0;
        ui.add_space(((full - controls - px(46.0)) / 2.0).max(0.0));
        if icon_button(ui, Glyph::Prev, px(15.0), false, palette).clicked() {
            app.prev_track();
        }
        let playing = app.is_playing();
        let glyph = if playing { Glyph::Pause } else { Glyph::Play };
        if icon_button(ui, glyph, px(19.0), playing, palette)
            .on_hover_text("играть / пауза")
            .clicked()
        {
            app.toggle_pause();
        }
        if icon_button(ui, Glyph::Next, px(15.0), false, palette).clicked() {
            app.next_track();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(px(12.0));
            ui.allocate_ui_with_layout(
                Vec2::new(px(32.0), px(34.0)),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.label(
                        egui::RichText::new(format_duration(app.duration_ms))
                            .size(px(10.0))
                            .color(palette.muted),
                    );
                },
            );
        });
    });
}
