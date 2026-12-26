use std::path::PathBuf;

/// Одна запись о треке, как она лежит в базе и как её видит UI.
/// Часть полей пока только хранится: пригодится для панели сведений о треке.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct Track {
    pub id: i64,
    pub path: PathBuf,
    pub folder_id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<i32>,
    pub genre: String,
    pub duration_ms: u64,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub rg_track_gain: Option<f32>,
    pub rg_track_peak: Option<f32>,
    pub rg_album_gain: Option<f32>,
    pub rg_album_peak: Option<f32>,
    pub has_art: bool,
    pub play_count: u32,
    pub added_at: i64,
    pub favorite: bool,
    pub lyrics: Option<String>,
}

/// Похожие треки из библиотеки: сначала тот же альбом, потом тот же исполнитель,
/// уже стоящие в очереди не предлагаются.
pub fn similar_tracks(
    candidates: &[Track],
    current: &Track,
    taken: &std::collections::HashSet<i64>,
    limit: usize,
) -> Vec<i64> {
    if limit == 0 {
        return Vec::new();
    }
    let album = current.album_key();
    let artist = current.artist_or_unknown().to_lowercase();
    let mut scored: Vec<(u8, u32, i64)> = Vec::new();
    for track in candidates {
        if track.id == current.id || taken.contains(&track.id) {
            continue;
        }
        let rank = if track.album_key() == album {
            0
        } else if track.artist_or_unknown().to_lowercase() == artist {
            1
        } else {
            continue;
        };
        scored.push((rank, u32::MAX - track.play_count.min(u32::MAX - 1), track.id));
    }
    scored.sort();
    scored.into_iter().take(limit).map(|(_, _, id)| id).collect()
}

/// По чему сортируется список треков.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Artist,
    Title,
    Album,
    Year,
    Duration,
    PlayCount,
    Added,
}

impl SortKey {
    pub const ALL: [SortKey; 7] = [
        SortKey::Artist,
        SortKey::Title,
        SortKey::Album,
        SortKey::Year,
        SortKey::Duration,
        SortKey::PlayCount,
        SortKey::Added,
    ];

    /// Имя в конфиге: старые значения вроде `Album` читаются как раньше.
    pub fn id(self) -> &'static str {
        match self {
            SortKey::Artist => "Artist",
            SortKey::Title => "Title",
            SortKey::Album => "Album",
            SortKey::Year => "Year",
            SortKey::Duration => "Duration",
            SortKey::PlayCount => "PlayCount",
            SortKey::Added => "Added",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SortKey::Artist => "Исполнитель",
            SortKey::Title => "Название",
            SortKey::Album => "Альбом",
            SortKey::Year => "Год",
            SortKey::Duration => "Длительность",
            SortKey::PlayCount => "Прослушивания",
            SortKey::Added => "Добавлен",
        }
    }

    pub fn from_id(value: &str) -> Self {
        SortKey::ALL
            .into_iter()
            .find(|key| key.id().eq_ignore_ascii_case(value.trim()))
            .unwrap_or(SortKey::Album)
    }
}

/// Сортирует треки; при равенстве порядок решает название, чтобы список не прыгал.
pub fn sort_tracks(tracks: &mut [Track], key: SortKey, descending: bool) {
    tracks.sort_by(|left, right| {
        let primary = match key {
            SortKey::Artist => left
                .artist_or_unknown()
                .to_lowercase()
                .cmp(&right.artist_or_unknown().to_lowercase())
                .then(left.album_or_unknown().to_lowercase().cmp(&right.album_or_unknown().to_lowercase()))
                .then(left.track_no.unwrap_or(0).cmp(&right.track_no.unwrap_or(0))),
            SortKey::Title => left.title.to_lowercase().cmp(&right.title.to_lowercase()),
            SortKey::Album => left
                .album_or_unknown()
                .to_lowercase()
                .cmp(&right.album_or_unknown().to_lowercase())
                .then(left.track_no.unwrap_or(0).cmp(&right.track_no.unwrap_or(0))),
            SortKey::Year => left
                .year
                .unwrap_or(0)
                .cmp(&right.year.unwrap_or(0))
                .then(left.album_or_unknown().to_lowercase().cmp(&right.album_or_unknown().to_lowercase())),
            SortKey::Duration => left.duration_ms.cmp(&right.duration_ms),
            SortKey::PlayCount => left.play_count.cmp(&right.play_count),
            SortKey::Added => left.added_at.cmp(&right.added_at),
        };
        let primary = if descending { primary.reverse() } else { primary };
        primary.then(left.title.to_lowercase().cmp(&right.title.to_lowercase()))
    });
}

impl Track {
    pub fn artist_or_unknown(&self) -> &str {
        if self.artist.is_empty() {
            "Неизвестный исполнитель"
        } else {
            &self.artist
        }
    }

