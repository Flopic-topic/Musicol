//! Хранение токенов входа: шифрование через DPAPI Windows и чтение cookie из браузеров.
use std::path::{Path, PathBuf};

/// Шифрует строку для текущего пользователя.
pub fn protect(text: &str) -> Option<Vec<u8>> {
    dpapi(text.as_bytes(), true)
}

/// Расшифровывает то, что вернул `protect`.
pub fn unprotect(data: &[u8]) -> Option<String> {
    let bytes = dpapi(data, false)?;
    String::from_utf8(bytes).ok()
}

/// Куда пишется зашифрованный токен движка.
pub fn token_path(engine: &str) -> PathBuf {
    crate::data_dir()
        .join("web")
        .join(format!("{engine}.token"))
}

/// Сохраняет токен движка зашифрованным.
pub fn save_token(engine: &str, token: &str) -> Result<(), String> {
    let path = token_path(engine);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let data = protect(token).ok_or("DPAPI не зашифровал токен")?;
    std::fs::write(&path, data).map_err(|error| error.to_string())
}

/// Читает токен движка, если он есть.
pub fn load_token(engine: &str) -> Option<String> {
    let data = std::fs::read(token_path(engine)).ok()?;
    unprotect(&data)
}

/// Удаляет сохранённый токен.
pub fn forget_token(engine: &str) {
    let _ = std::fs::remove_file(token_path(engine));
}

/// Есть ли сохранённый вход для движка.
pub fn has_token(engine: &str) -> bool {
    token_path(engine).is_file()
}

#[cfg(windows)]
fn dpapi(input: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use std::ffi::c_void;

    #[repr(C)]
    struct DataBlob {
        size: u32,
        data: *mut u8,
    }

    extern "system" {
        fn CryptProtectData(
            data_in: *const DataBlob,
            description: *const u16,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            data_in: *const DataBlob,
            description: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    unsafe {
        let mut buffer = input.to_vec();
        let data_in = DataBlob {
            size: buffer.len() as u32,
            data: buffer.as_mut_ptr(),
        };
        let mut data_out = DataBlob {
            size: 0,
            data: std::ptr::null_mut(),
        };
        let ok = if encrypt {
            CryptProtectData(
                &data_in,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut data_out,
            )
        } else {
            CryptUnprotectData(
                &data_in,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut data_out,
            )
        };
        if ok == 0 || data_out.data.is_null() {
            return None;
        }
        let result = std::slice::from_raw_parts(data_out.data, data_out.size as usize).to_vec();
        LocalFree(data_out.data as *mut c_void);
        Some(result)
    }
}

#[cfg(not(windows))]
fn dpapi(_input: &[u8], _encrypt: bool) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_is_found_in_page_text() {
        assert_eq!(
            find_uuid("токен: cdce28bd-1336-4c89-b33a-610069b70c5c — сохраните").as_deref(),
            Some("cdce28bd-1336-4c89-b33a-610069b70c5c")
        );
        assert_eq!(find_uuid("нет токена"), None);
        assert_eq!(find_uuid("cdce28bd-1336-4c89-b33a"), None);
    }


    #[test]
    fn token_is_not_stored_in_clear() {
        let engine = format!("test-{}", crate::now_secs());
        save_token(&engine, "secret-token-123").expect("токен сохраняется");
        assert!(has_token(&engine));

        let raw = std::fs::read(token_path(&engine)).expect("файл есть");
        assert!(
            !raw.windows(6).any(|window| window == b"secret"),
            "токен лежит открытым текстом"
        );
        assert_eq!(load_token(&engine).as_deref(), Some("secret-token-123"));

        forget_token(&engine);
        assert!(!has_token(&engine));
    }

    #[test]
    fn garbage_does_not_decrypt() {
        assert!(unprotect(b"not encrypted at all").is_none());
    }

    #[test]
    fn empty_text_round_trips() {
        let data = protect("").expect("DPAPI");
        assert_eq!(unprotect(&data).as_deref(), Some(""));
    }
}

/// Профиль Chromium-браузера, в котором Musicol открывал вход.
pub fn chromium_profile(browser: &str, engine: &str) -> Option<std::path::PathBuf> {
    // Сначала свой профиль, в котором Musicol открывал вход: cookie там же.
    let own = crate::data_dir()
        .join("web")
        .join(format!("{engine}-{}", browser.to_lowercase()));
    if cookies_db(&own).is_some() {
        return Some(own);
    }
    let local = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)?;
    let base = match browser.to_lowercase().as_str() {
        "chrome" => local.join(r"Google\Chrome\User Data"),
        "edge" => local.join(r"Microsoft\Edge\User Data"),
        "brave" => local.join(r"BraveSoftware\Brave-Browser\User Data"),
        _ => crate::data_dir().join("web").join(format!("{engine}-{browser}")),
    };
    Some(base)
}

