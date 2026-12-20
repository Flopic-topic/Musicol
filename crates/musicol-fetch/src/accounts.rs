#![allow(dead_code)]

//! Привязка аккаунтов SoundCloud и Spotify.
//!
//! Вход идёт на сайте в обычном браузере: приложение не видит пароль.
//! Пользователь вставляет cookie сессии, мы её проверяем запросом к сайту
//! и кладём в профиль движка (`%APPDATA%\Musicol\web\<engine>\session.json`).
//! В конфиге остаётся только флаг «привязан» и путь к профилю.

use std::path::{Path, PathBuf};

/// Официальная OAuth-ссылка: после входа токен приходит в адресе.
pub fn yandex_oauth_url() -> &'static str {
    "https://oauth.yandex.ru/authorize?response_type=token&client_id=23cabbbdc6cd418abb4b39c32c41195d"
}

pub fn login_url(engine: &str) -> &'static str {
    match engine {
        "soundcloud" => "https://soundcloud.com/signin",
        "yandex" => "https://oauth.yandex.ru/authorize?response_type=token&client_id=23cabbbdc6cd418abb4b39c32c41195d",
        _ => "https://accounts.spotify.com/login?continue=https%3A%2F%2Fopen.spotify.com%2F",
    }
}

pub fn title(engine: &str) -> &'static str {
    match engine {
        "soundcloud" => "SoundCloud",
        "yandex" => "Яндекс Музыка",
        _ => "Spotify",
    }
}

/// Имя cookie, которую нужно взять на сайте.
pub fn session_cookie_name(engine: &str) -> &'static str {
    match engine {
        "soundcloud" => "oauth_token",
        "yandex" => "OAuth-токен",
        _ => "client_id",
    }
}

fn session_path(profile: &Path) -> PathBuf {
    profile.join("session.json")
}

/// Проверяет cookie запросом к сайту: отвечает ли сессия.
pub fn validate(engine: &str, cookie: &str) -> Result<(), String> {
    match engine {
        "soundcloud" => {
            let response = crate::net::browser_get(
                "https://api-v2.soundcloud.com/me?limit=1",
                Some(&format!("OAuth {}", cookie.trim())),
            )?;
            if response.contains("\"username\"") || response.contains("\"id\"") {
                Ok(())
            } else {
                Err("SoundCloud не узнал сессию".to_string())
            }
        }
        "yandex" => crate::net::yandex_validate(cookie.trim()),
        _ => {
            // Spotify работает по Client ID и Secret из настроек — вход на сайте не нужен.
            let settings = musicol_core::theme::settings();
            let keys = crate::net::SpotifyKeys {
                id: settings.spotify_id.clone(),
                secret: settings.spotify_secret.clone(),
            };
            if !keys.usable() {
                return Err("заполните Client ID и Secret в разделе источников".to_string());
            }
            crate::net::spotify_token(&keys).map(|_| ())
        }
    }
}

/// Достаёт значение cookie из того, что вставил пользователь:
/// поддерживает и «голое» значение, и строку вида `oauth_token=XYZ;`.
pub fn extract_cookie(input: &str, name: &str) -> String {
    let text = input.trim();
    // Вставленный адрес переадресации: `…#access_token=…&token_type=…`.
    if let Some(position) = text.find("access_token=") {
        let rest = &text[position + "access_token=".len()..];
        let value = rest
            .split(|symbol: char| symbol == '&' || symbol == '#' || symbol == ' ' || symbol == '\n')
            .next()
            .unwrap_or(rest)
            .trim();
        if !value.is_empty() {
            return value.trim_matches('"').to_string();
        }
    }
    let marker = format!("{name}=");
    let value = match text.find(&marker) {
        Some(position) => {
            let rest = text[position + marker.len()..].trim_start_matches(|symbol: char| {
                symbol == '"' || symbol == '\'' || symbol == ' '
            });
            rest.split(|symbol: char| {
                symbol == ';'
                    || symbol == '\n'
                    || symbol == ' '
                    || symbol == '"'
                    || symbol == '\''
            })
            .next()
            .unwrap_or(rest)
        }
        None => text,
    };
    value
        .trim()
        .trim_matches(|symbol: char| {
            symbol == '"' || symbol == '\'' || symbol == ';' || symbol == ','
        })
        .to_string()
}

