//! Вход в аккаунты и хранение токенов — отдельная библиотека, не часть плеера.
//!
//! Плееру знать про токены не нужно: он спрашивает `tokens::load_token` и получает
//! строку или ничего. Всё, что связано с браузером и хранилищем входа, живёт здесь.

pub mod login;
pub mod tokens;

use std::path::PathBuf;

/// Папка данных Musicol: та же, что у плеера.
pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Musicol")
}

/// Строка в общий журнал приложения.
pub fn log_line(message: &str) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("musicol.log"))
    {
        use std::io::Write;
        let _ = writeln!(file, "[{}] {message}", now_secs());
    }
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .unwrap_or(0)
}

/// Одна общая папка Musicol во временном каталоге.
pub fn temp_sub(name: &str) -> PathBuf {
    std::env::temp_dir().join("musicol").join(name)
}

/// Простой GET с ответом JSON: нужен для чтения cookie через DevTools.
pub fn fetch_json(url: &str) -> Option<serde_json::Value> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(6)))
        .build()
        .new_agent();
    let body = agent.get(url).call().ok()?.body_mut().read_to_string().ok()?;
    serde_json::from_str(&body).ok()
}
