//! Горячие клавиши: разбор сочетаний и опрос клавиш в фоне.
//!
//! Системный крючок `WH_KEYBOARD_LL` на этой машине ставился, но обработчик
//! не вызывался ни разу. Поэтому фон опрашивает `GetAsyncKeyState` раз в 16 мс —
//! так работают и мультимедиа-клавиши, и крутилка громкости.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// Действия, которым можно назначить сочетание.
pub const ACTIONS: [(&str, &str); 11] = [
    ("play_pause", "Пауза / играть"),
    ("next", "Следующий трек"),
    ("prev", "Предыдущий трек"),
    ("volume_up", "Громкость +"),
    ("volume_down", "Громкость −"),
    ("mute", "Тишина"),
    ("shuffle", "Перемешать"),
    ("repeat", "Повтор"),
    ("back", "Назад"),
    ("forward", "Вперёд"),
    ("show", "Показать окно"),
];

/// Сочетание клавиш: модификаторы и одна основная клавиша.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

impl Chord {
    /// Разбирает текст вида «Ctrl+Shift+F8» или «MediaPlayPause».
    pub fn parse(text: &str) -> Option<Self> {
        let mut chord = Chord::default();
        let mut key = String::new();
        for part in text.split('+').map(str::trim).filter(|part| !part.is_empty()) {
            match part.to_lowercase().as_str() {
                "ctrl" => chord.ctrl = true,
                "alt" => chord.alt = true,
                "shift" => chord.shift = true,
                other => key = canonical_key(other),
            }
        }
        if key.is_empty() {
            return None;
        }
        chord.key = key;
        Some(chord)
    }

    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        parts.push(self.key.clone());
        parts.join("+")
    }

    /// Виртуальный код клавиши Windows; `None` — клавиша нам неизвестна.
    pub fn vk(&self) -> Option<i32> {
        vk_for(&self.key)
    }

    /// Совпадает ли сочетание с текущим состоянием модификаторов.
    pub fn matches(&self, ctrl: bool, alt: bool, shift: bool) -> bool {
        self.ctrl == ctrl && self.alt == alt && self.shift == shift
    }
}

fn canonical_key(raw: &str) -> String {
    let lower = raw.to_lowercase();
    match lower.as_str() {
        "f1" | "f2" | "f3" | "f4" | "f5" | "f6" | "f7" | "f8" | "f9" | "f10" | "f11" | "f12" => {
            lower.to_uppercase()
        }
        "space" => "Space".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "mediaplaypause" | "playpause" | "play" => "MediaPlayPause".to_string(),
        "medianexttrack" | "next" | "nexttrack" => "MediaNextTrack".to_string(),
        "mediaprevioustrack" | "prev" | "prevtrack" => "MediaPreviousTrack".to_string(),
        "volumeup" | "vol+" => "VolumeUp".to_string(),
        "volumedown" | "vol-" => "VolumeDown".to_string(),
        "volumemute" | "mute" => "VolumeMute".to_string(),
        "mouseleft" | "lmb" | "mouse1" => "MouseLeft".to_string(),
        "mouseright" | "rmb" | "mouse2" => "MouseRight".to_string(),
        "mousemiddle" | "mmb" | "mouse3" => "MouseMiddle".to_string(),
        "mouseback" | "xbutton1" | "mouse4" => "MouseBack".to_string(),
        "mouseforward" | "xbutton2" | "mouse5" => "MouseForward".to_string(),
        other => other.to_uppercase(),
    }
}

/// Код клавиши для `GetAsyncKeyState`.
fn vk_for(key: &str) -> Option<i32> {
    let code = match key {
        "Space" => 0x20,
        "Left" => 0x25,
        "Right" => 0x27,
        "Up" => 0x26,
        "Down" => 0x28,
        "MediaPlayPause" => 0xB3,
        "MediaNextTrack" => 0xB0,
        "MediaPreviousTrack" => 0xB1,
        "VolumeUp" => 0xAF,
        "VolumeDown" => 0xAE,
        "VolumeMute" => 0xAD,
        "MouseLeft" => 0x01,
        "MouseRight" => 0x02,
        "MouseMiddle" => 0x04,
        "MouseBack" => 0x05,
        "MouseForward" => 0x06,
        other if other.len() == 1 => other.chars().next()? as i32,
        other if other.starts_with('F') => {
            let number: i32 = other[1..].parse().ok()?;
            if (1..=12).contains(&number) {
                0x70 + number - 1
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some(code)
}

/// Сочетания по умолчанию: медиа-клавиши в фоне и простые в окне.
pub fn defaults() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("play_pause".to_string(), "MediaPlayPause".to_string()),
        ("next".to_string(), "MediaNextTrack".to_string()),
        ("prev".to_string(), "MediaPreviousTrack".to_string()),
        ("volume_up".to_string(), "VolumeUp".to_string()),
        ("volume_down".to_string(), "VolumeDown".to_string()),
        ("mute".to_string(), "VolumeMute".to_string()),
        ("shuffle".to_string(), "Ctrl+S".to_string()),
        ("repeat".to_string(), "Ctrl+R".to_string()),
        ("back".to_string(), "Alt+Left".to_string()),
        ("forward".to_string(), "Alt+Right".to_string()),
        ("show".to_string(), "Ctrl+Shift+M".to_string()),
    ])
}

