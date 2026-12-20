//! Сканирование библиотеки: обход папок, чтение тегов и длительности.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::{Accessor, ItemKey};
use walkdir::WalkDir;

use crate::db::{Db, FileState};
use crate::model::Track;

/// Расширения, которые Musicol считает музыкой.
const AUDIO_EXTENSIONS: [&str; 12] = [
    "mp3", "flac", "m4a", "aac", "ogg", "opus", "wav", "wma", "aiff", "aif", "ape", "wv",
];

/// Всё, что сканирование достаёт из файла.
#[derive(Clone, Debug, Default)]
pub struct TrackMeta {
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
}

/// Что нового сделало сканирование.
#[derive(Clone, Debug, Default)]
pub struct ScanResult {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub skipped: usize,
}

/// Просьба просканировать набор папок.
#[derive(Clone, Debug)]
pub struct ScanRequest {
    pub db_path: PathBuf,
    pub folders: Vec<PathBuf>,
}

/// Ход сканирования для интерфейса.
#[derive(Clone, Debug, Default)]
pub struct ScanProgress {
    pub found: usize,
    pub scanned: usize,
    pub current: String,
    pub finished: bool,
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            let lower = extension.to_lowercase();
            AUDIO_EXTENSIONS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

/// Собирает аудиофайлы из папок, не заходя в скрытые каталоги.
/// Возвращает путь и номер папки в исходном списке.
pub fn walk_audio(folders: &[PathBuf]) -> Vec<(usize, PathBuf)> {
    let mut found = Vec::new();
    for (index, folder) in folders.iter().enumerate() {
        for entry in WalkDir::new(folder)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| !is_hidden(entry.path()))
            .filter_map(Result::ok)
        {
            if entry.file_type().is_file() && is_audio(entry.path()) {
                found.push((index, entry.path().to_path_buf()));
            }
        }
    }
    found
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.starts_with('.'))
        .unwrap_or(false)
}

/// Читает теги и параметры звука. Файл, который не открылся, вернёт `None`.
/// Обложка, вшитая в файл: нужна для градиента под цвет обложки.
pub fn read_cover_bytes(path: &Path) -> Option<Vec<u8>> {
    if let Ok(tagged) = lofty::read_from_path(path) {
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(picture) = tag.pictures().first() {
                return Some(picture.data().to_vec());
            }
        }
    }
    // Обложка может лежать файлом рядом с треком.
    crate::tags::cover_sidecar(path).and_then(|cover| std::fs::read(cover).ok())
}

pub fn read_meta(path: &Path) -> Option<TrackMeta> {
    // Бывает, что lofty не разбирает файл, а декодер играет его без проблем
    // (битый или нестандартный тег). Тогда теги пропускаем, но трек берём.
    let tagged = match lofty::read_from_path(path) {
        Ok(tagged) => Some(tagged),
        Err(error) => {
            crate::paths::log_line(&format!(
                "теги не читаются ({}): {error}",
                path.display()
            ));
            None
        }
    };
    let mut meta = if let Some(tagged) = tagged.as_ref() {
        let properties = tagged.properties();
        TrackMeta {
            duration_ms: properties.duration().as_millis() as u64,
            sample_rate: properties.sample_rate(),
            channels: properties.channels().map(|value| value as u32),
            ..TrackMeta::default()
        }
    } else {
        let info = crate::audio::probe_info(path)?;
        TrackMeta {
            duration_ms: info.duration_ms,
            sample_rate: Some(info.sample_rate),
            channels: Some(info.channels as u32),
            has_art: crate::tags::cover_sidecar(path).is_some(),
            ..TrackMeta::default()
        }
    };
    let duration_ms = meta.duration_ms;

    // lofty отдаёт биты в секунду, а в проекте везде килобиты. Часть
    // контейнеров (m4a, opus) не отдаёт битрейт вовсе — считаем из размера.
    // lofty 0.25 отдаёт битрейт уже в кбит/с, и в проекте он везде такой.
    // Часть контейнеров (m4a, opus) битрейт не сообщает — считаем из размера.
    let tag_bitrate = tagged
        .as_ref()
        .and_then(|tagged| tagged.properties().overall_bitrate());
    meta.bitrate = tag_bitrate
        .filter(|kilobits| *kilobits > 0)
        .or_else(|| {
            let size = std::fs::metadata(path).ok()?.len();
            if duration_ms == 0 {
                return None;
            }
            let bits_per_second = size as u128 * 8 * 1000 / duration_ms as u128;
            Some((bits_per_second / 1000) as u32)
        })
        .filter(|kilobits| *kilobits > 0);

    if let Some(tag) = tagged
        .as_ref()
        .and_then(|tagged| tagged.primary_tag().or_else(|| tagged.first_tag()))
    {
        meta.title = tag.title().map(|value| value.to_string()).unwrap_or_default();
        meta.artist = tag.artist().map(|value| value.to_string()).unwrap_or_default();
        meta.album = tag.album().map(|value| value.to_string()).unwrap_or_default();
        meta.album_artist = tag
            .get_string(ItemKey::AlbumArtist)
            .map(|value| value.to_string())
            .unwrap_or_default();
        meta.track_no = tag.track();
        meta.disc_no = tag.disk();
        meta.year = tag
            .get_string(ItemKey::Year)
            .and_then(|value| value.trim().parse::<i32>().ok());
        meta.genre = tag.genre().map(|value| value.to_string()).unwrap_or_default();
        meta.has_art = !tag.pictures().is_empty();
        meta.rg_track_gain = gain(tag, ItemKey::ReplayGainTrackGain);
        meta.rg_track_peak = gain(tag, ItemKey::ReplayGainTrackPeak);
        meta.rg_album_gain = gain(tag, ItemKey::ReplayGainAlbumGain);
        meta.rg_album_peak = gain(tag, ItemKey::ReplayGainAlbumPeak);
    }

    if meta.title.is_empty() {
        let parts = crate::names::parse(
            path.file_stem()
                .map(|value| value.to_string_lossy().to_string())
                .unwrap_or_default()
                .as_str(),
        );
        meta.title = parts.title;
        if meta.artist.is_empty() {
            meta.artist = parts.artist;
        }
        if meta.track_no.is_none() {
            meta.track_no = parts.track_no;
        }
    }
    clean_meta(&mut meta, path);
    tidy_fields(&mut meta);
    Some(meta)
}

