//! Перенос чужих плейлистов: определить площадку по ссылке и разобрать список.
//!
//! Само скачивание уже есть (`net::playlist_options`, очередь загрузок).
//! Здесь только то, что нужно до него: понять, откуда ссылка, и уметь принять
//! список треков текстом — для площадок, которые закрыли публичное чтение.

/// Откуда список.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Yandex,
    Spotify,
    Youtube,
    Soundcloud,
    AppleMusic,
    /// Не площадка: считаем, что это текст со списком треков.
    Unknown,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Yandex => "Яндекс.Музыка",
            Source::Spotify => "Spotify",
            Source::Youtube => "YouTube",
            Source::Soundcloud => "SoundCloud",
            Source::AppleMusic => "Apple Music",
            Source::Unknown => "список текстом",
        }
    }

    /// Можно ли прочитать плейлист прямо по ссылке.
    pub fn reads_by_link(self) -> bool {
        matches!(self, Source::Yandex | Source::Youtube | Source::Soundcloud)
    }
}

/// Площадка по адресу. Понимает короткие ссылки и мусор в строке.
pub fn detect(link: &str) -> Source {
    let text = link.trim().to_lowercase();
    if text.is_empty() {
        return Source::Unknown;
    }
    if text.contains("music.yandex") || text.contains("yandex.ru/music") {
        Source::Yandex
    } else if text.contains("open.spotify.com") || text.contains("spotify.link") {
        Source::Spotify
    } else if text.contains("music.apple.com") || text.contains("itunes.apple.com") {
        Source::AppleMusic
    } else if text.contains("soundcloud.com") {
        Source::Soundcloud
    } else if text.contains("youtube.com") || text.contains("youtu.be") {
        Source::Youtube
    } else {
        Source::Unknown
    }
}

/// Похоже ли на плейлист, а не на один трек.
pub fn looks_like_playlist(link: &str) -> bool {
    let text = link.trim().to_lowercase();
    text.contains("/playlists/")
        || text.contains("/sets/")
        || text.contains("/album/")
        || text.contains("list=")
        || text.contains("/playlist")
}

/// Строки списка «Исполнитель — Название» → пары. Мусор и пустые строки пропускаются.
pub fn parse_track_list(text: &str) -> Vec<(String, String)> {
    let mut tracks = Vec::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches(|symbol: char| {
            symbol.is_ascii_digit() || symbol == '.' || symbol == ')' || symbol == '-'
        });
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let split = [" — ", " – ", " - ", "\t", " | "]
            .iter()
            .find_map(|separator| line.find(separator).map(|at| (at, separator.len())))
            .or_else(|| {
                // Обычный дефис без пробелов: «Artist-Title».
                line.find('-').map(|at| (at, 1))
            });
        let Some((at, width)) = split else {
            continue;
        };
        let artist = line[..at].trim();
        let title = line[at + width..].trim();
        if artist.is_empty() || title.is_empty() {
            continue;
        }
        tracks.push((artist.to_string(), title.to_string()));
    }
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platforms_are_detected_by_domain() {
        assert_eq!(detect("https://music.yandex.ru/users/x/playlists/3"), Source::Yandex);
        assert_eq!(detect("https://open.spotify.com/playlist/37i9"), Source::Spotify);
        assert_eq!(detect("https://youtu.be/abc?list=PL1"), Source::Youtube);
        assert_eq!(detect("https://www.youtube.com/playlist?list=PL2"), Source::Youtube);
        assert_eq!(detect("https://soundcloud.com/a/sets/b"), Source::Soundcloud);
        assert_eq!(detect("https://music.apple.com/ru/playlist/x/pl.1"), Source::AppleMusic);
        assert_eq!(detect("просто текст"), Source::Unknown);
        assert_eq!(detect("   "), Source::Unknown);
    }

    #[test]
    fn playlist_links_are_recognised() {
        assert!(looks_like_playlist("https://soundcloud.com/a/sets/b"));
        assert!(looks_like_playlist("https://www.youtube.com/playlist?list=PL2"));
        assert!(looks_like_playlist("https://open.spotify.com/playlist/37i9"));
        assert!(!looks_like_playlist("https://youtu.be/abc"));
    }

    #[test]
    fn track_list_accepts_several_dash_styles() {
        let text = "Radiohead — Creep\nКино - Группа крови\nDaft Punk – One More Time\n";
        let tracks = parse_track_list(text);
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0], ("Radiohead".to_string(), "Creep".to_string()));
        assert_eq!(tracks[1], ("Кино".to_string(), "Группа крови".to_string()));
        assert_eq!(tracks[2], ("Daft Punk".to_string(), "One More Time".to_string()));
    }

    #[test]
    fn track_list_skips_noise_and_broken_lines() {
        let text = "\n\n   без разделителя\n — без автора\nартист — \n1) Queen — Bohemian Rhapsody\n";
        let tracks = parse_track_list(text);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0], ("Queen".to_string(), "Bohemian Rhapsody".to_string()));
    }

    #[test]
    fn track_list_limits_are_documented_by_caller() {
        let text: String = (0..250).map(|index| format!("Artist {index} — Title {index}\n")).collect();
        assert_eq!(parse_track_list(&text).len(), 250, "парсер не режет: предел проверяет окно");
    }

    #[test]
    fn by_link_only_where_it_works() {
        assert!(Source::Yandex.reads_by_link());
        assert!(Source::Youtube.reads_by_link());
        assert!(Source::Soundcloud.reads_by_link());
        assert!(!Source::Spotify.reads_by_link(), "Spotify вставляется текстом");
        assert!(!Source::AppleMusic.reads_by_link());
    }
}
