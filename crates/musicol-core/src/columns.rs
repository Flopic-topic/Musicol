//! Ширины колонок списка треков: раскладываются так, чтобы не наезжать.

/// Все колонки списка: ключ и подпись в настройках.
pub const ALL: [(&str, &str); 9] = [
    ("cover", "Обложка"),
    ("title", "Название"),
    ("artist", "Исполнитель"),
    ("album", "Альбом"),
    ("folder", "Папка"),
    ("duration", "Длительность"),
    ("quality", "Качество"),
    ("play_count", "Прослушивания"),
    ("path", "Путь"),
];

/// Колонки по умолчанию: то, что видно в свежем конфиге.
pub fn default_keys() -> Vec<String> {
    ["cover", "title", "artist", "album", "duration", "quality"]
        .iter()
        .map(|key| key.to_string())
        .collect()
}

pub fn label(key: &str) -> &'static str {
    ALL.iter()
        .find(|(id, _)| *id == key)
        .map(|(_, name)| *name)
        .unwrap_or("Колонка")
}

/// Колонки из настроек: только известные, без повторов; пусто — по умолчанию.
pub fn active_keys(keys: &[String]) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for key in keys {
        let known = ALL.iter().any(|(id, _)| id == key);
        if known && !result.contains(key) {
            result.push(key.clone());
        }
    }
    if result.is_empty() {
        default_keys()
    } else {
        result
    }
}

/// Минимальная ширины гибкой колонки.
const MIN_FLEX: f32 = 46.0;

/// Жёсткие ширины: узкие колонки не должны тянуться.
fn fixed_width(key: &str) -> Option<f32> {
    match key {
        "cover" => Some(44.0),
        "duration" => Some(58.0),
        "quality" => Some(78.0),
        "play_count" => Some(56.0),
        _ => None,
    }
}

/// Доля свободного места для гибких колонок.
fn weight(key: &str) -> Option<f32> {
    match key {
        "title" => Some(34.0),
        "artist" => Some(22.0),
        "album" => Some(20.0),
        "folder" => Some(18.0),
        "path" => Some(24.0),
        _ => None,
    }
}

/// Порядок, в котором гибкие колонки убираются при нехватке места.
fn drop_order(key: &str) -> u8 {
    match key {
        "path" => 0,
        "folder" => 1,
        "album" => 2,
        "artist" => 3,
        "title" => 4,
        _ => 0,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub key: String,
    pub left: f32,
    pub width: f32,
}

impl Placement {
    pub fn right(&self) -> f32 {
        self.left + self.width
    }
}

/// Готовая раскладка строки списка.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub placements: Vec<Placement>,
}

impl Layout {
    pub fn width_of(&self, key: &str) -> Option<f32> {
        self.placements
            .iter()
            .find(|placement| placement.key == key)
            .map(|placement| placement.width)
    }

    pub fn left_of(&self, key: &str) -> Option<f32> {
        self.placements
            .iter()
            .find(|placement| placement.key == key)
            .map(|placement| placement.left)
    }

    pub fn has(&self, key: &str) -> bool {
        self.placements.iter().any(|placement| placement.key == key)
    }
}

/// Раскладывает включённые колонки по доступной ширине.
pub fn layout(available: f32, keys: &[String]) -> Layout {
    let mut active: Vec<&str> = keys
        .iter()
        .map(|key| key.as_str())
        .filter(|key| fixed_width(key).is_some() || weight(key).is_some())
        .collect();

    // Заголовок и обложка нужны всегда: без них список нечитаем.
    for required in ["cover", "title"] {
        if !active.contains(&required) && (fixed_width(required).is_some() || weight(required).is_some()) {
            active.push(required);
        }
    }

    for _ in 0..active.len() {
        let fixed: f32 = active
            .iter()
            .filter_map(|key| fixed_width(key))
            .sum();
        let flex_count = active.iter().filter(|key| weight(key).is_some()).count() as f32;
        if fixed + flex_count * MIN_FLEX <= available {
            break;
        }
        let Some(victim) = active
            .iter()
            .copied()
            .filter(|key| weight(key).is_some())
            .min_by_key(|key| drop_order(key))
        else {
            break;
        };
        if drop_order(victim) >= 4 {
            break;
        }
        active.retain(|key| *key != victim);
    }

    let fixed: f32 = active.iter().filter_map(|key| fixed_width(key)).sum();
    let free = (available - fixed).max(0.0);
    let total_weight: f32 = active.iter().filter_map(|key| weight(key)).sum();

    let mut placements = Vec::new();
    let mut left = 0.0;
    for key in &active {
        let width = match (fixed_width(key), weight(key)) {
            (Some(width), _) => width,
            (None, Some(weight)) if total_weight > 0.0 => (free * weight / total_weight).max(MIN_FLEX),
            _ => continue,
        };
        placements.push(Placement {
            key: key.to_string(),
            left,
            width,
        });
        left += width;
    }
    Layout { placements }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_keys_keep_order_and_drop_unknown() {
        let keys = vec!["artist".to_string(), "мусор".to_string(), "cover".to_string()];
        assert_eq!(active_keys(&keys), vec!["artist", "cover"]);
        assert_eq!(active_keys(&[]), default_keys());
        assert_eq!(active_keys(&["дубль".to_string()]).len(), default_keys().len());
    }

    #[test]
    fn labels_are_readable() {
        assert_eq!(label("duration"), "Длительность");
        assert_eq!(label("unknown"), "Колонка");
    }

    use super::*;

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|key| key.to_string()).collect()
    }

    fn check(width: f32, layout: &Layout) {
        assert!(layout.placements.iter().all(|column| column.width > 0.0));
        let mut intervals: Vec<(f32, f32)> = layout
            .placements
            .iter()
            .map(|column| (column.left, column.right()))
            .collect();
        intervals.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        for pair in intervals.windows(2) {
            assert!(
                pair[0].1 <= pair[1].0 + 0.01,
                "колонки наезжают при ширине {width}: {:?}",
                layout.placements
            );
        }
    }

    #[test]
    fn all_columns_fit_wide_list() {
        let layout = layout(
            1200.0,
            &keys(&["cover", "title", "artist", "album", "folder", "duration", "quality"]),
        );
        check(1200.0, &layout);
        assert!(layout.has("duration"));
        assert!(layout.has("quality"));
    }

    #[test]
    fn narrow_list_drops_columns_instead_of_overlapping() {
        let layout = layout(
            330.0,
            &keys(&["cover", "title", "artist", "album", "folder", "duration", "quality"]),
        );
        check(330.0, &layout);
        assert!(layout.has("title"));
        assert!(!layout.has("path"));
    }

    #[test]
    fn title_stays_when_everything_else_is_gone() {
        let layout = layout(180.0, &keys(&["cover", "title", "artist", "album"]));
        check(180.0, &layout);
        assert!(layout.has("title"));
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let layout = layout(800.0, &keys(&["cover", "title", "нечто"]));
        assert!(!layout.has("нечто"));
    }
}
