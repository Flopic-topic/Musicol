use std::path::{Path, PathBuf};

use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::tag::ItemKey;

/// Что именно меняем в файле. `None` — поле не трогаем.
#[derive(Clone, Default)]
pub struct TagEdit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<String>,
    pub genre: Option<String>,
    pub lyrics: Option<String>,
    pub cover: Option<Vec<u8>>,
}

/// Что реально удалось записать: не каждый контейнер умеет хранить текст песни и обложку.
#[derive(Clone, Copy, Debug, Default)]
pub struct WriteReport {
    pub lyrics_saved: bool,
    pub cover_saved: bool,
}

/// Пишет теги прямо в аудиофайл (ID3v2 для MP3, Vorbis Comments для FLAC/OGG и т.д.).
pub fn write_tags(path: &Path, edit: &TagEdit) -> Result<WriteReport, String> {
    match write_tags_lofty(path, edit) {
        Ok(report) => Ok(report),
        // Файл со странным контейнером lofty не разбирает: тогда теги
        // ставит ffmpeg, он перекодирует копию потока без потерь.
        Err(error) => match write_tags_ffmpeg(path, edit) {
            Ok(report) => Ok(report),
            Err(fallback) => Err(format!("{error}; ffmpeg: {fallback}")),
        },
    }
}

/// Запасной путь через ffmpeg: перепаковывает поток и вписывает теги.
fn write_tags_ffmpeg(path: &Path, edit: &TagEdit) -> Result<WriteReport, String> {
    if !crate::net::ffmpeg_ready() {
        return Err("ffmpeg не установлен".to_string());
    }
    let stem = path
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "track".to_string());
    let extension = path
        .extension()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "mp3".to_string());
    let target = path.with_file_name(format!("{stem}.musicol-tmp.{extension}"));
    let mut command = std::process::Command::new(crate::net::ffmpeg_program());
    command.args(["-y", "-i"]).arg(path);
    let mut cover_path: Option<std::path::PathBuf> = None;
    if let Some(bytes) = &edit.cover {
        let cover = path.with_file_name(format!("{stem}.musicol-cover.jpg"));
        std::fs::write(&cover, bytes).map_err(|error| error.to_string())?;
        command.arg("-i").arg(&cover);
        cover_path = Some(cover);
    }
    command.args(["-map", "0"]);
    if cover_path.is_some() {
        command.args(["-map", "1", "-c:v", "mjpeg", "-disposition:v", "attached_pic"]);
    }
    // Цель — mp3, а внутри может лежать что угодно (часто AAC в файле .mp3):
    // тогда честно перекодируем, иначе контейнер не собрать.
    if extension.eq_ignore_ascii_case("mp3") {
        command.args(["-c:a", "libmp3lame", "-q:a", "2"]);
    } else {
        command.args(["-c:a", "copy"]);
    }
    for (key, value) in [
        ("title", &edit.title),
        ("artist", &edit.artist),
        ("album", &edit.album),
        ("album_artist", &edit.album_artist),
        ("date", &edit.year),
        ("genre", &edit.genre),
    ] {
        if let Some(value) = value {
            command.arg("-metadata").arg(format!("{key}={value}"));
        }
    }
    command.arg(&target);
    let output = command.output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&target);
        if let Some(cover) = cover_path {
            let _ = std::fs::remove_file(cover);
        }
        let text = String::from_utf8_lossy(&output.stderr);
        return Err(text
            .lines()
            .last()
            .unwrap_or("ffmpeg не справился")
            .to_string());
    }
    std::fs::rename(&target, path).map_err(|error| error.to_string())?;
    if let Some(cover) = cover_path {
        let _ = std::fs::remove_file(cover);
    }
    Ok(WriteReport {
        lyrics_saved: edit.lyrics.is_none(),
        cover_saved: edit.cover.is_some(),
    })
}

