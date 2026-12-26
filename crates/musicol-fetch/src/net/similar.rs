//! Сеть: похожие треки.

use super::*;

/// Поиск на YouTube через yt-dlp: название, канал, длина и ссылка на ролик.
pub fn youtube_tracks(query: &Query, limit: usize) -> Vec<TrackCandidate> {
    if query.text().trim().is_empty() {
        return Vec::new();
    }
    let Ok(ytdlp) = ensure_ytdlp() else {
        return Vec::new();
    };
    let search = format!("ytsearch{}:{} {}", limit, query.artist, query.title);
    let output = ytdlp_command(&ytdlp)
        .args([
            "--encoding",
            "utf-8",
            "--flat-playlist",
            "--no-warnings",
            "--no-playlist",
            "--socket-timeout",
            "15",
            "--print",
            "%(title)s	%(uploader)s	%(duration)s	%(id)s",
            &search,
        ])
        .output()
        .ok();
    let Some(output) = output else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut found = Vec::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        let Some(title) = parts.next() else {
            continue;
        };
        let uploader = parts.next().unwrap_or_default();
        let seconds = parts
            .next()
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0);
        let video = parts.next().unwrap_or_default();
        let title = musicol_core::names::clean_text(title);
        if title.is_empty() || video.is_empty() {
            continue;
        }
        // В названии ролика обычно «автор - песня», а в канале хвост « - Topic».
        let parsed = musicol_core::names::parse(&title);
        let channel = musicol_core::names::clean_artist(uploader.trim_end_matches(" - Topic").trim());
        let (mut artist, mut parsed_title) = if parsed.artist.trim().is_empty() {
            (channel.clone(), title.clone())
        } else {
            (parsed.artist, parsed.title)
        };
        // Разбор не удался, если название совпало с автором или опустело:
        // тогда берём название ролика целиком, а автора — из канала.
        if parsed_title.trim().is_empty() || artist.eq_ignore_ascii_case(&parsed_title) {
            artist = channel.clone();
            parsed_title = title.clone();
        }
        // «Канал - Название» тоже часто пишут в названии ролика.
        if !channel.is_empty() {
            let prefix = format!("{channel} - ");
            if parsed_title
                .to_lowercase()
                .starts_with(&prefix.to_lowercase())
            {
                parsed_title = parsed_title[prefix.len()..].trim().to_string();
            }
        }
        let (artist, title) = (artist, parsed_title);
        found.push(TrackCandidate {
            source: "YouTube".to_string(),
            artist,
            title,
            album: String::new(),
            year: String::new(),
            duration_ms: (seconds * 1000.0) as u64,
            url: format!("https://www.youtube.com/watch?v={video}"),
        });
    }
    found
}

