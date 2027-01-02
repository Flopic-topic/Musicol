//! Связь с Windows: иконка в трее, System Media Transport Controls,
//! автозапуск, буфер обмена и приоритеты процессов.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};

/// Постоянная личность значка в трее: Windows помнит её между запусками.
const TRAY_GUID: u128 = 0x8b1f_4c71_2a6d_4f0e_9c53_77a2_1d84_be60;
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// События, приходящие из системы: трей и медиа-клавиши.
#[derive(Debug, Clone)]
pub enum SysEvent {
    Show,
    Quit,
    Toggle,
    Play,
    Pause,
    Next,
    Prev,
    Stop,
    SeekTo(u64),
    SeekBy(i64),
    Raise,
}

/// Что показать в системном оверлее.
pub struct NowPlaying<'a> {
    pub track_id: i64,
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub duration: Duration,
    pub position: Duration,
    pub playing: bool,
    pub cover: Option<&'a Path>,
}

/// Интеграция с Windows: иконка в трее и System Media Transport Controls.
pub struct System {
    _tray: Option<TrayIcon>,
    _menu: Menu,
    show_item: MenuItem,
    toggle_item: MenuItem,
    next_item: MenuItem,
    quit_item: MenuItem,
    media: Option<MediaControls>,
    rx: Receiver<SysEvent>,
    last_track: Option<i64>,
    last_playing: Option<bool>,
    last_position_sec: u64,
    cover_cache: Option<(i64, PathBuf)>,
    /// Обложка готовится в фоне, чтобы кадр не ждал чтения тегов и диска.
    cover_rx: Option<Receiver<Option<String>>>,
    /// Последняя подсказка трея: Shell_NotifyIcon нельзя дёргать каждый кадр.
    tray_tip: String,
    pending_meta: Option<(i64, String, String, String, Duration)>,
}

