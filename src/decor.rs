//! Сезонные украшения фона: снег, сердца, салют, паутина.
//!
//! Всё рисуется по времени кадра, поэтому анимация не требует состояния —
//! достаточно `time`. Движение намеренно медленное: фон не должен отвлекать.

use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2};

/// Какое украшение рисовать.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    None,
    Snow,
    Hearts,
    Victory,
    Web,
}

/// Украшение по настройке и дате.
pub fn kind_for(setting: &str, month: u32, day: u32) -> Kind {
    match setting {
        "Без украшений" => Kind::None,
        "Снег" => Kind::Snow,
        "Сердца" => Kind::Hearts,
        "Салют" => Kind::Victory,
        "Паутина" => Kind::Web,
        _ => {
            if (month == 12 && day >= 25) || (month == 1 && day <= 3) {
                Kind::Snow
            } else if month == 10 && (day == 30 || day == 31) {
                Kind::Web
            } else if month == 2 && (10..=15).contains(&day) {
                Kind::Hearts
            } else if month == 5 && (8..=10).contains(&day) {
                Kind::Victory
            } else {
                Kind::None
            }
        }
    }
}

pub fn paint(kind: Kind, painter: &Painter, rect: Rect, time: f64) {
    match kind {
        Kind::None => {}
        Kind::Snow => snow(painter, rect, time),
        Kind::Hearts => hearts(painter, rect, time),
        Kind::Victory => victory(painter, rect, time),
        Kind::Web => web(painter, rect, time),
    }
}

/// Снежинки падают с разной скоростью и слегка качаются.
fn snow(painter: &Painter, rect: Rect, time: f64) {
    let count = ((rect.width() * rect.height()) / 26_000.0) as usize;
    let color = Color32::from_rgba_unmultiplied(255, 255, 255, 150);
    for index in 0..count.clamp(20, 140) {
        let seed = index as f64 * 12.9898;
        let speed = 12.0 + (seed.sin().abs() * 26.0);
        let drift = (time * 0.4 + seed).sin() * 18.0;
        let x = rect.left() + ((seed * 97.13).fract().abs() as f32 * rect.width()) + drift as f32;
        let y = rect.top() + ((time * speed + seed * 41.7) % rect.height() as f64) as f32;
        let radius = 1.0 + (seed.cos().abs() as f32) * 1.8;
        painter.circle_filled(Pos2::new(x, y), radius, color);
    }
}

/// Сердца медленно поднимаются снизу вверх.
fn hearts(painter: &Painter, rect: Rect, time: f64) {
    let color = Color32::from_rgba_unmultiplied(255, 96, 140, 170);
    for index in 0..14 {
        let seed = index as f64 * 7.31;
        let rise = (time * (9.0 + seed.sin().abs() * 10.0) + seed * 21.0) % (rect.height() as f64 + 60.0);
        let x = rect.left() + ((seed * 53.7).fract().abs() as f32 * rect.width());
        let y = rect.bottom() - rise as f32;
        let size = 5.0 + (seed.cos().abs() as f32) * 5.0;
        heart(painter, Pos2::new(x, y), size, color);
    }
}

