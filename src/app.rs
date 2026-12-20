//! Состояние приложения: настройки, библиотека, очередь, действия и фоновые опросы.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::art::ArtCache;
use crate::audio::{AudioEvent, Engine, PlaybackConfig, RgMode};
use crate::db::Db;
use crate::library::{ScanProgress, ScanRequest, ScanResult};
use crate::model::{QueueItem, RepeatMode, Track};
use crate::net::{CoverCandidate, DownloadOption, LyricsCandidate, Platform, Sources, TrackCandidate};
use crate::keys::{Chord, Watcher};
use crate::system::{NowPlaying, SysEvent, System};
use crate::theme::{self, Settings};

/// Версия для журнала и настроек: в заголовке окна её не показываем.
pub const VERSION: &str = "0.1-1.2R";
/// Имя в заголовке окна и в трее — просто Musicol.
pub const TITLE: &str = "Musicol";

/// Всё, что Musicol помнит между запусками.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub volume: f32,
    pub muted: bool,
    pub muted_volume: f32,
    pub playing: bool,
    pub position_ms: u64,
    pub playback_speed: f32,
    pub mashup_volume: f32,
    pub mode: String,
    /// Очередь прошлой сессии — идентификаторы треков в порядке проигрывания.
    pub queue: Vec<i64>,
    pub queue_cursor: Option<usize>,
    pub shuffle_mode: String,
    pub repeat: RepeatMode,
    pub sort: String,
    /// Сортировка по убыванию.
    pub sort_desc: bool,
    pub artist_sort: String,
    pub rg: String,
    pub download_dir: String,
    pub main_window: Option<[f32; 2]>,
    pub window_sizes: BTreeMap<String, [f32; 2]>,
    pub accounts: Vec<serde_json::Value>,
    pub eq: crate::eq::EqSettings,
    pub settings: Settings,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            volume: 0.75,
            muted: false,
            muted_volume: 0.75,
            playing: false,
            position_ms: 0,
            playback_speed: 1.0,
            mashup_volume: 0.45,
            mode: "Normal".to_string(),
            queue: Vec::new(),
            queue_cursor: None,
            shuffle_mode: "Off".to_string(),
            repeat: RepeatMode::Off,
            sort: "Album".to_string(),
            sort_desc: false,
            artist_sort: "Tracks".to_string(),
            rg: "Off".to_string(),
            download_dir: String::new(),
            main_window: None,
            window_sizes: BTreeMap::new(),
            accounts: Vec::new(),
            eq: crate::eq::EqSettings::default(),
            settings: Settings::default(),
        }
    }
}

impl Config {
    pub fn rg_mode(&self) -> RgMode {
        match self.rg.as_str() {
            "Track" => RgMode::Track,
            "Album" => RgMode::Album,
            _ => RgMode::Off,
        }
    }
}

/// Куда смотрит правая часть окна.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    Queue,
    Songs,
    Favorites,
    Folders,
    FolderDetail(i64),
    Albums,
    AlbumDetail(String),
    Artists,
    ArtistDetail(String),
    Playlists,
    PlaylistDetail(i64),
    Settings,
}

impl View {
    pub fn title(&self) -> String {
        match self {
            Self::Queue => "Очередь".into(),
            Self::Songs => "Все треки".into(),
            Self::Favorites => "Избранное".into(),
            Self::Folders => "Папки".into(),
            Self::FolderDetail(_) => "Папка".into(),
            Self::Albums => "Альбомы".into(),
            Self::AlbumDetail(key) => album_title(key),
            Self::Artists => "Исполнители".into(),
            Self::ArtistDetail(name) => name.clone(),
            Self::Playlists => "Плейлисты".into(),
            Self::PlaylistDetail(_) => "Плейлист".into(),
            Self::Settings => "Настройки".into(),
        }
    }
}

/// Ключ альбома в виде «исполнитель\u{1}название».
fn album_title(key: &str) -> String {
    key.split('\u{1}').nth(1).unwrap_or(key).to_string()
}

/// Группа треков одного альбома.
#[derive(Clone, Debug)]
pub struct Album {
    pub key: String,
    pub title: String,
    pub artist: String,
    pub year: Option<i32>,
    pub track_ids: Vec<i64>,
}

impl Album {
    pub fn duration_ms(&self, tracks: &HashMap<i64, Track>) -> u64 {
        self.track_ids
            .iter()
            .filter_map(|id| tracks.get(id))
            .map(|track| track.duration_ms)
            .sum()
    }
}

/// Группа треков одного исполнителя.
#[derive(Clone, Debug)]
pub struct Artist {
    pub name: String,
    pub track_ids: Vec<i64>,
    pub album_count: usize,
}

/// Очередь воспроизведения.
#[derive(Clone, Debug, Default)]
pub struct Queue {
    pub items: Vec<QueueItem>,
    pub cursor: Option<usize>,
    pub shuffle: bool,
    /// Порядок проигрывания при шаффле: индексы в `items`.
    pub order: Vec<usize>,
    seed: u64,
}

impl Queue {
    pub fn fill(&mut self, items: Vec<QueueItem>, start: Option<usize>) {
        self.items = items;
        self.cursor = start.filter(|index| *index < self.items.len());
        self.order = (0..self.items.len()).collect();
        if self.shuffle {
            self.reshuffle();
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
        self.cursor = None;
    }

    pub fn current(&self) -> Option<&QueueItem> {
        self.cursor.and_then(|index| self.items.get(index))
    }

    pub fn set_shuffle(&mut self, shuffle: bool) {
        self.shuffle = shuffle;
        if shuffle {
            self.reshuffle();
        } else {
            self.order = (0..self.items.len()).collect();
        }
    }

    /// Добавляет треки в конец очереди: текущий трек и порядок не сбиваются.
    pub fn append(&mut self, items: Vec<QueueItem>) {
        if items.is_empty() {
            return;
        }
        let start = self.items.len();
        let count = items.len();
        self.items.extend(items);
        self.order.extend(start..start + count);
        if self.shuffle && count > 1 {
            // Перемешиваем только новый хвост, чтобы не дёргать уже сыгранное.
            for position in (1..count).rev() {
                self.seed = self.next_seed();
                let swap = (self.seed % (position as u64 + 1)) as usize;
                let left = self.order.len() - count + position;
                let right = self.order.len() - count + swap;
                self.order.swap(left, right);
            }
        }
    }

    /// Перемешивает хвост от текущего трека: сыгранное вперёд не попадает.
    pub fn reshuffle(&mut self) {
        let len = self.items.len();
        self.order = (0..len).collect();
        if len < 2 {
            return;
        }
        for index in (1..len).rev() {
            self.seed = self.next_seed();
            let swap = (self.seed % (index as u64 + 1)) as usize;
            self.order.swap(index, swap);
        }
    }

    fn next_seed(&mut self) -> u64 {
        if self.seed == 0 {
            self.seed = crate::model::now_secs() as u64 ^ 0x9E37_79B9_7F4A_7C15;
        }
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    fn order_position(&self, index: usize) -> Option<usize> {
        self.order.iter().position(|value| *value == index)
    }

    /// Следующий трек с учётом режима повтора.
    pub fn advance(&mut self, repeat: RepeatMode) -> Option<usize> {
        let current = self.cursor?;
        if repeat == RepeatMode::One {
            return Some(current);
        }
        let position = self.order_position(current).unwrap_or(0);
        if position + 1 < self.order.len() {
            self.cursor = Some(self.order[position + 1]);
            return Some(self.order[position + 1]);
        }
        if repeat == RepeatMode::All && !self.order.is_empty() {
            if self.shuffle {
                self.reshuffle();
                self.cursor = Some(self.order[0]);
                return self.cursor;
            }
            self.cursor = Some(self.order[0]);
            return self.cursor;
        }
        None
    }

    /// Предыдущий трек: повтор и случайный порядок учитываются теми же правилами.
    pub fn back(&mut self) -> Option<usize> {
        let current = self.cursor?;
        let position = self.order_position(current).unwrap_or(0);
        if position == 0 {
            self.cursor = Some(self.order[0]);
            return self.cursor;
        }
        self.cursor = Some(self.order[position - 1]);
        self.cursor
    }
}

/// Убирает префикс `\?\`, который Windows добавляет длинным путям.
pub fn plain_path(path: &std::path::Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().trim_start_matches(r"\?\").to_string())
}

/// С какой площадки качаем: по ссылке видно сразу.
pub fn platform_of(target: &str) -> String {
    let text = target.to_lowercase();
    if text.contains("soundcloud.com") {
        "SoundCloud".to_string()
    } else if text.contains("youtube.com") || text.contains("youtu.be") {
        "YouTube".to_string()
    } else if text.contains("music.yandex") {
        "Яндекс".to_string()
    } else {
        String::new()
    }
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Musicol")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn db_path() -> PathBuf {
    data_dir().join("library.db")
}

pub fn art_dir() -> PathBuf {
    data_dir().join("art")
}

pub fn log_path() -> PathBuf {
    data_dir().join("musicol.log")
}

fn log_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub fn log_line(message: &str) {
    let _guard = crate::sync::lock(log_lock());
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(meta) = std::fs::metadata(log_path()) {
        if meta.len() > 2 * 1024 * 1024 {
            rotate_log();
        }
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        use std::io::Write;
        let _ = writeln!(file, "{} {}", crate::model::now_secs(), message);
    }
}

pub fn rotate_log() {
    let path = log_path();
    if path.exists() {
        let old = path.with_file_name("musicol.old.log");
        let _ = std::fs::rename(&path, old);
    }
}

pub fn write_crash_log(text: &str) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("crash.log"), text);
}

/// Поднимает приоритет процесса: звук меньше спотыкается о фоновые задачи.
pub fn apply_priority_once() {
    #[cfg(windows)]
    unsafe {
        use std::ffi::c_void;
        extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
            fn SetPriorityClass(process: *mut c_void, class: u32) -> i32;
        }
        const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
        SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
    }
}

/// Опускает текущий поток до «ниже обычного»: фоновые задачи не мешают звуку.
pub fn mark_background_thread() {
    #[cfg(windows)]
    unsafe {
        use std::ffi::c_void;
        extern "system" {
            fn GetCurrentThread() -> *mut c_void;
            fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
        }
        const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

pub fn load_config() -> Config {
    let path = config_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => {
            let backup = data_dir().join("config.backup1.json");
            std::fs::read_to_string(backup).unwrap_or_default()
        }
    };
    match serde_json::from_str(&text) {
        Ok(config) => config,
        Err(error) => {
            log_line(&format!("конфиг не прочитался ({error}), беру значения по умолчанию"));
            Config::default()
        }
    }
}

/// Пишет конфиг через временный файл, чтобы обрыв не оставил половину.
pub fn save_config(config: &Config) -> std::io::Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    let text = serde_json::to_string_pretty(config).unwrap_or_default();
    let temporary = dir.join("config.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, config_path())
}

/// Держит две резервные копии конфига, как было в прежней версии.
pub fn write_config_backup(config: &Config) {
    let dir = data_dir();
    let first = dir.join("config.backup1.json");
    let second = dir.join("config.backup2.json");
    if first.is_file() {
        let _ = std::fs::rename(&first, &second);
    }
    if let Ok(text) = serde_json::to_string_pretty(config) {
        let _ = std::fs::write(first, text);
    }
}

/// Название для сравнения дублей: без мусора, регистра и лишних знаков.
/// Первый исполнитель без соавторов: «madk1d, тёмный принц» → «madk1d».
/// Дубликаты часто отличаются только списком гостей в теге, и одинаковые
/// треки из-за этого не попадали в группы.
fn primary_artist(value: &str) -> String {
    let cleaned = crate::names::clean_text(value).to_lowercase();
    let first = cleaned.split([',', '&', ';']).next().unwrap_or(&cleaned);
    let first = first.split(" feat").next().unwrap_or(first);
    normalize_title(first)
}

pub fn normalize_title(value: &str) -> String {
    let cleaned = crate::names::clean_text(value).to_lowercase();
    let mut result = String::with_capacity(cleaned.len());
    let mut space = false;
    for symbol in cleaned.chars() {
        if symbol.is_alphanumeric() {
            result.push(symbol);
            space = false;
        } else if !space && !result.is_empty() {
            result.push(' ');
            space = true;
        }
    }
    result.trim().to_string()
}

/// Группы треков, которые похожи на один и тот же в нескольких папках.
/// Пишет строку в журнал действий: этим пользуются и сетевые потоки.
pub fn log_action(what: &str) {
    let path = data_dir().join("actions.log");
    // Больше двух мегабайт не держим: журнал нужен для свежих событий.
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 2 * 1024 * 1024 {
            let _ = std::fs::remove_file(&path);
        }
    }
    let line = format!("{} {what}\n", now_text());
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| std::io::Write::write_all(&mut file, line.as_bytes()));
}

/// Время для журнала: «2026-12-14 19:12:34».
pub fn now_text() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0) as i64;
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    let (hour, minute, second) = (rest / 3600, (rest % 3600) / 60, rest % 60);
    // Календарь по алгоритму Howard Hinnant: без внешних библиотек.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// Остался ли в имени адрес сайта («Muzek.net» и подобное).
fn has_site_name(value: &str) -> bool {
    value
        .split_whitespace()
        .any(|token| crate::names::looks_like_site(token))
}

pub fn find_duplicates(tracks: &[Track]) -> Vec<Vec<i64>> {
    let mut groups: HashMap<String, Vec<i64>> = HashMap::new();
    for track in tracks {
        let key = format!(
            "{}\u{1}{}",
            primary_artist(&track.artist_or_unknown()),
            normalize_title(&track.title)
        );
        groups.entry(key).or_default().push(track.id);
    }

    // Второй проход: одинаковый исполнитель, та же длина (±2 с) и почти то же
    // название. Ловит «Но ый Мерин» и «Новый Мерин», опечатки и битые символы.
    let mut loose: Vec<Vec<i64>> = Vec::new();
    for track in tracks {
        let artist = primary_artist(&track.artist_or_unknown());
        let title = normalize_title(&track.title);
        if title.is_empty() {
            continue;
        }
        let mut placed = false;
        for group in loose.iter_mut() {
            let Some(other) = tracks.iter().find(|candidate| candidate.id == group[0]) else {
                continue;
            };
            let same_artist = primary_artist(&other.artist_or_unknown()) == artist;
            let close_length = track.duration_ms.abs_diff(other.duration_ms) <= 2_000;
            let close_title =
                similar_titles(&title, &normalize_title(&other.title));
            if same_artist && close_length && close_title {
                group.push(track.id);
                placed = true;
                break;
            }
        }
        if !placed {
            loose.push(vec![track.id]);
        }
    }

    let mut result: Vec<Vec<i64>> = groups
        .into_iter()
        .filter(|(_, ids)| ids.len() > 1)
        .map(|(_, ids)| ids)
        .collect();
    for mut group in loose {
        if group.len() < 2 {
            continue;
        }
        // Добавляем в группы то, что нашлось по сходству, но не попало в точные.
        let mut merged = false;
        for existing in result.iter_mut() {
            if existing.iter().any(|id| group.contains(id)) {
                for id in group.drain(..) {
                    if !existing.contains(&id) {
                        existing.push(id);
                    }
                }
                merged = true;
                break;
            }
        }
        if !merged {
            result.push(group);
        }
    }
    for ids in result.iter_mut() {
        ids.sort_unstable();
        ids.dedup();
    }
    result.retain(|ids| ids.len() > 1);
    result.sort();
    result
}

/// Названия почти совпадают: одна опечатка или лишний символ на слово.
pub fn similar_titles(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    let left_chars: Vec<char> = left.chars().collect();
    let right_chars: Vec<char> = right.chars().collect();
    let longest = left_chars.len().max(right_chars.len());
    if longest == 0 {
        return false;
    }
    // Названия из одного-двух символов сравниваем только точно.
    if longest < 4 {
        return false;
    }
    let allowed = 1 + longest / 12;
    levenshtein(&left_chars, &right_chars) <= allowed
}

