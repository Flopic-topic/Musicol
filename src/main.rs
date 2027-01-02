#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Ядро вынесено в отдельный пакет: пути crate::model, crate::net и остальные
// остаются рабочими, потому что имена приходят из musicol_core.
pub use musicol_core::{
    art, audio, browser_login, columns, cookies, cue, db, decor, eq, gain, library, logo, lyrics, m3u, model,
    names, paths, plugins, smart, svgpath, sync, tags, theme,
};
pub use musicol_fetch::{accounts, listenbrainz, net, transfer};

mod app;
mod discord;
mod i18n;
mod icons;
mod keys;
mod mini;
mod system;
mod ui;

/// Один экземпляр приложения: вторая копия показывает уже запущенное окно.
pub mod single {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[cfg(windows)]
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attributes: *mut c_void, owner: i32, name: *const u16) -> *mut c_void;
        fn CreateEventW(attributes: *mut c_void, manual: i32, initial: i32, name: *const u16)
            -> *mut c_void;
        fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> *mut c_void;
        fn SetEvent(handle: *mut c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
        fn GetLastError() -> u32;
    }

    pub static SHOW: AtomicBool = AtomicBool::new(false);

    /// Замок текущего запуска: его нужно отпустить перед перезапуском.
    static MUTEX: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    /// Отпускает однопользовательский замок, чтобы новая копия могла стартовать.
    #[cfg(windows)]
    pub fn release() {
        let handle = MUTEX.swap(0, Ordering::SeqCst) as *mut c_void;
        if !handle.is_null() {
            unsafe {
                CloseHandle(handle);
            }
        }
    }

    #[cfg(not(windows))]
    pub fn release() {}

    const ERROR_ALREADY_EXISTS: u32 = 183;
    const EVENT_ACCESS: u32 = 0x0002;
    const INFINITE: u32 = u32::MAX;
    const MUTEX_NAME: &str = "Local\\MusicolSingleInstance";
    const EVENT_NAME: &str = "Local\\MusicolShowWindow";

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[cfg(windows)]
    pub fn acquire() -> bool {
        let name = wide(MUTEX_NAME);
        unsafe {
            let handle = CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
            if !handle.is_null() {
                MUTEX.store(handle as usize, Ordering::SeqCst);
            }
            if handle.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
                let event_name = wide(EVENT_NAME);
                let event = OpenEventW(EVENT_ACCESS, 0, event_name.as_ptr());
                if !event.is_null() {
                    SetEvent(event);
                }
                return false;
            }
            watch_show_event();
        }
        true
    }

    #[cfg(windows)]
    fn watch_show_event() {
        let event_name = wide(EVENT_NAME);
        unsafe {
            let event = CreateEventW(std::ptr::null_mut(), 0, 0, event_name.as_ptr());
            if event.is_null() {
                return;
            }
            let handle = event as usize;
            std::thread::spawn(move || loop {
                WaitForSingleObject(handle as *mut c_void, INFINITE);
                SHOW.store(true, Ordering::SeqCst);
            });
        }
    }

    #[cfg(not(windows))]
    pub fn acquire() -> bool {
        true
    }
}

/// Размер главного окна из прошлого запуска.
fn saved_window_size() -> Option<[f32; 2]> {
    let path = std::env::var("APPDATA").ok()?;
    let text = std::fs::read_to_string(
        std::path::Path::new(&path).join("Musicol").join("config.json"),
    )
    .ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let size = json.get("main_window")?.as_array()?;
    let width = size.first()?.as_f64()? as f32;
    let height = size.get(1)?.as_f64()? as f32;
    (width >= 300.0 && height >= 200.0).then_some([width, height])
}

