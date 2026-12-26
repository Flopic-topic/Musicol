//! SQLite: треки, папки библиотеки, плейлисты и миграции схемы.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};

use crate::model::{Playlist, Track};

/// Итоги прослушиваний за период.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub total_ms: u64,
    pub tracks: usize,
    pub top_artists: Vec<(String, u64)>,
    pub top_tracks: Vec<(String, u64)>,
    pub by_day: Vec<(String, u64)>,
}

/// Запись о папке библиотеки.
#[derive(Clone, Debug)]
pub struct Folder {
    pub id: i64,
    pub path: PathBuf,
    pub excluded: bool,
}

/// Размер и время правки файла: по ним сканирование понимает, что изменилось.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileState {
    pub size: i64,
    pub mtime: i64,
}

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let mut db = Self { conn };
        db.create_tables()?;
        db.migrate()?;
        Ok(db)
    }

    fn create_tables(&self) -> anyhow::Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS folders (
                id INTEGER PRIMARY KEY,
                path TEXT UNIQUE NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tracks (
                id INTEGER PRIMARY KEY,
                path TEXT UNIQUE NOT NULL,
                folder_id INTEGER NOT NULL,
                size INTEGER NOT NULL DEFAULT 0,
                mtime INTEGER NOT NULL DEFAULT 0,
                title TEXT NOT NULL DEFAULT '',
                artist TEXT NOT NULL DEFAULT '',
                album TEXT NOT NULL DEFAULT '',
                album_artist TEXT NOT NULL DEFAULT '',
                track_no INTEGER,
                disc_no INTEGER,
                year INTEGER,
                genre TEXT NOT NULL DEFAULT '',
                duration_ms INTEGER NOT NULL DEFAULT 0,
                bitrate INTEGER,
                sample_rate INTEGER,
                channels INTEGER,
                rg_track_gain REAL,
                rg_track_peak REAL,
                rg_album_gain REAL,
                rg_album_peak REAL,
                has_art INTEGER NOT NULL DEFAULT 0,
                play_count INTEGER NOT NULL DEFAULT 0,
                last_played INTEGER,
                added_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_tracks_folder ON tracks(folder_id);
            CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album_artist, album);
            CREATE TABLE IF NOT EXISTS playlists (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                created_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS playlist_items (
                playlist_id INTEGER NOT NULL,
                track_id INTEGER NOT NULL,
                pos INTEGER NOT NULL,
                PRIMARY KEY (playlist_id, pos)
            );",
        )?;
        Ok(())
    }

    /// Доводит старую базу до текущей схемы: добавляет недостающие колонки
    /// и приводит битрейт к килобитам (в старых базах он лежал в битах).
    fn migrate(&mut self) -> anyhow::Result<()> {
        let mut added = Vec::new();
        if !self.has_column("folders", "excluded")? {
            added.push("ALTER TABLE folders ADD COLUMN excluded INTEGER NOT NULL DEFAULT 0");
        }
        if !self.has_column("tracks", "favorite")? {
            added.push("ALTER TABLE tracks ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0");
        }
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS track_sources (
                path TEXT PRIMARY KEY,
                source TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS plays (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                track_id INTEGER NOT NULL,
                started_at INTEGER NOT NULL,
                listened_ms INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS plays_started ON plays(started_at);",
        )?;
        if !self.has_column("tracks", "lyrics")? {
            added.push("ALTER TABLE tracks ADD COLUMN lyrics TEXT");
        }
        for statement in added {
            self.conn.execute(statement, [])?;
        }
        self.conn.execute(
            "UPDATE tracks SET bitrate = bitrate / 1000 WHERE bitrate > 10000",
            [],
        )?;
        self.conn
            .execute("PRAGMA user_version = 3", [])
            .ok();
        Ok(())
    }

    fn has_column(&self, table: &str, column: &str) -> anyhow::Result<bool> {
        let mut statement = self
            .conn
            .prepare(&format!("PRAGMA table_info({table})"))?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(1)?;
            if name == column {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn folders(&self) -> Vec<Folder> {
        let mut statement = self
            .conn
            .prepare("SELECT id, path, excluded FROM folders ORDER BY path")
            .expect("запрос папок");
        let rows = statement
            .query_map([], |row| {
                Ok(Folder {
                    id: row.get(0)?,
                    path: PathBuf::from(row.get::<_, String>(1)?),
                    excluded: row.get::<_, i64>(2)? != 0,
                })
            })
            .expect("чтение папок");
        rows.filter_map(Result::ok).collect()
    }

    pub fn add_folder(&self, path: &Path) -> i64 {
        let text = path.to_string_lossy().to_string();
        let _ = self
            .conn
            .execute("INSERT OR IGNORE INTO folders (path) VALUES (?1)", params![text]);
        self.conn
            .query_row("SELECT id FROM folders WHERE path = ?1", params![text], |row| {
                row.get(0)
            })
            .unwrap_or(0)
    }

    pub fn remove_folder(&self, id: i64) {
        let _ = self.conn.execute("DELETE FROM tracks WHERE folder_id = ?1", params![id]);
        let _ = self.conn.execute("DELETE FROM folders WHERE id = ?1", params![id]);
    }

    pub fn set_folder_excluded(&self, id: i64, excluded: bool) {
        let _ = self.conn.execute(
            "UPDATE folders SET excluded = ?1 WHERE id = ?2",
            params![excluded as i64, id],
        );
    }

    /// Файл уже в базе и не изменился с прошлого сканирования?
    pub fn file_state(&self, path: &Path) -> Option<(i64, FileState)> {
        let text = path.to_string_lossy().to_string();
        self.conn
            .query_row(
                "SELECT id, size, mtime FROM tracks WHERE path = ?1",
                params![text],
                |row| {
                    let id: i64 = row.get(0)?;
                    Ok((
                        id,
                        FileState {
                            size: row.get(1)?,
                            mtime: row.get(2)?,
                        },
                    ))
                },
            )
            .ok()
    }

    pub fn tracks(&self) -> Vec<Track> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT id, path, folder_id, title, artist, album, album_artist,
                        track_no, disc_no, year, genre, duration_ms, bitrate,
                        sample_rate, channels, rg_track_gain, rg_track_peak,
                        rg_album_gain, rg_album_peak, has_art, play_count,
                        added_at, favorite, lyrics
                 FROM tracks",
            )
            .expect("запрос треков");
        let rows = statement
            .query_map([], |row| {
                Ok(Track {
                    id: row.get(0)?,
                    path: PathBuf::from(row.get::<_, String>(1)?),
                    folder_id: row.get(2)?,
                    title: row.get(3)?,
                    artist: row.get(4)?,
                    album: row.get(5)?,
                    album_artist: row.get(6)?,
                    track_no: row.get::<_, Option<i64>>(7)?.map(|value| value as u32),
                    disc_no: row.get::<_, Option<i64>>(8)?.map(|value| value as u32),
                    year: row.get(9)?,
                    genre: row.get(10)?,
                    duration_ms: row.get::<_, i64>(11)?.max(0) as u64,
                    bitrate: row.get::<_, Option<i64>>(12)?.map(|value| value as u32),
                    sample_rate: row.get::<_, Option<i64>>(13)?.map(|value| value as u32),
                    channels: row.get::<_, Option<i64>>(14)?.map(|value| value as u32),
                    rg_track_gain: row.get(15)?,
                    rg_track_peak: row.get(16)?,
                    rg_album_gain: row.get(17)?,
                    rg_album_peak: row.get(18)?,
                    has_art: row.get::<_, i64>(19)? != 0,
                    play_count: row.get::<_, i64>(20)?.max(0) as u32,
                    added_at: row.get(21)?,
                    favorite: row.get::<_, i64>(22)? != 0,
                    lyrics: row.get(23)?,
                })
            })
            .expect("чтение треков");
        rows.filter_map(Result::ok).collect()
    }

    /// Сохраняет трек и возвращает его идентификатор.
    pub fn save_track(&self, track: &Track, state: FileState) -> i64 {
        let text = track.path.to_string_lossy().to_string();
        let added_at = if track.added_at == 0 {
            crate::model::now_secs()
        } else {
            track.added_at
        };
        let result = self.conn.execute(
            "INSERT INTO tracks (
                path, folder_id, size, mtime, title, artist, album, album_artist,
                track_no, disc_no, year, genre, duration_ms, bitrate, sample_rate,
                channels, rg_track_gain, rg_track_peak, rg_album_gain, rg_album_peak,
                has_art, added_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)
             ON CONFLICT(path) DO UPDATE SET
                folder_id = excluded.folder_id,
                size = excluded.size,
                mtime = excluded.mtime,
                title = excluded.title,
                artist = excluded.artist,
                album = excluded.album,
                album_artist = excluded.album_artist,
                track_no = excluded.track_no,
                disc_no = excluded.disc_no,
                year = excluded.year,
                genre = excluded.genre,
                duration_ms = excluded.duration_ms,
                bitrate = excluded.bitrate,
                sample_rate = excluded.sample_rate,
                channels = excluded.channels,
                rg_track_gain = excluded.rg_track_gain,
                rg_track_peak = excluded.rg_track_peak,
                rg_album_gain = excluded.rg_album_gain,
                rg_album_peak = excluded.rg_album_peak,
                has_art = excluded.has_art",
            params![
                text,
                track.folder_id,
                state.size,
                state.mtime,
                track.title,
                track.artist,
                track.album,
                track.album_artist,
                track.track_no.map(|value| value as i64),
                track.disc_no.map(|value| value as i64),
                track.year,
                track.genre,
                track.duration_ms as i64,
                track.bitrate.map(|value| value as i64),
                track.sample_rate.map(|value| value as i64),
                track.channels.map(|value| value as i64),
                track.rg_track_gain,
                track.rg_track_peak,
                track.rg_album_gain,
                track.rg_album_peak,
                track.has_art as i64,
                added_at,
            ],
        );
        if let Err(error) = result {
            crate::paths::log_line(&format!("база: трек не сохранён ({}): {error}", track.path.display()));
            return 0;
        }
        self.conn
            .query_row("SELECT id FROM tracks WHERE path = ?1", params![text], |row| {
                row.get(0)
            })
            .unwrap_or(0)
    }

    pub fn remove_track(&self, id: i64) {
        let _ = self.conn.execute("DELETE FROM tracks WHERE id = ?1", params![id]);
        let _ = self
            .conn
            .execute("DELETE FROM playlist_items WHERE track_id = ?1", params![id]);
    }

    /// Убирает из базы треки, которых больше нет на диске или которые
    /// переехали (их потом добавит новое сканирование).
    pub fn remove_missing(&self) -> usize {
        let paths: Vec<(i64, String)> = {
            let mut statement = self
                .conn
                .prepare("SELECT id, path FROM tracks")
                .expect("запрос путей");
            let rows = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .expect("чтение путей");
            rows.filter_map(Result::ok).collect()
        };
        let mut removed = 0;
        for (id, path) in paths {
            if !Path::new(&path).is_file() {
                self.remove_track(id);
                removed += 1;
            }
        }
        removed
    }

    /// Сохраняет измеренный ReplayGain: усиление в дБ и пик.
    pub fn set_gain(&self, id: i64, gain_db: f32, peak: f32) {
        let _ = self.conn.execute(
            "UPDATE tracks SET rg_track_gain = ?1, rg_track_peak = ?2 WHERE id = ?3",
            params![gain_db, peak, id],
        );
    }

    /// Снимок базы в папку копий. `VACUUM INTO` вместо копирования файла:
    /// при WAL обычная копия без `-wal` получается битой.
    pub fn backup_to(&self, dir: &Path, date: &str) -> Option<std::path::PathBuf> {
        std::fs::create_dir_all(dir).ok()?;
        let target = dir.join(format!("library-{date}.db"));
        if target.is_file() {
            return None;
        }
        let text = target.to_string_lossy().replace('\'', "''");
        self.conn
            .execute_batch(&format!("VACUUM INTO '{text}'"))
            .ok()?;
        crate::paths::log_line(&format!("копия базы: {}", target.display()));
        Some(target)
    }

    /// Копия не чаще раза в сутки. `enabled` — настройка пользователя.
    pub fn daily_backup(&self, enabled: bool) -> Option<std::path::PathBuf> {
        if !enabled {
            return None;
        }
        let date = crate::paths::today_local();
        let dir = crate::paths::backup_dir();
        let made = self.backup_to(&dir, &date);
        let removed = rotate_backups(&dir, 7);
        if removed > 0 {
            crate::paths::log_line(&format!("копии базы: удалено старых {removed}"));
        }
        made
    }

    pub fn set_favorite(&self, id: i64, favorite: bool) {
        let _ = self.conn.execute(
            "UPDATE tracks SET favorite = ?1 WHERE id = ?2",
            params![favorite as i64, id],
        );
    }

    /// Меняет автора, название и альбом.
    pub fn update_track_fields(&self, id: i64, artist: &str, title: &str, album: &str) {
        let _ = self.conn.execute(
            "UPDATE tracks SET artist = ?1, title = ?2, album = ?3 WHERE id = ?4",
            params![artist, title, album, id],
        );
    }

    /// Меняет все редактируемые поля тегов в базе.
    pub fn update_tag_fields(
        &self,
        id: i64,
        artist: &str,
        title: &str,
        album: &str,
        album_artist: &str,
        year: Option<i32>,
        genre: &str,
    ) {
        let _ = self.conn.execute(
            "UPDATE tracks SET artist = ?1, title = ?2, album = ?3, album_artist = ?4, year = ?5, genre = ?6 WHERE id = ?7",
            params![artist, title, album, album_artist, year, genre, id],
        );
    }

    /// Меняет исполнителя и название трека в базе.
    pub fn update_names(&self, id: i64, artist: &str, title: &str) {
        let _ = self.conn.execute(
            "UPDATE tracks SET artist = ?1, title = ?2 WHERE id = ?3",
            params![artist, title, id],
        );
    }

    /// Запоминает, с какой площадки пришёл файл (по пути).
    pub fn set_source(&self, path: &Path, source: &str) {
        let _ = self.conn.execute(
            "INSERT INTO track_sources (path, source) VALUES (?1, ?2)
             ON CONFLICT(path) DO UPDATE SET source = excluded.source",
            params![path.to_string_lossy().to_string(), source],
        );
    }

    /// Все известные источники файлов: путь → площадка.
    pub fn sources(&self) -> std::collections::HashMap<std::path::PathBuf, String> {
        let mut result = std::collections::HashMap::new();
        let Ok(mut statement) = self.conn.prepare("SELECT path, source FROM track_sources") else {
            return result;
        };
        let Ok(rows) = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }) else {
            return result;
        };
        for row in rows.flatten() {
            result.insert(std::path::PathBuf::from(row.0), row.1);
        }
        result
    }

    pub fn set_lyrics(&self, id: i64, lyrics: &str) {
        let _ = self.conn
            .execute("UPDATE tracks SET lyrics = ?1 WHERE id = ?2", params![lyrics, id]);
    }

    pub fn set_has_art(&self, id: i64, has_art: bool) {
        let _ = self.conn.execute(
            "UPDATE tracks SET has_art = ?1 WHERE id = ?2",
            params![has_art as i64, id],
        );
    }

    /// Отмечает прослушивание: счётчик и время последнего запуска.
    pub fn mark_played(&self, id: i64) {
        let now = crate::model::now_secs();
        let _ = self.conn.execute(
            "UPDATE tracks SET play_count = play_count + 1, last_played = ?1 WHERE id = ?2",
            params![now, id],
        );
        self.log_play(id, now);
    }

    /// Пишет прослушивание в историю; длительность берётся из трека.
    pub fn log_play(&self, track_id: i64, started_at: i64) {
        let _ = self.conn.execute(
            "INSERT INTO plays (track_id, started_at, listened_ms)
             SELECT ?1, ?2, COALESCE(duration_ms, 0) FROM tracks WHERE id = ?1",
            params![track_id, started_at],
        );
    }

    /// Статистика за последние `days` дней (0 — за всё время).
    pub fn stats(&self, days: i64) -> Stats {
        let since = if days > 0 {
            crate::model::now_secs() - days * 86_400
        } else {
            0
        };
        let total_ms = self
            .conn
            .query_row(
                "SELECT COALESCE(SUM(listened_ms), 0) FROM plays WHERE started_at >= ?1",
                params![since],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0);
        let tracks = self
            .conn
            .query_row(
                "SELECT COUNT(DISTINCT track_id) FROM plays WHERE started_at >= ?1",
                params![since],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0) as usize;
        let top_artists = self.collect_stats(
            "SELECT COALESCE(NULLIF(t.artist, ''), '?') AS name, COUNT(p.id)
             FROM plays p JOIN tracks t ON t.id = p.track_id
             WHERE p.started_at >= ?1 GROUP BY name ORDER BY COUNT(p.id) DESC LIMIT 10",
            since,
        );
        let top_tracks = self.collect_stats(
            "SELECT COALESCE(NULLIF(t.title, ''), '?') || ' — ' || COALESCE(NULLIF(t.artist, ''), '?'), COUNT(p.id)
             FROM plays p JOIN tracks t ON t.id = p.track_id
             WHERE p.started_at >= ?1 GROUP BY p.track_id ORDER BY COUNT(p.id) DESC LIMIT 10",
            since,
        );
        let span = if days > 0 { days.min(30) } else { 30 };
        let by_day = self.collect_stats(
            "WITH RECURSIVE d(day) AS (
                 SELECT date('now', 'localtime', '-' || ?1 || ' days')
                 UNION ALL
                 SELECT date(day, '+1 day') FROM d WHERE day < date('now', 'localtime')
             )
             SELECT d.day, COALESCE((
                 SELECT SUM(p.listened_ms) FROM plays p
                 WHERE date(p.started_at, 'unixepoch', 'localtime') = d.day
             ), 0)
             FROM d ORDER BY d.day",
            if days > 0 { span - 1 } else { 29 },
        );
        Stats {
            total_ms: total_ms.max(0) as u64,
            tracks,
            top_artists,
            top_tracks,
            by_day,
        }
    }

    fn collect_stats(&self, sql: &str, since: i64) -> Vec<(String, u64)> {
        let Ok(mut statement) = self.conn.prepare(sql) else {
            return Vec::new();
        };
        let Ok(rows) = statement.query_map(params![since], |row| {
            Ok((
                row.get::<_, String>(0).unwrap_or_default(),
                row.get::<_, i64>(1).unwrap_or(0).max(0) as u64,
            ))
        }) else {
            return Vec::new();
        };
        rows.flatten().collect()
    }

    pub fn playlists(&self) -> Vec<Playlist> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT p.id, p.name, COUNT(i.track_id)
                 FROM playlists p LEFT JOIN playlist_items i ON i.playlist_id = p.id
                 GROUP BY p.id ORDER BY p.name",
            )
            .expect("запрос плейлистов");
        let rows = statement
            .query_map([], |row| {
                Ok(Playlist {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    track_count: row.get::<_, i64>(2)?.max(0) as usize,
                })
            })
            .expect("чтение плейлистов");
        rows.filter_map(Result::ok).collect()
    }

    pub fn create_playlist(&self, name: &str) -> i64 {
        let _ = self.conn.execute(
            "INSERT INTO playlists (name, created_at) VALUES (?1, ?2)",
            params![name, crate::model::now_secs()],
        );
        self.conn.last_insert_rowid()
    }

    pub fn rename_playlist(&self, id: i64, name: &str) {
        let _ = self
            .conn
            .execute("UPDATE playlists SET name = ?1 WHERE id = ?2", params![name, id]);
    }

    pub fn delete_playlist(&self, id: i64) {
        let _ = self
            .conn
            .execute("DELETE FROM playlist_items WHERE playlist_id = ?1", params![id]);
        let _ = self
            .conn
            .execute("DELETE FROM playlists WHERE id = ?1", params![id]);
    }

    pub fn playlist_tracks(&self, id: i64) -> Vec<i64> {
        let mut statement = self
            .conn
            .prepare("SELECT track_id FROM playlist_items WHERE playlist_id = ?1 ORDER BY pos")
            .expect("запрос содержимого плейлиста");
        let rows = statement
            .query_map(params![id], |row| row.get(0))
            .expect("чтение содержимого плейлиста");
        rows.filter_map(Result::ok).collect()
    }

    pub fn add_to_playlist(&self, playlist_id: i64, track_id: i64) {
        let position: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(pos), 0) + 1 FROM playlist_items WHERE playlist_id = ?1",
                params![playlist_id],
                |row| row.get(0),
            )
            .unwrap_or(1);
        let _ = self.conn.execute(
            "INSERT OR REPLACE INTO playlist_items (playlist_id, track_id, pos)
             VALUES (?1, ?2, ?3)",
            params![playlist_id, track_id, position],
        );
    }

    /// Сдвигает трек в плейлисте на одну позицию вверх или вниз.
    pub fn move_playlist_item(&self, playlist_id: i64, track_id: i64, delta: i64) {
        let items = self.playlist_tracks(playlist_id);
        let Some(index) = items.iter().position(|item| *item == track_id) else {
            return;
        };
        let target = index as i64 + delta;
        if target < 0 || target as usize >= items.len() {
            return;
        }
        let mut order = items;
        order.swap(index, target as usize);
        for (position, item) in order.iter().enumerate() {
            let _ = self.conn.execute(
                "UPDATE playlist_items SET pos = ?1 WHERE playlist_id = ?2 AND track_id = ?3",
                params![position as i64 + 1, playlist_id, item],
            );
        }
    }

    /// Ставит трек плейлиста на нужную позицию (с нуля).
    pub fn move_playlist_to(&self, playlist_id: i64, track_id: i64, target: usize) {
        let mut order = self.playlist_tracks(playlist_id);
        let Some(from) = order.iter().position(|item| *item == track_id) else {
            return;
        };
        let target = target.min(order.len().saturating_sub(1));
        if from == target {
            return;
        }
        let item = order.remove(from);
        order.insert(target, item);
        for (position, item) in order.iter().enumerate() {
            let _ = self.conn.execute(
                "UPDATE playlist_items SET pos = ?1 WHERE playlist_id = ?2 AND track_id = ?3",
                params![position as i64 + 1, playlist_id, item],
            );
        }
    }

    pub fn remove_from_playlist(&self, playlist_id: i64, track_id: i64) {
        let position: Option<i64> = self
            .conn
            .query_row(
                "SELECT pos FROM playlist_items WHERE playlist_id = ?1 AND track_id = ?2",
                params![playlist_id, track_id],
                |row| row.get(0),
            )
            .ok();
        let Some(position) = position else {
            return;
        };
        let _ = self.conn.execute(
            "DELETE FROM playlist_items WHERE playlist_id = ?1 AND track_id = ?2",
            params![playlist_id, track_id],
        );
        // Позиции идут подряд: после удаления всё, что ниже, поднимается на шаг.
        let _ = self.conn.execute(
            "UPDATE playlist_items SET pos = pos - 1
             WHERE playlist_id = ?1 AND pos > ?2",
            params![playlist_id, position],
        );
    }
}


