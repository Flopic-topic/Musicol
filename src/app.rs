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
pub use musicol_core::paths::{
    apply_priority_once, art_dir, config_path, data_dir, db_path, log_action, log_line, log_path,
    mark_background_thread, now_text, rotate_log, write_crash_log,
};


/// Версия для журнала и настроек: в заголовке окна её не показываем.
/// Номер в привычной схеме проекта: line-сборка-ревизия.
pub const VERSION: &str = "0.1-0.3R1B";
/// Тот же номер в виде semver — его требует Cargo.
pub const VERSION_SEMVER: &str = env!("CARGO_PKG_VERSION");
pub const AUTHOR: &str = "Flopic_topic";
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
    /// Делать резервную копию базы раз в сутки.
    pub backup_daily: bool,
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
            backup_daily: true,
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

/// Разделяет «5opka, MellSher» или «madk1d, тёмный принц» на отдельных исполнителей.
fn split_artists(raw: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for part in raw.split(|c: char| matches!(c, ',' | ';' | '&' | '/')) {
        let cleaned = part.trim().trim_matches(|c: char| c == '.' || c.is_whitespace());
        let lower = cleaned.to_lowercase();
        if cleaned.is_empty() || lower == "неизвестный исполнитель" || lower == "unknown" {
            continue;
        }
        for piece in cleaned.split(" feat. ").flat_map(|p| p.split(" ft. ")).flat_map(|p| p.split(" x ")) {
            let piece = piece.trim();
            if !piece.is_empty() && !names.iter().any(|n| n.eq_ignore_ascii_case(piece)) {
                names.push(piece.to_string());
            }
        }
    }
    if names.is_empty() {
        names.push(raw.trim().to_string());
    }
    names
}

/// Поля редактора тегов: строки, чтобы пустые значения было легко различать.
#[derive(Clone, Debug)]
pub struct TagEditor {
    pub track_id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub year: String,
    pub genre: String,
}

/// Умный плейлист: список, который не хранит треки, а считает их по правилу.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmartList {
    /// Добавленные за последний месяц.
    Recent,
    /// Те, что слушали чаще всего.
    MostPlayed,
    /// Те, что не играли ни разу.
    Unplayed,
}

impl SmartList {
    pub fn all() -> [SmartList; 3] {
        [SmartList::Recent, SmartList::MostPlayed, SmartList::Unplayed]
    }

    pub fn title(self) -> &'static str {
        match self {
            SmartList::Recent => crate::i18n::t("smart.recent"),
            SmartList::MostPlayed => crate::i18n::t("smart.most_played"),
            SmartList::Unplayed => crate::i18n::t("smart.unplayed"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            SmartList::Recent => crate::i18n::t("smart.recent.hint"),
            SmartList::MostPlayed => crate::i18n::t("smart.most_played.hint"),
            SmartList::Unplayed => crate::i18n::t("smart.unplayed.hint"),
        }
    }
}

/// Треки для умного плейлиста: список собирается на месте, ничего не хранится.
pub fn smart_tracks(tracks: &[Track], rule: SmartList) -> Vec<Track> {
    let now = crate::model::now_secs();
    let month = 30 * 86_400;
    let mut list: Vec<Track> = match rule {
        SmartList::Recent => tracks
            .iter()
            .filter(|track| now.saturating_sub(track.added_at) <= month)
            .cloned()
            .collect(),
        SmartList::MostPlayed => tracks
            .iter()
            .filter(|track| track.play_count > 0)
            .cloned()
            .collect(),
        SmartList::Unplayed => tracks
            .iter()
            .filter(|track| track.play_count == 0)
            .cloned()
            .collect(),
    };
    match rule {
        SmartList::Recent => list.sort_by(|left, right| right.added_at.cmp(&left.added_at)),
        SmartList::MostPlayed => list.sort_by(|left, right| right.play_count.cmp(&left.play_count)),
        SmartList::Unplayed => list.sort_by(|left, right| right.added_at.cmp(&left.added_at)),
    }
    list.truncate(300);
    // Пусто за месяц — показываем хотя бы последние добавленные.
    if list.is_empty() && rule == SmartList::Recent {
        let mut all = tracks.to_vec();
        all.sort_by(|left, right| right.added_at.cmp(&left.added_at));
        all.truncate(50);
        return all;
    }
    list
}

/// Трек из чужого плейлиста: что искать и куда скачивать.
#[derive(Clone, Debug)]
pub struct TransferItem {
    pub label: String,
    /// Ссылка на ролик или поисковый запрос «исполнитель — название».
    pub target: String,
    pub selected: bool,
    /// Уже есть в библиотеке — такие не качаем.
    pub in_library: bool,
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
    /// Умный плейлист: считается по правилу, а не хранится в базе.
    Smart(SmartList),
    /// Пользовательское правило умного плейлиста (по имени из настроек).
    SmartRule(String),
    Playlists,
    PlaylistDetail(i64),
    Settings,
    Stats,
    /// Экран расширения с `capabilities = ["ui"]`.
    Plugin(String),
}

