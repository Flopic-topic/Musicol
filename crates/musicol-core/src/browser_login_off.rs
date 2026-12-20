//! Заглушка запуска браузера для сборки без входа в аккаунты.

use std::path::{Path, PathBuf};

pub const DEBUG_PORT: u16 = 9223;

#[derive(Clone, Debug)]
pub struct Browser {
    pub name: String,
    pub path: PathBuf,
}

impl Browser {
    /// В этой сборке браузер не запускается, поэтому режимы не важны.
    pub fn app_mode(&self) -> bool {
        true
    }

    pub fn chromium(&self) -> bool {
        true
    }
}

pub fn preferred() -> Option<Browser> {
    None
}

pub fn open(url: &str, engine: &str) -> Result<String, String> {
    let _ = (url, engine);
    Err("в этой сборке нет входа в аккаунты".to_string())
}

pub fn open_with(browser: &Browser, url: &str, engine: &str) -> Result<PathBuf, String> {
    let _ = (browser, url, engine);
    Err("в этой сборке нет входа в аккаунты".to_string())
}

pub fn open_with_debug(
    browser: &Browser,
    url: &str,
    engine: &str,
) -> Result<std::process::Child, String> {
    let _ = (browser, url, engine);
    Err("в этой сборке нет входа в аккаунты".to_string())
}

pub fn capture_token(port: u16, timeout: std::time::Duration) -> Option<String> {
    let _ = (port, timeout);
    None
}

pub fn summary() -> String {
    "вход в этой сборке отключён".to_string()
}

pub fn looks_like_browser(path: &Path) -> bool {
    let _ = path;
    false
}