fn write_tags_lofty(path: &Path, edit: &TagEdit) -> Result<WriteReport, String> {
    let mut tagged = lofty::read_from_path(path).map_err(|e| format!("чтение: {e}"))?;

    if tagged.primary_tag_mut().is_none() {
        let tag_type = tagged.file_type().primary_tag_type();
        tagged.insert_tag(lofty::tag::Tag::new(tag_type));
    }

    let tag = tagged
        .primary_tag_mut()
        .ok_or_else(|| "формат файла не поддерживает теги".to_string())?;

    if let Some(value) = &edit.title {
        tag.set_title(value.clone());
    }
    if let Some(value) = &edit.artist {
        tag.set_artist(value.clone());
    }
    if let Some(value) = &edit.album {
        tag.set_album(value.clone());
    }
    if let Some(value) = &edit.genre {
        tag.set_genre(value.clone());
    }
    if let Some(value) = &edit.album_artist {
        if value.trim().is_empty() {
            tag.remove_key(ItemKey::AlbumArtist);
        } else {
            tag.insert_text(ItemKey::AlbumArtist, value.clone());
        }
    }
    if let Some(value) = &edit.year {
        if value.trim().is_empty() {
            tag.remove_key(ItemKey::Year);
        } else {
            tag.insert_text(ItemKey::Year, value.clone());
        }
    }
    if let Some(value) = &edit.lyrics {
        // ID3v2 хранит текст в USLT и читается как UnsyncLyrics,
        // Vorbis Comments — как LYRICS/Lyrics. Пишем оба ключа.
        if value.trim().is_empty() {
            tag.remove_key(ItemKey::Lyrics);
            tag.remove_key(ItemKey::UnsyncLyrics);
        } else {
            tag.insert_text(ItemKey::Lyrics, value.clone());
            tag.insert_text(ItemKey::UnsyncLyrics, value.clone());
        }
    }
    if let Some(bytes) = &edit.cover {
        let mime = detect_mime(bytes);
        let picture = Picture::unchecked(bytes.clone())
            .pic_type(PictureType::CoverFront)
            .mime_type(mime)
            .build();
        tag.set_picture(0, picture);
    }

    tagged
        .save_to_path(path, WriteOptions::default())
        .map_err(|e| format!("запись: {e}"))?;

    // Проверяем, что контейнер действительно сохранил текст и обложку:
    // RIFF/WAV, например, молча теряет текст песни.
    let read_back = lofty::read_from_path(path).ok();
    let tag = read_back
        .as_ref()
        .and_then(|file| file.primary_tag().or_else(|| file.first_tag()));

    let lyrics_saved = match (&edit.lyrics, tag) {
        (Some(text), Some(tag)) => {
            text.trim().is_empty()
                || tag.get_string(ItemKey::Lyrics).is_some()
                || tag.get_string(ItemKey::UnsyncLyrics).is_some()
        }
        (None, _) => true,
        _ => false,
    };
    let cover_saved = match (&edit.cover, tag) {
        (Some(_), Some(tag)) => !tag.pictures().is_empty(),
        (None, _) => true,
        _ => false,
    };

    Ok(WriteReport {
        lyrics_saved,
        cover_saved,
    })
}

pub fn detect_mime(bytes: &[u8]) -> MimeType {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        MimeType::Png
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        MimeType::Jpeg
    } else if bytes.starts_with(b"GIF8") {
        MimeType::Gif
    } else if bytes.starts_with(b"BM") {
        MimeType::Bmp
    } else {
        MimeType::Jpeg
    }
}

