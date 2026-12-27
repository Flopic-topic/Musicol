//! Сеть: yt-dlp, ffmpeg и очередь скачивания.

use super::*;

/// Куда ставится yt-dlp: рядом с данными пользователя, а не в системные папки.
pub fn ytdlp_path() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Musicol")
        .join("yt-dlp.exe")
}

/// Ссылка это или поисковый запрос.
pub fn is_link(target: &str) -> bool {
    let text = target.trim().to_lowercase();
    text.starts_with("http://") || text.starts_with("https://")
}

/// Команда yt-dlp: скрытое окно и системный прокси, если он включён.
pub fn ytdlp_command(program: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    if let Some(proxy) = system_proxy() {
        command.args(["--proxy", &proxy]);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

pub fn hidden(program: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Находит или скачивает yt-dlp. Сначала смотрит рядом с приложением.
pub fn ensure_ytdlp() -> Result<std::path::PathBuf, String> {
    let target = ytdlp_path();
    if target.is_file() {
        return Ok(target);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let nearby = dir.join("yt-dlp.exe");
            if nearby.is_file() {
                return Ok(nearby);
            }
        }
    }
    let Some(bytes) = download_bytes_limit(
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
        96 * 1024 * 1024,
    ) else {
        return Err("не удалось скачать yt-dlp".to_string());
    };
    let sums = fetch_text("https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS");
    let expected = sums
        .as_deref()
        .and_then(|text| checksum_for(text, "yt-dlp.exe"))
        .map(str::to_string);
    check_download(&bytes, expected, "yt-dlp")?;
    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&target, bytes).map_err(|error| error.to_string())?;
    musicol_core::paths::log_line(&format!("yt-dlp скачан: {}", target.display()));
    Ok(target)
}

/// Самый свежий аудиофайл в папке: запасной способ узнать, что скачалось.
pub fn newest_audio(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()?.filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()).map(|value| {
            ["mp3", "m4a", "opus", "webm", "ogg", "flac"].contains(&value.to_lowercase().as_str())
        }) != Some(true)
        {
            continue;
        }
        let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
        if best.as_ref().map(|(time, _)| modified > *time).unwrap_or(true) {
            best = Some((modified, path));
        }
    }
    best.map(|(_, path)| path)
}

/// Длительность оригинала по ссылке или поисковому запросу, секунды.
/// Поиск отдаёт обёртку плейлиста, поэтому смотрим и внутрь неё.
pub fn source_duration(ytdlp: &std::path::Path, target: &str) -> Option<f64> {
    let output = hidden(ytdlp)
        .args(["--dump-single-json", "--no-playlist", "--no-warnings", target])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let json: Value = serde_json::from_str(text.trim()).ok()?;
    if let Some(duration) = json.get("duration").and_then(Value::as_f64) {
        return Some(duration);
    }
    json.get("entries")
        .and_then(Value::as_array)
        .and_then(|entries| entries.first())
        .and_then(|entry| entry.get("duration"))
        .and_then(Value::as_f64)
}

