//! Сеть: типы, которыми обмениваются модули.

use super::*;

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
            artist: musicol_core::names::clean_text(artist),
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

/// Найденный текст песни.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricsCandidate {
    pub source: &'static str,
    pub text: String,
    pub synced: bool,
}

/// Плейлист аккаунта Яндекс.Музыки.
#[derive(Clone, Debug, PartialEq)]
pub struct YandexPlaylist {
    pub kind: String,
    pub title: String,
    pub count: usize,
}

/// Песня из поиска NetEase: там же есть длительность для сверки.
#[derive(Clone, Debug, PartialEq)]
pub struct NeteaseSong {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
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

    pub fn prefix(self) -> &'static str {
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
    /// Дата выхода `YYYY-MM-DD`, если площадка её отдала; иначе пусто.
    pub date: String,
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
            date: String::new(),
            duration_s,
            thumbnail: None,
        }
    }
}

/// Дата площадки (`2024-05-17`, `20240517`, `2024-05-17T00:00:00Z`) → `YYYY-MM-DD`.
/// Непонятное значение — пустая строка, без прочерков.
pub fn normalize_date(raw: &str) -> String {
    let digits: String = raw.chars().filter(|character| character.is_ascii_digit()).take(8).collect();
    if digits.len() != 8 {
        return String::new();
    }
    format!("{}-{}-{}", &digits[0..4], &digits[4..6], &digits[6..8])
}

/// Что известно о выбранном ролике на площадке.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub thumbnail: Option<String>,
}

/// Что нашлось для скачивания и кто не ответил.
pub struct DownloadSearch {
    pub options: Vec<DownloadOption>,
    /// Ошибка поиска через расширение, если оно не ответило.
    pub error: Option<String>,
    pub soundcloud_failed: bool,
    pub yandex_failed: bool,
    /// Аккаунт Яндекс.Музыки не подключён.
    pub yandex_missing: bool,
}
