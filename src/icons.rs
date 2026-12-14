//! Иконки интерфейса: PNG-набор из `assets/icons/white`, загружается один раз.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};

use crate::ui::Glyph;

/// Размер, в котором храним иконки: 48 px хватает для масштаба интерфейса до 200 %.
const STORE_SIDE: u32 = 48;

fn bytes(glyph: Glyph) -> Option<&'static [u8]> {
    Some(match glyph {
        Glyph::Play => include_bytes!("../assets/icons/white/play.png"),
        Glyph::Pause => include_bytes!("../assets/icons/white/pause.png"),
        Glyph::Prev => include_bytes!("../assets/icons/white/prev.png"),
        Glyph::Next => include_bytes!("../assets/icons/white/next.png"),
        Glyph::Shuffle => include_bytes!("../assets/icons/white/shuffle.png"),
        Glyph::Repeat => include_bytes!("../assets/icons/white/repeat.png"),
        Glyph::RepeatOne => include_bytes!("../assets/icons/white/repeat-one.png"),
        Glyph::Heart => include_bytes!("../assets/icons/white/heart.png"),
        Glyph::HeartFilled => include_bytes!("../assets/icons/white/heart-filled.png"),
        Glyph::Plus => include_bytes!("../assets/icons/white/plus.png"),
        Glyph::Folder => include_bytes!("../assets/icons/white/folder.png"),
        Glyph::Search => include_bytes!("../assets/icons/white/search.png"),
        Glyph::Settings => include_bytes!("../assets/icons/white/settings.png"),
        Glyph::Download => include_bytes!("../assets/icons/white/download.png"),
        Glyph::Equalizer => include_bytes!("../assets/icons/white/equalizer.png"),
        Glyph::Mini => include_bytes!("../assets/icons/white/mini-player.png"),
        Glyph::Expand => include_bytes!("../assets/icons/white/expand.png"),
        Glyph::Disc => include_bytes!("../assets/icons/white/disc.png"),
        Glyph::Mic => include_bytes!("../assets/icons/white/mic.png"),
        Glyph::List => include_bytes!("../assets/icons/white/list.png"),
        Glyph::User => include_bytes!("../assets/icons/white/user.png"),
        Glyph::Note => include_bytes!("../assets/icons/white/note.png"),
        Glyph::Speaker => include_bytes!("../assets/icons/white/speaker.png"),
        Glyph::Refresh => include_bytes!("../assets/icons/white/refresh.png"),
        Glyph::ArrowUp => include_bytes!("../assets/icons/white/arrow-up.png"),
        Glyph::ArrowDown => include_bytes!("../assets/icons/white/arrow-down.png"),
        Glyph::Close => include_bytes!("../assets/icons/white/close.png"),
        Glyph::Tray => include_bytes!("../assets/icons/white/minimize-to-tray.png"),
        Glyph::Clip => include_bytes!("../assets/icons/white/clip.png"),
        Glyph::ChevronDownLine => {
            include_bytes!("../assets/icons/white/chevron-down-line.png")
        }
    })
}

fn cache() -> &'static Mutex<HashMap<u8, TextureHandle>> {
    static CACHE: OnceLock<Mutex<HashMap<u8, TextureHandle>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Загружает все иконки один раз при старте: в отрисовке ничего не читается с диска.
pub fn preload(ctx: &Context) {
    for glyph in Glyph::ALL {
        let _ = texture(ctx, glyph);
    }
}

pub fn texture(ctx: &Context, glyph: Glyph) -> Option<TextureId> {
    let key = glyph as u8;
    if let Some(handle) = crate::sync::lock(cache()).get(&key) {
        return Some(handle.id());
    }
    let raw = bytes(glyph)?;
    let image = image::load_from_memory(raw).ok()?;
    let small = image.resize(STORE_SIDE, STORE_SIDE, image::imageops::FilterType::Triangle);
    let rgba = small.to_rgba8();
    let color = ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    let handle = ctx.load_texture(format!("glyph-{key}"), color, TextureOptions::LINEAR);
    let id = handle.id();
    crate::sync::lock(cache()).insert(key, handle);
    Some(id)
}

pub fn texture_id(glyph: Glyph) -> Option<TextureId> {
    crate::sync::lock(cache()).get(&(glyph as u8)).map(|handle| handle.id())
}
