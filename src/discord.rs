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
    use std::ffi::c_void;
    #[repr(C)]
    struct SecurityAttributes {
        length: u32,
        descriptor: *mut c_void,
        inherit: i32,
    }
    extern "system" {
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            attributes: *mut SecurityAttributes,
            creation: u32,
            flags: u32,
            template: *mut c_void,
        ) -> *mut c_void;
        fn WriteFile(handle: *mut c_void, buffer: *const u8, len: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
        fn ReadFile(handle: *mut c_void, buffer: *mut u8, len: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    const INVALID: isize = -1;
    let mut handle = INVALID as *mut c_void;
    for index in 0..10 {
        let name: Vec<u16> = format!(r"\.\pipe\discord-ipc-{index}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let found = unsafe {
            CreateFileW(name.as_ptr(), 0xC000_0000, 0, std::ptr::null_mut(), 3, 0, std::ptr::null_mut())
        };
        if found != INVALID as *mut c_void {
            handle = found;
            break;
        }
    }
    if handle == INVALID as *mut c_void {
        return Err("Discord не запущен".to_string());
    }
    if CLIENT_ID.starts_with("123456") {
        unsafe { CloseHandle(handle) };
        return Err("не задан CLIENT_ID приложения Discord".to_string());
    }
    let handshake = serde_json::json!({"v": 1, "client_id": CLIENT_ID}).to_string();
    write_frame(handle, 0, handshake.as_bytes());
    let mut buffer = [0u8; 1024];
    let mut read = 0u32;
    unsafe {
        ReadFile(handle, buffer.as_mut_ptr(), buffer.len() as u32, &mut read, std::ptr::null_mut());
    }
    write_frame(handle, 1, activity.json().as_bytes());
    unsafe { CloseHandle(handle) };
    Ok(())
}

#[cfg(windows)]
fn write_frame(handle: *mut std::ffi::c_void, op: u32, json: &[u8]) {
    extern "system" {
        fn WriteFile(handle: *mut std::ffi::c_void, buffer: *const u8, len: u32, written: *mut u32, overlapped: *mut std::ffi::c_void) -> i32;
    }
    let mut frame = Vec::with_capacity(json.len() + 8);
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&(json.len() as u32).to_le_bytes());
    frame.extend_from_slice(json);
    let mut written = 0u32;
    unsafe {
        WriteFile(handle, frame.as_ptr(), frame.len() as u32, &mut written, std::ptr::null_mut());
    }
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
