//! Разбор имён файлов: «Исполнитель — Название» и чистка мусорных хвостов.
//!
//! Имена в библиотеке приходят из интернета как попало: «01. Ivan - Трек
//! (Official Video) [HD]» или «Трек___prod_by_ктото_320kbps». Здесь из них
//! делаются пригодные для поиска исполнитель и название.

/// Разделители между исполнителем и названием — от длинного тире к дефису.
const SEPARATORS: [&str; 5] = [" — ", " – ", " - ", " – ", " | "];

/// Хвосты, которые не имеют отношения к названию трека.
const NOISE: [&str; 30] = [
    "official video",
    "official audio",
    "official music video",
    "official lyric video",
    "official",
    "officiel",
    "клип",
    "премьера",
    "premiere",
    "lyrics",
    "lyric video",
    "текст песни",
    "lyric",
    "audio",
    "видео",
    "video",
    "hd",
    "hq",
    "4k",
    "1080p",
    "720p",
    "remaster",
    "remastered",
    "explicit",
    "prod by",
    "prod.",
    "премьера клипа",
    "плейлист",
    "playlist",
    "download",
];

/// Признаки мусорного хвоста, которые ловятся по подстроке в скобках.
const JUNK_IN_BRACKETS: [&str; 14] = [
    "prod", "official", "клип", "video", "audio", "lyric", "remaster", "remix",
    "kbps", "скачать", "download", "www.", "http", "премьера",
];

/// Исполнитель и название, вытащенные из имени файла.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameParts {
    pub artist: String,
    pub title: String,
    pub track_no: Option<u32>,
}

/// Разбирает имя файла без расширения на исполнителя и название.
pub fn parse(stem: &str) -> NameParts {
    let text = strip_extension(stem);
    let (track_no, rest) = strip_track_number(&text);
    let rest = tidy(&rest);

    let (artist, title) = match split_at_separator(&rest) {
        Some((left, right)) => (left, right),
        None => (String::new(), rest.clone()),
    };

    let artist = clean_text(&artist);
    let mut title = clean_text(&title);
    if title.is_empty() {
        title = clean_text(&rest);
    }

    NameParts {
        artist,
        title,
        track_no,
    }
}

/// Убирает расширение файла, если оно есть.
pub fn strip_extension(stem: &str) -> String {
    match stem.rfind('.') {
        Some(position) if position > 0 && position + 1 < stem.len() => {
            let tail = &stem[position + 1..];
            if tail.len() <= 4 && tail.chars().all(|c| c.is_ascii_alphanumeric()) {
                stem[..position].to_string()
            } else {
                stem.to_string()
            }
        }
        _ => stem.to_string(),
    }
}

/// Номер трека из начала имени: «01. », «12 - », «003_».
pub fn strip_track_number(text: &str) -> (Option<u32>, String) {
    let trimmed = text.trim_start();
    let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 3 {
        return (None, text.to_string());
    }
    let after = &trimmed[digits.len()..];
    // Один пробел номером трека не считается: «99 Luftballons» — это название.
    let separator = matches!(
        after.chars().next(),
        Some('.') | Some(')') | Some(']') | Some('-') | Some('_')
    );
    if !separator {
        return (None, text.to_string());
    }
    let rest = after.trim_start_matches(['.', ')', ']', '-', '_', ' ']).trim();
    if rest.is_empty() {
        return (None, text.to_string());
    }
    (digits.parse().ok(), rest.to_string())
}

/// Чистит название и исполнителя от мусорных хвостов и лишних пробелов.
pub fn clean_text(value: &str) -> String {
    let mut text = value.replace('_', " ");
    text = drop_bracket_noise(&text);
    text = drop_noise_words(&text);
    text = text.replace('“', "\"").replace('”', "\"");
    let text = tidy(&text);
    text.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, '-' | '–' | '—' | '|' | ',' | '.' | ':')
    })
    .to_string()
}

/// Ищет в имени файла одного из известных исполнителей.
///
/// Нужно для файлов вида «Название — Исполнитель», где разделитель стоит
/// наоборот, и для «feat.» в исполнителе: совпадение по списку надёжнее.
pub fn known_artist(stem: &str, known: &[String]) -> Option<String> {
    let haystack = tidy(stem).to_lowercase();
    let mut best: Option<&String> = None;
    for artist in known {
        let needle = artist.trim().to_lowercase();
        if needle.chars().count() < 2 {
            continue;
        }
        if !haystack.contains(&needle) {
            continue;
        }
        let longer = best.map(|current| needle.len() > current.len()).unwrap_or(true);
        if longer {
            best = Some(artist);
        }
    }
    best.cloned()
}

