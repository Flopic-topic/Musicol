//! Запуск браузера для входа в аккаунт и чтение токена через отладочный порт.
use std::path::{Path, PathBuf};

/// Какой браузер и где он лежит.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Browser {
    pub name: &'static str,
    pub path: PathBuf,
}

impl Browser {
    /// Умеет ли браузер режим приложения без адресной строки.
    /// Brave и Opera — тот же Chromium, поэтому умеют.
    pub fn app_mode(&self) -> bool {
        matches!(self.name, "Chrome" | "Edge" | "Brave" | "Opera")
    }

    /// Chromium-браузер: у него есть отладочный порт, по которому видно адрес вкладки.
    /// У Firefox такого нет — токен оттуда забирается cookie или вставкой адреса.
    pub fn chromium(&self) -> bool {
        !self.name.eq_ignore_ascii_case("Firefox")
    }

    /// Свой профиль Musicol: вход не смешивается с личным.
    pub fn profile_dir(&self, engine: &str) -> PathBuf {
        crate::data_dir()
            .join("web")
            .join(format!("{engine}-{}", self.name.to_lowercase()))
    }
}

/// Ищет браузеры, которые есть на машине. Порядок — по удобству входа.
pub fn available() -> Vec<Browser> {
    let mut found = Vec::new();
    for (name, candidates) in candidates() {
        if let Some(path) = candidates.into_iter().find(|path| path.is_file()) {
            found.push(Browser { name, path });
        }
    }
    found
}

fn candidates() -> Vec<(&'static str, Vec<PathBuf>)> {
    let program_files = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let program_files_x86 = std::env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_default();
    let roaming = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default();

    vec![
        (
            "Chrome",
            vec![
                program_files.join(r"Google\Chrome\Application\chrome.exe"),
                program_files_x86.join(r"Google\Chrome\Application\chrome.exe"),
                local.join(r"Google\Chrome\Application\chrome.exe"),
            ],
        ),
        (
            "Edge",
            vec![
                program_files_x86.join(r"Microsoft\Edge\Application\msedge.exe"),
                program_files.join(r"Microsoft\Edge\Application\msedge.exe"),
            ],
        ),
        (
            "Firefox",
            vec![
                program_files.join(r"Mozilla Firefox\firefox.exe"),
                program_files_x86.join(r"Mozilla Firefox\firefox.exe"),
            ],
        ),
        (
            "Brave",
            vec![
                program_files.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
                local.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
            ],
        ),
        (
            "Opera",
            vec![
                roaming.join(r"Programs\Opera\opera.exe"),
                local.join(r"Programs\Opera\opera.exe"),
            ],
        ),
    ]
}

/// Лучший браузер для входа: сначала тот, что умеет режим приложения.
pub fn preferred() -> Option<Browser> {
    let list = available();
    list.iter()
        .find(|browser| browser.app_mode())
        .cloned()
        .or_else(|| list.into_iter().next())
}

/// Открывает страницу входа со своим профилем и возвращает каталог профиля.
pub fn open_with(browser: &Browser, url: &str, engine: &str) -> Result<PathBuf, String> {
    let profile = browser.profile_dir(engine);
    std::fs::create_dir_all(&profile).map_err(|error| error.to_string())?;

    let mut command = std::process::Command::new(&browser.path);
    if browser.app_mode() {
        command.arg(format!("--app={url}"));
    } else {
        command.arg(url);
    }
    if browser.name == "Firefox" {
        // У Firefox профиль задаётся отдельно, иначе откроется личный.
        command.arg("-no-remote").arg("-profile").arg(&profile);
    } else {
        command
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg("--no-first-run")
            .arg("--no-default-browser-check");
    }
    command
        .spawn()
        .map_err(|error| format!("{} не запустился: {error}", browser.name))?;
    crate::log_line(&format!(
        "вход: {} → {url}, профиль {}",
        browser.name,
        profile.display()
    ));
    Ok(profile)
}

/// Порт отладки: по нему Musicol забирает токен из адресной строки.
pub const DEBUG_PORT: u16 = 9223;

