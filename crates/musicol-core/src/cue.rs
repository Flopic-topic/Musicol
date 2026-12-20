//! Разбор `.cue`: один файл со всей пластинкой раскладывается на треки.
//!
//! Плеер пока играет файл целиком, поэтому модуль отдаёт разметку: имя файла,
//! номер, исполнитель, название и смещение трека от начала. Проигрывание куска
//! файла — следующий шаг (нужны диапазоны в очереди и в базе).

use std::path::{Path, PathBuf};

/// Один трек внутри файла-образа.
#[derive(Clone, Debug, PartialEq)]
pub struct CueTrack {
    pub number: u32,
    pub title: String,
    pub performer: String,
    /// Смещение от начала файла в миллисекундах.
    pub start_ms: u64,
}

/// Разметка одного `.cue`.
#[derive(Clone, Debug, PartialEq)]
pub struct CueSheet {
    /// Файл с музыкой: путь уже склеен с папкой самого `.cue`.
    pub audio: PathBuf,
    pub album: String,
    pub performer: String,
    pub tracks: Vec<CueTrack>,
}

impl CueSheet {
    /// Длина трека: от его смещения до следующего (последний — до конца файла).
    pub fn length_ms(&self, index: usize, file_ms: u64) -> u64 {
        let Some(track) = self.tracks.get(index) else {
            return 0;
        };
        let end = self
            .tracks
            .get(index + 1)
            .map(|next| next.start_ms)
            .unwrap_or(file_ms);
        end.saturating_sub(track.start_ms)
    }
}

/// `MM:SS:FF` (кадры — сотые доли секунды) → миллисекунды.
pub fn time_ms(value: &str) -> Option<u64> {
    let mut parts = value.trim().split(':');
    let minutes: u64 = parts.next()?.trim().parse().ok()?;
    let seconds: u64 = parts.next()?.trim().parse().ok()?;
    let frames: u64 = parts.next().unwrap_or("0").trim().parse().ok()?;
    if seconds > 59 || frames > 99 {
        return None;
    }
    Some(minutes * 60_000 + seconds * 1_000 + frames * 10)
}

/// Строка в кавычках после команды: `TITLE "Название"`.
fn quoted(rest: &str) -> String {
    let text = rest.trim();
    if let Some(start) = text.find('"') {
        let after = &text[start + 1..];
        if let Some(end) = after.find('"') {
            return after[..end].to_string();
        }
        return after.to_string();
    }
    text.to_string()
}