fn split_at_separator(text: &str) -> Option<(String, String)> {
    let mut best: Option<(usize, usize)> = None;
    for separator in SEPARATORS {
        if let Some(position) = text.find(separator) {
            let better = match best {
                Some((current, _)) => position < current,
                None => true,
            };
            if better {
                best = Some((position, separator.len()));
            }
        }
    }
    best.map(|(position, length)| {
        (
            text[..position].to_string(),
            text[position + length..].to_string(),
        )
    })
}

fn drop_bracket_noise(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut depth = 0usize;
    let mut buffer = String::new();
    for symbol in text.chars() {
        match symbol {
            '(' | '[' | '{' => {
                depth += 1;
                buffer.clear();
            }
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                let inner = buffer.to_lowercase();
                let junk = JUNK_IN_BRACKETS
                    .iter()
                    .any(|word| inner.contains(word))
                    || inner.chars().all(|c| c.is_ascii_digit());
                if depth == 0 && !junk && !inner.trim().is_empty() {
                    result.push('(');
                    result.push_str(buffer.trim());
                    result.push(')');
                }
                buffer.clear();
            }
            _ if depth > 0 => buffer.push(symbol),
            _ => result.push(symbol),
        }
    }
    result
}

fn drop_noise_words(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut cut = text.len();
    for word in NOISE {
        let mut from = 0;
        while let Some(found) = lower[from..].find(word) {
            let start = from + found;
            let before_ok = start == 0
                || !lower[..start]
                    .chars()
                    .last()
                    .map(|c| c.is_alphanumeric())
                    .unwrap_or(false);
            if before_ok {
                cut = cut.min(start);
            }
            from = start + word.len();
            if from >= lower.len() {
                break;
            }
        }
    }
    text[..cut].to_string()
}

fn tidy(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut space = false;
    for symbol in text.chars() {
        if symbol.is_whitespace() {
            space = true;
            continue;
        }
        if space && !result.is_empty() {
            result.push(' ');
        }
        space = false;
        result.push(symbol);
    }
    result.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_artist_and_title() {
        let parts = parse("Ivan Dorn — Стыцамен");
        assert_eq!(parts.artist, "Ivan Dorn");
        assert_eq!(parts.title, "Стыцамен");
        assert_eq!(parts.track_no, None);
    }

    #[test]
    fn keeps_title_when_no_artist() {
        let parts = parse("Стыцамен");
        assert_eq!(parts.artist, "");
        assert_eq!(parts.title, "Стыцамен");
    }

    #[test]
    fn strips_track_number() {
        let parts = parse("01. Кошка - Пыль");
        assert_eq!(parts.track_no, Some(1));
        assert_eq!(parts.artist, "Кошка");
        assert_eq!(parts.title, "Пыль");
    }

    #[test]
    fn number_without_separator_is_part_of_title() {
        let parts = parse("99 Luftballons");
        assert_eq!(parts.track_no, None);
        assert!(parts.title.starts_with("99"));
    }

    #[test]
    fn drops_brackets_with_noise() {
        assert_eq!(clean_text("Трек (Official Video)"), "Трек");
        assert_eq!(clean_text("Трек [320 kbps]"), "Трек");
        assert_eq!(clean_text("Трек (Live)"), "Трек (Live)");
    }

    #[test]
    fn drops_noise_words_outside_brackets() {
        assert_eq!(clean_text("Трек official video"), "Трек");
        assert_eq!(clean_text("Трек - lyrics"), "Трек");
    }

    #[test]
    fn replaces_underscores_and_collapses_spaces() {
        assert_eq!(clean_text("Иван___Дорн   Стыцамен"), "Иван Дорн Стыцамен");
    }

    #[test]
    fn finds_known_artist() {
        let known = vec!["Кошка".to_string(), "Иван Дорн".to_string()];
        assert_eq!(
            known_artist("Стыцамен - Иван Дорн", &known).as_deref(),
            Some("Иван Дорн")
        );
        assert_eq!(known_artist("Что-то другое", &known), None);
    }

    #[test]
    fn extension_is_removed_only_when_it_looks_like_one() {
        assert_eq!(strip_extension("track.mp3"), "track");
        assert_eq!(strip_extension("AC.DC - Track"), "AC.DC - Track");
    }
}
