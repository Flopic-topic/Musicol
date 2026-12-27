//! Сеть: сведения о треке и запись тегов.

use super::*;

/// Совпадает ли имя исполнителя с искомым (одно входит в другое).
/// Совпадает ли хоть один исполнитель: «5opka MellSher» и «MellSher, 5opka» —
/// это один и тот же список авторов, записанный в разном порядке.
pub fn artists_overlap(found: &str, wanted: &str) -> bool {
    let tokens = |value: &str| -> Vec<String> {
        value
            .to_lowercase()
            .split(|symbol: char| !symbol.is_alphanumeric())
            .filter(|word| word.chars().count() >= 3)
            .map(|word| word.to_string())
            .collect()
    };
    let left = tokens(found);
    let right = tokens(wanted);
    !left.is_empty() && left.iter().any(|word| right.contains(word))
}

pub fn artist_matches(found: &str, wanted: &str) -> bool {
    let found = musicol_core::names::clean_text(found).to_lowercase();
    let wanted = musicol_core::names::clean_text(wanted).to_lowercase();
    if found.is_empty() || wanted.is_empty() {
        return false;
    }
    found.contains(&wanted) || wanted.contains(&found)
}

/// Сведения о треке: Deezer, iTunes и MusicBrainz параллельно, с общим бюджетом.
pub fn metadata_options_for(
    query: &Query,
    sources: Sources,
    budget: Duration,
) -> Vec<TrackCandidate> {
    if query.is_empty() {
        return Vec::new();
    }
    let (sender, receiver) = channel();
    let started = Instant::now();
    let mut running = 0;

    if sources.deezer {
        let query = query.clone();
        spawn(&sender, "Deezer", move || deezer_tracks(&query, 10));
        running += 1;
    }
    if sources.itunes {
        let query = query.clone();
        spawn(&sender, "iTunes", move || itunes_tracks(&query, 10));
        running += 1;
    }
    if sources.musicbrainz {
        let query = query.clone();
        spawn(&sender, "MusicBrainz", move || musicbrainz_tracks(&query, 10));
        running += 1;
    }
    if musicol_core::cookies::has_token("yandex") {
        let query = query.clone();
        spawn(&sender, "Яндекс", move || yandex_tracks(&query, 10));
        running += 1;
    }
    {
        let query = query.clone();
        spawn(&sender, "YouTube", move || youtube_tracks(&query, 5));
        running += 1;
    }
    if running == 0 {
        return Vec::new();
    }

    let mut found: Vec<TrackCandidate> = Vec::new();
    while running > 0 {
        let left = budget.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        match receiver.recv_timeout(left.min(Duration::from_millis(300))) {
            Ok((_, list)) => {
                running -= 1;
                for candidate in list {
                    let duplicate = found.iter().any(|existing| {
                        existing.title.eq_ignore_ascii_case(&candidate.title)
                            && existing.artist.eq_ignore_ascii_case(&candidate.artist)
                    });
                    if !duplicate {
                        found.push(candidate);
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    found.sort_by_key(|candidate| {
        -relevance(
            &format!("{} {}", query.artist, query.title),
            &candidate.title,
            &candidate.artist,
        )
    });
    musicol_core::paths::log_line(&format!(
        "поиск трека: вариантов {} за {} мс",
        found.len(),
        started.elapsed().as_millis()
    ));
    found
}

pub fn deezer_tracks(query: &Query, limit: usize) -> Vec<TrackCandidate> {
    let variant = format!("{} {}", query.artist, query.title);
    let url = format!(
        "https://api.deezer.com/search?q={}&limit={}",
        escape(variant.trim()),
        limit.max(1)
    );
    match fetch_json(&url) {
        Some(json) => deezer_tracks_json(&json),
        None => Vec::new(),
    }
}

pub fn deezer_tracks_json(json: &Value) -> Vec<TrackCandidate> {
    let Some(items) = json.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let title = item.get("title").and_then(Value::as_str)?;
            let artist = item
                .get("artist")
                .and_then(|artist| artist.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let album = item
                .get("album")
                .and_then(|album| album.get("title"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some(TrackCandidate {
                source: "Deezer".to_string(),
                artist: artist.to_string(),
                title: title.to_string(),
                album: album.to_string(),
                year: year_of(
                    item.get("album")
                        .and_then(|album| album.get("release_date"))
                        .and_then(Value::as_str),
                ),
                duration_ms: item
                    .get("duration")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    * 1000,
                url: item
                    .get("link")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

pub fn itunes_tracks(query: &Query, limit: usize) -> Vec<TrackCandidate> {
    let variant = format!("{} {}", query.artist, query.title);
    let url = format!(
        "https://itunes.apple.com/search?term={}&entity=song&limit={}",
        escape(variant.trim()),
        limit.max(1)
    );
    match fetch_json(&url) {
        Some(json) => itunes_tracks_json(&json),
        None => Vec::new(),
    }
}

pub fn itunes_tracks_json(json: &Value) -> Vec<TrackCandidate> {
    let Some(items) = json.get("results").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let title = item.get("trackName").and_then(Value::as_str)?;
            Some(TrackCandidate {
                source: "iTunes".to_string(),
                artist: item
                    .get("artistName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                title: title.to_string(),
                album: item
                    .get("collectionName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                year: year_of(item.get("releaseDate").and_then(Value::as_str)),
                duration_ms: item
                    .get("trackTimeMillis")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                url: item
                    .get("trackViewUrl")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

pub fn musicbrainz_tracks(query: &Query, limit: usize) -> Vec<TrackCandidate> {
    let variant = format!("{} {}", query.artist, query.title);
    let url = format!(
        "https://musicbrainz.org/ws/2/recording/?query={}&fmt=json&limit={}",
        escape(variant.trim()),
        limit.max(1)
    );
    match fetch_json_with(&url, Duration::from_secs(4)) {
        Some(json) => musicbrainz_tracks_json(&json),
        None => Vec::new(),
    }
}

pub fn musicbrainz_tracks_json(json: &Value) -> Vec<TrackCandidate> {
    let Some(items) = json.get("recordings").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let title = item.get("title").and_then(Value::as_str)?;
            let artist = item
                .get("artist-credit")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|credit| credit.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let album = item
                .get("releases")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|release| release.get("title"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some(TrackCandidate {
                source: "MusicBrainz".to_string(),
                artist: artist.to_string(),
                title: title.to_string(),
                album: album.to_string(),
                year: year_of(
                    item.get("releases")
                        .and_then(Value::as_array)
                        .and_then(|list| list.first())
                        .and_then(|release| release.get("date"))
                        .and_then(Value::as_str),
                ),
                duration_ms: item.get("length").and_then(Value::as_u64).unwrap_or(0),
                url: String::new(),
            })
        })
        .collect()
}

/// Подтягивает к файлу название, автора, альбом и обложку с площадок и пишет их в теги.
/// Возвращает короткое описание того, что удалось.
pub fn repair_file(track: &Track, sources: Sources, budget: Duration) -> Result<String, String> {
    let query = make_query(track);
    if query.title.trim().is_empty() {
        return Err("у файла нет названия — искать нечего".to_string());
    }
    let mut edit = musicol_core::tags::TagEdit::default();
    let mut what = Vec::new();

    if let Some(candidate) = metadata_options_for(&query, sources, budget)
        .into_iter()
        .find(|candidate| {
            !candidate.artist.trim().is_empty()
                && (query.artist.trim().is_empty() || artist_matches(&candidate.artist, &query.artist))
        })
    {
        if track.artist.trim().is_empty() && !candidate.artist.trim().is_empty() {
            edit.artist = Some(candidate.artist.clone());
            what.push(format!("автор «{}»", candidate.artist));
        }
        if track.album.trim().is_empty() && !candidate.album.trim().is_empty() {
            edit.album = Some(candidate.album.clone());
            what.push(format!("альбом «{}»", candidate.album));
        }
    }

    if !track.has_art {
        let covers = cover_options(&query, sources, 4);
        for candidate in covers.iter().take(3) {
            if let Some(bytes) = download_bytes(&candidate.url) {
                if bytes.len() > 1024 {
                    edit.cover = Some(bytes);
                    what.push(format!("обложка ({})", candidate.source));
                    break;
                }
            }
        }
    }

    if what.is_empty() {
        return Err("ничего нового не нашлось".to_string());
    }
    musicol_core::tags::write_tags(&track.path, &edit).map(|_| what.join(", ")).map_err(|error| error)
}

/// Почему-то найденный трек так назван: убираем канал и служебные хвосты.
pub fn clean_channel(value: &str) -> String {
    let mut text = value.trim().to_string();
    for suffix in [" - Topic", " Topic", "VEVO", " Official", " Official Audio"] {
        if let Some(stripped) = text.strip_suffix(suffix) {
            text = stripped.trim().to_string();
        }
    }
    text
}

pub fn media_info_json(json: &Value) -> Option<MediaInfo> {
    let item = match json.get("entries").and_then(Value::as_array) {
        Some(entries) => entries.first()?,
        None => json,
    };
    let title = item.get("title").and_then(Value::as_str)?.to_string();
    let artist = item
        .get("uploader")
        .and_then(Value::as_str)
        .or_else(|| item.get("channel").and_then(Value::as_str))
        .or_else(|| item.get("artists").and_then(Value::as_array).and_then(|list| list.first()).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string();
    let thumbnail = item
        .get("thumbnails")
        .and_then(Value::as_array)
        .and_then(|list| {
            let mut best: Option<(bool, u64, String)> = None;
            for entry in list {
                let Some(url) = entry.get("url").and_then(Value::as_str) else {
                    continue;
                };
                // Контейнеры тегов дружат с jpg и png, webp лучше не писать.
                let common = url.ends_with(".jpg") || url.ends_with(".jpeg") || url.ends_with(".png");
                let width = entry.get("width").and_then(Value::as_u64).unwrap_or(0);
                let better = match &best {
                    None => true,
                    Some((best_common, best_width, _)) => {
                        (common && !best_common) || (common == *best_common && width > *best_width)
                    }
                };
                if better {
                    best = Some((common, width, url.to_string()));
                }
            }
            best.map(|(_, _, url)| url)
        })
        .or_else(|| {
            item.get("thumbnail")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    Some(MediaInfo {
        title,
        artist: clean_channel(&artist),
        thumbnail,
    })
}

/// Сведения о ролике через yt-dlp: название, канал и адрес превью.
pub fn media_info(source: &str) -> Option<MediaInfo> {
    let ytdlp = ensure_ytdlp().ok()?;
    let output = ytdlp_command(&ytdlp)
        .args([
            "--encoding",
            "utf-8",
            "--dump-single-json",
            "--no-warnings",
            "--no-playlist",
            "--socket-timeout",
            "10",
            source,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let json = serde_json::from_slice::<Value>(&output.stdout).ok()?;
    media_info_json(&json)
}

/// Дописывает альбом и год: у скачанного с YouTube их обычно нет,
/// а на площадках они есть. Берём только уверенное совпадение по автору
/// и длительности, иначе остаётся как было.
pub fn fill_album(path: &std::path::Path, actual_s: f64) {
    let Some(meta) = musicol_core::library::read_meta(path) else {
        return;
    };
    if !meta.album.trim().is_empty() || meta.artist.trim().is_empty() {
        return;
    }
    let query = Query::with_duration(&meta.artist, &meta.title, (actual_s * 1000.0) as u64);
    let sources = Sources {
        itunes: true,
        deezer: true,
        musicbrainz: true,
    };
    let found = metadata_options_for(&query, sources, Duration::from_secs(6));
    let best = found.into_iter().find(|candidate| {
        !candidate.album.trim().is_empty()
            && artist_matches(&candidate.artist, &query.artist)
            && (candidate.duration_ms == 0
                || candidate.duration_ms.abs_diff(query.duration_ms) <= 5_000)
    });
    let Some(candidate) = best else {
        return;
    };
    let edit = musicol_core::tags::TagEdit {
        album: Some(candidate.album.clone()),
        year: Some(candidate.year.clone()).filter(|value| value.len() == 4),
        ..Default::default()
    };
    match musicol_core::tags::write_tags(path, &edit) {
        Ok(_) => musicol_core::paths::log_line(&format!(
            "скачивание: альбом «{}» найден на площадке",
            candidate.album
        )),
        Err(error) => musicol_core::paths::log_line(&format!("скачивание: альбом не записался: {error}")),
    }
}


/// Дописывает теги и обложку файлу, который скачало расширение.
/// Сведения берутся из имени файла, обложка — из открытых каталогов (iTunes, Deezer, MusicBrainz).
pub fn tag_external_file(path: &std::path::Path) -> Result<String, String> {
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    let parts = musicol_core::names::parse(stem);
    let title = if parts.title.trim().is_empty() {
        stem.trim().to_string()
    } else {
        parts.title.trim().to_string()
    };
    let artist = parts.artist.trim().to_string();
    let cover = if artist.is_empty() {
        None
    } else {
        let query = Query::new(&artist, &title);
        let sources = Sources {
            itunes: true,
            deezer: true,
            musicbrainz: true,
        };
        let candidates = crate::net::cover_options(&query, sources, 3);
        crate::net::pick_cover(&candidates, Duration::from_secs(5)).map(|(_, bytes)| bytes)
    };
    let edit = musicol_core::tags::TagEdit {
        title: Some(title.clone()),
        artist: Some(artist.clone()).filter(|value| !value.trim().is_empty()),
        cover,
        ..Default::default()
    };
    musicol_core::tags::write_tags(path, &edit).map_err(|error| error.to_string())?;
    Ok(format!("{artist} — {title}"))
}

/// Записывает в скачанный файл название, автора и обложку с площадки.
pub fn embed_download_metadata(path: &std::path::Path, source: &str) {
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    let stem_parts = musicol_core::names::parse(stem);
    let info = media_info(source);
    if info.is_none() {
        musicol_core::paths::log_line("скачивание: сведения о ролике не получены");
    }
    let info_title = info.as_ref().map(|info| info.title.as_str()).unwrap_or_default();
    let info_artist = info.as_ref().map(|info| info.artist.as_str()).unwrap_or_default();
    let mut cover_url = info.as_ref().and_then(|info| info.thumbnail.clone());
    let parts = musicol_core::names::parse(info_title);
    let mut title = if parts.title.trim().is_empty() {
        if info_title.trim().is_empty() {
            if stem_parts.title.trim().is_empty() {
                stem.trim().to_string()
            } else {
                stem_parts.title.trim().to_string()
            }
        } else {
            info_title.trim().to_string()
        }
    } else {
        parts.title.trim().to_string()
    };
    let mut artist = if parts.artist.trim().is_empty() {
        info_artist.trim().to_string()
    } else {
        parts.artist.trim().to_string()
    };
    if artist.trim().is_empty() {
        artist = stem_parts.artist.trim().to_string();
    }
    // SoundCloud: если имя файла не разобралось на «автор — название»,
    // берём подпись со страницы трека.
    if source.to_lowercase().contains("soundcloud.com") && stem_parts.artist.trim().is_empty() {
        if let Some((page_artist, page_title)) = soundcloud_page_meta(source) {
            if !page_artist.trim().is_empty() {
                artist = page_artist;
            }
            if !page_title.trim().is_empty() {
                title = page_title;
            }
            musicol_core::paths::log_line(&format!(
                "скачивание: сведения SoundCloud со страницы («{artist} — {title}»)"
            ));
        }
        if cover_url.is_none() {
            cover_url = soundcloud_cover_from_url(source).map(|cover| cover.url);
        }
    }
    let cover = cover_url
        .as_deref()
        .and_then(download_bytes)
        .filter(|bytes| bytes.len() > 1024);
    let has_cover = cover.is_some();
    let edit = musicol_core::tags::TagEdit {
        title: Some(title.clone()).filter(|value| !value.trim().is_empty()),
        artist: Some(artist.clone()).filter(|value| !value.trim().is_empty()),
        cover,
        ..Default::default()
    };
    match musicol_core::tags::write_tags(path, &edit) {
        Ok(report) => musicol_core::paths::log_line(&format!(
            "скачивание: теги записаны («{artist} — {title}», обложка {})",
            if has_cover && report.cover_saved { "есть" } else { "нет" }
        )),
        Err(error) => musicol_core::paths::log_line(&format!("скачивание: теги не записались: {error}")),
    }
}
