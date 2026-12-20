//! ListenBrainz: скробблинг без платного ключа.
//!
//! Last.fm с 01.12.2026 требует Pro для владельца API-ключа, а ListenBrainz —
//! открытый проект MusicBrainz: пользователь берёт токен в своём профиле и всё.
//! Отправка — один POST, подписи и секретов нет.

use serde_json::json;

const ENDPOINT: &str = "https://api.listenbrainz.org/1/submit-listens";

fn send(token: &str, payload: serde_json::Value) -> bool {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .new_agent();
    match agent
        .post(ENDPOINT)
        .header("Authorization", &format!("Token {token}"))
        .header("Content-Type", "application/json")
        .send_json(payload)
    {
        Ok(response) => response.status().as_u16() == 200,
        Err(_) => false,
    }
}

fn track(artist: &str, title: &str, album: &str) -> serde_json::Value {
    let mut metadata = json!({
        "artist_name": artist,
        "track_name": title,
    });
    if !album.trim().is_empty() {
        metadata["release_name"] = json!(album);
    }
    json!({ "track_metadata": metadata })
}

/// «Сейчас играет».
pub fn playing_now(token: &str, artist: &str, title: &str, album: &str) -> bool {
    send(
        token,
        json!({ "listen_type": "playing_now", "payload": [track(artist, title, album)] }),
    )
}

/// Прослушивание: `listened_at` — когда трек начался, в секундах эпохи.
pub fn single_listen(
    token: &str,
    artist: &str,
    title: &str,
    album: &str,
    listened_at: i64,
) -> bool {
    let mut entry = track(artist, title, album);
    entry["listened_at"] = json!(listened_at);
    send(
        token,
        json!({ "listen_type": "single", "payload": [entry] }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_has_required_fields() {
        let value = track("Группа", "Песня", "Альбом");
        let metadata = &value["track_metadata"];
        assert_eq!(metadata["artist_name"], "Группа");
        assert_eq!(metadata["track_name"], "Песня");
        assert_eq!(metadata["release_name"], "Альбом");
    }

    #[test]
    fn empty_album_is_not_sent() {
        let value = track("A", "B", "  ");
        assert!(value["track_metadata"].get("release_name").is_none());
    }

    #[test]
    fn listen_carries_timestamp() {
        let mut entry = track("A", "B", "");
        entry["listened_at"] = json!(1_797_800_000i64);
        assert_eq!(entry["listened_at"], 1_797_800_000i64);
    }
}
