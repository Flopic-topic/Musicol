//! Воспроизведение: старт трека, транспорт, скорость, эквалайзер, кроссфейд.

use super::*;

impl App {
    /// Меняет скорость воспроизведения и сразу применяет её к звуку.
    pub fn set_playback_speed(&mut self, speed: f32) {
        self.config.playback_speed = speed.clamp(0.25, 4.0);
        self.mark_dirty();
        self.restart_throttled();
    }

    /// Сохраняет текущие полосы как пользовательский пресет.
    pub fn save_eq_preset(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let preset = crate::eq::StoredPreset {
            name: name.to_string(),
            bands: self.config.eq.bands,
        };
        self.config
            .settings
            .stored_presets
            .retain(|existing| existing.name != preset.name);
        self.config.settings.stored_presets.push(preset);
        self.mark_dirty();
        self.status = format!("пресет «{name}» сохранён");
    }

    /// Название пресета эквалайзера, сохранённого на трек, если он есть.
    pub fn track_eq_name(&self, track_id: i64) -> Option<String> {
        self.config
            .settings
            .track_eq
            .iter()
            .find(|preset| preset.track_id == track_id)
            .map(|preset| preset.name.clone())
    }

    /// Привязывает текущий пресет эквалайзера к треку.
    pub fn pin_eq_to_track(&mut self, track_id: i64, name: &str) {
        let bands = self.config.eq.bands;
        self.config
            .settings
            .track_eq
            .retain(|preset| preset.track_id != track_id);
        self.config.settings.track_eq.push(crate::eq::TrackEq {
            track_id,
            name: name.to_string(),
            bands,
        });
        self.mark_dirty();
        self.restart_current();
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.playing.and_then(|id| self.track_index.get(&id))
    }

    /// Перезапускает текущий трек с той же позиции: так применяются настройки,
    /// которые вшиты в источник звука (эквалайзер, ReplayGain).
    pub fn restart_current(&mut self) {
        if self.playing.is_some() {
            let position = self.position_ms;
            self.seek(position);
        }
    }

    pub fn set_eq_settings(&mut self, eq: crate::eq::EqSettings) {
        self.config.eq = eq;
        self.dirty = true;
        self.restart_throttled();
    }

    /// Перезапускает текущий трек, но не чаще пяти раз в секунду: эквалайзер и
    /// скорость слышны сразу, а файл не переоткрывается на каждый пиксель.
    pub fn restart_throttled(&mut self) {
        if self.last_restart.elapsed() < Duration::from_millis(180) {
            return;
        }
        self.last_restart = Instant::now();
        self.restart_current();
    }

    /// Запоминает текущие скорость и полосы эквалайзера за плейлистом.

    pub fn play_config(&self) -> PlaybackConfig {
        // Закрепление за плейлистом важнее общего, пресет за треком — важнее всего.
        let mut eq = self.config.eq.clone();
        let mut speed = self.config.playback_speed;
        if let Some((pinned_speed, pinned_eq)) = self.playlist_pin {
            speed = pinned_speed;
            if let Some(bands) = pinned_eq {
                eq.bands = bands;
            }
        }
        if let Some(id) = self.playing {
            if let Some(preset) = self
                .config
                .settings
                .track_eq
                .iter()
                .find(|preset| preset.track_id == id)
            {
                eq.bands = preset.bands;
            }
            if let Some((_, pinned)) = self
                .config
                .settings
                .track_speed
                .iter()
                .find(|(track, _)| *track == id)
            {
                speed = *pinned;
            }
        }
        PlaybackConfig {
            fade_ms: self.config.settings.fade_ms.min(5_000),
            eq,
            rg: self.config.rg_mode(),
            speed,
            rate: 1.0,
        }
    }

    /// Что закреплено за плейлистами, в которых лежит трек.
    fn resolve_playlist_pin(&self, track_id: i64) -> Option<(f32, Option<[f32; 10]>)> {
        let db = self.db.as_ref()?;
        let playlists: Vec<i64> = db
            .playlists()
            .into_iter()
            .map(|playlist| playlist.id)
            .filter(|id| db.playlist_tracks(*id).contains(&track_id))
            .collect();
        theme::playlist_pin(&self.config.settings, &playlists)
    }