    pub fn album_artist_or_self(&self) -> &str {
        if !self.album_artist.is_empty() {
            &self.album_artist
        } else {
            self.artist_or_unknown()
        }
    }

    pub fn album_or_unknown(&self) -> &str {
        if self.album.is_empty() {
            "Без альбома"
        } else {
            &self.album
        }
    }

    /// Ключ группировки альбома: исполнитель альбома + название, без регистра.
    pub fn album_key(&self) -> String {
        format!(
            "{}\u{1}{}",
            self.album_artist_or_self().to_lowercase(),
            self.album_or_unknown().to_lowercase()
        )
    }

    pub fn path_display(&self) -> String {
        self.path.to_string_lossy().to_string()
    }

    pub fn duration_text(&self) -> String {
        format_duration(self.duration_ms)
    }
}

pub fn format_duration(ms: u64) -> String {
    let total = ms / 1000;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Пункт очереди воспроизведения: всё, что нужно движку и панели плеера.
#[derive(Clone, Debug)]
pub struct QueueItem {
    pub track_id: i64,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub path: PathBuf,
    pub rg_track_gain: Option<f32>,
    pub rg_track_peak: Option<f32>,
    pub rg_album_gain: Option<f32>,
    pub rg_album_peak: Option<f32>,
    /// Начало куска внутри файла: так играются треки из `.cue`.
    pub start_ms: u64,
    /// Конец куска внутри файла; `None` — до конца файла.
    pub end_ms: Option<u64>,
}

impl QueueItem {
    pub fn from_track(track: &Track) -> Self {
        Self {
            track_id: track.id,
            title: track.title.clone(),
            artist: track.artist_or_unknown().to_string(),
            duration_ms: track.duration_ms,
            path: track.path.clone(),
            rg_track_gain: track.rg_track_gain,
            rg_track_peak: track.rg_track_peak,
            rg_album_gain: track.rg_album_gain,
            rg_album_peak: track.rg_album_peak,
            start_ms: 0,
            end_ms: None,
        }
    }

    /// Куда играть: сколько миллисекунд от начала куска до его конца.
    pub fn segment_len(&self) -> Option<u64> {
        self.end_ms.map(|end| end.saturating_sub(self.start_ms))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

}

#[derive(Clone, Debug)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub track_count: usize,
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Одна общая папка Musicol во временном каталоге: тесты, логи, кэши.
pub fn temp_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("musicol")
}

/// Подпапка общей временной папки.
pub fn temp_sub(name: &str) -> std::path::PathBuf {
    temp_dir().join(name)
}

#[cfg(test)]
mod model_tests {
    use super::*;

    #[test]
    fn temp_dirs_are_inside_one_folder() {
        let base = temp_dir();
        assert!(base.to_string_lossy().to_lowercase().ends_with("musicol"));
        assert!(temp_sub("dl").starts_with(&base));
        assert!(temp_sub("tests/audio").starts_with(&base));
    }

    #[test]
    fn timestamps_are_reasonable() {
        let now = now_secs();
        assert!(now > 1_600_000_000, "{now}");
    }
}

#[cfg(test)]
mod sort_tests {
    use super::*;

    fn sample(title: &str, artist: &str, album: &str, plays: u32) -> Track {
        Track {
            id: plays as i64 + 1,
            path: std::path::PathBuf::from(format!("C:\\music\\{title}.mp3")),
            folder_id: 1,
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            album_artist: String::new(),
            track_no: None,
            disc_no: None,
            year: None,
            genre: String::new(),
            duration_ms: 1000,
            bitrate: None,
            sample_rate: None,
            channels: None,
            rg_track_gain: None,
            rg_track_peak: None,
            rg_album_gain: None,
            rg_album_peak: None,
            has_art: false,
            play_count: plays,
            added_at: 0,
            favorite: false,
            lyrics: None,
        }
    }

    #[test]
    fn сортировка_по_названию_и_наоборот() {
        let mut tracks = vec![
            sample("второй", "Кошка", "Пыль", 1),
            sample("Первый", "Кошка", "Пыль", 5),
            sample("третий", "Кошка", "Пыль", 3),
        ];
        sort_tracks(&mut tracks, SortKey::Title, false);
        assert_eq!(tracks[0].title, "второй");
        assert_eq!(tracks[2].title, "третий");
        sort_tracks(&mut tracks, SortKey::Title, true);
        assert_eq!(tracks[0].title, "третий");
    }

    #[test]
    fn сортировка_по_прослушиваниям_и_исполнителю() {
        let mut tracks = vec![
            sample("a", "Борис", "x", 2),
            sample("b", "Алиса", "y", 9),
            sample("c", "Алиса", "z", 4),
        ];
        sort_tracks(&mut tracks, SortKey::PlayCount, true);
        assert_eq!(tracks[0].play_count, 9);
        assert_eq!(tracks[2].play_count, 2);

        sort_tracks(&mut tracks, SortKey::Artist, false);
        assert_eq!(tracks[0].artist, "Алиса");
        assert_eq!(tracks[2].artist, "Борис");
    }

    #[test]
    fn ключ_читается_из_конфига() {
        assert_eq!(SortKey::from_id("title"), SortKey::Title);
        assert_eq!(SortKey::from_id("PlayCount"), SortKey::PlayCount);
        assert_eq!(SortKey::from_id("нечто"), SortKey::Album);
        assert_eq!(SortKey::Title.id(), "Title");
        assert_eq!(SortKey::Title.name(), "Название");
    }
}

#[cfg(test)]
mod similar_tests {
    use super::*;

    fn sample(id: i64, title: &str, artist: &str, album: &str, plays: u32) -> Track {
        Track {
            id,
            path: std::path::PathBuf::from(format!("C:\\music\\{id}.mp3")),
            folder_id: 1,
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            album_artist: String::new(),
            track_no: None,
            disc_no: None,
            year: None,
            genre: String::new(),
            duration_ms: 1000,
            bitrate: None,
            sample_rate: None,
            channels: None,
            rg_track_gain: None,
            rg_track_peak: None,
            rg_album_gain: None,
            rg_album_peak: None,
            has_art: false,
            play_count: plays,
            added_at: 0,
            favorite: false,
            lyrics: None,
        }
    }

    #[test]
    fn похожие_начинаются_с_альбома_и_чужого_не_берут() {
        let current = sample(1, "Пыль", "Кошка", "Пыль", 0);
        let library = vec![
            sample(2, "Вторая", "Кошка", "Пыль", 1),
            sample(3, "Другое", "Кошка", "Другой", 9),
            sample(4, "Чужое", "Собака", "Лужа", 50),
            sample(1, "Пыль", "Кошка", "Пыль", 0),
        ];
        let taken = std::collections::HashSet::new();
        let ids = similar_tracks(&library, &current, &taken, 10);
        assert_eq!(ids, vec![2, 3]);
    }

    #[test]
    fn уже_взятые_в_очередь_пропускаются() {
        let current = sample(1, "Пыль", "Кошка", "Пыль", 0);
        let library = vec![
            sample(2, "Вторая", "Кошка", "Пыль", 1),
            sample(3, "Другое", "Кошка", "Другой", 9),
        ];
        let taken = std::collections::HashSet::from([2]);
        assert_eq!(similar_tracks(&library, &current, &taken, 10), vec![3]);
        assert!(similar_tracks(&library, &current, &taken, 0).is_empty());
    }
}

/// Краткая метка формата трека: «FLAC 16/44», «MP3 320», «WAV», «M4A».
pub fn format_label(track: &Track) -> String {
    let ext = track
        .path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_lowercase())
        .unwrap_or_default();
    let kind = match ext.as_str() {
        "mp3" => "MP3",
        "flac" => "FLAC",
        "wav" => "WAV",
        "m4a" | "aac" => "M4A",
        "ogg" => "OGG",
        "opus" => "OPUS",
        "wma" => "WMA",
        _ => return String::new(),
    };
    let rate = track
        .sample_rate
        .map(|value| value / 1000)
        .filter(|value| *value > 0);
    let channels = track.channels.unwrap_or(0);
    if kind == "FLAC" || kind == "WAV" {
        if let Some(rate) = rate {
            if channels == 2 && kind == "FLAC" {
                return format!("{kind} 16/{rate}");
            }
            return format!("{kind} {rate} кГц");
        }
        return kind.to_string();
    }
    if kind == "MP3" {
        if let Some(bitrate) = track.bitrate.filter(|value| *value > 0) {
            return format!("{kind} {bitrate}");
        }
    }
    kind.to_string()
}

#[cfg(test)]
mod format_label_tests {
    use super::*;

    fn track(path: &str, bitrate: Option<u32>, rate: Option<u32>, channels: Option<u32>) -> Track {
        Track {
            id: 1,
            path: std::path::PathBuf::from(path),
            folder_id: 1,
            title: "Трек".into(),
            artist: "Автор".into(),
            album: String::new(),
            album_artist: String::new(),
            track_no: None,
            disc_no: None,
            year: None,
            genre: String::new(),
            duration_ms: 0,
            bitrate,
            sample_rate: rate,
            channels,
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
    fn formats_are_labelled() {
        assert_eq!(format_label(&track("a.flac", None, Some(44_100), Some(2))), "FLAC 16/44");
        assert_eq!(format_label(&track("a.mp3", Some(320), Some(48_000), Some(2))), "MP3 320");
        assert_eq!(format_label(&track("a.wav", None, None, None)), "WAV");
        assert_eq!(format_label(&track("a.m4a", Some(128), None, None)), "M4A");
        assert_eq!(format_label(&track("a.xyz", None, None, None)), "");
    }
}
