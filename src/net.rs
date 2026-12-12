use std::sync::OnceLock;
use std::time::Duration;

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(7)))
            .user_agent(FORMAT_AGENT)
            .tls_config(tls)
            .build()
            .new_agent()
    })
}

pub const FORMAT_AGENT: &str = "Musicol/0.2 (local desktop player)";

pub fn browser_get(url: &str, bearer: Option<&str>) -> Result<String, String> {
    let mut request = agent().get(url);
    if let Some(token) = bearer {
        request = request.header("Authorization", token);
    }
    let mut response = request
        .header("Accept", "application/json")
        .call()
        .map_err(|error| format!("сеть: {error}"))?;
    response
        .body_mut()
        .read_to_string()
        .map_err(|error| format!("ответ: {error}"))
}

pub fn yandex_validate(cookie: &str) -> Result<(), String> {
    if cookie.trim().is_empty() {
        return Err("пустая сессия Яндекса".to_string());
    }
    let body = browser_get("https://api.music.yandex.net/account/status", Some(cookie))?;
    if body.contains("\"account\"") {
        Ok(())
    } else {
        Err("Яндекс.Музыка не узнала сессию".to_string())
    }
}

#[derive(Clone, Debug, Default)]
pub struct SpotifyKeys {
    pub id: String,
    pub secret: String,
}

impl SpotifyKeys {
    pub fn usable(&self) -> bool {
        !self.id.trim().is_empty() && !self.secret.trim().is_empty()
    }
}

pub fn spotify_token(keys: &SpotifyKeys) -> Result<String, String> {
    if !keys.usable() {
        return Err("нет Client ID и Secret".to_string());
    }
    let body = format!(
        "grant_type=client_credentials&client_id={}&client_secret={}",
        keys.id.trim(),
        keys.secret.trim()
    );
    let mut response = agent()
        .post("https://accounts.spotify.com/api/token")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(body)
        .map_err(|error| format!("spotify: {error}"))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| format!("spotify: {error}"))?;
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| format!("spotify: {error}"))?;
    json.get("access_token")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
        .ok_or_else(|| "spotify не выдал токен".to_string())
}