/// Запасной вариант: кладём обложку файлом рядом с треком.
/// Удаляет встроенные обложки из файла.
pub fn strip_cover(path: &Path) -> Result<(), String> {
    use lofty::prelude::TaggedFileExt;
    use lofty::probe::Probe;
    let mut tagged = Probe::open(path)
        .map_err(|e| e.to_string())?
        .read()
        .map_err(|e| e.to_string())?;
    let tag = if tagged.primary_tag_mut().is_some() {
        tagged.primary_tag_mut()
    } else {
        tagged.first_tag_mut()
    };
    let Some(tag) = tag else {
        return Ok(());
    };
    // remove_picture может не сработать: без счётчика это был бы вечный цикл.
    let mut guard = 0usize;
    while !tag.pictures().is_empty() && guard < 64 {
        tag.remove_picture(0);
        guard += 1;
    }
    tagged
        .save_to_path(path, lofty::config::WriteOptions::default())
        .map_err(|e| e.to_string())
}

/// Обложка пишется рядом с конкретным файлом: `<имя трека>.cover.jpg`,
/// иначе одна картинка «размазывалась» бы по всей папке.
pub fn write_cover_file(track_path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = track_path
        .parent()
        .ok_or_else(|| "нет папки у файла".to_string())?;
    let stem = track_path
        .file_stem()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "track".to_string());
    let target = dir.join(format!("{stem}.cover.jpg"));
    std::fs::write(&target, bytes).map_err(|e| e.to_string())?;
    Ok(target)
}

/// Имя персональной обложки для файла.
pub fn cover_sidecar(track_path: &Path) -> Option<PathBuf> {
    let dir = track_path.parent()?;
    let stem = track_path.file_stem()?.to_string_lossy().to_string();
    Some(dir.join(format!("{stem}.cover.jpg")))
}

#[cfg(test)]
mod tests {
    use super::*;



