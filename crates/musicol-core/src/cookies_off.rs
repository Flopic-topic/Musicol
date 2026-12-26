//! Заглушка хранилища токенов для сборки без входа в аккаунты.

/// В этой сборке входа нет — токены не читаются и не пишутся.
pub fn has_token(engine: &str) -> bool {
    let _ = engine;
    false
}

pub fn load_token(engine: &str) -> Option<String> {
    let _ = engine;
    None
}

pub fn save_token(engine: &str, token: &str) -> Result<(), String> {
    let _ = (engine, token);
    Err("в этой сборке нет входа в аккаунты".to_string())
}

pub fn forget_token(engine: &str) {
    let _ = engine;
}

pub fn read_engine_cookie_any(browser: &str, engine: &str, port: u16) -> Result<String, String> {
    let _ = (browser, engine, port);
    Err("в этой сборке нет входа в аккаунты".to_string())
}

pub fn close_browser_via_devtools(port: u16) -> bool {
    let _ = port;
    false
}

pub fn listenbrainz_token_from_page(port: u16) -> Option<String> {
    let _ = port;
    None
}
