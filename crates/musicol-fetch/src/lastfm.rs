//! Last.fm: скробблинг — отправка прослушиваний, чтобы сервис строил рекомендации.
//!
//! Всё общение идёт обычным HTTP: подпись запроса — MD5 от отсортированных
//! параметров с секретом приложения (так требует Last.fm).
//!
//! Ключ и секрет пользователь берёт сам на https://www.last.fm/api/account/create,
//! после входа сессия лежит рядом с остальными токенами (musicol-tokens, DPAPI).

use serde_json::Value;

const API: &str = "https://ws.audioscrobbler.com/2.0/";

fn md5_hex(text: &str) -> String {
    format!("{:x}", md5::compute(text.as_bytes()))
}

/// Подпись: параметры по алфавиту, склеенные в строку, плюс секрет; MD5.
pub fn signature(params: &[(&str, &str)], secret: &str) -> String {
    let mut sorted: Vec<(&str, &str)> = params
        .iter()
        .copied()
        .filter(|(key, _)| *key != "format" && *key != "callback")
        .collect();
    sorted.sort_by(|left, right| left.0.cmp(right.0));
    let mut text = String::new();
    for (key, value) in sorted {
        text.push_str(key);
        text.push_str(value);
    }
    text.push_str(secret);
    md5_hex(&text)
}

/// Куда отправить браузер, чтобы пользователь разрешил приложению доступ.
pub fn auth_url(api_key: &str, token: &str) -> String {
    format!("https://www.last.fm/api/auth/?api_key={api_key}&token={token}")
}

fn call(params: &[(&str, &str)]) -> Option<Value> {
    let mut query: Vec<String> = params
        .iter()
        .map(|(key, value)| format!("{key}={}", crate::net::escape(value)))
        .collect();
    query.push("format=json".to_string());
    let url = format!("{API}?{}", query.join("&"));
    crate::net::fetch_json(&url)
}

/// Первый шаг входа: одноразовый токен.
pub fn request_token(api_key: &str) -> Option<String> {
    let params = [
        ("method", "auth.getToken"),
        ("api_key", api_key),
    ];
    let signed = signature(&params, "");
    let mut all: Vec<(&str, &str)> = params.to_vec();
    let _ = signed;
    all.push(("format", "json"));
    let json = call(&all)?;
    json.get("token")?.as_str().map(str::to_string)
}

/// Второй шаг: обменять разрешённый токен на постоянную сессию.
pub fn session_key(api_key: &str, secret: &str, token: &str) -> Option<(String, String)> {
    let params = [
        ("method", "auth.getSession"),
        ("api_key", api_key),
        ("token", token),
    ];
    let signature = signature(&params, secret);
    let mut all: Vec<(&str, &str)> = params.to_vec();
    all.push(("api_sig", signature.as_str()));
    let json = call(&all)?;
    let session = json.get("session")?;
    let name = session.get("name")?.as_str()?.to_string();
    let key = session.get("key")?.as_str()?.to_string();
    Some((name, key))
}

/// Собирает подписанный запрос метода записи.
fn send(
    method: &str,
    api_key: &str,
    secret: &str,
    session: &str,
    fields: &[(&str, &str)],
) -> bool {
    let mut params: Vec<(&str, &str)> = vec![
        ("method", method),
        ("api_key", api_key),
        ("sk", session),
    ];
    params.extend_from_slice(fields);
    let signature = signature(&params, secret);
    let mut all = params.clone();
    all.push(("api_sig", signature.as_str()));
    call(&all).is_some()
}

/// «Сейчас играет»: показывается в профиле сразу после старта трека.
pub fn now_playing(
    api_key: &str,
    secret: &str,
    session: &str,
    artist: &str,
    title: &str,
    album: &str,
    duration_s: u64,
) -> bool {
    let duration = duration_s.to_string();
    let mut fields: Vec<(&str, &str)> = vec![("artist", artist), ("track", title)];
    if !album.trim().is_empty() {
        fields.push(("album", album));
    }
    if duration_s > 30 {
        fields.push(("duration", duration.as_str()));
    }
    send("track.updateNowPlaying", api_key, secret, session, &fields)
}

/// Отправка прослушивания. `timestamp` — когда трек начался, в секундах эпохи.
pub fn scrobble(
    api_key: &str,
    secret: &str,
    session: &str,
    artist: &str,
    title: &str,
    album: &str,
    duration_s: u64,
    timestamp: i64,
) -> bool {
    let duration = duration_s.to_string();
    let timestamp = timestamp.to_string();
    let mut fields: Vec<(&str, &str)> = vec![
        ("artist", artist),
        ("track", title),
        ("timestamp", timestamp.as_str()),
    ];
    if !album.trim().is_empty() {
        fields.push(("album", album));
    }
    if duration_s > 30 {
        fields.push(("duration", duration.as_str()));
    }
    send("track.scrobble", api_key, secret, session, &fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_is_md5_of_sorted_params_with_secret() {
        // Пример из документации Last.fm: api_key, method, token и секрет.
        let params = [
            ("method", "auth.getSession"),
            ("api_key", "xxxxxxxx"),
            ("token", "yyyyyyyy"),
        ];
        let expected = md5_hex("api_keyxxxxxxxxmethodauth.getSessiontokenyyyyyyyysecret");
        assert_eq!(signature(&params, "secret"), expected);
        assert_eq!(signature(&params, "secret").len(), 32);
    }

    #[test]
    fn order_of_params_does_not_matter() {
        let first = [("b", "2"), ("a", "1")];
        let second = [("a", "1"), ("b", "2")];
        assert_eq!(signature(&first, "s"), signature(&second, "s"));
    }

    #[test]
    fn format_and_callback_are_not_signed() {
        let with_format = [("method", "x"), ("api_key", "k"), ("format", "json")];
        let without = [("method", "x"), ("api_key", "k")];
        assert_eq!(signature(&with_format, "s"), signature(&without, "s"));
    }

    #[test]
    fn auth_url_points_to_lastfm() {
        let url = auth_url("key123", "token456");
        assert!(url.starts_with("https://www.last.fm/api/auth/?api_key=key123"));
        assert!(url.contains("token=token456"));
    }
}
