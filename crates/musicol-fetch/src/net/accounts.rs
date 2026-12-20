//! Сеть: аккаунты Яндекс.Музыки и Spotify.

use super::*;

/// Номер аккаунта из ответа `account/status`.
pub fn yandex_uid_json(json: &Value) -> Option<String> {
    let account = json.get("result")?.get("account")?;
    match account.get("uid") {
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

pub fn yandex_playlists_json(json: &Value) -> Vec<YandexPlaylist> {
    let Some(items) = json.get("result").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let kind = match item.get("kind") {
                Some(Value::Number(number)) => number.to_string(),
                Some(Value::String(text)) => text.clone(),
                _ => return None,
            };
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Плейлист")
                .to_string();
            let count = item.get("trackCount").and_then(Value::as_u64).unwrap_or(0) as usize;
            Some(YandexPlaylist { kind, title, count })
        })
        .collect()
}

/// Пары «исполнитель — название» из ответа с содержимым плейлиста.
pub fn yandex_playlist_tracks_json(json: &Value) -> Vec<(String, String)> {
    let Some(tracks) = json
        .get("result")
        .and_then(|result| result.get("tracks"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    tracks
        .iter()
        .filter_map(|track| {
            let title = track.get("title").and_then(Value::as_str)?;
            let artist = track
                .get("artists")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|artist| artist.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some((artist.to_string(), title.to_string()))
        })
        .collect()
}

/// В каких плейлистах аккаунта лежит этот трек. Ищет по всем плейлистам
/// с общим сроком: чужие и очень большие аккаунты не держат поиск минутами.
pub fn yandex_playlists_with(token: &str, artist: &str, title: &str, budget: Duration) -> Vec<String> {
    let started = Instant::now();
    let auth = format!("OAuth {}", token.trim());
    let Ok(status) = browser_get("https://api.music.yandex.net/account/status", Some(&auth)) else {
        return Vec::new();
    };
    let Some(uid) = serde_json::from_str::<Value>(&status)
        .ok()
        .as_ref()
        .and_then(yandex_uid_json)
    else {
        return Vec::new();
    };
    let Ok(list) = browser_get(
        &format!("https://api.music.yandex.net/users/{uid}/playlists/list"),
        Some(&auth),
    ) else {
        return Vec::new();
    };
    let Some(list) = serde_json::from_str::<Value>(&list).ok() else {
        return Vec::new();
    };
    let playlists = yandex_playlists_json(&list);
    let wanted_artist = musicol_core::names::clean_text(artist).to_lowercase();
    let wanted_title = musicol_core::names::clean_text(title).to_lowercase();
    let mut found = Vec::new();
    for playlist in playlists.iter().take(60) {
        if started.elapsed() >= budget {
            musicol_core::paths::log_line("плейлисты аккаунта: срок вышел, часть не проверена");
            break;
        }
        let url = format!(
            "https://api.music.yandex.net/users/{uid}/playlists/{}",
            playlist.kind
        );
        let Ok(body) = browser_get(&url, Some(&auth)) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(&body) else {
            continue;
        };
        let contains = yandex_playlist_tracks_json(&json).into_iter().any(|(found_artist, found_title)| {
            musicol_core::names::clean_text(&found_artist).to_lowercase() == wanted_artist
                && musicol_core::names::clean_text(&found_title).to_lowercase() == wanted_title
        });
        if contains {
            found.push(playlist.title.clone());
        }
    }
    musicol_core::paths::log_line(&format!(
        "плейлисты аккаунта: проверено {}, совпадений {}, {} мс",
        playlists.len().min(60),
        found.len(),
        started.elapsed().as_millis()
    ));
    found
}

/// Запрос со своим заголовком авторизации: нужен для чужих API и проверок сессий.
pub fn browser_get(url: &str, authorization: Option<&str>) -> Result<String, String> {
    let mut request = agent().get(url).header("User-Agent", BROWSER_AGENT);
    if let Some(value) = authorization {
        request = request.header("Authorization", value);
    }
    if url.contains("api.music.yandex.net") {
        // Часть методов API отвечает 400 без пометки клиента.
        request = request.header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621");
    }
    let mut response = request.call().map_err(|error| error.to_string())?;
    match response.status().as_u16() {
        200..=299 => response
            .body_mut()
            .read_to_string()
            .map_err(|error| error.to_string()),
        status => Err(format!("ответ {status}")),
    }
}

/// Токен Яндекс.Музыки живой, если сервис принимает его и отдаёт профиль.
pub fn yandex_validate(token: &str) -> Result<(), String> {
    let body = browser_get(
        "https://api.music.yandex.net/account/status",
        Some(&format!("OAuth {}", token.trim())),
    )?;
    if body.contains("\"account\"") || body.contains("\"result\"") {
        Ok(())
    } else {
        Err("Яндекс не узнал токен".to_string())
    }
}

/// Токен Spotify по Client ID и Secret (client credentials).
pub fn spotify_token(keys: &SpotifyKeys) -> Result<String, String> {
    use base64::Engine;
    if !keys.usable() {
        return Err("не заполнены Client ID и Secret".to_string());
    }
    let pair = format!("{}:{}", keys.id.trim(), keys.secret.trim());
    let encoded = base64::engine::general_purpose::STANDARD.encode(pair.as_bytes());
    let mut response = agent()
        .post("https://accounts.spotify.com/api/token")
        .header("Authorization", &format!("Basic {encoded}"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send_form([("grant_type", "client_credentials")])
        .map_err(|error| error.to_string())?;
    if response.status().as_u16() != 200 {
        return Err(format!("Spotify ответил {}", response.status()));
    }
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    let json: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    json.get("access_token")
        .and_then(Value::as_str)
        .map(|token| token.to_string())
        .ok_or_else(|| "в ответе нет access_token".to_string())
}