/// Чистит имя на входе: адреса сайтов, хэши и мусорные слова из имён файлов,
/// плюс латиницу в кириллицу для названий. Файлы на диске не трогаются.
pub fn clean_meta(meta: &mut TrackMeta, path: &Path) {
    let stem = path
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    if !crate::names::needs_cleanup(&meta.title, &meta.artist)
        && !crate::names::needs_cleanup(&stem, &meta.artist)
    {
        return;
    }
    let parts = crate::names::parse(&stem);
    if parts.title.trim().is_empty() {
        return;
    }
    let title = parts.title.clone();
    // Название из файла берём, только если в теге остался тот же мусор.
    // Пустой исполнитель в проверке означал «мусор всегда» и затирал
    // правильное название из тега названием из имени файла.
    if crate::names::needs_cleanup(&meta.title, &meta.artist) || meta.title.trim().is_empty() {
        meta.title = title;
    }
    let artist_dirty = meta.artist.trim().is_empty()
        || meta.artist.starts_with("Неизвестный")
        || meta.artist.contains(" x ")
        || meta.artist.contains(" & ")
        || meta.artist.to_lowercase().contains("feat");
    if artist_dirty && !parts.artist.trim().is_empty() {
        meta.artist = parts.artist;
    }
}

/// Чистит альбом и авторов после чтения тегов: адрес сайта или название трека
/// в поле альбома — это мусор, а не альбом.
pub fn tidy_fields(meta: &mut TrackMeta) {
    // Скобки и кавычки вокруг названия альбома — тоже мусор.
    let album = meta
        .album
        .trim()
        .trim_matches(['[', ']', '(', ')', '"', '\''])
        .trim()
        .to_string();
    let site = !album.is_empty()
        && (crate::names::looks_like_site(&album)
            || album.to_lowercase().contains("http")
            || album.to_lowercase().contains("www."));
    let title = meta.title.trim().to_lowercase();
    let same_as_title = !album.is_empty()
        && !title.is_empty()
        && album.to_lowercase().starts_with(&title);
    if site || same_as_title {
        meta.album.clear();
    } else {
        meta.album = album;
    }
    meta.artist = crate::names::clean_artist(&meta.artist);
    meta.title = crate::names::strip_sites(&meta.title);
    meta.title = crate::names::strip_leading_artist(&meta.title, &meta.artist);
    meta.title = crate::names::strip_trailing_artist(&meta.title, &meta.artist);
    meta.title = crate::names::strip_album_suffix(&meta.title);
}

fn gain(tag: &lofty::tag::Tag, key: ItemKey) -> Option<f32> {
    let text = tag.get_string(key)?;
    let trimmed = text
        .trim()
        .trim_end_matches("dB")
        .trim_end_matches("db")
        .trim();
    trimmed.parse::<f32>().ok()
}

