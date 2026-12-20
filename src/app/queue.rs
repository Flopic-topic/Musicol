//! Очередь: перемешивание, перестановка строк, сохранение в плейлист.

use super::*;

impl App {
    pub(crate) fn restore_queue(&mut self) {
        if self.config.queue.is_empty() {
            return;
        }
        let items: Vec<QueueItem> = self
            .config
            .queue
            .iter()
            .filter_map(|id| self.track_index.get(id))
            .map(QueueItem::from_track)
            .collect();
        let cursor = self
            .config
            .queue_cursor
            .filter(|index| *index < items.len());
        let shuffle = self.config.shuffle_mode != "Off";
        self.queue.fill(items, cursor);
        self.queue.set_shuffle(shuffle);
        if let Some(item) = self.queue.current() {
            self.playing = Some(item.track_id);
            self.duration_ms = item.duration_ms;
        }
        self.position_ms = self.config.position_ms;
    }

    /// Один раз перемешивает очередь: текущий трек остаётся на месте,
    /// остальные идут в случайном порядке.
    pub fn shuffle_queue_once(&mut self) {
        if self.queue.items.len() < 2 {
            self.status = crate::i18n::say("в очереди нечего перемешивать").to_string();
            return;
        }
        // Текущий трек ставим первым, остальные перемешиваем.
        let current = self
            .queue
            .cursor
            .filter(|index| *index < self.queue.items.len());
        let mut items = self.queue.items.clone();
        let mut head: Option<crate::model::QueueItem> = None;
        if let Some(index) = current {
            head = Some(items.remove(index));
        }
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        for index in (1..items.len()).rev() {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let target = (seed >> 33) as usize % (index + 1);
            items.swap(index, target);
        }
        if let Some(head) = head {
            items.insert(0, head);
            self.queue.cursor = Some(0);
        } else {
            self.queue.cursor = self.queue.cursor.filter(|index| *index < items.len());
        }
        self.queue.items = items;
        self.status = crate::i18n::say("очередь перемешана").to_string();
        self.mark_dirty();
    }

    /// Переносит трек на нужную позицию в очереди или плейлисте.
    pub fn move_track_to(&mut self, track_id: i64, target: usize) {
        match self.view {
            View::Queue => {
                let Some(from) = self
                    .queue
                    .items
                    .iter()
                    .position(|item| item.track_id == track_id)
                else {
                    return;
                };
                let target = target.min(self.queue.items.len().saturating_sub(1));
                if from == target {
                    return;
                }
                let item = self.queue.items.remove(from);
                self.queue.items.insert(target, item);
                if let Some(cursor) = self.queue.cursor {
                    if cursor == from {
                        self.queue.cursor = Some(target);
                    } else if from < cursor && target >= cursor {
                        self.queue.cursor = Some(cursor - 1);
                    } else if from > cursor && target <= cursor {
                        self.queue.cursor = Some(cursor + 1);
                    }
                }
                self.mark_dirty();
            }
            View::PlaylistDetail(playlist) => {
                if let Some(db) = self.db.as_ref() {
                    db.move_playlist_to(playlist, track_id, target);
                }
            }
            _ => {}
        }
    }

    /// Двигает трек в очереди на одну позицию.
    pub fn move_in_queue(&mut self, track_id: i64, delta: i64) {
        let Some(index) = self
            .queue
            .items
            .iter()
            .position(|item| item.track_id == track_id)
        else {
            return;
        };
        let target = index as i64 + delta;
        if target < 0 || target as usize >= self.queue.items.len() {
            return;
        }
        let target = target as usize;
        self.queue.items.swap(index, target);
        // Курсор едет за играющим треком, иначе перескочит на другой.
        match self.queue.cursor {
            Some(cursor) if cursor == index => self.queue.cursor = Some(target),
            Some(cursor) if cursor == target => self.queue.cursor = Some(index),
            _ => {}
        }
        self.mark_dirty();
    }

    /// Двигает трек внутри плейлиста на одну позицию.
    pub fn move_in_playlist(&mut self, playlist_id: i64, track_id: i64, delta: i64) {
        if let Some(db) = self.db.as_ref() {
            db.move_playlist_item(playlist_id, track_id, delta);
        }
    }

    /// Дописывает все треки очереди в конец плейлиста.
    pub fn add_queue_to_playlist(&mut self, playlist_id: i64) {
        if self.queue.items.is_empty() {
            self.status = crate::i18n::say("очередь пуста").to_string();
            return;
        }
        let count = self.queue.items.len();
        if let Some(db) = self.db.as_ref() {
            for item in self.queue.items.clone() {
                db.add_to_playlist(playlist_id, item.track_id);
            }
        }
        self.reload();
        self.status = format!("в плейлист добавлено треков: {count}");
    }

    /// Сохраняет очередь отдельным плейлистом.
    pub fn save_queue_as_playlist(&mut self, name: &str) {
        let name = name.trim().to_string();
        if name.is_empty() {
            self.playlist_rename = None;
            return;
        }
        if self.queue.items.is_empty() {
            self.status = crate::i18n::say("очередь пуста").to_string();
            return;
        }
        let count = self.queue.items.len();
        self.create_playlist(&name);
        if let Some(db) = self.db.as_ref() {
            if let Some(id) = db
                .playlists()
                .into_iter()
                .rev()
                .find(|playlist| playlist.name == name)
                .map(|playlist| playlist.id)
            {
                for item in self.queue.items.clone() {
                    db.add_to_playlist(id, item.track_id);
                }
            }
        }
        self.reload();
        self.status = format!("очередь сохранена в плейлист «{name}» ({count} треков)");
    }

}
