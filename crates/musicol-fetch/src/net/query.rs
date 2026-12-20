//! Сеть: как из трека получается запрос к площадкам.

use super::*;

/// Собирает запрос по треку, подставляя имя файла, если теги пустые.
pub fn make_query(track: &Track) -> Query {
    let mut artist = track.artist.clone();
    let mut title = track.title.clone();
    if artist.trim().is_empty() || title.trim().is_empty() {
        let parts = musicol_core::names::parse(
            track
                .path
                .file_stem()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default()
                .as_str(),
        );
        if artist.trim().is_empty() {
            artist = parts.artist;
        }
        if title.trim().is_empty() {
            title = parts.title;
        }
    }
    Query::with_duration(&artist, &title, track.duration_ms)
}

/// Убирает из названия всё, что мешает поиску.
pub fn tidy_title(value: &str) -> String {
    musicol_core::names::clean_text(value)
}

/// Совсем пустые или мусорные названия искать бессмысленно.
pub fn looks_like_noise(value: &str) -> bool {
    let mut rest = value.trim().to_lowercase();
    if rest.chars().filter(|symbol| symbol.is_alphanumeric()).count() < 2 {
        return true;
    }
    for word in [
        "трек",
        "track",
        "audio",
        "unknown",
        "неизвестный",
        "без названия",
        "untitled",
    ] {
        rest = rest.replace(word, " ");
    }
    rest.chars().filter(|symbol| symbol.is_alphanumeric()).count() < 2
}

/// Варианты запроса от точного к простому: сначала «исполнитель название»,
/// потом наоборот, потом только название.
pub fn query_variants(query: &Query) -> Vec<String> {
    let mut variants = Vec::new();
    let mut push = |value: String| {
        let trimmed = value.trim().to_string();
        if trimmed.is_empty()
            || variants
                .iter()
                .any(|existing: &String| existing.to_lowercase() == trimmed.to_lowercase())
        {
            return;
        }
        variants.push(trimmed);
    };
    if !query.artist.is_empty() && !query.title.is_empty() {
        push(format!("{} {}", query.artist, query.title));
        push(format!("{} {}", query.title, query.artist));
    }
    push(query.title.clone());
    push(query.artist.clone());
    // Латиница в кириллицу: «dinastija» найдётся только как «династия».
    let latin = |value: &str| value.chars().any(|symbol| symbol.is_ascii_alphabetic());
    if latin(&query.title) || latin(&query.artist) {
        let cyr_title = musicol_core::names::to_cyrillic(&query.title);
        let cyr_artist = musicol_core::names::to_cyrillic(&query.artist);
        if !cyr_artist.is_empty() && !cyr_title.is_empty() {
            push(format!("{cyr_artist} {cyr_title}"));
        }
        push(cyr_title);
    }
    variants
}

/// Первые четыре цифры даты: площадки отдают дату в разных видах.
pub fn year_of(value: Option<&str>) -> String {
    let text = value.unwrap_or_default();
    let year: String = text.chars().take(4).collect();
    if year.len() == 4 && year.chars().all(|c| c.is_ascii_digit()) {
        year
    } else {
        String::new()
    }
}

/// Записывает цифрами первые буквы: «sopka» → «5opka», «lida» → «1ida».
/// Так авторы сами пишут названия, и поиск на это не догадывается.
pub fn digits_for_letters(text: &str) -> String {
    let digits = [('s', '5'), ('i', '1'), ('o', '0'), ('e', '3'), ('a', '4')];
    text.split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    let lower = first.to_ascii_lowercase();
                    let switched = digits
                        .iter()
                        .find(|(letter, _)| *letter == lower)
                        .map(|(_, digit)| *digit)
                        .unwrap_or(first);
                    format!("{}{}", switched, chars.as_str())
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
