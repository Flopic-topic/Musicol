//! Плейлисты M3U/M3U8: обмен с другими плеерами без потери порядка.

use std::path::{Path, PathBuf};

/// Разбирает плейлист: пустые строки и `#EXTINF` пропускаются, относительные
/// пути считаются от папки самого файла.
pub fn parse(text: &str, base: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let path = PathBuf::from(line);
        let path = if path.is_absolute() {
            path
        } else {
            base.join(path)
        };
        if !result.contains(&path) {
            result.push(path);
        }
    }
    result
}

/// Собирает плейлист: заголовок и по строке `#EXTINF` на каждый трек.
pub fn build<'a, I>(entries: I) -> String
where
    I: IntoIterator<Item = (&'a str, &'a str, u64, &'a Path)>,
{
    let mut out = String::from("#EXTM3U\n");
    for (artist, title, duration_ms, path) in entries {
        let label = if artist.trim().is_empty() {
            title.to_string()
        } else {
            format!("{artist} — {title}")
        };
        out.push_str(&format!("#EXTINF:{},{label}\n", duration_ms / 1000));
        out.push_str(&format!("{}\n", path.display()));
    }
    out
}

/// Сравнивает пути без учёта регистра: в Windows один файл может быть записан по-разному.
pub fn same_path(left: &Path, right: &Path) -> bool {
    let left = left.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
    let right = right.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
    left == right || left.replace('/', "\\") == right.replace('/', "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn читает_плейлист_и_относительные_пути() {
        let text = "#EXTM3U\n#EXTINF:215,Кошка — Пыль\nmusic/a.mp3\n\nC:\\Music\\b.mp3\n#EXTINF:1,x\nmusic/a.mp3\n";
        let base = Path::new("C:\\lists");
        let paths = parse(text, base);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], PathBuf::from("C:\\lists/music/a.mp3"));
        assert!(paths[1].is_absolute());
    }

    #[test]
    fn пишет_и_читает_туда_обратно() {
        let files = [
            ("Кошка", "Пыль", 215_000u64, Path::new("C:\\music\\1.mp3")),
            ("", "Без автора", 65_000, Path::new("C:\\music\\2.mp3")),
        ];
        let text = build(files.iter().map(|(artist, title, ms, path)| (*artist, *title, *ms, *path)));
        assert!(text.starts_with("#EXTM3U\n"));
        assert!(text.contains("#EXTINF:215,Кошка — Пыль"));
        assert!(text.contains("#EXTINF:65,Без автора"));
        let paths = parse(&text, Path::new("C:\\"));
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], PathBuf::from("C:\\music\\1.mp3"));
    }

    #[test]
    fn пути_сравниваются_без_регистра() {
        assert!(same_path(
            Path::new(r"\\?\C:\Music\A.mp3"),
            Path::new("c:\\music\\a.mp3")
        ));
        assert!(!same_path(Path::new("C:\\Music\\a.mp3"), Path::new("C:\\Music\\b.mp3")));
    }
}
