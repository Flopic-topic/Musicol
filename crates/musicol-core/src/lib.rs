//! Ядро Musicol: библиотека, звук, теги, сеть, оформление.
//!
//! Здесь всё, что не привязано к окну: модель данных, база, декодирование,
//! работа с тегами, сеть и тема оформления. Приложение (`src/`) собирает из
//! этого окно и поведение.

pub mod art;
pub mod audio;
#[cfg(feature = "builtin-downloads")]
pub use musicol_tokens::login as browser_login;
#[cfg(not(feature = "builtin-downloads"))]
#[path = "browser_login_off.rs"]
pub mod browser_login;
pub mod columns;
pub mod cue;
#[cfg(feature = "builtin-downloads")]
pub use musicol_tokens::tokens as cookies;
#[cfg(not(feature = "builtin-downloads"))]
#[path = "cookies_off.rs"]
pub mod cookies;
pub mod db;
pub mod decor;
pub mod eq;
pub mod exclusive;
pub mod ffmpeg;
pub mod gain;
pub mod library;
pub mod logo;
pub mod lyrics;
pub mod m3u;
pub mod model;
pub mod smart;
pub mod names;
pub mod paths;
pub mod plugins;
pub mod svgpath;
pub mod sync;
pub mod tags;
pub mod theme;
