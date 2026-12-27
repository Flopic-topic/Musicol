//! Сборка без встроенного загрузчика: те же имена, что в `download.rs`, но без yt-dlp.
//!
//! Включается флагом `builtin-downloads` (по умолчанию включён). Официальная сборка
//! собирается с `--no-default-features` — тогда кода скачивания в ней нет вовсе, а
//! качать можно только расширением.

use serde_json::Value;
use std::time::Duration;

use super::types::{DownloadOption, DownloadSearch, Platform};

/// Где приложение ищет yt-dlp: без загрузчика путь нужен только для подсказок в настройках.
pub fn ytdlp_path() -> std::path::PathBuf {
    musicol_core::paths::data_dir().join("yt-dlp.exe")
}

pub fn is_link(target: &str) -> bool {
    let value = target.trim().to_lowercase();
    value.starts_with("http://") || value.starts_with("https://")
}

pub fn ytdlp_command(program: &std::path::Path) -> std::process::Command {
    std::process::Command::new(program)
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

pub fn newest_audio(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let _ = dir;
    None
}

pub fn source_duration(ytdlp: &std::path::Path, target: &str) -> Option<f64> {
    let _ = (ytdlp, target);
    None
}

pub fn ensure_ytdlp() -> Result<std::path::PathBuf, String> {
    Err("в этой сборке нет встроенного загрузчика: поставьте расширение".to_string())
}

pub fn ffmpeg_available() -> bool {
    false
}

pub fn ffmpeg_dir() -> std::path::PathBuf {
    ytdlp_path()
        .parent()
        .map(|dir| dir.join("ffmpeg"))
        .unwrap_or_else(std::env::temp_dir)
}

pub fn ffmpeg_ready() -> bool {
    false
}

pub fn ffmpeg_program() -> std::path::PathBuf {
    ffmpeg_dir().join("ffmpeg.exe")
}

pub fn ensure_ffmpeg() -> Result<std::path::PathBuf, String> {
    Err("в этой сборке нет встроенного загрузчика: поставьте расширение".to_string())
}

pub fn download_progress() -> u8 {
    0
}

pub fn parse_progress_line(line: &str) -> Option<u8> {
    let percent = line.find('%')?;
    let token = line[..percent].split_whitespace().last()?;
    let value: f32 = token.parse().ok()?;
    Some(value.clamp(0.0, 100.0) as u8)
}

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
    score
}

pub fn yandex_search_options(
    query: &str,
    token: &str,
    limit: usize,
) -> Result<Vec<DownloadOption>, String> {
    let _ = (query, token, limit);
    Err("в этой сборке нет встроенного загрузчика".to_string())
}

pub fn yandex_options_json(json: &Value, limit: usize) -> Vec<DownloadOption> {
    let _ = (json, limit);
    Vec::new()
}

pub fn search_everything(query: &str, limit: usize, budget: Duration) -> DownloadSearch {
    let _ = (query, limit, budget);
    DownloadSearch {
        options: Vec::new(),
        error: None,
        soundcloud_failed: true,
        yandex_failed: true,
        yandex_missing: true,
    }
}

pub fn playlist_options(url: &str) -> Vec<DownloadOption> {
    let _ = url;
    Vec::new()
}

pub fn yandex_playlist_path(url: &str) -> Option<String> {
    let _ = url;
    None
}

pub fn yandex_playlist_options(url: &str, limit: usize) -> Vec<DownloadOption> {
    let _ = (url, limit);
    Vec::new()
}

pub fn yandex_playlist_json(json: &Value, limit: usize) -> Vec<DownloadOption> {
    let _ = (json, limit);
    Vec::new()
}

pub fn search_platform(query: &str, platform: Platform, limit: usize) -> Vec<DownloadOption> {
    let _ = (query, platform, limit);
    Vec::new()
}

pub fn search_platform_result(
    query: &str,
    platform: Platform,
    limit: usize,
) -> Result<Vec<DownloadOption>, String> {
    let _ = (query, platform, limit);
    Err("в этой сборке нет встроенного загрузчика".to_string())
}

pub fn parse_platform_json(json: &Value, platform: Platform) -> Vec<DownloadOption> {
    let _ = (json, platform);
    Vec::new()
}

pub fn download_audio(
    target: &str,
    dir: &std::path::Path,
    tolerance_s: u32,
    platform: Platform,
) -> Result<std::path::PathBuf, String> {
    let _ = (target, dir, tolerance_s, platform);
    Err("в этой сборке нет встроенного загрузчика: поставьте расширение".to_string())
}