/// Обложка трека: сначала картинка, положенная рядом с файлом, потом теги.
pub fn artwork_bytes(path: &Path) -> Option<Vec<u8>> {
    if let Some(sidecar) = crate::tags::cover_sidecar(path) {
        if let Ok(bytes) = std::fs::read(&sidecar) {
            if !bytes.is_empty() {
                return Some(bytes);
            }
        }
    }
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    tag.pictures().first().map(|picture| picture.data().to_vec())
}

/// Запускает сканирование в отдельном потоке: ход виден через `progress`,
/// итог приходит в канал.
pub fn spawn_scan(
    request: ScanRequest,
    progress: crate::sync::Shared<ScanProgress>,
) -> Receiver<ScanResult> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("musicol-scan".into())
        .spawn(move || {
            crate::paths::mark_background_thread();
            let result = scan(request, &progress);
            let _ = tx.send(result);
        })
        .ok();
    rx
}

/// Синхронный обход: его же зовут живые тесты.
pub fn scan(request: ScanRequest, progress: &crate::sync::Shared<ScanProgress>) -> ScanResult {
    let mut result = ScanResult::default();
    let db = match Db::open(&request.db_path) {
        Ok(db) => db,
        Err(error) => {
            crate::paths::log_line(&format!("сканирование: база не открылась: {error}"));
            return result;
        }
    };

    let known = db.folders();
    let folder_ids: Vec<i64> = request
        .folders
        .iter()
        .map(|path| {
            known
                .iter()
                .find(|folder| folder.path == *path)
                .map(|folder| folder.id)
                .unwrap_or_else(|| db.add_folder(path))
        })
        .collect();

    let files = walk_audio(&request.folders);
    crate::sync::lock(progress).found = files.len();

    let started = std::time::Instant::now();
    for (index, (folder_index, path)) in files.iter().enumerate() {
        let folder_id = folder_ids.get(*folder_index).copied().unwrap_or(0);
        let state = file_state(path);
        let existing = db.file_state(path);
        if matches!((existing, state), (Some((_, saved)), Some(current)) if saved == current) {
            result.skipped += 1;
            continue;
        }
        let Some(meta) = read_meta(path) else {
            crate::paths::log_line(&format!("сканирование: не прочитан {}", path.display()));
            continue;
        };
        let track = Track {
            id: existing.map(|(id, _)| id).unwrap_or(0),
            path: path.clone(),
            folder_id,
            title: meta.title,
            artist: meta.artist,
            album: meta.album,
            album_artist: meta.album_artist,
            track_no: meta.track_no,
            disc_no: meta.disc_no,
            year: meta.year,
            genre: meta.genre,
            duration_ms: meta.duration_ms,
            bitrate: meta.bitrate,
            sample_rate: meta.sample_rate,
            channels: meta.channels,
            rg_track_gain: meta.rg_track_gain,
            rg_track_peak: meta.rg_track_peak,
            rg_album_gain: meta.rg_album_gain,
            rg_album_peak: meta.rg_album_peak,
            has_art: meta.has_art,
            play_count: 0,
            added_at: 0,
            favorite: false,
            lyrics: None,
        };
        db.save_track(
            &track,
            state.unwrap_or(FileState {
                size: 0,
                mtime: 0,
            }),
        );
        if existing.is_some() {
            result.updated += 1;
        } else {
            result.added += 1;
        }

        if index % 8 == 0 {
            let mut current = crate::sync::lock(progress);
            current.scanned = index + 1;
            current.current = path.to_string_lossy().to_string();
        }
    }

    result.removed = db.remove_missing();
    {
        let mut current = crate::sync::lock(progress);
        current.scanned = files.len();
        current.finished = true;
        current.current.clear();
    }
    crate::paths::log_line(&format!(
        "сканирование: файлов {}, новых {}, обновлено {}, пропущено {}, убрано {}, {} мс",
        files.len(),
        result.added,
        result.updated,
        result.skipped,
        result.removed,
        started.elapsed().as_millis()
    ));
    result
}

