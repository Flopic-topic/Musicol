//! Строки интерфейса: русский и английский.
//!
//! Основа локализации: любая подпись берётся по ключу, а не пишется в коде.
//! Язык хранится в настройках (`settings.lang`) и переключается на лету.
//!
//! Правило: добавил строку в интерфейс — добавь ключ в обе таблицы. Тест
//! `tables_have_the_same_keys` не даст забыть вторую.

use std::sync::atomic::{AtomicU8, Ordering};

/// Язык интерфейса.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Lang {
        if code.trim().eq_ignore_ascii_case("en") {
            Lang::En
        } else {
            Lang::Ru
        }
    }
}

/// Перевод по исходному русскому тексту: `say("Перемешать")`.
///
/// Так переводится всё, что уже написано в интерфейсе: русский текст остаётся
/// ключом, английский берётся из таблицы ниже. Нет перевода — вернётся тот же
/// русский текст, интерфейс не ломается.
pub fn say(text: &'static str) -> &'static str {
    if lang() == Lang::Ru {
        return text;
    }
    EN_BY_RU
        .iter()
        .find(|(source, _)| *source == text)
        .map(|(_, translated)| *translated)
        .unwrap_or(text)
}

/// Русский текст → английский. Пополняется по разделам интерфейса.
const EN_BY_RU: &[(&str, &str)] = &[
    ("Ничего не играет", "Nothing playing"),
    ("Перемешать", "Shuffle"),
    ("Повтор", "Repeat"),
    ("Пауза (пробел)", "Pause (space)"),
    ("Играть (пробел)", "Play (space)"),
    ("Эквалайзер", "Equalizer"),
    ("Мини-плеер", "Mini player"),
    ("Свернуть в трей", "Minimize to tray"),
    ("Текст песни на весь экран", "Lyrics full screen"),
];

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Переключает язык интерфейса.
pub fn set(lang: Lang) {
    CURRENT.store(if lang == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

/// Текущий язык интерфейса.
pub fn lang() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Ru
    }
}

/// Русские строки.
const RU: &[(&str, &str)] = &[
    ("nav.queue", "Очередь"),
    ("nav.songs", "Все треки"),
    ("nav.favorites", "Избранное"),
    ("nav.folders", "Папки"),
    ("nav.albums", "Альбомы"),
    ("nav.artists", "Исполнители"),
    ("nav.playlists", "Плейлисты"),
    ("nav.fallback", "Раздел"),
    ("top.search", "Поиск по названию, исполнителю, альбому… (Ctrl+F)"),
    ("top.search_settings", "Поиск по настройкам…"),
    ("header.shuffle", "Перемешать"),
    ("header.shuffle.hint", "перемешать все треки в очереди один раз"),
    ("header.to_playlist", "В плейлист"),
    ("header.to_playlist.hint", "сохранить очередь отдельным плейлистом"),
    ("header.duplicates", "Дубликаты"),
    ("header.names", "Имена из файлов"),
    ("header.names.hint", "перечитать исполнителя и название там, где остались адреса сайтов и мусор"),
    ("player.nothing", "Ничего не играет"),
    ("player.custom", "Свои"),
    ("player.eq_preset", "эквалайзер: {}"),
    ("player.to_tray", "Свернуть в трей"),
    ("player.mini", "Мини-плеер"),
    ("player.karaoke", "Текст песни на весь экран"),
    ("player.eq", "Эквалайзер"),
    ("player.shuffle", "Перемешать"),
    ("player.prev", "Предыдущий трек (стрелка вверх)"),
    ("player.pause", "Пауза (пробел)"),
    ("player.play", "Играть (пробел)"),
    ("player.next", "Следующий трек (стрелка вниз)"),
    ("player.repeat", "Повтор"),

    ("view.queue", "Очередь"),
    ("view.songs", "Все треки"),
    ("view.favorites", "Избранное"),
    ("view.folders", "Папки"),
    ("view.folder", "Папка"),
    ("view.albums", "Альбомы"),
    ("view.album", "Альбом"),
    ("view.artists", "Исполнители"),
    ("view.artist", "Исполнитель"),
    ("view.playlists", "Плейлисты"),
    ("view.playlist", "Плейлист"),
    ("view.settings", "Настройки"),
    ("smart.recent", "Недавно добавленные"),
    ("smart.recent.hint", "добавленные за последние 30 дней, свежие сверху"),
    ("smart.most_played", "Чаще всего слушаю"),
    ("smart.most_played.hint", "по числу прослушиваний"),
    ("smart.unplayed", "Ни разу не играли"),
    ("smart.unplayed.hint", "ни одного прослушивания"),
    ("smart.caption", "Умные"),
    ("tab.0", "Оформление"),
    ("tab.1", "Плеер"),
    ("tab.2", "Источники"),
    ("tab.3", "Система"),
    ("page.0.0", "Стили"),
    ("page.0.1", "Фон"),
    ("page.0.2", "Эффекты"),
    ("page.0.3", "Шрифты"),
    ("page.0.4", "Треки"),
    ("page.0.5", "Панели"),
    ("page.1.0", "Звук"),
    ("page.1.1", "Переходы"),
    ("page.2.0", "Сервисы"),
    ("page.2.1", "Загрузки"),
    ("page.2.2", "Тексты"),
    ("page.3.0", "Общие"),
    ("page.3.1", "Клавиши"),
    ("page.3.2", "Аккаунты"),
    ("page.3.3", "Расширения"),
    ("playlists.new", "Новый плейлист"),
    ("playlists.import", "Импорт .m3u"),
    ("playlists.export", "Экспорт в .m3u"),
    ("playlists.empty", "Плейлистов пока нет"),
    ("settings.export_library", "Экспорт библиотеки в .m3u"),
    ("settings.export_library.hint", "весь список треков одним плейлистом — для переноса или резерва"),
    ("settings.import_playlist", "Импорт .m3u"),
    ("settings.import_playlist.hint", "добавить чужие плейлисты как новые"),
    ("settings.language", "Язык"),
    ("settings.language.hint", "English — черновик: переведены меню, разделы и настройки"),
];

/// Английские строки.
const EN: &[(&str, &str)] = &[
    ("nav.queue", "Queue"),
    ("nav.songs", "All tracks"),
    ("nav.favorites", "Favorites"),
    ("nav.folders", "Folders"),
    ("nav.albums", "Albums"),
    ("nav.artists", "Artists"),
    ("nav.playlists", "Playlists"),
    ("nav.fallback", "Section"),
    ("top.search", "Search by title, artist, album… (Ctrl+F)"),
    ("top.search_settings", "Search settings…"),
    ("header.shuffle", "Shuffle"),
    ("header.shuffle.hint", "shuffle every track in the queue once"),
    ("header.to_playlist", "To playlist"),
    ("header.to_playlist.hint", "save the queue as a separate playlist"),
    ("header.duplicates", "Duplicates"),
    ("header.names", "Names from files"),
    ("header.names.hint", "re-read artist and title where site names and junk are left"),
    ("player.nothing", "Nothing playing"),
    ("player.custom", "Custom"),
    ("player.eq_preset", "equalizer: {}"),
    ("player.to_tray", "Minimize to tray"),
    ("player.mini", "Mini player"),
    ("player.karaoke", "Lyrics full screen"),
    ("player.eq", "Equalizer"),
    ("player.shuffle", "Shuffle"),
    ("player.prev", "Previous track (up arrow)"),
    ("player.pause", "Pause (space)"),
    ("player.play", "Play (space)"),
    ("player.next", "Next track (down arrow)"),
    ("player.repeat", "Repeat"),

    ("view.queue", "Queue"),
    ("view.songs", "All tracks"),
    ("view.favorites", "Favorites"),
    ("view.folders", "Folders"),
    ("view.folder", "Folder"),
    ("view.albums", "Albums"),
    ("view.album", "Album"),
    ("view.artists", "Artists"),
    ("view.artist", "Artist"),
    ("view.playlists", "Playlists"),
    ("view.playlist", "Playlist"),
    ("view.settings", "Settings"),
    ("smart.recent", "Recently added"),
    ("smart.recent.hint", "added in the last 30 days, newest first"),
    ("smart.most_played", "Most played"),
    ("smart.most_played.hint", "by play count"),
    ("smart.unplayed", "Never played"),
    ("smart.unplayed.hint", "not a single play"),
    ("smart.caption", "Smart"),
    ("tab.0", "Appearance"),
    ("tab.1", "Player"),
    ("tab.2", "Sources"),
    ("tab.3", "System"),
    ("page.0.0", "Styles"),
    ("page.0.1", "Background"),
    ("page.0.2", "Effects"),
    ("page.0.3", "Fonts"),
    ("page.0.4", "Tracks"),
    ("page.0.5", "Panels"),
    ("page.1.0", "Sound"),
    ("page.1.1", "Transitions"),
    ("page.2.0", "Services"),
    ("page.2.1", "Downloads"),
    ("page.2.2", "Lyrics"),
    ("page.3.0", "General"),
    ("page.3.1", "Hotkeys"),
    ("page.3.2", "Accounts"),
    ("page.3.3", "Extensions"),
    ("playlists.new", "New playlist"),
    ("playlists.import", "Import .m3u"),
    ("playlists.export", "Export to .m3u"),
    ("playlists.empty", "No playlists yet"),
    ("settings.export_library", "Export library to .m3u"),
    ("settings.export_library.hint", "the whole track list as one playlist — for backup or moving"),
    ("settings.import_playlist", "Import .m3u"),
    ("settings.import_playlist.hint", "add someone else's playlists as new ones"),
    ("settings.language", "Language"),
    ("settings.language.hint", "English is a draft: menus, sections and settings are translated"),
];

fn lookup(table: &'static [(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, text)| *text)
}

/// Подпись по ключу. Нет перевода — вернётся русская строка, затем сам ключ.
pub fn t(key: &str) -> &'static str {
    let tables = if lang() == Lang::En { EN } else { RU };
    lookup(tables, key)
        .or_else(|| lookup(RU, key))
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_have_the_same_keys() {
        for (key, _) in RU {
            assert!(lookup(EN, key).is_some(), "нет перевода для {key}");
        }
        for (key, _) in EN {
            assert!(lookup(RU, key).is_some(), "лишний ключ в английской таблице: {key}");
        }
    }

    #[test]
    fn strings_are_not_empty_and_switch_with_language() {
        set(Lang::Ru);
        assert_eq!(t("nav.queue"), "Очередь");
        set(Lang::En);
        assert_eq!(t("nav.queue"), "Queue");
        assert_eq!(t("page.3.3"), "Extensions");
        assert_eq!(t("нет.такого.ключа"), "");
        set(Lang::Ru);
    }

    /// Страж локализации: непереведённых строк в интерфейсе не должно становиться больше.
    /// Считаются только литералы вне `say(...)`: обёрнутые уже переводятся.
    #[test]
    fn unwrapped_cyrillic_only_decreases() {
        const BUDGET: usize = 228;
        let files = [
            include_str!("ui.rs"),
            include_str!("app/playback.rs"),
            include_str!("app/plugins_ui.rs"),
            include_str!("app/queue.rs"),
            include_str!("app/search.rs"),
        ];
        let mut count = 0;
        for text in files {
            for line in text.lines() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("//") {
                    continue;
                }
                let mut offset = 0;
                while let Some(found) = line[offset..].find('"') {
                    let start = offset + found;
                    let wrapped = line[..start].ends_with("say(");
                    let rest = &line[start + 1..];
                    let Some(close) = rest.find('"') else { break };
                    let literal = &rest[..close];
                    let cyrillic = literal
                        .chars()
                        .any(|symbol| ('А'..='я').contains(&symbol) || symbol == 'Ё' || symbol == 'ё');
                    if cyrillic && !wrapped {
                        count += 1;
                    }
                    offset = start + 1 + close + 1;
                }
            }
        }
        assert!(
            count <= BUDGET,
            "непереведённых строк {count}, бюджет {BUDGET}: оберните текст в crate::i18n::say(\"...\")"
        );
    }

    #[test]
    fn language_codes_round_trip() {
        assert_eq!(Lang::from_code("en"), Lang::En);
        assert_eq!(Lang::from_code("EN"), Lang::En);
        assert_eq!(Lang::from_code("ru"), Lang::Ru);
        assert_eq!(Lang::from_code(""), Lang::Ru);
        assert_eq!(Lang::En.code(), "en");
    }
}
