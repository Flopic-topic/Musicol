//! Разбор путей SVG: иконки Lucide лежат как строка вида «M12 2 L2 12».
//!
//! Координаты сетки 24×24 переводятся в доли единицы, чтобы иконку можно
//! было нарисовать любого размера одной и той же геометрией.

use egui::{Pos2, Vec2};

/// Сетка, в которой нарисованы иконки Lucide.
const GRID: f32 = 24.0;

/// Сколько отрезков даёт одна кривая Безье. Иконки мелкие, больше не нужно.
const CURVE_STEPS: usize = 8;

/// Ломаные линии одной иконки: замкнутые и незамкнутые фигуры.
pub type Polyline = Vec<Pos2>;

/// Разбирает путь в координатах сетки 24×24.
pub fn parse(path: &str) -> Vec<Polyline> {
    let mut builder = Builder::default();
    builder.run(path);
    builder.lines
}

/// Разбирает путь и переводит координаты в доли от размера иконки (0..1).
pub fn normalized(path: &str) -> Vec<Polyline> {
    parse(path)
        .into_iter()
        .map(|line| {
            line.into_iter()
                .map(|point| Pos2::new(point.x / GRID, point.y / GRID))
                .collect()
        })
        .collect()
}

/// Собирает точки иконки из готовых ломаных.
pub fn scaled(lines: &[Polyline], origin: Pos2, size: f32) -> Vec<Polyline> {
    lines
        .iter()
        .map(|line| {
            line.iter()
                .map(|point| origin + Vec2::new(point.x * size, point.y * size))
                .collect()
        })
        .collect()
}

#[derive(Default)]
struct Builder {
    lines: Vec<Polyline>,
    current: Polyline,
    cursor: Pos2,
    start: Pos2,
    last_control: Option<Pos2>,
    previous_command: char,
}

impl Builder {
    fn run(&mut self, path: &str) {
        let mut reader = Reader::new(path);
        while let Some(command) = reader.command() {
            self.execute(command, &mut reader);
        }
        self.flush();
    }

    fn execute(&mut self, command: char, reader: &mut Reader) {
        let relative = command.is_ascii_lowercase();
        let base = if relative { self.cursor } else { Pos2::ZERO };
        match command.to_ascii_uppercase() {
            'M' => {
                if let Some(point) = reader.point(base) {
                    self.flush();
                    self.cursor = point;
                    self.start = point;
                    self.current.push(point);
                }
            }
            'L' => {
                if let Some(point) = reader.point(base) {
                    self.push(point);
                }
            }
            'H' => {
                if let Some(x) = reader.number() {
                    let x = if relative { self.cursor.x + x } else { x };
                    self.push(Pos2::new(x, self.cursor.y));
                }
            }
            'V' => {
                if let Some(y) = reader.number() {
                    let y = if relative { self.cursor.y + y } else { y };
                    self.push(Pos2::new(self.cursor.x, y));
                }
            }
            'C' => {
                let points = (
                    reader.point(base),
                    reader.point(base),
                    reader.point(base),
                );
                if let (Some(first), Some(second), Some(end)) = points {
                    self.cubic(first, second, end);
                }
            }
            'S' => {
                let points = (reader.point(base), reader.point(base));
                if let (Some(second), Some(end)) = points {
                    let smooth = self.reflected_control();
                    self.cubic(smooth, second, end);
                }
            }
            'Q' => {
                let points = (reader.point(base), reader.point(base));
                if let (Some(control), Some(end)) = points {
                    self.quadratic(control, end);
                }
            }
            'T' => {
                if let Some(end) = reader.point(base) {
                    let control = self.reflected_control();
                    self.quadratic(control, end);
                }
            }
            'A' => {
                let radii = (reader.number(), reader.number());
                let rotation = reader.number();
                let flags = (reader.number(), reader.number());
                let end = reader.point(base);
                if let ((Some(rx), Some(ry)), Some(rotation), (Some(large), Some(sweep)), Some(end)) =
                    (radii, rotation, flags, end)
                {
                    self.arc(rx, ry, rotation, large != 0.0, sweep != 0.0, end);
                }
            }
            'Z' => {
                if !self.current.is_empty() {
                    self.current.push(self.start);
                    self.flush();
                }
                self.cursor = self.start;
            }
            _ => {}
        }
        self.previous_command = command.to_ascii_uppercase();
    }

    fn push(&mut self, point: Pos2) {
        if self.current.is_empty() {
            self.current.push(self.cursor);
        }
        self.current.push(point);
        self.cursor = point;
    }

