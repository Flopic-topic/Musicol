//! Разбор имён файлов: «Исполнитель — Название» и чистка мусорных хвостов.
//!
//! Имена в библиотеке приходят из интернета как попало: «01. Ivan - Трек
//! (Official Video) [HD]» или «Трек___prod_by_ктото_320kbps». Здесь из них
//! делаются пригодные для поиска исполнитель и название.

/// Разделители между исполнителем и названием — от длинного тире к дефису.
const SEPARATORS: [&str; 5] = [" — ", " – ", " - ", " – ", " | "];

/// Хвосты, которые не имеют отношения к названию трека.
const NOISE: [&str; 49] = [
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
    // Слова, которые ломают поиск: они есть в куче чужих файлов.
    "feat",
    "ft.",
    "featuring",
    "prod by",
    "prod.",
    "prod",
    "nightcore",
    "bassboost",
    "bass boost",
    "slowed",
    "reverb",
    "speed up",
    "windows",
    "edition",
    "кавер",
    "cover by",
    "hitmo",
    "zaycev",
    "skysound",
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
    let text = strip_hash_prefix(&text);
    let (track_no, rest) = strip_track_number(&text);
    let rest = tidy(&rest);

    let (artist, title) = match split_at_separator(&rest) {
        Some((left, right)) => (left, right),
        None => match split_dashes(&rest) {
            Some((left, right)) => (left, right),
            None => (String::new(), rest.clone()),
        },
    };
    // Порядок «исполнитель - название» оставляем как в файле: угадывание по
    // капсу путало песни, у которых название написано заглавными.

    let artist = clean_artist(&artist);
    let mut title = clean_text(&title);
    // В названии часто повторяется исполнитель и мусорные хвосты — режем по ним.
    title = cut_tail(&title, &artist);
    if title.is_empty() {
        title = clean_text(&rest);
    }

    NameParts {
        artist,
        title,
        track_no,
    }
}

/// Исполнитель без «feat.», «by» и прочих служебных слов.
pub fn clean_artist(value: &str) -> String {
    let mut text = clean_text(value);
    for marker in [" feat", " ft.", " featuring", " prod", " prod.", " by ", " с участием"] {
        if let Some(position) = text.to_lowercase().find(marker) {
            text = text[..position].to_string();
        }
    }
    // Хвосты вида «…, byt» после списка авторов.
    let parts: Vec<String> = text
        .split(',')
        .map(|part| part.trim().to_string())
        .filter(|part| {
            let lower = part.to_lowercase();
            !part.is_empty()
                && !matches!(lower.as_str(), "by" | "byt" | "prod" | "feat" | "ft" | "official")
        })
        .collect();
    text = parts.join(", ");
    // «Lida x Stint» и «Lida & Stint» для поиска читаются как два артиста.
    text = text.replace(" x ", ", ").replace(" & ", ", ");
    // Из «GONE.Fludd IROH Muzek.net» адрес сайта надо убрать.
    let cleaned: Vec<&str> = text
        .split_whitespace()
        .filter(|token| !looks_like_site(token))
        .collect();
    if !cleaned.is_empty() {
        text = cleaned.join(" ");
    }
    text.trim_matches(|c: char| c.is_whitespace() || c == ',').to_string()
}

/// Убирает адреса сайтов из названия: «Чумачечая весна (pesni.fm)» → «Чумачечая весна».
pub fn strip_sites(title: &str) -> String {
    let mut kept: Vec<String> = Vec::new();
    for token in title.split_whitespace() {
        if looks_like_site(token) {
            continue;
        }
        kept.push(token.to_string());
    }
    let cleaned = kept.join(" ");
    cleaned
        .trim()
        .trim_matches(|c: char| c == '-' || c == '—' || c == ':' || c == ',' || c.is_whitespace())
        .to_string()
}

/// Убирает исполнителя из начала названия: «MellSher, 5opka Городские» →
/// «Городские». Имена файлов часто начинаются со списка авторов.
pub fn strip_leading_artist(title: &str, artist: &str) -> String {
    let mut text = title.trim().to_string();
    let mut names: Vec<String> = artist
        .split(',')
        .map(|part| part.trim().to_lowercase())
        .filter(|part| !part.is_empty())
        .collect();
    // Длинные имена проверяем первыми, чтобы «5opka MellSher» срезался целиком.
    names.sort_by_key(|name| std::cmp::Reverse(name.chars().count()));
    for name in names {
        let lower = text.to_lowercase();
        if lower.starts_with(&name) {
            text = text[name.chars().count()..].to_string();
            text = text
                .trim_start_matches(|c: char| c == ',' || c == '-' || c == '_' || c.is_whitespace())
                .to_string();
        }
    }
    text
}