/// Похоже ли значение на сессионный токен (JWT или длинная строка).
pub fn looks_like_token(value: &str) -> bool {
    let text = value.trim();
    if text.len() < 40 || text.contains(' ') || text.contains('\n') {
        return false;
    }
    text.starts_with("eyJ") || text.len() >= 60
}

/// Сохраняет сессию в профиль движка.
pub fn save_session(profile: &Path, engine: &str, cookie: &str) -> Result<(), String> {
    std::fs::create_dir_all(profile).map_err(|error| error.to_string())?;
    let payload = serde_json::json!({
        "engine": engine,
        "cookie": session_cookie_name(engine),
        "value": cookie.trim(),
        "saved_at": musicol_core::model::now_secs(),
    });
    let text = serde_json::to_string_pretty(&payload).map_err(|error| error.to_string())?;
    std::fs::write(session_path(profile), text).map_err(|error| error.to_string())
}

/// Читает сохранённую сессию движка, если она есть.
pub fn session(profile: &Path, engine: &str) -> Option<String> {
    let text = std::fs::read_to_string(session_path(profile)).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    if json.get("engine").and_then(|value| value.as_str()) != Some(engine) {
        return None;
    }
    json.get("value")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_round_trip() {
        let dir = musicol_core::model::temp_sub("tests/accounts");
        let _ = std::fs::create_dir_all(&dir);
        save_session(&dir, "soundcloud", "abc").unwrap();
        assert_eq!(session(&dir, "soundcloud"), Some("abc".to_string()));
        assert_eq!(session(&dir, "spotify"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_cookie_from_pasted_text() {
        assert_eq!(extract_cookie("abc123", "oauth_token"), "abc123");
        assert_eq!(extract_cookie("oauth_token=abc123; ", "oauth_token"), "abc123");
        assert_eq!(
            extract_cookie("oauth_token=\"abc123\"; other=1", "oauth_token"),
            "abc123"
        );
        assert_eq!(extract_cookie("sp_dc=xyz987", "sp_dc"), "xyz987");
    }

    #[test]
    fn token_heuristic() {
        assert!(looks_like_token("eyJraWQiOiJzYy0") == false);
        assert!(looks_like_token(
            "eyJraWQiOiJzYy16Z0xnWUJnIiwidHlwIjoiYXQrSldUIiwiYWxnIjoiUlMyNTYifQ"
        ));
        assert!(!looks_like_token("Просто текст со словами и пробелами"));
        assert!(!looks_like_token(""));
    }

    #[test]
    fn pasted_url_gives_token() {
        let url = "https://music.yandex.ru/#access_token=ABC123&token_type=bearer&expires_in=86400";
        assert_eq!(extract_cookie(url, "OAuth-токен"), "ABC123");
        let again = "https://music.yandex.ru/close?access_token=XYZ.7&state=ok";
        assert_eq!(extract_cookie(again, "OAuth-токен"), "XYZ.7");
    }

    #[test]
    fn pasted_cookie_still_works() {
        assert_eq!(extract_cookie("oauth_token=2-123-456; other=1", "oauth_token"), "2-123-456");
        assert_eq!(extract_cookie("  ABC  ", "OAuth-токен"), "ABC");
    }

    #[test]
    fn cookie_names_match_engines() {
        assert_eq!(session_cookie_name("soundcloud"), "oauth_token");
        assert_eq!(session_cookie_name("spotify"), "client_id");
        assert_eq!(session_cookie_name("yandex"), "OAuth-токен");
        assert!(login_url("soundcloud").starts_with("https://soundcloud.com/"));
        assert!(login_url("spotify").starts_with("https://accounts.spotify.com/"));
    }
}
