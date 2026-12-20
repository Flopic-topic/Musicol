//! Пути, журналы и приоритеты потоков: общие для ядра и приложения.
//!
//! Раньше всё это лежало в `app.rs`, но сеть и библиотека тоже пишут в журнал,
//! поэтому «где данные и куда писать» переехало в ядро.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Musicol")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn db_path() -> PathBuf {
    data_dir().join("library.db")
}

pub fn art_dir() -> PathBuf {
    data_dir().join("art")
}

/// Сегодняшняя дата по местному времени: `2026-12-21`.
/// Нужна для имён файлов — UTC здесь давал бы вчерашний день вечером.
pub fn today_local() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        extern "system" {
            fn GetLocalTime(time: *mut SystemTime);
        }
        let mut time = SystemTime {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        unsafe { GetLocalTime(&mut time) };
        return format!("{:04}-{:02}-{:02}", time.year, time.month, time.day);
    }
    #[cfg(not(windows))]
    {
        now_text().get(..10).unwrap_or("0000-00-00").to_string()
    }
}

/// Папка с резервными копиями базы.
pub fn backup_dir() -> PathBuf {
    let dir = data_dir().join("backup");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn log_path() -> PathBuf {
    data_dir().join("musicol.log")
}

fn log_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub fn log_line(message: &str) {
    let _guard = crate::sync::lock(log_lock());
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(meta) = std::fs::metadata(log_path()) {
        if meta.len() > 2 * 1024 * 1024 {
            rotate_log();
        }
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        use std::io::Write;
        let _ = writeln!(file, "{} {}", crate::model::now_secs(), message);
    }
}

pub fn rotate_log() {
    let path = log_path();
    if path.exists() {
        let old = path.with_file_name("musicol.old.log");
        let _ = std::fs::rename(&path, old);
    }
}

pub fn write_crash_log(text: &str) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("crash.log"), text);
}

/// Поднимает приоритет процесса: звук меньше спотыкается о фоновые задачи.
pub fn apply_priority_once() {
    #[cfg(windows)]
    unsafe {
        use std::ffi::c_void;
        extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
            fn SetPriorityClass(process: *mut c_void, class: u32) -> i32;
        }
        const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
        SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
    }
}

/// Опускает текущий поток до «ниже обычного»: фоновые задачи не мешают звуку.
pub fn mark_background_thread() {
    #[cfg(windows)]
    unsafe {
        use std::ffi::c_void;
        extern "system" {
            fn GetCurrentThread() -> *mut c_void;
            fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
        }
        const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

/// Группы треков, которые похожи на один и тот же в нескольких папках.
/// Пишет строку в журнал действий: этим пользуются и сетевые потоки.
pub fn log_action(what: &str) {
    let path = data_dir().join("actions.log");
    // Больше двух мегабайт не держим: журнал нужен для свежих событий.
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 2 * 1024 * 1024 {
            let _ = std::fs::remove_file(&path);
        }
    }
    let line = format!("{} {what}\n", now_text());
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| std::io::Write::write_all(&mut file, line.as_bytes()));
}

/// Время для журнала: «2026-12-14 19:12:34».
pub fn now_text() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0) as i64;
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    let (hour, minute, second) = (rest / 3600, (rest % 3600) / 60, rest % 60);
    // Календарь по алгоритму Howard Hinnant: без внешних библиотек.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}