/// Копии в папке, свежие первыми: имя содержит дату, поэтому сортируется как строка.
pub fn list_backups(dir: &Path) -> Vec<(String, std::path::PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(String, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?.to_string();
            if !name.starts_with("library-") || !name.ends_with(".db") {
                return None;
            }
            let date = name
                .trim_start_matches("library-")
                .trim_end_matches(".db")
                .to_string();
            Some((date, path))
        })
        .collect();
    found.sort_by(|left, right| right.0.cmp(&left.0));
    found
}

/// Оставляет `keep` самых свежих копий. Возвращает, сколько удалил.
pub fn rotate_backups(dir: &Path, keep: usize) -> usize {
    let list = list_backups(dir);
    let mut removed = 0;
    for (_, path) in list.into_iter().skip(keep) {
        if std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Ставит копию на место базы. Текущая сохраняется как `library.old.db`,
/// а служебные файлы WAL убираются — иначе они «перекроют» восстановленную базу.
pub fn restore_backup(backup: &Path) -> Result<(), String> {
    restore_backup_to(backup, &crate::paths::db_path())
}

/// То же, но с явным путём базы: так проверяется тестами.
pub fn restore_backup_to(backup: &Path, db: &Path) -> Result<(), String> {
    if !backup.is_file() {
        return Err(format!("копия не найдена: {}", backup.display()));
    }
    let old = db.with_file_name("library.old.db");
    let _ = std::fs::remove_file(&old);
    if db.is_file() {
        std::fs::rename(&db, &old).map_err(|error| format!("текущая база не отложена: {error}"))?;
    }
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", db.display()));
    }
    std::fs::copy(backup, &db).map_err(|error| format!("копия не легла на место: {error}"))?;
    crate::paths::log_line(&format!("база восстановлена из {}", backup.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(path: &str, folder_id: i64) -> Track {
        Track {
            id: 0,
            path: PathBuf::from(path),
            folder_id,
            title: "Трек".into(),
            artist: "Кошка".into(),
            album: "Пыль".into(),
            album_artist: String::new(),
            track_no: Some(1),
            disc_no: None,
            year: Some(2020),
            genre: String::new(),
            duration_ms: 210_000,
            bitrate: Some(320),
            sample_rate: Some(44_100),
            channels: Some(2),
            rg_track_gain: None,
            rg_track_peak: None,
            rg_album_gain: None,
            rg_album_peak: None,
            has_art: true,
            play_count: 0,
            added_at: 0,
            favorite: false,
            lyrics: None,
        }
    }

    fn temp_db(name: &str) -> Db {
        let path = crate::model::temp_sub(&format!("tests/db-{name}.sqlite"));
        let _ = std::fs::remove_file(&path);
        Db::open(&path).expect("база создаётся")
    }

    #[test]
    fn track_survives_round_trip() {
        let db = temp_db("round-trip");
        let folder = db.add_folder(Path::new("C:\\music"));
        assert!(folder > 0);
        let saved = db.save_track(
            &track("C:\\music\\a.mp3", folder),
            FileState {
                size: 10,
                mtime: 20,
            },
        );
        assert!(saved > 0);
        let tracks = db.tracks();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].title, "Трек");
        assert_eq!(tracks[0].bitrate, Some(320));
        assert_eq!(
            db.file_state(Path::new("C:\\music\\a.mp3")),
            Some((
                saved,
                FileState {
                    size: 10,
                    mtime: 20
                }
            ))
        );
    }

    #[test]
    fn repeated_save_updates_instead_of_duplicating() {
        let db = temp_db("upsert");
        let folder = db.add_folder(Path::new("C:\\music"));
        let mut first = track("C:\\music\\a.mp3", folder);
        first.title = "Старое".into();
        db.save_track(&first, FileState { size: 1, mtime: 1 });
        first.title = "Новое".into();
        db.save_track(&first, FileState { size: 2, mtime: 2 });
        let tracks = db.tracks();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].title, "Новое");
    }

    #[test]
    fn playlists_keep_order_and_counts() {
        let db = temp_db("playlists");
        let folder = db.add_folder(Path::new("C:\\music"));
        let first = db.save_track(&track("C:\\music\\a.mp3", folder), FileState { size: 1, mtime: 1 });
        let second = db.save_track(&track("C:\\music\\b.mp3", folder), FileState { size: 1, mtime: 1 });
        let playlist = db.create_playlist("Дорога");
        db.add_to_playlist(playlist, second);
        db.add_to_playlist(playlist, first);
        assert_eq!(db.playlist_tracks(playlist), vec![second, first]);
        assert_eq!(db.playlists()[0].track_count, 2);
        db.remove_from_playlist(playlist, second);
        assert_eq!(db.playlist_tracks(playlist), vec![first]);
    }

    #[test]
    fn favorites_and_play_counts_persist() {
        let db = temp_db("favorites");
        let folder = db.add_folder(Path::new("C:\\music"));
        let id = db.save_track(&track("C:\\music\\a.mp3", folder), FileState { size: 1, mtime: 1 });
        db.set_favorite(id, true);
        db.mark_played(id);
        db.mark_played(id);
        let tracks = db.tracks();
        assert!(tracks[0].favorite);
        assert_eq!(tracks[0].play_count, 2);
    }

    #[test]
    fn missing_files_are_dropped() {
        let db = temp_db("missing");
        let folder = db.add_folder(Path::new("C:\\music"));
        db.save_track(&track("C:\\music\\нет.mp3", folder), FileState { size: 1, mtime: 1 });
        assert_eq!(db.remove_missing(), 1);
        assert!(db.tracks().is_empty());
    }

    #[test]
    fn bitrate_in_bits_is_converted_to_kilobits() {
        let path = crate::model::temp_sub("tests/db-bits.sqlite");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).expect("база создаётся");
            let folder = db.add_folder(Path::new("C:\\music"));
            let mut item = track("C:\\music\\a.mp3", folder);
            item.bitrate = Some(320_000);
            db.save_track(&item, FileState { size: 1, mtime: 1 });
        }
        let db = Db::open(&path).expect("база открывается");
        assert_eq!(db.tracks()[0].bitrate, Some(320));
    }
}