/// Убирает хвост «, альбом 2026»: это подпись релиза, а не часть названия.
pub fn strip_album_suffix(title: &str) -> String {
    let lower = title.to_lowercase();
    if let Some(position) = lower.rfind(", альбом ") {
        let tail = &title[position + ", альбом ".len()..];
        if tail.chars().all(|symbol| symbol.is_ascii_digit()) && !tail.is_empty() {
            return title[..position].trim().to_string();
        }
    }
    title.trim().to_string()
}

/// Убирает из названия исполнителя, если он приписан в конце («RRage Bite Sopka MellSher»).
pub fn strip_trailing_artist(title: &str, artist: &str) -> String {
    let lower_title = title.to_lowercase();
    let mut cut = title.len();
    for part in artist.split(',').map(str::trim).filter(|part| part.chars().count() > 2) {
        let needle = part.to_lowercase();
        if lower_title.ends_with(&needle) {
            let position = title.len() - part.len();
            cut = cut.min(position);
        }
    }
    let result = title[..cut]
        .trim_end_matches(|symbol: char| symbol.is_whitespace() || symbol == '-' || symbol == '—')
        .trim()
        .to_string();
    if result.chars().count() < 2 {
        title.trim().to_string()
    } else {
        result
    }
}

/// Режет хвост названия, если в нём повторяется исполнитель или мусорное слово.
fn cut_tail(title: &str, artist: &str) -> String {
    let lower = title.to_lowercase();
    let mut cut = title.len();
    let mut needles: Vec<String> = Vec::new();
    if !artist.is_empty() {
        needles.push(format!(" {}", artist.to_lowercase()));
        for part in artist.split(", ") {
            if part.chars().count() > 2 {
                needles.push(format!(" {}", part.to_lowercase()));
            }
        }
    }
    for word in [
        " feat", " ft.", " prod", " nightcore", " remix", " bassboost", " slowed",
        " speed up", " reverb", " windows", " edition", " кавер",
    ] {
        needles.push(word.to_string());
    }
    for needle in needles {
        if let Some(position) = lower.find(&needle) {
            cut = cut.min(position);
        }
    }
    let result = title[..cut].trim().to_string();
    if result.is_empty() {
        title.trim().to_string()
    } else {
        result
    }
}

/// Слово похоже на английское, а не на транслит: «Cadillac», «XXL», «Bite».
fn looks_english(word: &str) -> bool {
    let lower = word.to_lowercase();
    let markers = ["ll", "ck", "th", "wh", "ea", "oo", "ph", "qu", "ing", "tion"];
    if markers.iter().any(|marker| lower.contains(marker)) {
        return true;
    }
    // Двойные согласные в русском транслите почти не встречаются, а в английском — часто.
    let letters: Vec<char> = lower.chars().collect();
    if letters.windows(2).any(|pair| pair[0] == pair[1] && pair[0].is_alphabetic()) {
        return true;
    }
    // Все заглавные или бренд вида «XXL» — тоже не транслит.
    if word.chars().filter(|symbol| symbol.is_alphabetic()).all(|symbol| symbol.is_uppercase()) {
        return true;
    }
    lower.ends_with("ac") || lower.ends_with("ic") || lower.ends_with("er") || lower.ends_with("el")
}

/// Стоит ли переводить строку в кириллицу: ни одно слово не выглядит английским.
pub fn should_transliterate(value: &str) -> bool {
    let words: Vec<&str> = value
        .split(|symbol: char| !symbol.is_alphanumeric())
        .filter(|word| word.chars().count() > 2)
        .collect();
    if words.is_empty() {
        return false;
    }
    !words.iter().any(|word| looks_english(word))
}

/// Есть ли в строке латинские буквы.
pub fn has_latin(value: &str) -> bool {
    value.chars().any(|symbol| symbol.is_ascii_alphabetic())
}

/// Стоит ли перечитать имя из файла: в старом названии остался мусор.
pub fn needs_cleanup(title: &str, artist: &str) -> bool {
    let lower = title.to_lowercase();
    let noisy = [
        ".cc", ".net", ".com", ".ru", "hitmo", "skysound", "zaycev", "feat", "prod",
        "nightcore", "bassboost", "slowed", "official", "windows", "kbps", "remix",
        "скачать", "www.",
    ];
    let by_words = noisy.iter().any(|word| lower.contains(word));
    let hex_start = {
        let token: String = title
            .chars()
            .take_while(|symbol| symbol.is_ascii_alphanumeric())
            .collect();
        token.len() >= 6
            && token.len() <= 14
            && token.chars().all(|symbol| symbol.is_ascii_hexdigit())
    };
    let unknown_artist = artist.trim().is_empty() || artist.starts_with("Неизвестный");
    by_words || hex_start || unknown_artist
}

