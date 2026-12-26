//! Экран расширения: плагин присылает декларативные примитивы (rect/text).

use super::*;
use serde_json::Value;
use std::sync::mpsc::{channel, Receiver, Sender};

#[derive(Clone, Debug, PartialEq)]
pub enum UiItem {
    Rect { x: f32, y: f32, w: f32, h: f32, r: f32, fill: String },
    Text { x: f32, y: f32, text: String, size: f32, color: String },
}

fn number(value: &Value, key: &str, fallback: f32) -> f32 {
    value.get(key).and_then(Value::as_f64).unwrap_or(fallback as f64) as f32
}

fn text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// Разбор ответа плагина: `{"items":[...]}` или массив примитивов.
pub fn parse_frame(value: &Value) -> Vec<UiItem> {
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| value.as_array())
        .cloned()
        .unwrap_or_default();
    items
        .iter()
        .filter_map(|item| match item.get("type").and_then(Value::as_str) {
            Some("rect") => Some(UiItem::Rect {
                x: number(item, "x", 0.0),
                y: number(item, "y", 0.0),
                w: number(item, "w", 10.0),
                h: number(item, "h", 10.0),
                r: number(item, "r", 2.0),
                fill: text(item, "fill"),
            }),
            Some("text") => Some(UiItem::Text {
                x: number(item, "x", 0.0),
                y: number(item, "y", 0.0),
                text: text(item, "text"),
                size: number(item, "size", 14.0),
                color: text(item, "color"),
            }),
            _ => None,
        })
        .collect()
}

pub struct PluginUi {
    pub id: String,
    pub name: String,
    pub items: Vec<UiItem>,
    pub error: Option<String>,
    busy: bool,
    requested_at: Option<Instant>,
    sender: Option<Sender<Value>>,
    receiver: Receiver<Result<Value, String>>,
    plugin: crate::plugins::Installed,
}

impl PluginUi {
    pub fn start(plugin: crate::plugins::Installed) -> Self {
        let (sender, receiver) = channel();
        let mut ui = Self {
            id: plugin.manifest.id.clone(),
            name: plugin.manifest.name.clone(),
            items: Vec::new(),
            error: None,
            busy: false,
            requested_at: None,
            sender: None,
            receiver,
            plugin,
        };
        ui.restart();
        ui
    }

    pub fn restart(&mut self) {
        let plugin = self.plugin.clone();
        let (commands, command_rx) = channel::<Value>();
        let (frames, receiver) = channel::<Result<Value, String>>();
        self.receiver = receiver;
        self.sender = Some(commands);
        self.error = None;
        self.busy = false;
        self.requested_at = None;
        std::thread::Builder::new()
            .name("musicol-plugin-ui".into())
            .spawn(move || {
                let mut client = match crate::plugins::Client::start(&plugin) {
                    Ok(client) => client,
                    Err(error) => {
                        let _ = frames.send(Err(error));
                        return;
                    }
                };
                let _ = client.hello();
                while let Ok(params) = command_rx.recv() {
                    let result = client
                        .call("ui", params, Duration::from_secs(2))
                        .map(|(value, _)| value);
                    let failed = result.is_err();
                    let _ = frames.send(result);
                    if failed {
                        break;
                    }
                }
            })
            .ok();
    }

    pub fn poll(&mut self, app_playing: Value) {
        while let Ok(result) = self.receiver.try_recv() {
            self.busy = false;
            self.requested_at = None;
            match result {
                Ok(value) => {
                    self.items = parse_frame(&value);
                    self.error = None;
                }
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            }
        }
        if let Some(sent) = self.requested_at {
            if sent.elapsed() > Duration::from_secs(3) {
                self.busy = false;
                self.error = Some(crate::i18n::say("расширение не отвечает").to_string());
            }
            return;
        }
        if self.error.is_some() || self.busy {
            return;
        }
        if let Some(sender) = self.sender.as_ref() {
            self.busy = true;
            self.requested_at = Some(Instant::now());
            let _ = sender.send(app_playing);
        }
    }
}

impl App {
    pub fn open_plugin_ui(&mut self, id: &str) {
        let Some(plugin) = self.plugins.iter().find(|plugin| plugin.manifest.id == id).cloned() else {
            return;
        };
        if self.plugin_ui.as_ref().map(|ui| ui.id == id).unwrap_or(false) {
            self.view = View::Plugin(id.to_string());
            return;
        }
        self.plugin_ui = Some(PluginUi::start(plugin));
        self.view = View::Plugin(id.to_string());
    }

    pub fn plugin_ui_names(&self) -> Vec<(String, String)> {
        self.plugins
            .iter()
            .filter(|plugin| plugin.has("ui"))
            .map(|plugin| (plugin.manifest.id.clone(), plugin.manifest.name.clone()))
            .collect()
    }

    pub fn update_plugin_ui(&mut self) {
        let View::Plugin(id) = &self.view else {
            return;
        };
        let id = id.clone();
        let now_playing = serde_json::json!({
            "event": "now_playing",
            "title": self.current_track().map(|track| track.title.clone()).unwrap_or_default(),
            "artist": self.current_track().map(|track| track.artist.clone()).unwrap_or_default(),
            "playing": self.is_playing(),
            "position_ms": self.position_ms,
            "duration_ms": self.duration_ms,
        });
        if let Some(ui) = self.plugin_ui.as_mut() {
            if ui.id == id {
                ui.poll(now_playing);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_primitives_frame() {
        let json: Value = serde_json::from_str(
            r##"{"items":[{"type":"rect","x":1,"y":2,"w":30,"h":40,"r":4,"fill":"#ff0000"},
                {"type":"text","x":5,"y":6,"text":"Трек","size":18,"color":"#ffffff"}]}"##,
        )
        .expect("json");
        let items = parse_frame(&json);
        assert_eq!(items.len(), 2);
        assert!(matches!(&items[0], UiItem::Rect { w, .. } if (*w - 30.0).abs() < 0.1));
        assert!(matches!(&items[1], UiItem::Text { text, .. } if text == "Трек"));
    }
}
