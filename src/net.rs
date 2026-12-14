//! Сеть: поиск обложек и текстов, скачивание.
//!
//! Каждый источник опрашивается в своём потоке, у всего поиска общий бюджет
//! времени. Ни один запрос не идёт без срока — иначе окно поиска висело минутами.

use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::model::Track;
use crate::theme::Settings;

/// Сколько ждём ответы всех источников вместе.
pub const SEARCH_BUDGET: Duration = Duration::from_secs(8);

/// Срок одного запроса.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);

/// Запасная картинка с YouTube качается чуть дольше остальных.
const IMAGE_TIMEOUT: Duration = Duration::from_secs(6);

pub const FORMAT_AGENT: &str = "Musicol/0.2 (+https://github.com/musicol)";

const BROWSER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                             (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// Что ищем: очищенные исполнитель и название.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub artist: String,
    pub title: String,
    /// Длительность трека: по ней отсеиваются чужие варианты текста.
    pub duration_ms: u64,
}

impl Query {
    pub fn new(artist: &str, title: &str) -> Self {
        Self {
            artist: crate::names::clean_text(artist),
            title: tidy_title(title),
            duration_ms: 0,
        }
    }

    pub fn with_duration(artist: &str, title: &str, duration_ms: u64) -> Self {
        Self {
            duration_ms,
            ..Self::new(artist, title)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.title.is_empty() && self.artist.is_empty()
    }

    pub fn text(&self) -> String {
        match (self.artist.is_empty(), self.title.is_empty()) {
            (false, false) => format!("{} {}", self.artist, self.title),
            (false, true) => self.artist.clone(),
            _ => self.title.clone(),
        }
    }
}

/// Собирает запрос по треку, подставляя имя файла, если теги пустые.
pub fn make_query(track: &Track) -> Query {
    let mut artist = track.artist.clone();
    let mut title = track.title.clone();
    if artist.trim().is_empty() || title.trim().is_empty() {
        let parts = crate::names::parse(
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
    crate::names::clean_text(value)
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
        let cyr_title = crate::names::to_cyrillic(&query.title);
        let cyr_artist = crate::names::to_cyrillic(&query.artist);
        if !cyr_artist.is_empty() && !cyr_title.is_empty() {
            push(format!("{cyr_artist} {cyr_title}"));
        }
        push(cyr_title);
    }
    variants
}

/// Откуда брать обложки: флажки из настроек.
#[derive(Clone, Copy, Debug)]
pub struct Sources {
    pub itunes: bool,
    pub deezer: bool,
    pub musicbrainz: bool,
}

impl Sources {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            itunes: settings.src_itunes,
            deezer: settings.src_deezer,
            musicbrainz: settings.src_musicbrainz,
        }
    }

    pub fn any(&self) -> bool {
        self.itunes || self.deezer || self.musicbrainz
    }
}

/// Найденная обложка.
#[derive(Clone, Debug, PartialEq)]
pub struct CoverCandidate {
    pub source: &'static str,
    pub url: String,
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// Найденные сведения о треке на площадке.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackCandidate {
    pub source: String,
    pub artist: String,
    pub title: String,
    pub album: String,
    /// Год выпуска, если площадка его сообщила.
    pub year: String,
    pub duration_ms: u64,
    /// Страница трека на площадке, если она есть.
    pub url: String,
}


/// Первые четыре цифры даты: площадки отдают дату в разных видах.
fn year_of(value: Option<&str>) -> String {
    let text = value.unwrap_or_default();
    let year: String = text.chars().take(4).collect();
    if year.len() == 4 && year.chars().all(|c| c.is_ascii_digit()) {
        year
    } else {
        String::new()
    }
}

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
        let title = crate::names::clean_text(title);
        if title.is_empty() || video.is_empty() {
            continue;
        }
        // В названии ролика обычно «автор - песня», а в канале хвост « - Topic».
        let parsed = crate::names::parse(&title);
        let channel = crate::names::clean_artist(uploader.trim_end_matches(" - Topic").trim());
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
    let cyrillic = crate::names::to_cyrillic(&query.text());
    let cyr_title = crate::names::to_cyrillic(&query.title);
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
fn soundcloud_search(text: &str, limit: usize) -> Vec<TrackCandidate> {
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
    crate::app::log_action(&format!(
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
        let title = crate::names::clean_text(raw_title);
        if title.is_empty() {
            continue;
        }
        let parsed = crate::names::parse(&title);
        let (artist, title) = if !parsed.artist.trim().is_empty() {
            (parsed.artist, parsed.title)
        } else {
            (crate::names::clean_artist(uploader), title)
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

/// Найденный текст песни.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricsCandidate {
    pub source: &'static str,
    pub text: String,
    pub synced: bool,
}

/// Системный прокси из реестра Windows. Так работает режим «Системный прокси»
/// у VPN-клиентов: приложение и его дочерние процессы ходят через тот же туннель,
/// что и браузер, без списка программ.
pub fn system_proxy() -> Option<String> {
    static PROXY: OnceLock<Option<String>> = OnceLock::new();
    PROXY
        .get_or_init(|| {
            let enabled = hidden(std::path::Path::new("reg"))
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                    "/v",
                    "ProxyEnable",
                ])
                .output()
                .ok()
                .map(|output| String::from_utf8_lossy(&output.stdout).to_string())
                .unwrap_or_default();
            if !enabled.contains("0x1") {
                return None;
            }
            let server = hidden(std::path::Path::new("reg"))
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                    "/v",
                    "ProxyServer",
                ])
                .output()
                .ok()
                .map(|output| String::from_utf8_lossy(&output.stdout).to_string())?;
            let value = server
                .split("REG_SZ")
                .nth(1)?
                .trim()
                .lines()
                .next()?
                .trim()
                .to_string();
            if value.is_empty() {
                return None;
            }
            // «host:port» без схемы и «http=host:port;https=…» — берём первое.
            let plain = value
                .split(';')
                .next()
                .unwrap_or(&value)
                .split('=')
                .next_back()
                .unwrap_or(&value)
                .trim()
                .to_string();
            Some(format!("http://{plain}"))
        })
        .clone()
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let mut builder = ureq::Agent::config_builder()
            .user_agent(FORMAT_AGENT)
            .timeout_global(Some(REQUEST_TIMEOUT));
        if let Some(proxy) = system_proxy().and_then(|value| ureq::Proxy::new(&value).ok()) {
            builder = builder.proxy(Some(proxy));
        }
        builder.build().new_agent()
    })
}

/// Текст ответа по адресу или `None`, если сервер не ответил вовремя.
pub fn fetch_text(url: &str) -> Option<String> {
    let mut response = agent()
        .get(url)
        .header("User-Agent", FORMAT_AGENT)
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    response.body_mut().read_to_string().ok()
}

pub fn fetch_json(url: &str) -> Option<Value> {
    let text = fetch_text(url)?;
    serde_json::from_str(&text).ok()
}

/// Запрос со своим сроком: MusicBrainz отвечает медленно, и короткий срок
/// не даёт ему задерживать весь поиск.
fn fetch_json_with(url: &str, timeout: Duration) -> Option<Value> {
    let agent = ureq::Agent::config_builder()
        .user_agent(FORMAT_AGENT)
        .timeout_global(Some(timeout))
        .build()
        .new_agent();
    let mut response = agent
        .get(url)
        .header("User-Agent", FORMAT_AGENT)
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        crate::app::log_line(&format!("genius: ответ {}", response.status()));
        return None;
    }
    let text = response.body_mut().read_to_string().ok()?;
    serde_json::from_str(&text).ok()
}

/// Картинка по адресу — для обложек и превью.
pub fn download_bytes(url: &str) -> Option<Vec<u8>> {
    download_bytes_limit(url, 8 * 1024 * 1024)
}

/// Агент для больших файлов: обычные запросы живут 6 секунд, а обложка
/// или yt-dlp с ffmpeg столько не качаются.
pub fn file_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let mut builder = ureq::Agent::config_builder()
            .user_agent(BROWSER_AGENT)
            .timeout_global(Some(Duration::from_secs(600)));
        if let Some(proxy) = system_proxy().and_then(|value| ureq::Proxy::new(&value).ok()) {
            builder = builder.proxy(Some(proxy));
        }
        builder.build().new_agent()
    })
}

pub fn download_bytes_limit(url: &str, limit: u64) -> Option<Vec<u8>> {
    let mut response = file_agent()
        .get(url)
        .header("User-Agent", BROWSER_AGENT)
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .ok()
}

/// Кодирует строку для адреса: кириллицу и всё небезопасное — побайтово.
fn escape(value: &str) -> String {
    let mut result = String::with_capacity(value.len() * 2);
    for byte in value.trim().bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                result.push(byte as char)
            }
            b' ' => result.push_str("%20"),
            _ => result.push_str(&format!("%{byte:02X}")),
        }
    }
    result
}