fn heart(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let half = size * 0.5;
    let points = vec![
        Pos2::new(center.x, center.y + half),
        Pos2::new(center.x - half, center.y - half * 0.15),
        Pos2::new(center.x - half * 0.5, center.y - half * 0.75),
        Pos2::new(center.x, center.y - half * 0.25),
        Pos2::new(center.x + half * 0.5, center.y - half * 0.75),
        Pos2::new(center.x + half, center.y - half * 0.15),
    ];
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

/// Салют: три залпа по три вспышки, каждый вспыхивает и гаснет.
fn victory(painter: &Painter, rect: Rect, time: f64) {
    let volleys = 3.0;
    let period = 2.6;
    let palette = [
        Color32::from_rgb(255, 214, 102),
        Color32::from_rgb(255, 122, 90),
        Color32::from_rgb(140, 200, 255),
    ];
    for volley in 0..volleys as usize {
        let start = (time / period) as f64 - volley as f64 * 0.35;
        let phase = (start * period) % period;
        let progress = (phase / 1.4).clamp(0.0, 1.0) as f32;
        if progress <= 0.0 || progress >= 1.0 {
            continue;
        }
        let base = Pos2::new(
            rect.left() + rect.width() * (0.25 + 0.25 * volley as f32),
            rect.top() + rect.height() * 0.28,
        );
        let radius = 12.0 + progress * 70.0;
        let fade = (1.0 - progress).powf(1.6);
        let color = palette[volley % palette.len()].gamma_multiply(fade);
        for ray in 0..10 {
            let angle = ray as f32 / 10.0 * std::f32::consts::TAU;
            let from = Pos2::new(
                base.x + angle.cos() * radius * 0.55,
                base.y + angle.sin() * radius * 0.55,
            );
            let to = Pos2::new(base.x + angle.cos() * radius, base.y + angle.sin() * radius);
            painter.line_segment([from, to], Stroke::new(1.6, color));
        }
    }
}

/// Паутина по углам и пара глаз в темноте.
fn web(painter: &Painter, rect: Rect, time: f64) {
    let color = Color32::from_rgba_unmultiplied(210, 210, 220, 70);
    let corner = Pos2::new(rect.right(), rect.top());
    let radius = rect.height().min(rect.width()) * 0.55;
    for spoke in 0..6 {
        let angle = std::f32::consts::FRAC_PI_2 + spoke as f32 * 0.16;
        painter.line_segment(
            [corner, Pos2::new(corner.x - angle.cos() * radius, corner.y + angle.sin() * radius)],
            Stroke::new(1.0, color),
        );
    }
    for ring in 1..4 {
        let r = radius * ring as f32 / 4.0;
        let mut points = Vec::new();
        for spoke in 0..=6 {
            let angle = std::f32::consts::FRAC_PI_2 + spoke as f32 * 0.16;
            points.push(Pos2::new(corner.x - angle.cos() * r, corner.y + angle.sin() * r));
        }
        painter.add(egui::Shape::line(points, Stroke::new(0.8, color)));
    }

    let blink = ((time * 1.3).sin() * 0.5 + 0.5) as f32;
    let eye_color = Color32::from_rgba_unmultiplied(255, 140, 60, (60.0 + 180.0 * blink) as u8);
    for side in [-1.0f32, 1.0] {
        let center = Pos2::new(
            rect.left() + rect.width() * (0.5 + 0.12 * side),
            rect.top() + rect.height() * 0.35,
        );
        painter.circle_filled(center, 3.0, eye_color);
    }
}

/// Плавный переход между двумя цветами по вертикали.
///
/// Рисуется одним четырёхугольником с цветами в вершинах: интерполяцию делает
/// видеокарта, поэтому полос (бандинга) нет, а кадр стоит те же две сотни
/// треугольников, что и раньше. Шейдер wgpu здесь недоступен: проект
/// собирается только с рендерером glow, wgpu из него выпилен.
pub fn vertical_gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32, _bands: usize) {
    vertical_gradient_dir(painter, rect, top, bottom, false);
}

/// Плавные волны: изогнутые ленты, которые пересекаются и тают к краям.
/// Поле волн: считается в четверти разрешения с гауссовым профилем ленты
/// и размывается, поэтому на экране нет ступенек и мешанины линий.
pub fn waves_image(
    width: u32,
    height: u32,
    accent: Color32,
    strength: f32,
    smooth: u32,
) -> egui::ColorImage {
    let scale = 3u32;
    let w = (width / scale).max(48);
    let h = (height / scale).max(48);
    let mut field = vec![0f32; (w * h) as usize];

    let ribbons = [
        (0.30f32, 0.10f32, 0.45f32, -0.18f32, 0.0f32, 26f32, 0.014f32),
        (0.40, 0.13, 0.70, 0.22, 1.1, 30.0, 0.020),
        (0.50, 0.09, 0.52, -0.24, 2.2, 34.0, 0.016),
        (0.58, 0.14, 0.85, 0.18, 3.5, 30.0, 0.024),
        (0.68, 0.11, 0.60, -0.14, 4.4, 38.0, 0.018),
        (0.78, 0.15, 0.90, 0.26, 5.1, 36.0, 0.028),
        (0.90, 0.10, 0.55, -0.20, 6.2, 44.0, 0.020),
    ];

    for (level, amplitude, frequency, slope, phase, alpha, thin) in ribbons {
        for x in 0..w {
            let t = x as f32 / w as f32;
            let wave = (t * std::f32::consts::TAU * frequency + phase).sin()
                + (t * std::f32::consts::TAU * frequency * 2.3 + phase * 1.7).sin() * 0.35;
            let center = (level + slope * (t - 0.5) + wave * amplitude) * h as f32;
            let taper = (std::f32::consts::PI * t).sin().max(0.05).powf(0.7);
            let thickness = (thin * taper * h as f32).max(1.0);
            let daylight = 0.35 + 0.65 * level;
            let amount = alpha * daylight * strength;
            let from = (center - thickness * 3.0).max(0.0) as u32;
            let to = ((center + thickness * 3.0) as i32).clamp(0, h as i32 - 1) as u32;
            for y in from..=to {
                let distance = (y as f32 - center) / thickness;
                field[(y * w + x) as usize] += amount * (-distance * distance * 0.9).exp();
            }
        }
    }

    // Размытие: два прохода по горизонтали и вертикали, радиус от «сглаживания».
    let radius = 1 + smooth.min(100) / 45;
    for _ in 0..2 {
        field = blur_axis(&field, w, h, radius as i32, true);
        field = blur_axis(&field, w, h, radius as i32, false);
    }

    let mut pixels = Vec::with_capacity((w * h) as usize);
    for value in field {
        let alpha = value.clamp(0.0, 255.0) as u8;
        pixels.push(egui::Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            alpha,
        ));
    }
    egui::ColorImage {
        size: [w as usize, h as usize],
        pixels,
        source_size: egui::vec2(w as f32, h as f32),
    }
}