impl System {
    pub fn start(hwnd: Option<*mut std::ffi::c_void>) -> Self {
        let (tx, rx) = channel();

        let menu = Menu::new();
        let show_item = MenuItem::new("Показать Musicol", true, None);
        let toggle_item = MenuItem::new("Пауза / Играть", true, None);
        let next_item = MenuItem::new("Следующий трек", true, None);
        let quit_item = MenuItem::new("Выход", true, None);
        let separator = PredefinedMenuItem::separator();
        let _ = menu.append_items(&[
            &show_item,
            &toggle_item,
            &next_item,
            &separator,
            &quit_item,
        ]);

        // Без GUID: идентификатор привязывается к пути exe, и после смены
        // имени файла Windows перестаёт показывать значок вовсе.
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu.clone()))
            .with_tooltip("Musicol")
            .with_icon(make_icon())
            .build()
            .ok();

        let media = hwnd.and_then(|hwnd| {
            let config = PlatformConfig {
                dbus_name: "musicol",
                display_name: "Musicol",
                hwnd: Some(hwnd),
            };
            let mut controls = MediaControls::new(config).ok()?;
            let tx = tx.clone();
            controls
                .attach(move |event| {
                    let mapped = match event {
                        MediaControlEvent::Play => Some(SysEvent::Play),
                        MediaControlEvent::Pause => Some(SysEvent::Pause),
                        MediaControlEvent::Toggle => Some(SysEvent::Toggle),
                        MediaControlEvent::Next => Some(SysEvent::Next),
                        MediaControlEvent::Previous => Some(SysEvent::Prev),
                        MediaControlEvent::Stop => Some(SysEvent::Stop),
                        MediaControlEvent::SetPosition(position) => {
                            Some(SysEvent::SeekTo(position.0.as_millis() as u64))
                        }
                        MediaControlEvent::SeekBy(direction, delta) => {
                            let ms = delta.as_millis() as i64;
                            Some(SysEvent::SeekBy(match direction {
                                souvlaki::SeekDirection::Forward => ms,
                                souvlaki::SeekDirection::Backward => -ms,
                            }))
                        }
                        // Системный микшер не должен переписывать наш уровень: он приходит
                        // сюда при каждом изменении громкости ОС и затирал сохранённые 75%.
                        MediaControlEvent::SetVolume(_) => None,
                        MediaControlEvent::Raise => Some(SysEvent::Raise),
                        MediaControlEvent::Quit => Some(SysEvent::Quit),
                        _ => None,
                    };
                    if let Some(mapped) = mapped {
                        let _ = tx.send(mapped);
                    }
                })
                .ok()?;
            Some(controls)
        });

        Self {
            _tray: tray,
            _menu: menu,
            show_item,
            toggle_item,
            next_item,
            quit_item,
            media,
            rx,
            last_track: None,
            last_playing: None,
            last_position_sec: u64::MAX,
            cover_cache: None,
            cover_rx: None,
            pending_meta: None,
            tray_tip: String::new(),
        }
    }

    pub fn media_available(&self) -> bool {
        self.media.is_some()
    }

    /// Убирает значок из трея и отцепляет медиа-клавиши при выходе.
    /// Если процесс убить принудительно, Windows оставляет «призрак» до наведения курсора.
    pub fn shutdown(&mut self) {
        if let Some(tray) = self._tray.take() {
            let _ = tray.set_visible(false);
            drop(tray);
        }
        if let Some(mut controls) = self.media.take() {
            let _ = controls.detach();
        }
    }

    pub fn tray_available(&self) -> bool {
        self._tray.is_some()
    }

    /// Убирает иконку из трея перед завершением процесса. Без этого Windows
    /// оставляет «призрак» значка, а после перезапусков их копится несколько.
    pub fn hide_tray(&mut self) {
        if let Some(tray) = self._tray.as_ref() {
            let _ = tray.set_visible(false);
        }
        self._tray = None;
    }

    /// Забирает накопившиеся события системы.
    pub fn poll(&mut self) -> Vec<SysEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            events.push(event);
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let id = event.id();
            if id == self.show_item.id() {
                events.push(SysEvent::Show);
            } else if id == self.toggle_item.id() {
                events.push(SysEvent::Toggle);
            } else if id == self.next_item.id() {
                events.push(SysEvent::Next);
            } else if id == self.quit_item.id() {
                events.push(SysEvent::Quit);
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => events.push(SysEvent::Show),
                _ => {}
            }
        }
        events
    }

    /// Обновляет оверлей Windows и подсказку в трее.
    pub fn update(&mut self, now: NowPlaying<'_>) {
        if let Some(tray) = self._tray.as_ref() {
            let tooltip = if now.title.is_empty() {
                "Musicol".to_string()
            } else {
                format!("Musicol — {} — {}", now.artist, now.title)
            };
            // Оболочку Windows дёргаем только когда текст реально изменился:
            // вызов на каждый кадр забивал очередь сообщений и подвешивал окно.
            if tooltip != self.tray_tip {
                self.tray_tip = tooltip;
                let _ = tray.set_tooltip(Some(self.tray_tip.clone()));
            }
        }

        let track_changed = self.last_track != Some(now.track_id);
        if track_changed {
            self.last_track = Some(now.track_id);
            self.last_position_sec = u64::MAX;
            self.pending_meta = Some((
                now.track_id,
                now.title.to_string(),
                now.artist.to_string(),
                now.album.to_string(),
                now.duration,
            ));
            // Обложку читаем и раскладываем во временный файл в фоне.
            let (tx, rx) = channel();
            self.cover_rx = Some(rx);
            let track_id = now.track_id;
            let path = now.cover.map(|value| value.to_path_buf());
            let cached = self
                .cover_cache
                .as_ref()
                .filter(|(cached_id, path)| *cached_id == track_id && path.is_file())
                .map(|(_, path)| to_file_url(path));
            match cached {
                Some(url) => {
                    let _ = tx.send(Some(url));
                }
                None => {
                    std::thread::spawn(move || {
                        let url = path.and_then(|path| cover_url_for(track_id, &path));
                        let _ = tx.send(url);
                    });
                }
            }
        }

        // Готова ли обложка — тогда отправляем метаданные в систему.
        if let Some(rx) = self.cover_rx.as_ref() {
            if let Ok(url) = rx.try_recv() {
                self.cover_rx = None;
                if let Some((track_id, title, artist, album, duration)) = self.pending_meta.take() {
                    if let Some(media) = self.media.as_mut() {
                        let metadata = MediaMetadata {
                            title: Some(&title),
                            artist: Some(&artist),
                            album: Some(&album),
                            cover_url: url.as_deref(),
                            duration: Some(duration),
                        };
                        let _ = media.set_metadata(metadata);
                    }
                    if let Some(url) = &url {
                        if let Some(path) = from_file_url(url) {
                            self.cover_cache = Some((track_id, path));
                        }
                    }
                }
            } else if let Some(media) = self.media.as_mut() {
                // Пока обложка готовится, не держим интерфейс: показываем текст сразу.
                if let Some((_, title, artist, album, duration)) = self.pending_meta.as_ref() {
                    let metadata = MediaMetadata {
                        title: Some(title),
                        artist: Some(artist),
                        album: Some(album),
                        cover_url: None,
                        duration: Some(*duration),
                    };
                    let _ = media.set_metadata(metadata);
                }
            }
        }

        let position = MediaPosition(now.position);
        let playback = if now.playing {
            MediaPlayback::Playing {
                progress: Some(position),
            }
        } else if now.position.as_millis() == 0 {
            MediaPlayback::Stopped
        } else {
            MediaPlayback::Paused {
                progress: Some(position),
            }
        };

        let changed_state = self.last_playing != Some(now.playing);
        let second = now.position.as_secs();
        if changed_state || second != self.last_position_sec {
            self.last_playing = Some(now.playing);
            self.last_position_sec = second;
            if let Some(media) = self.media.as_mut() {
                let _ = media.set_playback(playback);
            }
        }
    }
}

