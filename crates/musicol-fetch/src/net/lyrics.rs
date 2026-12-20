//! Сеть: поиск текстов.

use super::*;

/// Тексты: LRCLIB (синхронизированные) и lyrics.ovh (обычный текст).
pub fn lyrics_options_for(query: &Query) -> Vec<LyricsCandidate> {
    if query.is_empty() {
        return Vec::new();
    }
    let (sender, receiver) = channel();
    let started = Instant::now();
    let mut running = 0;

    {
        let sender = sender.clone();
        let query = query.clone();
        std::thread::Builder::new()
            .name("musicol-lyrics-lrclib".into())
            .spawn(move || {
                let _ = sender.send(("LRCLIB", lrclib_lyrics(&query)));
            })
            .ok();
        running += 1;
    }
    {
        let sender = sender.clone();
        let query = query.clone();
        std::thread::Builder::new()
            .name("musicol-lyrics-ovh".into())
            .spawn(move || {
                let _ = sender.send(("lyrics.ovh", ovh_lyrics(&query)));
            })
            .ok();
        running += 1;
    }
    {
        let sender = sender.clone();
        let query = query.clone();
        std::thread::Builder::new()
            .name("musicol-lyrics-netease".into())
            .spawn(move || {
                let _ = sender.send(("NetEase", netease_lyrics(&query)));
            })
            .ok();
        running += 1;
    }
    {
        let sender = sender.clone();
        let query = query.clone();
        std::thread::Builder::new()
            .name("musicol-lyrics-genius".into())
            .spawn(move || {
                let _ = sender.send(("Genius", genius_lyrics(&query)));
            })
            .ok();
        running += 1;
    }

    let mut found = Vec::new();
    while running > 0 {
        let left = SEARCH_BUDGET.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        match receiver.recv_timeout(left.min(Duration::from_millis(300))) {
            Ok((source, text)) => {
                running -= 1;
                if let Some(text) = text {
                    let synced = musicol_core::lyrics::LyricsDoc::parse(&text).is_synced();
                    found.push(LyricsCandidate {
                        source,
                        text,
                        synced,
                    });
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    musicol_core::paths::log_line(&format!(
        "поиск текста: вариантов {} за {} мс",
        found.len(),
        started.elapsed().as_millis()
    ));
    found
}

/// Лучший из найденных текстов: синхронизированный важнее обычного, а среди
/// синхронизированных — самый подробный.
pub fn best_lyrics(candidates: &[LyricsCandidate]) -> Option<LyricsCandidate> {
    candidates
        .iter()
        .max_by_key(|candidate| (candidate.synced, candidate.text.lines().count()))
        .cloned()
}

pub fn lrclib_lyrics(query: &Query) -> Option<String> {
    if query.artist.trim().is_empty() || query.title.trim().is_empty() {
        return None;
    }
    // Точное совпадение по длительности — самый надёжный путь.
    if query.duration_ms > 0 {
        let url = format!(
            "https://lrclib.net/api/get?artist_name={}&track_name={}&duration={}",
            escape(&query.artist),
            escape(&query.title),
            query.duration_ms / 1000
        );
        if let Some(json) = fetch_json(&url) {
            if let Some(text) = lrclib_pick(&[json], query, 15.0) {
                return Some(text);
            }
        }
    }
    let url = format!(
        "https://lrclib.net/api/search?track_name={}&artist_name={}",
        escape(&query.title),
        escape(&query.artist)
    );
    let json = fetch_json(&url)?;
    let items = json.as_array()?;
    lrclib_pick(items, query, 12.0)
}

/// Выбирает текст, который действительно относится к треку: автор и название
/// должны совпасть, а длительность — не расходиться больше допуска.
pub fn lrclib_pick(items: &[Value], query: &Query, tolerance_s: f64) -> Option<String> {
    let mut best: Option<(u8, bool, f64, String)> = None;
    for item in items.iter().take(10) {
        let artist = item
            .get("artistName")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let title = item.get("trackName").and_then(Value::as_str).unwrap_or_default();
        let duration = item.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
        if !title_matches(title, &query.title) {
            continue;
        }
        let artist_ok = query.artist.trim().is_empty() || artist_matches(artist, &query.artist);
        let known = query.duration_ms > 0 && duration > 0.0;
        let diff = if known {
            (duration - query.duration_ms as f64 / 1000.0).abs()
        } else {
            f64::MAX
        };
        // Совпал автор и длина — это точно он. Совпала только длина до двух секунд —
        // значит, скорее всего, тот же трек, просто автор записан иначе.
        // Длительность неизвестна — доверяем автору и названию.
        let strong = artist_ok && (!known || diff <= tolerance_s);
        let same_length = known && diff <= 2.0;
        if !strong && !same_length {
            continue;
        }
        let rank = u8::from(strong) * 2 + u8::from(artist_ok);
        let text = item
            .get("syncedLyrics")
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
            .or_else(|| {
                item.get("plainLyrics")
                    .and_then(Value::as_str)
                    .filter(|text| !text.trim().is_empty())
            });
        let Some(text) = text else {
            continue;
        };
        let synced = text.lines().any(|line| line.trim_start().starts_with('['));
        let better = match &best {
            None => true,
            Some((best_rank, best_synced, best_diff, _)) => {
                rank > *best_rank
                    || (rank == *best_rank
                        && ((synced && !*best_synced)
                            || (synced == *best_synced && diff < *best_diff)))
            }
        };
        if better {
            best = Some((rank, synced, diff, text.to_string()));
        }
    }
    best.map(|(_, _, _, text)| text)
}

/// Совпадают ли названия с точностью до очистки.
pub fn title_matches(found: &str, wanted: &str) -> bool {
    let found = musicol_core::names::clean_text(found).to_lowercase();
    let wanted = musicol_core::names::clean_text(wanted).to_lowercase();
    if found.is_empty() || wanted.is_empty() {
        return false;
    }
    found == wanted || found.contains(&wanted) || wanted.contains(&found)
}

pub fn netease_songs_json(json: &Value) -> Vec<NeteaseSong> {
    let Some(items) = json
        .get("result")
        .and_then(|result| result.get("songs"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let id = item.get("id").and_then(Value::as_u64)?;
            let title = item.get("name").and_then(Value::as_str)?.to_string();
            let artist = item
                .get("artists")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            Some(NeteaseSong {
                id,
                title,
                artist,
                duration_ms: item.get("duration").and_then(Value::as_u64).unwrap_or(0),
            })
        })
        .collect()
}

/// Выбирает песню, которая точно про этот трек: название, автор и длина в допуске.
pub fn netease_pick(songs: &[NeteaseSong], query: &Query, tolerance_s: f64) -> Option<u64> {
    let mut best: Option<(u8, f64, u64)> = None;
    for song in songs.iter().take(8) {
        if !title_matches(&song.title, &query.title) {
            continue;
        }
        let artist_ok = query.artist.trim().is_empty() || artist_matches(&song.artist, &query.artist);
        let diff = if query.duration_ms > 0 && song.duration_ms > 0 {
            (song.duration_ms as f64 / 1000.0 - query.duration_ms as f64 / 1000.0).abs()
        } else {
            f64::MAX
        };
        let strong = artist_ok && (query.duration_ms == 0 || song.duration_ms == 0 || diff <= tolerance_s);
        if !strong {
            continue;
        }
        let rank = u8::from(artist_ok) * 2;
        let better = match best {
            None => true,
            Some((best_rank, best_diff, _)) => rank > best_rank || (rank == best_rank && diff < best_diff),
        };
        if better {
            best = Some((rank, diff, song.id));
        }
    }
    best.map(|(_, _, id)| id)
}

/// Текст из ответа NetEase: поле `lrc.lyric`, если в нём есть таймкоды.
pub fn netease_lyric_json(json: &Value) -> Option<String> {
    let text = json
        .get("lrc")
        .and_then(|lrc| lrc.get("lyric"))
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    if text.is_empty() || !text.contains('[') {
        return None;
    }
    Some(text)
}

/// Тексты из NetEase: синхронизированные, часто есть даже для русских треков.
pub fn netease_lyrics(query: &Query) -> Option<String> {
    if query.title.trim().is_empty() {
        return None;
    }
    let text = format!("{} {}", query.artist, query.title);
    let search = format!(
        "https://music.163.com/api/search/get?s={}&type=1&limit=6",
        escape(text.trim())
    );
    let body = browser_get(&search, None).ok()?;
    let json: Value = serde_json::from_str(&body).ok()?;
    let id = netease_pick(&netease_songs_json(&json), query, 12.0)?;
    let url = format!("https://music.163.com/api/song/lyric?id={id}&lv=-1&kv=-1&tv=-1");
    let body = browser_get(&url, None).ok()?;
    let json: Value = serde_json::from_str(&body).ok()?;
    netease_lyric_json(&json)
}

/// Текст с Genius: ищет через их открытый поиск, страницу разбирает регуляркой.
/// У редких русских треков это единственный источник, где текст вообще есть.
pub fn genius_lyrics(query: &Query) -> Option<String> {
    if query.title.trim().is_empty() && query.artist.trim().is_empty() {
        return None;
    }
    let mut best: Vec<String> = Vec::new();
    // Сначала точный запрос «автор + название», потом по одному автору:
    // у русских треков на Genius название часто записано и латиницей.
    // Первые два имени из списка авторов: «madk1d, cupsize» → «madk1d cupsize».
    let short_artist = query
        .artist
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    // Genius плохо ищет длинные запросы: берём первые три слова названия.
    let short_title = query
        .title
        .split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join(" ");
    for (text, strict_title) in [
        (format!("{} {}", query.artist, query.title), false),
        (format!("{} {}", short_artist, short_title), false),
        (format!("{short_artist} {}", query.title), false),
        (short_artist.clone(), true),
        (format!("{}", query.artist), true),
        (musicol_core::names::to_cyrillic(&query.text()), false),
    ] {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let url = format!("https://genius.com/api/search/multi?q={}", escape(text));
        let Some(json) = genius_json(&url) else {
            continue;
        };
        for (url, title) in genius_song_hits(&json, query) {
            if strict_title && !same_song_title(&title, &query.title) {
                continue;
            }
            if !best.contains(&url) {
                best.push(url);
            }
        }
        if !best.is_empty() {
            break;
        }
    }
    for url in best.into_iter().take(2) {
        if let Some(text) = genius_page_lyrics(&url) {
            return Some(text);
        }
    }
    None
}

/// Совпадает ли название с искомым: «Круче чем вы (feat…)» и «круче чем вы».
pub fn same_song_title(found: &str, wanted: &str) -> bool {
    let cut = |value: &str| {
        musicol_core::names::clean_text(value)
            .to_lowercase()
            .split('(')
            .next()
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let found = cut(found);
    let wanted = cut(wanted);
    !wanted.is_empty()
        && !found.is_empty()
        && (found.contains(&wanted) || wanted.contains(&found))
}

/// Запрос к Genius через curl.exe: их Cloudflare не пускает встроенный клиент
/// (403 на любой набор заголовков), а обычный curl проходит.
pub fn genius_fetch(url: &str) -> Option<String> {
    let output = hidden(std::path::Path::new("curl"))
        .args([
            "-sS",
            "-L",
            "-m",
            "20",
            "-A",
            BROWSER_AGENT,
            "-H",
            "Accept: application/json, text/plain, */*",
            "-H",
            "Accept-Language: en-US,en;q=0.9,ru;q=0.8",
            url,
        ])
        .output()
        .map_err(|error| musicol_core::paths::log_line(&format!("genius: curl не запустился: {error}")))
        .ok()?;
    if !output.status.success() {
        musicol_core::paths::log_line(&format!(
            "genius: curl {} {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).lines().next().unwrap_or("")
        ));
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    musicol_core::paths::log_line(&format!("genius: ответ {} байт", text.len()));
    Some(text)
}

/// Разбор ответа поиска Genius.
pub fn genius_json(url: &str) -> Option<Value> {
    let text = genius_fetch(url)?;
    serde_json::from_str(&text).ok()
}

/// Песни из ответа поиска Genius: адрес и название. Сначала те, где совпал автор.
pub fn genius_song_hits(json: &Value, query: &Query) -> Vec<(String, String)> {
    let mut good: Vec<(String, String)> = Vec::new();
    let sections = json
        .pointer("/response/sections")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for section in sections {
        let hits = section
            .get("hits")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for hit in hits {
            if hit.get("type").and_then(Value::as_str) != Some("song") {
                continue;
            }
            let Some(song) = hit.get("result") else {
                continue;
            };
            let Some(url) = song.get("url").and_then(Value::as_str) else {
                continue;
            };
            let title = song
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let artist = song
                .pointer("/primary_artist/name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            // Чужого исполнителя не берём вовсе: иначе к «sayko» приходит
            // французская песня, где совпало одно слово.
            if !query.artist.trim().is_empty() && !artist_matches(artist, &query.artist) {
                continue;
            }
            good.push((url.to_string(), title));
        }
    }
    good
}

/// Разбирает страницу Genius: текст лежит в блоках data-lyrics-container.
pub fn genius_page_lyrics(url: &str) -> Option<String> {
    let html = genius_fetch(url)?;
    let block = regex::Regex::new(r#"(?s)data-lyrics-container="true"[^>]*>(.*?)</div>"#).ok()?;
    let br = regex::Regex::new(r"(?i)<br\s*/?>").ok()?;
    let tag = regex::Regex::new(r"<[^>]+>").ok()?;
    let mut pieces: Vec<String> = Vec::new();
    for capture in block.captures_iter(&html) {
        let inner = br.replace_all(&capture[1], "\n");
        let text = tag.replace_all(&inner, "");
        pieces.push(unescape_html(&text));
    }
    // Genius подмешивает в блок служебные строки и рекламу.
    let noise = ["Contributors", "You might also like", "Embed", "Read more"];
    let mut lines: Vec<String> = Vec::new();
    for line in pieces.join("\n").lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            lines.push(String::new());
            continue;
        }
        let first_word = trimmed.split_whitespace().next().unwrap_or_default();
        if first_word.chars().all(|c| c.is_ascii_digit())
            && trimmed.to_lowercase().contains("contributor")
        {
            continue;
        }
        if noise.iter().any(|word| trimmed.contains(word)) {
            continue;
        }
        lines.push(trimmed.to_string());
    }
    while lines.first().is_some_and(|line| line.is_empty()) {
        lines.remove(0);
    }
    let text = lines.join("\n");
    let text = text.trim();
    if text.lines().count() < 4 {
        return None;
    }
    Some(text.to_string())
}

pub fn unescape_html(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

pub fn ovh_lyrics(query: &Query) -> Option<String> {
    if query.artist.is_empty() || query.title.is_empty() {
        return None;
    }
    let url = format!(
        "https://api.lyrics.ovh/v1/{}/{}",
        escape(&query.artist),
        escape(&query.title)
    );
    let json = fetch_json(&url)?;
    json.get("lyrics")
        .and_then(Value::as_str)
        .map(|text| text.trim().to_string())
}