/// Есть ли ffmpeg: без него yt-dlp не умеет перекодировать в mp3,
/// и тогда трек сохраняется в исходном контейнере (m4a).
pub fn ffmpeg_available() -> bool {
    return musicol_core::ffmpeg::ready();
    #[allow(unreachable_code)]
    hidden(&ffmpeg_program())
        .arg("-version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Куда ставится ffmpeg: рядом с yt-dlp, в данных пользователя.
pub fn ffmpeg_dir() -> std::path::PathBuf {
    ytdlp_path()
        .parent()
        .map(|dir| dir.join("ffmpeg"))
        .unwrap_or_else(|| std::env::temp_dir().join("musicol-ffmpeg"))
}

/// Готов ли ffmpeg: свой скачанный или системный.
pub fn ffmpeg_ready() -> bool {
    ffmpeg_available()
}

/// Чем пользуемся: своим ffmpeg, если он уже скачан, иначе тем, что в системе.
pub fn ffmpeg_program() -> std::path::PathBuf {
    let own = ffmpeg_dir().join("ffmpeg.exe");
    if own.exists() {
        own
    } else {
        std::path::PathBuf::from("ffmpeg")
    }
}

/// Скачивает ffmpeg и ffprobe один раз: без них скачанное нельзя перевести в mp3
/// и записать теги. Сжатые архивы небольшие, кладём рядом с yt-dlp.
pub fn ensure_ffmpeg() -> Result<std::path::PathBuf, String> {
    let dir = ffmpeg_dir();
    let ffmpeg = dir.join("ffmpeg.exe");
    let ffprobe = dir.join("ffprobe.exe");
    if ffmpeg.exists() && ffprobe.exists() {
        return Ok(dir);
    }
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let archives = [
        (
            "ffmpeg.exe",
            "ffmpeg-win32-x64.gz",
            "https://github.com/eugeneware/ffmpeg-static/releases/latest/download/ffmpeg-win32-x64.gz",
        ),
        (
            "ffprobe.exe",
            "ffprobe-win32-x64.gz",
            "https://github.com/eugeneware/ffmpeg-static/releases/latest/download/ffprobe-win32-x64.gz",
        ),
    ];
    for (name, asset, url) in archives {
        let target = dir.join(name);
        if target.exists() {
            continue;
        }
        musicol_core::paths::log_line(&format!("скачивание ffmpeg: {name}"));
        let Some(bytes) = download_bytes_limit(url, 96 * 1024 * 1024) else {
            return Err("не удалось скачать ffmpeg".to_string());
        };
        let expected = github_asset_digest("eugeneware/ffmpeg-static", asset);
        check_download(&bytes, expected, asset)?;
        let mut decoder = flate2::read::GzDecoder::new(bytes.as_slice());
        let mut unpacked = Vec::new();
        std::io::Read::read_to_end(&mut decoder, &mut unpacked)
            .map_err(|error| format!("распаковка {name}: {error}"))?;
        std::fs::write(&target, &unpacked).map_err(|error| error.to_string())?;
    }
    musicol_core::paths::log_line(&format!("ffmpeg готов: {}", dir.display()));
    Ok(dir)
}

/// Скачивает трек и проверяет, что длительность совпала с оригиналом.
/// Расхождение больше допуска означает, что пришёл перезалив, — файл не принимается.
/// Сколько процентов скачано у текущей загрузки.
pub static DOWNLOAD_PROGRESS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn download_progress() -> u8 {
    DOWNLOAD_PROGRESS.load(std::sync::atomic::Ordering::SeqCst)
}

/// Достаёт процент из строки прогресса yt-dlp: `[download]  42.3% of 3.1MiB`.
pub fn parse_progress_line(line: &str) -> Option<u8> {
    let percent = line.find('%')?;
    let before = &line[..percent];
    let token = before.split_whitespace().last()?;
    let value: f32 = token.parse().ok()?;
    Some(value.clamp(0.0, 100.0) as u8)
}

/// Насколько найденный вариант похож на запрос: слова в канале важнее, чем в названии.
pub fn relevance(query: &str, title: &str, author: &str) -> i32 {
    let words: Vec<String> = query
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| word.chars().count() > 1)
        .map(str::to_string)
        .collect();
    if words.is_empty() {
        return 0;
    }
    let title = title.to_lowercase();
    let author = author.to_lowercase();
    let mut score = 0;
    for word in &words {
        if author.contains(word.as_str()) {
            score += 3;
        }
        if title.contains(word.as_str()) {
            score += 2;
        }
    }
    if words.iter().all(|word| title.contains(word.as_str())) {
        score += 5;
    }
    score
}

/// Яндекс.Музыка: треки по токену аккаунта, с обложками.
pub fn yandex_search_options(query: &str, token: &str, limit: usize) -> Result<Vec<DownloadOption>, String> {
    let url = format!(
        "https://api.music.yandex.net/search?text={}&type=track&page=0",
        escape(query.trim())
    );
    let body = browser_get(&url, Some(&format!("OAuth {}", token.trim())))?;
    let json: Value = serde_json::from_str(&body).map_err(|error| error.to_string())?;
    Ok(yandex_options_json(&json, limit))
}

pub fn yandex_options_json(json: &Value, limit: usize) -> Vec<DownloadOption> {
    let Some(items) = json
        .get("result")
        .and_then(|result| result.get("tracks"))
        .and_then(|tracks| tracks.get("results"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .take(limit.max(1))
        .filter_map(|item| {
            let title = item.get("title").and_then(Value::as_str)?;
            let artist = item
                .get("artists")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|artist| artist.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let duration_s = item
                .get("durationMs")
                .and_then(Value::as_u64)
                .unwrap_or(0) as f64
                / 1000.0;
            let thumbnail = item
                .get("albums")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|album| album.get("coverUri"))
                .and_then(Value::as_str)
                .map(|uri| format!("https://{}", uri.replace("%%", "400x400")));
            let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
            let date = item
                .pointer("/albums/0/releaseDate")
                .or_else(|| item.get("releaseDate"))
                .and_then(Value::as_str)
                .map(normalize_date)
                .unwrap_or_default();
            Some(DownloadOption {
                platform: Platform::Yandex,
                url: format!("https://music.yandex.ru/track/{id}"),
                title: title.to_string(),
                uploader: artist.to_string(),
                date,
                duration_s,
                thumbnail,
            })
        })
        .collect()
}

/// Ищет варианты сразу на YouTube и SoundCloud: площадки не мешают друг другу.
pub fn search_everything(query: &str, limit: usize, budget: Duration) -> DownloadSearch {
    let query = query.trim().to_string();
    if query.is_empty() {
        return DownloadSearch {
            options: Vec::new(),
            error: None,
            soundcloud_failed: false,
            yandex_failed: false,
            yandex_missing: false,
        };
    }
    let (sender, receiver) = channel();
    let started = Instant::now();
    let mut running = 0usize;

    {
        let sender = sender.clone();
        let query = query.clone();
        std::thread::Builder::new()
            .name("musicol-search-yt".into())
            .spawn(move || {
                let Ok(found) = search_platform_result(&query, Platform::Youtube, limit) else {
                    let _ = sender.send((0usize, false, Vec::new()));
                    return;
                };
                let _ = sender.send((0usize, true, found));
            })
            .ok();
        running += 1;
    }
    {
        let sender = sender.clone();
        let query = query.clone();
        std::thread::Builder::new()
            .name("musicol-search-sc".into())
            .spawn(move || {
                let Ok(found) = search_platform_result(&query, Platform::Soundcloud, limit) else {
                    let _ = sender.send((1usize, false, Vec::new()));
                    return;
                };
                let _ = sender.send((1usize, true, found));
            })
            .ok();
        running += 1;
    }
    let yandex_token = musicol_core::cookies::load_token("yandex");
    let yandex_missing = yandex_token.is_none();
    if let Some(token) = yandex_token {
        let sender = sender.clone();
        let query = query.clone();
        std::thread::Builder::new()
            .name("musicol-search-ya".into())
            .spawn(move || {
                match yandex_search_options(&query, &token, limit) {
                    Ok(found) => {
                        let _ = sender.send((2usize, true, found));
                    }
                    Err(error) => {
                        musicol_core::paths::log_line(&format!("поиск Яндекс.Музыки: {error}"));
                        let _ = sender.send((2usize, false, Vec::new()));
                    }
                }
            })
            .ok();
        running += 1;
    }

    let mut youtube: Vec<DownloadOption> = Vec::new();
    let mut soundcloud: Vec<DownloadOption> = Vec::new();
    let mut yandex: Vec<DownloadOption> = Vec::new();
    let mut soundcloud_failed = false;
    let mut yandex_failed = false;
    while running > 0 {
        let left = budget.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        match receiver.recv_timeout(left.min(Duration::from_millis(200))) {
            Ok((source, ok, list)) => {
                running -= 1;
                match source {
                    0 => youtube = list,
                    1 => {
                        soundcloud_failed = !ok;
                        soundcloud = list;
                    }
                    _ => {
                        yandex_failed = !ok;
                        yandex = list;
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    musicol_core::paths::log_line(&format!(
        "поиск скачивания: YouTube {}, SoundCloud {}, Яндекс {} за {} мс",
        youtube.len(),
        soundcloud.len(),
        yandex.len(),
        started.elapsed().as_millis()
    ));
    // Порядок: сначала то, что можно скачать (YouTube, SoundCloud), потом Яндекс для справки.
    youtube.sort_by_key(|option| -relevance(&query, &option.title, &option.uploader));
    yandex.sort_by_key(|option| -relevance(&query, &option.title, &option.uploader));
    soundcloud.sort_by_key(|option| -relevance(&query, &option.title, &option.uploader));
    youtube.extend(soundcloud);
    youtube.extend(yandex);
    DownloadSearch {
        options: youtube,
        error: None,
        soundcloud_failed,
        yandex_failed,
        yandex_missing,
    }
}

/// Треки чужого плейлиста по ссылке: SoundCloud set, плейлист YouTube или Яндекс.Музыки.
pub fn playlist_options(url: &str) -> Vec<DownloadOption> {
    let url = url.trim();
    if !is_link(url) {
        return Vec::new();
    }
    if url.to_lowercase().contains("music.yandex") {
        let found = yandex_playlist_options(url, 300);
        musicol_core::paths::log_line(&format!("плейлист Яндекс: треков {}", found.len()));
        return found;
    }
    let Ok(ytdlp) = ensure_ytdlp() else {
        return Vec::new();
    };
    let output = ytdlp_command(&ytdlp)
        .args([
            "--dump-single-json",
            "--flat-playlist",
            "--no-warnings",
            "--socket-timeout",
            "10",
            "--playlist-end",
            "200",
            url,
        ])
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        musicol_core::paths::log_line(&format!(
            "плейлист: {}",
            error.lines().last().unwrap_or("ошибка")
        ));
        return Vec::new();
    }
    let platform = if url.to_lowercase().contains("soundcloud") {
        Platform::Soundcloud
    } else {
        Platform::Youtube
    };
    let found = serde_json::from_slice::<Value>(&output.stdout)
        .map(|json| parse_platform_json(&json, platform))
        .unwrap_or_default();
    musicol_core::paths::log_line(&format!("плейлист: треков {}", found.len()));
    found
}

/// Путь к плейлисту Яндекс.Музыки в их API по ссылке из адресной строки.
pub fn yandex_playlist_path(url: &str) -> Option<String> {
    let after_domain = url.split("music.yandex.").nth(1)?;
    // Отрезаем зону (ru, by, kz), параметры и хвосты.
    let path = after_domain.split('/').skip(1).collect::<Vec<_>>().join("/");
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let path = path.trim_matches('/');
    let mut parts = path.split('/');
    match parts.next()? {
        "playlists" => Some(format!("playlists/{}", parts.next()?)),
        "users" => {
            let login = parts.next()?;
            if parts.next()? != "playlists" {
                return None;
            }
            let kind = parts.next()?;
            Some(format!("users/{login}/playlists/{kind}"))
        }
        _ => None,
    }
}

/// Треки плейлиста Яндекс.Музыки: нужен вход в аккаунт, зато без yt-dlp.
pub fn yandex_playlist_options(url: &str, limit: usize) -> Vec<DownloadOption> {
    let Some(token) = musicol_core::cookies::load_token("yandex") else {
        musicol_core::paths::log_line("плейлист Яндекс: нужен вход в аккаунт");
        return Vec::new();
    };
    let Some(path) = yandex_playlist_path(url) else {
        musicol_core::paths::log_line("плейлист Яндекс: не понял ссылку");
        return Vec::new();
    };
    let api = format!("https://api.music.yandex.net/{path}");
    let Ok(body) = browser_get(&api, Some(&format!("OAuth {}", token.trim()))) else {
        musicol_core::paths::log_line("плейлист Яндекс: сервер не ответил");
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<Value>(&body) else {
        return Vec::new();
    };
    let mut found = yandex_playlist_json(&json, limit);
    if found.is_empty() {
        // Для ссылок вида /playlists/<uuid> треки лежат в контейнере плейлиста.
        if let Some(container) = json.pointer("/result/playlist").cloned() {
            found = yandex_playlist_json(&container, limit);
        }
    }
    found
}

pub fn yandex_playlist_json(json: &Value, limit: usize) -> Vec<DownloadOption> {
    let tracks = json
        .pointer("/result/tracks")
        .or_else(|| json.pointer("/tracks"))
        .and_then(Value::as_array);
    let Some(tracks) = tracks else {
        return Vec::new();
    };
    tracks
        .iter()
        .filter_map(|item| {
            let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
            let title = item.get("title").and_then(Value::as_str).unwrap_or_default();
            if title.is_empty() {
                return None;
            }
            let artist = item
                .get("artists")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let seconds = item.get("durationMs").and_then(Value::as_u64).unwrap_or(0) as f64 / 1000.0;
            let mut option = DownloadOption::new(
                Platform::Yandex,
                format!("https://music.yandex.ru/track/{id}"),
                format!("{artist} — {title}"),
                seconds,
            );
            option.uploader = artist;
            option.date = item
                .pointer("/albums/0/releaseDate")
                .or_else(|| item.get("releaseDate"))
                .and_then(Value::as_str)
                .map(normalize_date)
                .unwrap_or_default();
            option.thumbnail = item
                .pointer("/coverUri")
                .and_then(Value::as_str)
                .map(|cover| format!("https://{}", cover.replace("%%", "200x200")));
            Some(option)
        })
        .take(limit)
        .collect()
}

/// Ищет варианты на площадке через yt-dlp: один вызов, без скачивания.
pub fn search_platform(query: &str, platform: Platform, limit: usize) -> Vec<DownloadOption> {
    search_platform_result(query, platform, limit).unwrap_or_default()
}

/// То же, но с отличием «ничего не нашлось» от «площадка не ответила».
pub fn search_platform_result(
    query: &str,
    platform: Platform,
    limit: usize,
) -> Result<Vec<DownloadOption>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let ytdlp = ensure_ytdlp()?;
    let target = format!("{}{}:{}", platform.prefix(), limit.max(1), query);
    // Без `--flat-playlist`: в плоском списке yt-dlp не отдаёт дату выхода видео.
    // `--ignore-errors` пропускает недоступные ролики (DRM на SoundCloud), иначе один
    // такой результат обрывает весь поиск.
    let output = ytdlp_command(&ytdlp)
        .args([
            "--dump-single-json",
            "--ignore-errors",
            "--no-playlist",
            "--no-warnings",
            "--socket-timeout",
            "10",
            &target,
        ])
        .output();
    let output = output.map_err(|error| error.to_string())?;
    // С `--ignore-errors` yt-dlp печатает JSON с годными результатами, но выходит
    // с кодом 1, если часть роликов (DRM на SoundCloud) не разобралась.
    let found = serde_json::from_slice::<Value>(&output.stdout)
        .ok()
        .map(|json| parse_platform_json(&json, platform))
        .filter(|found| output.status.success() || !found.is_empty());
    let Some(found) = found else {
        let error = String::from_utf8_lossy(&output.stderr);
        let error = error.lines().last().unwrap_or("ошибка").to_string();
        musicol_core::paths::log_line(&format!("поиск на {}: {error}", platform.name()));
        return Err(error);
    };
    musicol_core::paths::log_line(&format!(
        "поиск на {}: вариантов {}",
        platform.name(),
        found.len()
    ));
    Ok(found)
}

/// Разбирает ответ yt-dlp: в плоском списке есть адрес, название и длина.
pub fn parse_platform_json(json: &Value, platform: Platform) -> Vec<DownloadOption> {
    let entries = json
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    entries
        .iter()
        .filter_map(|entry| {
            let title = entry.get("title").and_then(Value::as_str)?.to_string();
            let raw = entry
                .get("webpage_url")
                .and_then(Value::as_str)
                .or_else(|| entry.get("url").and_then(Value::as_str))?;
            let url = if is_link(raw) {
                raw.to_string()
            } else {
                format!("https://www.youtube.com/watch?v={raw}")
            };
            let thumbnail = entry
                .get("thumbnails")
                .and_then(Value::as_array)
                .and_then(|list| {
                    list.iter()
                        .filter_map(|item| {
                            let url = item.get("url").and_then(Value::as_str)?;
                            let width = item.get("width").and_then(Value::as_u64).unwrap_or(0);
                            Some((width, url.to_string()))
                        })
                        .min_by_key(|(width, _)| *width)
                        .map(|(_, url)| url)
                })
                .or_else(|| {
                    entry
                        .get("thumbnail")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
            // В плоском списке превью нет — для YouTube собираем адрес по номеру ролика.
            let thumbnail = thumbnail.or_else(|| {
                if platform != Platform::Youtube {
                    return None;
                }
                let id = url
                    .split("watch?v=")
                    .nth(1)
                    .or_else(|| url.split("youtu.be/").nth(1))?
                    .split(|character: char| !character.is_alphanumeric() && character != '_' && character != '-')
                    .next()?;
                Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
            });
            Some(DownloadOption {
                platform,
                url,
                title,
                uploader: entry
                    .get("uploader")
                    .and_then(Value::as_str)
                    .or_else(|| entry.get("channel").and_then(Value::as_str))
                    .unwrap_or_default()
                    .to_string(),
                date: entry
                    .get("upload_date")
                    .and_then(Value::as_str)
                    .or_else(|| entry.get("release_date").and_then(Value::as_str))
                    .map(normalize_date)
                    .unwrap_or_default(),
                duration_s: entry
                    .get("duration")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                thumbnail,
            })
        })
        .collect()
}

pub fn download_audio(
    target: &str,
    dir: &std::path::Path,
    tolerance_s: u32,
    platform: Platform,
) -> Result<std::path::PathBuf, String> {
    let ytdlp = ensure_ytdlp()?;
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;

    let source = if is_link(target) {
        target.trim().to_string()
    } else {
        format!("{}1:{}", platform.prefix(), target.trim())
    };
    let expected = source_duration(&ytdlp, &source);
    musicol_core::paths::log_line(&format!(
        "скачивание: цель «{source}», оригинал {} с",
        expected.map(|value| format!("{value:.0}")).unwrap_or_else(|| "?".into())
    ));

    let template = dir.join("%(title)s.%(ext)s").to_string_lossy().to_string();
    let mut args: Vec<String> = vec![
        "--encoding".into(),
        "utf-8".into(),
        "-f".into(),
        "bestaudio[ext=m4a]/bestaudio".into(),
        "--no-playlist".into(),
        "--no-warnings".into(),
        "--print".into(),
        "after_move:filepath".into(),
        "--newline".into(),
        "-o".into(),
        template,
    ];
    // Без конвертации YouTube отдаёт m4a и webm: такие файлы не всякая сборка
    // читает. Своя копия ffmpeg даёт ровный mp3 с тегами.
    let ffmpeg = ensure_ffmpeg().ok();
    if let Some(dir) = ffmpeg.as_ref() {
        args.push("--ffmpeg-location".into());
        args.push(dir.to_string_lossy().to_string());
    }
    if ffmpeg.is_some() || ffmpeg_available() {
        args.extend(["-x".into(), "--audio-format".into(), "mp3".into()]);
    }
    args.push(source.clone());

    DOWNLOAD_PROGRESS.store(0, std::sync::atomic::Ordering::SeqCst);
    let mut child = ytdlp_command(&ytdlp)
        .args(&args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    // Ошибки читаем отдельным потоком, чтобы не забить буфер и не зависнуть.
    let stderr = child.stderr.take();
    let error_reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut stream) = stderr {
            let _ = std::io::Read::read_to_string(&mut stream, &mut text);
        }
        text
    });
    let mut printed = String::new();
    if let Some(stdout) = child.stdout.take() {
        use std::io::BufRead;
        for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
            // Прогресс приходит с возвратом каретки, поэтому режем строку ещё и по нему.
            for part in line.split('\r') {
                match parse_progress_line(part) {
                    Some(percent) => {
                        DOWNLOAD_PROGRESS.store(percent, std::sync::atomic::Ordering::SeqCst)
                    }
                    None => {
                        if !part.trim().is_empty() {
                            printed.push_str(part.trim());
                            printed.push('\n');
                        }
                    }
                }
            }
        }
    }
    let status = child.wait().map_err(|error| error.to_string())?;
    DOWNLOAD_PROGRESS.store(100, std::sync::atomic::Ordering::SeqCst);
    if !status.success() {
        let error = error_reader.join().unwrap_or_default();
        return Err(format!(
            "yt-dlp: {}",
            error.lines().last().unwrap_or("ошибка")
        ));
    }
    let reported = printed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .last()
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_file());
    // Иногда yt-dlp ничего не печатает (например, файл уже лежал) —
    // тогда берём самый свежий аудиофайл в папке загрузки.
    let path = reported
        .or_else(|| newest_audio(dir))
        .ok_or_else(|| "файл не появился на диске".to_string())?;

    let actual = musicol_core::audio::probe_ms(&path)
        .map(|ms| ms as f64 / 1000.0)
        .ok_or_else(|| "скачанный файл не открывается".to_string())?;
    if let Some(expected) = expected {
        if (actual - expected).abs() > tolerance_s as f64 {
            // Это перезалив: длительность не та, файл не принимаем.
            let _ = std::fs::remove_file(&path);
            return Err(format!(
                "длительность {actual:.0} с вместо {expected:.0} с"
            ));
        }
    }
    embed_download_metadata(&path, &source);
    fill_album(&path, actual);
    musicol_core::paths::log_line(&format!(
        "скачивание: готово {} ({actual:.0} с)",
        path.display()
    ));
    Ok(path)
}