fn file_state(path: &Path) -> Option<FileState> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    Some(FileState {
        size: meta.len() as i64,
        mtime,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_file(name: &str, seconds: f32) -> PathBuf {
        let path = crate::model::temp_sub(&format!("tests/library/{name}"));
        let _ = std::fs::remove_file(&path);
        crate::audio::write_sine_wav(&path, seconds, 44_100).expect("wav пишется");
        path
    }

    #[test]
    fn only_audio_extensions_count() {
        assert!(is_audio(Path::new("a.mp3")));
        assert!(is_audio(Path::new("a.FLAC")));
        assert!(!is_audio(Path::new("a.txt")));
        assert!(!is_audio(Path::new("a")));
    }

    #[test]
    fn meta_has_duration_and_rate() {
        let path = sine_file("duration.wav", 1.0);
        let meta = read_meta(&path).expect("файл читается");
        assert!(
            (900..=1100).contains(&meta.duration_ms),
            "длительность {} мс",
            meta.duration_ms
        );
        assert_eq!(meta.sample_rate, Some(44_100));
        assert!(meta.bitrate.unwrap_or(0) > 0);
    }

    #[test]
    fn name_is_used_when_tags_are_empty() {
        let path = sine_file("Кошка - Пыль.wav", 0.2);
        let meta = read_meta(&path).expect("файл читается");
        assert_eq!(meta.artist, "Кошка");
        assert_eq!(meta.title, "Пыль");
    }

    #[test]
    fn scan_caches_unchanged_files() {
        let dir = crate::model::temp_sub("tests/scan");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("a.wav");
        let _ = std::fs::remove_file(&path);
        crate::audio::write_sine_wav(&path, 0.2, 44_100).expect("wav пишется");
        let db_path = crate::model::temp_sub("tests/scan.sqlite");
        let _ = std::fs::remove_file(&db_path);
        let progress = crate::sync::shared(ScanProgress::default());
        let request = ScanRequest {
            db_path: db_path.clone(),
            folders: vec![dir.clone()],
        };
        let first = scan(request.clone(), &progress);
        assert_eq!(first.added, 1, "{first:?}");
        let second = scan(request, &progress);
        assert_eq!(second.added, 0, "{second:?}");
        assert_eq!(second.skipped, 1, "{second:?}");
    }
}

#[cfg(test)]
mod clean_tests {
    use super::*;

    #[test]
    fn грязный_тег_чистится_по_имени_файла() {
        let mut meta = TrackMeta {
            title: "Negorka (SkySound.cc)".to_string(),
            artist: "Lida x Stint".to_string(),
            ..TrackMeta::default()
        };
        let path = Path::new("C:/Music/Lida x Stint - Negorka (SkySound.cc).mp3");
        clean_meta(&mut meta, path);
        assert_eq!(meta.title, "Negorka");
        assert_eq!(meta.artist, "Lida, Stint");
    }

    #[test]
    fn чистый_тег_не_трогается() {
        let mut meta = TrackMeta {
            title: "Bugatti".to_string(),
            artist: "5opka".to_string(),
            ..TrackMeta::default()
        };
        clean_meta(&mut meta, Path::new("C:/Music/Bugatti.mp3"));
        assert_eq!(meta.title, "Bugatti");
    }
}

#[cfg(test)]
mod cover_tests {
    use super::*;

    #[test]
    #[ignore]
    fn live_cover_color() {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let path = Path::new(&home).join("Music").join("Musicol").join("кошка.m4a");
        println!("файл: {} есть: {}", path.display(), path.exists());
        let tagged = lofty::read_from_path(&path);
        println!("lofty: {:?}", tagged.as_ref().map(|t| t.primary_tag().is_some()));
        let bytes = read_cover_bytes(&path);
        println!("обложка: {:?} байт", bytes.as_ref().map(|b| b.len()));
        if let Some(bytes) = bytes {
            println!("декодируется: {:?}", image::load_from_memory(&bytes).map(|i| i.width()));
            println!("цвет: {:?}", crate::decor::dominant_color(&bytes));
        }
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn clean_tag_title_kept_over_file_name() {
        // Имя файла грязное (сайт и подчёркивания), тег чистый: побеждает тег.
        let mut meta = TrackMeta {
            title: "круче чем вы без цензуры".to_string(),
            artist: "madk1d, cupsize".to_string(),
            ..TrackMeta::default()
        };
        let path = std::path::PathBuf::from(
            r"C:\music\madk1d_CUPSIZE_-_Kruche_chem_vy_bez_cenzury_(SkySound7.net).mp3",
        );
        clean_meta(&mut meta, &path);
        tidy_fields(&mut meta);
        assert_eq!(meta.title, "круче чем вы без цензуры");
    }
}

#[cfg(test)]
mod title_cleanup_tests {
    use super::*;

    #[test]
    fn artist_prefix_and_album_suffix_are_cut() {
        assert_eq!(
            crate::names::strip_leading_artist(
                "MellSher, 5opka Городские Magnum",
                "5opka, MellSher"
            ),
            "Городские Magnum"
        );
        assert_eq!(
            crate::names::strip_album_suffix("Городские Magnum, альбом 2026"),
            "Городские Magnum"
        );
    }
}