fn main() -> eframe::Result {
    if !single::acquire() {
        return Ok(());
    }

    app::rotate_log();

    // Настройки читаем до выбора рендерера и до решения «стартовать в трей».
    if let Some(dir) = std::env::var_os("APPDATA").map(std::path::PathBuf::from) {
        let path = dir.join("Musicol").join("config.json");
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(config) = serde_json::from_str::<app::Config>(&text) {
                crate::theme::apply(&config.settings);
            }
        }
    }
    // Приоритет процесса поднимаем до старта интерфейса: звук меньше спотыкается.
    let start_in_tray = std::env::args().any(|arg| arg == "--tray")
        || crate::theme::settings().start_in_tray;
    app::apply_priority_once();

    // Паники пишем в тот же лог, чтобы причину можно было найти постфактум.
    // У GUI-приложения нет консоли, а библиотеки (rodio, cpal) печатают в stderr:
    // закрытый поток превращает такую печать в панику. Гасим вывод заранее.
    #[cfg(all(windows, not(debug_assertions)))]
    unsafe {
        use std::ffi::c_void;
        extern "system" {
            fn SetStdHandle(kind: u32, handle: *mut c_void) -> i32;
        }
        const STD_OUTPUT: u32 = 0xFFFF_FFF5;
        const STD_ERROR: u32 = 0xFFFF_FFF4;
        let _ = SetStdHandle(STD_OUTPUT, std::ptr::null_mut());
        let _ = SetStdHandle(STD_ERROR, std::ptr::null_mut());
    }
    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|place| format!("{}:{}", place.file(), place.line()))
            .unwrap_or_else(|| "?".to_string());
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|value| value.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "без описания".to_string());
        let backtrace = std::backtrace::Backtrace::force_capture();
        app::log_line(&format!("ПАНИКА: {message} ({location})"));
        app::write_crash_log(&format!(
            "причина: {message}\nместо: {location}\nстек:\n{backtrace}"
        ));
    }));
    // Диагностика перезапуска: тот же путь, что и у кнопки (замок отпускаем,
    // новую копию запускаем напрямую, без cmd).
    if std::env::var("MUSICOL_RESTART_TEST").map(|value| value == "1").unwrap_or(false) {
        if let Ok(exe) = std::env::current_exe() {
            let exe = app::App::plain_path(&exe);
            app::log_line(&format!("тест перезапуска: {}", exe.display()));
            single::release();
            let mut command = std::process::Command::new(&exe);
            for name in ["MUSICOL_PROFILE", "MUSICOL_AUTOPLAY", "MUSICOL_RESTART_TEST"] {
                command.env_remove(name);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const DETACHED_PROCESS: u32 = 0x0000_0008;
                command.creation_flags(DETACHED_PROCESS);
            }
            let _ = command.spawn();
        }
        return Ok(());
    }

    // Настройки читаем до выбора рендерера: иначе он берётся из дефолтов,
    // а не из конфига, и переключение в меню ничего не меняло бы.
    if let Some(dir) = std::env::var_os("APPDATA").map(std::path::PathBuf::from) {
        let path = dir.join("Musicol").join("config.json");
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(config) = serde_json::from_str::<app::Config>(&text) {
                crate::theme::apply(&config.settings);
            }
        }
    }

    let make_options = || eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: {
            let saved = saved_window_size();
            let mut viewport = egui::ViewportBuilder::default()
                .with_inner_size(saved.unwrap_or([1180.0, 760.0]))
                .with_min_inner_size([560.0, 400.0])
                .with_title(app::TITLE);
            if let Some(icon) = logo::window_icon() {
                viewport = viewport.with_icon(icon);
            }
            if start_in_tray {
                // Автозапуск не должен выбрасывать окно поверх работы.
                viewport = viewport.with_visible(false);
            }
            viewport
        },
        ..Default::default()
    };

    app::log_line("запуск окна eframe");
    let result = eframe::run_native(
        "Musicol",
        make_options(),
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    );
    if let Err(error) = &result {
        app::log_line(&format!("окно не открылось: {error}"));
        app::write_crash_log(&format!("eframe: {error}"));
        #[cfg(windows)]
        unsafe {
            use std::ffi::c_void;
            extern "system" {
                fn MessageBoxW(
                    hwnd: *mut c_void,
                    text: *const u16,
                    caption: *const u16,
                    kind: u32,
                ) -> i32;
            }
            let text: Vec<u16> = format!(
                "Musicol не смог открыть окно: {error}\n\nЧаще всего это отсутствие OpenGL в Windows Sandbox/без драйвера видеокарты."
            )
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
            let caption: Vec<u16> = "Musicol".encode_utf16().chain(std::iter::once(0)).collect();
            MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x10);
        }
    }
    result
}