/// Поиск на SoundCloud через yt-dlp. Работает, когда сеть до SoundCloud
/// доходит (в РФ он блокируется, поэтому результат бывает пустым).
pub fn soundcloud_tracks(query: &Query, limit: usize) -> Vec<TrackCandidate> {
    if query.text().trim().is_empty() {
        return Vec::new();
    }
    // SoundCloud плохо ищет длинные латинские запросы: пробуем ещё кириллицей
    // и отдельно по исполнителю — у русских треков вывеска на русском.
    let cyrillic = musicol_core::names::to_cyrillic(&query.text());
    let cyr_title = musicol_core::names::to_cyrillic(&query.title);
    let mut attempts = Vec::new();
    // Лучший вариант — латинский автор и русское название: так треки и подписаны.
    if !cyr_title.trim().is_empty() && !query.artist.trim().is_empty() {
        attempts.push(format!("{} {}", query.artist, cyr_title));
    }
    if !cyr_title.trim().is_empty() {
        attempts.push(cyr_title.clone());
    }
    attempts.push(query.text());
    if !cyrillic.trim().is_empty() && cyrillic != query.text() {
        attempts.push(cyrillic);
    }
    if !query.artist.trim().is_empty() {
        attempts.push(query.artist.clone());
    }
    for text in attempts {
        let found = soundcloud_search(&text, limit);
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

/// Один запрос к поиску SoundCloud через yt-dlp.
pub fn soundcloud_search(text: &str, limit: usize) -> Vec<TrackCandidate> {
    let Ok(ytdlp) = ensure_ytdlp() else {
        return Vec::new();
    };
    let search = format!("scsearch{limit}:{text}");
    let output = ytdlp_command(&ytdlp)
        .args([
            "--encoding",
            "utf-8",
            "--flat-playlist",
            "--no-warnings",
            "--no-playlist",
            "--socket-timeout",
            "12",
            "--print",
            "%(title)s	%(uploader)s	%(duration)s	%(webpage_url)s",
            &search,
        ])
        .output()
        .ok();
    let Some(output) = output else {
        return Vec::new();
    };
    musicol_core::paths::log_action(&format!(
        "поиск SoundCloud «{text}»: код {}, строк {}, ошибок {}",
        output
            .status
            .code()
            .map(|code| code.to_string())
            .unwrap_or_else(|| "нет".to_string()),
        String::from_utf8_lossy(&output.stdout).lines().count(),
        String::from_utf8_lossy(&output.stderr).lines().count()
    ));
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut found = Vec::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        let Some(raw_title) = parts.next() else {
            continue;
        };
        let uploader = parts.next().unwrap_or_default();
        let seconds = parts
            .next()
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0);
        let url = parts.next().unwrap_or_default();
        if url.is_empty() || url.contains("api.soundcloud.com") {
            continue;
        }
        let title = musicol_core::names::clean_text(raw_title);
        if title.is_empty() {
            continue;
        }
        let parsed = musicol_core::names::parse(&title);
        let (artist, title) = if !parsed.artist.trim().is_empty() {
            (parsed.artist, parsed.title)
        } else {
            (musicol_core::names::clean_artist(uploader), title)
        };
        found.push(TrackCandidate {
            source: "SoundCloud".to_string(),
            artist,
            title,
            album: String::new(),
            year: String::new(),
            duration_ms: (seconds * 1000.0) as u64,
            url: url.to_string(),
        });
    }
    found
}

/// Имена относятся к одному исполнителю: одно входит в другое или есть общее слово.
fn artist_name_matches(wanted: &str, found: &str) -> bool {
    let clean = |value: &str| musicol_core::names::clean_text(value).to_lowercase();
    let wanted = clean(wanted);
    let found = clean(found);
    if wanted.is_empty() || found.is_empty() {
        return false;
    }
    if wanted.contains(&found) || found.contains(&wanted) {
        return true;
    }
    wanted
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3)
        .any(|word| found.contains(word))
}

/// Аватар исполнителя на SoundCloud: страница автора и её `og:image`.
pub fn soundcloud_artist_avatar(name: &str) -> Option<String> {
    let ytdlp = ensure_ytdlp().ok()?;
    let search = format!("scsearch1:{name}");
    let output = ytdlp_command(&ytdlp)
        .args([
            "--encoding",
            "utf-8",
            "--flat-playlist",
            "--no-warnings",
            "--no-playlist",
            "--socket-timeout",
            "12",
            "--print",
            "%(uploader)s\t%(uploader_url)s",
            &search,
        ])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let mut parts = line.split('\t');
        let uploader = parts.next().unwrap_or_default();
        let page = parts.next().unwrap_or_default();
        if page.is_empty() || !is_link(page) || !artist_name_matches(name, uploader) {
            continue;
        }
        return soundcloud_cover_from_url(page).map(|cover| cover.url);
    }
    None
}

pub fn yandex_artist_avatar_json(json: &Value, name: &str) -> Option<String> {
    let items = json
        .pointer("/result/artists/results")
        .and_then(Value::as_array)?;
    let pick = items
        .iter()
        .find(|item| {
            item.get("name")
                .and_then(Value::as_str)
                .map(|found| artist_name_matches(name, found))
                .unwrap_or(false)
        })
        .or_else(|| items.first())?;
    let raw = pick
        .pointer("/cover/uri")
        .and_then(Value::as_str)
        .or_else(|| pick.get("coverUri").and_then(Value::as_str))
        .or_else(|| pick.pointer("/ogImage/uri").and_then(Value::as_str))?
        .trim();
    if raw.is_empty() {
        return None;
    }
    Some(format!("https://{}", raw.replace("%%", "400x400")))
}

/// Аватар исполнителя из Яндекс.Музыки по токену аккаунта.
pub fn yandex_artist_avatar(name: &str, token: &str) -> Option<String> {
    let url = format!(
        "https://api.music.yandex.net/search?text={}&type=artist&page=0",
        escape(name)
    );
    let body = browser_get(&url, Some(&format!("OAuth {}", token.trim()))).ok()?;
    let json: Value = serde_json::from_str(&body).ok()?;
    yandex_artist_avatar_json(&json, name)
}

