//! Сеть: поиск обложек и текстов, скачивание.
//!
//! Каждый источник опрашивается в своём потоке, у всего поиска общий бюджет
//! времени. Ни один запрос не идёт без срока — иначе окно поиска висело минутами.

use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;

use musicol_core::model::Track;
use musicol_core::theme::Settings;

mod types;
pub use types::*;
mod query;
pub use query::*;
mod http;
pub use http::*;
mod covers;
pub use covers::*;
mod lyrics;
pub use lyrics::*;
mod meta;
pub use meta::*;
mod accounts;
pub use accounts::*;
mod similar;
pub use similar::*;
#[cfg(feature = "builtin-downloads")]
mod download;
#[cfg(feature = "builtin-downloads")]
pub use download::*;
#[cfg(not(feature = "builtin-downloads"))]
mod download_off;
#[cfg(not(feature = "builtin-downloads"))]
pub use download_off::*;

/// Сколько ждём ответы всех источников вместе.
pub const SEARCH_BUDGET: Duration = Duration::from_secs(8);

/// Срок одного запроса.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);

/// Запасная картинка с YouTube качается чуть дольше остальных.
const IMAGE_TIMEOUT: Duration = Duration::from_secs(6);

pub const FORMAT_AGENT: &str = "Musicol/0.2 (+https://github.com/musicol)";