    #[test]
    #[ignore]
    fn title_roundtrip_on_real_file() {
        let source = std::path::Path::new(
            r"C:\Users\Ivan\Music\Musicol\madk1d_CUPSIZE_-_Kruche_chem_vy_bez_cenzury_(SkySound7.net).mp3",
        );
        if !source.exists() {
            println!("файла нет");
            return;
        }
        let dir = crate::model::temp_sub("tests/title-roundtrip");
        std::fs::create_dir_all(&dir).ok();
        let copy = dir.join("roundtrip.mp3");
        std::fs::copy(source, &copy).expect("копия");
        let before = crate::library::read_meta(&copy);
        println!(
            "до: {:?}",
            before.map(|meta| (meta.artist, meta.title))
        );
        let edit = crate::tags::TagEdit {
            artist: Some("madk1d, cupsize".to_string()),
            title: Some("круче чем вы без цензуры".to_string()),
            ..Default::default()
        };
        println!("запись: {:?}", crate::tags::write_tags(&copy, &edit));
        match crate::library::read_meta(&copy) {
            Some(meta) => println!("после: «{}» — «{}»", meta.artist, meta.title),
            None => println!("после: не читается"),
        }
        // Что лежит в самом теге:
        if let Ok(tagged) = lofty::read_from_path(&copy) {
            if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                println!(
                    "тег: title={:?} artist={:?}",
                    tag.get_string(lofty::tag::ItemKey::TrackTitle),
                    tag.get_string(lofty::tag::ItemKey::TrackArtist)
                );
            }
        }
    }

    #[test]
    #[ignore]
    fn write_tags_on_broken_container() {
        let source = std::path::Path::new(
            r"C:\Users\Ivan\Music\Musicol\Modern Talking - Cheri, Cheri Lady (Instrumental).mp3",
        );
        let dir = crate::model::temp_sub("tests/broken-tag");
        std::fs::create_dir_all(&dir).ok();
        let copy = dir.join("broken.mp3");
        std::fs::copy(source, &copy).expect("копия");
        println!("лофти: {:?}", lofty::read_from_path(&copy).map(|_| "ок"));
        let edit = crate::tags::TagEdit {
            title: Some("Зашей".to_string()),
            artist: Some("GONE.Fludd, IROH".to_string()),
            ..Default::default()
        };
        let result = crate::tags::write_tags(&copy, &edit);
        println!("запись: {result:?}");
        match crate::library::read_meta(&copy) {
            Some(meta) => println!("после: {} — {}", meta.artist, meta.title),
            None => println!("после: не читается"),
        }
    }

    #[test]
    #[ignore = "одноразовая проверка на реальном mp3"]
    fn mp3_write_check() {
        let dir = crate::model::temp_sub("tests/mp3");
        std::fs::create_dir_all(&dir).unwrap();
        // Ищем любой mp3 в Музыке (в том числе во вложенных папках); если его нет —
        // проверка пропускается, а не падает.
        fn find_mp3(dir: &std::path::Path, depth: usize) -> Option<std::path::PathBuf> {
            if depth > 3 {
                return None;
            }
            let entries = std::fs::read_dir(dir).ok()?;
            let mut folders = Vec::new();
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                if path
                    .extension()
                    .map(|extension| extension.to_string_lossy().eq_ignore_ascii_case("mp3"))
                    .unwrap_or(false)
                {
                    return Some(path);
                }
            }
            folders
                .iter()
                .find_map(|folder| find_mp3(folder, depth + 1))
        }
        let Some(source) = find_mp3(std::path::Path::new("C:/Users/Ivan/Music"), 0) else {
            println!("mp3 в Музыке не найден — проверка пропущена");
            return;
        };
        let target = dir.join("probe.mp3");
        std::fs::copy(&source, &target).unwrap();

        let edit = TagEdit {
            title: Some("Проверка".into()),
            lyrics: Some("[00:01.00]строка".into()),
            ..Default::default()
        };
        let report = write_tags(&target, &edit).expect("write mp3");
        assert!(report.lyrics_saved, "mp3 должен сохранять текст");

        let read = lofty::read_from_path(&target).expect("read");
        let tag = read.primary_tag().expect("tag");
        assert_eq!(tag.title().as_deref(), Some("Проверка"));
        assert!(
            tag.get_string(ItemKey::Lyrics).is_some()
                || tag.get_string(ItemKey::UnsyncLyrics).is_some()
        );
        println!("mp3 ok: {}", source.display());
    }

    #[test]
    fn writes_tags_into_wav_and_reads_them_back() {
        let dir = crate::model::temp_sub("tests/tags");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tagged.wav");
        let _ = crate::audio::write_sine_wav(&path, 0.2, 44_100);

        let edit = TagEdit {
            title: Some("Заголовок".into()),
            artist: Some("Артист".into()),
            album: Some("Альбом".into()),
            lyrics: Some("Текст песни".into()),
            ..Default::default()
        };
        let report = write_tags(&path, &edit).expect("write");

        let read = lofty::read_from_path(&path).expect("read back");
        let tag = read.primary_tag().expect("tag");
        assert_eq!(tag.title().as_deref(), Some("Заголовок"));
        assert_eq!(tag.artist().as_deref(), Some("Артист"));
        assert_eq!(tag.album().as_deref(), Some("Альбом"));
        let lyrics_saved = tag.get_string(ItemKey::Lyrics)
            .or_else(|| tag.get_string(ItemKey::UnsyncLyrics))
            .is_some();
        assert_eq!(report.lyrics_saved, lyrics_saved, "отчёт должен совпадать с реальностью");
    }


}

#[cfg(test)]
mod mime_tests {
    use super::*;

    #[test]
    fn detects_png_and_jpeg() {
        assert!(matches!(
            detect_mime(&[0x89, b'P', b'N', b'G', 0x0D]),
            MimeType::Png
        ));
        assert!(matches!(detect_mime(&[0xFF, 0xD8, 0xFF]), MimeType::Jpeg));
    }

    #[test]
    fn unknown_bytes_fall_back_to_jpeg() {
        // Неизвестный формат считаем jpeg: это безопасный вариант для тегов.
        assert!(matches!(detect_mime(b"xxxx"), MimeType::Jpeg));
    }
}