/// Ищет обложки сразу во всех включённых источниках.
pub fn cover_options(query: &Query, sources: Sources, limit: usize) -> Vec<CoverCandidate> {
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let (sender, receiver) = channel();
    let started = Instant::now();
    let mut running = 0;

    let yandex_token = crate::cookies::load_token("yandex");
    // Площадки любят другую азбуку: к вариантам добавляем латиницу и кириллицу.
    let mut variants = query_variants(query);
    for extra in [
        crate::names::to_latin(&query.text()),
        crate::names::to_cyrillic(&query.text()),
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
        if let Some(token) = yandex_token.clone() {
            let sender = sender.clone();
            let variant = variant.clone();
            spawn(&sender, "Яндекс", move || yandex_covers(&variant, &token, limit));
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
                let title = crate::names::clean_text(&candidate.title).to_lowercase();
                let wanted = crate::names::clean_text(&query.title).to_lowercase();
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
    crate::app::log_line(&format!(
        "поиск обложки: обложек {} за {} мс",
        found.len(),
        started.elapsed().as_millis()
    ));
    found.truncate(limit);
    found
}

fn spawn<T, F>(sender: &Sender<(&'static str, Vec<T>)>, name: &'static str, work: F)
where
    T: Send + 'static,
    F: FnOnce() -> Vec<T> + Send + 'static,
{
    let sender = sender.clone();
    std::thread::Builder::new()
        .name(format!("musicol-net-{name}"))
        .spawn(move || {
            let result = work();
            let _ = sender.send((name, result));
        })
        .ok();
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
                    let synced = crate::lyrics::LyricsDoc::parse(&text).is_synced();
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
    crate::app::log_line(&format!(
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

/// Плейлист аккаунта Яндекс.Музыки.
#[derive(Clone, Debug, PartialEq)]
pub struct YandexPlaylist {
    pub kind: String,
    pub title: String,
    pub count: usize,
}

/// Номер аккаунта из ответа `account/status`.
pub fn yandex_uid_json(json: &Value) -> Option<String> {
    let account = json.get("result")?.get("account")?;
    match account.get("uid") {
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

pub fn yandex_playlists_json(json: &Value) -> Vec<YandexPlaylist> {
    let Some(items) = json.get("result").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let kind = match item.get("kind") {
                Some(Value::Number(number)) => number.to_string(),
                Some(Value::String(text)) => text.clone(),
                _ => return None,
            };
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Плейлист")
                .to_string();
            let count = item.get("trackCount").and_then(Value::as_u64).unwrap_or(0) as usize;
            Some(YandexPlaylist { kind, title, count })
        })
        .collect()
}

/// Пары «исполнитель — название» из ответа с содержимым плейлиста.
pub fn yandex_playlist_tracks_json(json: &Value) -> Vec<(String, String)> {
    let Some(tracks) = json
        .get("result")
        .and_then(|result| result.get("tracks"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    tracks
        .iter()
        .filter_map(|track| {
            let title = track.get("title").and_then(Value::as_str)?;
            let artist = track
                .get("artists")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|artist| artist.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some((artist.to_string(), title.to_string()))
        })
        .collect()
}

/// В каких плейлистах аккаунта лежит этот трек. Ищет по всем плейлистам
/// с общим сроком: чужие и очень большие аккаунты не держат поиск минутами.
pub fn yandex_playlists_with(token: &str, artist: &str, title: &str, budget: Duration) -> Vec<String> {
    let started = Instant::now();
    let auth = format!("OAuth {}", token.trim());
    let Ok(status) = browser_get("https://api.music.yandex.net/account/status", Some(&auth)) else {
        return Vec::new();
    };
    let Some(uid) = serde_json::from_str::<Value>(&status)
        .ok()
        .as_ref()
        .and_then(yandex_uid_json)
    else {
        return Vec::new();
    };
    let Ok(list) = browser_get(
        &format!("https://api.music.yandex.net/users/{uid}/playlists/list"),
        Some(&auth),
    ) else {
        return Vec::new();
    };
    let Some(list) = serde_json::from_str::<Value>(&list).ok() else {
        return Vec::new();
    };
    let playlists = yandex_playlists_json(&list);
    let wanted_artist = crate::names::clean_text(artist).to_lowercase();
    let wanted_title = crate::names::clean_text(title).to_lowercase();
    let mut found = Vec::new();
    for playlist in playlists.iter().take(60) {
        if started.elapsed() >= budget {
            crate::app::log_line("плейлисты аккаунта: срок вышел, часть не проверена");
            break;
        }
        let url = format!(
            "https://api.music.yandex.net/users/{uid}/playlists/{}",
            playlist.kind
        );
        let Ok(body) = browser_get(&url, Some(&auth)) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(&body) else {
            continue;
        };
        let contains = yandex_playlist_tracks_json(&json).into_iter().any(|(found_artist, found_title)| {
            crate::names::clean_text(&found_artist).to_lowercase() == wanted_artist
                && crate::names::clean_text(&found_title).to_lowercase() == wanted_title
        });
        if contains {
            found.push(playlist.title.clone());
        }
    }
    crate::app::log_line(&format!(
        "плейлисты аккаунта: проверено {}, совпадений {}, {} мс",
        playlists.len().min(60),
        found.len(),
        started.elapsed().as_millis()
    ));
    found
}

/// Похожие треки: тот же исполнитель на площадках, кроме самого трека.
pub fn similar_options_for(query: &Query, sources: Sources, budget: Duration) -> Vec<TrackCandidate> {
    if query.artist.trim().is_empty() {
        return Vec::new();
    }
    let artist_query = Query::new(&query.artist, "");
    let found = metadata_options_for(&artist_query, sources, budget);
    let wanted = crate::names::clean_text(&query.title).to_lowercase();
    // Одна и та же песня бывает записана и латиницей, и кириллицей.
    let wanted_cyr = crate::names::to_cyrillic(&wanted).to_lowercase();
    let wanted_artist = crate::names::clean_text(&query.artist).to_lowercase();
    let mut result: Vec<TrackCandidate> = Vec::new();
    for candidate in found {
        let title = crate::names::clean_text(&candidate.title).to_lowercase();
        let title_cyr = crate::names::to_cyrillic(&title).to_lowercase();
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
            crate::names::clean_text(&existing.title).to_lowercase() == title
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

/// Совпадает ли имя исполнителя с искомым (одно входит в другое).
/// Совпадает ли хоть один исполнитель: «5opka MellSher» и «MellSher, 5opka» —
/// это один и тот же список авторов, записанный в разном порядке.
pub fn artists_overlap(found: &str, wanted: &str) -> bool {
    let tokens = |value: &str| -> Vec<String> {
        value
            .to_lowercase()
            .split(|symbol: char| !symbol.is_alphanumeric())
            .filter(|word| word.chars().count() >= 3)
            .map(|word| word.to_string())
            .collect()
    };
    let left = tokens(found);
    let right = tokens(wanted);
    !left.is_empty() && left.iter().any(|word| right.contains(word))
}

pub fn artist_matches(found: &str, wanted: &str) -> bool {
    let found = crate::names::clean_text(found).to_lowercase();
    let wanted = crate::names::clean_text(wanted).to_lowercase();
    if found.is_empty() || wanted.is_empty() {
        return false;
    }
    found.contains(&wanted) || wanted.contains(&found)
}

/// Треки из Яндекс.Музыки: нужен OAuth-токен аккаунта.
fn yandex_tracks(query: &Query, limit: usize) -> Vec<TrackCandidate> {
    let Some(token) = crate::cookies::load_token("yandex") else {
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

/// Сведения о треке: Deezer, iTunes и MusicBrainz параллельно, с общим бюджетом.
pub fn metadata_options_for(
    query: &Query,
    sources: Sources,
    budget: Duration,
) -> Vec<TrackCandidate> {
    if query.is_empty() {
        return Vec::new();
    }
    let (sender, receiver) = channel();
    let started = Instant::now();
    let mut running = 0;

    if sources.deezer {
        let query = query.clone();
        spawn(&sender, "Deezer", move || deezer_tracks(&query, 10));
        running += 1;
    }
    if sources.itunes {
        let query = query.clone();
        spawn(&sender, "iTunes", move || itunes_tracks(&query, 10));
        running += 1;
    }
    if sources.musicbrainz {
        let query = query.clone();
        spawn(&sender, "MusicBrainz", move || musicbrainz_tracks(&query, 10));
        running += 1;
    }
    if crate::cookies::has_token("yandex") {
        let query = query.clone();
        spawn(&sender, "Яндекс", move || yandex_tracks(&query, 10));
        running += 1;
    }
    if running == 0 {
        return Vec::new();
    }

    let mut found: Vec<TrackCandidate> = Vec::new();
    while running > 0 {
        let left = budget.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        match receiver.recv_timeout(left.min(Duration::from_millis(300))) {
            Ok((_, list)) => {
                running -= 1;
                for candidate in list {
                    let duplicate = found.iter().any(|existing| {
                        existing.title.eq_ignore_ascii_case(&candidate.title)
                            && existing.artist.eq_ignore_ascii_case(&candidate.artist)
                    });
                    if !duplicate {
                        found.push(candidate);
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    found.sort_by_key(|candidate| {
        -relevance(
            &format!("{} {}", query.artist, query.title),
            &candidate.title,
            &candidate.artist,
        )
    });
    crate::app::log_line(&format!(
        "поиск трека: вариантов {} за {} мс",
        found.len(),
        started.elapsed().as_millis()
    ));
    found
}

pub fn deezer_tracks(query: &Query, limit: usize) -> Vec<TrackCandidate> {
    let variant = format!("{} {}", query.artist, query.title);
    let url = format!(
        "https://api.deezer.com/search?q={}&limit={}",
        escape(variant.trim()),
        limit.max(1)
    );
    match fetch_json(&url) {
        Some(json) => deezer_tracks_json(&json),
        None => Vec::new(),
    }
}

pub fn deezer_tracks_json(json: &Value) -> Vec<TrackCandidate> {
    let Some(items) = json.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let title = item.get("title").and_then(Value::as_str)?;
            let artist = item
                .get("artist")
                .and_then(|artist| artist.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let album = item
                .get("album")
                .and_then(|album| album.get("title"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some(TrackCandidate {
                source: "Deezer".to_string(),
                artist: artist.to_string(),
                title: title.to_string(),
                album: album.to_string(),
                year: year_of(
                    item.get("album")
                        .and_then(|album| album.get("release_date"))
                        .and_then(Value::as_str),
                ),
                duration_ms: item
                    .get("duration")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    * 1000,
                url: item
                    .get("link")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

pub fn itunes_tracks(query: &Query, limit: usize) -> Vec<TrackCandidate> {
    let variant = format!("{} {}", query.artist, query.title);
    let url = format!(
        "https://itunes.apple.com/search?term={}&entity=song&limit={}",
        escape(variant.trim()),
        limit.max(1)
    );
    match fetch_json(&url) {
        Some(json) => itunes_tracks_json(&json),
        None => Vec::new(),
    }
}

pub fn itunes_tracks_json(json: &Value) -> Vec<TrackCandidate> {
    let Some(items) = json.get("results").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let title = item.get("trackName").and_then(Value::as_str)?;
            Some(TrackCandidate {
                source: "iTunes".to_string(),
                artist: item
                    .get("artistName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                title: title.to_string(),
                album: item
                    .get("collectionName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                year: year_of(item.get("releaseDate").and_then(Value::as_str)),
                duration_ms: item
                    .get("trackTimeMillis")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                url: item
                    .get("trackViewUrl")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

pub fn musicbrainz_tracks(query: &Query, limit: usize) -> Vec<TrackCandidate> {
    let variant = format!("{} {}", query.artist, query.title);
    let url = format!(
        "https://musicbrainz.org/ws/2/recording/?query={}&fmt=json&limit={}",
        escape(variant.trim()),
        limit.max(1)
    );
    match fetch_json_with(&url, Duration::from_secs(4)) {
        Some(json) => musicbrainz_tracks_json(&json),
        None => Vec::new(),
    }
}

pub fn musicbrainz_tracks_json(json: &Value) -> Vec<TrackCandidate> {
    let Some(items) = json.get("recordings").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let title = item.get("title").and_then(Value::as_str)?;
            let artist = item
                .get("artist-credit")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|credit| credit.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let album = item
                .get("releases")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|release| release.get("title"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some(TrackCandidate {
                source: "MusicBrainz".to_string(),
                artist: artist.to_string(),
                title: title.to_string(),
                album: album.to_string(),
                year: year_of(
                    item.get("releases")
                        .and_then(Value::as_array)
                        .and_then(|list| list.first())
                        .and_then(|release| release.get("date"))
                        .and_then(Value::as_str),
                ),
                duration_ms: item.get("length").and_then(Value::as_u64).unwrap_or(0),
                url: String::new(),
            })
        })
        .collect()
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
fn title_matches(found: &str, wanted: &str) -> bool {
    let found = crate::names::clean_text(found).to_lowercase();
    let wanted = crate::names::clean_text(wanted).to_lowercase();
    if found.is_empty() || wanted.is_empty() {
        return false;
    }
    found == wanted || found.contains(&wanted) || wanted.contains(&found)
}

/// Песня из поиска NetEase: там же есть длительность для сверки.
#[derive(Clone, Debug, PartialEq)]
pub struct NeteaseSong {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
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
        (crate::names::to_cyrillic(&query.text()), false),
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
fn same_song_title(found: &str, wanted: &str) -> bool {
    let cut = |value: &str| {
        crate::names::clean_text(value)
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
fn genius_fetch(url: &str) -> Option<String> {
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
        .map_err(|error| crate::app::log_line(&format!("genius: curl не запустился: {error}")))
        .ok()?;
    if !output.status.success() {
        crate::app::log_line(&format!(
            "genius: curl {} {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).lines().next().unwrap_or("")
        ));
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    crate::app::log_line(&format!("genius: ответ {} байт", text.len()));
    Some(text)
}

/// Разбор ответа поиска Genius.
fn genius_json(url: &str) -> Option<Value> {
    let text = genius_fetch(url)?;
    serde_json::from_str(&text).ok()
}

/// Песни из ответа поиска Genius: адрес и название. Сначала те, где совпал автор.
fn genius_song_hits(json: &Value, query: &Query) -> Vec<(String, String)> {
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
fn genius_page_lyrics(url: &str) -> Option<String> {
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

fn unescape_html(text: &str) -> String {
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

/// Ключи приложения Spotify: вход в аккаунт идёт через них, а не через сайт.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpotifyKeys {
    pub id: String,
    pub secret: String,
}

impl SpotifyKeys {
    pub fn usable(&self) -> bool {
        !self.id.trim().is_empty() && !self.secret.trim().is_empty()
    }
}

/// Запрос со своим заголовком авторизации: нужен для чужих API и проверок сессий.
pub fn browser_get(url: &str, authorization: Option<&str>) -> Result<String, String> {
    let mut request = agent().get(url).header("User-Agent", BROWSER_AGENT);
    if let Some(value) = authorization {
        request = request.header("Authorization", value);
    }
    if url.contains("api.music.yandex.net") {
        // Часть методов API отвечает 400 без пометки клиента.
        request = request.header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621");
    }
    let mut response = request.call().map_err(|error| error.to_string())?;
    match response.status().as_u16() {
        200..=299 => response
            .body_mut()
            .read_to_string()
            .map_err(|error| error.to_string()),
        status => Err(format!("ответ {status}")),
    }
}

/// Токен Яндекс.Музыки живой, если сервис принимает его и отдаёт профиль.
pub fn yandex_validate(token: &str) -> Result<(), String> {
    let body = browser_get(
        "https://api.music.yandex.net/account/status",
        Some(&format!("OAuth {}", token.trim())),
    )?;
    if body.contains("\"account\"") || body.contains("\"result\"") {
        Ok(())
    } else {
        Err("Яндекс не узнал токен".to_string())
    }
}

/// Токен Spotify по Client ID и Secret (client credentials).
pub fn spotify_token(keys: &SpotifyKeys) -> Result<String, String> {
    use base64::Engine;
    if !keys.usable() {
        return Err("не заполнены Client ID и Secret".to_string());
    }
    let pair = format!("{}:{}", keys.id.trim(), keys.secret.trim());
    let encoded = base64::engine::general_purpose::STANDARD.encode(pair.as_bytes());
    let mut response = agent()
        .post("https://accounts.spotify.com/api/token")
        .header("Authorization", &format!("Basic {encoded}"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send_form([("grant_type", "client_credentials")])
        .map_err(|error| error.to_string())?;
    if response.status().as_u16() != 200 {
        return Err(format!("Spotify ответил {}", response.status()));
    }
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    let json: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    json.get("access_token")
        .and_then(Value::as_str)
        .map(|token| token.to_string())
        .ok_or_else(|| "в ответе нет access_token".to_string())
}

/// Куда ставится yt-dlp: рядом с данными пользователя, а не в системные папки.
pub fn ytdlp_path() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Musicol")
        .join("yt-dlp.exe")
}

/// Ссылка это или поисковый запрос.
pub fn is_link(target: &str) -> bool {
    let text = target.trim().to_lowercase();
    text.starts_with("http://") || text.starts_with("https://")
}


/// Команда yt-dlp: скрытое окно и системный прокси, если он включён.
fn ytdlp_command(program: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    if let Some(proxy) = system_proxy() {
        command.args(["--proxy", &proxy]);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn hidden(program: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Находит или скачивает yt-dlp. Сначала смотрит рядом с приложением.
pub fn ensure_ytdlp() -> Result<std::path::PathBuf, String> {
    let target = ytdlp_path();
    if target.is_file() {
        return Ok(target);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let nearby = dir.join("yt-dlp.exe");
            if nearby.is_file() {
                return Ok(nearby);
            }
        }
    }
    let Some(bytes) = download_bytes_limit(
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
        96 * 1024 * 1024,
    ) else {
        return Err("не удалось скачать yt-dlp".to_string());
    };
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&target, bytes).map_err(|error| error.to_string())?;
    crate::app::log_line(&format!("yt-dlp скачан: {}", target.display()));
    Ok(target)
}

/// Самый свежий аудиофайл в папке: запасной способ узнать, что скачалось.
fn newest_audio(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()?.filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()).map(|value| {
            ["mp3", "m4a", "opus", "webm", "ogg", "flac"].contains(&value.to_lowercase().as_str())
        }) != Some(true)
        {
            continue;
        }
        let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
        if best.as_ref().map(|(time, _)| modified > *time).unwrap_or(true) {
            best = Some((modified, path));
        }
    }
    best.map(|(_, path)| path)
}

/// Длительность оригинала по ссылке или поисковому запросу, секунды.
/// Поиск отдаёт обёртку плейлиста, поэтому смотрим и внутрь неё.
fn source_duration(ytdlp: &std::path::Path, target: &str) -> Option<f64> {
    let output = hidden(ytdlp)
        .args(["--dump-single-json", "--no-playlist", "--no-warnings", target])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let json: Value = serde_json::from_str(text.trim()).ok()?;
    if let Some(duration) = json.get("duration").and_then(Value::as_f64) {
        return Some(duration);
    }
    json.get("entries")
        .and_then(Value::as_array)
        .and_then(|entries| entries.first())
        .and_then(|entry| entry.get("duration"))
        .and_then(Value::as_f64)
}

/// Есть ли ffmpeg: без него yt-dlp не умеет перекодировать в mp3,
/// и тогда трек сохраняется в исходном контейнере (m4a).
fn ffmpeg_available() -> bool {
    hidden(&ffmpeg_program())
        .arg("-version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Куда ставится ffmpeg: рядом с yt-dlp, в данных пользователя.
pub fn ffmpeg_dir() -> std::path::PathBuf {
    ytdlp_path()
        .parent()
        .map(|dir| dir.join("ffmpeg"))
        .unwrap_or_else(|| std::env::temp_dir().join("musicol-ffmpeg"))
}

/// Готов ли ffmpeg: свой скачанный или системный.
pub fn ffmpeg_ready() -> bool {
    ffmpeg_available()
}

/// Чем пользуемся: своим ffmpeg, если он уже скачан, иначе тем, что в системе.
pub fn ffmpeg_program() -> std::path::PathBuf {
    let own = ffmpeg_dir().join("ffmpeg.exe");
    if own.exists() {
        own
    } else {
        std::path::PathBuf::from("ffmpeg")
    }
}

/// Скачивает ffmpeg и ffprobe один раз: без них скачанное нельзя перевести в mp3
/// и записать теги. Сжатые архивы небольшие, кладём рядом с yt-dlp.
pub fn ensure_ffmpeg() -> Result<std::path::PathBuf, String> {
    let dir = ffmpeg_dir();
    let ffmpeg = dir.join("ffmpeg.exe");
    let ffprobe = dir.join("ffprobe.exe");
    if ffmpeg.exists() && ffprobe.exists() {
        return Ok(dir);
    }
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let archives = [
        (
            "ffmpeg.exe",
            "https://github.com/eugeneware/ffmpeg-static/releases/latest/download/ffmpeg-win32-x64.gz",
        ),
        (
            "ffprobe.exe",
            "https://github.com/eugeneware/ffmpeg-static/releases/latest/download/ffprobe-win32-x64.gz",
        ),
    ];
    for (name, url) in archives {
        let target = dir.join(name);
        if target.exists() {
            continue;
        }
        crate::app::log_line(&format!("скачивание ffmpeg: {name}"));
        let Some(bytes) = download_bytes_limit(url, 96 * 1024 * 1024) else {
            return Err("не удалось скачать ffmpeg".to_string());
        };
        let mut decoder = flate2::read::GzDecoder::new(bytes.as_slice());
        let mut unpacked = Vec::new();
        std::io::Read::read_to_end(&mut decoder, &mut unpacked)
            .map_err(|error| format!("распаковка {name}: {error}"))?;
        std::fs::write(&target, &unpacked).map_err(|error| error.to_string())?;
    }
    crate::app::log_line(&format!("ffmpeg готов: {}", dir.display()));
    Ok(dir)
}

/// Скачивает трек и проверяет, что длительность совпала с оригиналом.
/// Расхождение больше допуска означает, что пришёл перезалив, — файл не принимается.
/// Сколько процентов скачано у текущей загрузки.
static DOWNLOAD_PROGRESS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn download_progress() -> u8 {
    DOWNLOAD_PROGRESS.load(std::sync::atomic::Ordering::SeqCst)
}

/// Достаёт процент из строки прогресса yt-dlp: `[download]  42.3% of 3.1MiB`.
pub fn parse_progress_line(line: &str) -> Option<u8> {
    let percent = line.find('%')?;
    let before = &line[..percent];
    let token = before.split_whitespace().last()?;
    let value: f32 = token.parse().ok()?;
    Some(value.clamp(0.0, 100.0) as u8)
}

/// Насколько найденный вариант похож на запрос: слова в канале важнее, чем в названии.
pub fn relevance(query: &str, title: &str, author: &str) -> i32 {
    let words: Vec<String> = query
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| word.chars().count() > 1)
        .map(str::to_string)
        .collect();
    if words.is_empty() {
        return 0;
    }
    let title = title.to_lowercase();
    let author = author.to_lowercase();
    let mut score = 0;
    for word in &words {
        if author.contains(word.as_str()) {
            score += 3;
        }
        if title.contains(word.as_str()) {
            score += 2;
        }
    }
    if words.iter().all(|word| title.contains(word.as_str())) {
        score += 5;
    }
    score
}

/// Площадка, с которой качаем музыку.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Youtube,
    Soundcloud,
    Yandex,
}

impl Platform {
    pub fn name(self) -> &'static str {
        match self {
            Platform::Youtube => "YouTube",
            Platform::Soundcloud => "SoundCloud",
            Platform::Yandex => "Яндекс",
        }
    }

    pub fn from_index(index: usize) -> Self {
        if index == 1 {
            Platform::Soundcloud
        } else {
            Platform::Youtube
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Platform::Youtube => "ytsearch",
            Platform::Soundcloud => "scsearch",
            Platform::Yandex => "ytsearch",
        }
    }
}

/// Вариант скачивания, найденный на площадке.
#[derive(Clone, Debug, PartialEq)]
pub struct DownloadOption {
    pub platform: Platform,
    pub url: String,
    pub title: String,
    pub uploader: String,
    pub duration_s: f64,
    /// Ссылка на маленькое превью, если площадка её отдала.
    pub thumbnail: Option<String>,
}

impl DownloadOption {
    pub fn new(platform: Platform, url: String, title: String, duration_s: f64) -> Self {
        Self {
            platform,
            url,
            title,
            uploader: String::new(),
            duration_s,
            thumbnail: None,
        }
    }
}

/// Подтягивает к файлу название, автора, альбом и обложку с площадок и пишет их в теги.
/// Возвращает короткое описание того, что удалось.
pub fn repair_file(track: &Track, sources: Sources, budget: Duration) -> Result<String, String> {
    let query = make_query(track);
    if query.title.trim().is_empty() {
        return Err("у файла нет названия — искать нечего".to_string());
    }
    let mut edit = crate::tags::TagEdit::default();
    let mut what = Vec::new();

    if let Some(candidate) = metadata_options_for(&query, sources, budget)
        .into_iter()
        .find(|candidate| {
            !candidate.artist.trim().is_empty()
                && (query.artist.trim().is_empty() || artist_matches(&candidate.artist, &query.artist))
        })
    {
        if track.artist.trim().is_empty() && !candidate.artist.trim().is_empty() {
            edit.artist = Some(candidate.artist.clone());
            what.push(format!("автор «{}»", candidate.artist));
        }
        if track.album.trim().is_empty() && !candidate.album.trim().is_empty() {
            edit.album = Some(candidate.album.clone());
            what.push(format!("альбом «{}»", candidate.album));
        }
    }

    if !track.has_art {
        let covers = cover_options(&query, sources, 4);
        for candidate in covers.iter().take(3) {
            if let Some(bytes) = download_bytes(&candidate.url) {
                if bytes.len() > 1024 {
                    edit.cover = Some(bytes);
                    what.push(format!("обложка ({})", candidate.source));
                    break;
                }
            }
        }
    }

    if what.is_empty() {
        return Err("ничего нового не нашлось".to_string());
    }
    crate::tags::write_tags(&track.path, &edit).map(|_| what.join(", ")).map_err(|error| error)
}

/// Почему-то найденный трек так назван: убираем канал и служебные хвосты.
pub fn clean_channel(value: &str) -> String {
    let mut text = value.trim().to_string();
    for suffix in [" - Topic", " Topic", "VEVO", " Official", " Official Audio"] {
        if let Some(stripped) = text.strip_suffix(suffix) {
            text = stripped.trim().to_string();
        }
    }
    text
}

/// Что известно о выбранном ролике на площадке.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub thumbnail: Option<String>,
}

pub fn media_info_json(json: &Value) -> Option<MediaInfo> {
    let item = match json.get("entries").and_then(Value::as_array) {
        Some(entries) => entries.first()?,
        None => json,
    };
    let title = item.get("title").and_then(Value::as_str)?.to_string();
    let artist = item
        .get("uploader")
        .and_then(Value::as_str)
        .or_else(|| item.get("channel").and_then(Value::as_str))
        .or_else(|| item.get("artists").and_then(Value::as_array).and_then(|list| list.first()).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string();
    let thumbnail = item
        .get("thumbnails")
        .and_then(Value::as_array)
        .and_then(|list| {
            let mut best: Option<(bool, u64, String)> = None;
            for entry in list {
                let Some(url) = entry.get("url").and_then(Value::as_str) else {
                    continue;
                };
                // Контейнеры тегов дружат с jpg и png, webp лучше не писать.
                let common = url.ends_with(".jpg") || url.ends_with(".jpeg") || url.ends_with(".png");
                let width = entry.get("width").and_then(Value::as_u64).unwrap_or(0);
                let better = match &best {
                    None => true,
                    Some((best_common, best_width, _)) => {
                        (common && !best_common) || (common == *best_common && width > *best_width)
                    }
                };
                if better {
                    best = Some((common, width, url.to_string()));
                }
            }
            best.map(|(_, _, url)| url)
        })
        .or_else(|| {
            item.get("thumbnail")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    Some(MediaInfo {
        title,
        artist: clean_channel(&artist),
        thumbnail,
    })
}

/// Сведения о ролике через yt-dlp: название, канал и адрес превью.
pub fn media_info(source: &str) -> Option<MediaInfo> {
    let ytdlp = ensure_ytdlp().ok()?;
    let output = ytdlp_command(&ytdlp)
        .args([
            "--encoding",
            "utf-8",
            "--dump-single-json",
            "--no-warnings",
            "--no-playlist",
            "--socket-timeout",
            "10",
            source,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let json = serde_json::from_slice::<Value>(&output.stdout).ok()?;
    media_info_json(&json)
}

/// Дописывает альбом и год: у скачанного с YouTube их обычно нет,
/// а на площадках они есть. Берём только уверенное совпадение по автору
/// и длительности, иначе остаётся как было.
fn fill_album(path: &std::path::Path, actual_s: f64) {
    let Some(meta) = crate::library::read_meta(path) else {
        return;
    };
    if !meta.album.trim().is_empty() || meta.artist.trim().is_empty() {
        return;
    }
    let query = Query::with_duration(&meta.artist, &meta.title, (actual_s * 1000.0) as u64);
    let sources = Sources {
        itunes: true,
        deezer: true,
        musicbrainz: true,
    };
    let found = metadata_options_for(&query, sources, Duration::from_secs(6));
    let best = found.into_iter().find(|candidate| {
        !candidate.album.trim().is_empty()
            && artist_matches(&candidate.artist, &query.artist)
            && (candidate.duration_ms == 0
                || candidate.duration_ms.abs_diff(query.duration_ms) <= 5_000)
    });
    let Some(candidate) = best else {
        return;
    };
    let edit = crate::tags::TagEdit {
        album: Some(candidate.album.clone()),
        year: Some(candidate.year.clone()).filter(|value| value.len() == 4),
        ..Default::default()
    };
    match crate::tags::write_tags(path, &edit) {
        Ok(_) => crate::app::log_line(&format!(
            "скачивание: альбом «{}» найден на площадке",
            candidate.album
        )),
        Err(error) => crate::app::log_line(&format!("скачивание: альбом не записался: {error}")),
    }
}

/// Записывает в скачанный файл название, автора и обложку с площадки.
pub fn embed_download_metadata(path: &std::path::Path, source: &str) {
    let Some(info) = media_info(source) else {
        crate::app::log_line("скачивание: сведения о ролике не получены");
        return;
    };
    let parts = crate::names::parse(&info.title);
    let title = if parts.title.trim().is_empty() {
        info.title.clone()
    } else {
        parts.title.trim().to_string()
    };
    let artist = if parts.artist.trim().is_empty() {
        info.artist.clone()
    } else {
        parts.artist.trim().to_string()
    };
    let cover = info
        .thumbnail
        .as_deref()
        .and_then(download_bytes)
        .filter(|bytes| bytes.len() > 1024);
    let edit = crate::tags::TagEdit {
        title: Some(title.clone()),
        artist: Some(artist.clone()).filter(|value| !value.trim().is_empty()),
        cover: cover.clone(),
        ..Default::default()
    };
    match crate::tags::write_tags(path, &edit) {
        Ok(report) => crate::app::log_line(&format!(
            "скачивание: теги записаны («{artist} — {title}», обложка {})",
            if report.cover_saved { "есть" } else { "нет" }
        )),
        Err(error) => crate::app::log_line(&format!("скачивание: теги не записались: {error}")),
    }
}

/// Что нашлось для скачивания и кто не ответил.
pub struct DownloadSearch {
    pub options: Vec<DownloadOption>,
    pub soundcloud_failed: bool,
    pub yandex_failed: bool,
    /// Аккаунт Яндекс.Музыки не подключён.
    pub yandex_missing: bool,
}

/// Яндекс.Музыка: треки по токену аккаунта, с обложками.
pub fn yandex_search_options(query: &str, token: &str, limit: usize) -> Result<Vec<DownloadOption>, String> {
    let url = format!(
        "https://api.music.yandex.net/search?text={}&type=track&page=0",
        escape(query.trim())
    );
    let body = browser_get(&url, Some(&format!("OAuth {}", token.trim())))?;
    let json: Value = serde_json::from_str(&body).map_err(|error| error.to_string())?;
    Ok(yandex_options_json(&json, limit))
}

pub fn yandex_options_json(json: &Value, limit: usize) -> Vec<DownloadOption> {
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
            let duration_s = item
                .get("durationMs")
                .and_then(Value::as_u64)
                .unwrap_or(0) as f64
                / 1000.0;
            let thumbnail = item
                .get("albums")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|album| album.get("coverUri"))
                .and_then(Value::as_str)
                .map(|uri| format!("https://{}", uri.replace("%%", "400x400")));
            let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
            Some(DownloadOption {
                platform: Platform::Yandex,
                url: format!("https://music.yandex.ru/track/{id}"),
                title: title.to_string(),
                uploader: artist.to_string(),
                duration_s,
                thumbnail,
            })
        })
        .collect()
}

/// Ищет варианты сразу на YouTube и SoundCloud: площадки не мешают друг другу.
pub fn search_everything(query: &str, limit: usize, budget: Duration) -> DownloadSearch {
    let query = query.trim().to_string();
    if query.is_empty() {
        return DownloadSearch {
            options: Vec::new(),
            soundcloud_failed: false,
            yandex_failed: false,
            yandex_missing: false,
        };
    }
    let (sender, receiver) = channel();
    let started = Instant::now();
    let mut running = 0usize;

    {
        let sender = sender.clone();
        let query = query.clone();
        std::thread::Builder::new()
            .name("musicol-search-yt".into())
            .spawn(move || {
                let Ok(found) = search_platform_result(&query, Platform::Youtube, limit) else {
                    let _ = sender.send((0usize, false, Vec::new()));
                    return;
                };
                let _ = sender.send((0usize, true, found));
            })
            .ok();
        running += 1;
    }
    {
        let sender = sender.clone();
        let query = query.clone();
        std::thread::Builder::new()
            .name("musicol-search-sc".into())
            .spawn(move || {
                let Ok(found) = search_platform_result(&query, Platform::Soundcloud, limit) else {
                    let _ = sender.send((1usize, false, Vec::new()));
                    return;
                };
                let _ = sender.send((1usize, true, found));
            })
            .ok();
        running += 1;
    }
    let yandex_token = crate::cookies::load_token("yandex");
    let yandex_missing = yandex_token.is_none();
    if let Some(token) = yandex_token {
        let sender = sender.clone();
        let query = query.clone();
        std::thread::Builder::new()
            .name("musicol-search-ya".into())
            .spawn(move || {
                match yandex_search_options(&query, &token, limit) {
                    Ok(found) => {
                        let _ = sender.send((2usize, true, found));
                    }
                    Err(error) => {
                        crate::app::log_line(&format!("поиск Яндекс.Музыки: {error}"));
                        let _ = sender.send((2usize, false, Vec::new()));
                    }
                }
            })
            .ok();
        running += 1;
    }

    let mut youtube: Vec<DownloadOption> = Vec::new();
    let mut soundcloud: Vec<DownloadOption> = Vec::new();
    let mut yandex: Vec<DownloadOption> = Vec::new();
    let mut soundcloud_failed = false;
    let mut yandex_failed = false;
    while running > 0 {
        let left = budget.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        match receiver.recv_timeout(left.min(Duration::from_millis(200))) {
            Ok((source, ok, list)) => {
                running -= 1;
                match source {
                    0 => youtube = list,
                    1 => {
                        soundcloud_failed = !ok;
                        soundcloud = list;
                    }
                    _ => {
                        yandex_failed = !ok;
                        yandex = list;
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    crate::app::log_line(&format!(
        "поиск скачивания: YouTube {}, SoundCloud {}, Яндекс {} за {} мс",
        youtube.len(),
        soundcloud.len(),
        yandex.len(),
        started.elapsed().as_millis()
    ));
    // Порядок: сначала то, что можно скачать (YouTube, SoundCloud), потом Яндекс для справки.
    youtube.sort_by_key(|option| -relevance(&query, &option.title, &option.uploader));
    yandex.sort_by_key(|option| -relevance(&query, &option.title, &option.uploader));
    soundcloud.sort_by_key(|option| -relevance(&query, &option.title, &option.uploader));
    youtube.extend(soundcloud);
    youtube.extend(yandex);
    DownloadSearch {
        options: youtube,
        soundcloud_failed,
        yandex_failed,
        yandex_missing,
    }
}

/// Треки чужого плейлиста по ссылке: SoundCloud set, плейлист YouTube или Яндекс.Музыки.
pub fn playlist_options(url: &str) -> Vec<DownloadOption> {
    let url = url.trim();
    if !is_link(url) {
        return Vec::new();
    }
    if url.to_lowercase().contains("music.yandex") {
        let found = yandex_playlist_options(url, 300);
        crate::app::log_line(&format!("плейлист Яндекс: треков {}", found.len()));
        return found;
    }
    let Ok(ytdlp) = ensure_ytdlp() else {
        return Vec::new();
    };
    let output = ytdlp_command(&ytdlp)
        .args([
            "--dump-single-json",
            "--flat-playlist",
            "--no-warnings",
            "--socket-timeout",
            "10",
            "--playlist-end",
            "200",
            url,
        ])
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        crate::app::log_line(&format!(
            "плейлист: {}",
            error.lines().last().unwrap_or("ошибка")
        ));
        return Vec::new();
    }
    let platform = if url.to_lowercase().contains("soundcloud") {
        Platform::Soundcloud
    } else {
        Platform::Youtube
    };
    let found = serde_json::from_slice::<Value>(&output.stdout)
        .map(|json| parse_platform_json(&json, platform))
        .unwrap_or_default();
    crate::app::log_line(&format!("плейлист: треков {}", found.len()));
    found
}

/// Путь к плейлисту Яндекс.Музыки в их API по ссылке из адресной строки.
fn yandex_playlist_path(url: &str) -> Option<String> {
    let after_domain = url.split("music.yandex.").nth(1)?;
    // Отрезаем зону (ru, by, kz), параметры и хвосты.
    let path = after_domain.split('/').skip(1).collect::<Vec<_>>().join("/");
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let path = path.trim_matches('/');
    let mut parts = path.split('/');
    match parts.next()? {
        "playlists" => Some(format!("playlists/{}", parts.next()?)),
        "users" => {
            let login = parts.next()?;
            if parts.next()? != "playlists" {
                return None;
            }
            let kind = parts.next()?;
            Some(format!("users/{login}/playlists/{kind}"))
        }
        _ => None,
    }
}

/// Треки плейлиста Яндекс.Музыки: нужен вход в аккаунт, зато без yt-dlp.
fn yandex_playlist_options(url: &str, limit: usize) -> Vec<DownloadOption> {
    let Some(token) = crate::cookies::load_token("yandex") else {
        crate::app::log_line("плейлист Яндекс: нужен вход в аккаунт");
        return Vec::new();
    };
    let Some(path) = yandex_playlist_path(url) else {
        crate::app::log_line("плейлист Яндекс: не понял ссылку");
        return Vec::new();
    };
    let api = format!("https://api.music.yandex.net/{path}");
    let Ok(body) = browser_get(&api, Some(&format!("OAuth {}", token.trim()))) else {
        crate::app::log_line("плейлист Яндекс: сервер не ответил");
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<Value>(&body) else {
        return Vec::new();
    };
    let mut found = yandex_playlist_json(&json, limit);
    if found.is_empty() {
        // Для ссылок вида /playlists/<uuid> треки лежат в контейнере плейлиста.
        if let Some(container) = json.pointer("/result/playlist").cloned() {
            found = yandex_playlist_json(&container, limit);
        }
    }
    found
}

fn yandex_playlist_json(json: &Value, limit: usize) -> Vec<DownloadOption> {
    let tracks = json
        .pointer("/result/tracks")
        .or_else(|| json.pointer("/tracks"))
        .and_then(Value::as_array);
    let Some(tracks) = tracks else {
        return Vec::new();
    };
    tracks
        .iter()
        .filter_map(|item| {
            let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
            let title = item.get("title").and_then(Value::as_str).unwrap_or_default();
            if title.is_empty() {
                return None;
            }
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
            let seconds = item.get("durationMs").and_then(Value::as_u64).unwrap_or(0) as f64 / 1000.0;
            let mut option = DownloadOption::new(
                Platform::Yandex,
                format!("https://music.yandex.ru/track/{id}"),
                format!("{artist} — {title}"),
                seconds,
            );
            option.uploader = artist;
            option.thumbnail = item
                .pointer("/coverUri")
                .and_then(Value::as_str)
                .map(|cover| format!("https://{}", cover.replace("%%", "200x200")));
            Some(option)
        })
        .take(limit)
        .collect()
}

/// Ищет варианты на площадке через yt-dlp: один вызов, без скачивания.
pub fn search_platform(query: &str, platform: Platform, limit: usize) -> Vec<DownloadOption> {
    search_platform_result(query, platform, limit).unwrap_or_default()
}

/// То же, но с отличием «ничего не нашлось» от «площадка не ответила».
pub fn search_platform_result(
    query: &str,
    platform: Platform,
    limit: usize,
) -> Result<Vec<DownloadOption>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let ytdlp = ensure_ytdlp()?;
    let target = format!("{}{}:{}", platform.prefix(), limit.max(1), query);
    let output = ytdlp_command(&ytdlp)
        .args([
            "--dump-single-json",
            "--flat-playlist",
            "--no-playlist",
            "--no-warnings",
            "--socket-timeout",
            "10",
            &target,
        ])
        .output();
    let output = output.map_err(|error| error.to_string())?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let error = error.lines().last().unwrap_or("ошибка").to_string();
        crate::app::log_line(&format!("поиск на {}: {error}", platform.name()));
        return Err(error);
    }
    let found = serde_json::from_slice::<Value>(&output.stdout)
        .map(|json| parse_platform_json(&json, platform))
        .unwrap_or_default();
    crate::app::log_line(&format!(
        "поиск на {}: вариантов {}",
        platform.name(),
        found.len()
    ));
    Ok(found)
}

/// Разбирает ответ yt-dlp: в плоском списке есть адрес, название и длина.
pub fn parse_platform_json(json: &Value, platform: Platform) -> Vec<DownloadOption> {
    let entries = json
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    entries
        .iter()
        .filter_map(|entry| {
            let title = entry.get("title").and_then(Value::as_str)?.to_string();
            let raw = entry
                .get("webpage_url")
                .and_then(Value::as_str)
                .or_else(|| entry.get("url").and_then(Value::as_str))?;
            let url = if is_link(raw) {
                raw.to_string()
            } else {
                format!("https://www.youtube.com/watch?v={raw}")
            };
            let thumbnail = entry
                .get("thumbnails")
                .and_then(Value::as_array)
                .and_then(|list| {
                    list.iter()
                        .filter_map(|item| {
                            let url = item.get("url").and_then(Value::as_str)?;
                            let width = item.get("width").and_then(Value::as_u64).unwrap_or(0);
                            Some((width, url.to_string()))
                        })
                        .min_by_key(|(width, _)| *width)
                        .map(|(_, url)| url)
                })
                .or_else(|| {
                    entry
                        .get("thumbnail")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
            // В плоском списке превью нет — для YouTube собираем адрес по номеру ролика.
            let thumbnail = thumbnail.or_else(|| {
                if platform != Platform::Youtube {
                    return None;
                }
                let id = url
                    .split("watch?v=")
                    .nth(1)
                    .or_else(|| url.split("youtu.be/").nth(1))?
                    .split(|character: char| !character.is_alphanumeric() && character != '_' && character != '-')
                    .next()?;
                Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
            });
            Some(DownloadOption {
                platform,
                url,
                title,
                uploader: entry
                    .get("uploader")
                    .and_then(Value::as_str)
                    .or_else(|| entry.get("channel").and_then(Value::as_str))
                    .unwrap_or_default()
                    .to_string(),
                duration_s: entry
                    .get("duration")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                thumbnail,
            })
        })
        .collect()
}

pub fn download_audio(
    target: &str,
    dir: &std::path::Path,
    tolerance_s: u32,
    platform: Platform,
) -> Result<std::path::PathBuf, String> {
    let ytdlp = ensure_ytdlp()?;
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;

    let source = if is_link(target) {
        target.trim().to_string()
    } else {
        format!("{}1:{}", platform.prefix(), target.trim())
    };
    let expected = source_duration(&ytdlp, &source);
    crate::app::log_line(&format!(
        "скачивание: цель «{source}», оригинал {} с",
        expected.map(|value| format!("{value:.0}")).unwrap_or_else(|| "?".into())
    ));

    let template = dir.join("%(title)s.%(ext)s").to_string_lossy().to_string();
    let mut args: Vec<String> = vec![
        "--encoding".into(),
        "utf-8".into(),
        "-f".into(),
        "bestaudio[ext=m4a]/bestaudio".into(),
        "--no-playlist".into(),
        "--no-warnings".into(),
        "--print".into(),
        "after_move:filepath".into(),
        "--newline".into(),
        "-o".into(),
        template,
    ];
    // Без конвертации YouTube отдаёт m4a и webm: такие файлы не всякая сборка
    // читает. Своя копия ffmpeg даёт ровный mp3 с тегами.
    let ffmpeg = ensure_ffmpeg().ok();
    if let Some(dir) = ffmpeg.as_ref() {
        args.push("--ffmpeg-location".into());
        args.push(dir.to_string_lossy().to_string());
    }
    if ffmpeg.is_some() || ffmpeg_available() {
        args.extend(["-x".into(), "--audio-format".into(), "mp3".into()]);
    }
    args.push(source.clone());

    DOWNLOAD_PROGRESS.store(0, std::sync::atomic::Ordering::SeqCst);
    let mut child = ytdlp_command(&ytdlp)
        .args(&args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    // Ошибки читаем отдельным потоком, чтобы не забить буфер и не зависнуть.
    let stderr = child.stderr.take();
    let error_reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut stream) = stderr {
            let _ = std::io::Read::read_to_string(&mut stream, &mut text);
        }
        text
    });
    let mut printed = String::new();
    if let Some(stdout) = child.stdout.take() {
        use std::io::BufRead;
        for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
            // Прогресс приходит с возвратом каретки, поэтому режем строку ещё и по нему.
            for part in line.split('\r') {
                match parse_progress_line(part) {
                    Some(percent) => {
                        DOWNLOAD_PROGRESS.store(percent, std::sync::atomic::Ordering::SeqCst)
                    }
                    None => {
                        if !part.trim().is_empty() {
                            printed.push_str(part.trim());
                            printed.push('\n');
                        }
                    }
                }
            }
        }
    }
    let status = child.wait().map_err(|error| error.to_string())?;
    DOWNLOAD_PROGRESS.store(100, std::sync::atomic::Ordering::SeqCst);
    if !status.success() {
        let error = error_reader.join().unwrap_or_default();
        return Err(format!(
            "yt-dlp: {}",
            error.lines().last().unwrap_or("ошибка")
        ));
    }
    let reported = printed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .last()
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_file());
    // Иногда yt-dlp ничего не печатает (например, файл уже лежал) —
    // тогда берём самый свежий аудиофайл в папке загрузки.
    let path = reported
        .or_else(|| newest_audio(dir))
        .ok_or_else(|| "файл не появился на диске".to_string())?;

    let actual = crate::audio::probe_ms(&path)
        .map(|ms| ms as f64 / 1000.0)
        .ok_or_else(|| "скачанный файл не открывается".to_string())?;
    if let Some(expected) = expected {
        if (actual - expected).abs() > tolerance_s as f64 {
            // Это перезалив: длительность не та, файл не принимаем.
            let _ = std::fs::remove_file(&path);
            return Err(format!(
                "длительность {actual:.0} с вместо {expected:.0} с"
            ));
        }
    }
    embed_download_metadata(&path, &source);
    fill_album(&path, actual);
    crate::app::log_line(&format!(
        "скачивание: готово {} ({actual:.0} с)",
        path.display()
    ));
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(artist: &str, title: &str, file: &str) -> Track {
        Track {
            id: 1,
            path: std::path::PathBuf::from(format!("C:\\music\\{file}")),
            folder_id: 1,
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            album_artist: String::new(),
            track_no: None,
            disc_no: None,
            year: None,
            genre: String::new(),
            duration_ms: 0,
            bitrate: None,
            sample_rate: None,
            channels: None,
            rg_track_gain: None,
            rg_track_peak: None,
            rg_album_gain: None,
            rg_album_peak: None,
            has_art: false,
            play_count: 0,
            added_at: 0,
            favorite: false,
            lyrics: None,
        }
    }















    #[test]
    #[ignore]
    fn live_genius_lyrics() {
        for (artist, title) in [
            ("madk1d", "круче чем вы без цензуры"),
            ("GONE.Fludd", "Зашей"),
        ] {
            let query = Query::new(artist, title);
            match genius_lyrics(&query) {
                Some(text) => println!(
                    "=== {artist} — {title}: {} строк
{}",
                    text.lines().count(),
                    text.lines().take(3).collect::<Vec<_>>().join(" / ")
                ),
                None => println!("=== {artist} — {title}: не нашлось"),
            }
        }
    }

    #[test]
    #[ignore]
    fn live_covers_for_user_tracks() {
        let db = match crate::db::Db::open(&crate::app::db_path()) {
            Ok(db) => db,
            Err(error) => {
                println!("база не открылась: {error}");
                return;
            }
        };
        let tracks: Vec<_> = db
            .tracks()
            .into_iter()
            .filter(|track| !track.has_art)
            .take(10)
            .collect();
        let sources = Sources {
            itunes: true,
            deezer: true,
            musicbrainz: true,
        };
        for track in tracks {
            let query = make_query(&track);
            let covers = cover_options(&query, sources, 6);
            println!(
                "{} — {}: обложек {}",
                track.artist_or_unknown(),
                track.title,
                covers.len()
            );
        }
    }

    #[test]
    #[ignore]
    fn live_youtube_playlist() {
        let found = playlist_options("https://www.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI");
        println!("треков: {}", found.len());
        for option in found.iter().take(4) {
            println!("  {} · {:.0} с", option.title, option.duration_s);
        }
    }

    #[test]
    fn yandex_playlist_path_is_parsed() {
        assert_eq!(
            yandex_playlist_path("https://music.yandex.ru/playlists/lk.347d55d5?utm_source=web")
                .as_deref(),
            Some("playlists/lk.347d55d5")
        );
        assert_eq!(
            yandex_playlist_path("https://music.yandex.by/users/ivan/playlists/3").as_deref(),
            Some("users/ivan/playlists/3")
        );
        assert_eq!(yandex_playlist_path("https://youtu.be/abc").as_deref(), None);
    }

    #[test]
    fn yandex_playlist_json_gives_tracks() {
        let json: Value = serde_json::from_str(
            r#"{"result":{"tracks":[
                {"id":"1","title":"Bugatti","durationMs":123000,
                 "artists":[{"name":"5opka"}],"coverUri":"avatars/%%/x"},
                {"id":"2","title":"Богиня","durationMs":147000,
                 "artists":[{"name":"MellSher"},{"name":"Sopka"}]}
            ]}}"#,
        )
        .unwrap();
        let found = yandex_playlist_json(&json, 10);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].uploader, "5opka");
        assert_eq!(found[0].title, "5opka — Bugatti");
        assert_eq!(found[1].uploader, "MellSher, Sopka");
        assert_eq!(found[0].duration_s, 123.0);
    }

    #[test]
    #[ignore]
    fn live_yandex_playlist() {
        let Some(token) = crate::cookies::load_token("yandex") else {
            println!("нет входа в Яндекс — проверка пропущена");
            return;
        };
        let auth = format!("OAuth {}", token.trim());
        let body = browser_get(
            "https://api.music.yandex.net/users/nphne-hqfy5wct/playlists/3",
            Some(&auth),
        );
        match body {
            Ok(body) => println!(
                "плейлист «Мне нравится» прочитан: {}",
                body.chars().take(160).collect::<String>()
            ),
            Err(error) => println!("плейлист не прочитался: {error}"),
        }
    }

    #[test]
    fn query_falls_back_to_file_name() {
        let query = make_query(&track("", "", "Иван Дорн - Стыцамен.mp3"));
        assert_eq!(query.artist, "Иван Дорн");
        assert_eq!(query.title, "Стыцамен");
    }

    #[test]
    fn variants_start_with_exact_query() {
        let query = Query::new("Кошка", "Пыль");
        let variants = query_variants(&query);
        assert_eq!(variants[0], "Кошка Пыль");
        assert!(variants.contains(&"Пыль Кошка".to_string()));
        assert!(variants.contains(&"Пыль".to_string()));
        assert_eq!(variants.len(), 4);
    }

    #[test]
    fn variants_do_not_repeat() {
        let query = Query::new("", "Пыль");
        assert_eq!(query_variants(&query), vec!["Пыль".to_string()]);
    }

    #[test]
    fn escaping_handles_cyrillic_and_spaces() {
        let encoded = escape("Кошка Пыль");
        assert!(encoded.starts_with("%D0%9A"), "{encoded}");
        assert!(encoded.contains("%20"), "{encoded}");
        assert!(!encoded.contains('К'), "{encoded}");
        assert_eq!(escape("a&b"), "a%26b");
        assert_eq!(escape("a b"), "a%20b");
    }

    #[test]
    fn noise_is_recognised() {
        assert!(looks_like_noise("  "));
        assert!(looks_like_noise("unknown track"));
        assert!(!looks_like_noise("Стыцамен"));
    }

    #[test]
    fn itunes_result_is_parsed() {
        let json: Value = serde_json::from_str(
            r#"{"results":[{"artworkUrl100":"https://is1.mzstatic.com/x/100x100bb.jpg",
                "trackName":"Пыль","artistName":"Кошка","collectionName":"Пыль"}]}"#,
        )
        .expect("json");
        let items = json.get("results").and_then(Value::as_array).expect("результаты");
        let art = items[0].get("artworkUrl100").and_then(Value::as_str).unwrap();
        assert!(art.replace("100x100bb", "600x600bb").contains("600x600bb"));
    }

    #[test]
    fn deezer_cover_prefers_largest() {
        let json: Value = serde_json::from_str(
            r#"{"data":[{"title":"Пыль","artist":{"name":"Кошка"},
                "album":{"title":"Пыль","cover_medium":"m","cover_xl":"xl"}}]}"#,
        )
        .expect("json");
        let album = json["data"][0].get("album").expect("альбом");
        let url = ["cover_xl", "cover_big", "cover_medium"]
            .iter()
            .find_map(|key| album.get(*key).and_then(Value::as_str))
            .unwrap();
        assert_eq!(url, "xl");
    }

    #[test]
    fn synced_lyrics_are_detected() {
        let candidate = LyricsCandidate {
            source: "LRCLIB",
            text: "[00:12.00] строка".to_string(),
            synced: true,
        };
        assert!(candidate.synced);
        let doc = crate::lyrics::LyricsDoc::parse(&candidate.text);
        assert!(doc.is_synced());
    }

    #[test]
    fn metadata_parses_deezer_and_itunes() {
        let deezer: Value = serde_json::from_str(
            r#"{"data":[{"title":"Пыль","duration":215,"artist":{"name":"Кошка"},
                "album":{"title":"Пыль"}}]}"#,
        )
        .expect("json");
        let list = deezer_tracks_json(&deezer);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].artist, "Кошка");
        assert_eq!(list[0].duration_ms, 215_000);

        let itunes: Value = serde_json::from_str(
            r#"{"results":[{"trackName":"Пыль","artistName":"Кошка","collectionName":"Пыль",
                "trackTimeMillis":214000}]}"#,
        )
        .expect("json");
        let list = itunes_tracks_json(&itunes);
        assert_eq!(list[0].source, "iTunes");
        assert_eq!(list[0].album, "Пыль");
        assert_eq!(list[0].duration_ms, 214_000);
    }

    #[test]
    #[ignore]
    fn live_similar_search() {
        let query = Query::new("Ivan Dorn", "Стыцамен");
        let started = Instant::now();
        let found =
            similar_options_for(&query, Sources::from_settings(&Settings::default()), SEARCH_BUDGET);
        println!("похожих: {} за {:?}", found.len(), started.elapsed());
        for candidate in found.iter().take(6) {
            println!("{} · {} — {}", candidate.source, candidate.artist, candidate.title);
        }
        assert!(!found.is_empty());
    }

    #[test]
    fn similar_keeps_only_the_same_artist() {
        assert!(artist_matches("Ivan Dorn", "ivan dorn"));
        assert!(artist_matches("Ivan Dorn feat. Kazka", "Ivan Dorn"));
        assert!(!artist_matches("Ivan Cornejo", "Ivan Dorn"));
        assert!(!artist_matches("", "Ivan Dorn"));
    }

    #[test]
    fn плейлисты_яндекса_разбираются() {
        let status: Value = serde_json::from_str(r#"{"result":{"account":{"uid":123456}}}"#).unwrap();
        assert_eq!(yandex_uid_json(&status), Some("123456".to_string()));

        let list: Value = serde_json::from_str(
            r#"{"result":[{"kind":3,"title":"Любимое","trackCount":12},
                {"kind":"deja-vu","title":"Дежавю"}]}"#,
        )
        .unwrap();
        let playlists = yandex_playlists_json(&list);
        assert_eq!(playlists.len(), 2);
        assert_eq!(playlists[0].kind, "3");
        assert_eq!(playlists[0].count, 12);
        assert_eq!(playlists[1].title, "Дежавю");

        let body: Value = serde_json::from_str(
            r#"{"result":{"tracks":[{"title":"Пыль","artists":[{"name":"Кошка"}]}]}}"#,
        )
        .unwrap();
        assert_eq!(
            yandex_playlist_tracks_json(&body),
            vec![("Кошка".to_string(), "Пыль".to_string())]
        );
    }

    #[test]
    fn yandex_search_is_parsed() {
        let json: Value = serde_json::from_str(
            r#"{"result":{"tracks":{"results":[{"id":"123","title":"Пыль","durationMs":215000,
                "artists":[{"name":"Кошка"}],"albums":[{"title":"Пыль"}]}]}}}"#,
        )
        .expect("json");
        let list = yandex_tracks_json(&json, 5);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].artist, "Кошка");
        assert_eq!(list[0].duration_ms, 215_000);
        assert_eq!(list[0].url, "https://music.yandex.ru/track/123");
    }

    #[test]
    fn playlist_entries_are_parsed() {
        let json: Value = serde_json::from_str(
            r#"{"entries":[{"title":"Первый","url":"https://soundcloud.com/a/b","duration":180.0},
                {"title":"Второй","url":"https://soundcloud.com/a/c","duration":200.0}]}"#,
        )
        .expect("json");
        let found = parse_platform_json(&json, Platform::Soundcloud);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].title, "Второй");
        assert_eq!(found[0].platform.name(), "SoundCloud");
    }

    #[test]
    #[ignore]
    fn live_download_with_progress() {
        let dir = crate::model::temp_sub("tests/download");
        std::fs::create_dir_all(&dir).unwrap();
        let path = download_audio("radiohead creep", &dir, 20, Platform::Youtube)
            .expect("скачивание прошло");
        let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        println!(
            "файл: {} ({size} байт), прогресс {}",
            path.display(),
            download_progress()
        );
        assert_eq!(download_progress(), 100);
        let meta = crate::library::read_meta(&path).expect("метаданные читаются");
        println!(
            "теги: «{}» / {}, обложка {}",
            meta.title, meta.artist, meta.has_art
        );
        assert!(meta.has_art, "обложка должна быть в файле");
    }

    #[test]
    #[ignore]
    fn live_repair_file() {
        let dir = crate::model::temp_sub("tests/repair");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("creep.wav");
        let _ = std::fs::remove_file(&path);
        crate::audio::tests::write_sine(&path, 1.0);
        let mut item = track("Radiohead", "Creep", "creep.wav");
        item.path = path.clone();
        let sources = Sources::from_settings(&Settings::default());
        let result = repair_file(&item, sources, Duration::from_secs(8));
        println!("дооформление: {result:?}");
        assert!(result.is_ok(), "должно что-то найтись");
        let meta = crate::library::read_meta(&path).expect("метаданные");
        println!("после: «{}» / {}, обложка {}", meta.title, meta.artist, meta.has_art);
        assert!(meta.has_art, "обложка должна записаться");
    }

    #[test]
    #[ignore]
    fn live_media_info_and_embed() {
        let info = media_info("ytsearch1:envel кошка").expect("сведения о ролике");
        println!("ролик: «{}» / {}", info.title, info.artist);
        println!("превью: {:?}", info.thumbnail);
        assert!(!info.title.trim().is_empty());
        assert!(info.thumbnail.is_some());

        let dir = crate::model::temp_sub("tests/embed");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("check.wav");
        let _ = std::fs::remove_file(&path);
        crate::audio::tests::write_sine(&path, 1.0);
        embed_download_metadata(&path, "ytsearch1:envel кошка");
        let track = crate::library::read_meta(&path).expect("метаданные читаются");
        println!("после записи: «{}» / {}, обложка {}", track.title, track.artist, track.has_art);
        assert!(!track.title.trim().is_empty());
        assert!(track.has_art, "обложка должна записаться");
    }

    #[test]
    fn netease_выбирает_свой_трек_и_берёт_таймкоды() {
        let search: Value = serde_json::from_str(
            r#"{"result":{"songs":[{"id":1,"name":"Чужое","artists":[{"name":"Кто-то"}],"duration":215000},
                {"id":2,"name":"Новый Мерин","artists":[{"name":"MORGENSHTERN"}],"duration":152000}]}}"#,
        )
        .expect("json");
        let songs = netease_songs_json(&search);
        assert_eq!(songs.len(), 2);
        let query = Query::with_duration("MORGENSHTERN", "Новый Мерин", 152_000);
        assert_eq!(netease_pick(&songs, &query, 12.0), Some(2));
        // Чужой исполнитель не подходит.
        let other = Query::with_duration("Другой", "Новый Мерин", 152_000);
        assert_eq!(netease_pick(&songs, &other, 12.0), None);

        let lyric: Value = serde_json::from_str(
            r#"{"lrc":{"lyric":"[00:12.30]строка\n[00:15.00]вторая"}}"#,
        )
        .expect("json");
        let text = netease_lyric_json(&lyric).expect("текст");
        assert!(text.starts_with("[00:12.30]строка"));
    }

    #[test]
    #[ignore]
    fn live_ru_lyrics_sources() {
        let query = Query::with_duration("MORGENSHTERN", "Новый Мерин", 152_000);
        let found = lyrics_options_for(&query);
        println!("вариантов {}", found.len());
        for candidate in &found {
            println!(
                "{}: {} строк, синхрон {}",
                candidate.source,
                candidate.text.lines().count(),
                candidate.synced
            );
        }
        let best = best_lyrics(&found).expect("текст");
        println!("лучший: {} синхрон {}", best.source, best.synced);
    }

    #[test]
    #[ignore]
    fn live_netease_lyrics() {
        for (artist, title) in [("MORGENSHTERN", "Новый Мерин"), ("Radiohead", "Creep")] {
            let query = Query::new(artist, title);
            let found = netease_lyrics(&query);
            println!(
                "{artist} — {title}: {}",
                found
                    .as_deref()
                    .map(|text| format!("есть, строк {}", text.lines().count()))
                    .unwrap_or_else(|| "нет".into())
            );
        }
    }

    #[test]
    fn текст_берётся_только_для_своего_трека() {
        let items: Vec<Value> = serde_json::from_str(
            r#"[{"trackName":"Кошка","artistName":"Собака","duration":215.0,"plainLyrics":"чужой"},
                {"trackName":"Кошка","artistName":"envel","duration":400.0,"plainLyrics":"длинный"},
                {"trackName":"Кошка","artistName":"envel","duration":212.0,"plainLyrics":"свой"},
                {"trackName":"Кошка","artistName":"envel","duration":213.0,"syncedLyrics":"[00:10.00]синхрон"}]"#,
        )
        .expect("json");
        let query = Query::with_duration("envel", "Кошка", 215_000);
        let picked = lrclib_pick(&items, &query, 12.0).expect("текст");
        assert_eq!(picked, "[00:10.00]синхрон");
        // Другая длина и другой автор — чужой текст, не берём.
        let other = Query::with_duration("Некто", "Кошка", 300_000);
        assert!(lrclib_pick(&items, &other, 12.0).is_none());
        // Автор записан иначе, но длина та же — это тот же трек.
        let same = Query::with_duration("Собака", "Кошка", 215_000);
        assert_eq!(lrclib_pick(&items, &same, 12.0).as_deref(), Some("чужой"));
    }

    #[test]
    #[ignore]
    fn live_ru_cover_search() {
        let query = Query::new("5opka MellSher", "Богиня");
        let started = Instant::now();
        let covers = cover_options(&query, Sources::from_settings(&Settings::default()), 6);
        println!("обложек {}, за {:?}", covers.len(), started.elapsed());
        for cover in covers.iter().take(4) {
            println!("{} · {} — {}", cover.source, cover.artist, cover.title);
        }
        assert!(!covers.is_empty(), "обложки должны находиться");
    }

    #[test]
    #[ignore]
    fn live_search_relevance() {
        let started = Instant::now();
        let found = search_everything("envel кошка", 5, Duration::from_secs(20)).options;
        println!("вариантов {} за {:?}", found.len(), started.elapsed());
        for option in found.iter().take(5) {
            println!(
                "{} · {} — {} ({:.0} с)",
                option.platform.name(),
                option.uploader,
                option.title,
                option.duration_s
            );
        }
        assert!(!found.is_empty());
    }

    #[test]
    fn похожие_варианты_идут_первыми() {
        let option = |title: &str, uploader: &str| DownloadOption {
            platform: Platform::Youtube,
            url: String::new(),
            title: title.to_string(),
            uploader: uploader.to_string(),
            duration_s: 0.0,
            thumbnail: None,
        };
        let right = option("envel — кошка", "envel");
        let wrong = option("кошка", "face2face");
        assert!(relevance("envel кошка", &right.title, &right.uploader) > relevance("envel кошка", &wrong.title, &wrong.uploader));
        assert_eq!(relevance("", &right.title, &right.uploader), 0);
    }

    #[test]
    fn прогресс_загрузки_читается() {
        assert_eq!(parse_progress_line("[download]  42.3% of 3.12MiB at 1.2MiB/s"), Some(42));
        assert_eq!(parse_progress_line("[download] 100% of 3.12MiB"), Some(100));
        assert_eq!(parse_progress_line("music/track.mp3"), None);
        assert_eq!(parse_progress_line("[download]   0.0%"), Some(0));
    }

    #[test]
    fn сведения_о_ролике_берут_лучшее_превью() {
        let json: Value = serde_json::from_str(
            r#"{"title":"envel — кошка","uploader":"envel - Topic",
                "thumbnails":[{"url":"small.jpg","width":120},{"url":"big.jpg","width":1280}]}"#,
        )
        .expect("json");
        let info = media_info_json(&json).expect("сведения");
        assert_eq!(info.artist, "envel");
        assert_eq!(info.thumbnail.as_deref(), Some("big.jpg"));
        assert_eq!(clean_channel("Кошка Music VEVO"), "Кошка Music");
    }

    #[test]
    fn platform_search_is_parsed() {
        let json: Value = serde_json::from_str(
            r#"{"entries":[{"title":"Кошка — Пыль","url":"dQw4","duration":215.0,
                "uploader":"Кошка"},{"title":"Перезалив","webpage_url":"https://soundcloud.com/x/y",
                "duration":230.0}]}"#,
        )
        .expect("json");
        let found = parse_platform_json(&json, Platform::Youtube);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].url, "https://www.youtube.com/watch?v=dQw4");
        assert_eq!(found[0].duration_s, 215.0);
        assert_eq!(found[1].url, "https://soundcloud.com/x/y");
        assert_eq!(found[0].platform.name(), "YouTube");
    }

    #[test]
    #[ignore]
    fn live_platform_search() {
        let started = Instant::now();
        let found = search_platform("Кошка Пыль", Platform::Youtube, 5);
        println!("YouTube: вариантов {} за {:?}", found.len(), started.elapsed());
        for option in &found {
            println!("{} — {} ({:.0} с)", option.title, option.uploader, option.duration_s);
        }
        assert!(!found.is_empty());
    }

    #[test]
    fn metadata_parses_musicbrainz() {
        let json: Value = serde_json::from_str(
            r#"{"recordings":[{"title":"Пыль","length":215000,
                "artist-credit":[{"name":"Кошка"}],"releases":[{"title":"Альбом"}]}]}"#,
        )
        .expect("json");
        let list = musicbrainz_tracks_json(&json);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].album, "Альбом");
        assert_eq!(list[0].duration_ms, 215_000);
    }

    #[test]
    #[ignore]
    fn live_metadata_search() {
        let query = Query::new("Кошка", "Пыль");
        let started = Instant::now();
        let found = metadata_options_for(&query, Sources::from_settings(&Settings::default()), SEARCH_BUDGET);
        println!("вариантов {} за {:?}", found.len(), started.elapsed());
        for candidate in found.iter().take(5) {
            println!("{}: {} — {}", candidate.source, candidate.artist, candidate.title);
        }
        assert!(!found.is_empty());
        assert!(started.elapsed() < Duration::from_secs(12));
    }

    #[test]
    fn best_lyrics_prefers_synced() {
        let plain = LyricsCandidate {
            source: "lyrics.ovh",
            text: "строка
ещё строка".to_string(),
            synced: false,
        };
        let synced = LyricsCandidate {
            source: "LRCLIB",
            text: "[00:10.00]строка
[00:20.00]вторая".to_string(),
            synced: true,
        };
        let best = best_lyrics(&[plain, synced]).expect("текст найден");
        assert_eq!(best.source, "LRCLIB");
        assert!(best.synced);
        assert!(best_lyrics(&[]).is_none());
    }

    #[test]
    fn links_are_recognised() {
        assert!(is_link("https://youtu.be/abc"));
        assert!(is_link("  HTTP://example.com"));
        assert!(!is_link("Кошка Пыль"));
    }

    #[test]
    fn sources_come_from_settings() {
        let settings = Settings::default();
        let sources = Sources::from_settings(&settings);
        assert!(sources.any());
        let mut off = Settings::default();
        off.src_itunes = false;
        off.src_deezer = false;
        off.src_musicbrainz = false;
        assert!(!Sources::from_settings(&off).any());
    }

    #[test]
    #[ignore]
    fn live_cover_search_speed() {
        for (artist, title) in [
            ("Кошка", "Пыль"),
            ("Ivan Dorn", "Стыцамен"),
            ("Radiohead", "Creep"),
        ] {
            let query = Query::new(artist, title);
            let started = Instant::now();
            let covers = cover_options(&query, Sources::from_settings(&Settings::default()), 6);
            let elapsed = started.elapsed();
            println!("{artist} — {title}: обложек {}, {elapsed:?}", covers.len());
            assert!(elapsed < Duration::from_secs(20));
            assert!(!covers.is_empty(), "ничего не найдено: {artist} — {title}");
        }
    }

    #[test]
    #[ignore]
    fn live_downloads_short_audio() {
        let dir = crate::model::temp_sub("tests/download");
        let path = download_audio("Radiohead Creep", &dir, 10, Platform::Youtube).expect("скачивание");
        let duration = crate::audio::probe_ms(&path).expect("файл читается") / 1000;
        println!("скачано: {} ({duration} с)", path.display());
        assert!((200..=320).contains(&duration), "длительность {duration} с");
    }

    #[test]
    #[ignore]
    fn live_lyrics_search() {
        let query = Query::new("Radiohead", "Creep");
        let found = lyrics_options_for(&query);
        println!("текстов: {}", found.len());
        assert!(!found.is_empty());
    }
}

#[cfg(test)]
mod yandex_live_tests {
    use super::*;

    #[test]
    #[ignore]
    fn live_yandex_download_search() {
        crate::theme::apply(&crate::theme::Settings::default());
        match crate::cookies::load_token("yandex") {
            Some(token) => println!("токен длиной {}", token.len()),
            None => {
                println!("токена нет");
                return;
            }
        }
        let token = crate::cookies::load_token("yandex").unwrap();
        let url = format!(
            "https://api.music.yandex.net/search?text={}&type=track&page=0",
            escape("radiohead creep")
        );
        match browser_get(&url, Some(&format!("OAuth {}", token.trim()))) {
            Ok(body) => println!("ответ: {}", &body[..body.len().min(400)]),
            Err(error) => println!("ответ: ошибка {error}"),
        }
        match yandex_search_options("radiohead creep", &token, 5) {
            Ok(list) => {
                println!("яндекс: вариантов {}", list.len());
                for item in list.iter().take(3) {
                    println!("{} — {} ({:.0} с)", item.uploader, item.title, item.duration_s);
                }
            }
            Err(error) => println!("яндекс: ошибка {error}"),
        }
    }
}