/// Подписи действий по их идентификаторам.
pub fn action_label(action: &str) -> &'static str {
    ACTIONS
        .iter()
        .find(|(id, _)| *id == action)
        .map(|(_, label)| *label)
        .unwrap_or("Действие")
}

/// Фоновый опрос клавиш: присылает идентификаторы сработавших действий.
pub struct Watcher {
    stop: Arc<AtomicBool>,
    receiver: Receiver<String>,
}

impl Watcher {
    pub fn start(bindings: BTreeMap<String, Chord>) -> Self {
        let (sender, receiver) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::Builder::new()
            .name("musicol-keys".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let mut pressed: Vec<String> = Vec::new();
                while !flag.load(Ordering::SeqCst) {
                    for (action, chord) in &bindings {
                        let Some(code) = chord.vk() else {
                            continue;
                        };
                        let down = key_down(code);
                        let already = pressed.contains(action);
                        if down && !already {
                            let modifiers_ok = chord.matches(ctrl_down(), alt_down(), shift_down());
                            if modifiers_ok {
                                let _ = sender.send(action.clone());
                            }
                            pressed.push(action.clone());
                        } else if !down && already {
                            pressed.retain(|name| name != action);
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(16));
                }
            })
            .ok();
        Self { stop, receiver }
    }

    pub fn poll(&self) -> Vec<String> {
        let mut actions = Vec::new();
        while let Ok(action) = self.receiver.try_recv() {
            actions.push(action);
        }
        actions
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

#[cfg(windows)]
fn key_down(code: i32) -> bool {
    unsafe {
        extern "system" {
            fn GetAsyncKeyState(code: i32) -> i16;
        }
        GetAsyncKeyState(code) as u16 & 0x8000 != 0
    }
}

#[cfg(not(windows))]
fn key_down(_code: i32) -> bool {
    false
}

fn ctrl_down() -> bool {
    modifier(0x11)
}

fn shift_down() -> bool {
    modifier(0x10)
}

fn alt_down() -> bool {
    modifier(0x12)
}

fn modifier(code: i32) -> bool {
    key_down(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_parse_both_ways() {
        let chord = Chord::parse("Ctrl+Shift+F8").expect("разбор");
        assert!(chord.ctrl && chord.shift && !chord.alt);
        assert_eq!(chord.key, "F8");
        assert_eq!(chord.text(), "Ctrl+Shift+F8");
        assert_eq!(chord.vk(), Some(0x77));
    }

    #[test]
    fn media_keys_are_recognised() {
        let chord = Chord::parse("playpause").expect("разбор");
        assert_eq!(chord.key, "MediaPlayPause");
        assert_eq!(chord.vk(), Some(0xB3));
        assert!(!chord.ctrl && !chord.alt && !chord.shift);
    }

    #[test]
    fn empty_chord_is_none() {
        assert!(Chord::parse("").is_none());
        assert!(Chord::parse("ctrl+").is_none());
    }

    #[test]
    fn modifiers_must_match_exactly() {
        let chord = Chord::parse("Ctrl+S").expect("разбор");
        assert!(chord.matches(true, false, false));
        assert!(!chord.matches(false, false, false));
        assert!(!chord.matches(true, true, false));
    }

    #[test]
    fn defaults_cover_every_action() {
        let defaults = defaults();
        for (id, _) in ACTIONS {
            let text = defaults.get(id).unwrap_or_else(|| panic!("нет сочетания для {id}"));
            assert!(Chord::parse(text).is_some(), "не разбирается: {id} → {text}");
        }
    }

    #[test]
    fn mouse_buttons_are_supported() {
        let chord = Chord::parse("mouseback").expect("мышь");
        assert_eq!(chord.key, "MouseBack");
        assert_eq!(chord.vk(), Some(0x05));
        assert_eq!(Chord::parse("ctrl+mouseright").map(|c| c.text()).as_deref(), Some("Ctrl+MouseRight"));
    }

    #[test]
    fn single_letters_are_supported() {
        let chord = Chord::parse("alt+x").expect("разбор");
        assert_eq!(chord.vk(), Some('X' as i32));
    }
}