/// Читает обложку и раскладывает во временный файл — выполняется в фоне.
fn cover_url_for(track_id: i64, source: &Path) -> Option<String> {
    let bytes = crate::library::artwork_bytes(source)?;
    let dir = crate::model::temp_sub("covers");
    std::fs::create_dir_all(&dir).ok()?;
    let target = dir.join(format!("smc-{track_id}.jpg"));
    std::fs::write(&target, bytes).ok()?;
    Some(to_file_url(&target))
}

fn to_file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut result = String::from("file:///");
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'_' | b'.' | b'~' => {
                result.push(byte as char)
            }
            b' ' => result.push_str("%20"),
            _ => result.push_str(&format!("%{byte:02X}")),
        }
    }
    result
}

fn from_file_url(url: &str) -> Option<PathBuf> {
    let rest = url.trim_start_matches("file:///");
    let bytes = rest.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(&rest[index + 1..index + 3], 16) {
                decoded.push(value);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    let text = String::from_utf8_lossy(&decoded);
    Some(PathBuf::from(text.replace('/', "\\")))
}

/// Иконка трея: скруглённый логотип из assets/logo.png, иначе — нарисованный круг.
pub fn make_icon() -> tray_icon::Icon {
    const LOGO: &[u8] = include_bytes!("../assets/logo.png");
    if let Ok(image) = image::load_from_memory(LOGO) {
        let small = image.resize(32, 32, image::imageops::FilterType::Triangle).to_rgba8();
        if let Ok(icon) = tray_icon::Icon::from_rgba(small.into_raw(), 32, 32) {
            return icon;
        }
    }
    const SIZE: u32 = 32;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    let center = SIZE as f32 / 2.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 + 0.5 - center;
            let dy = y as f32 + 0.5 - center;
            let distance = (dx * dx + dy * dy).sqrt();
            let index = ((y * SIZE + x) * 4) as usize;
            if distance > center - 0.5 {
                pixels[index + 3] = 0;
                continue;
            }
            let (r, g, b) = if distance > center - 7.0 {
                (30, 215, 96)
            } else {
                (18, 18, 18)
            };
            // Нота: вертикальный штрих и головка.
            let stem = (dx - 3.5).abs() < 1.6 && dy < 6.0 && dy > -7.0;
            let head = (dx + 1.0).powi(2) + (dy - 6.0).powi(2) < 20.0;
            let (r, g, b) = if stem || head { (30, 215, 96) } else { (r, g, b) };
            pixels[index] = r;
            pixels[index + 1] = g;
            pixels[index + 2] = b;
            pixels[index + 3] = 255;
        }
    }
    tray_icon::Icon::from_rgba(pixels, SIZE, SIZE).unwrap_or_else(|_| {
        tray_icon::Icon::from_rgba(vec![30, 215, 96, 255], 1, 1).expect("иконка")
    })
}

/// Сколько ядер у машины: от этого зависит число потоков поиска.
pub fn cpu_count() -> usize {
    std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(4)
}

/// Открывает ссылку в браузере по умолчанию.
pub fn open_url(url: &str) {
    let _ = hidden_command("cmd")
        .args(["/C", "start", "", url])
        .spawn();
}