/// Размытие по одной оси: простой бегущей суммой, без весов.
fn blur_axis(field: &[f32], w: u32, h: u32, radius: i32, horizontal: bool) -> Vec<f32> {
    let mut out = vec![0f32; field.len()];
    let (outer, inner) = if horizontal { (h, w) } else { (w, h) };
    for a in 0..outer {
        for b in 0..inner {
            let mut sum = 0f32;
            let mut count = 0f32;
            for offset in -radius..=radius {
                let position = b as i32 + offset;
                if position < 0 || position >= inner as i32 {
                    continue;
                }
                let index = if horizontal {
                    a * w + position as u32
                } else {
                    position as u32 * w + a
                };
                sum += field[index as usize];
                count += 1.0;
            }
            let index = if horizontal { a * w + b } else { b * w + a };
            out[index as usize] = sum / count.max(1.0);
        }
    }
    out
}

/// Слабое изумрудное свечение у самого низа окна.
pub fn glow_bottom(painter: &Painter, rect: Rect, accent: Color32) {
    for (step, alpha) in [14u8, 9, 5].iter().enumerate() {
        let grow = rect.height() * 0.035 * step as f32;
        let band = Rect::from_min_max(
            egui::pos2(rect.left(), rect.bottom() - rect.height() * 0.10 - grow),
            egui::pos2(rect.right(), rect.bottom() + grow * 0.4),
        );
        painter.rect_filled(
            band,
            rect.height() * 0.5,
            accent.linear_multiply(*alpha as f32 / 255.0),
        );
    }
}

/// Тот же градиент, но с выбором направления: сверху вниз или по диагонали.
pub fn vertical_gradient_dir(painter: &Painter, rect: Rect, top: Color32, bottom: Color32, diagonal: bool) {
    let mut mesh = egui::Mesh::default();
    if diagonal {
        mesh.colored_vertex(rect.left_top(), top);
        mesh.colored_vertex(rect.right_top(), bottom.gamma_multiply(0.85));
    } else {
        mesh.colored_vertex(rect.left_top(), top);
        mesh.colored_vertex(rect.right_top(), top);
    }
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seasons_pick_the_right_decoration() {
        assert_eq!(kind_for("Авто", 12, 31), Kind::Snow);
        assert_eq!(kind_for("Авто", 1, 2), Kind::Snow);
        assert_eq!(kind_for("Авто", 10, 31), Kind::Web);
        assert_eq!(kind_for("Авто", 2, 14), Kind::Hearts);
        assert_eq!(kind_for("Авто", 5, 9), Kind::Victory);
        assert_eq!(kind_for("Авто", 7, 4), Kind::None);
    }

    #[test]
    fn explicit_setting_wins_over_date() {
        assert_eq!(kind_for("Без украшений", 12, 31), Kind::None);
        assert_eq!(kind_for("Сердца", 7, 4), Kind::Hearts);
    }
}

/// Готовит фон: уменьшает картинку до разумного размера и размывает её.
/// Большие фото (4К и выше) иначе размываются секундами и съедают память.
pub fn background_image(image: &image::DynamicImage, blur: f32) -> image::RgbaImage {
    const MAX_SIDE: f32 = 1600.0;
    let width = image.width() as f32;
    let height = image.height() as f32;
    let scale = (MAX_SIDE / width.max(height)).min(1.0);
    let small = if scale < 1.0 {
        image.resize(
            (width * scale).max(1.0) as u32,
            (height * scale).max(1.0) as u32,
            image::imageops::FilterType::Triangle,
        )
    } else {
        image.clone()
    };
    if blur > 0.5 {
        image::imageops::blur(&small, blur * 0.5)
    } else {
        small.to_rgba8()
    }
}

#[cfg(test)]
mod background_tests {
    use super::*;

    #[test]
    fn фон_уменьшается_и_размывается() {
        let mut image = image::RgbaImage::from_pixel(3300, 100, image::Rgba([0, 0, 0, 255]));
        image.put_pixel(1650, 50, image::Rgba([255, 255, 255, 255]));
        let photo = image::DynamicImage::ImageRgba8(image);

        let sharp = background_image(&photo, 0.0);
        assert!((1500..=1600).contains(&sharp.width()));
        assert!(sharp.height() <= 48);

        let blurred = background_image(&photo, 20.0);
        assert!(blurred.width() < 1700);
        // Белая точка размазалась по соседям: центр уже не 255.
        let center = blurred.width() / 2;
        assert!(blurred.get_pixel(center, 24)[0] < 255);
        // Дальний край остался чёрным.
        assert_eq!(blurred.get_pixel(2, 2)[0], 0);
    }
}