    fn flush(&mut self) {
        if self.current.len() > 1 {
            self.lines.push(std::mem::take(&mut self.current));
        } else {
            self.current.clear();
        }
    }

    fn reflected_control(&self) -> Pos2 {
        match self.last_control {
            Some(control) => self.cursor * 2.0 - control.to_vec2(),
            None => self.cursor,
        }
    }

    fn cubic(&mut self, first: Pos2, second: Pos2, end: Pos2) {
        let start = self.cursor;
        if self.current.is_empty() {
            self.current.push(start);
        }
        for step in 1..=CURVE_STEPS {
            let t = step as f32 / CURVE_STEPS as f32;
            self.current.push(bezier(start, first, second, end, t));
        }
        self.cursor = end;
        self.last_control = Some(second);
    }

    fn quadratic(&mut self, control: Pos2, end: Pos2) {
        let start = self.cursor;
        if self.current.is_empty() {
            self.current.push(start);
        }
        for step in 1..=CURVE_STEPS {
            let t = step as f32 / CURVE_STEPS as f32;
            let first = start.lerp(control, t);
            let second = control.lerp(end, t);
            self.current.push(first.lerp(second, t));
        }
        self.cursor = end;
        self.last_control = Some(control);
    }

    /// Дуга окружности через кривые Безье: иначе скругления в иконках рвутся.
    fn arc(&mut self, rx: f32, ry: f32, rotation: f32, large: bool, sweep: bool, end: Pos2) {
        let start = self.cursor;
        if rx == 0.0 || ry == 0.0 {
            self.push(end);
            return;
        }
        let (rx, ry) = (rx.abs(), ry.abs());
        let angle = rotation.to_radians();
        let (sin, cos) = angle.sin_cos();
        let dx = (start.x - end.x) / 2.0;
        let dy = (start.y - end.y) / 2.0;
        let x1 = cos * dx + sin * dy;
        let y1 = -sin * dx + cos * dy;
        let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
        let scale = if lambda > 1.0 { lambda.sqrt() } else { 1.0 };
        let (rx, ry) = (rx * scale, ry * scale);
        let sign = if large == sweep { -1.0 } else { 1.0 };
        let numerator = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
        let denominator = rx * rx * y1 * y1 + ry * ry * x1 * x1;
        let coefficient = if denominator == 0.0 {
            0.0
        } else {
            sign * (numerator / denominator).sqrt()
        };
        let cx1 = coefficient * rx * y1 / ry;
        let cy1 = -coefficient * ry * x1 / rx;
        let center = Pos2::new(
            cos * cx1 - sin * cy1 + (start.x + end.x) / 2.0,
            sin * cx1 + cos * cy1 + (start.y + end.y) / 2.0,
        );
        let start_angle = angle_between(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
        let end_angle = angle_between(
            (x1 - cx1) / rx,
            (y1 - cy1) / ry,
            (-x1 - cx1) / rx,
            (-y1 - cy1) / ry,
        );
        let sweep_angle = if !sweep && end_angle > 0.0 {
            end_angle - std::f32::consts::TAU
        } else if sweep && end_angle < 0.0 {
            end_angle + std::f32::consts::TAU
        } else {
            end_angle
        };

        let segments = ((sweep_angle.abs() / std::f32::consts::FRAC_PI_2).ceil() as usize).max(1);
        let delta = sweep_angle / segments as f32;
        let (sin_a, cos_a) = angle.sin_cos();
        let mut current_angle = start_angle;
        if self.current.is_empty() {
            self.current.push(start);
        }
        for _ in 0..segments {
            let next_angle = current_angle + delta;
            let (t1, t2) = (delta * 4.0 / 3.0 * (delta / 4.0).tan(), delta * 4.0 / 3.0 * (delta / 4.0).tan());
            let (sin1, cos1) = current_angle.sin_cos();
            let (sin2, cos2) = next_angle.sin_cos();
            let p1 = arc_point(center, rx, ry, cos_a, sin_a, cos1 - sin1 * t1, sin1 + cos1 * t1);
            let p2 = arc_point(center, rx, ry, cos_a, sin_a, cos2 + sin2 * t2, sin2 - cos2 * t2);
            let p3 = arc_point(center, rx, ry, cos_a, sin_a, cos2, sin2);
            self.cubic(p1, p2, p3);
            current_angle = next_angle;
        }
        self.cursor = end;
        self.current.push(end);
    }
}

fn arc_point(center: Pos2, rx: f32, ry: f32, cos: f32, sin: f32, x: f32, y: f32) -> Pos2 {
    Pos2::new(
        center.x + rx * (cos * x - sin * y),
        center.y + ry * (sin * x + cos * y),
    )
}

fn angle_between(ux: f32, uy: f32, vx: f32, vy: f32) -> f32 {
    let dot = ux * vx + uy * vy;
    let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt();
    let angle = if len == 0.0 { 0.0 } else { (dot / len).clamp(-1.0, 1.0).acos() };
    if ux * vy - uy * vx < 0.0 {
        -angle
    } else {
        angle
    }
}

fn bezier(start: Pos2, first: Pos2, second: Pos2, end: Pos2, t: f32) -> Pos2 {
    let one = 1.0 - t;
    let weights = (one * one * one, 3.0 * one * one * t, 3.0 * one * t * t, t * t * t);
    let x = weights.0 * start.x + weights.1 * first.x + weights.2 * second.x + weights.3 * end.x;
    let y = weights.0 * start.y + weights.1 * first.y + weights.2 * second.y + weights.3 * end.y;
    Pos2::new(x, y)
}

/// Читает команды и числа из строки пути.
struct Reader<'a> {
    text: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text: text.as_bytes(),
            position: 0,
        }
    }

    fn skip_spaces(&mut self) {
        while self.position < self.text.len() {
            let symbol = self.text[self.position];
            if symbol == b' ' || symbol == b',' || symbol == b'\n' || symbol == b'\t' || symbol == b'\r'
            {
                self.position += 1;
            } else {
                break;
            }
        }
    }

    fn command(&mut self) -> Option<char> {
        self.skip_spaces();
        while self.position < self.text.len() {
            let symbol = self.text[self.position] as char;
            if symbol.is_ascii_alphabetic() {
                self.position += 1;
                return Some(symbol);
            }
            self.position += 1;
        }
        None
    }

    fn number(&mut self) -> Option<f32> {
        self.skip_spaces();
        let start = self.position;
        while self.position < self.text.len() {
            let symbol = self.text[self.position];
            let allowed = symbol.is_ascii_digit()
                || symbol == b'-'
                || symbol == b'+'
                || symbol == b'.'
                || symbol == b'e'
                || symbol == b'E';
            if allowed {
                self.position += 1;
            } else {
                break;
            }
        }
        if start == self.position {
            return None;
        }
        let text = std::str::from_utf8(&self.text[start..self.position]).ok()?;
        text.parse::<f32>().ok()
    }

    fn point(&mut self, base: Pos2) -> Option<Pos2> {
        let x = self.number()?;
        let y = self.number()?;
        Some(Pos2::new(base.x + x, base.y + y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_lines_are_one_polyline() {
        let lines = parse("M4 4 L20 4 L20 20 Z");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), 4);
        assert_eq!(lines[0][0], Pos2::new(4.0, 4.0));
        assert_eq!(lines[0][2], Pos2::new(20.0, 20.0));
    }

    #[test]
    fn relative_commands_continue_from_cursor() {
        let lines = parse("M10 10 l5 0 h5 v5");
        assert_eq!(lines[0].last().copied(), Some(Pos2::new(20.0, 15.0)));
    }

    #[test]
    fn curves_are_flattened_into_points() {
        let lines = parse("M4 12 C4 8 8 4 12 4");
        assert!(lines[0].len() > 2);
        assert_eq!(lines[0].last().copied(), Some(Pos2::new(12.0, 4.0)));
    }

    #[test]
    fn arcs_stay_inside_their_box() {
        let lines = parse("M6 12 A6 6 0 1 1 18 12 A6 6 0 1 1 6 12");
        assert_eq!(lines.len(), 1);
        for point in &lines[0] {
            assert!(point.x >= 5.9 && point.x <= 18.1, "{point:?}");
            assert!(point.y >= 5.9 && point.y <= 18.1, "{point:?}");
        }
        assert_eq!(lines[0].last().copied(), Some(Pos2::new(6.0, 12.0)));
    }

    #[test]
    fn multiple_subpaths_are_separate() {
        let lines = parse("M2 2 L4 4 M10 10 L12 12");
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn normalized_points_are_inside_unit_square() {
        let lines = normalized("M0 0 L24 24");
        assert_eq!(lines[0][0], Pos2::new(0.0, 0.0));
        assert_eq!(lines[0][1], Pos2::new(1.0, 1.0));
    }

    #[test]
    fn scaled_points_follow_size() {
        let lines = scaled(&normalized("M0 0 L24 24"), Pos2::new(10.0, 20.0), 40.0);
        assert_eq!(lines[0][1], Pos2::new(50.0, 60.0));
    }
}