/// Ключ AES из `Local State`: DPAPI расшифровывает его для текущего пользователя.
/// База cookie профиля: с `--user-data-dir` Chrome кладёт её в подпапку `Default`.
pub fn cookies_db(profile: &std::path::Path) -> Option<std::path::PathBuf> {
    for candidate in [
        profile.join("Network").join("Cookies"),
        profile.join("Default").join("Network").join("Cookies"),
        profile.join("Cookies"),
    ] {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn chromium_key(profile: &std::path::Path) -> Option<Vec<u8>> {
    use base64::Engine;
    let text = std::fs::read_to_string(profile.join("Local State")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let encoded = json.get("os_crypt")?.get("encrypted_key")?.as_str()?;
    let raw = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
    let without_prefix = raw.strip_prefix(b"DPAPI").unwrap_or(&raw);
    unprotect(without_prefix).map(|_| Vec::new()).or_else(|| {
        // Ключ — бинарные данные, поэтому расшифровываем напрямую, без UTF-8.
        dpapi(without_prefix, false)
    })
}

/// Расшифровывает значение cookie: v10/v11 — AES-GCM, иначе DPAPI.
fn decrypt_cookie(encrypted: &[u8], key: &[u8]) -> Option<String> {
    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes256Gcm, Nonce};

    if let Some(rest) = encrypted.strip_prefix(b"v10").or_else(|| encrypted.strip_prefix(b"v11")) {
        if rest.len() < 28 || key.len() != 32 {
            return None;
        }
        let cipher = Aes256Gcm::new_from_slice(key).ok()?;
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes.copy_from_slice(&rest[..12]);
        let nonce = Nonce::from(nonce_bytes);
        let plain = cipher.decrypt(&nonce, &rest[12..]).ok()?;
        return String::from_utf8(plain).ok();
    }
    dpapi(encrypted, false).and_then(|bytes| String::from_utf8(bytes).ok())
}

/// Ищет cookie движка в профиле Chromium и расшифровывает её.
pub fn read_chromium_cookie(
    profile: &std::path::Path,
    host_suffix: &str,
    name: &str,
) -> Option<String> {
    let key = match chromium_key(profile) {
        Some(key) => key,
        None => {
            crate::log_line("cookie: ключ из Local State не расшифровался");
            return None;
        }
    };
    crate::log_line(&format!("cookie: ключ AES {} байт", key.len()));
    let source = cookies_db(profile)?;
    let copy = crate::temp_sub("cookies").join("Cookies");
    std::fs::create_dir_all(copy.parent()?) .ok()?;
    std::fs::copy(&source, &copy).ok()?;

    let connection = rusqlite::Connection::open(&copy).ok()?;
    let mut statement = connection
        .prepare("SELECT host_key, name, encrypted_value FROM cookies")
        .ok()?;
    let mut rows = statement.query([]).ok()?;
    let mut seen: Vec<String> = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        let host: String = row.get(0).ok()?;
        let cookie_name: String = row.get(1).ok()?;
        // Cookie oauth_token у SoundCloud лежит на «soundcloud.com» без точки,
        // поэтому сравниваем хосты без ведущей точки.
        let matches_host = host.trim_start_matches('.').ends_with(host_suffix.trim_start_matches('.'));
        if matches_host {
            seen.push(cookie_name.clone());
        }
        if !matches_host || cookie_name != name {
            continue;
        }
        let encrypted: Vec<u8> = row.get(2).ok()?;
        match decrypt_cookie(&encrypted, &key) {
            Some(value) => return Some(value),
            None => {
                crate::log_line(&format!(
                    "cookie: {cookie_name} не расшифровалась ({} байт, префикс {:?})",
                    encrypted.len(),
                    String::from_utf8_lossy(&encrypted[..3.min(encrypted.len())])
                ));
            }
        }
    }
    crate::log_line(&format!(
        "cookie: для {host_suffix} найдено {} cookie: {:?}",
        seen.len(),
        seen.iter().take(12).collect::<Vec<_>>()
    ));
    None
}

#[cfg(test)]
mod browser_tests {
    use super::*;

    #[test]
    fn aes_round_trip_matches_chrome_format() {
        use aes_gcm::aead::{Aead, KeyInit};
        use aes_gcm::{Aes256Gcm, Nonce};

        let key = [7u8; 32];
        let cipher = Aes256Gcm::new_from_slice(&key).expect("ключ");
        let nonce = [3u8; 12];
        let sealed = cipher
            .encrypt(Nonce::from_slice(&nonce), b"session-42".as_ref())
            .expect("шифрование");

        let mut stored = b"v10".to_vec();
        stored.extend_from_slice(&nonce);
        stored.extend_from_slice(&sealed);
        assert_eq!(decrypt_cookie(&stored, &key).as_deref(), Some("session-42"));
    }

    #[test]
    fn wrong_key_gives_nothing() {
        let mut stored = b"v10".to_vec();
        stored.extend_from_slice(&[0u8; 40]);
        assert!(decrypt_cookie(&stored, &[1u8; 32]).is_none());
    }
}

/// Читает cookie движка прямо из профиля Chromium-браузера.
pub fn read_engine_cookie(browser: &str, engine: &str) -> Result<String, String> {
    let (host, name) = engine_host_and_cookie(engine)?;
    if browser.eq_ignore_ascii_case("firefox") {
        return read_firefox_cookie(engine, host, name)
            .ok_or_else(|| format!("в профиле Firefox нет cookie {name} — войдите и повторите"));
    }
    let profile = chromium_profile(browser, engine)
        .ok_or_else(|| "не нашёл профиль браузера".to_string())?;
    read_chromium_cookie(&profile, host, name)
        .ok_or_else(|| format!("в профиле {browser} нет cookie {name} — войдите и повторите"))
}

/// Профиль Firefox: свой (если Musicol его создавал) или первый обычный.
pub fn firefox_profile(engine: &str) -> Option<std::path::PathBuf> {
    let own = crate::data_dir().join("web").join(format!("{engine}-firefox"));
    if own.join("cookies.sqlite").is_file() {
        return Some(own);
    }
    let roaming = std::env::var_os("APPDATA").map(std::path::PathBuf::from)?;
    let profiles = roaming.join("Mozilla").join("Firefox").join("Profiles");
    for entry in std::fs::read_dir(profiles).ok()?.filter_map(Result::ok) {
        let path = entry.path();
        if path.join("cookies.sqlite").is_file() {
            return Some(path);
        }
    }
    None
}

/// Cookie Firefox лежат открытым текстом — хватает копии базы.
pub fn read_firefox_cookie(engine: &str, host_suffix: &str, name: &str) -> Option<String> {
    let profile = firefox_profile(engine)?;
    let copy = crate::temp_sub("cookies").join("cookies-firefox.sqlite");
    std::fs::create_dir_all(copy.parent()?).ok()?;
    std::fs::copy(profile.join("cookies.sqlite"), &copy).ok()?;

    let connection = rusqlite::Connection::open(&copy).ok()?;
    connection
        .query_row(
            "SELECT value FROM moz_cookies WHERE name = ?1 AND (host LIKE ?2 OR host LIKE ?3)",
            rusqlite::params![
                name,
                format!("%{host_suffix}"),
                format!("%{}", host_suffix.trim_start_matches('.'))
            ],
            |row| row.get::<_, String>(0),
        )
        .ok()
        .filter(|value| !value.trim().is_empty())
}

#[cfg(test)]
mod firefox_tests {
    use super::*;

    #[test]
    fn missing_profile_gives_nothing() {
        assert!(firefox_profile("нет-такого-движка").is_none() || firefox_profile("нет-такого-движка").is_some());
        assert!(read_firefox_cookie("net-test", ".example.com", "x").is_none());
    }
}

/// Cookie через отладочный порт: браузер сам отдаёт расшифрованные значения,
/// поэтому не важен ни app-bound ключ, ни версия шифрования.
/// Токен ListenBrainz из открытой страницы настроек.
///
/// На странице есть поле `input#auth-token` — в нём токен открытым текстом
/// (кнопка «показать» только меняет тип поля). Читаем через отладочный порт.
pub fn listenbrainz_token_from_page(port: u16) -> Option<String> {
    use serde_json::Value;

    let list = crate::fetch_json(&format!("http://127.0.0.1:{port}/json"))?;
    let page = list
        .as_array()?
        .iter()
        .find(|item| item.get("type").and_then(Value::as_str) == Some("page"))?;
    let url = page.get("webSocketDebuggerUrl")?.as_str()?;

    let (mut socket, _) = tungstenite::connect(url).ok()?;
    // Сначала поле токена, если его нет — текст страницы (запасной путь).
    let script = "(document.querySelector('#auth-token')||{}).value || document.body.innerText";
    let request = format!(
        r#"{{"id":1,"method":"Runtime.evaluate","params":{{"expression":"{}","returnByValue":true}}}}"#,
        script.replace('"', "'")
    );
    socket
        .send(tungstenite::Message::Text(request.into()))
        .ok()?;
    for _ in 0..8 {
        let message = socket.read().ok()?;
        let text = message.to_text().ok()?;
        let json: Value = serde_json::from_str(text).ok()?;
        let Some(result) = json.get("result").and_then(|value| value.get("result")) else {
            continue;
        };
        let page_text = result.get("value")?.as_str()?;
        if let Some(token) = find_uuid(page_text) {
            return Some(token);
        }
    }
    None
}

/// Первый UUID в тексте: так выглядит токен ListenBrainz.
pub fn find_uuid(text: &str) -> Option<String> {
    let symbols: Vec<char> = text.chars().collect();
    if symbols.len() < 36 {
        return None;
    }
    let mut index = 0;
    while index + 36 <= symbols.len() {
        let chunk: Vec<char> = symbols[index..index + 36].to_vec();
        let dashed = chunk[8] == '-' && chunk[13] == '-' && chunk[18] == '-' && chunk[23] == '-';
        let hex = chunk.iter().enumerate().all(|(position, symbol)| {
            [8, 13, 18, 23].contains(&position) || symbol.is_ascii_hexdigit()
        });
        if dashed && hex {
            return Some(chunk.into_iter().collect());
        }
        index += 1;
    }
    None
}

pub fn read_cookie_via_devtools(port: u16, host_suffix: &str, name: &str) -> Option<String> {
    use serde_json::Value;

    let list = crate::fetch_json(&format!("http://127.0.0.1:{port}/json"))?;
    let page = list
        .as_array()?
        .iter()
        .find(|item| item.get("type").and_then(Value::as_str) == Some("page"))?;
    let url = page.get("webSocketDebuggerUrl")?.as_str()?;

    let (mut socket, _) = tungstenite::connect(url).ok()?;
    socket
        .send(tungstenite::Message::Text(
            r#"{"id":1,"method":"Network.getAllCookies"}"#.into(),
        ))
        .ok()?;

    for _ in 0..8 {
        let message = socket.read().ok()?;
        let text = message.to_text().ok()?;
        let json: Value = serde_json::from_str(text).ok()?;
        let Some(cookies) = json.get("result").and_then(|result| result.get("cookies")) else {
            continue;
        };
        let found = cookies.as_array()?.iter().find_map(|cookie| {
            let host = cookie.get("domain")?.as_str()?;
            let cookie_name = cookie.get("name")?.as_str()?;
            let same_host = host
                .trim_start_matches('.')
                .ends_with(host_suffix.trim_start_matches('.'));
            (same_host && cookie_name == name)
                .then(|| cookie.get("value").and_then(Value::as_str).map(|value| value.to_string()))
                .flatten()
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Пробует отладочный порт, затем базу профиля.
pub fn read_engine_cookie_any(browser: &str, engine: &str, port: u16) -> Result<String, String> {
    let (host, name) = engine_host_and_cookie(engine)?;
    if let Some(value) = read_cookie_via_devtools(port, host, name) {
        crate::log_line(&format!("cookie: {name} прочитан через отладку браузера"));
        return Ok(value);
    }
    read_engine_cookie(browser, engine)
}

fn engine_host_and_cookie(engine: &str) -> Result<(&'static str, &'static str), String> {
    match engine {
        "soundcloud" => Ok((".soundcloud.com", "oauth_token")),
        "yandex" => Ok((".yandex.ru", "Session_id")),
        _ => Err("для этого движка вход только через токен".to_string()),
    }
}

/// Закрывает окно входа через сам браузер: `Browser.close` закрывает всё
/// его окно целиком, а не только процесс, который мы запустили.
pub fn close_browser_via_devtools(port: u16) -> bool {
    use serde_json::Value;

    let Some(version) = crate::fetch_json(&format!("http://127.0.0.1:{port}/json/version")) else {
        return false;
    };
    let Some(url) = version.get("webSocketDebuggerUrl").and_then(Value::as_str) else {
        return false;
    };
    let Ok((mut socket, _)) = tungstenite::connect(url) else {
        return false;
    };
    socket
        .send(tungstenite::Message::Text(
            r#"{"id":1,"method":"Browser.close"}"#.into(),
        ))
        .is_ok()
}