impl View {
    pub fn title(&self) -> String {
        match self {
            Self::Queue => crate::i18n::t("view.queue").into(),
            Self::Songs => crate::i18n::t("view.songs").into(),
            Self::Favorites => crate::i18n::t("view.favorites").into(),
            Self::Folders => crate::i18n::t("view.folders").into(),
            Self::FolderDetail(_) => crate::i18n::t("view.folder").into(),
            Self::Albums => crate::i18n::t("view.albums").into(),
            Self::AlbumDetail(key) => album_title(key),
            Self::Artists => crate::i18n::t("view.artists").into(),
            Self::ArtistDetail(name) => name.clone(),
            Self::Playlists => crate::i18n::t("view.playlists").into(),
            Self::Smart(rule) => rule.title().into(),
            Self::SmartRule(name) => name.clone(),
            Self::PlaylistDetail(_) => crate::i18n::t("view.playlist").into(),
            Self::Settings => crate::i18n::t("view.settings").into(),
            Self::Stats => crate::i18n::t("view.stats").into(),
            Self::Plugin(_) => crate::i18n::say("Расширение").into(),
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
    /// Следующий трек по правилам очереди, без сдвига курсора.
    pub fn peek_next(&self, repeat: RepeatMode) -> Option<usize> {
        let current = self.cursor?;
        if repeat == RepeatMode::One {
            return Some(current);
        }
        let position = self.order_position(current).unwrap_or(0);
        if position + 1 < self.order.len() {
            return Some(self.order[position + 1]);
        }
        if repeat == RepeatMode::All && !self.order.is_empty() {
            return Some(self.order[0]);
        }
        None
    }

    /// Элемент очереди по её собственному порядку.
    pub fn item_at(&self, index: usize) -> Option<&QueueItem> {
        self.items.get(index)
    }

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

/// Поднимает приоритет процесса: звук меньше спотыкается о фоновые задачи.
/// Опускает текущий поток до «ниже обычного»: фоновые задачи не мешают звуку.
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
/// Время для журнала: «2026-12-14 19:12:34».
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
    /// Разобранный чужой плейлист — для окна переноса.
    Transfer(Vec<crate::net::DownloadOption>),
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
    UpdateAvailable(Result<Option<String>, String>),
}

pub struct App {
    pub config: Config,
    pub volume: f32,
    pub muted: bool,
    pub view: View,
    /// История переходов как в браузере: назад и вперёд по открытым разделам.
    view_history: Vec<View>,
    view_history_pos: usize,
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
    /// Захват сочетания для глобальных клавиш (а не внутри окна).
    pub hotkey_capture_global: bool,
    global_rx: std::sync::mpsc::Receiver<String>,
    global_tx: std::sync::mpsc::Sender<String>,
    global_hotkeys: Option<crate::system::GlobalHotkeys>,
    /// Окно редактора умного плейлиста и черновик правила.
    pub show_smart_editor: bool,
    pub smart_draft: crate::smart::SmartRule,
    /// Редактор тегов текущего трека.
    pub tag_editor: Option<TagEditor>,
    /// Путь из командной строки (двойной клик по файлу) — открыть после старта.
    pending_open: Option<PathBuf>,
    /// Новая версия с GitHub, если нашлась при проверке.
    pub update_available: Option<String>,
    /// Идёт ли сейчас проверка обновлений и её текст для настроек.
    pub update_checking: bool,
    pub update_status: String,
    /// Экран установленного расширения.
    pub plugin_ui: Option<plugin_ui::PluginUi>,
    /// Ожидает подтверждения переключение портативного режима.
    pub portable_armed: bool,
    plugins_snapshot: Vec<(String, String)>,
    discord: Option<crate::discord::DiscordPresence>,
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
    /// Выход из меню трея: не перехватывать закрытие окна ради трея.
    quit_requested: bool,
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
    /// Перезапуск звука ждёт конца троттлинга (последнее движение ползунка не теряется).
    restart_pending: bool,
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
    /// Аватары исполнителей: имя → адрес картинки (None — не нашлось).
    artist_icons: HashMap<String, Option<String>>,
    artist_icon_asked: HashSet<String>,
    artist_icon_busy: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    artist_icon_tx: std::sync::mpsc::Sender<(String, Option<String>)>,
    artist_icon_rx: std::sync::mpsc::Receiver<(String, Option<String>)>,
    /// Текстуры аватаров: отдельно от превью поиска, чтобы не сбрасывались.
    artist_thumbs: HashMap<String, egui::TextureHandle>,
    artist_thumbs_asked: HashSet<String>,
    artist_thumbs_tx: std::sync::mpsc::Sender<(String, egui::ColorImage)>,
    artist_thumbs_rx: std::sync::mpsc::Receiver<(String, egui::ColorImage)>,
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
    /// Для какого трека уже отправлено прослушивание в ListenBrainz.
    scrobble_sent: Option<i64>,
    /// Когда начался текущий трек — время прослушивания для скробблера.
    scrobble_started_at: i64,
    /// Окно «Перенести плейлист»: ссылка или список, найденные треки, отметки.
    /// Открыт экран «О программе».
    pub about_open: bool,
    pub transfer_open: bool,
    pub transfer_input: String,
    pub transfer_items: Vec<TransferItem>,
    pub transfer_status: String,
    pub transfer_name: String,
    pub transfer_make_playlist: bool,
    /// Что именно качаем в переносе: пары «исполнитель», «название» для итогового плейлиста.
    pub transfer_pending: Vec<(String, String)>,
    pub transfer_planned: usize,
    /// Какая копия базы выбрана для восстановления (нужно подтверждение).
    pub restore_armed: Option<PathBuf>,
    /// Очередь подсчёта ReplayGain: что осталось измерить и сколько уже готово.
    pub gain_queue: Vec<Track>,
    pub gain_total: usize,
    pub gain_done: usize,
    /// Установленные расширения и состояние последней проверки.
    pub plugins: Vec<crate::plugins::Installed>,
    pub plugin_status: String,
    pub plugin_busy: bool,
    plugin_job: Option<std::sync::mpsc::Receiver<(String, Result<String, String>)>>,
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

mod playback;
pub mod plugin_ui;
mod plugins_ui;
mod queue;
mod search;

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut config = load_config();
        crate::i18n::set(crate::i18n::Lang::from_code(&config.settings.lang));
        crate::audio::set_big_buffer(config.settings.big_buffer);
        log_line(&format!(
            "listenbrainz: {}",
            if config.settings.listenbrainz_enabled {
                "скробблинг включён"
            } else {
                "скробблинг выключен"
            }
        ));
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
        let (artist_icon_tx, artist_icon_rx) = std::sync::mpsc::channel();
        let (artist_thumbs_tx, artist_thumbs_rx) = std::sync::mpsc::channel();
        let (global_tx, global_rx) = std::sync::mpsc::channel();
        let artist_icons = load_artist_icons();
        let (db, db_error) = match Db::open(&db_path()) {
            Ok(db) => {
                // Копия не чаще раза в сутки: в имени дата, старые чистятся.
                if db.daily_backup(config.backup_daily).is_some() {
                    log_line("база: сделана ежедневная копия");
                }
                (Some(db), None)
            }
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
            view_history: vec![View::Songs],
            view_history_pos: 0,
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
            hotkey_capture_global: false,
            global_rx,
            global_tx: global_tx.clone(),
            global_hotkeys: None,
            show_smart_editor: false,
            smart_draft: crate::smart::SmartRule::new(""),
            tag_editor: None,
            pending_open: open_target_from_args(),
            update_available: None,
            update_checking: false,
            update_status: String::new(),
            discord: None,
            plugin_ui: None,
            plugins_snapshot: Vec::new(),
            portable_armed: false,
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
            quit_requested: false,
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
            restart_pending: false,
            folders_cache: Vec::new(),
            playlists_cache: Vec::new(),
            track_sources: HashMap::new(),
            download_source: String::new(),
            download_thumbs: HashMap::new(),
            thumbs_asked: HashSet::new(),
            thumbs_tx,
            thumbs_rx,
            artist_icons,
            artist_icon_asked: HashSet::new(),
            artist_icon_busy: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            artist_icon_tx,
            artist_icon_rx,
            artist_thumbs: HashMap::new(),
            artist_thumbs_asked: HashSet::new(),
            artist_thumbs_tx,
            artist_thumbs_rx,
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
            scrobble_sent: None,
            scrobble_started_at: 0,
            about_open: false,
            transfer_open: false,
            transfer_input: String::new(),
            transfer_items: Vec::new(),
            transfer_status: String::new(),
            transfer_name: String::new(),
            transfer_make_playlist: true,
            transfer_pending: Vec::new(),
            transfer_planned: 0,
            restore_armed: None,
            gain_queue: Vec::new(),
            gain_total: 0,
            gain_done: 0,
            plugins: crate::plugins::installed(),
            plugin_status: String::new(),
            plugin_busy: false,
            plugin_job: None,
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
        app.start_global_hotkeys();
        app.prefetch_ytdlp();
        app.reload();
        app.repair_broken_text();
        app.restore_queue();
        app.scan_library();
        app.check_for_updates();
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
            let raw_name = track.artist_or_unknown().to_string();
            for name in split_artists(&raw_name) {
                let artist = artists.entry(name.clone()).or_insert_with(|| Artist {
                    name,
                    track_ids: Vec::new(),
                    album_count: 0,
                });
                if !artist.track_ids.contains(&track.id) {
                    artist.track_ids.push(track.id);
                }
            }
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
    /// Открывает `.cue`: очередь наполняется кусками одного файла-образа.
    pub fn open_cue_file(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("CUE", &["cue"])
            .pick_file()
        else {
            return;
        };
        match self.queue_cue(&path) {
            Some(count) => {
                self.status = format!("из .cue добавлено треков: {count}");
                self.view = View::Queue;
                self.start_current(0);
            }
            None => {
                self.status =
                    "не вышло: в .cue не нашёлся файл с музыкой, или его нет в библиотеке"
                        .to_string();
            }
        }
    }

    /// Разбирает `.cue` и заполняет очередь кусками файла.
    pub fn queue_cue(&mut self, path: &std::path::Path) -> Option<usize> {
        let sheet = crate::cue::parse_file(path)?;
        let track = self
            .tracks
            .iter()
            .find(|track| crate::m3u::same_path(&track.path, &sheet.audio))?
            .clone();
        let file_ms = track.duration_ms;
        let mut items = Vec::new();
        for (index, entry) in sheet.tracks.iter().enumerate() {
            let mut item = QueueItem::from_track(&track);
            item.title = entry.title.clone();
            if !entry.performer.trim().is_empty() {
                item.artist = entry.performer.clone();
            }
            item.start_ms = entry.start_ms;
            let length = sheet.length_ms(index, file_ms);
            item.end_ms = Some(entry.start_ms + length);
            item.duration_ms = length;
            items.push(item);
        }
        let count = items.len();
        self.queue.fill(items, Some(0));
        log_line(&format!(
            "cue: {} — {} треков из {}",
            sheet.album,
            count,
            sheet.audio.display()
        ));
        Some(count)
    }

    /// Ставит в очередь треки без ReplayGain: у скачанного его обычно нет.
    pub fn start_gain_scan(&mut self) {
        if !self.gain_queue.is_empty() {
            self.gain_queue.clear();
            self.gain_total = 0;
            self.gain_done = 0;
            self.status = "подсчёт громкости остановлен".to_string();
            return;
        }
        let pending: Vec<Track> = self
            .tracks
            .iter()
            .filter(|track| track.rg_track_gain.is_none())
            .cloned()
            .collect();
        if pending.is_empty() {
            self.status = "у всех треков ReplayGain уже есть".to_string();
            return;
        }
        self.gain_total = pending.len();
        self.gain_done = 0;
        self.gain_queue = pending;
        self.status = format!("считаю громкость: {} треков", self.gain_total);
        log_line(&format!("ReplayGain: в очередь {} треков", self.gain_total));
    }

    /// Обрабатывает несколько треков за кадр: тяжёлую работу не выносим в поток,
    /// потому что база и список живут в приложении.
    pub(crate) fn poll_gain(&mut self) {
        if self.gain_queue.is_empty() {
            return;
        }
        let started = std::time::Instant::now();
        while let Some(track) = self.gain_queue.first().cloned() {
            if started.elapsed() > std::time::Duration::from_millis(60) {
                break;
            }
            self.gain_queue.remove(0);
            match crate::gain::measure(&track.path) {
                Ok(measured) => {
                    let gain = measured.safe_gain_db();
                    if let Some(db) = self.db.as_ref() {
                        db.set_gain(track.id, gain, measured.peak);
                    }
                    if let Some(current) = self.track_index.get_mut(&track.id) {
                        current.rg_track_gain = Some(gain);
                        current.rg_track_peak = Some(measured.peak);
                    }
                    if let Some(current) = self.tracks.iter_mut().find(|item| item.id == track.id) {
                        current.rg_track_gain = Some(gain);
                        current.rg_track_peak = Some(measured.peak);
                    }
                }
                Err(error) => log_line(&format!("ReplayGain: {} — {error}", track.path.display())),
            }
            self.gain_done += 1;
        }
        if self.gain_queue.is_empty() {
            self.status = format!("громкость посчитана: {} треков", self.gain_done);
            log_line(&format!("ReplayGain: готово, {}", self.gain_done));
            self.gain_total = 0;
            self.gain_done = 0;
            self.refresh_lists();
        } else {
            self.status = format!(
                "считаю громкость: {} из {}",
                self.gain_done, self.gain_total
            );
        }
    }

    /// Экспорт всей библиотеки в один `.m3u` — способ забрать порядок и состав из приложения.
    pub fn export_library_file(&mut self) {
        if self.tracks.is_empty() {
            self.status = "библиотека пуста — экспортировать нечего".to_string();
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("плейлист", &["m3u"])
            .set_file_name("Musicol.m3u")
            .save_file()
        else {
            return;
        };
        let mut tracks = self.tracks.clone();
        crate::model::sort_tracks(&mut tracks, self.sort_key(), self.config.sort_desc);
        let text = crate::m3u::build(tracks.iter().map(|track| {
            (
                track.artist.as_str(),
                track.title.as_str(),
                track.duration_ms,
                track.path.as_path(),
            )
        }));
        match std::fs::write(&path, text) {
            Ok(()) => {
                self.status = format!("библиотека сохранена: {} треков в {}", tracks.len(), path.display());
                log_line(&format!("экспорт библиотеки: {} треков", tracks.len()));
            }
            Err(error) => self.status = format!("не сохранилось: {error}"),
        }
    }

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
            View::Smart(rule) => smart_tracks(&self.tracks, *rule).len(),
            View::SmartRule(name) => self
                .config
                .settings
                .smart_rules
                .iter()
                .find(|rule| &rule.name == name)
                .map(|rule| {
                    crate::smart::apply(&self.tracks, rule, crate::model::now_secs())
                        .iter()
                        .filter(|track| matches(track))
                        .count()
                })
                .unwrap_or(0),
            View::Folders | View::Albums | View::Artists | View::Playlists | View::Settings | View::Stats | View::Plugin(_) => 0,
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
            View::Smart(rule) => {
                let filter = self.search.to_lowercase();
                smart_tracks(&self.tracks, *rule)
                    .into_iter()
                    .filter(|track| {
                        filter.is_empty()
                            || track.title.to_lowercase().contains(&filter)
                            || track.artist.to_lowercase().contains(&filter)
                            || track.album.to_lowercase().contains(&filter)
                    })
                    .collect()
            }
            View::SmartRule(name) => self
                .config
                .settings
                .smart_rules
                .iter()
                .find(|rule| &rule.name == name)
                .map(|rule| {
                    crate::smart::apply(&self.tracks, rule, crate::model::now_secs())
                        .into_iter()
                        .filter(|track| matches(track))
                        .collect()
                })
                .unwrap_or_default(),
            View::Folders | View::Albums | View::Artists | View::Playlists | View::Settings | View::Stats | View::Plugin(_) => {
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

    /// Сбрасывает обычное сочетание: действие остаётся без клавиши.
    pub fn clear_hotkey(&mut self, action: &str) {
        self.config
            .settings
            .hotkeys_bg
            .insert(action.to_string(), String::new());
        self.mark_dirty();
        self.start_key_watcher();
    }

    /// Сбрасывает глобальное сочетание.
    pub fn clear_global_hotkey(&mut self, action: &str) {
        self.config.settings.hotkeys_global.remove(action);
        self.mark_dirty();
        self.start_global_hotkeys();
    }

    /// Сохраняет глобальное сочетание и перерегистрирует их все.
    pub fn set_global_hotkey(&mut self, action: &str, text: &str) {
        let text = text.trim();
        if Chord::parse(text).is_none() {
            self.status = format!("не понимаю сочетание «{text}»");
            return;
        }
        self.config
            .settings
            .hotkeys_global
            .insert(action.to_string(), text.to_string());
        self.mark_dirty();
        self.start_global_hotkeys();
    }

    /// Регистрирует глобальные сочетания в отдельном потоке.
    pub fn start_global_hotkeys(&mut self) {
        let mut entries: Vec<(String, u32, u32)> = Vec::new();
        for (action, text) in &self.config.settings.hotkeys_global {
            let Some(chord) = Chord::parse(text) else {
                continue;
            };
            if chord.key.starts_with("Mouse") {
                continue;
            }
            let Some(vk) = chord.vk() else {
                continue;
            };
            let mut modifiers = 0u32;
            if chord.alt {
                modifiers |= 1;
            }
            if chord.ctrl {
                modifiers |= 2;
            }
            if chord.shift {
                modifiers |= 4;
            }
            entries.push((action.clone(), modifiers, vk as u32));
        }
        self.global_hotkeys = None;
        if !entries.is_empty() {
            self.global_hotkeys = Some(crate::system::GlobalHotkeys::start(entries, self.global_tx.clone()));
        }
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
            "back" => self.go_back(),
            "forward" => self.go_forward(),
            "show" => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            _ => {}
        }
        ctx.request_repaint();
    }

    /// Прячет окно в трей по кнопке — то же, что крестик при включённой настройке.
    pub fn hide_to_tray(&mut self) {
        self.hide_requested = true;
    }

    /// Отдельный журнал действий: по нему видно, что именно нажали и что записали.
    pub fn action_log(&self, what: &str) {
        log_action(what);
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
                    self.save_now();
                    if let Some(system) = self.system.as_mut() {
                        system.hide_tray();
                    }
                    self.shutdown();
                    std::process::exit(0);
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

    /// Открывает файл из проводника: аудио — в очередь, `.m3u` — как плейлист.
    fn open_external_path(&mut self, path: PathBuf) {
        let ext = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_lowercase();
        if ext == "m3u" {
            if let Some(folder) = path.parent() {
                let _ = folder;
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                let base = path.parent().unwrap_or_else(|| std::path::Path::new(""));
                let entries = crate::m3u::parse(&text, base);
                let ids: Vec<i64> = entries
                    .into_iter()
                    .filter_map(|entry| {
                        self.tracks
                            .iter()
                            .find(|track| track.path == entry || track.path.file_name() == entry.file_name())
                            .map(|track| track.id)
                    })
                    .collect();
                if let Some(first) = ids.first().copied() {
                    self.view = View::Queue;
                    self.play_track(first, &ids);
                }
            }
            return;
        }
        if let Some(track) = self
            .tracks
            .iter()
            .find(|track| track.path == path)
            .map(|track| track.id)
        {
            self.view = View::Queue;
            self.play_track(track, &[track]);
        } else {
            self.status = crate::i18n::fill("файл не найден в библиотеке: {}", &[&path.display()]);
        }
    }

    /// Отправляет текущий трек в Discord Rich Presence, если это включено.
    fn update_discord(&mut self) {
        if !self.config.settings.discord_presence {
            return;
        }
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        let activity = crate::discord::Activity {
            title: track.title,
            artist: track.artist,
            playing: self.is_playing(),
            position_ms: self.position_ms,
            duration_ms: self.duration_ms,
        };
        let discord = self
            .discord
            .get_or_insert_with(crate::discord::DiscordPresence::start);
        discord.update(activity);
    }

    /// Спрашивает подтверждение перед сменой портативного режима.
    pub fn arm_portable_mode(&mut self) {
        self.portable_armed = true;
    }

    /// Включает/выключает портативный режим (данные рядом с exe, после перезапуска).
    pub fn apply_portable_mode(&mut self) {
        self.portable_armed = false;
        let enabled = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("portable.txt").exists()))
            .unwrap_or(false);
        match crate::paths::set_portable(!enabled) {
            Ok(dir) => {
                self.status = crate::i18n::fill(
                    "портативный режим: {}, после перезапуска данные будут в {}",
                    &[&if enabled { "выключен" } else { "включён" }, &dir.display()],
                )
            }
            Err(error) => self.status = crate::i18n::fill("не получилось: {}", &[&error]),
        }
    }

    /// Сохраняет настройки оформления и поведения в отдельный JSON-файл.
    pub fn export_settings_file(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_file_name("musicol-settings.json")
            .save_file()
        else {
            return;
        };
        let envelope = serde_json::json!({
            "musicol_settings": 1,
            "settings": self.config.settings,
        });
        match serde_json::to_string_pretty(&envelope)
            .map_err(|error| error.to_string())
            .and_then(|text| std::fs::write(&path, text).map_err(|error| error.to_string()))
        {
            Ok(_) => self.status = crate::i18n::fill("настройки сохранены: {}", &[&path.display()]),
            Err(error) => self.status = crate::i18n::fill("настройки не сохранились: {}", &[&error]),
        }
    }

    /// Загружает настройки из файла: понимает и конверт, и голый объект.
    pub fn import_settings_file(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            self.status = crate::i18n::say("файл не прочитался").to_string();
            return;
        };
        let parsed: Result<crate::theme::Settings, _> = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .map(|value| value.get("settings").cloned().unwrap_or(value))
            .ok_or_else(|| "empty".to_string())
            .and_then(|value| serde_json::from_value(value).map_err(|error| error.to_string()));
        match parsed {
            Ok(settings) => {
                crate::theme::apply(&settings);
                crate::i18n::set(crate::i18n::Lang::from_code(&settings.lang));
                self.config.settings = settings;
                self.mark_dirty();
                self.status = crate::i18n::say("настройки загружены").to_string();
            }
            Err(error) => {
                self.status = crate::i18n::fill("настройки не загрузились: {}", &[&error]);
            }
        }
    }

    /// Сдвиг таймкодов караоке для текущего трека, миллисекунды.
    pub fn lyrics_offset(&self) -> i64 {
        let Some(track) = self.current_track() else {
            return 0;
        };
        let key = track.path.to_string_lossy().to_string();
        self.config
            .settings
            .lyrics_offset_ms
            .get(&key)
            .copied()
            .unwrap_or(0)
    }

    /// Сдвигает текст относительно музыки: плюс — текст раньше, минус — позже.
    pub fn shift_lyrics(&mut self, delta_ms: i64) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        let key = track.path.to_string_lossy().to_string();
        let value = self
            .config
            .settings
            .lyrics_offset_ms
            .get(&key)
            .copied()
            .unwrap_or(0)
            + delta_ms;
        self.config.settings.lyrics_offset_ms.insert(key, value.clamp(-60_000, 60_000));
        self.mark_dirty();
    }

    /// Сохраняет текущий текст рядом с треком файлом `.lrc`.
    pub fn save_lyrics_lrc(&mut self) {
        let Some(track) = self.current_track().cloned() else {
            return;
        };
        let Some(text) = track.lyrics.clone() else {
            return;
        };
        let path = track.path.with_extension("lrc");
        match std::fs::write(&path, text) {
            Ok(_) => self.status = crate::i18n::fill("текст сохранён рядом: {}", &[&path.display()]),
            Err(error) => self.status = crate::i18n::fill("не сохранилось: {}", &[&error]),
        }
    }

    /// Обложка плейлиста: пока это обложка первого трека из списка.
    pub fn playlist_cover(&mut self, id: i64) -> Option<egui::TextureId> {
        let track_id = self
            .db
            .as_ref()?
            .playlist_tracks(id)
            .into_iter()
            .next()?;
        let path = self.track_index.get(&track_id)?.path.clone();
        let key = format!("t:{track_id}");
        self.art.ensure(&key, Some(&path));
        self.art.get(&key).map(|texture| texture.id())
    }

    /// Проверяет новую версию на GitHub в фоне при запуске.
    pub fn check_for_updates(&mut self) {
        if !self.config.settings.auto_update_check {
            return;
        }
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.update_status = crate::i18n::say("смотрю обновления…").to_string();
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-update-check".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let url = "https://api.github.com/repos/Flopic-topic/Musicol/releases/latest";
                let result = match crate::net::fetch_json(url) {
                    Some(json) => {
                        let latest = json
                            .get("tag_name")
                            .and_then(|value| value.as_str())
                            .map(|tag| tag.trim_start_matches('v').to_string());
                        let available = latest.filter(|tag| {
                            !tag.is_empty()
                                && !crate::app::VERSION.contains(tag.as_str())
                                && tag != crate::app::VERSION
                        });
                        Ok(available)
                    }
                    None => Err("не удалось проверить обновления".to_string()),
                };
                let _ = sender.send(NetEvent::UpdateAvailable(result));
            })
            .ok();
    }

    /// Запускает проверку версии по кнопке.
    pub fn check_updates_now(&mut self) {
        self.check_for_updates();
    }

    /// Запускает сканирование библиотеки, если оно уже идёт.
    pub fn scan_running(&self) -> bool {
        self.scan_rx.is_some()
    }

    /// Копирует файл трека в буфер обмена (вставить в чат как файл).
    pub fn share_track(&mut self, track_id: i64) {
        let Some(track) = self.track_index.get(&track_id).cloned() else {
            return;
        };
        match crate::system::copy_file_to_clipboard(&track.path) {
            Ok(()) => self.status = crate::i18n::say("файл скопирован в буфер обмена").to_string(),
            Err(error) => self.status = crate::i18n::fill("не скопировалось: {}", &[&error]),
        }
    }

    /// Статистика прослушиваний за последние `days` дней.
    pub fn stats(&self, days: i64) -> crate::db::Stats {
        self.db
            .as_ref()
            .map(|db| db.stats(days))
            .unwrap_or_default()
    }

    /// Открывает редактор тегов для играющего или выбранного трека.
    pub fn open_tag_editor(&mut self) {
        let Some(track) = self.current_track().cloned() else {
            self.status = crate::i18n::say("включите трек, чтобы менять теги").to_string();
            return;
        };
        self.tag_editor = Some(TagEditor {
            track_id: track.id,
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            album_artist: track.album_artist.clone(),
            year: track.year.map(|year| year.to_string()).unwrap_or_default(),
            genre: track.genre.clone(),
        });
    }

    /// Пишет теги в файл и обновляет запись в базе.
    pub fn save_tag_editor(&mut self) {
        let Some(editor) = self.tag_editor.clone() else {
            return;
        };
        let Some(track) = self.track_index.get(&editor.track_id).cloned() else {
            self.tag_editor = None;
            return;
        };
        let year = editor.year.trim().parse::<i32>().ok();
        let edit = crate::tags::TagEdit {
            title: Some(editor.title.trim().to_string()),
            artist: Some(editor.artist.trim().to_string()),
            album: Some(editor.album.trim().to_string()),
            album_artist: Some(editor.album_artist.trim().to_string()),
            year: Some(editor.year.trim().to_string()),
            genre: Some(editor.genre.trim().to_string()),
            ..Default::default()
        };
        match crate::tags::write_tags(&track.path, &edit) {
            Ok(_) => {
                if let Some(db) = self.db.as_ref() {
                    db.update_tag_fields(
                        editor.track_id,
                        editor.artist.trim(),
                        editor.title.trim(),
                        editor.album.trim(),
                        editor.album_artist.trim(),
                        year,
                        editor.genre.trim(),
                    );
                }
                self.reload();
                self.status = crate::i18n::say("теги записаны").to_string();
            }
            Err(error) => {
                self.status = crate::i18n::fill("теги не записались: {}", &[&error]);
            }
        }
        self.tag_editor = None;
    }

    /// Запоминает переход в новый раздел; возврат/вперёд двигают только указатель.
    fn track_view_history(&mut self) {
        if self.view_history.is_empty() {
            self.view_history.push(self.view.clone());
            self.view_history_pos = 0;
            return;
        }
        if self.view_history[self.view_history_pos] == self.view {
            return;
        }
        self.view_history.truncate(self.view_history_pos + 1);
        self.view_history.push(self.view.clone());
        if self.view_history.len() > 64 {
            let excess = self.view_history.len() - 64;
            self.view_history.drain(0..excess);
        }
        self.view_history_pos = self.view_history.len() - 1;
    }

    pub fn can_go_back(&self) -> bool {
        self.view_history_pos > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.view_history_pos + 1 < self.view_history.len()
    }

    pub fn go_back(&mut self) {
        if self.karaoke {
            self.karaoke = false;
            return;
        }
        if !self.can_go_back() {
            return;
        }
        self.view_history_pos -= 1;
        self.view = self.view_history[self.view_history_pos].clone();
    }

    pub fn go_forward(&mut self) {
        if !self.can_go_forward() {
            return;
        }
        self.view_history_pos += 1;
        self.view = self.view_history[self.view_history_pos].clone();
    }

    /// Круглая иконка исполнителя: адрес ищется в SoundCloud и Яндекс.Музыке в фоне
    /// (не больше трёх заданий сразу), сама картинка — через общий кеш превью.
    pub fn artist_icon(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureId> {
        while let Ok((url, image)) = self.artist_thumbs_rx.try_recv() {
            let texture = ctx.load_texture(
                format!("artist-{url}"),
                image,
                egui::TextureOptions::LINEAR,
            );
            self.artist_thumbs.insert(url, texture);
        }
        while let Ok((key, url)) = self.artist_icon_rx.try_recv() {
            self.artist_icon_busy
                .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            self.artist_icons.insert(key, url);
            save_artist_icons(&self.artist_icons);
        }
        if let Some(entry) = self.artist_icons.get(name).cloned() {
            let Some(url) = entry else {
                return None;
            };
            if let Some(texture) = self.artist_thumbs.get(&url) {
                return Some(texture.id());
            }
            if self.artist_thumbs_asked.insert(url.clone()) {
                let sender = self.artist_thumbs_tx.clone();
                let address = url.clone();
                let context = ctx.clone();
                let _ = std::thread::Builder::new()
                    .name("musicol-artist-thumb".into())
                    .spawn(move || {
                        crate::app::mark_background_thread();
                        let cache = artist_thumb_cache_path(&address);
                        let bytes = match std::fs::read(&cache) {
                            Ok(bytes) if !bytes.is_empty() => bytes,
                            _ => {
                                let Some(bytes) = crate::net::download_bytes(&address) else {
                                    return;
                                };
                                if let Some(parent) = cache.parent() {
                                    let _ = std::fs::create_dir_all(parent);
                                }
                                let _ = std::fs::write(&cache, &bytes);
                                bytes
                            }
                        };
                        let Ok(image) = image::load_from_memory(&bytes) else {
                            return;
                        };
                        let small =
                            image.resize_to_fill(96, 96, image::imageops::FilterType::Triangle);
                        let rgba = small.to_rgba8();
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            [rgba.width() as usize, rgba.height() as usize],
                            rgba.as_raw(),
                        );
                        let _ = sender.send((address, color));
                        context.request_repaint();
                    });
            }
            return None;
        }
        if !self.artist_icon_asked.insert(name.to_string()) {
            return None;
        }
        if self.artist_icon_busy.load(std::sync::atomic::Ordering::SeqCst) >= 3 {
            self.artist_icon_asked.remove(name);
            return None;
        }
        self.artist_icon_busy
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let sender = self.artist_icon_tx.clone();
        let name_owned = name.to_string();
        let context = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("musicol-artist-icon".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let url = crate::net::artist_icon_url(&name_owned);
                let _ = sender.send((name_owned, url));
                context.request_repaint();
            });
        if spawned.is_err() {
            self.artist_icon_asked.remove(name);
            self.artist_icon_busy
                .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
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

    /// Показывает файл трека в проводнике.
    pub fn show_in_explorer(&self, track_id: i64) {
        if let Some(track) = self.track_index.get(&track_id) {
            let path = track.path_display();
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{path}"))
                .spawn();
        }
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

    /// Ставит выбранную копию на место базы и перезапускает приложение.
    pub fn restore_backup_at(&mut self, path: PathBuf) {
        self.db = None;
        if let Some(engine) = self.engine.as_mut() {
            engine.stop();
        }
        self.engine = None;
        match crate::db::restore_backup(&path) {
            Ok(()) => {
                self.save_now();
                log_line(&format!("база восстановлена из {}", path.display()));
                self.restart_app();
            }
            Err(error) => {
                self.status = format!("копия не восстановилась: {error}");
                log_line(&format!("восстановление не удалось: {error}"));
            }
        }
    }

    /// Перезапуск приложения: отпускаем замок и запускаем новую копию.
    pub fn restart_app(&mut self) {
        if let Ok(exe) = std::env::current_exe() {
            let exe = Self::plain_path(&exe);
            crate::single::release();
            let mut command = std::process::Command::new(&exe);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const DETACHED_PROCESS: u32 = 0x0000_0008;
                command.creation_flags(DETACHED_PROCESS);
            }
            let _ = command.spawn();
            log_line("перезапуск приложения");
        }
        self.shutdown();
        std::process::exit(0);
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
        while let Ok(action) = self.global_rx.try_recv() {
            self.run_key_action(&action, ctx);
        }
        self.track_view_history();
        if let Some(path) = self.pending_open.take() {
            self.open_external_path(path);
        }
        self.ensure_system(frame);
        self.poll_system(ctx);
        if let Some(watcher) = self.key_watcher.as_ref() {
            // Пока курсор в поле ввода, глобальные сочетания не срабатывают:
            // иначе пробел в поиске запускал трек, а стрелки листали список.
            // В окне — только когда окно в фокусе и не спрятано в трей.
            let active = !self.hidden_to_tray
                && ctx.input(|input| input.viewport().focused.unwrap_or(false));
            let typing = ctx.memory(|memory| memory.focused().is_some());
            for action in watcher.poll() {
                if typing || !active {
                    continue;
                }
                self.run_key_action(&action, ctx);
            }
        }
        self.flush_restart_pending();
        self.update_system();
        self.update_discord();
        self.plugins_snapshot = self
            .plugins
            .iter()
            .map(|plugin| (plugin.manifest.id.clone(), plugin.manifest.name.clone()))
            .collect();
        self.update_plugin_ui();
        self.poll_plugins();
        self.poll_gain();
        self.poll_scan();
        self.poll_engine();
        // Редактор сочетаний: следующее нажатие становится биндом.
        if let Some(action) = self.hotkey_capture.clone() {
            if let Some(chord) = captured_chord(ctx) {
                if self.hotkey_capture_global {
                    self.set_global_hotkey(&action, &chord);
                } else {
                    self.set_hotkey(&action, &chord);
                }
                self.hotkey_capture = None;
                self.hotkey_capture_global = false;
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
        if ctx.input(|input| input.viewport().close_requested())
            && self.config.settings.close_to_tray
            && !self.quit_requested
        {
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
            start_ms: 0,
            end_ms: None,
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
    fn peek_next_does_not_move_the_cursor() {
        let mut queue = Queue::default();
        queue.fill(vec![item(1), item(2), item(3)], Some(0));
        assert_eq!(queue.peek_next(RepeatMode::All), Some(1));
        assert_eq!(
            queue.current().map(|entry| entry.track_id),
            Some(1),
            "курсор не должен сдвигаться"
        );
        assert_eq!(queue.peek_next(RepeatMode::One), Some(0));
        assert_eq!(queue.item_at(1).map(|entry| entry.track_id), Some(2));
    }

    #[test]
    fn peek_next_wraps_only_with_repeat_all() {
        let mut queue = Queue::default();
        queue.fill(vec![item(1), item(2)], Some(1));
        assert_eq!(queue.peek_next(RepeatMode::Off), None);
        assert_eq!(queue.peek_next(RepeatMode::All), Some(0));
    }

    #[test]
    fn smart_lists_choose_the_right_tracks() {
        let now = crate::model::now_secs();
        let mut old = track(1, "Старый", "А");
        old.added_at = now - 90 * 86_400;
        old.play_count = 5;
        let mut fresh = track(2, "Новый", "Б");
        fresh.added_at = now - 86_400;
        fresh.play_count = 0;
        let mut played = track(3, "Играный", "В");
        played.added_at = now - 200 * 86_400;
        played.play_count = 42;
        let list = [old, fresh, played];
        assert_eq!(smart_tracks(&list, SmartList::Recent).len(), 1);
        assert_eq!(smart_tracks(&list, SmartList::MostPlayed)[0].id, 3);
        assert_eq!(smart_tracks(&list, SmartList::Unplayed)[0].id, 2);
    }

    #[test]
    fn recent_falls_back_to_newest_when_month_is_empty() {
        let now = crate::model::now_secs();
        let mut first = track(1, "Первый", "А");
        first.added_at = now - 400 * 86_400;
        let mut second = track(2, "Второй", "Б");
        second.added_at = now - 90 * 86_400;
        let list = smart_tracks(&[first, second], SmartList::Recent);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, 2, "свежие сверху");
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

/// Первый путь из командной строки (не флаг), если файл существует.
fn open_target_from_args() -> Option<PathBuf> {
    std::env::args()
        .skip(1)
        .filter(|arg| !arg.starts_with('-'))
        .map(PathBuf::from)
        .find(|path| path.is_file())
}

fn artist_icons_path() -> PathBuf {
    data_dir().join("artist_icons.json")
}

fn artist_thumb_cache_path(url: &str) -> PathBuf {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in url.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    data_dir()
        .join("artist-icons")
        .join(format!("{hash:016x}.img"))
}

fn load_artist_icons() -> HashMap<String, Option<String>> {
    std::fs::read_to_string(artist_icons_path())
        .ok()
        .and_then(|text| serde_json::from_str::<HashMap<String, String>>(&text).ok())
        .map(|map| {
            map.into_iter()
                .map(|(key, value)| {
                    let value = value.trim().to_string();
                    (key, if value.is_empty() { None } else { Some(value) })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn save_artist_icons(icons: &HashMap<String, Option<String>>) {
    let saved: HashMap<String, String> = icons
        .iter()
        .map(|(key, value)| (key.clone(), value.clone().unwrap_or_default()))
        .collect();
    if let Ok(text) = serde_json::to_string_pretty(&saved) {
        let _ = std::fs::write(artist_icons_path(), text);
    }
}

/// Сочетание, которое человек только что нажал: «ctrl+shift+k».
fn captured_chord(ctx: &egui::Context) -> Option<String> {
    let mut pressed: Option<String> = None;
    let modifiers_text = |modifiers: &egui::Modifiers| {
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
        parts
    };
    ctx.input(|input| {
        for event in &input.events {
            match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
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
                    let mut parts = modifiers_text(modifiers);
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
                egui::Event::PointerButton {
                    button,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let mut parts = modifiers_text(modifiers);
                    let name = match button {
                        egui::PointerButton::Primary => "mouseleft",
                        egui::PointerButton::Secondary => "mouseright",
                        egui::PointerButton::Middle => "mousemiddle",
                        egui::PointerButton::Extra1 => "mouseback",
                        egui::PointerButton::Extra2 => "mouseforward",
                    };
                    parts.push(name.to_string());
                    pressed = Some(parts.join("+"));
                }
                _ => {}
            }
        }
    });
    pressed
}