/// Кириллица в латинскую запись — только для поиска: «Нерпка» → «nerpka».
pub fn to_latin(value: &str) -> String {
    let mut result = String::with_capacity(value.len() * 2);
    for symbol in value.chars() {
        let lower = symbol.to_lowercase().next().unwrap_or(symbol);
        let latin = match lower {
            'а' => "a", 'б' => "b", 'в' => "v", 'г' => "g", 'д' => "d", 'е' => "e",
            'ё' => "e", 'ж' => "zh", 'з' => "z", 'и' => "i", 'й' => "y", 'к' => "k",
            'л' => "l", 'м' => "m", 'н' => "n", 'о' => "o", 'п' => "p", 'р' => "r",
            'с' => "s", 'т' => "t", 'у' => "u", 'ф' => "f", 'х' => "kh", 'ц' => "ts",
            'ч' => "ch", 'ш' => "sh", 'щ' => "shch", 'ъ' => "", 'ы' => "y", 'ь' => "",
            'э' => "e", 'ю' => "yu", 'я' => "ya", 'і' => "i", 'ї' => "i", 'є' => "e",
            'ґ' => "g",
            _ => {
                result.push(symbol);
                continue;
            }
        };
        result.push_str(latin);
    }
    result
}

/// Латинская раскладка в кириллицу: «dinastija» → «династия».
/// Нужна только для поиска: имена файлов и теги не меняются.
pub fn to_cyrillic(value: &str) -> String {
    let mut result = String::with_capacity(value.len() * 2);
    let lower = value.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    let mut index = 0usize;
    while index < chars.len() {
        let rest: String = chars[index..].iter().collect();
        let mut matched = false;
        for (latin, cyrillic) in [
            ("shch", "щ"), ("sch", "щ"), ("sh", "ш"), ("ch", "ч"), ("zh", "ж"),
            ("kh", "х"), ("ts", "ц"), ("ya", "я"), ("ju", "ю"), ("yu", "ю"),
            ("yo", "ё"), ("ja", "я"), ("je", "е"), ("ye", "е"), ("iy", "ий"),
        ] {
            if rest.starts_with(latin) {
                result.push_str(cyrillic);
                index += latin.chars().count();
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        let symbol = chars[index];
        let cyrillic = match symbol {
            'a' => Some("а"), 'b' => Some("б"), 'v' => Some("в"), 'w' => Some("в"),
            'g' => Some("г"), 'd' => Some("д"), 'e' => Some("е"), 'z' => Some("з"),
            'i' => Some("и"), 'j' => Some("й"), 'k' => Some("к"), 'l' => Some("л"),
            'm' => Some("м"), 'n' => Some("н"), 'o' => Some("о"), 'p' => Some("п"),
            'r' => Some("р"), 's' => Some("с"), 't' => Some("т"), 'u' => Some("у"),
            'f' => Some("ф"), 'h' => Some("х"), 'c' => Some("ц"), 'y' => Some("ы"),
            'q' => Some("к"),
            'x' => Some("кс"),
            '\'' => Some("ь"),
            _ => None,
        };
        match cyrillic {
            Some(replacement) => result.push_str(replacement),
            None => result.push(symbol),
        }
        index += 1;
    }
    result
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
    text = drop_album_groups(&text);
    text = drop_bracket_noise(&text);
    text = drop_noise_words(&text);
    text = text.replace('“', "\"").replace('”', "\"");
    let text = tidy(&text);
    let mut text = text
        .trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, '-' | '–' | '—' | '|' | ',' | '.' | ':')
        })
        .to_string();
    // Висящая открытая скобка после обрезки хвоста: «Cadillac (» → «Cadillac».
    while text.ends_with('(') || text.ends_with('[') {
        text.pop();
        text = text.trim_end().to_string();
    }
    text
}

/// Убирает скобки вида «(Magnum, альбом 2026)» и хвост «, альбом 2026».
fn drop_album_groups(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        let open = chars[index];
        if open == '(' || open == '[' {
            let close = if open == '(' { ')' } else { ']' };
            if let Some(offset) = chars[index + 1..].iter().position(|c| *c == close) {
                let inner: String = chars[index + 1..index + 1 + offset].iter().collect();
                let lower = inner.to_lowercase();
                if lower.contains("альбом") || lower.contains("album") {
                    index += offset + 2;
                    continue;
                }
            }
        }
        out.push(open);
        index += 1;
    }
    let mut result = out.trim().to_string();
    let lower = result.to_lowercase();
    for marker in [", альбом ", " альбом "] {
        if let Some(position) = lower.rfind(marker) {
            let tail = &result[position + marker.len()..];
            if tail.chars().all(|c| c.is_ascii_digit()) && !tail.is_empty() {
                result = result[..position].trim().to_string();
                break;
            }
        }
    }
    result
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

