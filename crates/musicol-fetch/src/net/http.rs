//! Сеть: HTTP, агенты, таймауты, проверка скачанного по хешу.

use super::*;

/// Системный прокси из реестра Windows. Так работает режим «Системный прокси»
/// у VPN-клиентов: приложение и его дочерние процессы ходят через тот же туннель,
/// что и браузер, без списка программ.
pub fn system_proxy() -> Option<String> {
    static PROXY: OnceLock<Option<String>> = OnceLock::new();
    PROXY
        .get_or_init(|| {
            let enabled = hidden(std::path::Path::new("reg"))
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                    "/v",
                    "ProxyEnable",
                ])
                .output()
                .ok()
                .map(|output| String::from_utf8_lossy(&output.stdout).to_string())
                .unwrap_or_default();
            if !enabled.contains("0x1") {
                return None;
            }
            let server = hidden(std::path::Path::new("reg"))
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                    "/v",
                    "ProxyServer",
                ])
                .output()
                .ok()
                .map(|output| String::from_utf8_lossy(&output.stdout).to_string())?;
            let value = server
                .split("REG_SZ")
                .nth(1)?
                .trim()
                .lines()
                .next()?
                .trim()
                .to_string();
            if value.is_empty() {
                return None;
            }
            // «host:port» без схемы и «http=host:port;https=…» — берём первое.
            let plain = value
                .split(';')
                .next()
                .unwrap_or(&value)
                .split('=')
                .next_back()
                .unwrap_or(&value)
                .trim()
                .to_string();
            Some(format!("http://{plain}"))
        })
        .clone()
}

pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let mut builder = ureq::Agent::config_builder()
            .user_agent(FORMAT_AGENT)
            .timeout_global(Some(REQUEST_TIMEOUT));
        if let Some(proxy) = system_proxy().and_then(|value| ureq::Proxy::new(&value).ok()) {
            builder = builder.proxy(Some(proxy));
        }
        builder.build().new_agent()
    })
}

/// Текст ответа по адресу или `None`, если сервер не ответил вовремя.
pub fn fetch_text(url: &str) -> Option<String> {
    let mut response = agent()
        .get(url)
        .header("User-Agent", FORMAT_AGENT)
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    response.body_mut().read_to_string().ok()
}

pub fn fetch_json(url: &str) -> Option<Value> {
    let text = fetch_text(url)?;
    serde_json::from_str(&text).ok()
}

/// Запрос со своим сроком: MusicBrainz отвечает медленно, и короткий срок
/// не даёт ему задерживать весь поиск.
pub fn fetch_json_with(url: &str, timeout: Duration) -> Option<Value> {
    let agent = ureq::Agent::config_builder()
        .user_agent(FORMAT_AGENT)
        .timeout_global(Some(timeout))
        .build()
        .new_agent();
    let mut response = agent
        .get(url)
        .header("User-Agent", FORMAT_AGENT)
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        musicol_core::paths::log_line(&format!("genius: ответ {}", response.status()));
        return None;
    }
    let text = response.body_mut().read_to_string().ok()?;
    serde_json::from_str(&text).ok()
}

/// Картинка по адресу — для обложек и превью.
pub fn download_bytes(url: &str) -> Option<Vec<u8>> {
    download_bytes_limit(url, 8 * 1024 * 1024)
}

/// Агент для больших файлов: обычные запросы живут 6 секунд, а обложка
/// или yt-dlp с ffmpeg столько не качаются.
pub fn file_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let mut builder = ureq::Agent::config_builder()
            .user_agent(BROWSER_AGENT)
            .timeout_global(Some(Duration::from_secs(600)));
        if let Some(proxy) = system_proxy().and_then(|value| ureq::Proxy::new(&value).ok()) {
            builder = builder.proxy(Some(proxy));
        }
        builder.build().new_agent()
    })
}

pub fn download_bytes_limit(url: &str, limit: u64) -> Option<Vec<u8>> {
    let mut response = file_agent()
        .get(url)
        .header("User-Agent", BROWSER_AGENT)
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .ok()
}

/// SHA-256 в нижнем регистре: сверяем скачанное с опубликованным хешем.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Хеш файла из списка вида `<hex>  yt-dlp.exe`.
pub fn checksum_for<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?;
        (file.trim_start_matches('*') == name).then_some(hash)
    })
}

/// Хеш ассета из описания релиза GitHub: поле `digest` вида `sha256:...`.
pub fn github_asset_digest(repo: &str, asset: &str) -> Option<String> {
    let json = fetch_json_with(
        &format!("https://api.github.com/repos/{repo}/releases/latest"),
        Duration::from_secs(10),
    )?;
    json.get("assets")?
        .as_array()?
        .iter()
        .find(|item| item.get("name").and_then(Value::as_str) == Some(asset))?
        .get("digest")?
        .as_str()?
        .strip_prefix("sha256:")
        .map(str::to_string)
}

/// Сверяет скачанное с ожидаемым хешем. Хеша нет — ставим как раньше, но пишем в лог.
pub fn check_download(bytes: &[u8], expected: Option<String>, name: &str) -> Result<(), String> {
    let actual = sha256_hex(bytes);
    match expected {
        Some(hash) if hash.eq_ignore_ascii_case(&actual) => {
            musicol_core::paths::log_line(&format!("{name}: хеш сверен"));
            Ok(())
        }
        Some(_) => {
            musicol_core::paths::log_line(&format!("{name}: ХЕШ НЕ СОВПАЛ, файл не установлен"));
            Err(format!("{name}: скачанное не совпало с релизом по хешу"))
        }
        None => {
            musicol_core::paths::log_line(&format!("{name}: хеш недоступен, установка без проверки"));
            Ok(())
        }
    }
}

/// Кодирует строку для адреса: кириллицу и всё небезопасное — побайтово.
pub fn escape(value: &str) -> String {
    let mut result = String::with_capacity(value.len() * 2);
    for byte in value.trim().bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                result.push(byte as char)
            }
            b' ' => result.push_str("%20"),
            _ => result.push_str(&format!("%{byte:02X}")),
        }
    }
    result
}

pub fn spawn<T, F>(sender: &Sender<(&'static str, Vec<T>)>, name: &'static str, work: F)
where
    T: Send + 'static,
    F: FnOnce() -> Vec<T> + Send + 'static,
{
    let sender = sender.clone();
    std::thread::Builder::new()
        .name(format!("musicol-net-{name}"))
        .spawn(move || {
            let result = work();
            let _ = sender.send((name, result));
        })
        .ok();
}