/// Читает текст из буфера обмена через PowerShell, без мелькания консоли.
pub fn read_clipboard_text() -> Option<String> {
    let output = hidden_command("powershell")
        .args(["-NoProfile", "-Command", "Get-Clipboard -Raw"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn hidden_command(program: &str) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

const AUTOSTART_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// Включён ли автозапуск: состояние кэширует вызывающий, `reg.exe` — не для каждого кадра.
pub fn autostart_enabled() -> bool {
    let output = hidden_command("reg")
        .args(["query", AUTOSTART_KEY, "/v", "Musicol"])
        .output();
    match output {
        Ok(output) => output.status.success(),
        Err(_) => false,
    }
}

/// Включает или выключает автозапуск с Windows.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let exe = crate::app::plain_path(&exe);
    let output = if enabled {
        hidden_command("reg")
            .args([
                "add",
                AUTOSTART_KEY,
                "/v",
                "Musicol",
                "/t",
                "REG_SZ",
                "/d",
                &format!("\"{}\"", exe.display()),
                "/f",
            ])
            .output()
    } else {
        hidden_command("reg")
            .args(["delete", AUTOSTART_KEY, "/v", "Musicol", "/f"])
            .output()
    };
    match output {
        Ok(output) if output.status.success() => Ok(()),
        Ok(_) => Err("реестр не принял команду".to_string()),
        Err(error) => Err(error.to_string()),
    }
}

/// Привязывает расширения к Musicol в HKCU (пользовательские настройки, не HKLM).
pub fn set_file_association(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let exe = crate::app::plain_path(&exe);
    let mut ok = true;
    for ext in ["mp3", "flac", "m4a", "wav", "ogg", "opus", "m3u", "cue"] {
        let prog = format!("Musicol.{ext}");
        if enabled {
            let command_key = format!(r"HKCU\Software\Classes\{prog}\shell\open\command");
            let ext_key = format!(r"HKCU\Software\Classes\.{ext}");
            let first = hidden_command("reg")
                .args([
                    "add",
                    &command_key,
                    "/ve",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &format!("\"{}\" \"%1\"", exe.display()),
                    "/f",
                ])
                .output();
            let second = hidden_command("reg")
                .args(["add", &ext_key, "/ve", "/t", "REG_SZ", "/d", &prog, "/f"])
                .output();
            ok = ok
                && first.map(|out| out.status.success()).unwrap_or(false)
                && second.map(|out| out.status.success()).unwrap_or(false);
        } else {
            let _ = hidden_command("reg")
                .args(["delete", &format!(r"HKCU\Software\Classes\{prog}"), "/f"])
                .output();
            let _ = hidden_command("reg")
                .args(["delete", &format!(r"HKCU\Software\Classes\.{ext}"), "/f"])
                .output();
        }
    }
    if ok {
        Ok(())
    } else {
        Err("реестр не принял команду".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_url_round_trips() {
        let path = PathBuf::from("C:\\Users\\Иван\\Музыка\\обложка 1.jpg");
        let url = to_file_url(&path);
        assert!(url.starts_with("file:///C:/"), "{url}");
        assert!(url.contains("%20"), "{url}");
        assert_eq!(from_file_url(&url).as_deref(), Some(path.as_path()));
    }

    #[test]
    fn cpu_count_is_sane() {
        assert!(cpu_count() >= 1);
    }

    #[test]
    fn tray_icon_is_built() {
        let _icon = make_icon();
    }

    #[test]
    #[ignore]
    fn live_autostart_round_trip() {
        let before = autostart_enabled();
        set_autostart(true).expect("включение автозапуска");
        assert!(autostart_enabled());
        set_autostart(false).expect("выключение автозапуска");
        assert!(!autostart_enabled());
        if before {
            let _ = set_autostart(true);
        }
    }
}

/// Глобальные горячие клавиши: отдельный поток с очередью сообщений Windows.
pub struct GlobalHotkeys {
    #[cfg(windows)]
    thread_id: std::sync::Arc<std::sync::atomic::AtomicU32>,
    #[cfg(windows)]
    handle: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
impl GlobalHotkeys {
    pub fn start(
        bindings: Vec<(String, u32, u32)>,
        sender: std::sync::mpsc::Sender<String>,
    ) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;
        let thread_id = Arc::new(AtomicU32::new(0));
        let id_for_thread = thread_id.clone();
        let handle = std::thread::Builder::new()
            .name("musicol-global-keys".into())
            .spawn(move || unsafe {
                #[repr(C)]
                struct Msg {
                    hwnd: *mut std::ffi::c_void,
                    message: u32,
                    wparam: usize,
                    lparam: isize,
                    time: u32,
                    pt: [i32; 2],
                    private: u32,
                }
                extern "system" {
                    fn RegisterHotKey(hwnd: *mut std::ffi::c_void, id: i32, modifiers: u32, vk: u32) -> i32;
                    fn GetMessageW(msg: *mut Msg, hwnd: *mut std::ffi::c_void, min: u32, max: u32) -> i32;
                    fn PostThreadMessageW(tid: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
                    fn GetCurrentThreadId() -> u32;
                }
                const WM_HOTKEY: u32 = 0x0312;
                let tid = GetCurrentThreadId();
                id_for_thread.store(tid, Ordering::SeqCst);
                let mut actions: std::collections::HashMap<i32, String> = std::collections::HashMap::new();
                for (index, (action, modifiers, vk)) in bindings.iter().enumerate() {
                    let id = index as i32 + 1;
                    if RegisterHotKey(std::ptr::null_mut(), id, *modifiers, *vk) != 0 {
                        actions.insert(id, action.clone());
                    } else {
                        crate::app::log_line(&format!(
                            "глобальная клавиша «{action}» занята другой программой"
                        ));
                    }
                }
                let mut msg: Msg = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY {
                        if let Some(action) = actions.get(&(msg.wparam as i32)) {
                            let _ = sender.send(action.clone());
                        }
                    }
                }
                let _ = PostThreadMessageW(tid, 0x0012, 0, 0);
            })
            .ok();
        Self { thread_id, handle }
    }
}

#[cfg(windows)]
impl Drop for GlobalHotkeys {
    fn drop(&mut self) {
        extern "system" {
            fn PostThreadMessageW(tid: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
        }
        let tid = self.thread_id.load(std::sync::atomic::Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                PostThreadMessageW(tid, 0x0012, 0, 0);
            }
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(not(windows))]
impl GlobalHotkeys {
    pub fn start(
        _bindings: Vec<(String, u32, u32)>,
        _sender: std::sync::mpsc::Sender<String>,
    ) -> Self {
        Self {}
    }
}

/// Копирует файл в буфер обмена как файл (CF_HDROP): его можно вставить в чат.
#[cfg(windows)]
pub fn copy_file_to_clipboard(path: &std::path::Path) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    #[repr(C)]
    struct DropFiles {
        p_filesize: u32,
        pt_x: i32,
        pt_y: i32,
        non_client: i32,
        wide: i32,
    }
    extern "system" {
        fn OpenClipboard(hwnd: *mut c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn CloseClipboard() -> i32;
        fn SetClipboardData(format: u32, memory: *mut c_void) -> *mut c_void;
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(memory: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(memory: *mut c_void) -> i32;
        fn GlobalFree(memory: *mut c_void) -> *mut c_void;
    }
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.push(0);
    let header = std::mem::size_of::<DropFiles>();
    let bytes = wide.len() * 2;
    let total = header + bytes;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("буфер обмена занят".to_string());
        }
        EmptyClipboard();
        let memory = GlobalAlloc(0x0002 | 0x0040, total);
        if memory.is_null() {
            CloseClipboard();
            return Err("нет памяти для буфера".to_string());
        }
        let pointer = GlobalLock(memory) as *mut u8;
        if pointer.is_null() {
            GlobalFree(memory);
            CloseClipboard();
            return Err("буфер недоступен".to_string());
        }
        let header_value = DropFiles {
            p_filesize: header as u32,
            pt_x: 0,
            pt_y: 0,
            non_client: 0,
            wide: 1,
        };
        std::ptr::copy_nonoverlapping(
            &header_value as *const DropFiles as *const u8,
            pointer,
            header,
        );
        std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, pointer.add(header), bytes);
        GlobalUnlock(memory);
        // CF_HDROP = 15; при успехе память забирает система.
        if SetClipboardData(15, memory).is_null() {
            GlobalFree(memory);
            CloseClipboard();
            return Err("система не приняла файл".to_string());
        }
        CloseClipboard();
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn copy_file_to_clipboard(path: &std::path::Path) -> Result<(), String> {
    let _ = path;
    Err("буфер файлов доступен только в Windows".to_string())
}