fn levenshtein(left: &[char], right: &[char]) -> usize {
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0usize; right.len() + 1];
    for (index, left_char) in left.iter().enumerate() {
        current[0] = index + 1;
        for (position, right_char) in right.iter().enumerate() {
            let cost = if left_char == right_char { 0 } else { 1 };
            current[position + 1] = (previous[position + 1] + 1)
                .min(current[position] + 1)
                .min(previous[position] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

/// Совпадает ли название кандидата с искомым (хотя бы по вхождению).
fn title_matches_query(title: &str, wanted: &str) -> bool {
    let title = title.to_lowercase();
    let wanted = wanted.to_lowercase();
    !wanted.is_empty() && !title.is_empty() && (title.contains(&wanted) || wanted.contains(&title))
}

/// Ремиксы, версии и каверы: их место ниже оригинала.
fn looks_like_variant(title: &str) -> bool {
    let title = title.to_lowercase();
    [
        "remix",
        "version",
        "remaster",
        "instrumental",
        "karaoke",
        "cover",
        "edit",
        "live",
    ]
    .iter()
    .any(|word| title.contains(word))
}

/// Отбирает варианты для окна «Найти трек»: чужие исполнители с другой длиной
/// отбрасываются, одинаковые пары «автор — название» склеиваются в одну строку,
/// сверху идут совпадения и по автору, и по длительности.
pub fn accept_candidates(
    existing: &mut Vec<TrackCandidate>,
    incoming: Vec<TrackCandidate>,
    query: &crate::net::Query,
    duration_ms: u64,
) {
    let mut weak: Vec<TrackCandidate> = Vec::new();
    for candidate in incoming {
        if candidate.title.trim().is_empty() {
            continue;
        }
        let artist_ok = query.artist.trim().is_empty()
            || crate::net::artist_matches(&candidate.artist, &query.artist);
        let diff = if duration_ms > 0 && candidate.duration_ms > 0 {
            candidate.duration_ms.abs_diff(duration_ms)
        } else {
            u64::MAX
        };
        // Чужой автор и совсем другая длина — это не наш трек.
        if !artist_ok && diff > 15_000 {
            weak.push(candidate);
            continue;
        }
        if let Some(same) = existing.iter_mut().find(|other| {
            other.title.eq_ignore_ascii_case(&candidate.title)
                && other.artist.eq_ignore_ascii_case(&candidate.artist)
        }) {
            if !same.source.contains(&candidate.source) {
                same.source = format!("{}, {}", same.source, candidate.source);
            }
            continue;
        }
        existing.push(candidate);
    }
    // Если подходящих не осталось вовсе, показываем хотя бы совпадения по названию:
    // пустой список хуже, чем слабая догадка.
    if existing.is_empty() {
        let wanted = query.title.to_lowercase();
        let words: Vec<String> = wanted
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word.chars().count() >= 3)
            .map(|word| word.to_string())
            .collect();
        weak.retain(|candidate| {
            let title = candidate.title.to_lowercase();
            if wanted.is_empty() {
                return false;
            }
            // Каталоги (Deezer, iTunes, MusicBrainz) всегда знают исполнителя:
            // если он чужой — это не наш трек, а не перезалив с мемным названием.
            // Перезаливы бывают только на YouTube и SoundCloud.
            let uploads = candidate.source.contains("YouTube")
                || candidate.source.contains("SoundCloud");
            if !uploads {
                return false;
            }
            // Длительность известна у обоих — сверяем её, и всё.
            if duration_ms > 0 && candidate.duration_ms > 0 {
                return candidate.duration_ms.abs_diff(duration_ms) <= 15_000;
            }
            // Без длительности пропускаем только почти точное название:
            // «v potoke» — это не «V potoke mode», и чужой ролик нам не нужен.
            let ratio = title.chars().count() as f32 / wanted.chars().count().max(1) as f32;
            if (title.contains(&wanted) || wanted.contains(&title)) && (0.75..=1.4).contains(&ratio)
            {
                return true;
            }
            // Иначе нужны два слова названия: одного «mode» мало.
            words.iter().filter(|word| title.contains(*word)).count() >= 2
                && candidate.duration_ms == 0
                && duration_ms == 0
        });
        existing.append(&mut weak);
    }
    sort_candidates(existing, query, duration_ms);
}

/// Порядок строк в окне: сначала совпадения по автору и названию, ниже ремиксы.
pub fn sort_candidates(list: &mut [TrackCandidate], query: &crate::net::Query, duration_ms: u64) {
    let query_is_variant = looks_like_variant(&query.title);
    list.sort_by_key(|candidate| {
        let artist_ok = query.artist.trim().is_empty()
            || crate::net::artist_matches(&candidate.artist, &query.artist);
        let title_ok = title_matches_query(&candidate.title, &query.title);
        let variant = !query_is_variant && looks_like_variant(&candidate.title);
        let diff = if duration_ms > 0 && candidate.duration_ms > 0 {
            candidate.duration_ms.abs_diff(duration_ms)
        } else {
            u64::MAX
        };
        (!artist_ok, !title_ok, variant, diff, candidate.title.to_lowercase())
    });
}

/// За кем сохраняются эквалайзер и скорость.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqTarget {
    Track(i64),
    Playlist(i64),
}

/// Что нашлось по текущему треку.
#[derive(Clone, Debug, Default)]
pub struct SearchResults {
    pub track_id: i64,
    pub covers: Vec<CoverCandidate>,
    pub lyrics: Vec<LyricsCandidate>,
    pub tracks: Vec<TrackCandidate>,
    pub covers_done: bool,
    pub lyrics_done: bool,
    pub tracks_done: bool,
    /// Сколько площадок ещё не ответили.
    pub pending: usize,
    /// Сколько раз уже пробовали другой запрос: 0 — нет, 1 — цифрами, 2 — только название.
    pub retry_stage: usize,
}

/// Ответы фоновых сетевых задач.
enum NetEvent {
    Covers(i64, Vec<CoverCandidate>),
    Lyrics(i64, Vec<LyricsCandidate>),
    /// Текст, найденный в фоне при старте трека.
    AutoLyrics(i64, Option<LyricsCandidate>),
    /// Варианты автора, названия и альбома с площадок.
    Tracks(i64, Vec<TrackCandidate>),
    /// Часть сведений от одной площадки: окно заполняется по мере ответов.
    TracksFrom(i64, Vec<TrackCandidate>),
    /// Теги записаны в файл.
    MetadataApplied(i64, Result<(), String>),
    /// Варианты для скачивания с площадки.
    DownloadOptions(crate::net::DownloadSearch),
    /// Похожие треки для указанного трека.
    Similar(i64, Vec<TrackCandidate>),
    /// Треки чужого плейлиста.
    Playlist(Vec<DownloadOption>),
    /// Плейлисты аккаунта, в которых лежит трек.
    PlaylistMatches(i64, Vec<String>),
    /// Один трек дооформлен (или не получилось).
    Repaired(usize, usize, Result<String, String>),
    /// Дооформление закончилось: сколько треков прошло.
    RepairFinished(usize),
    CoverApplied(i64, Result<(), String>),
    Downloaded(Result<PathBuf, String>),
    Connected(String, Result<String, String>),
}

pub struct App {
    pub config: Config,
    pub volume: f32,
    pub muted: bool,
    pub view: View,
    pub search: String,
    pub tracks: Vec<Track>,
    pub track_index: HashMap<i64, Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    pub queue: Queue,
    pub playing: Option<i64>,
    pub position_ms: u64,
    /// Позиция для плавной отрисовки ползунка: догоняет настоящую.
    pub smooth_ms: f32,
    /// К какому треку список уже прокручен.
    pub centered_track: Option<i64>,
    /// Когда нажали «удалить всё» — для подтверждения через пять секунд.
    pub wipe_armed_at: Option<Instant>,
    /// Ввод имени при сохранении очереди в плейлист.
    pub queue_save_name: Option<String>,
    /// Какое действие ждёт нажатия клавиш для нового сочетания.
    pub hotkey_capture: Option<String>,
    /// Плейлист, удаление которого подтверждают (и когда нажали).
    pub playlist_delete_armed: Option<(i64, Instant)>,
    /// Какой трек сейчас тащат мышью (для перестановки в очереди).
    pub dragging_track: Option<i64>,
    pub duration_ms: u64,
    pub engine: Option<Engine>,
    pub art: ArtCache,
    pub scan: crate::sync::Shared<ScanProgress>,
    scan_rx: Option<Receiver<ScanResult>>,
    pub db_error: Option<String>,
    db: Option<Db>,
    dirty: bool,
    saved_at: Instant,
    pub status: String,
    pub engine_error: Option<String>,
    pub show_eq: bool,
    pub show_duplicates: bool,
    pub karaoke: bool,
    /// Строка текста, до которой караоке уже прокрутили.
    pub karaoke_line: Option<usize>,
    /// Треки, для которых автоматический поиск текста уже запускали.
    lyrics_asked: HashSet<i64>,
    /// Автопоиск текста идёт прямо сейчас: второй не запускаем.
    auto_lyrics_busy: bool,
    pub settings_tab: usize,
    /// Подстраница внутри раздела настроек: «Цвета»/«Фон», «Общие»/«Клавиши»/«Аккаунты».
    pub settings_page: usize,
    pub show_search: bool,
    /// Вкладки окна «Найти трек»: каждая — свой трек и свой поиск.
    pub search_tabs: Vec<SearchResults>,
    /// Какая вкладка открыта.
    pub search_active: usize,
    /// Что записали в теги: чтобы список обновился, не дожидаясь сканирования.
    pending_meta: Option<(i64, String, String, String)>,
    /// Перечитали ли названия из тегов в этом запуске.
    names_refreshed: bool,
    /// Надо поставить курсор в поле поиска (Ctrl+F или клик по значку).
    pub focus_search: bool,
    /// Держим ли окно поверх остальных (мини-плеер с закреплением).
    on_top_applied: Option<bool>,
    /// Кнопка «свернуть в трей» нажата в этом кадре.
    hide_requested: bool,
    /// Окно «Найти трек» развёрнуто на весь экран.
    pub search_expanded: bool,
    /// Последняя ошибка записи тегов: её видно в окне.
    pub meta_error: Option<String>,
    net_sender: std::sync::mpsc::Sender<NetEvent>,
    net_receiver: std::sync::mpsc::Receiver<NetEvent>,
    pub playlist_rename: Option<(i64, String)>,
    pub show_download: bool,
    pub download_target: String,
    /// Что случилось с площадками во время поиска.
    pub download_note: String,
    /// Что качается сейчас и что уже закончилось.
    pub download_current: Option<String>,
    pub download_log: Vec<(String, bool)>,
    /// Когда последний раз переоткрывали файл из-за настроек звука.
    last_restart: Instant,
    /// Снимок папок и плейлистов: база не опрашивается на каждый кадр.
    folders_cache: Vec<crate::db::Folder>,
    playlists_cache: Vec<(i64, String, usize)>,
    /// Откуда взят каждый файл: путь → площадка.
    pub track_sources: HashMap<PathBuf, String>,
    /// Площадка текущей загрузки.
    download_source: String,
    /// Маленькие превью вариантов скачивания (по адресу картинки).
    download_thumbs: HashMap<String, egui::TextureHandle>,
    thumbs_asked: HashSet<String>,
    thumbs_tx: std::sync::mpsc::Sender<(String, egui::ColorImage)>,
    thumbs_rx: std::sync::mpsc::Receiver<(String, egui::ColorImage)>,
    pub download_status: String,
    pub downloading: bool,
    /// Площадка для поиска: 0 — YouTube, 1 — SoundCloud.
    pub download_platform: usize,
    pub download_options: Vec<DownloadOption>,
    pub download_searching: bool,
    /// Трек, который ждёт подтверждения удаления с диска.
    pub pending_delete: Option<i64>,
    /// Когда запросили удаление: кнопка включается через 3 секунды.
    pub delete_armed_at: Instant,
    /// Удаление прямо из окна дубликатов: трек и время запроса.
    pub dupes_delete: Option<(i64, Instant)>,
    /// Что показать в окне дубликатов: подсказку или причину отказа.
    pub dupes_note: String,
    /// Что настраиваем окном эквалайзера: трек или плейлист.
    pub eq_target: Option<EqTarget>,
    pub show_eq_target: bool,
    /// До какого момента идёт кроссфейд: в это время новый трек не трогаем.
    crossfade_until: Option<Instant>,
    /// Сколько треков уже прошло дооформление и сколько всего намечено.
    pub repair_done: usize,
    pub repair_total: usize,
    /// Дооформление идёт.
    pub repairing: bool,
    repair_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Результат поиска по плейлистам аккаунта.
    pub playlist_matches: Vec<String>,
    pub playlist_matches_done: bool,
    playlist_matches_for: Option<i64>,
    pub show_playlist_matches: bool,
    pub playlist_url: String,
    pub playlist_options: Vec<DownloadOption>,
    pub playlist_selected: Vec<bool>,
    pub playlist_loading: bool,
    pub playlist_status: String,
    pub download_queue: std::collections::VecDeque<String>,
    pub show_similar: bool,
    pub similar: Vec<TrackCandidate>,
    pub similar_done: bool,
    similar_id: Option<i64>,
    login_child: Option<std::process::Child>,
    pub key_watcher: Option<Watcher>,
    /// Для какого трека уже посчитан цвет обложки.
    cover_color_track: Option<i64>,
    cover_color: Option<egui::Color32>,
    preview_key: String,
    preview_texture: Option<egui::TextureHandle>,
    waves_preview_key: String,
    waves_preview_texture: Option<egui::TextureHandle>,
    waves_key: String,
    waves_texture: Option<egui::TextureHandle>,
    background_path: Option<String>,
    /// С каким размытием построена текущая текстура фона.
    background_blur: f32,
    background_texture: Option<egui::TextureHandle>,
    pub system: Option<System>,
    /// Окно спрятано в трей, а не закрыто.
    pub hidden_to_tray: bool,
    /// Настройки, закреплённые за плейлистом играющего трека.
    playlist_pin: Option<(f32, Option<[f32; 10]>)>,
    /// Какой размер шрифта уже применён к виджетам.
    text_key: String,
    /// Какая палитра уже применена к виджетам.
    visuals_key: String,
    /// Какой шрифт уже стоит в egui.
    font_applied: String,
    /// Какой режим окна уже применён: обычный или мини-плеер.
    mode_applied: Option<bool>,
    /// Размер окна до перехода в мини-плеер.
    full_size: Option<egui::Vec2>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut config = load_config();
        // Старые настройки помнят слишком низкую панель — поднимаем до рабочей.
        config.settings.transport_height = config.settings.transport_height.clamp(120.0, 170.0);
        theme::apply(&config.settings);
        let palette = theme::palette();
        // Тема всегда тёмная: иначе система подсовывает светлые виджеты.
        cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
        cc.egui_ctx.set_visuals(crate::theme::design_visuals(&palette));
        cc.egui_ctx.all_styles_mut(|style| {
            style.spacing.item_spacing =
                egui::vec2(crate::theme::px(8.0), crate::theme::px(8.0));
            style.spacing.button_padding =
                egui::vec2(crate::theme::px(10.0), crate::theme::px(6.0));
        });
        crate::theme::apply_text_styles(&cc.egui_ctx);
        crate::icons::preload(&cc.egui_ctx);
        log_line(&format!(
            "запуск {TITLE} {VERSION}, данных в {}",
            data_dir().display()
        ));

        let (net_sender, net_receiver) = std::sync::mpsc::channel();
        let (thumbs_tx, thumbs_rx) = std::sync::mpsc::channel();
        let (db, db_error) = match Db::open(&db_path()) {
            Ok(db) => (Some(db), None),
            Err(error) => {
                log_line(&format!("база не открылась: {error}"));
                (None, Some(error.to_string()))
            }
        };

        let mut app = Self {
            volume: config.volume,
            muted: config.muted,
            config,
            view: View::Songs,
            search: String::new(),
            tracks: Vec::new(),
            track_index: HashMap::new(),
            albums: Vec::new(),
            artists: Vec::new(),
            queue: Queue::default(),
            playing: None,
            position_ms: 0,
            smooth_ms: 0.0,
            centered_track: None,
            wipe_armed_at: None,
            queue_save_name: None,
            hotkey_capture: None,
            playlist_delete_armed: None,
            dragging_track: None,
            duration_ms: 0,
            engine: None,
            art: ArtCache::new(art_dir()),
            scan: crate::sync::shared(ScanProgress::default()),
            scan_rx: None,
            db_error,
            db,
            dirty: false,
            saved_at: Instant::now(),
            status: String::new(),
            engine_error: None,
            show_eq: false,
            show_duplicates: false,
            karaoke: false,
            karaoke_line: None,
            lyrics_asked: HashSet::new(),
            auto_lyrics_busy: false,
            settings_tab: 0,
            settings_page: 0,
            show_search: false,
            search_tabs: Vec::new(),
            search_active: 0,
            pending_meta: None,
            names_refreshed: false,
            focus_search: false,
            on_top_applied: None,
            hide_requested: false,
            search_expanded: false,
            meta_error: None,
            net_sender,
            net_receiver,
            playlist_rename: None,
            show_download: false,
            download_target: String::new(),
            download_note: String::new(),
            download_current: None,
            download_log: Vec::new(),
            last_restart: Instant::now(),
            folders_cache: Vec::new(),
            playlists_cache: Vec::new(),
            track_sources: HashMap::new(),
            download_source: String::new(),
            download_thumbs: HashMap::new(),
            thumbs_asked: HashSet::new(),
            thumbs_tx,
            thumbs_rx,
            download_status: String::new(),
            downloading: false,
            download_platform: 0,
            download_options: Vec::new(),
            download_searching: false,
            pending_delete: None,
            delete_armed_at: Instant::now(),
            dupes_delete: None,
            dupes_note: String::new(),
            eq_target: None,
            show_eq_target: false,
            crossfade_until: None,
            repair_done: 0,
            repair_total: 0,
            repairing: false,
            repair_cancel: None,
            playlist_matches: Vec::new(),
            playlist_matches_done: false,
            playlist_matches_for: None,
            show_playlist_matches: false,
            playlist_url: String::new(),
            playlist_options: Vec::new(),
            playlist_selected: Vec::new(),
            playlist_loading: false,
            playlist_status: String::new(),
            download_queue: std::collections::VecDeque::new(),
            show_similar: false,
            similar: Vec::new(),
            similar_done: false,
            similar_id: None,
            login_child: None,
            key_watcher: None,
            cover_color_track: None,
            cover_color: None,
            preview_key: String::new(),
            preview_texture: None,
            waves_preview_key: String::new(),
            waves_preview_texture: None,
            waves_key: String::new(),
            waves_texture: None,
            background_path: None,
            background_blur: -1.0,
            background_texture: None,
            system: None,
            hidden_to_tray: false,
            playlist_pin: None,
            text_key: String::new(),
            visuals_key: format!(
                "{}|{}|{}|{}|{}",
                palette.accent.to_array().iter().sum::<u8>(),
                palette.bg.to_array().iter().sum::<u8>(),
                palette.card.to_array().iter().sum::<u8>(),
                palette.text.to_array().iter().sum::<u8>(),
                palette.muted.to_array().iter().sum::<u8>(),
            ),
            font_applied: String::new(),
            mode_applied: None,
            full_size: None,
        };
        app.action_log(&format!("запуск Musicol {VERSION}"));
        app.start_key_watcher();
        app.prefetch_ytdlp();
        app.reload();
        app.repair_broken_text();
        app.restore_queue();
        app.scan_library();
        app
    }

    pub fn plain_path(path: &std::path::Path) -> PathBuf {
        crate::app::plain_path(path)
    }

    /// Латает в базе строки, которые когда-то сохранились испорченной
    /// кодировкой: такие видны по знакам замены или латинице вместо кириллицы.
    /// Значения берутся заново из тегов файла, база правится на месте.
    pub fn repair_broken_text(&mut self) {
        let broken: Vec<Track> = self
            .tracks
            .iter()
            .filter(|track| {
                crate::names::looks_broken(&track.artist)
                    || crate::names::looks_broken(&track.title)
                    || crate::names::looks_broken(&track.album)
                    || has_site_name(&track.artist)
                    || has_site_name(&track.title)
            })
            .cloned()
            .collect();
        if broken.is_empty() {
            return;
        }
        let Some(db) = self.db.as_ref() else {
            return;
        };
        let mut fixed = 0usize;
        for track in broken {
            let Some(meta) = crate::library::read_meta(&track.path) else {
                continue;
            };
            let pick = |fresh: &str, old: &str| {
                if fresh.trim().is_empty() || crate::names::looks_broken(fresh) {
                    old.to_string()
                } else {
                    fresh.to_string()
                }
            };
            let artist = pick(&meta.artist, &track.artist);
            let title = pick(&meta.title, &track.title);
            let album = pick(&meta.album, &track.album);
            if artist == track.artist && title == track.title && album == track.album {
                continue;
            }
            db.update_track_fields(track.id, &artist, &title, &album);
            fixed += 1;
        }
        if fixed > 0 {
            log_line(&format!("кодировка: исправлено названий {fixed}"));
            self.reload();
            self.status = format!("починил кодировку в {fixed} треках");
        }
    }

    /// Перечитывает треки из базы и пересобирает группы.
    pub fn reload(&mut self) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        self.tracks = db.tracks();
        self.tracks.sort_by(|left, right| {
            left.artist_or_unknown()
                .to_lowercase()
                .cmp(&right.artist_or_unknown().to_lowercase())
                .then(left.album_or_unknown().to_lowercase().cmp(&right.album_or_unknown().to_lowercase()))
                .then(left.track_no.unwrap_or(0).cmp(&right.track_no.unwrap_or(0)))
                .then(left.title.to_lowercase().cmp(&right.title.to_lowercase()))
        });
        self.track_index = self
            .tracks
            .iter()
            .map(|track| (track.id, track.clone()))
            .collect();
        self.track_sources = db.sources();
        self.folders_cache = db.folders();
        self.playlists_cache = db
            .playlists()
            .into_iter()
            .map(|playlist| (playlist.id, playlist.name, playlist.track_count))
            .collect();
        self.rebuild_groups();
    }

    fn rebuild_groups(&mut self) {
        let mut albums: BTreeMap<String, Album> = BTreeMap::new();
        let mut artists: HashMap<String, Artist> = HashMap::new();
        for track in &self.tracks {
            let key = track.album_key();
            let album = albums.entry(key.clone()).or_insert_with(|| Album {
                key,
                title: track.album_or_unknown().to_string(),
                artist: track.album_artist_or_self().to_string(),
                year: track.year,
                track_ids: Vec::new(),
            });
            album.track_ids.push(track.id);
            if album.year.is_none() {
                album.year = track.year;
            }
            let name = track.artist_or_unknown().to_string();
            let artist = artists.entry(name.clone()).or_insert_with(|| Artist {
                name,
                track_ids: Vec::new(),
                album_count: 0,
            });
            artist.track_ids.push(track.id);
        }
        for album in albums.values_mut() {
            album.track_ids.sort_by_key(|id| {
                self.track_index
                    .get(id)
                    .map(|track| (track.disc_no.unwrap_or(1), track.track_no.unwrap_or(0)))
                    .unwrap_or((1, 0))
            });
        }
        for artist in artists.values_mut() {
            let mut keys: Vec<String> = artist
                .track_ids
                .iter()
                .filter_map(|id| self.track_index.get(id))
                .map(|track| track.album_key())
                .collect();
            keys.sort();
            keys.dedup();
            artist.album_count = keys.len();
            artist.track_ids.sort_by_key(|id| {
                self.track_index
                    .get(id)
                    .map(|track| (track.album_or_unknown().to_lowercase(), track.track_no.unwrap_or(0)))
                    .unwrap_or((String::new(), 0))
            });
        }
        self.albums = albums.into_values().collect();
        let mut list: Vec<Artist> = artists.into_values().collect();
        list.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
        self.artists = list;
    }

    fn restore_queue(&mut self) {
        if self.config.queue.is_empty() {
            return;
        }
        let items: Vec<QueueItem> = self
            .config
            .queue
            .iter()
            .filter_map(|id| self.track_index.get(id))
            .map(QueueItem::from_track)
            .collect();
        let cursor = self
            .config
            .queue_cursor
            .filter(|index| *index < items.len());
        let shuffle = self.config.shuffle_mode != "Off";
        self.queue.fill(items, cursor);
        self.queue.set_shuffle(shuffle);
        if let Some(item) = self.queue.current() {
            self.playing = Some(item.track_id);
            self.duration_ms = item.duration_ms;
        }
        self.position_ms = self.config.position_ms;
    }

    /// Запускает сканирование всех папок библиотеки.
    pub fn scan_library(&mut self) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        let folders: Vec<PathBuf> = db
            .folders()
            .into_iter()
            .filter(|folder| !folder.excluded)
            .map(|folder| folder.path)
            .collect();
        if folders.is_empty() {
            return;
        }
        if self.scan_rx.is_some() {
            return;
        }
        {
            let mut progress = crate::sync::lock(&self.scan);
            *progress = ScanProgress::default();
        }
        let request = ScanRequest {
            db_path: db_path(),
            folders,
        };
        self.scan_rx = Some(crate::library::spawn_scan(request, self.scan.clone()));
        self.status = "сканирую библиотеку…".to_string();
    }

    pub fn add_folder(&mut self, path: PathBuf) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        db.add_folder(&path);
        log_line(&format!("папка добавлена: {}", path.display()));
        self.refresh_lists();
        self.scan_library();
    }

    pub fn folders(&self) -> Vec<crate::db::Folder> {
        self.folders_cache.clone()
    }

    /// Перечитывает папки и плейлисты из базы: вызывается после изменений, не каждый кадр.
    pub fn refresh_lists(&mut self) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        self.folders_cache = db.folders();
        self.playlists_cache = db
            .playlists()
            .into_iter()
            .map(|playlist| (playlist.id, playlist.name, playlist.track_count))
            .collect();
    }

    pub fn playlists_snapshot(&self) -> Vec<(i64, String, usize)> {
        self.playlists_cache.clone()
    }

    /// Открывает плейлист из файла .m3u/.m3u8 и заводит его в базе.
    pub fn import_playlist_file(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("плейлист", &["m3u", "m3u8"])
            .pick_file()
        else {
            return;
        };
        self.import_playlist(&path);
    }

    pub fn import_playlist(&mut self, path: &std::path::Path) {
        let Ok(text) = std::fs::read_to_string(path) else {
            self.status = "файл плейлиста не читается".to_string();
            return;
        };
        let base = path.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        let entries = crate::m3u::parse(&text, &base);
        if entries.is_empty() {
            self.status = "в плейлисте нет треков".to_string();
            return;
        }
        let name = path
            .file_stem()
            .map(|value| value.to_string_lossy().to_string())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "Импорт".to_string());
        let Some(db) = self.db.as_ref() else {
            return;
        };
        let playlist = db.create_playlist(&name);
        let mut added = 0usize;
        for file in &entries {
            let found = self
                .tracks
                .iter()
                .find(|track| crate::m3u::same_path(&track.path, file))
                .map(|track| track.id);
            if let Some(track_id) = found {
                db.add_to_playlist(playlist, track_id);
                added += 1;
            }
        }
        self.view = View::PlaylistDetail(playlist);
        self.refresh_lists();
        self.status = format!("импортировано {added} из {}", entries.len());
        log_line(&format!(
            "плейлист «{name}»: импортировано {added} из {}",
            entries.len()
        ));
    }

    /// Сохраняет плейлист в файл .m3u.
    pub fn export_playlist_file(&mut self, playlist_id: i64) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        let name = db
            .playlists()
            .into_iter()
            .find(|playlist| playlist.id == playlist_id)
            .map(|playlist| playlist.name)
            .unwrap_or_else(|| "Плейлист".to_string());
        let tracks: Vec<Track> = db
            .playlist_tracks(playlist_id)
            .into_iter()
            .filter_map(|id| self.track_index.get(&id).cloned())
            .collect();
        if tracks.is_empty() {
            self.status = "плейлист пуст — экспортировать нечего".to_string();
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("плейлист", &["m3u"])
            .set_file_name(format!("{name}.m3u"))
            .save_file()
        else {
            return;
        };
        let text = crate::m3u::build(
            tracks
                .iter()
                .map(|track| (track.artist.as_str(), track.title.as_str(), track.duration_ms, track.path.as_path())),
        );
        match std::fs::write(&path, text) {
            Ok(()) => {
                self.status = format!("плейлист сохранён: {}", path.display());
                log_line(&format!("плейлист «{name}»: сохранён в {}", path.display()));
            }
            Err(error) => self.status = format!("не записалось: {error}"),
        }
    }

    pub fn create_playlist(&mut self, name: &str) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        let id = db.create_playlist(name);
        self.view = View::PlaylistDetail(id);
        self.refresh_lists();
    }

    /// Настройки изменились — конфиг перезапишется при следующем сохранении.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Треки текущего раздела в порядке показа.
    /// Текущий ключ сортировки списка.
    pub fn sort_key(&self) -> crate::model::SortKey {
        crate::model::SortKey::from_id(&self.config.sort)
    }

    /// Перечитывает исполнителя и название из имён файлов там, где остался мусор
    /// (адреса сайтов, хэши, feat/prod). Теги в файлах не меняются.
    pub fn reparse_names(&mut self) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        let mut updated = 0usize;
        for track in self.tracks.clone() {
            let stem = track
                .path
                .file_stem()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default();
            // Сначала перечитываем теги: они точнее имени файла. Если тегов нет —
            // разбираем имя файла.
            if let Some(meta) = crate::library::read_meta(&track.path) {
                let title = if meta.title.trim().is_empty() {
                    track.title.clone()
                } else {
                    meta.title.clone()
                };
                let artist = if meta.artist.trim().is_empty() {
                    track.artist.clone()
                } else {
                    meta.artist.clone()
                };
                let album = meta.album.clone();
                if title != track.title || artist != track.artist || album != track.album {
                    if let Some(db) = self.db.as_ref() {
                        let _ = db.update_track_fields(track.id, &artist, &title, &album);
                    }
                    updated += 1;
                }
                continue;
            }
            let parts = crate::names::parse(&stem);
            if parts.title.trim().is_empty() {
                continue;
            }
            let artist = if parts.artist.trim().is_empty() {
                track.artist.clone()
            } else {
                parts.artist.clone()
            };
            // Без автоматического перевода в кириллицу: он портит английские имена.
            let title = parts.title.clone();
            if artist == track.artist && title == track.title {
                continue;
            }
            db.update_names(track.id, &artist, &title);
            updated += 1;
        }
        self.reload();
        self.status = format!("имена обновлены у {updated} треков");
        log_line(&format!("имена: перечитано {updated}"));
    }

    /// Чистит альбом и авторов у всей библиотеки по уже загруженным данным:
    /// убирает из альбома адреса сайтов и повторы названия трека.
    pub fn tidy_library_fields(&mut self) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        let mut changed = 0usize;
        for track in self.tracks.clone() {
            let mut meta = crate::library::TrackMeta {
                title: track.title.clone(),
                artist: track.artist.clone(),
                album: track.album.clone(),
                ..Default::default()
            };
            crate::library::tidy_fields(&mut meta);
            if meta.album != track.album || meta.artist != track.artist || meta.title != track.title
            {
                db.update_track_fields(track.id, &meta.artist, &meta.title, &meta.album);
                changed += 1;
            }
        }
        self.reload();
        self.status = format!("поля очищены у {changed} треков");
        log_line(&format!("метаданные: очищено {changed}"));
    }

    /// Переводит латинские названия треков в кириллицу по кнопке — только те,
    /// где это похоже на транслит («dinastija», «negorka»), а не английские слова.
    pub fn transliterate_titles(&mut self) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        let mut changed = 0usize;
        for track in self.tracks.clone() {
            if !crate::names::has_latin(&track.title)
                || !crate::names::should_transliterate(&track.title)
            {
                continue;
            }
            let cyrillic = crate::names::to_cyrillic(&track.title);
            if cyrillic != track.title {
                db.update_names(track.id, &track.artist, &cyrillic);
                changed += 1;
            }
        }
        self.reload();
        self.status = format!("названий переведено: {changed}");
        log_line(&format!("имена: переведено в кириллицу {changed}"));
    }

    pub fn set_sort(&mut self, key: crate::model::SortKey, descending: bool) {
        self.config.sort = key.id().to_string();
        self.config.sort_desc = descending;
        self.mark_dirty();
    }

    /// Сколько треков видно в текущем разделе — без клонирования всего списка.
    pub fn visible_count(&self) -> usize {
        let filter = self.search.to_lowercase();
        let matches = |track: &Track| {
            filter.is_empty()
                || track.title.to_lowercase().contains(&filter)
                || track.artist.to_lowercase().contains(&filter)
                || track.album.to_lowercase().contains(&filter)
        };
        match &self.view {
            View::Queue => self
                .queue
                .items
                .iter()
                .filter(|item| {
                    self.track_index
                        .get(&item.track_id)
                        .map(|track| matches(track))
                        .unwrap_or(false)
                })
                .count(),
            View::Songs => self.tracks.iter().filter(|track| matches(track)).count(),
            View::Favorites => self
                .tracks
                .iter()
                .filter(|track| track.favorite && matches(track))
                .count(),
            View::FolderDetail(id) => self
                .tracks
                .iter()
                .filter(|track| track.folder_id == *id && matches(track))
                .count(),
            View::AlbumDetail(key) => self
                .albums
                .iter()
                .find(|album| &album.key == key)
                .map(|album| {
                    album
                        .track_ids
                        .iter()
                        .filter_map(|id| self.track_index.get(id))
                        .filter(|track| matches(track))
                        .count()
                })
                .unwrap_or(0),
            View::ArtistDetail(name) => self
                .artists
                .iter()
                .find(|artist| &artist.name == name)
                .map(|artist| {
                    artist
                        .track_ids
                        .iter()
                        .filter_map(|id| self.track_index.get(id))
                        .filter(|track| matches(track))
                        .count()
                })
                .unwrap_or(0),
            View::PlaylistDetail(id) => self
                .db
                .as_ref()
                .map(|db| {
                    db.playlist_tracks(*id)
                        .into_iter()
                        .filter_map(|track_id| self.track_index.get(&track_id))
                        .filter(|track| matches(track))
                        .count()
                })
                .unwrap_or(0),
            View::Folders | View::Albums | View::Artists | View::Playlists | View::Settings => 0,
        }
    }

    pub fn visible_tracks(&self) -> Vec<Track> {
        let mut tracks = self.visible_tracks_unsorted();
        // Очередь живёт своим порядком, остальные списки сортируются как выбрано.
        if self.view != View::Queue {
            crate::model::sort_tracks(&mut tracks, self.sort_key(), self.config.sort_desc);
        }
        tracks
    }

    fn visible_tracks_unsorted(&self) -> Vec<Track> {
        let filter = self.search.to_lowercase();
        let matches = |track: &Track| {
            filter.is_empty()
                || track.title.to_lowercase().contains(&filter)
                || track.artist.to_lowercase().contains(&filter)
                || track.album.to_lowercase().contains(&filter)
        };
        match &self.view {
            View::Queue => self
                .queue
                .items
                .iter()
                .filter_map(|item| self.track_index.get(&item.track_id))
                .filter(|track| matches(track))
                .cloned()
                .collect(),
            View::Songs => self.tracks.iter().filter(|track| matches(track)).cloned().collect(),
            View::Favorites => self
                .tracks
                .iter()
                .filter(|track| track.favorite && matches(track))
                .cloned()
                .collect(),
            View::FolderDetail(id) => self
                .tracks
                .iter()
                .filter(|track| track.folder_id == *id && matches(track))
                .cloned()
                .collect(),
            View::AlbumDetail(key) => self
                .albums
                .iter()
                .find(|album| &album.key == key)
                .map(|album| {
                    album
                        .track_ids
                        .iter()
                        .filter_map(|id| self.track_index.get(id))
                        .filter(|track| matches(track))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default(),
            View::ArtistDetail(name) => self
                .artists
                .iter()
                .find(|artist| &artist.name == name)
                .map(|artist| {
                    artist
                        .track_ids
                        .iter()
                        .filter_map(|id| self.track_index.get(id))
                        .filter(|track| matches(track))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default(),
            View::PlaylistDetail(id) => self
                .db
                .as_ref()
                .map(|db| db.playlist_tracks(*id))
                .unwrap_or_default()
                .into_iter()
                .filter_map(|track_id| self.track_index.get(&track_id))
                .filter(|track| matches(track))
                .cloned()
                .collect(),
            View::Folders | View::Albums | View::Artists | View::Playlists | View::Settings => {
                Vec::new()
            }
        }
    }

    /// Сочетания из настроек: что не разобралось, заменяется значением по умолчанию.
    pub fn hotkey_bindings(&self) -> std::collections::BTreeMap<String, Chord> {
        let defaults = crate::keys::defaults();
        let mut bindings = std::collections::BTreeMap::new();
        for (action, fallback) in defaults {
            let text = self
                .config
                .settings
                .hotkeys_bg
                .get(&action)
                .cloned()
                .unwrap_or(fallback);
            if let Some(chord) = Chord::parse(&text) {
                bindings.insert(action, chord);
            }
        }
        bindings
    }

    pub fn start_key_watcher(&mut self) {
        self.key_watcher = Some(Watcher::start(self.hotkey_bindings()));
    }

    /// Сохраняет новое сочетание и перезапускает фоновый опрос.
    pub fn set_hotkey(&mut self, action: &str, text: &str) {
        let text = text.trim();
        if Chord::parse(text).is_none() {
            self.status = format!("не понимаю сочетание «{text}»");
            return;
        }
        self.config
            .settings
            .hotkeys_bg
            .insert(action.to_string(), text.to_string());
        self.mark_dirty();
        self.start_key_watcher();
    }

    fn run_key_action(&mut self, action: &str, ctx: &egui::Context) {
        match action {
            "play_pause" => self.toggle_pause(),
            "next" => self.next_track(),
            "prev" => self.prev_track(),
            "volume_up" => self.set_volume(self.volume + 0.05),
            "volume_down" => self.set_volume(self.volume - 0.05),
            "mute" => self.toggle_mute(),
            "shuffle" => self.toggle_shuffle(),
            "repeat" => self.cycle_repeat(),
            "show" => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            _ => {}
        }
        ctx.request_repaint();
    }

    /// Открывает окно входа в браузере и запоминает процесс, чтобы уметь его закрыть.
    pub fn open_login_window(&mut self, engine: &str) {
        let Some(browser) = crate::browser_login::preferred() else {
            self.status = "не нашёл ни одного браузера".to_string();
            return;
        };
        let url = if engine == "yandex" {
            crate::accounts::yandex_oauth_url()
        } else {
            crate::accounts::login_url(engine)
        };
        match crate::browser_login::open_with_debug(&browser, url, engine) {
            Ok(child) => {
                self.login_child = Some(child);
                self.status = format!("{}: войдите в окне браузера", browser.name);
                self.watch_login(engine);
            }
            Err(error) => self.status = error,
        }
    }

    /// Ждёт появления токена в профиле, пока пользователь входит в браузере.
    pub fn watch_login(&mut self, engine: &str) {
        let engine_name = engine.to_string();
        let browser = crate::browser_login::preferred()
            .map(|browser| browser.name.to_string())
            .unwrap_or_else(|| "Chrome".to_string());
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-login-watch".into())
            .spawn(move || {
                let result = (|| -> Result<String, String> {
                    let started = std::time::Instant::now();
                    while started.elapsed() < Duration::from_secs(300) {
                        if let Ok(value) = crate::cookies::read_engine_cookie_any(
                            &browser,
                            &engine_name,
                            crate::browser_login::DEBUG_PORT,
                        )
                        {
                            crate::cookies::save_token(&engine_name, &value)?;
                            return Ok(browser.clone());
                        }
                        std::thread::sleep(Duration::from_secs(2));
                    }
                    Err("токен не появился за 5 минут".to_string())
                })();
                let _ = sender.send(NetEvent::Connected(engine_name, result));
            })
            .ok();
    }

    /// Отдельный журнал действий: по нему видно, что именно нажали и что записали.
    /// Меняет скорость воспроизведения и сразу применяет её к звуку.
    pub fn set_playback_speed(&mut self, speed: f32) {
        self.config.playback_speed = speed.clamp(0.25, 4.0);
        self.mark_dirty();
        self.restart_throttled();
    }

    /// Активная вкладка поиска.
    pub fn found(&self) -> Option<&SearchResults> {
        self.search_tabs.get(self.search_active)
    }

    /// Вкладка, к которой относится событие сети.
    pub fn found_for(&mut self, track_id: i64) -> Option<&mut SearchResults> {
        self.search_tabs
            .iter_mut()
            .find(|search| search.track_id == track_id)
    }

    /// Закрывает вкладку поиска; последняя закрывает окно.
    pub fn close_search_tab(&mut self, index: usize) {
        if index >= self.search_tabs.len() {
            return;
        }
        self.search_tabs.remove(index);
        if self.search_tabs.is_empty() {
            self.search_active = 0;
            self.show_search = false;
        } else if self.search_active >= self.search_tabs.len() {
            self.search_active = self.search_tabs.len() - 1;
        }
    }

    /// Один раз перемешивает очередь: текущий трек остаётся на месте,
    /// остальные идут в случайном порядке.
    pub fn shuffle_queue_once(&mut self) {
        if self.queue.items.len() < 2 {
            self.status = "в очереди нечего перемешивать".to_string();
            return;
        }
        // Текущий трек ставим первым, остальные перемешиваем.
        let current = self
            .queue
            .cursor
            .filter(|index| *index < self.queue.items.len());
        let mut items = self.queue.items.clone();
        let mut head: Option<crate::model::QueueItem> = None;
        if let Some(index) = current {
            head = Some(items.remove(index));
        }
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        for index in (1..items.len()).rev() {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let target = (seed >> 33) as usize % (index + 1);
            items.swap(index, target);
        }
        if let Some(head) = head {
            items.insert(0, head);
            self.queue.cursor = Some(0);
        } else {
            self.queue.cursor = self.queue.cursor.filter(|index| *index < items.len());
        }
        self.queue.items = items;
        self.status = "очередь перемешана".to_string();
        self.mark_dirty();
    }

    /// Переносит трек на нужную позицию в очереди или плейлисте.
    pub fn move_track_to(&mut self, track_id: i64, target: usize) {
        match self.view {
            View::Queue => {
                let Some(from) = self
                    .queue
                    .items
                    .iter()
                    .position(|item| item.track_id == track_id)
                else {
                    return;
                };
                let target = target.min(self.queue.items.len().saturating_sub(1));
                if from == target {
                    return;
                }
                let item = self.queue.items.remove(from);
                self.queue.items.insert(target, item);
                if let Some(cursor) = self.queue.cursor {
                    if cursor == from {
                        self.queue.cursor = Some(target);
                    } else if from < cursor && target >= cursor {
                        self.queue.cursor = Some(cursor - 1);
                    } else if from > cursor && target <= cursor {
                        self.queue.cursor = Some(cursor + 1);
                    }
                }
                self.mark_dirty();
            }
            View::PlaylistDetail(playlist) => {
                if let Some(db) = self.db.as_ref() {
                    db.move_playlist_to(playlist, track_id, target);
                }
            }
            _ => {}
        }
    }

    /// Двигает трек в очереди на одну позицию.
    pub fn move_in_queue(&mut self, track_id: i64, delta: i64) {
        let Some(index) = self
            .queue
            .items
            .iter()
            .position(|item| item.track_id == track_id)
        else {
            return;
        };
        let target = index as i64 + delta;
        if target < 0 || target as usize >= self.queue.items.len() {
            return;
        }
        let target = target as usize;
        self.queue.items.swap(index, target);
        // Курсор едет за играющим треком, иначе перескочит на другой.
        match self.queue.cursor {
            Some(cursor) if cursor == index => self.queue.cursor = Some(target),
            Some(cursor) if cursor == target => self.queue.cursor = Some(index),
            _ => {}
        }
        self.mark_dirty();
    }

    /// Двигает трек внутри плейлиста на одну позицию.
    pub fn move_in_playlist(&mut self, playlist_id: i64, track_id: i64, delta: i64) {
        if let Some(db) = self.db.as_ref() {
            db.move_playlist_item(playlist_id, track_id, delta);
        }
    }

    /// Дописывает все треки очереди в конец плейлиста.
    pub fn add_queue_to_playlist(&mut self, playlist_id: i64) {
        if self.queue.items.is_empty() {
            self.status = "очередь пуста".to_string();
            return;
        }
        let count = self.queue.items.len();
        if let Some(db) = self.db.as_ref() {
            for item in self.queue.items.clone() {
                db.add_to_playlist(playlist_id, item.track_id);
            }
        }
        self.reload();
        self.status = format!("в плейлист добавлено треков: {count}");
    }

    /// Сохраняет очередь отдельным плейлистом.
    pub fn save_queue_as_playlist(&mut self, name: &str) {
        let name = name.trim().to_string();
        if name.is_empty() {
            self.playlist_rename = None;
            return;
        }
        if self.queue.items.is_empty() {
            self.status = "очередь пуста".to_string();
            return;
        }
        let count = self.queue.items.len();
        self.create_playlist(&name);
        if let Some(db) = self.db.as_ref() {
            if let Some(id) = db
                .playlists()
                .into_iter()
                .rev()
                .find(|playlist| playlist.name == name)
                .map(|playlist| playlist.id)
            {
                for item in self.queue.items.clone() {
                    db.add_to_playlist(id, item.track_id);
                }
            }
        }
        self.reload();
        self.status = format!("очередь сохранена в плейлист «{name}» ({count} треков)");
    }

    /// Прячет окно в трей по кнопке — то же, что крестик при включённой настройке.
    pub fn hide_to_tray(&mut self) {
        self.hide_requested = true;
    }

    pub fn action_log(&self, what: &str) {
        log_action(what);
    }

    /// Заранее готовит yt-dlp: иначе первая же кнопка YouTube ждёт загрузки.
    pub fn prefetch_ytdlp(&self) {
        if crate::net::ytdlp_path().exists() {
            return;
        }
        std::thread::Builder::new()
            .name("musicol-ytdlp".into())
            .spawn(|| {
                if crate::net::ensure_ytdlp().is_ok() {
                    log_line("yt-dlp готов к работе");
                }
            })
            .ok();
    }

    /// Закрывает окно входа: после удачного чтения токена оно больше не нужно.
    pub fn close_login_window(&mut self) {
        // Сначала просим браузер закрыть окно, потом добиваем процесс.
        crate::cookies::close_browser_via_devtools(crate::browser_login::DEBUG_PORT);
        if let Some(mut child) = self.login_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Вход в Яндекс.Музыку: открывает OAuth-ссылку и забирает токен из адреса.
    pub fn connect_yandex(&mut self) {
        let sender = self.net_sender.clone();
        self.status = "открываю браузер для входа в Яндекс.Музыку…".to_string();
        std::thread::Builder::new()
            .name("musicol-yandex-login".into())
            .spawn(move || {
                let result = (|| -> Result<String, String> {
                    let browser = crate::browser_login::preferred()
                        .ok_or_else(|| "не нашёл ни одного браузера".to_string())?;
                    let mut child = crate::browser_login::open_with_debug(
                        &browser,
                        crate::accounts::yandex_oauth_url(),
                        "yandex",
                    )?;
                    let token = crate::browser_login::capture_token(
                        crate::browser_login::DEBUG_PORT,
                        Duration::from_secs(180),
                    )
                    .ok_or_else(|| {
                        "токен не появился в адресной строке за 3 минуты".to_string()
                    })?;
                    let _ = child.kill();
                    crate::cookies::save_token("yandex", &token)?;
                    Ok(browser.name.to_string())
                })();
                let _ = sender.send(NetEvent::Connected("yandex".to_string(), result));
            })
            .ok();
    }

    /// Ищет текст играющего трека в фоне, если его ещё нет.
    /// Запускается при старте трека: до сети дело доходит только один раз на трек.
    pub fn ensure_lyrics(&mut self, track_id: i64) {
        if !self.config.settings.auto_lyrics
            || self.auto_lyrics_busy
            || self.lyrics_asked.contains(&track_id)
        {
            return;
        }
        let Some(track) = self.track_index.get(&track_id) else {
            return;
        };
        let has_lyrics = track
            .lyrics
            .as_deref()
            .map(|text| !text.trim().is_empty())
            .unwrap_or(false);
        if has_lyrics {
            return;
        }
        let query = crate::net::make_query(track);
        if query.title.trim().is_empty() && query.artist.trim().is_empty() {
            return;
        }
        self.lyrics_asked.insert(track_id);
        self.auto_lyrics_busy = true;
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-lyrics-auto".into())
            .spawn(move || {
                let found = crate::net::lyrics_options_for(&query);
                let best = crate::net::best_lyrics(&found);
                let _ = sender.send(NetEvent::AutoLyrics(track_id, best));
            })
            .ok();
    }

    /// Ищет обложку и текст для играющего трека.
    pub fn search_for_current(&mut self) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        let query = crate::net::make_query(&track);
        if crate::net::looks_like_noise(&query.title) && query.artist.is_empty() {
            self.status = "у трека нет названия — искать нечего".to_string();
            return;
        }
        self.meta_error = None;
        self.action_log(&format!(
            "поиск | трек «{} — {}» | запрос «{}»",
            query.artist, query.title, query.text()
        ));
        // Повторный поиск по тому же треку открывает уже существующую вкладку.
        self.show_search = true;
        if let Some(index) = self
            .search_tabs
            .iter()
            .position(|search| search.track_id == track.id)
        {
            self.search_active = index;
            return;
        }
        // Больше восьми вкладок не держим: закрываем самую старую.
        if self.search_tabs.len() >= 8 {
            self.search_tabs.remove(0);
        }
        self.search_tabs.push(SearchResults {
            track_id: track.id,
            ..SearchResults::default()
        });
        self.search_active = self.search_tabs.len() - 1;

        let sources = Sources::from_settings(&self.config.settings);
        let sender = self.net_sender.clone();
        let id = track.id;
        if sources.any() {
            let covers_query = query.clone();
            std::thread::Builder::new()
                .name("musicol-covers".into())
                .spawn(move || {
                    let found = crate::net::cover_options(&covers_query, sources, 8);
                    let _ = sender.send(NetEvent::Covers(id, found));
                })
                .ok();
        }

        let sender = self.net_sender.clone();
        let lyrics_query = crate::net::make_query(&track);
        std::thread::Builder::new()
            .name("musicol-lyrics".into())
            .spawn(move || {
                let found = crate::net::lyrics_options_for(&lyrics_query);
                let _ = sender.send(NetEvent::Lyrics(id, found));
            })
            .ok();

        let pending = self.spawn_track_sources(id, query, sources);
        if let Some(search) = self.search_tabs.get_mut(self.search_active) {
            search.pending = pending;
        }
    }

    /// Запускает площадки по одной: окно заполняется по мере ответов.
    /// Возвращает число запущенных потоков — по нему видно, все ли ответили.
    fn spawn_track_sources(
        &self,
        id: i64,
        query: crate::net::Query,
        sources: Sources,
    ) -> usize {
        let mut pending = 0;
        let mut spawn = |name: &'static str,
                         query: crate::net::Query,
                         work: Box<dyn Fn(&crate::net::Query) -> Vec<TrackCandidate> + Send>| {
            let sender = self.net_sender.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("musicol-tracks-{name}").into())
                .spawn(move || {
                    let found = work(&query);
                    let _ = sender.send(NetEvent::TracksFrom(id, found));
                })
                .is_ok();
            if spawned {
                pending += 1;
            }
        };
        if sources.deezer {
            spawn("deezer", query.clone(), Box::new(|q| crate::net::deezer_tracks(q, 10)));
        }
        if sources.itunes {
            spawn("itunes", query.clone(), Box::new(|q| crate::net::itunes_tracks(q, 10)));
        }
        if sources.musicbrainz {
            spawn(
                "musicbrainz",
                query.clone(),
                Box::new(|q| crate::net::musicbrainz_tracks(q, 10)),
            );
        }
        if let Some(token) = crate::cookies::load_token("yandex") {
            spawn(
                "yandex",
                query.clone(),
                Box::new(move |q| {
                    let text = format!("{} {}", q.artist, q.title);
                    let Ok(list) = crate::net::yandex_search_options(&text, &token, 10) else {
                        return Vec::new();
                    };
                    list.into_iter()
                        .map(|option| TrackCandidate {
                            source: "Яндекс".to_string(),
                            artist: option.uploader,
                            title: option.title,
                            album: String::new(),
                            year: String::new(),
                            duration_ms: (option.duration_s * 1000.0) as u64,
                            url: option.url,
                        })
                        .collect()
                }),
            );
        }
        // YouTube выручает там, где площадки молчат: канал, название и длина ролика.
        spawn(
            "youtube",
            query.clone(),
            Box::new(|q| crate::net::youtube_tracks(q, 15)),
        );
        // SoundCloud даёт редкие русские треки, если сеть до него доходит.
        spawn(
            "soundcloud",
            query,
            Box::new(|q| crate::net::soundcloud_tracks(q, 8)),
        );
        pending
    }

    /// Записывает в теги автора, название и альбом выбранного варианта.
    pub fn apply_metadata(&mut self, index: usize) {
        let Some(search) = self.search_tabs.get(self.search_active) else {
            return;
        };
        let Some(candidate) = search.tracks.get(index).cloned() else {
            return;
        };
        let Some(track) = self.track_index.get(&search.track_id).cloned() else {
            return;
        };
        let id = track.id;
        let file = track.path.clone();
        let cover_query = crate::net::Query::new(&candidate.artist, &candidate.title);
        let sources = Sources::from_settings(&self.config.settings);
        let mut edit = crate::tags::TagEdit {
            artist: Some(candidate.artist.clone()).filter(|value| !value.trim().is_empty()),
            title: Some(candidate.title.clone()).filter(|value| !value.trim().is_empty()),
            // Альбом пишем всегда: если у выбранного варианта его нет,
            // старый чужой альбом из файла убирается.
            album: Some(candidate.album.clone()),
            year: Some(candidate.year.clone()).filter(|value| value.len() == 4),
            ..Default::default()
        };
        self.status = format!("пишу теги из {}", candidate.source);
        log_line(&format!(
            "теги трека {id}: пишу «{}» — «{}»",
            candidate.artist, candidate.title
        ));
        self.pending_meta = Some((
            id,
            candidate.artist.clone(),
            candidate.title.clone(),
            candidate.album.clone(),
        ));
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-tags".into())
            .spawn(move || {
                // Обложка из того же поиска — пишется вместе с тегами.
                if sources.any() {
                    let covers = crate::net::cover_options(&cover_query, sources, 3);
                    if let Some(cover) = covers.first() {
                        if let Some(bytes) = crate::net::download_bytes(&cover.url) {
                            edit.cover = Some(bytes);
                        }
                    }
                }
                let result = crate::tags::write_tags(&file, &edit)
                    .map(|_| ())
                    .map_err(|error| error);
                let _ = sender.send(NetEvent::MetadataApplied(id, result));
            })
            .ok();
    }

    /// Ставит выбранную обложку рядом с файлом трека.
    pub fn apply_cover(&mut self, index: usize) {
        let Some(search) = self.search_tabs.get(self.search_active) else {
            return;
        };
        let Some(candidate) = search.covers.get(index).cloned() else {
            return;
        };
        let Some(track) = self.track_index.get(&search.track_id).cloned() else {
            return;
        };
        let sender = self.net_sender.clone();
        let id = track.id;
        self.status = "ставлю обложку…".to_string();
        std::thread::Builder::new()
            .name("musicol-cover-apply".into())
            .spawn(move || {
                let result = match crate::net::download_bytes(&candidate.url) {
                    Some(bytes) if !bytes.is_empty() => {
                        crate::tags::write_cover_file(&track.path, &bytes)
                            .map(|_| ())
                            .map_err(|error| error)
                    }
                    _ => Err("картинка не скачалась".to_string()),
                };
                let _ = sender.send(NetEvent::CoverApplied(id, result));
            })
            .ok();
    }

    /// Сохраняет выбранный текст песни в базе.
    pub fn apply_lyrics(&mut self, index: usize) {
        let Some(search) = self.search_tabs.get(self.search_active) else {
            return;
        };
        let Some(candidate) = search.lyrics.get(index).cloned() else {
            return;
        };
        let id = search.track_id;
        if let Some(db) = self.db.as_ref() {
            db.set_lyrics(id, &candidate.text);
        }
        if let Some(track) = self.track_index.get_mut(&id) {
            track.lyrics = Some(candidate.text);
        }
        if let Some(track) = self.tracks.iter_mut().find(|track| track.id == id) {
            track.lyrics = self.track_index.get(&id).and_then(|track| track.lyrics.clone());
        }
        self.status = format!("текст сохранён ({})", candidate.source);
        self.show_search = false;
    }

    /// Перекрашивает виджеты, когда меняется палитра в настройках.
    fn apply_visuals(&mut self, ctx: &egui::Context) {
        let palette = crate::theme::palette();
        let key = format!(
            "{}|{}|{}|{}|{}",
            palette.accent.to_array().iter().sum::<u8>(),
            palette.bg.to_array().iter().sum::<u8>(),
            palette.card.to_array().iter().sum::<u8>(),
            palette.text.to_array().iter().sum::<u8>(),
            palette.muted.to_array().iter().sum::<u8>(),
        );
        if self.visuals_key == key {
            return;
        }
        self.visuals_key = key;
        ctx.set_theme(egui::ThemePreference::Dark);
        ctx.set_visuals(crate::theme::design_visuals(&palette));
    }

    /// Пересобирает шкалу текста, когда меняется размер шрифта или масштаб.
    fn apply_text_scale(&mut self, ctx: &egui::Context) {
        let key = format!(
            "{:.3}:{:.3}",
            self.config.settings.text_scale,
            self.config.settings.zoom
        );
        if self.text_key == key {
            return;
        }
        self.text_key = key;
        crate::theme::apply_text_styles(ctx);
    }

    /// Ставит выбранный в настройках шрифт, если он сменился.
    fn apply_font(&mut self, ctx: &egui::Context) {
        // Пустое значение в старом конфиге значит «шрифт по умолчанию».
        let font = if self.config.settings.font.trim().is_empty() {
            crate::theme::DEFAULT_FONT.to_string()
        } else {
            self.config.settings.font.trim().to_string()
        };
        if self.font_applied == font {
            return;
        }
        crate::theme::install_fonts(ctx, &font);
        log_line(&format!("шрифт интерфейса: {font}"));
        self.font_applied = font;
    }

    /// Подгоняет окно под режим: мини-плеер узкий, обычный — прежнего размера.
    fn apply_mode(&mut self, ctx: &egui::Context) {
        let mini = self.config.mode == "Mini";
        // «Закрепить» в мини-плеере: окно поверх остальных.
        let want_top = mini && self.config.settings.mini_on_top;
        if self.on_top_applied != Some(want_top) {
            self.on_top_applied = Some(want_top);
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if want_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
        }
        if self.mode_applied == Some(mini) {
            return;
        }
        if mini {
            self.full_size = ctx.input(|input| input.viewport().inner_rect.map(|rect| rect.size()));
            // Размер мини-плеера фиксированный: тянуть за угол нельзя.
            ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                crate::mini::SIZE[0],
                crate::mini::SIZE[1],
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                crate::mini::SIZE[0],
                crate::mini::SIZE[1],
            )));
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(560.0, 400.0)));
            if let Some(size) = self.full_size.take() {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
        }
        self.mode_applied = Some(mini);
    }

    /// Создаёт связь с системой при первом кадре: нужен хэндл окна.
    fn ensure_system(&mut self, frame: &eframe::Frame) {
        if self.system.is_some() {
            return;
        }
        let hwnd = frame.winit_window().and_then(|window| {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            match window.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as *mut std::ffi::c_void),
                _ => None,
            }
        });
        let system = System::start(hwnd);
        log_line(&format!(
            "система: трей {}, медиа-клавиши {}",
            if system.tray_available() { "есть" } else { "нет" },
            if system.media_available() { "есть" } else { "нет" }
        ));
        self.system = Some(system);
    }

    fn poll_system(&mut self, ctx: &egui::Context) {
        let Some(system) = self.system.as_mut() else {
            return;
        };
        for event in system.poll() {
            match event {
                SysEvent::Show | SysEvent::Raise => {
                    self.hidden_to_tray = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                SysEvent::Quit => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                SysEvent::Toggle => self.toggle_pause(),
                SysEvent::Play => {
                    if !self.is_playing() {
                        self.toggle_pause();
                    }
                }
                SysEvent::Pause => {
                    if self.is_playing() {
                        self.toggle_pause();
                    }
                }
                SysEvent::Next => self.next_track(),
                SysEvent::Prev => self.prev_track(),
                SysEvent::Stop => {
                    if let Some(engine) = self.engine.as_mut() {
                        engine.pause();
                    }
                }
                SysEvent::SeekTo(ms) => self.seek(ms),
                SysEvent::SeekBy(delta) => {
                    let target = self.position_ms as i64 + delta;
                    self.seek(target.max(0) as u64);
                }
            }
            ctx.request_repaint();
        }
    }

    fn update_system(&mut self) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        let playing = self.is_playing();
        let position = self.position_ms;
        let duration = self.duration_ms;
        if let Some(system) = self.system.as_mut() {
            system.update(NowPlaying {
                track_id: track.id,
                title: &track.title,
                artist: track.artist_or_unknown(),
                album: track.album_or_unknown(),
                duration: Duration::from_millis(duration),
                position: Duration::from_millis(position),
                playing,
                cover: Some(track.path.as_path()),
            });
        }
    }

    /// Куда складывать скачанное: папка из настроек или «Музыка».
    pub fn download_dir(&self) -> PathBuf {
        if !self.config.download_dir.trim().is_empty() {
            return PathBuf::from(&self.config.download_dir);
        }
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .map(|home| home.join("Music").join("Musicol"))
            .unwrap_or_else(|| data_dir().join("downloads"))
    }

    /// Треки, которым есть что дооформить: нет автора или обложки.
    pub fn tracks_needing_repair(&self, limit: usize) -> Vec<crate::model::Track> {
        self.tracks
            .iter()
            .filter(|track| track.artist.trim().is_empty() || !track.has_art)
            .take(limit)
            .cloned()
            .collect()
    }

    /// Дооформляет треки без обложки и автора: ищет сведения на площадках и пишет в теги.
    pub fn start_repair(&mut self) {
        if self.repairing {
            return;
        }
        let needs = self.tracks_needing_repair(60);
        if needs.is_empty() {
            self.status = "всем трекам уже есть что показать".to_string();
            return;
        }
        self.repairing = true;
        self.repair_done = 0;
        self.repair_total = needs.len();
        self.status = format!("дооформляю треки: 0 из {}", needs.len());
        log_line(&format!("дооформление: треков {}", needs.len()));
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.repair_cancel = Some(cancel.clone());
        let sources = Sources::from_settings(&self.config.settings);
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-repair".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let total = needs.len();
                let mut done = 0usize;
                for track in needs.iter() {
                    if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                    let result = crate::net::repair_file(track, sources, Duration::from_secs(8));
                    if let Err(error) = &result {
                        log_line(&format!("дооформление «{}»: {error}", track.title));
                    }
                    done += 1;
                    let _ = sender.send(NetEvent::Repaired(done, total, result));
                    std::thread::sleep(Duration::from_millis(250));
                }
                let _ = sender.send(NetEvent::RepairFinished(done));
            })
            .ok();
    }

    /// Останавливает дооформление после текущего трека.
    pub fn stop_repair(&mut self) {
        if let Some(cancel) = self.repair_cancel.as_ref() {
            cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            self.status = "дооформление остановится после текущего трека".to_string();
        }
    }

    /// Ищет, в каких плейлистах аккаунта лежит играющий трек.
    pub fn find_in_playlists(&mut self) {
        let Some(track) = self.current_track().cloned() else {
            self.status = "включите трек — плейлисты ищутся по нему".to_string();
            return;
        };
        let Some(token) = crate::cookies::load_token("yandex") else {
            self.status = "для поиска по плейлистам войдите в Яндекс.Музыку".to_string();
            return;
        };
        let query = crate::net::make_query(&track);
        let id = track.id;
        self.playlist_matches.clear();
        self.playlist_matches_done = false;
        self.playlist_matches_for = Some(id);
        self.show_playlist_matches = true;
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-playlist-matches".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let found = crate::net::yandex_playlists_with(
                    &token,
                    &query.artist,
                    &query.title,
                    Duration::from_secs(40),
                );
                let _ = sender.send(NetEvent::PlaylistMatches(id, found));
            })
            .ok();
    }

    /// Ищет похожие треки: другие записи того же исполнителя на площадках
    /// и в аккаунте Яндекс.Музыки.
    pub fn search_similar(&mut self) {
        let Some(track) = self.current_track().cloned() else {
            self.status = "включите трек — похожие ищутся по нему".to_string();
            return;
        };
        let query = crate::net::make_query(&track);
        if query.artist.trim().is_empty() {
            self.status = "у трека нет исполнителя — похожие не ищутся".to_string();
            return;
        }
        let id = track.id;
        self.similar.clear();
        self.similar_done = false;
        self.similar_id = Some(id);
        self.show_similar = true;
        let sources = Sources::from_settings(&self.config.settings);
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-similar".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let found = crate::net::similar_options_for(&query, sources, crate::net::SEARCH_BUDGET);
                let _ = sender.send(NetEvent::Similar(id, found));
            })
            .ok();
    }

    /// Ищет варианты трека на выбранной площадке, ничего не скачивая.
    pub fn search_download_options(&mut self) {
        let query = self.download_target.trim().to_string();
        if query.is_empty() {
            self.download_status = "вставьте ссылку или название".to_string();
            return;
        }
        if self.download_searching || self.downloading {
            return;
        }
        self.download_searching = true;
        self.download_options.clear();
        self.download_status = "ищу варианты…".to_string();
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-download-search".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let found = crate::net::search_everything(&query, 6, Duration::from_secs(24));
                let _ = sender.send(NetEvent::DownloadOptions(found));
            })
            .ok();
    }

    /// Скачивает вариант из списка найденного.
    pub fn download_option(&mut self, index: usize) {
        let Some(option) = self.download_options.get(index).cloned() else {
            return;
        };
        self.download_target = option.url;
        self.start_download();
    }

    /// Читает чужой плейлист, чтобы выбрать из него треки.
    pub fn load_playlist(&mut self) {
        let url = self.playlist_url.trim().to_string();
        if url.is_empty() {
            self.playlist_status = "вставьте ссылку на плейлист".to_string();
            return;
        }
        if self.playlist_loading {
            return;
        }
        self.playlist_loading = true;
        self.playlist_options.clear();
        self.playlist_selected.clear();
        self.playlist_status = "читаю плейлист…".to_string();
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-playlist".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let found = crate::net::playlist_options(&url);
                let _ = sender.send(NetEvent::Playlist(found));
            })
            .ok();
    }

    /// Ставит в очередь выбранные треки плейлиста.
    pub fn download_selected(&mut self) {
        let picked: Vec<String> = self
            .playlist_options
            .iter()
            .zip(self.playlist_selected.iter())
            .filter(|(_, selected)| **selected)
            // С Яндекс.Музыки качать нечем: ищем тот же трек по названию.
            .map(|(option, _)| {
                if option.platform == crate::net::Platform::Yandex {
                    option.title.clone()
                } else {
                    option.url.clone()
                }
            })
            .collect();
        if picked.is_empty() {
            self.playlist_status = "отметьте треки, которые нужны".to_string();
            return;
        }
        // Если что-то уже качается — просто дописываем в конец очереди.
        let mut added = 0usize;
        for target in picked {
            if self
                .download_queue
                .iter()
                .any(|queued| queued.eq_ignore_ascii_case(&target))
                || self
                    .download_current
                    .as_deref()
                    .map(|current| current.eq_ignore_ascii_case(&target))
                    .unwrap_or(false)
            {
                continue;
            }
            self.download_queue.push_back(target);
            added += 1;
        }
        self.playlist_status = format!("в очередь добавлено треков: {added}");
        if self.downloading {
            self.download_status =
                format!("в очереди ещё {} треков", self.download_queue.len());
            return;
        }
        self.download_status = format!("в очереди треков: {}", self.download_queue.len());
        self.next_queued_download();
    }

    /// Берёт из очереди следующий трек; когда очередь пуста — обновляет библиотеку.
    fn next_queued_download(&mut self) {
        match self.download_queue.pop_front() {
            Some(url) => self.begin_download(url),
            None => {
                self.downloading = false;
                self.download_status = "очередь закончилась".to_string();
                self.scan_library();
            }
        }
    }

    fn begin_download(&mut self, target: String) {
        self.downloading = true;
        self.download_current = Some(target.clone());
        self.download_source = platform_of(&target);
        self.download_status = format!(
            "скачиваю…{}",
            if self.download_queue.is_empty() {
                String::new()
            } else {
                format!(" осталось {}", self.download_queue.len())
            }
        );
        let dir = self.download_dir();
        let tolerance = self.config.settings.duration_tolerance_s;
        let platform = Platform::from_index(self.download_platform);
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-download".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let result = crate::net::download_audio(&target, &dir, tolerance, platform);
                let _ = sender.send(NetEvent::Downloaded(result));
            })
            .ok();
    }

    /// Скачивает трек по ссылке или запросу и добавляет его в библиотеку.
    pub fn start_download(&mut self) {
        let target = self.download_target.trim().to_string();
        if target.is_empty() {
            self.download_status = "вставьте ссылку или название".to_string();
            return;
        }
        // Кнопка «Скачать» всегда ставит в очередь: если сейчас ничего не
        // качается — стартует сразу, иначе ждёт своей очереди.
        let same_current = self
            .download_current
            .as_deref()
            .map(|current| current.eq_ignore_ascii_case(&target))
            .unwrap_or(false);
        let in_queue = self
            .download_queue
            .iter()
            .any(|queued| queued.eq_ignore_ascii_case(&target));
        if same_current || in_queue {
            self.download_status = format!("уже в очереди: {target}");
            return;
        }
        self.download_queue.push_back(target.clone());
        self.download_target.clear();
        if self.downloading {
            self.download_status = format!(
                "в очереди: {target} (ждёт {})",
                self.download_queue.len()
            );
        } else {
            self.next_queued_download();
        }
    }

    fn poll_net(&mut self, ctx: &egui::Context) {
        let mut arrived = false;
        while let Ok(event) = self.net_receiver.try_recv() {
            arrived = true;
            match event {
                NetEvent::Covers(id, covers) => {
                    self.action_log(&format!("обложки | трек {id} | нашлось {}", covers.len()));
                    if let Some(search) = self.search_tabs.get_mut(self.search_active) {
                        if search.track_id == id {
                            search.covers = covers;
                            search.covers_done = true;
                        }
                    }
                }
                NetEvent::Lyrics(id, lyrics) => {
                    self.action_log(&format!("тексты | трек {id} | нашлось {}", lyrics.len()));
                    if let Some(search) = self.search_tabs.get_mut(self.search_active) {
                        if search.track_id == id {
                            search.lyrics = lyrics;
                            search.lyrics_done = true;
                        }
                    }
                }
                NetEvent::AutoLyrics(id, found) => {
                    self.auto_lyrics_busy = false;
                    let Some(candidate) = found else {
                        log_line(&format!("текст трека {id}: не нашёлся"));
                        continue;
                    };
                    let already = self
                        .track_index
                        .get(&id)
                        .and_then(|track| track.lyrics.clone())
                        .map(|text| !text.trim().is_empty())
                        .unwrap_or(false);
                    if already {
                        continue;
                    }
                    if let Some(db) = self.db.as_ref() {
                        db.set_lyrics(id, &candidate.text);
                    }
                    if let Some(track) = self.track_index.get_mut(&id) {
                        track.lyrics = Some(candidate.text.clone());
                    }
                    if let Some(track) = self.tracks.iter_mut().find(|track| track.id == id) {
                        track.lyrics = Some(candidate.text.clone());
                    }
                    log_line(&format!(
                        "текст трека {id}: {} из {}",
                        if candidate.synced { "синхронизированный" } else { "обычный" },
                        candidate.source
                    ));
                }
                NetEvent::TracksFrom(id, tracks) => {
                    if !tracks.is_empty() {
                        self.action_log(&format!(
                            "поиск | трек {id} | пришло вариантов {}",
                            tracks.len()
                        ));
                    }
                    let query = self.track_index.get(&id).map(crate::net::make_query);
                    let duration = self
                        .track_index
                        .get(&id)
                        .map(|track| track.duration_ms)
                        .unwrap_or(0);
                    let mut retry = None;
                    let mut done: Option<usize> = None;
                    if let Some(search) = self.search_tabs.get_mut(self.search_active) {
                        if search.track_id == id {
                            // Ролик с YouTube — это и есть картинка трека: добавляем
                            // его превью в обложки, иначе окно остаётся пустым.
                            let mut thumbs = Vec::new();
                            for candidate in tracks.iter() {
                                if !candidate.source.contains("YouTube") {
                                    continue;
                                }
                                // Мусорные ролики («Uncensored AI», «Chemical Recipe»)
                                // не должны попадать в обложки: нужно совпадение
                                // названия или та же длительность.
                                let same_title = query.as_ref().map_or(false, |query| {
                                    title_matches_query(&candidate.title, &query.title)
                                });
                                let same_length = duration > 0
                                    && candidate.duration_ms > 0
                                    && candidate.duration_ms.abs_diff(duration) <= 5_000;
                                if !same_title && !same_length {
                                    continue;
                                }
                                let Some(id) = candidate.url.rsplit('=').next() else {
                                    continue;
                                };
                                if id.is_empty() {
                                    continue;
                                }
                                thumbs.push(crate::net::CoverCandidate {
                                    source: "YouTube",
                                    url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
                                    title: candidate.title.clone(),
                                    artist: candidate.artist.clone(),
                                    album: candidate.album.clone(),
                                });
                            }
                            for thumb in thumbs {
                                if !search.covers.iter().any(|cover| cover.url == thumb.url) {
                                    search.covers.push(thumb);
                                }
                            }
                            if let Some(query) = query.as_ref() {
                                accept_candidates(&mut search.tracks, tracks, query, duration);
                            }
                            search.pending = search.pending.saturating_sub(1);
                            search.tracks_done = search.pending == 0;
                            // Порядок строк меняем только когда все ответили: иначе
                            // под курсором оказывался другой вариант и в теги уходило
                            // чужое название.
                            if search.tracks_done {
                                if let Some(query) = query.as_ref() {
                                    sort_candidates(&mut search.tracks, query, duration);
                                }
                                done = Some(search.tracks.len());
                            }
                            // Ничего не нашлось — пробуем другой запрос:
                            // сначала написание цифрами («5opka» вместо «Sopka»),
                            // потом только название, без исполнителя.
                            if search.tracks.is_empty() && search.pending == 0 {
                                if let Some(query) = query.as_ref() {
                                    match search.retry_stage {
                                        0 => {
                                            let artist =
                                                crate::net::digits_for_letters(&query.artist);
                                            if artist != query.artist {
                                                search.retry_stage = 1;
                                                retry = Some(crate::net::Query {
                                                    artist,
                                                    title: query.title.clone(),
                                                    duration_ms: query.duration_ms,
                                                });
                                            } else {
                                                search.retry_stage = 2;
                                                retry = Some(crate::net::Query {
                                                    artist: String::new(),
                                                    title: query.title.clone(),
                                                    duration_ms: query.duration_ms,
                                                });
                                            }
                                        }
                                        1 => {
                                            search.retry_stage = 2;
                                            retry = Some(crate::net::Query {
                                                artist: String::new(),
                                                title: query.title.clone(),
                                                duration_ms: query.duration_ms,
                                            });
                                        }
                                        // Дальше — другая азбука: «Нерпка» → «nerpka»,
                                        // «kruche chem vy» → «круче чем вы».
                                        2 => {
                                            let title = crate::names::to_latin(&query.title);
                                            if title != query.title {
                                                search.retry_stage = 3;
                                                retry = Some(crate::net::Query {
                                                    artist: crate::names::to_latin(&query.artist),
                                                    title,
                                                    duration_ms: query.duration_ms,
                                                });
                                            } else {
                                                search.retry_stage = 4;
                                                retry = Some(crate::net::Query {
                                                    artist: crate::names::to_cyrillic(&query.artist),
                                                    title: crate::names::to_cyrillic(&query.title),
                                                    duration_ms: query.duration_ms,
                                                });
                                            }
                                        }
                                        3 => {
                                            search.retry_stage = 4;
                                            retry = Some(crate::net::Query {
                                                artist: crate::names::to_cyrillic(&query.artist),
                                                title: crate::names::to_cyrillic(&query.title),
                                                duration_ms: query.duration_ms,
                                            });
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                    if let Some(left) = done {
                        self.action_log(&format!("поиск | итог: {left} вариантов в списке"));
                    }
                    if let Some(variant) = retry {
                        let sources = Sources::from_settings(&self.config.settings);
                        let pending = self.spawn_track_sources(id, variant, sources);
                        if let Some(search) = self.search_tabs.get_mut(self.search_active) {
                            search.pending = pending;
                            search.tracks_done = pending == 0;
                        }
                    }
                }
                NetEvent::Tracks(id, tracks) => {
                    if let Some(search) = self.search_tabs.get_mut(self.search_active) {
                        if search.track_id == id {
                            search.tracks = tracks;
                            search.tracks_done = true;
                        }
                    }
                }
                NetEvent::MetadataApplied(id, result) => match result {
                    Ok(()) => {
                        log_line(&format!("теги трека {id}: записаны"));
                        if let Some((track_id, artist, title, album)) = self.pending_meta.take() {
                            if track_id == id {
                                // Пишем и в базу сразу: сканирование может занять время
                                // и до него список показывал старые значения.
                                if let Some(db) = self.db.as_ref() {
                                    db.update_track_fields(id, &artist, &title, &album);
                                }
                                let path = self
                                    .track_index
                                    .get(&id)
                                    .map(|track| track.path_display())
                                    .unwrap_or_default();
                                self.action_log(&format!(
                                    "теги | трек {id} | файл {path} | стало: «{artist}» — «{title}», альбом «{album}» | результат: записано"
                                ));
                                if let Some(track) = self.track_index.get_mut(&id) {
                                    if !artist.trim().is_empty() {
                                        track.artist = artist;
                                    }
                                    if !title.trim().is_empty() {
                                        track.title = title;
                                    }
                                    if !album.trim().is_empty() {
                                        track.album = album;
                                    }
                                }
                                if let Some(existing) =
                                    self.tracks.iter_mut().find(|track| track.id == id)
                                {
                                    if let Some(fresh) = self.track_index.get(&id) {
                                        existing.artist = fresh.artist.clone();
                                        existing.title = fresh.title.clone();
                                        existing.album = fresh.album.clone();
                                    }
                                }
                            }
                        }
                        self.status = "теги обновлены — перечитываю библиотеку".to_string();
                        self.show_search = false;
                        self.scan_library();
                    }
                    Err(error) => {
                        log_line(&format!("теги трека {id}: {error}"));
                        self.status = format!("теги не записались: {error}");
                        self.action_log(&format!("теги | трек {id} | результат: ошибка {error}"));
                    }
                },
                NetEvent::Connected(engine, result) => match result {
                    Ok(browser) => {
                        self.close_login_window();
                        self.status = format!("{engine}: токен получен из {browser}");
                        log_line(&format!("вход: {engine} подключён через {browser}"));
                    }
                    Err(error) => {
                        self.status = format!("{engine}: {error}");
                        log_line(&format!("вход: {engine} не подключён: {error}"));
                    }
                },
                NetEvent::Repaired(done, total, result) => {
                    self.repair_done = done;
                    self.repair_total = total;
                    self.status = match &result {
                        Ok(what) => format!("дооформлено {done} из {total}: {what}"),
                        Err(_) => format!("дооформлено {done} из {total}"),
                    };
                }
                NetEvent::RepairFinished(done) => {
                    self.repairing = false;
                    self.repair_cancel = None;
                    self.repair_done = done;
                    self.status = format!("дооформление закончено: {done} треков");
                    self.scan_library();
                    log_line(&format!("дооформление: закончено, треков {done}"));
                }
                NetEvent::PlaylistMatches(id, playlists) => {
                    if self.playlist_matches_for == Some(id) {
                        self.playlist_matches = playlists;
                        self.playlist_matches_done = true;
                    }
                }
                NetEvent::Similar(id, tracks) => {
                    if self.similar_id == Some(id) {
                        self.similar = tracks;
                        self.similar_done = true;
                    }
                }
                NetEvent::DownloadOptions(report) => {
                    self.download_searching = false;
                    self.download_options = report.options;
                    let mut notes: Vec<&str> = Vec::new();
                    if report.soundcloud_failed {
                        notes.push("SoundCloud не ответил — проверьте сеть");
                    }
                    if report.yandex_missing {
                        notes.push("Яндекс.Музыка: войдите в аккаунт");
                    } else if report.yandex_failed {
                        notes.push("Яндекс.Музыка не ответила");
                    }
                    self.download_note = notes.join(", ");
                    self.download_status = if self.download_options.is_empty() {
                        "ничего не нашлось".to_string()
                    } else {
                        format!("нашлось вариантов: {}", self.download_options.len())
                    };
                }
                NetEvent::Downloaded(result) => match result {
                    Ok(path) => {
                        // Тот же трек уже может лежать в библиотеке.
                        if let Some(meta) = crate::library::read_meta(&path) {
                            let duration = meta.duration_ms;
                            let duplicate = self.tracks.iter().find(|track| {
                                track.path != path
                                    && crate::app::normalize_title(&track.title)
                                        == crate::app::normalize_title(&meta.title)
                                    && track.duration_ms.abs_diff(duration) <= 2_000
                            });
                            if let Some(track) = duplicate {
                                self.download_note = format!(
                                    "похоже, этот трек уже есть: {}",
                                    track.path_display()
                                );
                                log_line(&format!(
                                    "скачивание: {path:?} похож на {}",
                                    track.path.display()
                                ));
                            }
                        }
                        let name = path
                            .file_name()
                            .map(|value| value.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        self.download_status = format!("готово: {name}");
                        self.download_target.clear();
                        if let Some(target) = self.download_current.take() {
                            self.download_log.push((target, true));
                            if self.download_log.len() > 12 {
                                self.download_log.remove(0);
                            }
                        }
                        if !self.download_source.is_empty() {
                            if let Some(db) = self.db.as_ref() {
                                db.set_source(&path, &self.download_source);
                            }
                            self.track_sources
                                .insert(path.clone(), self.download_source.clone());
                        }
                        if let Some(parent) = path.parent() {
                            if self.db.as_ref().map(|db| db.add_folder(parent)) == Some(0) {
                                log_line("скачивание: папка не записалась в базу");
                            }
                        }
                        if self.download_queue.is_empty() {
                            self.downloading = false;
                            self.scan_library();
                        } else {
                            self.next_queued_download();
                        }
                    }
                    Err(error) => {
                        if let Some(target) = self.download_current.take() {
                            self.download_log.push((target, false));
                            if self.download_log.len() > 12 {
                                self.download_log.remove(0);
                            }
                        }
                        log_line(&format!("скачивание: {error}"));
                        let network = error.contains("10054")
                            || error.contains("Connection")
                            || error.contains("timed out")
                            || error.contains("Timeout");
                        self.download_status = if network {
                            // Частая причина: VPN включён только для Musicol, а качает yt-dlp.
                            format!("не вышло: {error} — если включён режим VPN «для отдельных программ», добавьте туда yt-dlp.exe из папки %LOCALAPPDATA%/Musicol")
                        } else {
                            format!("не вышло: {error}")
                        };
                        if self.download_queue.is_empty() {
                            self.downloading = false;
                        } else {
                            self.next_queued_download();
                        }
                    }
                },
                NetEvent::Playlist(options) => {
                    self.playlist_loading = false;
                    self.playlist_selected = vec![false; options.len()];
                    self.playlist_options = options;
                    self.playlist_status = if self.playlist_options.is_empty() {
                        "в плейлисте ничего не нашлось".to_string()
                    } else {
                        format!("треков в плейлисте: {}", self.playlist_options.len())
                    };
                }
                NetEvent::CoverApplied(id, result) => {
                    match result {
                        Ok(()) => {
                            self.art.invalidate(&crate::art::track_key(id));
                            if let Some(track) = self.track_index.get_mut(&id) {
                                track.has_art = true;
                                let path = track.path.clone();
                                if let Some(db) = self.db.as_ref() {
                                    db.set_has_art(id, true);
                                }
                                let _ = path;
                            }
                            self.status = "обложка поставлена".to_string();
                        }
                        Err(error) => {
                            self.status = format!("обложка не поставлена: {error}");
                        }
                    }
                }
            }
        }
        if arrived {
            ctx.request_repaint();
        }
    }

    /// Маленькое превью по адресу: грузится в фоне, пока показывается заглушка.
    pub fn thumbnail(&mut self, ctx: &egui::Context, url: &str) -> Option<egui::TextureId> {
        while let Ok((url, image)) = self.thumbs_rx.try_recv() {
            let texture = ctx.load_texture(
                format!("thumb-{url}"),
                image,
                egui::TextureOptions::LINEAR,
            );
            self.download_thumbs.insert(url, texture);
        }
        if let Some(texture) = self.download_thumbs.get(url) {
            return Some(texture.id());
        }
        // Держим не больше сотни превью: поиски идут один за другим.
        if self.download_thumbs.len() > 120 {
            self.download_thumbs.clear();
            self.thumbs_asked.clear();
        }
        if self.thumbs_asked.insert(url.to_string()) {
            let sender = self.thumbs_tx.clone();
            let address = url.to_string();
            std::thread::Builder::new()
                .name("musicol-thumb".into())
                .spawn(move || {
                    crate::app::mark_background_thread();
                    let Some(bytes) = crate::net::download_bytes(&address) else {
                        return;
                    };
                    let Ok(image) = image::load_from_memory(&bytes) else {
                        return;
                    };
                    let small = image.resize_to_fill(64, 64, image::imageops::FilterType::Triangle);
                    let rgba = small.to_rgba8();
                    let color = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    let _ = sender.send((address, color));
                })
                .ok();
        }
        None
    }

    /// Маленький предпросмотр волн для настроек: пересобирается только при смене параметров.
    pub fn waves_preview(
        &mut self,
        ctx: &egui::Context,
        size: [u32; 2],
        settings: &theme::Settings,
        palette: &theme::Palette,
    ) -> Option<egui::TextureId> {
        let key = format!(
            "{}x{}:{}:{}:{}:{}:{}:{}:{}",
            size[0],
            size[1],
            settings.waves_count,
            settings.waves_thickness,
            settings.waves_opacity,
            settings.waves_strength,
            settings.waves_smooth,
            settings.waves_color,
            settings.accent
        );
        if self.waves_preview_key != key {
            let style = crate::decor::WaveStyle {
                count: settings.waves_count,
                thickness: settings.waves_thickness,
                opacity: settings.waves_opacity,
                phase: 0.0,
                color: if settings.waves_color.trim().is_empty() {
                    None
                } else {
                    Some(crate::theme::parse_hex(&settings.waves_color))
                },
            };
            let image = crate::decor::waves_image(
                size[0],
                size[1],
                palette.accent,
                settings.waves_strength as f32 / 100.0,
                settings.waves_smooth as u32,
                &style,
            );
            self.waves_preview_texture = Some(ctx.load_texture(
                "settings-waves-preview",
                image,
                egui::TextureOptions::LINEAR,
            ));
            self.waves_preview_key = key;
        }
        self.waves_preview_texture.as_ref().map(|texture| texture.id())
    }

    /// Главный цвет обложки играющего трека; считается один раз на трек.
    pub fn cover_gradient_color(&mut self) -> Option<egui::Color32> {
        let Some(track) = self.current_track().cloned() else {
            return None;
        };
        if self.cover_color_track == Some(track.id) {
            return self.cover_color;
        }
        self.cover_color_track = Some(track.id);
        let started = Instant::now();
        self.cover_color = crate::library::read_cover_bytes(&track.path)
            .and_then(|bytes| crate::decor::dominant_color(&bytes));
        log_line(&format!(
            "градиент под обложку: {:?} за {} мс",
            self.cover_color.map(|color| color.to_array()),
            started.elapsed().as_millis()
        ));
        self.cover_color
    }

    /// Картинка предпросмотра градиента: пересобирается при смене настроек.
    pub fn gradient_preview(
        &mut self,
        ctx: &egui::Context,
        size: [u32; 2],
        stops: &[(egui::Color32, f32)],
        angle: f32,
        radial: bool,
        strength: f32,
    ) -> Option<egui::TextureId> {
        let key = format!(
            "{}x{}:{:.1}:{}:{:.2}:{:?}",
            size[0],
            size[1],
            angle,
            radial,
            strength,
            stops.iter().map(|(color, _)| color.to_array()).collect::<Vec<_>>()
        );
        if self.preview_key != key {
            let image = crate::decor::gradient_image(size[0], size[1], stops, angle, radial);
            self.preview_texture = Some(ctx.load_texture(
                "musicol-preview",
                image,
                egui::TextureOptions::LINEAR,
            ));
            self.preview_key = key;
        }
        self.preview_texture.as_ref().map(|texture| texture.id())
    }

    /// Текстура волн: пересобирается только при смене размера или настроек.
    pub fn waves_texture(
        &mut self,
        ctx: &egui::Context,
        size: [u32; 2],
        settings: &theme::Settings,
        palette: &theme::Palette,
    ) -> Option<egui::TextureId> {
        // При движении лент фаза меняется — картинка пересобирается 10 раз в секунду.
        let phase = if settings.waves_speed == 0 {
            0.0
        } else {
            let clock = ctx.input(|input| input.time) as f32;
            let ticks = (clock * 10.0) as i64;
            ticks as f32 * (settings.waves_speed as f32 / 100.0) * 0.05
        };
        let key = format!(
            "{}x{}:{}:{}:{}:{}:{}:{}:{}:{:.3}",
            size[0],
            size[1],
            settings.waves_strength,
            settings.waves_smooth,
            settings.waves_count,
            settings.waves_thickness,
            settings.waves_opacity,
            settings.waves_color,
            settings.accent,
            phase
        );
        if self.waves_key != key {
            let style = crate::decor::WaveStyle {
                count: settings.waves_count,
                thickness: settings.waves_thickness,
                opacity: settings.waves_opacity,
                phase,
                color: if settings.waves_color.trim().is_empty() {
                    None
                } else {
                    Some(crate::theme::parse_hex(&settings.waves_color))
                },
            };
            let image = crate::decor::waves_image(
                size[0],
                size[1],
                palette.accent,
                settings.waves_strength as f32 / 100.0,
                settings.waves_smooth as u32,
                &style,
            );
            if settings.waves_speed > 0 {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            self.waves_texture = Some(ctx.load_texture(
                "musicol-waves",
                image,
                egui::TextureOptions::LINEAR,
            ));
            self.waves_key = key;
        }
        self.waves_texture.as_ref().map(|texture| texture.id())
    }

    /// Текстура фоновой картинки: читается один раз на путь.
    pub fn background_texture(
        &mut self,
        ctx: &egui::Context,
        path: &str,
    ) -> Option<&egui::TextureHandle> {
        let blur = self.config.settings.background_blur.clamp(0.0, 60.0);
        let same = self.background_path.as_deref() == Some(path)
            && (self.background_blur - blur).abs() < 0.5;
        if !same {
            self.background_path = Some(path.to_string());
            self.background_blur = blur;
            self.background_texture = None;
            if let Ok(bytes) = std::fs::read(path) {
                if let Ok(image) = image::load_from_memory(&bytes) {
                    let rgba = crate::decor::background_image(&image, blur);
                    let color = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    self.background_texture = Some(ctx.load_texture(
                        "musicol-background",
                        color,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
        }
        self.background_texture.as_ref()
    }

    /// Сохраняет текущие полосы как пользовательский пресет.
    pub fn save_eq_preset(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let preset = crate::eq::StoredPreset {
            name: name.to_string(),
            bands: self.config.eq.bands,
        };
        self.config
            .settings
            .stored_presets
            .retain(|existing| existing.name != preset.name);
        self.config.settings.stored_presets.push(preset);
        self.mark_dirty();
        self.status = format!("пресет «{name}» сохранён");
    }

    /// Показывает файл трека в проводнике.
    pub fn show_in_explorer(&self, track_id: i64) {
        if let Some(track) = self.track_index.get(&track_id) {
            let path = track.path_display();
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{path}"))
                .spawn();
        }
    }

    /// Название пресета эквалайзера, сохранённого на трек, если он есть.
    pub fn track_eq_name(&self, track_id: i64) -> Option<String> {
        self.config
            .settings
            .track_eq
            .iter()
            .find(|preset| preset.track_id == track_id)
            .map(|preset| preset.name.clone())
    }

    /// Привязывает текущий пресет эквалайзера к треку.
    pub fn pin_eq_to_track(&mut self, track_id: i64, name: &str) {
        let bands = self.config.eq.bands;
        self.config
            .settings
            .track_eq
            .retain(|preset| preset.track_id != track_id);
        self.config.settings.track_eq.push(crate::eq::TrackEq {
            track_id,
            name: name.to_string(),
            bands,
        });
        self.mark_dirty();
        self.restart_current();
    }

    /// Группы дублей: по названию и исполнителю, с путями для показа.
    pub fn duplicate_groups(&self) -> Vec<Vec<(i64, String, String)>> {
        find_duplicates(&self.tracks)
            .into_iter()
            .map(|ids| {
                ids.into_iter()
                    .filter_map(|id| {
                        let track = self.track_index.get(&id)?;
                        Some((
                            id,
                            format!("{} — {}", track.artist_or_unknown(), track.title),
                            track.path_display(),
                        ))
                    })
                    .collect()
            })
            .collect()
    }

    /// Спрашивает удаление из окна дубликатов: кнопка включится через 3 секунды.
    pub fn ask_delete_from_duplicates(&mut self, track_id: i64) {
        if self.playing == Some(track_id) {
            self.dupes_note = "этот трек играет — переключите его и повторите".to_string();
            self.status = self.dupes_note.clone();
            return;
        }
        self.dupes_note = "нажмите «Удалить» ещё раз через пару секунд, чтобы подтвердить"
            .to_string();
        self.dupes_delete = Some((track_id, Instant::now()));
    }

    /// Подтверждает удаление из окна дубликатов, если пауза прошла.
    pub fn confirm_duplicates_delete(&mut self, track_id: i64) {
        self.dupes_delete = None;
        self.delete_track_file(track_id);
        // delete_track_file пишет причину в статус: показываем её и в окне.
        self.dupes_note = self.status.clone();
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.playing.and_then(|id| self.track_index.get(&id))
    }

    /// Перезапускает текущий трек с той же позиции: так применяются настройки,
    /// которые вшиты в источник звука (эквалайзер, ReplayGain).
    pub fn restart_current(&mut self) {
        if self.playing.is_some() {
            let position = self.position_ms;
            self.seek(position);
        }
    }

    pub fn set_eq_settings(&mut self, eq: crate::eq::EqSettings) {
        self.config.eq = eq;
        self.dirty = true;
        self.restart_throttled();
    }

    /// Перезапускает текущий трек, но не чаще пяти раз в секунду: эквалайзер и
    /// скорость слышны сразу, а файл не переоткрывается на каждый пиксель.
    pub fn restart_throttled(&mut self) {
        if self.last_restart.elapsed() < Duration::from_millis(180) {
            return;
        }
        self.last_restart = Instant::now();
        self.restart_current();
    }

    /// Запоминает текущие скорость и полосы эквалайзера за плейлистом.
    
    pub fn play_config(&self) -> PlaybackConfig {
        // Закрепление за плейлистом важнее общего, пресет за треком — важнее всего.
        let mut eq = self.config.eq.clone();
        let mut speed = self.config.playback_speed;
        if let Some((pinned_speed, pinned_eq)) = self.playlist_pin {
            speed = pinned_speed;
            if let Some(bands) = pinned_eq {
                eq.bands = bands;
            }
        }
        if let Some(id) = self.playing {
            if let Some(preset) = self
                .config
                .settings
                .track_eq
                .iter()
                .find(|preset| preset.track_id == id)
            {
                eq.bands = preset.bands;
            }
            if let Some((_, pinned)) = self
                .config
                .settings
                .track_speed
                .iter()
                .find(|(track, _)| *track == id)
            {
                speed = *pinned;
            }
        }
        PlaybackConfig {
            fade_ms: self.config.settings.fade_ms.min(5_000),
            eq,
            rg: self.config.rg_mode(),
            speed,
            rate: 1.0,
        }
    }

    /// Что закреплено за плейлистами, в которых лежит трек.
    fn resolve_playlist_pin(&self, track_id: i64) -> Option<(f32, Option<[f32; 10]>)> {
        let db = self.db.as_ref()?;
        let playlists: Vec<i64> = db
            .playlists()
            .into_iter()
            .map(|playlist| playlist.id)
            .filter(|id| db.playlist_tracks(*id).contains(&track_id))
            .collect();
        theme::playlist_pin(&self.config.settings, &playlists)
    }

    /// Сколько процентов у текущей загрузки; `None` — ничего не качается.
    pub fn download_percent(&self) -> Option<u8> {
        if !self.downloading {
            return None;
        }
        Some(crate::net::download_progress())
    }

    /// Готовность сканирования библиотеки.
    pub fn scan_percent(&self) -> Option<u8> {
        if self.scan_rx.is_none() {
            return None;
        }
        let progress = crate::sync::lock(&self.scan);
        if progress.found == 0 {
            return Some(0);
        }
        Some((progress.scanned * 100 / progress.found).min(100) as u8)
    }

    /// Готовность дооформления треков.
    pub fn repair_percent(&self) -> Option<u8> {
        if !self.repairing || self.repair_total == 0 {
            return None;
        }
        Some((self.repair_done * 100 / self.repair_total).min(100) as u8)
    }

    /// Спрашивает подтверждение перед удалением файла с диска.
    pub fn ask_delete(&mut self, track_id: i64) {
        if self.playing == Some(track_id) {
            self.status = "сначала переключите трек — файл играет".to_string();
            return;
        }
        self.pending_delete = Some(track_id);
        self.delete_armed_at = Instant::now();
    }

    /// Удаляет файл с диска и убирает трек из библиотеки.
    pub fn delete_track_file(&mut self, track_id: i64) {
        let Some(track) = self.track_index.get(&track_id).cloned() else {
            return;
        };
        let path = plain_path(&track.path);
        match std::fs::remove_file(&path) {
            Ok(()) => {
                log_line(&format!("удалён файл {}", path.display()));
                self.status = format!("удалён файл «{}»", track.title);
                if let Some(db) = self.db.as_ref() {
                    db.remove_track(track_id);
                }
                self.art.invalidate(&crate::art::track_key(track_id));
                self.reload();
                if self.view != View::Songs {
                    self.scan_library();
                }
            }
            Err(error) => {
                log_line(&format!("удаление {}: {error}", path.display()));
                self.status = format!("не удалось удалить: {error}");
            }
        }
    }

    pub fn open_eq_target(&mut self, target: EqTarget) {
        self.eq_target = Some(target);
        self.show_eq_target = true;
    }

    /// Эквалайзер, сохранённый за треком или плейлистом.
    pub fn eq_target_bands(&self, target: EqTarget) -> [f32; 10] {
        match target {
            EqTarget::Track(id) => self
                .config
                .settings
                .track_eq
                .iter()
                .find(|preset| preset.track_id == id)
                .map(|preset| preset.bands)
                .unwrap_or(self.config.eq.bands),
            EqTarget::Playlist(id) => self
                .config
                .settings
                .playlist_eq
                .iter()
                .find(|(playlist, _)| *playlist == id)
                .map(|(_, bands)| *bands)
                .unwrap_or(self.config.eq.bands),
        }
    }

    /// Скорость, сохранённая за треком или плейлистом.
    pub fn eq_target_speed(&self, target: EqTarget) -> f32 {
        match target {
            EqTarget::Track(id) => self
                .config
                .settings
                .track_speed
                .iter()
                .find(|(track, _)| *track == id)
                .map(|(_, speed)| *speed)
                .unwrap_or(self.config.playback_speed),
            EqTarget::Playlist(id) => self
                .config
                .settings
                .playlist_speed
                .iter()
                .find(|(playlist, _)| *playlist == id)
                .map(|(_, speed)| *speed)
                .unwrap_or(self.config.playback_speed),
        }
    }

    /// Сохраняет эквалайзер и скорость за треком или плейлистом.
    pub fn save_eq_target(&mut self, target: EqTarget, bands: [f32; 10], speed: f32) {
        let speed = speed.clamp(0.5, 2.0);
        match target {
            EqTarget::Track(id) => {
                self.config
                    .settings
                    .track_eq
                    .retain(|preset| preset.track_id != id);
                self.config.settings.track_eq.push(crate::eq::TrackEq {
                    track_id: id,
                    name: "Трек".to_string(),
                    bands,
                });
                self.config.settings.track_speed.retain(|(track, _)| *track != id);
                self.config.settings.track_speed.push((id, speed));
            }
            EqTarget::Playlist(id) => {
                self.config
                    .settings
                    .playlist_eq
                    .retain(|(playlist, _)| *playlist != id);
                self.config.settings.playlist_eq.push((id, bands));
                self.config
                    .settings
                    .playlist_speed
                    .retain(|(playlist, _)| *playlist != id);
                self.config.settings.playlist_speed.push((id, speed));
            }
        }
        self.playlist_pin = self.resolve_playlist_pin(self.playing.unwrap_or(0));
        self.mark_dirty();
        // Если этот трек сейчас играет — слышим настройки сразу.
        self.restart_throttled();
        self.status = "эквалайзер и скорость сохранены".to_string();
    }

    /// Убирает сохранённые за треком или плейлистом настройки.
    pub fn clear_eq_target(&mut self, target: EqTarget) {
        match target {
            EqTarget::Track(id) => {
                self.config
                    .settings
                    .track_eq
                    .retain(|preset| preset.track_id != id);
                self.config.settings.track_speed.retain(|(track, _)| *track != id);
            }
            EqTarget::Playlist(id) => {
                self.config
                    .settings
                    .playlist_eq
                    .retain(|(playlist, _)| *playlist != id);
                self.config
                    .settings
                    .playlist_speed
                    .retain(|(playlist, _)| *playlist != id);
            }
        }
        self.playlist_pin = self.resolve_playlist_pin(self.playing.unwrap_or(0));
        self.mark_dirty();
        self.restart_throttled();
        self.status = "настройки сняты".to_string();
    }

    /// Снимает закрепление скорости и эквалайзера с плейлиста.
    
    
    /// Играет трек и ставит на него очередь из переданного списка.
    pub fn play_track(&mut self, track_id: i64, list: &[i64]) {
        let items: Vec<QueueItem> = list
            .iter()
            .filter_map(|id| self.track_index.get(id))
            .map(QueueItem::from_track)
            .collect();
        let start = list.iter().position(|id| *id == track_id).unwrap_or(0);
        if items.is_empty() {
            if let Some(track) = self.track_index.get(&track_id) {
                self.queue.fill(vec![QueueItem::from_track(track)], Some(0));
            } else {
                return;
            }
        } else {
            let shuffle = self.queue.shuffle;
            self.queue.fill(items, Some(start));
            self.queue.set_shuffle(shuffle);
        }
        self.start_current(0);
    }

    /// Запускает трек, на котором стоит очередь.
    pub fn start_current(&mut self, start_ms: u64) {
        let Some(item) = self.queue.current().cloned() else {
            return;
        };
        if self.engine.is_none() {
            self.engine = Engine::start(self.config.settings.audio_buffer_ms.max(10));
            if let Some(engine) = self.engine.as_mut() {
                engine.set_volume(self.volume);
                engine.set_muted(self.muted);
            } else {
                self.engine_error = Some("звуковое устройство недоступно".to_string());
                log_line("аудио: устройство не открылось");
            }
        }
        // Закрепление плейлиста ищем до старта: его скорость нужна сразу.
        self.playlist_pin = self.resolve_playlist_pin(item.track_id);
        let config = self.play_config();
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        if engine.play(&item, start_ms, &config) {
            self.playing = Some(item.track_id);
            self.karaoke_line = None;
            self.ensure_lyrics(item.track_id);
            self.duration_ms = item.duration_ms;
            self.position_ms = start_ms;
            if let Some(db) = self.db.as_ref() {
                db.mark_played(item.track_id);
            }
            log_line(&format!(
                "старт трека {} «{}» с {} мс, скорость {}, режим {:?}",
                item.track_id, item.title, start_ms, config.speed, config.rg
            ));
        } else {
            self.status = format!("не удалось открыть «{}»", item.title);
            self.next_track();
        }
    }

    pub fn toggle_pause(&mut self) {
        let Some(engine) = self.engine.as_ref() else {
            self.start_current(0);
            return;
        };
        if engine.is_paused() {
            engine.resume();
        } else {
            engine.pause();
        }
    }

    pub fn is_playing(&self) -> bool {
        self.engine
            .as_ref()
            .map(|engine| !engine.is_paused() && engine.has_source())
            .unwrap_or(false)
    }

    pub fn next_track(&mut self) {
        match self.queue.advance(self.config.repeat) {
            Some(_) => self.start_current(0),
            None => {
                if self.config.settings.smart_queue && self.extend_queue() {
                    if self.queue.advance(self.config.repeat).is_some() {
                        self.start_current(0);
                        return;
                    }
                }
                if let Some(engine) = self.engine.as_mut() {
                    engine.pause();
                }
            }
        }
    }

    /// Дополняет очередь похожими треками из библиотеки; `true`, если что-то добавилось.
    fn extend_queue(&mut self) -> bool {
        let Some(current_id) = self.playing else {
            return false;
        };
        let Some(current) = self.track_index.get(&current_id).cloned() else {
            return false;
        };
        let taken: HashSet<i64> = self.queue.items.iter().map(|item| item.track_id).collect();
        let ids = crate::model::similar_tracks(&self.tracks, &current, &taken, 10);
        if ids.is_empty() {
            return false;
        }
        let items: Vec<QueueItem> = ids
            .iter()
            .filter_map(|id| self.track_index.get(id))
            .map(QueueItem::from_track)
            .collect();
        if items.is_empty() {
            return false;
        }
        let added = items.len();
        self.queue.append(items);
        self.status = format!("продолжаю похожими: {added}");
        log_line(&format!("очередь: добавлено похожих {added}"));
        true
    }

    pub fn prev_track(&mut self) {
        if self.position_ms > 3_000 {
            self.seek(0);
            return;
        }
        if self.queue.back().is_some() {
            self.start_current(0);
        }
    }

    pub fn seek(&mut self, position_ms: u64) {
        let position = position_ms.min(self.duration_ms.saturating_sub(1));
        self.position_ms = position;
        let Some(item) = self.queue.current().cloned() else {
            return;
        };
        let config = self.play_config();
        if let Some(engine) = self.engine.as_mut() {
            engine.play(&item, position, &config);
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.config.volume = self.volume;
        if !self.muted {
            self.config.muted_volume = self.volume;
        }
        if let Some(engine) = self.engine.as_mut() {
            engine.set_volume(self.volume);
        }
        self.dirty = true;
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.config.muted = self.muted;
        if let Some(engine) = self.engine.as_mut() {
            engine.set_muted(self.muted);
        }
        self.dirty = true;
    }

    pub fn toggle_favorite(&mut self, track_id: i64) {
        if let Some(track) = self.track_index.get_mut(&track_id) {
            track.favorite = !track.favorite;
            let favorite = track.favorite;
            if let Some(db) = self.db.as_ref() {
                db.set_favorite(track_id, favorite);
            }
            self.dirty = true;
        }
    }

    pub fn add_to_playlist(&mut self, track_id: i64, playlist_id: i64) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        db.add_to_playlist(playlist_id, track_id);
        let name = db
            .playlists()
            .into_iter()
            .find(|playlist| playlist.id == playlist_id)
            .map(|playlist| playlist.name)
            .unwrap_or_default();
        self.status = format!("добавлено в «{name}»");
        self.refresh_lists();
    }

    pub fn remove_from_playlist(&mut self, playlist_id: i64, track_id: i64) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        db.remove_from_playlist(playlist_id, track_id);
        self.status = "убрано из плейлиста".to_string();
        self.refresh_lists();
    }

    pub fn rename_playlist(&mut self, id: i64, name: &str) {
        if name.trim().is_empty() {
            return;
        }
        if let Some(db) = self.db.as_ref() {
            db.rename_playlist(id, name.trim());
        }
        self.refresh_lists();
        self.mark_dirty();
    }

    pub fn delete_playlist(&mut self, id: i64) {
        if let Some(db) = self.db.as_ref() {
            db.delete_playlist(id);
        }
        if self.view == View::PlaylistDetail(id) {
            self.view = View::Playlists;
        }
        self.refresh_lists();
    }

    /// Убирает папку из библиотеки. Сами файлы остаются на диске.
    pub fn remove_folder(&mut self, id: i64) {
        let Some(db) = self.db.as_ref() else {
            return;
        };
        db.remove_folder(id);
        log_line(&format!("папка убрана из библиотеки: {id}"));
        self.reload();
        if self.view == View::FolderDetail(id) {
            self.view = View::Folders;
        }
    }

    pub fn cycle_repeat(&mut self) {
        self.config.repeat = self.config.repeat.next();
        self.dirty = true;
    }

    pub fn toggle_shuffle(&mut self) {
        let shuffle = !self.queue.shuffle;
        self.queue.set_shuffle(shuffle);
        self.config.shuffle_mode = if shuffle { "Random" } else { "Off" }.to_string();
        self.dirty = true;
    }

    fn poll_scan(&mut self) {
        let Some(receiver) = self.scan_rx.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(result) => {
                self.scan_rx = None;
                self.reload();
                self.status = format!(
                    "библиотека: новых {}, обновлено {}, убрано {}",
                    result.added, result.updated, result.removed
                );
                // Первое сканирование после запуска: названия в базе могли
                // остаться от старой ошибки чтения — сверяем их с тегами.
                if !self.names_refreshed {
                    self.names_refreshed = true;
                    self.reparse_names();
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.scan_rx = None;
                self.reload();
            }
        }
    }

    /// Плавная смена трека за несколько секунд до конца, если она включена.
    fn maybe_crossfade(&mut self) {
        let fade_ms = self.config.settings.crossfade_ms;
        if fade_ms == 0 || self.duration_ms == 0 || !self.is_playing() {
            return;
        }
        if self.crossfade_until.is_some_and(|until| Instant::now() < until) {
            return;
        }
        let remaining = self.duration_ms.saturating_sub(self.position_ms);
        if remaining > fade_ms as u64 || remaining < 300 {
            return;
        }
        let Some(next) = self.queue.advance(self.config.repeat) else {
            return;
        };
        let _ = next;
        let Some(item) = self.queue.current().cloned() else {
            return;
        };
        if self.track_index.get(&item.track_id).is_none() {
            return;
        }
        self.playlist_pin = self.resolve_playlist_pin(item.track_id);
        let config = self.play_config();
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        if !engine.crossfade(&item, &config, fade_ms) {
            return;
        }
        self.crossfade_until = Some(Instant::now() + Duration::from_millis(fade_ms as u64));
        self.playing = Some(item.track_id);
        self.duration_ms = item.duration_ms;
        self.position_ms = 0;
        self.karaoke_line = None;
        if let Some(db) = self.db.as_ref() {
            db.mark_played(item.track_id);
        }
        log_line(&format!(
            "кроссфейд {} мс на «{}»",
            fade_ms, item.title
        ));
        self.ensure_lyrics(item.track_id);
    }

    fn poll_engine(&mut self) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let events = engine.poll();
        let has_source = engine.has_source();
        let position = engine.position_ms();

        let mut ended = false;
        let mut failure = None;
        for event in events {
            match event {
                AudioEvent::Ended { track_id } => {
                    if self.playing == Some(track_id) {
                        ended = true;
                    }
                }
                AudioEvent::Failed { track_id, message } => {
                    log_line(&format!("звук: трек {track_id} не играет: {message}"));
                    failure = Some(message);
                }
            }
        }
        if has_source {
            self.position_ms = position.min(self.duration_ms.max(1));
            // Ползунок рисуем плавно: догоняем настоящую позицию, но при
            // перемотке (рывок больше секунды) прыгаем сразу.
            let target = self.position_ms as f32;
            if (target - self.smooth_ms).abs() > 1000.0 || !self.is_playing() {
                self.smooth_ms = target;
            } else {
                self.smooth_ms += (target - self.smooth_ms) * 0.35;
            }
            self.maybe_crossfade();
        }
        if let Some(message) = failure {
            self.status = message;
        }
        if ended {
            self.next_track();
        }
    }

    
/// Удаляет приложение вместе с данными: настройки, база, кэш, автозапуск
    /// и сам exe. Вызывается только после подтверждения.
    pub fn wipe_everything(&mut self) {
        log_line("удаление приложения: стираю данные");
        let data = data_dir();
        let cache = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Musicol");
        let exe = std::env::current_exe().ok();
        let _ = crate::system::set_autostart(false);
        self.db = None;
        self.engine = None;
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&cache);
        if let Some(exe) = exe {
            // Файл занят запущенным процессом: удаляем его после выхода.
            let command = format!(
                "ping -n 3 127.0.0.1 >nul & del /f /q \"{}\"",
                exe.display()
            );
            let _ = std::process::Command::new("cmd")
                .args(["/c", &command])
                .spawn();
        }
        self.shutdown();
    }

    pub fn save_now(&mut self) {
        self.config.playing = self.is_playing();
        self.config.position_ms = self.position_ms;
        self.config.volume = self.volume;
        self.config.muted = self.muted;
        self.config.playback_speed = self.config.playback_speed.clamp(0.25, 4.0);
        self.config.queue = self.queue.items.iter().map(|item| item.track_id).collect();
        self.config.queue_cursor = self.queue.cursor;
        if let Err(error) = save_config(&self.config) {
            log_line(&format!("конфиг: не сохранён: {error}"));
        }
        self.dirty = false;
        self.saved_at = Instant::now();
    }

    fn flush_if_needed(&mut self) {
        if self.dirty && self.saved_at.elapsed() > Duration::from_secs(5) {
            self.save_now();
        }
    }

    pub fn shutdown(&mut self) {
        self.save_now();
        if let Some(engine) = self.engine.as_mut() {
            engine.stop();
        }
        log_line("выход");
    }
}

impl eframe::App for App {

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.ensure_system(frame);
        self.poll_system(ctx);
        if let Some(watcher) = self.key_watcher.as_ref() {
            // Пока курсор в поле ввода, глобальные сочетания не срабатывают:
            // иначе пробел в поиске запускал трек, а стрелки листали список.
            let typing = ctx.memory(|memory| memory.focused().is_some());
            for action in watcher.poll() {
                if typing {
                    continue;
                }
                self.run_key_action(&action, ctx);
            }
        }
        self.update_system();
        self.poll_scan();
        self.poll_engine();
        // Редактор сочетаний: следующее нажатие становится биндом.
        if let Some(action) = self.hotkey_capture.clone() {
            if let Some(chord) = captured_chord(ctx) {
                self.set_hotkey(&action, &chord);
                self.hotkey_capture = None;
                self.status = format!("{}: {chord}", crate::keys::action_label(&action));
            }
        }
        // Ctrl+F — к полю поиска, как в браузере.
        if ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::F)) {
            self.focus_search = true;
        }
        self.poll_net(ctx);
        self.flush_if_needed();
        self.art.poll(ctx);
        // Предел кадров из настроек: 0 — только по событиям, иначе ровный интервал.
        let limit = self.config.settings.fps_limit;
        let hidden = self.hidden_to_tray;
        let background = self.config.settings.bg_fps_limit.max(1) as u64;
        // Украшения анимируются по времени: без частого кадра они шли рывками.
        let (month, day) = crate::theme::today_month_day();
        let animated = !matches!(
            crate::decor::kind_for(&self.config.settings.decor, month, day),
            crate::decor::Kind::None
        );
        // Сеть и файлы работают в фоне: пока что-то идёт, кадры чаще,
        // в полном покое — раз в секунду, чтобы не жечь процессор зря.
        let busy = self.is_playing()
            || self.downloading
            || self.download_searching
            || self.playlist_loading
            || self.repairing
            || self.scan_rx.is_some()
            || self.auto_lyrics_busy
            || self.search_tabs.iter().any(|search| search.pending > 0);
        let every = if animated && !hidden {
            if limit == 0 {
                33
            } else {
                (1000 / limit as u64).min(33)
            }
        } else if limit == 0 {
            if busy {
                // Пока играет — 30 кадров, чтобы ползунок двигался ровно.
                33
            } else {
                1000
            }
        } else if hidden {
            1000 / background
        } else {
            1000 / limit as u64
        };
        // Тик нужен и на паузе: сеть, обложки и скачивание отвечают в чужих
        // потоках, а без запроса кадра окно выглядит замершим до первого клика.
        ctx.request_repaint_after(Duration::from_millis(every.max(4)));

        // Файлы, брошенные в окно, добавляются в библиотеку папкой.
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        for path in dropped {
            let folder = if path.is_dir() {
                Some(path)
            } else {
                path.parent().map(std::path::Path::to_path_buf)
            };
            if let Some(folder) = folder {
                log_line(&format!("в окно брошено: {}", folder.display()));
                self.add_folder(folder);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_visuals(&ctx);
        self.apply_text_scale(&ctx);
        self.apply_font(&ctx);
        self.apply_mode(&ctx);
        if std::mem::take(&mut self.hide_requested) {
            // Без значка в трее окно спрятать нельзя: вернуть его будет нечем.
            let tray = self
                .system
                .as_ref()
                .map(|system| system.tray_available())
                .unwrap_or(false);
            if tray {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.hidden_to_tray = true;
                log_line("окно свёрнуто в трей");
                self.save_now();
            } else {
                self.status =
                    "трей недоступен — окно осталось на экране".to_string();
                log_line("трей недоступен, сворачивание отменено");
            }
        }
        if ctx.input(|input| input.viewport().close_requested()) && self.config.settings.close_to_tray {
            // Крестик прячет окно в трей: так Musicol ведёт себя как плеер, а не как окно.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hidden_to_tray = true;
            self.save_now();
        }
        crate::ui::draw(self, ui);
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.save_now();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(system) = self.system.as_mut() {
            system.hide_tray();
        }
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64) -> QueueItem {
        QueueItem {
            track_id: id,
            title: format!("Трек {id}"),
            artist: "Кто-то".into(),
            duration_ms: 1000,
            path: PathBuf::from(format!("C:\\music\\{id}.mp3")),
            rg_track_gain: None,
            rg_track_peak: None,
            rg_album_gain: None,
            rg_album_peak: None,
        }
    }

    fn track(id: i64, title: &str, artist: &str) -> Track {
        Track {
            id,
            path: PathBuf::from(format!("C:\\music\\{id}.mp3")),
            folder_id: 1,
            title: title.into(),
            artist: artist.into(),
            album: "Альбом".into(),
            album_artist: String::new(),
            track_no: Some(1),
            disc_no: None,
            year: None,
            genre: String::new(),
            duration_ms: 1000,
            bitrate: Some(320),
            sample_rate: Some(44_100),
            channels: Some(2),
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
    fn duplicates_ignore_coauthors() {
        let mut first = track(1, "Ты че обиделась", "madk1d");
        first.duration_ms = 92_000;
        let mut second = track(2, "Ты че обиделась", "madk1d, тёмный принц");
        second.duration_ms = 90_000;
        let groups = find_duplicates(&[first, second]);
        assert_eq!(groups.len(), 1, "должна быть одна группа");
        assert_eq!(groups[0].len(), 2);
    }

    #[test]
    fn weak_matches_need_duration_or_exact_title() {
        let query = crate::net::Query::with_duration("sayko", "V potoke mode", 193_000);
        let candidate = |artist: &str, title: &str, seconds: u64| TrackCandidate {
            source: "YouTube".to_string(),
            artist: artist.to_string(),
            title: title.to_string(),
            album: String::new(),
            year: String::new(),
            duration_ms: seconds * 1000,
            url: String::new(),
        };
        let mut list = Vec::new();
        accept_candidates(
            &mut list,
            vec![
                // Ролик на 1:21 с чужим «v potoke» — не наш трек.
                candidate("aominee", "v potoke", 81),
                // Ролик на 1:23 с тем же названием — тоже нет.
                candidate("aominee", "v potoke mode", 83),
                // А этот длится как наш трек — подходит.
                candidate("sayko", "V potoke mode", 190),
            ],
            &query,
            193_000,
        );
        assert_eq!(list.len(), 1, "остался только трек с подходящей длиной");
        assert_eq!(list[0].artist, "sayko");
    }

    #[test]
    fn candidates_drop_foreign_and_merge_sources() {
        let candidate = |source: &str, artist: &str, title: &str, seconds: u64| TrackCandidate {
            source: source.to_string(),
            artist: artist.to_string(),
            title: title.to_string(),
            album: String::new(),
            year: String::new(),
            duration_ms: seconds * 1000,
            url: String::new(),
        };
        let query = crate::net::Query::new("Sopka", "Bugatti");
        let mut list = Vec::new();
        accept_candidates(
            &mut list,
            vec![
                candidate("iTunes", "Sopka", "Bugatti", 120),
                candidate("Deezer", "Sopka", "Bugatti", 121),
                candidate("MusicBrainz", "Чужой", "Совсем другая песня", 240),
                candidate("MusicBrainz", "Другой", "Bugatti", 119),
            ],
            &query,
            120_000,
        );
        assert_eq!(list.len(), 2, "чужой трек с другой длиной отброшен");
        assert_eq!(list[0].source, "iTunes, Deezer", "источники склеены");
        assert_eq!(list[1].artist, "Другой", "совпадение по названию и длине остаётся");
    }

    #[test]
    fn queue_walks_forward_and_stops() {
        let mut queue = Queue::default();
        queue.fill(vec![item(1), item(2), item(3)], Some(0));
        assert_eq!(queue.current().map(|item| item.track_id), Some(1));
        assert_eq!(queue.advance(RepeatMode::Off), Some(1));
        assert_eq!(queue.advance(RepeatMode::Off), Some(2));
        assert_eq!(queue.advance(RepeatMode::Off), None);
        assert_eq!(queue.current().map(|item| item.track_id), Some(3));
    }

    #[test]
    fn repeat_one_stays_on_track() {
        let mut queue = Queue::default();
        queue.fill(vec![item(1), item(2)], Some(0));
        assert_eq!(queue.advance(RepeatMode::One), Some(0));
        assert_eq!(queue.current().map(|item| item.track_id), Some(1));
    }

    #[test]
    fn repeat_all_returns_to_start() {
        let mut queue = Queue::default();
        queue.fill(vec![item(1), item(2)], Some(1));
        assert_eq!(queue.advance(RepeatMode::All), Some(0));
        assert_eq!(queue.current().map(|item| item.track_id), Some(1));
    }

    #[test]
    fn back_moves_to_previous_track() {
        let mut queue = Queue::default();
        queue.fill(vec![item(1), item(2), item(3)], Some(2));
        assert_eq!(queue.back(), Some(1));
        assert_eq!(queue.current().map(|item| item.track_id), Some(2));
        assert_eq!(queue.back(), Some(0));
        assert_eq!(queue.back(), Some(0));
    }

    #[test]
    fn shuffle_keeps_every_track_once() {
        let mut queue = Queue::default();
        queue.fill(vec![item(1), item(2), item(3), item(4), item(5)], Some(0));
        queue.set_shuffle(true);

        let mut order = queue.order.clone();
        order.sort_unstable();
        assert_eq!(order, vec![0, 1, 2, 3, 4], "шаффл потерял треки");

        // От текущего трека очередь должна пройти каждый из оставшихся ровно раз.
        let position = queue.order.iter().position(|value| *value == 0).unwrap();
        let mut seen = vec![queue.cursor.unwrap()];
        while let Some(index) = queue.advance(RepeatMode::Off) {
            seen.push(index);
            assert!(seen.len() <= 8, "очередь не заканчивается");
        }
        assert_eq!(seen.len(), 5 - position);
        let mut unique = seen.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), seen.len(), "треки повторяются: {seen:?}");
    }

    #[test]
    fn config_round_trips_through_json() {
        let mut config = Config::default();
        config.volume = 0.4;
        config.repeat = RepeatMode::All;
        config.queue = vec![3, 5];
        config.queue_cursor = Some(1);
        let text = serde_json::to_string(&config).expect("сериализация");
        let parsed: Config = serde_json::from_str(&text).expect("разбор");
        assert!((parsed.volume - 0.4).abs() < 1e-6);
        assert_eq!(parsed.repeat, RepeatMode::All);
        assert_eq!(parsed.queue, vec![3, 5]);
        assert_eq!(parsed.queue_cursor, Some(1));
    }

    #[test]
    fn old_config_without_new_keys_still_loads() {
        let text = r#"{"volume": 0.5, "muted": true, "repeat": "One", "sort": "Title"}"#;
        let config: Config = serde_json::from_str(text).expect("старый конфиг читается");
        assert!(config.muted);
        assert_eq!(config.repeat, RepeatMode::One);
        assert_eq!(config.settings.audio_buffer_ms, 80);
    }

    #[test]
    #[test]
    fn похожие_названия_и_дубликаты_с_опечаткой() {
        assert!(similar_titles("новый мерин", "но ый мерин"));
        assert!(similar_titles("пыль", "пы ль"));
        assert!(!similar_titles("пыль", "снег"));
        assert!(!similar_titles("да", "нет"));
    }

    #[test]
    fn normalize_title_ignores_noise_and_case() {
        assert_eq!(normalize_title("Пыль (Official Video)"), "пыль");
        assert_eq!(normalize_title("ПЫЛЬ!"), "пыль");
        assert_eq!(
            normalize_title("Пыль [Remastered 2011]"),
            normalize_title("Пыль - Remastered")
        );
    }

    #[test]
    fn duplicates_are_grouped() {
        let tracks = vec![
            track(1, "Пыль (Official Video)", "Кошка"),
            track(2, "Пыль", "кошка"),
            track(3, "Другое", "Кошка"),
        ];
        let groups = find_duplicates(&tracks);
        assert_eq!(groups, vec![vec![1, 2]]);
    }

    #[test]
    fn rg_mode_from_config_string() {
        let mut config = Config::default();
        config.rg = "Album".into();
        assert_eq!(config.rg_mode(), RgMode::Album);
        config.rg = "Track".into();
        assert_eq!(config.rg_mode(), RgMode::Track);
        config.rg = "Off".into();
        assert_eq!(config.rg_mode(), RgMode::Off);
    }
}

/// Сочетание, которое человек только что нажал: «ctrl+shift+k».
fn captured_chord(ctx: &egui::Context) -> Option<String> {
    let mut pressed: Option<String> = None;
    ctx.input(|input| {
        for event in &input.events {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            // Модификаторы сами по себе не считаем.
            if matches!(
                key,
                egui::Key::ControlLeft
                    | egui::Key::ControlRight
                    | egui::Key::ShiftLeft
                    | egui::Key::ShiftRight
                    | egui::Key::AltLeft
                    | egui::Key::AltRight
            ) {
                continue;
            }
            let mut parts: Vec<String> = Vec::new();
            if modifiers.ctrl || modifiers.command {
                parts.push("ctrl".to_string());
            }
            if modifiers.alt {
                parts.push("alt".to_string());
            }
            if modifiers.shift {
                parts.push("shift".to_string());
            }
            let name = match key {
                egui::Key::ArrowUp => "up".to_string(),
                egui::Key::ArrowDown => "down".to_string(),
                egui::Key::ArrowLeft => "left".to_string(),
                egui::Key::ArrowRight => "right".to_string(),
                egui::Key::Space => "space".to_string(),
                egui::Key::Enter => "return".to_string(),
                egui::Key::Escape => "escape".to_string(),
                other => format!("{other:?}").to_lowercase(),
            };
            parts.push(name);
            pressed = Some(parts.join("+"));
        }
    });
    pressed
}