#[cfg(test)]
mod backup_tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir()
            .join("musicol-backup-tests")
            .join(format!("{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        dir
    }

    #[test]
    fn backup_name_has_date_and_snapshot_is_valid() {
        let dir = temp_dir("name");
        let base = dir.join("library.db");
        let db = Db::open(&base).expect("база");
        let copy = db.backup_to(&dir, "2026-12-21").expect("копия");
        assert!(copy.file_name().unwrap().to_str().unwrap() == "library-2026-12-21.db");
        assert!(copy.is_file());
        // Копия открывается как база и содержит схему.
        let reopened = Db::open(&copy).expect("копия открывается");
        let _ = reopened.tracks();
    }

    #[test]
    fn eight_backups_leave_seven() {
        let dir = temp_dir("rotate");
        let base = dir.join("library.db");
        let db = Db::open(&base).expect("база");
        for day in 1..=8 {
            db.backup_to(&dir, &format!("2026-12-{:02}", day));
        }
        let removed = rotate_backups(&dir, 7);
        assert_eq!(removed, 1);
        let left = list_backups(&dir);
        assert_eq!(left.len(), 7);
        assert_eq!(left.first().map(|(date, _)| date.as_str()), Some("2026-12-08"));
        assert!(!left.iter().any(|(date, _)| date == "2026-12-01"));
    }

    #[test]
    fn same_day_backup_is_not_repeated() {
        let dir = temp_dir("once");
        let base = dir.join("library.db");
        let db = Db::open(&base).expect("база");
        assert!(db.backup_to(&dir, "2026-12-21").is_some());
        assert!(db.backup_to(&dir, "2026-12-21").is_none(), "второй раз за день не нужно");
        assert_eq!(list_backups(&dir).len(), 1);
    }

    #[test]
    fn restore_returns_the_old_state() {
        let dir = temp_dir("restore");
        let base = dir.join("library.db");
        let db = Db::open(&base).expect("база");
        db.create_playlist("Первая");
        let copy = db.backup_to(&dir, "2026-12-21").expect("копия");
        db.create_playlist("Вторая");
        assert_eq!(db.playlists().len(), 2);
        drop(db);

        restore_backup_to(&copy, &base).expect("восстановление");
        assert!(dir.join("library.old.db").is_file(), "текущая база отложена");

        let restored = Db::open(&base).expect("база после восстановления");
        let names: Vec<String> = restored.playlists().into_iter().map(|item| item.name).collect();
        assert_eq!(names, vec!["Первая".to_string()]);
    }
}