    pub fn open_eq_target(&mut self, target: EqTarget) {
        self.eq_target = Some(target);
        self.show_eq_target = true;
    }

    /// Эквалайзер, сохранённый за треком или плейлистом.
    pub fn eq_target_bands(&self, target: EqTarget) -> [f32; 10] {
        match target {
            EqTarget::Track(id) => self
                .config
                .settings
                .track_eq
                .iter()
                .find(|preset| preset.track_id == id)
                .map(|preset| preset.bands)
                .unwrap_or(self.config.eq.bands),
            EqTarget::Playlist(id) => self
                .config
                .settings
                .playlist_eq
                .iter()
                .find(|(playlist, _)| *playlist == id)
                .map(|(_, bands)| *bands)
                .unwrap_or(self.config.eq.bands),
        }
    }

    /// Скорость, сохранённая за треком или плейлистом.
    pub fn eq_target_speed(&self, target: EqTarget) -> f32 {
        match target {
            EqTarget::Track(id) => self
                .config
                .settings
                .track_speed
                .iter()
                .find(|(track, _)| *track == id)
                .map(|(_, speed)| *speed)
                .unwrap_or(self.config.playback_speed),
            EqTarget::Playlist(id) => self
                .config
                .settings
                .playlist_speed
                .iter()
                .find(|(playlist, _)| *playlist == id)
                .map(|(_, speed)| *speed)
                .unwrap_or(self.config.playback_speed),
        }
    }

    /// Сохраняет эквалайзер и скорость за треком или плейлистом.
    pub fn save_eq_target(&mut self, target: EqTarget, bands: [f32; 10], speed: f32) {
        let speed = speed.clamp(0.5, 2.0);
        match target {
            EqTarget::Track(id) => {
                self.config
                    .settings
                    .track_eq
                    .retain(|preset| preset.track_id != id);
                self.config.settings.track_eq.push(crate::eq::TrackEq {
                    track_id: id,
                    name: crate::i18n::say("Трек").to_string(),
                    bands,
                });
                self.config.settings.track_speed.retain(|(track, _)| *track != id);
                self.config.settings.track_speed.push((id, speed));
            }
            EqTarget::Playlist(id) => {
                self.config
                    .settings
                    .playlist_eq
                    .retain(|(playlist, _)| *playlist != id);
                self.config.settings.playlist_eq.push((id, bands));
                self.config
                    .settings
                    .playlist_speed
                    .retain(|(playlist, _)| *playlist != id);
                self.config.settings.playlist_speed.push((id, speed));
            }
        }
        self.playlist_pin = self.resolve_playlist_pin(self.playing.unwrap_or(0));
        self.mark_dirty();
        // Если этот трек сейчас играет — слышим настройки сразу.
        self.restart_throttled();
        self.status = crate::i18n::say("эквалайзер и скорость сохранены").to_string();
    }

    /// Убирает сохранённые за треком или плейлистом настройки.
    pub fn clear_eq_target(&mut self, target: EqTarget) {
        match target {
            EqTarget::Track(id) => {
                self.config
                    .settings
                    .track_eq
                    .retain(|preset| preset.track_id != id);
                self.config.settings.track_speed.retain(|(track, _)| *track != id);
            }
            EqTarget::Playlist(id) => {
                self.config
                    .settings
                    .playlist_eq
                    .retain(|(playlist, _)| *playlist != id);
                self.config
                    .settings
                    .playlist_speed
                    .retain(|(playlist, _)| *playlist != id);
            }
        }
        self.playlist_pin = self.resolve_playlist_pin(self.playing.unwrap_or(0));
        self.mark_dirty();
        self.restart_throttled();
        self.status = crate::i18n::say("настройки сняты").to_string();
    }

    /// Снимает закрепление скорости и эквалайзера с плейлиста.

