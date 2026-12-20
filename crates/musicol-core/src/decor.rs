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
/// Позиции остановок градиента: равномерно от 0 до 1.
pub fn stop_positions(count: usize) -> Vec<f32> {
    if count <= 1 {
        return vec![0.0];
    }
    (0..count)
        .map(|index| index as f32 / (count - 1) as f32)
        .collect()
}

/// Цвет в точке t: линейная интерполяция между соседними остановками.
pub fn sample_stops(stops: &[(Color32, f32)], t: f32) -> Color32 {
    if stops.is_empty() {
        return Color32::TRANSPARENT;
    }
    let t = t.clamp(0.0, 1.0);
    for pair in stops.windows(2) {
        let (left, start) = pair[0];
        let (right, end) = pair[1];
        if t <= end || (end - start).abs() < f32::EPSILON {
            let span = (end - start).max(f32::EPSILON);
            let local = ((t - start) / span).clamp(0.0, 1.0);
            return left.lerp_to_gamma(right, local);
        }
    }
    stops[stops.len() - 1].0
}

/// Рисует градиент одним мешем: цвет задаётся в вершинах, поэтому переход
/// непрерывный, без видимых полос.
pub fn paint_gradient(
    painter: &Painter,
    rect: Rect,
    stops: &[(Color32, f32)],
    angle_deg: f32,
    radial: bool,
    strength: f32,
) {
    if stops.len() < 2 || rect.width() < 1.0 {
        return;
    }
    let strength = strength.clamp(0.0, 1.0);
    let mut mesh = egui::Mesh::default();

    if radial {
        let center = rect.center();
        let radius_x = rect.width() * 0.75;
        let radius_y = rect.height() * 0.85;
        let rings = 24;
        let segments = 64;
        let mut previous: Vec<u32> = Vec::new();
        for ring in 0..=rings {
            let t = ring as f32 / rings as f32;
            let color = sample_stops(stops, t).gamma_multiply(strength);
            let mut current: Vec<u32> = Vec::with_capacity(segments + 1);
            for segment in 0..=segments {
                let angle = segment as f32 / segments as f32 * std::f32::consts::TAU;
                let point = egui::pos2(
                    center.x + angle.cos() * radius_x * t,
                    center.y + angle.sin() * radius_y * t,
                );
                current.push(mesh.vertices.len() as u32);
                mesh.colored_vertex(point, color);
            }
            if ring > 0 {
                for segment in 0..segments {
                    let a = previous[segment];
                    let b = previous[segment + 1];
                    let c = current[segment];
                    let d = current[segment + 1];
                    mesh.add_triangle(a, b, c);
                    mesh.add_triangle(b, c, d);
                }
            }
            previous = current;
        }
        painter.add(egui::Shape::mesh(mesh));
        return;
    }

    let angle = angle_deg.to_radians();
    let direction = egui::vec2(angle.sin(), angle.cos());
    let across = egui::vec2(-direction.y, direction.x);
    // Полная длина вдоль направления и поперёк него: меш всегда накрывает весь прямоугольник.
    let along = rect.width() * direction.x.abs() + rect.height() * direction.y.abs() + 4.0;
    let across_span = rect.width() * across.x.abs() + rect.height() * across.y.abs() + 8.0;
    let center = rect.center();
    let steps = 32;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let color = sample_stops(stops, t).gamma_multiply(strength);
        let offset = (t - 0.5) * along;
        let start = center + direction * offset - across * (across_span * 0.5);
        let finish = center + direction * offset + across * (across_span * 0.5);
        mesh.colored_vertex(start, color);
        mesh.colored_vertex(finish, color);
    }
    for step in 0..steps {
        let index = step as u32 * 2;
        mesh.add_triangle(index, index + 1, index + 2);
        mesh.add_triangle(index + 1, index + 2, index + 3);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Главный цвет обложки: самый насыщенный оттенок, взвешенный по площади.
/// Серые и почти чёрные картинки не годятся — тогда `None`.
pub fn dominant_color(bytes: &[u8]) -> Option<Color32> {
    let image = image::load_from_memory(bytes).ok()?.to_rgb8();
    let small = image::imageops::resize(&image, 32, 32, image::imageops::FilterType::Triangle);
    let mut buckets = [(0f32, 0f32, 0f32, 0f32); 12];
    let mut energy = 0f32;
    let mut counted = 0f32;
    for pixel in small.pixels() {
        let red = pixel[0] as f32 / 255.0;
        let green = pixel[1] as f32 / 255.0;
        let blue = pixel[2] as f32 / 255.0;
        let max = red.max(green).max(blue);
        let min = red.min(green).min(blue);
        let value = max;
        if value < 0.08 {
            continue;
        }
        let saturation = if max > 0.0 { (max - min) / max } else { 0.0 };
        if saturation < 0.3 || value < 0.2 {
            continue;
        }
        let hue = if (max - min).abs() < f32::EPSILON {
            0.0
        } else if (max - red).abs() < f32::EPSILON {
            ((green - blue) / (max - min)).rem_euclid(6.0)
        } else if (max - green).abs() < f32::EPSILON {
            (blue - red) / (max - min) + 2.0
        } else {
            (red - green) / (max - min) + 4.0
        };
        let index = (((hue / 6.0) * 12.0) as usize).min(11);
        // Насыщенность важнее яркости: серые и белёсые пиксели почти не весят.
        let weight = saturation * value;
        energy += weight;
        counted += 1.0;
        let bucket = &mut buckets[index];
        bucket.0 += weight;
        bucket.1 += red * weight;
        bucket.2 += green * weight;
        bucket.3 += blue * weight;
    }
    let best = buckets
        .iter()
        .max_by(|left, right| left.0.partial_cmp(&right.0).unwrap_or(std::cmp::Ordering::Equal))?;
    // Если почти вся картинка серая, оттенок брать неоткуда.
    if counted > 0.0 && energy / counted < 0.01 {
        return None;
    }
    if best.0 < 1.5 {
        return None;
    }
    let color = Color32::from_rgb(
        (best.1 / best.0 * 255.0).clamp(0.0, 255.0) as u8,
        (best.2 / best.0 * 255.0).clamp(0.0, 255.0) as u8,
        (best.3 / best.0 * 255.0).clamp(0.0, 255.0) as u8,
    );
    Some(lift_color(color))
}

/// Поднимает тусклый оттенок до читаемого: иначе градиент будет почти чёрным.
fn lift_color(color: Color32) -> Color32 {
    let (red, green, blue) = (
        color.r() as f32 / 255.0,
        color.g() as f32 / 255.0,
        color.b() as f32 / 255.0,
    );
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let value = max;
    let saturation = if max > 0.0 { (max - min) / max } else { 0.0 };
    // Насыщенность не ниже 0.35, яркость — в пределах 0.45..0.8.
    let target_value = value.clamp(0.62, 0.85);
    let scale = if value > 0.001 { target_value / value } else { 1.0 };
    let mut red = (red * scale).clamp(0.0, 1.0);
    let mut green = (green * scale).clamp(0.0, 1.0);
    let mut blue = (blue * scale).clamp(0.0, 1.0);
    if saturation < 0.45 && max > 0.0 {
        let gray = (red + green + blue) / 3.0;
        let push = (0.45 - saturation) * 1.2;
        red = (red + (red - gray) * push + push * 0.15).clamp(0.0, 1.0);
        green = (green + (green - gray) * push).clamp(0.0, 1.0);
        blue = (blue + (blue - gray) * push).clamp(0.0, 1.0);
    }
    Color32::from_rgb(
        (red * 255.0) as u8,
        (green * 255.0) as u8,
        (blue * 255.0) as u8,
    )
}

/// Градиент как картинка — нужен там, где его надо нарисовать со скруглением.
pub fn gradient_image(
    width: u32,
    height: u32,
    stops: &[(Color32, f32)],
    angle_deg: f32,
    radial: bool,
) -> egui::ColorImage {
    let w = width.clamp(8, 2000);
    let h = height.clamp(8, 2000);
    let mut pixels = Vec::with_capacity((w * h) as usize);
    let angle = angle_deg.to_radians();
    let direction = egui::vec2(angle.sin(), angle.cos());
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
    let along = (w as f32 * direction.x.abs() + h as f32 * direction.y.abs()).max(1.0);
    let radius = ((w as f32 * 0.5).powi(2) + (h as f32 * 0.5).powi(2)).sqrt();
    for y in 0..h {
        for x in 0..w {
            let t = if radial {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                ((dx * dx + dy * dy).sqrt() / radius).clamp(0.0, 1.0)
            } else {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                ((dx * direction.x + dy * direction.y) / along + 0.5).clamp(0.0, 1.0)
            };
            pixels.push(sample_stops(stops, t));
        }
    }
    egui::ColorImage {
        size: [w as usize, h as usize],
        pixels,
        source_size: egui::vec2(w as f32, h as f32),
    }
}

/// Поле волн: тонкие ленты с гладким краем считаются сразу в пикселях экрана./// Поле волн: тонкие ленты с гладким краем считаются сразу в пикселях экрана.
/// Размытия нет вовсе — профиль ленты гауссов, поэтому ступенек не бывает.
pub struct WaveStyle {
    /// Сколько лент рисовать.
    pub count: u8,
    /// Толщина, проценты от базовой.
    pub thickness: u16,
    /// Прозрачность, проценты.
    pub opacity: u8,
    /// Фаза движения: 0 — стоят на месте.
    pub phase: f32,
    pub color: Option<Color32>,
}

impl Default for WaveStyle {
    fn default() -> Self {
        Self {
            count: 7,
            thickness: 100,
            opacity: 100,
            phase: 0.0,
            color: None,
        }
    }
}

pub fn waves_image(
    width: u32,
    height: u32,
    accent: Color32,
    strength: f32,
    smooth: u32,
    style: &WaveStyle,
) -> egui::ColorImage {
    let w = width.clamp(64, 2600);
    let h = height.clamp(64, 1600);
    let mut field = vec![0f32; (w * h) as usize];

    // Уровень, амплитуда, частота, наклон, сдвиг, яркость, толщина.
    let base = [
        (0.30f32, 0.10f32, 0.45f32, -0.18f32, 0.0f32, 78f32, 0.007f32),
        (0.40, 0.13, 0.70, 0.22, 1.1, 92.0, 0.010),
        (0.50, 0.09, 0.52, -0.24, 2.2, 104.0, 0.008),
        (0.58, 0.14, 0.85, 0.18, 3.5, 96.0, 0.012),
        (0.68, 0.11, 0.60, -0.14, 4.4, 108.0, 0.009),
        (0.78, 0.15, 0.90, 0.26, 5.1, 100.0, 0.013),
        (0.90, 0.10, 0.55, -0.20, 6.2, 120.0, 0.010),
        (0.22, 0.08, 0.38, 0.16, 1.7, 66.0, 0.006),
        (0.36, 0.12, 0.78, -0.10, 2.9, 84.0, 0.009),
        (0.62, 0.10, 0.66, 0.24, 3.8, 90.0, 0.008),
        (0.84, 0.13, 0.48, -0.26, 5.6, 106.0, 0.011),
        (0.94, 0.09, 1.10, 0.12, 6.8, 112.0, 0.007),
    ];
    let count = (style.count as usize).clamp(3, base.len());
    // «Сглаживание» растягивает профиль: 0 — тонкая чёткая лента, 100 — мягкая.
    let spread = 0.75 + smooth.min(100) as f32 / 100.0 * 1.45;
    let thickness_scale = (style.thickness as f32 / 100.0).clamp(0.4, 2.0);
    let opacity = (style.opacity as f32 / 100.0).clamp(0.0, 1.0);
    let tint = style.color.unwrap_or(accent);

    for (level, amplitude, frequency, slope, phase, alpha, thin) in base.iter().take(count) {
        let phase = phase + style.phase;
        for x in 0..w {
            let t = x as f32 / w as f32;
            let wave = (t * std::f32::consts::TAU * frequency + phase).sin()
                + (t * std::f32::consts::TAU * frequency * 2.3 + phase * 1.7).sin() * 0.35;
            let center = (level + slope * (t - 0.5) + wave * amplitude) * h as f32;
            let taper = (std::f32::consts::PI * t).sin().max(0.05).powf(0.7);
            let sigma = (thin * taper * h as f32 * spread * thickness_scale).max(0.9);
            let daylight = 0.35 + 0.65 * level;
            let amount = alpha * daylight * strength * opacity;
            let reach = (sigma * 3.0).ceil() as i32;
            let from = ((center as i32) - reach).max(0);
            let to = ((center as i32) + reach).min(h as i32 - 1);
            for y in from..=to {
                let distance = (y as f32 - center) / sigma;
                field[(y as u32 * w + x) as usize] += amount * (-distance * distance).exp();
            }
        }
    }

    let mut pixels = Vec::with_capacity((w * h) as usize);
    for value in field {
        let alpha = value.clamp(0.0, 255.0) as u8;
        pixels.push(egui::Color32::from_rgba_unmultiplied(
            tint.r(),
            tint.g(),
            tint.b(),
            alpha,
        ));
    }
    egui::ColorImage {
        size: [w as usize, h as usize],
        pixels,
        source_size: egui::vec2(w as f32, h as f32),
    }
}

/// Слабое изумрудное свечение у самого низа окна./// Слабое изумрудное свечение у самого низа окна.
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

#[cfg(test)]
mod color_tests {
    use super::*;

    fn png(color: image::Rgba<u8>) -> Vec<u8> {
        let mut image = image::RgbaImage::from_pixel(64, 64, color);
        for x in 0..32 {
            image.put_pixel(x, 10, image::Rgba([255, 255, 255, 255]));
        }
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .expect("png");
        bytes.into_inner()
    }

    #[test]
    fn главный_цвет_обложки_это_самый_насыщенный() {
        let color = dominant_color(&png(image::Rgba([200, 40, 40, 255]))).expect("цвет есть");
        assert!(color.r() > color.g() && color.r() > color.b(), "{color:?}");
        assert!(color.g() < 140, "зелёный должен остаться низким: {color:?}");
    }

    #[test]
    fn серая_обложка_цвета_не_даёт() {
        assert!(dominant_color(&png(image::Rgba([120, 120, 120, 255]))).is_none());
        assert!(dominant_color(&png(image::Rgba([4, 4, 4, 255]))).is_none());
    }

    #[test]
    fn тёмная_обложка_поднимается_до_читаемой() {
        let color = dominant_color(&png(image::Rgba([60, 10, 90, 255]))).expect("цвет есть");
        let max = color.r().max(color.g()).max(color.b());
        assert!(max >= 110, "цвет слишком тёмный: {color:?}");
    }
}