/// Дефисы без пробелов: «villian-madk1d-dinastija» → исполнители и название.
fn split_dashes(text: &str) -> Option<(String, String)> {
    if text.contains(" - ") || !text.contains('-') {
        return None;
    }
    let parts: Vec<&str> = text.split('-').map(str::trim).filter(|part| !part.is_empty()).collect();
    if parts.len() < 2 {
        return None;
    }
    let title = parts[parts.len() - 1].to_string();
    let artist = parts[..parts.len() - 1].join(", ");
    Some((artist, title))
}

/// Слово написано капсом: «MORGENSHTERN», а не «Город реперов».
fn is_shouted(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|symbol| symbol.is_alphabetic()).collect();
    !letters.is_empty()
        && letters.iter().filter(|symbol| symbol.is_uppercase()).count() * 10 >= letters.len() * 8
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

/// Похоже ли содержимое скобок на адрес сайта: «SkySound.cc», «hitmo.net», «www.x.ru».
pub fn looks_like_site(inner: &str) -> bool {
    // Скобки и точки по краям — обычное дело: «(pesni.fm)».
    let trimmed = inner
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    let lower = trimmed;
    if lower.contains("www.") || lower.contains("http") {
        return true;
    }
    let Some(dot) = lower.rfind('.') else {
        return false;
    };
    let tail = &lower[dot + 1..];
    matches!(
        tail,
        "cc" | "net" | "com" | "ru" | "me" | "io" | "org" | "biz" | "info" | "site" | "fm"
            | "tv" | "su" | "by" | "kz" | "am" | "ws" | "top" | "xyz" | "club" | "online"
            | "pro" | "pw" | "fun" | "life" | "space"
    ) && !lower[..dot].contains(' ')
}

