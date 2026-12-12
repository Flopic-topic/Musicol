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
        }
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