/// Картинка исполнителя: SoundCloud, если не нашлось — Яндекс.Музыка.
pub fn artist_icon_url(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    if let Some(url) = soundcloud_artist_avatar(name) {
        return Some(url);
    }
    let token = musicol_core::cookies::load_token("yandex")?;
    yandex_artist_avatar(name, &token)
}

/// Похожие треки: тот же исполнитель на площадках, кроме самого трека.
pub fn similar_options_for(query: &Query, sources: Sources, budget: Duration) -> Vec<TrackCandidate> {
    if query.artist.trim().is_empty() {
        return Vec::new();
    }
    let artist_query = Query::new(&query.artist, "");
    let found = metadata_options_for(&artist_query, sources, budget);
    let wanted = musicol_core::names::clean_text(&query.title).to_lowercase();
    // Одна и та же песня бывает записана и латиницей, и кириллицей.
    let wanted_cyr = musicol_core::names::to_cyrillic(&wanted).to_lowercase();
    let wanted_artist = musicol_core::names::clean_text(&query.artist).to_lowercase();
    let mut result: Vec<TrackCandidate> = Vec::new();
    for candidate in found {
        let title = musicol_core::names::clean_text(&candidate.title).to_lowercase();
        let title_cyr = musicol_core::names::to_cyrillic(&title).to_lowercase();
        let same_song = !wanted.is_empty()
            && (title == wanted || (!wanted_cyr.is_empty() && title_cyr == wanted_cyr));
        if same_song {
            continue;
        }
        // Другой исполнитель — это уже не «похожий трек» этого.
        if !artist_matches(&candidate.artist, &wanted_artist) {
            continue;
        }
        // Одна и та же песня с разных площадок — одна строка: названия
        // отличаются только знаками препинания и пометками версии.
        if let Some(same) = result.iter_mut().find(|existing| {
            musicol_core::names::clean_text(&existing.title).to_lowercase() == title
        }) {
            if !same.source.contains(&candidate.source) {
                same.source = format!("{}, {}", same.source, candidate.source);
            }
            if same.album.trim().is_empty() {
                same.album = candidate.album;
            }
            continue;
        }
        result.push(candidate);
        if result.len() >= 20 {
            break;
        }
    }
    // Строки с альбомом понятнее пустых, внутри — по названию.
    result.sort_by_key(|candidate| {
        (candidate.album.trim().is_empty(), candidate.title.to_lowercase())
    });
    result
}

/// Треки из Яндекс.Музыки: нужен OAuth-токен аккаунта.
pub fn yandex_tracks(query: &Query, limit: usize) -> Vec<TrackCandidate> {
    let Some(token) = musicol_core::cookies::load_token("yandex") else {
        return Vec::new();
    };
    let text = format!("{} {}", query.artist, query.title);
    let url = format!(
        "https://api.music.yandex.net/search?text={}&type=track&page=0",
        escape(text.trim())
    );
    let Ok(body) = browser_get(&url, Some(&format!("OAuth {}", token.trim()))) else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<Value>(&body) else {
        return Vec::new();
    };
    yandex_tracks_json(&json, limit)
}

pub fn yandex_tracks_json(json: &Value, limit: usize) -> Vec<TrackCandidate> {
    let Some(items) = json
        .get("result")
        .and_then(|result| result.get("tracks"))
        .and_then(|tracks| tracks.get("results"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .take(limit.max(1))
        .filter_map(|item| {
            let title = item.get("title").and_then(Value::as_str)?;
            let artist = item
                .get("artists")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|artist| artist.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let album = item
                .get("albums")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|album| album.get("title"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
            Some(TrackCandidate {
                source: "Яндекс".to_string(),
                artist: artist.to_string(),
                title: title.to_string(),
                album: album.to_string(),
                year: year_of(
                    item.get("albums")
                        .and_then(Value::as_array)
                        .and_then(|list| list.first())
                        .and_then(|album| album.get("year"))
                        .and_then(Value::as_u64)
                        .map(|year| year.to_string())
                        .as_deref(),
                ),
                duration_ms: item.get("durationMs").and_then(Value::as_u64).unwrap_or(0),
                url: format!("https://music.yandex.ru/track/{id}"),
            })
        })
        .collect()
}