    /// Играет трек и ставит на него очередь из переданного списка.
    pub fn play_track(&mut self, track_id: i64, list: &[i64]) {
        let items: Vec<QueueItem> = list
            .iter()
            .filter_map(|id| self.track_index.get(id))
            .map(QueueItem::from_track)
            .collect();
        let start = list.iter().position(|id| *id == track_id).unwrap_or(0);
        if items.is_empty() {
            if let Some(track) = self.track_index.get(&track_id) {
                self.queue.fill(vec![QueueItem::from_track(track)], Some(0));
            } else {
                return;
            }
        } else {
            let shuffle = self.queue.shuffle;
            self.queue.fill(items, Some(start));
            self.queue.set_shuffle(shuffle);
        }
        self.start_current(0);
    }

    /// Запускает трек, на котором стоит очередь.
    pub fn start_current(&mut self, start_ms: u64) {
        let Some(item) = self.queue.current().cloned() else {
            return;
        };
        if self.engine.is_none() {
            let device = self.config.settings.output_device.clone();
            let chosen = if device.trim().is_empty() {
                None
            } else {
                Some(device.as_str())
            };
            self.engine = Engine::start_with(
                self.config.settings.audio_buffer_ms.max(10),
                chosen,
                self.config.settings.wasapi_exclusive,
            );
            if let Some(engine) = self.engine.as_mut() {
                engine.set_volume(self.volume);
                engine.set_muted(self.muted);
            } else {
                self.engine_error = Some(crate::i18n::say("звуковое устройство недоступно").to_string());
                log_line("аудио: устройство не открылось");
            }
        }
        // Закрепление плейлиста ищем до старта: его скорость нужна сразу.
        self.playlist_pin = self.resolve_playlist_pin(item.track_id);
        let config = self.play_config();
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        // Источник открывается в фоне: окно не ждёт диск, звук пойдёт по событию Opened.
        if engine.request_play(&item, start_ms, &config) {
            self.playing = Some(item.track_id);
            self.karaoke_line = None;
            self.ensure_lyrics(item.track_id);
            self.duration_ms = item.duration_ms;
            self.position_ms = start_ms;
            self.status = format!("открываю «{}»", item.title);
            if let Some(db) = self.db.as_ref() {
                db.mark_played(item.track_id);
            }
            log_line(&format!(
                "старт трека {} «{}» с {} мс, скорость {}, режим {:?}",
                item.track_id, item.title, start_ms, config.speed, config.rg
            ));
            self.lastfm_sent = None;
            self.lastfm_started_at = crate::model::now_secs();
            self.lastfm_now_playing(&item);
            self.listenbrainz_playing(&item);
        } else if start_ms > 0 {
            // Не открылось с середины — пробуем с начала, прежде чем уходить дальше.
            log_line(&format!(
                "звук: «{}» не открылся с {start_ms} мс, пробую с начала",
                item.title
            ));
            self.start_current(0);
        } else {
            log_line(&format!("звук: «{}» не открылся", item.title));
            self.status = format!("не удалось открыть «{}»", item.title);
            self.next_track();
        }
    }

    pub fn toggle_pause(&mut self) {
        let Some(engine) = self.engine.as_ref() else {
            self.start_current(0);
            return;
        };
        if engine.is_paused() {
            engine.resume();
        } else {
            engine.pause();
        }
    }

    pub fn is_playing(&self) -> bool {
        self.engine
            .as_ref()
            .map(|engine| !engine.is_paused() && engine.has_source())
            .unwrap_or(false)
    }

    pub fn next_track(&mut self) {
        match self.queue.advance(self.config.repeat) {
            Some(_) => self.start_current(0),
            None => {
                if self.config.settings.smart_queue && self.extend_queue() {
                    if self.queue.advance(self.config.repeat).is_some() {
                        self.start_current(0);
                        return;
                    }
                }
                if let Some(engine) = self.engine.as_mut() {
                    engine.pause();
                }
            }
        }
    }

