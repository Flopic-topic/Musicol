//! Сеть: поиск обложек.

use super::*;

/// Превью роликов YouTube в роли обложек: у редких треков других картинок нет.
pub fn youtube_covers(query: &Query, limit: usize) -> Vec<CoverCandidate> {
    youtube_tracks(query, limit)
        .into_iter()
        .filter_map(|candidate| {
            let id = candidate.url.rsplit('=').next()?.to_string();
            if id.is_empty() {
                return None;
            }
            Some(CoverCandidate {
                source: "YouTube",
                url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
                title: candidate.title,
                artist: candidate.artist,
                album: candidate.album,
            })
        })
        .collect()
}

/// Ищет обложки сразу во всех включённых источниках.
/// Обложка трека SoundCloud по ссылке: берём `og:image` со страницы трека.
/// Там картинка вида `https://i1.sndcdn.com/artworks-…-t500x500.jpg`.
pub fn soundcloud_cover_from_url(track_url: &str) -> Option<CoverCandidate> {
    let html = fetch_text(track_url)?;
    let marker = "og:image\" content=\"";
    let start = html.find(marker)? + marker.len();
    let end = start + html[start..].find('"')?;
    let url = html[start..end].trim().to_string();
    if !url.starts_with("http") {
        return None;
    }
    // Мелкое превью заменяем на 500×500, крупное оставляем как есть.
    let url = url
        .replace("-large.", "-t500x500.")
        .replace("-t300x300.", "-t500x500.")
        .replace("-small.", "-t500x500.");
    Some(CoverCandidate {
        source: "SoundCloud",
        url,
        title: String::new(),
        artist: String::new(),
        album: String::new(),
    })
}

/// Атрибут тега вида `name="значение"`.
fn html_attr(tag: &str, name: &str) -> Option<String> {
    let marker = format!("{name}=\"");
    let start = tag.find(&marker)? + marker.len();
    let end = start + tag[start..].find('"')?;
    Some(tag[start..end].to_string())
}

/// Содержимое `<meta property="og:title" content="…">` (порядок атрибутов любой).
fn meta_og_title(html: &str) -> Option<String> {
    let mut rest = html;
    while let Some(position) = rest.find("og:title") {
        let tag_start = rest[..position].rfind("<meta")?;
        let tag_end = position + rest[position..].find('>')?;
        let tag = &rest[tag_start..tag_end];
        if let Some(content) = html_attr(tag, "content") {
            let value = unescape_html(&content).trim().to_string();
            if !value.is_empty() {
                return Some(value);
            }
        }
        rest = &rest[position + "og:title".len()..];
    }
    None
}

/// Содержимое `<title>…</title>`.
fn html_title_tag(html: &str) -> Option<String> {
    let start = html.find("<title")?;
    let open_end = start + html[start..].find('>')? + 1;
    let end = open_end + html[open_end..].find("</title>")?;
    let value = unescape_html(html[open_end..end].trim());
    (!value.is_empty()).then_some(value)
}

/// Текст элемента с классом вроде `soundTitle__title` (внутренние теги отбрасываем).
fn class_text(html: &str, class: &str) -> Option<String> {
    let mut rest = html;
    while let Some(position) = rest.find(class) {
        let tag_start = rest[..position].rfind('<')?;
        let open_end = position + rest[position..].find('>')? + 1;
        let tag = &rest[tag_start..open_end];
        let closing = if tag.starts_with("<h1") {
            "</h1>"
        } else if tag.starts_with("<a") {
            "</a>"
        } else {
            "</span>"
        };
        let after = &rest[open_end..];
        let close = after.find(closing).unwrap_or(after.len());
        let mut text = String::new();
        let mut in_tag = false;
        for character in after[..close].chars() {
            match character {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => text.push(character),
                _ => {}
            }
        }
        let value = unescape_html(text.trim());
        if !value.is_empty() {
            return Some(value);
        }
        rest = &rest[position + class.len()..];
    }
    None
}

/// Делит «автор — название» или `<title>` SoundCloud на две части.
fn author_title(raw: &str) -> Option<(String, String)> {
    // Заголовок страницы SoundCloud: «Stream Название by Автор | Listen online…».
    // Его разбираем до `names::parse`: там ` | ` тоже считается разделителем.
    if let Some(rest) = raw.strip_prefix("Stream ") {
        let head = rest.split(" | ").next().unwrap_or(rest).trim();
        if let Some((title, artist)) = head.rsplit_once(" by ") {
            let (artist, title) = (artist.trim(), title.trim());
            if !artist.is_empty() && !title.is_empty() {
                return Some((artist.to_string(), title.to_string()));
            }
        }
    }
    let parts = musicol_core::names::parse(raw);
    if !parts.artist.trim().is_empty() && !parts.title.trim().is_empty() {
        return Some((parts.artist.trim().to_string(), parts.title.trim().to_string()));
    }
    let cleaned = raw.split(" | ").next().unwrap_or(raw).trim();
    if let Some((title, artist)) = cleaned.rsplit_once(" by ") {
        let (artist, title) = (artist.trim(), title.trim());
        if !artist.is_empty() && !title.is_empty() {
            return Some((artist.to_string(), title.to_string()));
        }
    }
    None
}