const BROWSER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                             (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

#[cfg(test)]
mod tests {
    use super::*;

    /// Небольшой WAV с синусоидой: для проверок длительности и прогресса.
    fn write_sine(path: &std::path::Path, seconds: f32) {
        let rate = 44_100u32;
        let samples = (rate as f32 * seconds) as usize;
        let data_len = (samples * 2) as u32;
        let mut buffer = Vec::with_capacity(44 + data_len as usize);
        buffer.extend_from_slice(b"RIFF");
        buffer.extend_from_slice(&(36 + data_len).to_le_bytes());
        buffer.extend_from_slice(b"WAVEfmt ");
        buffer.extend_from_slice(&16u32.to_le_bytes());
        buffer.extend_from_slice(&1u16.to_le_bytes());
        buffer.extend_from_slice(&1u16.to_le_bytes());
        buffer.extend_from_slice(&rate.to_le_bytes());
        buffer.extend_from_slice(&(rate * 2).to_le_bytes());
        buffer.extend_from_slice(&2u16.to_le_bytes());
        buffer.extend_from_slice(&16u16.to_le_bytes());
        buffer.extend_from_slice(b"data");
        buffer.extend_from_slice(&data_len.to_le_bytes());
        for index in 0..samples {
            let time = index as f32 / rate as f32;
            let value = (time * 440.0 * std::f32::consts::TAU).sin() * 0.25 * i16::MAX as f32;
            buffer.extend_from_slice(&(value as i16).to_le_bytes());
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, buffer).expect("wav");
    }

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
        let db = match musicol_core::db::Db::open(&musicol_core::paths::db_path()) {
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
        let Some(token) = musicol_core::cookies::load_token("yandex") else {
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
        let doc = musicol_core::lyrics::LyricsDoc::parse(&candidate.text);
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
    fn live_soundcloud_download_tags() {
        let dir = musicol_core::model::temp_sub("tests/soundcloud");
        std::fs::create_dir_all(&dir).unwrap();
        let path = download_audio(
            "https://soundcloud.com/forss/flickermood",
            &dir,
            20,
            Platform::Soundcloud,
        )
        .expect("скачивание SoundCloud прошло");
        let meta = musicol_core::library::read_meta(&path).expect("метаданные читаются");
        println!(
            "файл: {}, теги: «{}» / {}, обложка {}",
            path.display(),
            meta.title,
            meta.artist,
            meta.has_art
        );
        assert_eq!(meta.artist, "Forss");
        assert!(meta.title.to_lowercase().contains("flickermood"));
        println!("обложка в тегах: {}", meta.has_art);
    }

    #[test]
    #[ignore]
    fn live_download_with_progress() {
        let dir = musicol_core::model::temp_sub("tests/download");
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
        let meta = musicol_core::library::read_meta(&path).expect("метаданные читаются");
        println!(
            "теги: «{}» / {}, обложка {}",
            meta.title, meta.artist, meta.has_art
        );
        assert!(meta.has_art, "обложка должна быть в файле");
    }

    #[test]
    #[ignore]
    fn live_repair_file() {
        let dir = musicol_core::model::temp_sub("tests/repair");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("creep.wav");
        let _ = std::fs::remove_file(&path);
        write_sine(&path, 1.0);
        let mut item = track("Radiohead", "Creep", "creep.wav");
        item.path = path.clone();
        let sources = Sources::from_settings(&Settings::default());
        let result = repair_file(&item, sources, Duration::from_secs(8));
        println!("дооформление: {result:?}");
        assert!(result.is_ok(), "должно что-то найтись");
        let meta = musicol_core::library::read_meta(&path).expect("метаданные");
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

        let dir = musicol_core::model::temp_sub("tests/embed");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("check.wav");
        let _ = std::fs::remove_file(&path);
        write_sine(&path, 1.0);
        embed_download_metadata(&path, "ytsearch1:envel кошка");
        let track = musicol_core::library::read_meta(&path).expect("метаданные читаются");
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
            date: String::new(),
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
    fn дата_выхода_берётся_из_yt_dlp_и_яндекса() {
        assert_eq!(normalize_date("20240517"), "2024-05-17");
        assert_eq!(normalize_date("2024-05-17T00:00:00Z"), "2024-05-17");
        assert_eq!(normalize_date(""), "");
        assert_eq!(normalize_date("май"), "");

        let json: Value = serde_json::from_str(
            r#"{"entries":[{"title":"Первый","url":"https://www.youtube.com/watch?v=a",
                "duration":180.0,"upload_date":"20240517"},
                {"title":"Второй","url":"https://soundcloud.com/a/b","duration":200.0,
                "release_date":"2023-01-02"},
                {"title":"Третий","url":"https://www.youtube.com/watch?v=c","duration":100.0}]}"#,
        )
        .expect("json");
        let found = parse_platform_json(&json, Platform::Youtube);
        assert_eq!(found[0].date, "2024-05-17");
        assert_eq!(found[1].date, "2023-01-02");
        assert!(found[2].date.is_empty());

        let yandex: Value = serde_json::from_str(
            r#"{"result":{"tracks":{"results":[{"id":"42","title":"Пыль","durationMs":215000,
                "artists":[{"name":"Кошка"}],"albums":[{"title":"Пыль","releaseDate":"2024-05-17"}]}]}}}"#,
        )
        .expect("json");
        let list = yandex_options_json(&yandex, 5);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].date, "2024-05-17");
    }

    #[test]
    fn аватар_исполнителя_берётся_из_яндекса() {
        let json: Value = serde_json::from_str(
            r#"{"result":{"artists":{"results":[
                {"name":"Другой","cover":{"uri":"avatars/other/%%"}},
                {"name":"Кошка","cover":{"uri":"avatars/ko/%%"}}]}}}"#,
        )
        .expect("json");
        assert_eq!(
            yandex_artist_avatar_json(&json, "Кошка").as_deref(),
            Some("https://avatars/ko/400x400")
        );
        assert_eq!(yandex_artist_avatar_json(&json, "Некто"), Some("https://avatars/other/400x400".into()));
        assert!(yandex_artist_avatar_json(&serde_json::json!({}), "Кошка").is_none());
    }

    #[test]
    fn сведения_soundcloud_со_страницы() {
        let og = r#"<html><head><meta property="og:title" content="Кошка — Пыль &amp; дым">
            <title>Stream Пыль by Кошка | Listen online for free on SoundCloud</title></head></html>"#;
        assert_eq!(
            soundcloud_meta_from_html(og),
            Some(("Кошка".to_string(), "Пыль & дым".to_string()))
        );
        let title_only = r#"<html><head><title>Stream Пыль by Кошка | Listen online for free on SoundCloud</title></head></html>"#;
        assert_eq!(
            soundcloud_meta_from_html(title_only),
            Some(("Кошка".to_string(), "Пыль".to_string()))
        );
        let span_only = r#"<html><body><h1 class="soundTitle__title"><span>Пыль</span></h1>
            <a class="soundTitle__username">Кошка</a></body></html>"#;
        assert_eq!(
            soundcloud_meta_from_html(span_only),
            Some(("Кошка".to_string(), "Пыль".to_string()))
        );
        assert_eq!(soundcloud_meta_from_html("<html><body>пусто</body></html>"), None);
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
        let dir = musicol_core::model::temp_sub("tests/download");
        let path = download_audio("Radiohead Creep", &dir, 10, Platform::Youtube).expect("скачивание");
        let duration = musicol_core::audio::probe_ms(&path).expect("файл читается") / 1000;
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
        musicol_core::theme::apply(&musicol_core::theme::Settings::default());
        match musicol_core::cookies::load_token("yandex") {
            Some(token) => println!("токен длиной {}", token.len()),
            None => {
                println!("токена нет");
                return;
            }
        }
        let token = musicol_core::cookies::load_token("yandex").unwrap();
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

#[cfg(test)]
mod checksum_tests {
    use super::{check_download, checksum_for, sha256_hex};

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn checksum_line_is_found_by_file_name() {
        let sums = "aaa  yt-dlp\n4ecf  yt-dlp.exe\nbbb  yt-dlp.tar.gz\n";
        assert_eq!(checksum_for(sums, "yt-dlp.exe"), Some("4ecf"));
        assert_eq!(checksum_for(sums, "yt-dlp"), Some("aaa"));
        assert_eq!(checksum_for(sums, "ffmpeg"), None);
    }

    #[test]
    fn matching_hash_passes_and_other_hash_fails() {
        let good = sha256_hex(b"payload");
        assert!(check_download(b"payload", Some(good.clone()), "тест").is_ok());
        assert!(check_download(b"payload", Some(good.to_uppercase()), "тест").is_ok());
        assert!(check_download(b"payload", Some("00".repeat(32)), "тест").is_err());
        assert!(check_download(b"payload", None, "тест").is_ok());
    }
}
