//! Discord Rich Presence: минимальный IPC-клиент через именованный канал Windows.
//! Client ID нужно заменить на свой из Discord Developer Portal.

use std::sync::mpsc::{channel, Sender};

/// ID приложения Discord для Rich Presence: без него подключение невозможно.
pub const CLIENT_ID: &str = "1586456646521983058";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Activity {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
}

impl Activity {
    fn json(&self) -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_secs())
            .unwrap_or(0);
        let start = if self.playing {
            now.saturating_sub(self.position_ms / 1000)
        } else {
            now
        };
        let activity = if self.title.trim().is_empty() {
            "null".to_string()
        } else {
            serde_json::json!({
                "details": self.title,
                "state": self.artist,
                "timestamps": { "start": start, "end": start + self.duration_ms / 1000 },
            })
            .to_string()
        };
        format!(
            r#"{{"cmd":"SET_ACTIVITY","args":{{"pid":{},"activity":{}}},"nonce":"musicol"}}"#,
            std::process::id(),
            activity
        )
    }
}

pub struct DiscordPresence {
    sender: Sender<Activity>,
    last: Option<Activity>,
}

impl DiscordPresence {
    pub fn start() -> Self {
        let (sender, receiver) = channel::<Activity>();
        std::thread::Builder::new()
            .name("musicol-discord".into())
            .spawn(move || {
                #[cfg(windows)]
                loop {
                    match receiver.recv() {
                        Ok(activity) => {
                            if let Err(error) = send_activity(&activity) {
                                crate::app::log_line(&format!("discord: {error}"));
                            }
                        }
                        Err(_) => break,
                    }
                }
                #[cfg(not(windows))]
                {
                    let _ = receiver;
                }
            })
            .ok();
        Self { sender, last: None }
    }

    pub fn update(&mut self, activity: Activity) {
        if self.last.as_ref() == Some(&activity) {
            return;
        }
        self.last = Some(activity.clone());
        let _ = self.sender.send(activity);
    }
}

#[cfg(windows)]
fn send_activity(activity: &Activity) -> Result<(), String> {
    use std::io::{Read, Write};
    let mut stream = None;
    for index in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{index}");
        if let Ok(file) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
        {
            stream = Some(file);
            break;
        }
    }
    let Some(mut stream) = stream else {
        return Err("Discord не запущен".to_string());
    };
    if CLIENT_ID.starts_with("123456") {
        return Err("не задан CLIENT_ID приложения Discord".to_string());
    }
    let handshake = serde_json::json!({"v": 1, "client_id": CLIENT_ID}).to_string();
    write_frame(&mut stream, 0, handshake.as_bytes())?;
    let _ = read_frame(&mut stream);
    write_frame(&mut stream, 1, activity.json().as_bytes())?;
    let _ = read_frame(&mut stream);
    Ok(())
}

#[cfg(windows)]
fn write_frame(stream: &mut std::fs::File, op: u32, json: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut frame = Vec::with_capacity(json.len() + 8);
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&(json.len() as u32).to_le_bytes());
    frame.extend_from_slice(json);
    stream.write_all(&frame).map_err(|error| error.to_string())?;
    stream.flush().map_err(|error| error.to_string())
}

#[cfg(windows)]
fn read_frame(stream: &mut std::fs::File) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut header = [0u8; 8];
    stream.read_exact(&mut header).map_err(|error| error.to_string())?;
    let op = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    let mut body = vec![0u8; len.min(65_536)];
    stream.read_exact(&mut body).map_err(|error| error.to_string())?;
    let _ = op;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_json_has_title_and_artist() {
        let activity = Activity {
            title: "Трек".into(),
            artist: "Автор".into(),
            playing: true,
            position_ms: 1000,
            duration_ms: 200_000,
        };
        let json = activity.json();
        assert!(json.contains("SET_ACTIVITY"));
        assert!(json.contains("Трек"));
        assert!(json.contains("Автор"));
        assert!(json.contains("timestamps"));
    }
}