    /// Дополняет очередь похожими треками из библиотеки; `true`, если что-то добавилось.
    fn extend_queue(&mut self) -> bool {
        let Some(current_id) = self.playing else {
            return false;
        };
        let Some(current) = self.track_index.get(&current_id).cloned() else {
            return false;
        };
        let taken: HashSet<i64> = self.queue.items.iter().map(|item| item.track_id).collect();
        let ids = crate::model::similar_tracks(&self.tracks, &current, &taken, 10);
        if ids.is_empty() {
            return false;
        }
        let items: Vec<QueueItem> = ids
            .iter()
            .filter_map(|id| self.track_index.get(id))
            .map(QueueItem::from_track)
            .collect();
        if items.is_empty() {
            return false;
        }
        let added = items.len();
        self.queue.append(items);
        self.status = format!("продолжаю похожими: {added}");
        log_line(&format!("очередь: добавлено похожих {added}"));
        true
    }

    pub fn prev_track(&mut self) {
        if self.position_ms > 3_000 {
            self.seek(0);
            return;
        }
        if self.queue.back().is_some() {
            self.start_current(0);
        }
    }

    pub fn seek(&mut self, position_ms: u64) {
        let position = position_ms.min(self.duration_ms.saturating_sub(1));
        self.position_ms = position;
        let Some(item) = self.queue.current().cloned() else {
            return;
        };
        let config = self.play_config();
        if let Some(engine) = self.engine.as_mut() {
            engine.play(&item, position, &config);
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.config.volume = self.volume;
        if !self.muted {
            self.config.muted_volume = self.volume;
        }
        if let Some(engine) = self.engine.as_mut() {
            engine.set_volume(self.volume);
        }
        self.dirty = true;
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.config.muted = self.muted;
        if let Some(engine) = self.engine.as_mut() {
            engine.set_muted(self.muted);
        }
        self.dirty = true;
    }

    pub fn cycle_repeat(&mut self) {
        self.config.repeat = self.config.repeat.next();
        self.dirty = true;
    }

    pub fn toggle_shuffle(&mut self) {
        let shuffle = !self.queue.shuffle;
        self.queue.set_shuffle(shuffle);
        self.config.shuffle_mode = if shuffle { "Random" } else { "Off" }.to_string();
        self.dirty = true;
    }

    /// Плавная смена трека за несколько секунд до конца, если она включена.
    /// Отправляет «сейчас играет» в Last.fm, если он включён и настроен.
    fn lastfm_now_playing(&self, item: &QueueItem) {
        let key = self.config.settings.lastfm_key.trim().to_string();
        let secret = self.config.settings.lastfm_secret.trim().to_string();
        if !self.config.settings.lastfm_enabled || key.is_empty() || secret.is_empty() {
            return;
        }
        let Some(session) = crate::cookies::load_token("lastfm") else {
            return;
        };
        let artist = item.artist.clone();
        let title = item.title.clone();
        let album = String::new();
        let duration = item.duration_ms / 1000;
        std::thread::Builder::new()
            .name("musicol-lastfm".into())
            .spawn(move || {
                crate::paths::mark_background_thread();
                let ok = crate::lastfm::now_playing(
                    &key, &secret, &session, &artist, &title, &album, duration,
                );
                crate::paths::log_line(&format!(
                    "lastfm: «сейчас играет» — {}",
                    if ok { "отправлено" } else { "не принято" }
                ));
            })
            .ok();
    }

    fn listenbrainz_token(&self) -> Option<String> {
        let token = self.config.settings.listenbrainz_token.trim().to_string();
        if !self.config.settings.listenbrainz_enabled || token.is_empty() {
            return None;
        }
        Some(token)
    }

    fn listenbrainz_playing(&self, item: &QueueItem) {
        let Some(token) = self.listenbrainz_token() else {
            return;
        };
        let (artist, title) = (item.artist.clone(), item.title.clone());
        std::thread::Builder::new()
            .name("musicol-listenbrainz".into())
            .spawn(move || {
                crate::paths::mark_background_thread();
                let ok = crate::listenbrainz::playing_now(&token, &artist, &title, "");
                crate::paths::log_line(&format!(
                    "listenbrainz: «сейчас играет» — {}",
                    if ok { "отправлено" } else { "не принято" }
                ));
            })
            .ok();
    }

    fn listenbrainz_scrobble(&mut self, track_id: i64, item: &QueueItem) {
        if self.lastfm_sent == Some(-track_id) {
            return;
        }
        let Some(token) = self.listenbrainz_token() else {
            return;
        };
        self.lastfm_sent = Some(-track_id);
        let (artist, title) = (item.artist.clone(), item.title.clone());
        let started = self.lastfm_started_at;
        std::thread::Builder::new()
            .name("musicol-listenbrainz".into())
            .spawn(move || {
                crate::paths::mark_background_thread();
                let ok = crate::listenbrainz::single_listen(&token, &artist, &title, "", started);
                crate::paths::log_line(&format!(
                    "listenbrainz: прослушивание — {}",
                    if ok { "отправлено" } else { "не принято" }
                ));
            })
            .ok();
    }

    /// Отправляет прослушивание: вызывается один раз за трек, после половины.
    fn lastfm_scrobble(&mut self, track_id: i64, item: &QueueItem) {
        if self.lastfm_sent == Some(track_id) {
            return;
        }
        let key = self.config.settings.lastfm_key.trim().to_string();
        let secret = self.config.settings.lastfm_secret.trim().to_string();
        if !self.config.settings.lastfm_enabled || key.is_empty() || secret.is_empty() {
            return;
        }
        let Some(session) = crate::cookies::load_token("lastfm") else {
            return;
        };
        self.lastfm_sent = Some(track_id);
        let artist = item.artist.clone();
        let title = item.title.clone();
        let duration = item.duration_ms / 1000;
        let started = self.lastfm_started_at;
        std::thread::Builder::new()
            .name("musicol-lastfm".into())
            .spawn(move || {
                crate::paths::mark_background_thread();
                let ok = crate::lastfm::scrobble(
                    &key, &secret, &session, &artist, &title, "", duration, started,
                );
                crate::paths::log_line(&format!(
                    "lastfm: прослушивание — {}",
                    if ok { "отправлено" } else { "не принято" }
                ));
            })
            .ok();
    }

    /// Перезапускает звук после смены устройства: трек продолжается с того же места.
    pub fn restart_audio(&mut self) {
        // Позиция не должна оказаться за концом трека: иначе новый источник
        // откроется уже после конца и промолчит.
        let duration = self.duration_ms;
        let position = self.position_ms.min(duration.saturating_sub(2000));
        let was_loaded = self.playing.is_some();
        log_line(&format!(
            "аудио: перезапуск (эксклюзив {}, позиция {} мс)",
            if self.config.settings.wasapi_exclusive { "да" } else { "нет" },
            position
        ));
        if let Some(engine) = self.engine.as_mut() {
            engine.stop();
        }
        self.engine = None;
        if !was_loaded {
            return;
        }
        // Устройство освобождается не мгновенно: даём ему несколько попыток.
        for attempt in 1..=3 {
            self.start_current(position);
            if self.engine.is_some() {
                return;
            }
            log_line(&format!("аудио: устройство не открылось, попытка {attempt}"));
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        self.engine_error = Some(crate::i18n::say("звуковое устройство недоступно").to_string());
        self.status = crate::i18n::say("звук не открылся — проверьте устройство вывода").to_string();
    }

    /// Заранее ставит следующий трек в очередь плеера, чтобы стык не был слышен.
    fn preload_next_if_needed(&mut self) {
        if !self.config.settings.gapless
            || self.config.settings.crossfade_ms > 0
            || self.config.repeat == RepeatMode::One
            || !self.is_playing()
        {
            return;
        }
        let Some(engine) = self.engine.as_ref() else {
            return;
        };
        if engine.has_pending() {
            return;
        }
        let remaining = self.duration_ms.saturating_sub(self.position_ms);
        if remaining == 0 || remaining > 4000 {
            return;
        }
        let Some(next) = self.queue.peek_next(self.config.repeat) else {
            return;
        };
        let Some(item) = self.queue.item_at(next).cloned() else {
            return;
        };
        if self.track_index.get(&item.track_id).is_none() {
            return;
        }
        let config = self.play_config();
        if let Some(engine) = self.engine.as_mut() {
            if engine.preload(&item, &config) {
                log_line(&format!(
                    "без паузы: заранее загружен «{}»",
                    item.title
                ));
            }
        }
    }

    fn maybe_crossfade(&mut self) {
        let fade_ms = self.config.settings.crossfade_ms;
        if fade_ms == 0 || self.duration_ms == 0 || !self.is_playing() {
            return;
        }
        if self.crossfade_until.is_some_and(|until| Instant::now() < until) {
            return;
        }
        let remaining = self.duration_ms.saturating_sub(self.position_ms);
        if remaining > fade_ms as u64 || remaining < 300 {
            return;
        }
        let Some(next) = self.queue.advance(self.config.repeat) else {
            return;
        };
        let _ = next;
        let Some(item) = self.queue.current().cloned() else {
            return;
        };
        if self.track_index.get(&item.track_id).is_none() {
            return;
        }
        self.playlist_pin = self.resolve_playlist_pin(item.track_id);
        let config = self.play_config();
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        if !engine.crossfade(&item, &config, fade_ms) {
            return;
        }
        self.crossfade_until = Some(Instant::now() + Duration::from_millis(fade_ms as u64));
        self.playing = Some(item.track_id);
        self.duration_ms = item.duration_ms;
        self.position_ms = 0;
        self.karaoke_line = None;
        if let Some(db) = self.db.as_ref() {
            db.mark_played(item.track_id);
        }
        log_line(&format!(
            "кроссфейд {} мс на «{}»",
            fade_ms, item.title
        ));
        self.ensure_lyrics(item.track_id);
    }

    pub(crate) fn poll_engine(&mut self) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let events = engine.poll();
        let has_source = engine.has_source();
        let position = engine.position_ms();

        let mut ended = false;
        let mut failure = None;
        for event in events {
            match event {
                AudioEvent::Ended { track_id } => {
                    if self.playing == Some(track_id) {
                        ended = true;
                    }
                }
                // Движок обработал готовый источник сам, приложению делать нечего.
                AudioEvent::Opened { .. } => {}
                AudioEvent::Failed { track_id, message } => {
                    log_line(&format!("звук: трек {track_id} не играет: {message}"));
                    failure = Some(message);
                }
                AudioEvent::Advanced { track_id } => {
                    // Следующий трек уже звучит: переводим учёт, не перезапуская звук.
                    self.queue.advance(self.config.repeat);
                    self.playing = Some(track_id);
                    if let Some(track) = self.track_index.get(&track_id) {
                        self.duration_ms = track.duration_ms;
                    }
                    self.position_ms = 0;
                    self.smooth_ms = 0.0;
                    self.karaoke_line = None;
                    self.playlist_pin = self.resolve_playlist_pin(track_id);
                    if let Some(db) = self.db.as_ref() {
                        db.mark_played(track_id);
                    }
                    log_line(&format!("без паузы: дальше трек {track_id}"));
                    self.ensure_lyrics(track_id);
                }
            }
        }
        if has_source {
            // Половина трека — время отправить прослушивание в Last.fm.
            if self.duration_ms > 30_000 && self.position_ms * 2 >= self.duration_ms {
                if let (Some(track_id), Some(item)) = (self.playing, self.queue.current().cloned()) {
                    self.lastfm_scrobble(track_id, &item);
                    self.listenbrainz_scrobble(track_id, &item);
                }
            }
            if self.status.starts_with(crate::i18n::say("открываю")) {
                self.status.clear();
            }
            self.preload_next_if_needed();
            self.position_ms = position.min(self.duration_ms.max(1));
            // Ползунок рисуем плавно: догоняем настоящую позицию, но при
            // перемотке (рывок больше секунды) прыгаем сразу.
            let target = self.position_ms as f32;
            if (target - self.smooth_ms).abs() > 1000.0 || !self.is_playing() {
                self.smooth_ms = target;
            } else {
                self.smooth_ms += (target - self.smooth_ms) * 0.35;
            }
            self.maybe_crossfade();
        }
        if let Some(message) = failure {
            self.status = message;
        }
        if ended {
            self.next_track();
        }
    }

}