/// Открывает страницу входа с включённой отладкой.
pub fn open_with_debug(
    browser: &Browser,
    url: &str,
    engine: &str,
) -> Result<std::process::Child, String> {
    let profile = browser.profile_dir(engine);
    std::fs::create_dir_all(&profile).map_err(|error| error.to_string())?;
    let mut command = std::process::Command::new(&browser.path);
    if browser.app_mode() {
        command.arg(format!("--app={url}"));
    } else {
        command.arg(url);
    }
    if browser.name == "Firefox" {
        command.arg("-no-remote").arg("-profile").arg(&profile);
    } else {
        command
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(format!("--remote-debugging-port={DEBUG_PORT}"))
            // Без этого свежие Chromium шифруют cookie app-bound ключом,
            // который сторонним программам недоступен.
            .arg("--disable-features=AppBoundEncryption")
            .arg("--no-first-run")
            .arg("--no-default-browser-check");
    }
    let child = command
        .spawn()
        .map_err(|error| format!("{} не запустился: {error}", browser.name))?;
    crate::log_line(&format!(
        "вход: {} с отладкой на {DEBUG_PORT}, профиль {}",
        browser.name,
        profile.display()
    ));
    Ok(child)
}

/// Достаёт токен из адреса переадресации: `…#access_token=…&token_type=…`.
pub fn token_from_url(url: &str) -> Option<String> {
    let marker = "access_token=";
    let start = url.find(marker)? + marker.len();
    let rest = &url[start..];
    let end = rest.find('&').unwrap_or(rest.len());
    let token = rest[..end].trim();
    (!token.is_empty() && token.len() > 20).then(|| token.to_string())
}

/// Ждёт, пока в открытых вкладках появится адрес с токеном.
pub fn capture_token(port: u16, timeout: std::time::Duration) -> Option<String> {
    let started = std::time::Instant::now();
    while started.elapsed() < timeout {
        if let Some(json) = crate::fetch_json(&format!("http://127.0.0.1:{port}/json")) {
            if let Some(items) = json.as_array() {
                for item in items {
                    if let Some(url) = item.get("url").and_then(|value| value.as_str()) {
                        if let Some(token) = token_from_url(url) {
                            return Some(token);
                        }
                    }
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    None
}

/// Открывает страницу входа лучшим доступным браузером.
pub fn open(url: &str, engine: &str) -> Result<String, String> {
    let browser = preferred().ok_or_else(|| "не нашёл ни одного браузера".to_string())?;
    open_with(&browser, url, engine)?;
    Ok(browser.name.to_string())
}

/// Что уже установлено — для подписи в окне аккаунтов.
pub fn summary() -> String {
    let list = available();
    if list.is_empty() {
        return "браузеров не найдено".to_string();
    }
    list.iter()
        .map(|browser| browser.name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Проверка, что путь действительно исполняемый файл: нужно тестам и логам.
pub fn looks_like_browser(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .map(|value| value.eq_ignore_ascii_case("exe"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_taken_from_redirect_url() {
        let url = "https://music.yandex.ru/#access_token=AQAAAAAexampletokenvalue1234&token_type=bearer&expires_in=31248328";
        assert_eq!(
            token_from_url(url).as_deref(),
            Some("AQAAAAAexampletokenvalue1234")
        );
        assert!(token_from_url("https://music.yandex.ru/").is_none());
        assert!(token_from_url("https://music.yandex.ru/#access_token=short").is_none());
    }

    #[test]
    fn profile_folders_differ_per_browser() {
        let chrome = Browser {
            name: "Chrome",
            path: PathBuf::from("C:\\chrome.exe"),
        };
        let firefox = Browser {
            name: "Firefox",
            path: PathBuf::from("C:\\firefox.exe"),
        };
        assert_ne!(chrome.profile_dir("yandex"), firefox.profile_dir("yandex"));
        assert!(chrome.profile_dir("yandex").ends_with("yandex-chrome"));
    }

    #[test]
    fn app_mode_only_for_chromium() {
        let firefox = Browser {
            name: "Firefox",
            path: PathBuf::from("x"),
        };
        assert!(!firefox.app_mode());
        let edge = Browser {
            name: "Edge",
            path: PathBuf::from("x"),
        };
        assert!(edge.app_mode());
    }

    #[test]
    fn exe_detection() {
        assert!(looks_like_browser(Path::new("C:\\msedge.exe")));
        assert!(!looks_like_browser(Path::new("C:\\msedge.txt")));
    }

    #[test]
    fn installed_browsers_are_sane() {
        for browser in available() {
            assert!(browser.path.is_file(), "{}", browser.path.display());
        }
    }
}
