//! Кэш обложек: файлы на диске и текстуры для интерфейса.
//!
//! Ключ обложки — `t:{id}` у трека и `a:{альбом}` у альбома. Картинка
//! читается в фоновом потоке, кадр только забирает готовое.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use egui::{ColorImage, TextureHandle, TextureOptions};

/// Сколько обложек можно читать одновременно.
const PARALLEL: usize = 4;

/// Размер стороны текстуры: крупнее списку и карточке не нужно.
const MAX_SIDE: u32 = 512;

/// Сколько обложек держать в памяти: дальше вытесняем самые старые.
const MAX_TEXTURES: usize = 400;

pub struct ArtCache {
    dir: PathBuf,
    textures: HashMap<String, TextureHandle>,
    /// Порядок появления текстур: по нему вытесняем старые.
    order: std::collections::VecDeque<String>,
    missing: HashSet<String>,
    pending: HashSet<String>,
    sender: Sender<(String, Option<Vec<u8>>)>,
    receiver: Receiver<(String, Option<Vec<u8>>)>,
}

impl ArtCache {
    pub fn new(dir: PathBuf) -> Self {
        let (sender, receiver) = channel();
        Self {
            dir,
            textures: HashMap::new(),
            order: std::collections::VecDeque::new(),
            missing: HashSet::new(),
            pending: HashSet::new(),
            sender,
            receiver,
        }
    }

    /// Просит обложку. Повторные просьбы по тому же ключу игнорируются.
    pub fn ensure(&mut self, key: &str, source: Option<&Path>) {
        if self.textures.contains_key(key) || self.missing.contains(key) || self.pending.contains(key)
        {
            return;
        }
        if self.pending.len() >= PARALLEL {
            return;
        }
        let Some(source) = source else {
            self.missing.insert(key.to_string());
            return;
        };
        let cached = self.cached_file(key);
        let sender = self.sender.clone();
        let key = key.to_string();
        let source = source.to_path_buf();
        self.pending.insert(key.clone());
        std::thread::Builder::new()
            .name("musicol-art".into())
            .spawn(move || {
                let bytes = match std::fs::read(&cached) {
                    Ok(bytes) => Some(bytes),
                    Err(_) => {
                        let bytes = crate::library::artwork_bytes(&source);
                        if let Some(data) = &bytes {
                            if let Some(parent) = cached.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            let _ = std::fs::write(&cached, data);
                        }
                        bytes
                    }
                };
                let _ = sender.send((key, bytes));
            })
            .ok();
    }

    /// Забирает готовые обложки и заводит из них текстуры.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, bytes)) = self.receiver.try_recv() {
            self.pending.remove(&key);
            match bytes.and_then(|data| decode(&data)) {
                Some(image) => {
                    let texture =
                        ctx.load_texture(format!("art-{key}"), image, TextureOptions::LINEAR);
                    self.textures.insert(key.clone(), texture);
                    self.order.push_back(key);
                    // Старые обложки вытесняем, чтобы память не росла с библиотекой.
                    while self.order.len() > MAX_TEXTURES {
                        if let Some(oldest) = self.order.pop_front() {
                            self.textures.remove(&oldest);
                        }
                    }
                    ctx.request_repaint();
                }
                None => {
                    self.missing.insert(key);
                }
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&TextureHandle> {
        self.textures.get(key)
    }

    pub fn has_or_waiting(&self, key: &str) -> bool {
        self.textures.contains_key(key) || self.pending.contains(key)
    }

    /// Забывает обложку: после смены картинки в файле её нужно перечитать.
    pub fn invalidate(&mut self, key: &str) {
        self.textures.remove(key);
        self.missing.remove(key);
        let _ = std::fs::remove_file(self.cached_file(key));
    }

    /// Полный сброс кэша на диске — кнопка «сбросить обложки».
    pub fn reset(&mut self) {
        self.textures.clear();
        self.missing.clear();
        let _ = std::fs::remove_dir_all(&self.dir);
    }

    fn cached_file(&self, key: &str) -> PathBuf {
        let name: String = key
            .chars()
            .map(|symbol| {
                if symbol.is_ascii_alphanumeric() || symbol == '-' || symbol == '_' {
                    symbol
                } else {
                    '_'
                }
            })
            .collect();
        self.dir.join(format!("{name}.img"))
    }
}

fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let image = image::load_from_memory(bytes).ok()?;
    let scaled = if image.width().max(image.height()) > MAX_SIDE {
        image.thumbnail(MAX_SIDE, MAX_SIDE)
    } else {
        image
    };
    let rgba = scaled.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// Ключ обложки трека.
pub fn track_key(id: i64) -> String {
    format!("t:{id}")
}

/// Ключ обложки альбома: одна картинка на весь альбом.
pub fn album_key(album_key: &str) -> String {
    format!("a:{album_key}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_differ_between_track_and_album() {
        assert_eq!(track_key(7), "t:7");
        assert_ne!(track_key(7), album_key("кошка\u{1}пыль"));
    }

    #[test]
    fn cached_name_is_safe_for_windows() {
        let cache = ArtCache::new(crate::model::temp_sub("tests/art"));
        let path = cache.cached_file("a:кошка\u{1}пыль");
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        assert!(!name.contains(':'));
        assert!(name.ends_with(".img"));
    }

    #[test]
    fn empty_source_is_remembered_as_missing() {
        let mut cache = ArtCache::new(crate::model::temp_sub("tests/art-empty"));
        cache.ensure("t:1", None);
        assert!(cache.get("t:1").is_none());
        assert!(!cache.has_or_waiting("t:1"));
    }
}