/// Убирает из начала имени хэш вида «11044ab7fe ».
fn strip_hash_prefix(text: &str) -> String {
    let trimmed = text.trim_start();
    let token: String = trimmed
        .chars()
        .take_while(|symbol| symbol.is_ascii_alphanumeric())
        .collect();
    if token.len() < 6 || token.len() > 14 || !token.chars().all(|symbol| symbol.is_ascii_hexdigit())
    {
        return text.to_string();
    }
    let rest = trimmed[token.len()..].trim_start_matches([' ', '_', '-', '.']);
    if rest.trim().is_empty() {
        return text.to_string();
    }
    rest.to_string()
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
                    || looks_like_site(&inner)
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
        assert_eq!(clean_text("VPN (Magnum, альбом 2026)"), "VPN");
        assert_eq!(clean_text("Трек, альбом 2025"), "Трек");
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

#[cfg(test)]
mod real_names_tests {
    use super::*;

    #[test]
    fn сайт_в_скобках_и_хэш_в_начале_убираются() {
        let parts = parse("Lida x Stint - Negorka (SkySound.cc)");
        assert_eq!(parts.artist, "Lida, Stint");
        assert_eq!(parts.title, "Negorka");

        let parts = parse("madk1d - Tak pohuj (SkySound7.net)");
        assert_eq!(parts.artist, "madk1d");
        assert_eq!(parts.title, "Tak pohuj");

        let parts = parse("11044ab7fe villian-madk1d-dinastija");
        assert!(!parts.title.contains("11044ab7fe"), "{}", parts.title);
    }

    #[test]
    fn повтор_исполнителя_и_мусор_в_конце_отрезаются() {
        let parts = parse("nerroweyed ver ace - zerkalo v konche nerroweyed ver ace gay remix nightcorebot");
        assert_eq!(parts.artist, "nerroweyed ver ace");
        assert!(!parts.title.contains("nerroweyed"), "{}", parts.title);
        assert!(!parts.title.to_lowercase().contains("nightcore"), "{}", parts.title);
    }

    #[test]
    fn feat_prod_windows_выкидываются() {
        let parts = parse("Трек feat. Кто-то prod. Биты");
        assert!(!parts.title.to_lowercase().contains("feat"), "{}", parts.title);
        let parts = parse("Song windows edition");
        assert_eq!(parts.title.to_lowercase().trim(), "song");
    }

    #[test]
    fn висящие_скобки_после_обрезки_убираются() {
        let parts = parse("Cadillac (feat. Элджей)");
        assert_eq!(parts.title, "Cadillac");
    }

    #[test]
    fn английские_слова_в_кириллицу_не_переводятся() {
        assert!(should_transliterate("dinastija"));
        assert!(should_transliterate("negorka"));
        assert!(should_transliterate("zerkalo v konche"));
        assert!(!should_transliterate("Cadillac"));
        assert!(!should_transliterate("Bugatti"));
        assert!(!should_transliterate("XXL"));
        assert!(!should_transliterate("RRange Bite"));
    }

    #[test]
    fn перечитывать_надо_только_грязные_имена() {
        assert!(needs_cleanup("Negorka (SkySound.cc)", "Lida x Stint"));
        assert!(needs_cleanup("11044ab7fe villian-madk1d-dinastija", ""));
        assert!(needs_cleanup("Tak pohuj (SkySound7.net)", "madk1d"));
        assert!(needs_cleanup("Богиня (hitmo.net)", "5opka MellSher"));
        assert!(!needs_cleanup("Bugatti", "5opka"));
        assert!(!needs_cleanup("ЛАБИРИНТ", "FACE"));
    }

    #[test]
    fn дефисы_без_пробелов_и_перевёрнутый_порядок() {
        let parts = parse("11044ab7fe villian-madk1d-dinastija");
        assert_eq!(parts.artist, "villian, madk1d");
        assert_eq!(parts.title, "dinastija");

        let parts = parse("Gorod Reperov - MORGENSHTERN");
        assert_eq!(parts.artist, "Gorod Reperov");
        assert_eq!(parts.title, "MORGENSHTERN");
    }

    #[test]
    fn латиница_переводится_в_кириллицу() {
        assert_eq!(to_cyrillic("dinastija"), "династия");
        assert_eq!(to_cyrillic("zerkalo v konche"), "зеркало в конче");
        assert_eq!(to_cyrillic("tak pohuj"), "так похуй");
        assert_eq!(to_cyrillic("gorod reperov"), "город реперов");
        assert_eq!(to_cyrillic("negorka"), "негорка");
        assert_eq!(to_cyrillic("internet otbros"), "интернет отброс");
        // Кириллица не портится.
        assert_eq!(to_cyrillic("кошка"), "кошка");
    }
}

#[cfg(test)]
mod probe_tests {
    use super::*;

    #[test]
    #[ignore]
    fn probe_real_names() {
        for stem in [
            "11044ab7fe villian-madk1d-dinastija",
            "Gorod Reperov - MORGENSHTERN",
            "Lida x Stint - Negorka (SkySound.cc)",
            "madk1d - Tak pohuj (SkySound7.net)",
            "nerroweyed ver ace - zerkalo v konche nerroweyed ver ace gay remix nightcorebot",
            "sayko - V potoke mode",
            "slezy hanoj 24mirai - internet otbros",
            "5opka MellSher - Богиня (hitmo.net)",
            "Трек feat. Кто-то prod. Биты",
            "Song windows edition",
        ] {
            let parts = parse(stem);
            println!("«{stem}» → [{}] | [{}]", parts.artist, parts.title);
        }
    }
}

/// Похоже ли, что строку когда-то сохранили испорченной кодировкой:
/// знаки замены от неудачного UTF-8 или латиница с диакритикой вместо кириллицы.
pub fn looks_broken(text: &str) -> bool {
    if text.contains('\u{FFFD}') {
        return true;
    }
    let mut latin_high = 0usize;
    let mut cyrillic = 0usize;
    for symbol in text.chars() {
        let code = symbol as u32;
        if (0x00C0..=0x00FF).contains(&code) {
            latin_high += 1;
        } else if (0x0400..=0x04FF).contains(&code) {
            cyrillic += 1;
        }
    }
    latin_high >= 3 && cyrillic == 0
}

#[cfg(test)]
mod broken_tests {
    use super::*;

    #[test]
    fn broken_text_is_recognized() {
        assert!(looks_broken("1000 \u{FFFD}\u{FFFD}\u{FFFD}"));
        assert!(looks_broken("æèçíåé"));
        assert!(!looks_broken("1000 жизней"));
        assert!(!looks_broken("Bugatti"));
        assert!(!looks_broken("Café del Mar"));
    }
}

#[cfg(test)]
mod clean_probe {
    use super::*;

    #[test]
    fn site_tokens_are_dropped() {
        assert_eq!(clean_artist("GONE.Fludd IROH Muzek.net"), "GONE.Fludd IROH");
        assert_eq!(clean_artist("Sopka hitmo.net"), "Sopka");
    }
}