/// Разбирает текст `.cue`. Папка нужна, чтобы найти файл с музыкой.
pub fn parse(text: &str, directory: &Path) -> Option<CueSheet> {
    let mut audio: Option<PathBuf> = None;
    let mut album = String::new();
    let mut performer = String::new();
    let mut tracks: Vec<CueTrack> = Vec::new();
    let mut current: Option<CueTrack> = None;
    let mut track_performer = String::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("REM") {
            continue;
        }
        let (command, rest) = match line.split_once(char::is_whitespace) {
            Some((command, rest)) => (command.to_uppercase(), rest),
            None => (line.to_uppercase(), ""),
        };
        match command.as_str() {
            "FILE" => {
                let name = quoted(rest);
                if !name.is_empty() {
                    let path = Path::new(&name);
                    audio = Some(if path.is_absolute() {
                        path.to_path_buf()
                    } else {
                        directory.join(path)
                    });
                }
            }
            "TRACK" => {
                if let Some(track) = current.take() {
                    tracks.push(track);
                }
                let number = rest
                    .split_whitespace()
                    .next()
                    .and_then(|value| value.parse::<u32>().ok())
                    .unwrap_or(0);
                current = Some(CueTrack {
                    number,
                    title: String::new(),
                    performer: String::new(),
                    start_ms: 0,
                });
                track_performer.clear();
            }
            "TITLE" => {
                let value = quoted(rest);
                match current.as_mut() {
                    Some(track) => track.title = value,
                    None => album = value,
                }
            }
            "PERFORMER" => {
                let value = quoted(rest);
                match current.as_mut() {
                    Some(track) => track.performer = value,
                    None => performer = value,
                }
            }
            "INDEX" => {
                // Нужен только `INDEX 01`: `INDEX 00` — это pregap, тишина до трека.
                let mut parts = rest.split_whitespace();
                let index = parts.next().unwrap_or_default();
                let time = parts.next().unwrap_or_default();
                if index == "01" {
                    if let Some(track) = current.as_mut() {
                        track.start_ms = time_ms(time).unwrap_or(0);
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(track) = current.take() {
        tracks.push(track);
    }

    let audio = audio?;
    if tracks.is_empty() {
        return None;
    }
    for track in &mut tracks {
        if track.performer.is_empty() {
            track.performer = performer.clone();
        }
        if track.title.is_empty() {
            track.title = format!("Трек {}", track.number);
        }
    }
    Some(CueSheet {
        audio,
        album,
        performer,
        tracks,
    })
}

/// Читает и разбирает `.cue` из файла.
pub fn parse_file(path: &Path) -> Option<CueSheet> {
    let text = std::fs::read_to_string(path).ok()?;
    // CUE часто в cp1251: пробуем UTF-8, потом однобайтовую кодировку.
    let text = if text.contains('\u{FFFD}') {
        let bytes = std::fs::read(path).ok()?;
        bytes.iter().map(|byte| *byte as char).collect()
    } else {
        text
    };
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    parse(&text, directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
REM GENRE Rock
PERFORMER "Группа Крови"
TITLE "Альбом"
FILE "album.flac" WAVE
  TRACK 01 AUDIO
    TITLE "Первый"
    PERFORMER "Группа Крови"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Второй"
    INDEX 00 03:20:00
    INDEX 01 03:22:00
  TRACK 03 AUDIO
    TITLE "Третий"
    INDEX 01 07:05:50
"#;

    fn parsed() -> CueSheet {
        parse(SAMPLE, Path::new("C:/music")).expect("разметка")
    }

    #[test]
    fn times_are_parsed_from_minutes_seconds_frames() {
        assert_eq!(time_ms("00:00:00"), Some(0));
        assert_eq!(time_ms("03:22:00"), Some(202_000));
        assert_eq!(time_ms("07:05:50"), Some(425_500));
        assert_eq!(time_ms("bad"), None);
        assert_eq!(time_ms("00:75:00"), None);
    }

    #[test]
    fn sheet_gives_album_file_and_tracks() {
        let sheet = parsed();
        assert_eq!(sheet.album, "Альбом");
        assert_eq!(sheet.performer, "Группа Крови");
        assert!(sheet.audio.ends_with("album.flac"));
        assert_eq!(sheet.tracks.len(), 3);
        assert_eq!(sheet.tracks[1].title, "Второй");
        assert_eq!(sheet.tracks[1].start_ms, 202_000);
    }

    #[test]
    fn missing_performer_is_taken_from_album() {
        let sheet = parsed();
        assert_eq!(sheet.tracks[1].performer, "Группа Крови");
        assert_eq!(sheet.tracks[2].number, 3);
    }

    #[test]
    fn last_track_length_runs_to_end_of_file() {
        let sheet = parsed();
        assert_eq!(sheet.length_ms(0, 500_000), 202_000);
        assert_eq!(sheet.length_ms(1, 500_000), 223_500);
        assert_eq!(sheet.length_ms(2, 500_000), 74_500);
        assert_eq!(sheet.length_ms(9, 500_000), 0);
    }

    #[test]
    fn text_without_file_or_tracks_is_rejected() {
        assert!(parse("TITLE \"x\"", Path::new(".")).is_none());
        assert!(parse("FILE \"a.flac\" WAVE", Path::new(".")).is_none());
    }
}
