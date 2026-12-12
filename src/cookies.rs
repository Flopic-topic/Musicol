//! Хранение токенов входа: шифрование через DPAPI Windows.
//!
//! Токены не лежат в открытом виде: `CryptProtectData` привязывает шифр
//! к учётной записи пользователя, и файл бесполезен на другой машине.

use std::path::{Path, PathBuf};

/// Шифрует строку для текущего пользователя.
pub fn protect(text: &str) -> Option<Vec<u8>> {
    dpapi(text.as_bytes(), true)
}

/// Расшифровывает то, что вернул `protect`.
pub fn unprotect(data: &[u8]) -> Option<String> {
    let bytes = dpapi(data, false)?;
    String::from_utf8(bytes).ok()
}

/// Куда пишется зашифрованный токен движка.
pub fn token_path(engine: &str) -> PathBuf {
    crate::app::data_dir()
        .join("web")
        .join(format!("{engine}.token"))
}

/// Сохраняет токен движка зашифрованным.
pub fn save_token(engine: &str, token: &str) -> Result<(), String> {
    let path = token_path(engine);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let data = protect(token).ok_or("DPAPI не зашифровал токен")?;
    std::fs::write(&path, data).map_err(|error| error.to_string())
}

/// Читает токен движка, если он есть.
pub fn load_token(engine: &str) -> Option<String> {
    let data = std::fs::read(token_path(engine)).ok()?;
    unprotect(&data)
}

/// Удаляет сохранённый токен.
pub fn forget_token(engine: &str) {
    let _ = std::fs::remove_file(token_path(engine));
}

/// Есть ли сохранённый вход для движка.
pub fn has_token(engine: &str) -> bool {
    token_path(engine).is_file()
}

#[cfg(windows)]
fn dpapi(input: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use std::ffi::c_void;

    #[repr(C)]
    struct DataBlob {
        size: u32,
        data: *mut u8,
    }

    extern "system" {
        fn CryptProtectData(
            data_in: *const DataBlob,
            description: *const u16,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            data_in: *const DataBlob,
            description: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    unsafe {
        let mut buffer = input.to_vec();
        let data_in = DataBlob {
            size: buffer.len() as u32,
            data: buffer.as_mut_ptr(),
        };
        let mut data_out = DataBlob {
            size: 0,
            data: std::ptr::null_mut(),
        };
        let ok = if encrypt {
            CryptProtectData(
                &data_in,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut data_out,
            )
        } else {
            CryptUnprotectData(
                &data_in,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut data_out,
            )
        };
        if ok == 0 || data_out.data.is_null() {
            return None;
        }
        let result = std::slice::from_raw_parts(data_out.data, data_out.size as usize).to_vec();
        LocalFree(data_out.data as *mut c_void);
        Some(result)
    }
}

#[cfg(not(windows))]
fn dpapi(_input: &[u8], _encrypt: bool) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_not_stored_in_clear() {
        let engine = format!("test-{}", crate::model::now_secs());
        save_token(&engine, "secret-token-123").expect("токен сохраняется");
        assert!(has_token(&engine));

        let raw = std::fs::read(token_path(&engine)).expect("файл есть");
        assert!(
            !raw.windows(6).any(|window| window == b"secret"),
            "токен лежит открытым текстом"
        );
        assert_eq!(load_token(&engine).as_deref(), Some("secret-token-123"));

        forget_token(&engine);
        assert!(!has_token(&engine));
    }

    #[test]
    fn garbage_does_not_decrypt() {
        assert!(unprotect(b"not encrypted at all").is_none());
    }

    #[test]
    fn empty_text_round_trips() {
        let data = protect("").expect("DPAPI");
        assert_eq!(unprotect(&data).as_deref(), Some(""));
    }
}
