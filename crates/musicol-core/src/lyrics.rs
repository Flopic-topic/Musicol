/// Текст песни: обычный или синхронизированный (LRC).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LyricsDoc {
    /// Пары «миллисекунды от начала — строка».
    pub synced: Vec<(u64, String)>,
    /// Текст без таймкодов, построчно.
    pub plain: String,
}

impl LyricsDoc {
    pub fn parse(raw: &str) -> Self {
        let mut synced: Vec<(u64, String)> = Vec::new();
        let mut plain_lines: Vec<String> = Vec::new();

        for line in raw.lines() {
            let mut rest = line.trim();
            if rest.is_empty() {
                continue;
            }

            let mut stamps: Vec<u64> = Vec::new();
            loop {
                if !rest.starts_with('[') {
                    break;
                }
                let Some(end) = rest.find(']') else { break };
                let inside = &rest[1..end];
                if let Some(ms) = parse_stamp(inside) {
                    stamps.push(ms);
                }
                rest = rest[end + 1..].trim_start();
            }

            if stamps.is_empty() {
                plain_lines.push(line.trim().to_string());
            } else {
                let text = rest.trim().to_string();
                for stamp in stamps {
                    synced.push((stamp, text.clone()));
                }
            }
        }

        synced.sort_by_key(|(time, _)| *time);

        Self {
            synced,
            plain: plain_lines.join("\n"),
        }
    }

    pub fn from_plain(text: &str) -> Self {
        Self {
            synced: Vec::new(),
            plain: text.trim().to_string(),
        }
    }

    pub fn is_synced(&self) -> bool {
        !self.synced.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.synced.iter().all(|(_, line)| line.trim().is_empty()) && self.plain.trim().is_empty()
    }

    /// Индекс строки, которая звучит в указанный момент.
    pub fn line_at(&self, position_ms: u64) -> Option<usize> {
        if self.synced.is_empty() {
            return None;
        }
        let mut current = 0usize;
        for (index, (time, _)) in self.synced.iter().enumerate() {
            if *time <= position_ms {
                current = index;
            } else {
                break;
            }
        }
        Some(current)
    }

    /// Всё, что можно записать в тег: синхронизированный LRC, если он есть.
    pub fn as_tag_text(&self) -> String {
        if self.is_synced() {
            let mut out = String::new();
            for (time, line) in &self.synced {
                let minutes = time / 60_000;
                let seconds = (time % 60_000) / 1000;
                let hundredths = (time % 1000) / 10;
                out.push_str(&format!("[{minutes:02}:{seconds:02}.{hundredths:02}]{line}\n"));
            }
            out
        } else {
            self.plain.clone()
        }
    }
}

/// `[mm:ss.xx]`, `[mm:ss:xx]` или `[mm:ss]` — в миллисекунды. Метаданные вида `[ar:...]` отбрасываются.
fn parse_stamp(inside: &str) -> Option<u64> {
    let mut parts = inside.split(':');
    let minutes: u64 = parts.next()?.trim().parse().ok()?;
    let seconds_part = parts.next()?;
    let (seconds, fraction) = match parts.next() {
        Some(frac) => {
            let seconds: u64 = seconds_part.trim().parse().ok()?;
            (seconds, frac.trim().to_string())
        }
        None => {
            let mut split = seconds_part.split('.');
            let seconds: u64 = split.next()?.trim().parse().ok()?;
            (seconds, split.next().unwrap_or("0").trim().to_string())
        }
    };
    if seconds >= 60 {
        return None;
    }
    let fraction_ms: u64 = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<u64>().ok()? * 100,
        2 => fraction.parse::<u64>().ok()? * 10,
        _ => fraction[..3].parse::<u64>().ok()?,
    };
    Some(minutes * 60_000 + seconds * 1000 + fraction_ms.min(999))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synced_lyrics_and_finds_current_line() {
        let raw = "[ar:Кино]\n[00:12.50]Первая строка\n[00:20.00]Вторая строка\n[01:05.10]Третья";
        let doc = LyricsDoc::parse(raw);
        assert!(doc.is_synced());
        assert_eq!(doc.synced.len(), 3);
        assert_eq!(doc.synced[0].0, 12_500);
        assert_eq!(doc.line_at(0), Some(0));
        assert_eq!(doc.line_at(15_000), Some(0));
        assert_eq!(doc.line_at(21_000), Some(1));
        assert_eq!(doc.line_at(65_100), Some(2));
    }

    #[test]
    fn keeps_plain_text_without_timestamps() {
        let doc = LyricsDoc::parse("Просто текст\nВторая строка");
        assert!(!doc.is_synced());
        assert_eq!(doc.plain, "Просто текст\nВторая строка");
        assert_eq!(doc.line_at(1000), None);
    }

    #[test]
    fn round_trips_to_lrc() {
        let doc = LyricsDoc::parse("[00:01.00]Раз\n[00:02.50]Два");
        let text = doc.as_tag_text();
        let again = LyricsDoc::parse(&text);
        assert_eq!(doc.synced, again.synced);
    }
}

#[cfg(test)]
mod lyric_tests {
    use super::*;

    #[test]
    fn parses_synced_lines() {
        let text = "[00:12.50]Первая строка\n[00:15.00]Вторая строка";
        let doc = LyricsDoc::parse(text);
        assert!(!doc.is_empty());
        assert!(doc.synced.len() >= 2, "{:?}", doc.synced);
        assert_eq!(doc.synced[0].1, "Первая строка");
    }

    #[test]
    fn parses_plain_text() {
        let doc = LyricsDoc::parse("просто текст без времени");
        assert!(!doc.is_empty());
        assert!(doc.synced.is_empty());
    }

    #[test]
    fn empty_text_is_empty_doc() {
        let doc = LyricsDoc::parse("   ");
        assert!(doc.is_empty());
    }

    #[test]
    fn finds_current_line_by_time() {
        let text = "[00:01.00]Раз\n[00:10.00]Два";
        let doc = LyricsDoc::parse(text);
        let line = doc.line_at(11_000);
        assert_eq!(line, Some(1), "{:?}", doc.synced);
    }
}
