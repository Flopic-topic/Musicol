//! Где лежит ffmpeg: он нужен и загрузчику, и тегам при переводе в mp3.

use std::path::{Path, PathBuf};

/// Папка со своим ffmpeg рядом с данными приложения.
pub fn dir() -> PathBuf {
    crate::paths::data_dir().join("ffmpeg")
}

/// Чем пользуемся: своим ffmpeg, если он скачан, иначе тем, что в системе.
pub fn program() -> PathBuf {
    let own = dir().join("ffmpeg.exe");
    if own.exists() {
        own
    } else {
        PathBuf::from("ffmpeg")
    }
}

/// Отвечает ли ffmpeg на `-version`.
pub fn ready() -> bool {
    hidden(&program())
        .arg("-version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Команда без окна консоли.
pub fn hidden(program: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