/// Автор и название трека SoundCloud из HTML страницы: `og:title`, `<title>` или
/// `soundTitle__title` (+ `soundTitle__username`).
pub fn soundcloud_meta_from_html(html: &str) -> Option<(String, String)> {
    if let Some(raw) = meta_og_title(html) {
        if let Some(pair) = author_title(&raw) {
            return Some(pair);
        }
    }
    if let Some(raw) = html_title_tag(html) {
        if let Some(pair) = author_title(&raw) {
            return Some(pair);
        }
    }
    let title = class_text(html, "soundTitle__title")?;
    let artist = class_text(html, "soundTitle__username").unwrap_or_default();
    Some((artist, title))
}

/// Автор и название трека SoundCloud по ссылке на страницу.
pub fn soundcloud_page_meta(track_url: &str) -> Option<(String, String)> {
    let html = fetch_text(track_url)?;
    soundcloud_meta_from_html(&html)
}

pub fn cover_options(query: &Query, sources: Sources, limit: usize) -> Vec<CoverCandidate> {
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let (sender, receiver) = channel();
    let started = Instant::now();
    let mut running = 0;

    let yandex_token = musicol_core::cookies::load_token("yandex");
    // Площадки любят другую азбуку: к вариантам добавляем латиницу и кириллицу.
    let mut variants = query_variants(query);
    for extra in [
        musicol_core::names::to_latin(&query.text()),
        musicol_core::names::to_cyrillic(&query.text()),
    ] {
        if !extra.trim().is_empty() && !variants.contains(&extra) {
            variants.push(extra);
        }
    }
    variants.truncate(3);
    for variant in variants {
        if sources.itunes {
            let sender = sender.clone();
            let variant = variant.clone();
            spawn(&sender, "iTunes", move || itunes_covers(&variant, limit));
            running += 1;
        }
        if sources.deezer {
            let sender = sender.clone();
            let variant = variant.clone();
            spawn(&sender, "Deezer", move || deezer_covers(&variant, limit));
            running += 1;
        }
        if sources.musicbrainz {
            let sender = sender.clone();
            let variant = variant.clone();
            spawn(&sender, "MusicBrainz", move || musicbrainz_covers(&variant, limit));
            running += 1;
        }
        #[cfg(feature = "builtin-downloads")]
        if let Some(token) = yandex_token.clone() {
            let sender = sender.clone();
            let variant = variant.clone();
            spawn(&sender, "Яндекс", move || yandex_covers(&variant, &token, limit));
            running += 1;
        }
        #[cfg(feature = "builtin-downloads")]
        {
            let sender = sender.clone();
            let text = variant.clone();
            spawn(&sender, "SoundCloud", move || {
                let hits = soundcloud_tracks(&Query::new(&text, ""), 1);
                hits.into_iter()
                    .filter_map(|hit| soundcloud_cover_from_url(&hit.url))
                    .take(1)
                    .collect::<Vec<_>>()
            });
            running += 1;
        }
        {
            let sender = sender.clone();
            let text = variant.clone();
            spawn(&sender, "YouTube", move || {
                youtube_covers(&Query::new(&text, ""), limit)
            });
            running += 1;
        }
    }

    let mut found: Vec<CoverCandidate> = Vec::new();
    while running > 0 {
        let left = SEARCH_BUDGET.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        match receiver.recv_timeout(left.min(Duration::from_millis(300))) {
            Ok((_, list)) => {
                running -= 1;
                for candidate in list {
                    if !found.iter().any(|existing| existing.url == candidate.url) {
                        found.push(candidate);
                    }
                }
                if found.len() >= limit {
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // Чужие песни не предлагаем: обложка должна быть от нашего трека.
    // Совпадением считаем общее слово названия или автора длиной от трёх букв.
    let words: Vec<String> = format!("{} {}", query.title, query.artist)
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3)
        .map(|word| word.to_string())
        .collect();
    if !words.is_empty() {
        let mut scored: Vec<(usize, CoverCandidate)> = found
            .iter()
            .filter_map(|candidate| {
                let haystack = format!("{} {}", candidate.title, candidate.artist).to_lowercase();
                let title = musicol_core::names::clean_text(&candidate.title).to_lowercase();
                let wanted = musicol_core::names::clean_text(&query.title).to_lowercase();
                // Исполнитель с площадки должен совпасть, если он известен.
                let artist_ok = query.artist.trim().is_empty()
                    || candidate.artist.trim().is_empty()
                    || artist_matches(&candidate.artist, &query.artist)
                    || artists_overlap(&candidate.artist, &query.artist);
                if !artist_ok {
                    return None;
                }
                let hits = words.iter().filter(|word| haystack.contains(*word)).count();
                let exact = !wanted.is_empty() && title.contains(&wanted);
                // У роликов с YouTube совпадения по одному слову почти всегда мусор
                // («chem» → «Chemical Recipe»): просим два слова или полное название.
                let strong = if candidate.source.contains("YouTube") {
                    exact || hits >= 2
                } else {
                    exact || hits > 0
                };
                if title.is_empty() || strong {
                    Some((hits + usize::from(exact) * words.len(), candidate.clone()))
                } else {
                    None
                }
            })
            .collect();
        // Сначала те, где совпало больше слов: случайные ролики уходят вниз.
        scored.sort_by(|left, right| right.0.cmp(&left.0));
        found = scored.into_iter().map(|(_, candidate)| candidate).collect();
    }
    musicol_core::paths::log_line(&format!(
        "поиск обложки: обложек {} за {} мс",
        found.len(),
        started.elapsed().as_millis()
    ));
    found.truncate(limit);
    found
}

pub fn itunes_covers(variant: &str, limit: usize) -> Vec<CoverCandidate> {
    let url = format!(
        "https://itunes.apple.com/search?term={}&entity=song&limit={}",
        escape(variant),
        limit.max(1)
    );
    let Some(json) = fetch_json(&url) else {
        return Vec::new();
    };
    let Some(items) = json.get("results").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let art = item.get("artworkUrl100")?.as_str()?;
            let big = art.replace("100x100bb", "600x600bb");
            Some(CoverCandidate {
                source: "iTunes",
                url: big,
                title: item
                    .get("trackName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                artist: item
                    .get("artistName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                album: item
                    .get("collectionName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

pub fn deezer_covers(variant: &str, limit: usize) -> Vec<CoverCandidate> {
    let url = format!(
        "https://api.deezer.com/search?q={}&limit={}",
        escape(variant),
        limit.max(1)
    );
    let Some(json) = fetch_json(&url) else {
        return Vec::new();
    };
    let Some(items) = json.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let album = item.get("album")?;
            let url = ["cover_xl", "cover_big", "cover_medium"]
                .iter()
                .find_map(|key| album.get(*key).and_then(Value::as_str))?;
            Some(CoverCandidate {
                source: "Deezer",
                url: url.to_string(),
                title: item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                artist: item
                    .get("artist")
                    .and_then(|artist| artist.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                album: album
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

/// Обложки из Яндекс.Музыки: нужен токен аккаунта.
#[cfg(feature = "builtin-downloads")]
pub fn yandex_covers(variant: &str, token: &str, limit: usize) -> Vec<CoverCandidate> {
    let url = format!(
        "https://api.music.yandex.net/search?text={}&type=track&page=0",
        escape(variant)
    );
    let Ok(body) = browser_get(&url, Some(&format!("OAuth {}", token.trim()))) else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<Value>(&body) else {
        return Vec::new();
    };
    let Some(items) = json
        .get("result")
        .and_then(|result| result.get("tracks"))
        .and_then(|tracks| tracks.get("results"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for item in items.iter().take(limit.max(1)) {
        let Some(album) = item
            .get("albums")
            .and_then(Value::as_array)
            .and_then(|list| list.first())
        else {
            continue;
        };
        let Some(cover) = album.get("coverUri").and_then(Value::as_str) else {
            continue;
        };
        let title = item.get("title").and_then(Value::as_str).unwrap_or_default();
        let artist = item
            .get("artists")
            .and_then(Value::as_array)
            .and_then(|list| list.first())
            .and_then(|artist| artist.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        found.push(CoverCandidate {
            source: "Яндекс",
            url: format!("https://{}", cover.replace("%%", "600x600")),
            title: title.to_string(),
            artist: artist.to_string(),
            album: album
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        });
    }
    found
}

pub fn musicbrainz_covers(variant: &str, limit: usize) -> Vec<CoverCandidate> {
    let url = format!(
        "https://musicbrainz.org/ws/2/release-group/?query={}&fmt=json&limit={}",
        escape(variant),
        limit.max(1)
    );
    let Some(json) = fetch_json_with(&url, Duration::from_secs(4)) else {
        return Vec::new();
    };
    let Some(items) = json.get("release-groups").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?;
            let artist = item
                .get("artist-credit")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|credit| credit.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            Some(CoverCandidate {
                source: "MusicBrainz",
                url: format!("https://coverartarchive.org/release-group/{id}/front-500"),
                title: item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                artist,
                album: item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

/// Тексты, которые пришли с картинкой обложки, нам не нужны — отсекаем мусор.
pub fn pick_cover(candidates: &[CoverCandidate], timeout: Duration) -> Option<(usize, Vec<u8>)> {
    let started = Instant::now();
    for (index, candidate) in candidates.iter().enumerate() {
        let left = timeout.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        if let Some(bytes) = download_bytes(&candidate.url) {
            if !bytes.is_empty() {
                return Some((index, bytes));
            }
        }
    }
    None
}

/// Адрес картинки для проверки размера картинки в тестах и логах.
pub fn image_timeout() -> Duration {
    IMAGE_TIMEOUT
}
