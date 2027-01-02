//! Поиск и загрузка: окно поиска, обложки, тексты, очередь скачивания, вход в аккаунты.

use super::*;

impl App {
    /// Открывает окно входа в браузере и запоминает процесс, чтобы уметь его закрыть.
    pub fn open_login_window(&mut self, engine: &str) {
        let Some(browser) = crate::browser_login::preferred() else {
            self.status = crate::i18n::say("не нашёл ни одного браузера").to_string();
            return;
        };
        let url = if engine == "yandex" {
            crate::accounts::yandex_oauth_url()
        } else {
            crate::accounts::login_url(engine)
        };
        match crate::browser_login::open_with_debug(&browser, url, engine) {
            Ok(child) => {
                self.login_child = Some(child);
                self.status = crate::i18n::fill("{}: войдите в окне браузера", &[&browser.name]);
                self.watch_login(engine);
            }
            Err(error) => self.status = error,
        }
    }

    /// Ждёт появления токена в профиле, пока пользователь входит в браузере.
    pub fn watch_login(&mut self, engine: &str) {
        let engine_name = engine.to_string();
        let browser = crate::browser_login::preferred()
            .map(|browser| browser.name.to_string())
            .unwrap_or_else(|| "Chrome".to_string());
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-login-watch".into())
            .spawn(move || {
                let result = (|| -> Result<String, String> {
                    let started = std::time::Instant::now();
                    while started.elapsed() < Duration::from_secs(300) {
                        if let Ok(value) = crate::cookies::read_engine_cookie_any(
                            &browser,
                            &engine_name,
                            crate::browser_login::DEBUG_PORT,
                        )
                        {
                            crate::cookies::save_token(&engine_name, &value)?;
                            return Ok(browser.clone());
                        }
                        std::thread::sleep(Duration::from_secs(2));
                    }
                    Err(crate::i18n::say("токен не появился за 5 минут").to_string())
                })();
                let _ = sender.send(NetEvent::Connected(engine_name, result));
            })
            .ok();
    }

    /// Активная вкладка поиска.
    pub fn found(&self) -> Option<&SearchResults> {
        self.search_tabs.get(self.search_active)
    }

    /// Вкладка, к которой относится событие сети.
    pub fn found_for(&mut self, track_id: i64) -> Option<&mut SearchResults> {
        self.search_tabs
            .iter_mut()
            .find(|search| search.track_id == track_id)
    }

    /// Закрывает вкладку поиска; последняя закрывает окно.
    pub fn close_search_tab(&mut self, index: usize) {
        if index >= self.search_tabs.len() {
            return;
        }
        self.search_tabs.remove(index);
        if self.search_tabs.is_empty() {
            self.search_active = 0;
            self.show_search = false;
        } else if self.search_active >= self.search_tabs.len() {
            self.search_active = self.search_tabs.len() - 1;
        }
    }

    /// Заранее готовит yt-dlp: иначе первая же кнопка YouTube ждёт загрузки.
    pub fn prefetch_ytdlp(&self) {
        if crate::net::ytdlp_path().exists() {
            return;
        }
        std::thread::Builder::new()
            .name("musicol-ytdlp".into())
            .spawn(|| {
                if crate::net::ensure_ytdlp().is_ok() {
                    log_line("yt-dlp готов к работе");
                }
            })
            .ok();
    }

    /// Закрывает окно входа: после удачного чтения токена оно больше не нужно.
    pub fn close_login_window(&mut self) {
        // Сначала просим браузер закрыть окно, потом добиваем процесс.
        crate::cookies::close_browser_via_devtools(crate::browser_login::DEBUG_PORT);
        if let Some(mut child) = self.login_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Вход в Яндекс.Музыку: открывает OAuth-ссылку и забирает токен из адреса.
    /// Открывает окно переноса чужого плейлиста.
    pub fn open_transfer(&mut self) {
        self.transfer_open = true;
        if self.transfer_items.is_empty() {
            self.transfer_status = crate::i18n::say(
                "вставьте ссылку на плейлист или список «исполнитель — название»",
            )
            .to_string();
        }
    }

    /// Разбирает то, что вставили: ссылку на плейлист или список текстом.
    pub fn transfer_parse(&mut self) {
        let input = self.transfer_input.trim().to_string();
        if input.is_empty() {
            self.transfer_status =
                crate::i18n::say("вставьте ссылку или список треков").to_string();
            return;
        }
        let source = crate::transfer::detect(&input);
        if source.reads_by_link() && crate::transfer::looks_like_playlist(&input) {
            self.transfer_status =
                format!("{}: {}", source.name(), crate::i18n::say("читаю плейлист…"));
            let sender = self.net_sender.clone();
            let link = input.clone();
            std::thread::Builder::new()
                .name("musicol-transfer".into())
                .spawn(move || {
                    crate::paths::mark_background_thread();
                    let options = crate::net::playlist_options(&link);
                    let _ = sender.send(NetEvent::Transfer(options));
                })
                .ok();
            return;
        }
        // Остальное — список текстом: ищем каждый трек по названию.
        let tracks = crate::transfer::parse_track_list(&input);
        if tracks.is_empty() {
            self.transfer_status = crate::i18n::say(
                "не нашлось строк вида «исполнитель — название»",
            )
            .to_string();
            return;
        }
        self.transfer_items = tracks
            .into_iter()
            .map(|(artist, title)| {
                let in_library = self.track_index.values().any(|track| {
                    track.title.eq_ignore_ascii_case(&title)
                        && track.artist.eq_ignore_ascii_case(&artist)
                });
                crate::app::TransferItem {
                    label: format!("{artist} — {title}"),
                    target: format!("{artist} - {title}"),
                    selected: !in_library,
                    in_library,
                }
            })
            .collect();
        self.transfer_status = format!(
            "{}: {}",
            crate::i18n::say("треков в списке"),
            self.transfer_items.len()
        );
    }

    /// Ставит отмеченные треки в очередь скачивания.
    pub fn transfer_enqueue(&mut self) {
        let picked: Vec<String> = self
            .transfer_items
            .iter()
            .filter(|item| item.selected && !item.in_library)
            .map(|item| item.target.clone())
            .collect();
        if picked.is_empty() {
            self.transfer_status =
                crate::i18n::say("отметьте треки, которые нужны").to_string();
            return;
        }
        let count = picked.len();
        self.transfer_planned = count;
        self.transfer_pending = self
            .transfer_items
            .iter()
            .filter(|item| item.selected && !item.in_library)
            .map(|item| {
                let mut parts = item.label.splitn(2, " — ");
                let artist = parts.next().unwrap_or_default().to_string();
                let title = parts.next().unwrap_or_default().to_string();
                (artist, title)
            })
            .collect();
        for target in picked {
            if !self.download_queue.iter().any(|queued| queued == &target) {
                self.download_queue.push_back(target);
            }
        }
        self.transfer_status = format!(
            "{}: {}",
            crate::i18n::say("поставлено в очередь скачивания"),
            count
        );
        log_line(&format!("перенос плейлиста: в очередь {count} треков"));
        if !self.downloading {
            self.next_queued_download();
        }
    }

    /// Подводит итог переноса: считает, что нашлось, и создаёт плейлист.
    fn finish_transfer(&mut self) {
        if self.transfer_pending.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.transfer_pending);
        let mut found: Vec<i64> = Vec::new();
        for (artist, title) in &pending {
            let hit = self.tracks.iter().find(|track| {
                track.title.to_lowercase().contains(&title.to_lowercase())
                    && (artist.is_empty()
                        || track.artist.to_lowercase().contains(&artist.to_lowercase()))
            });
            if let Some(track) = hit {
                found.push(track.id);
            }
        }
        let downloaded = found.len();
        let skipped = pending.len().saturating_sub(downloaded);
        self.transfer_status = crate::i18n::fill(
            "перенос: скачано {}, пропущено {}",
            &[&downloaded, &skipped],
        );
        log_line(&format!(
            "перенос: скачано {downloaded}, пропущено {skipped} из {}",
            pending.len()
        ));
        if self.transfer_make_playlist && !found.is_empty() {
            let name = if self.transfer_name.trim().is_empty() {
                crate::i18n::say("Перенесённый плейлист").to_string()
            } else {
                self.transfer_name.trim().to_string()
            };
            if let Some(db) = self.db.as_ref() {
                let id = db.create_playlist(&name);
                for track_id in &found {
                    db.add_to_playlist(id, *track_id);
                }
                self.refresh_lists();
                self.transfer_status =
                    format!("{name}: {} {}", found.len(), crate::i18n::say("треков"))
            }
        }
    }

    /// Подхватывает токен ListenBrainz из открытой страницы настроек.
    pub fn connect_listenbrainz(&mut self) {
        let Some(browser) = crate::browser_login::preferred() else {
            self.status = crate::i18n::say("не нашёл ни одного браузера").to_string();
            return;
        };
        if !browser.chromium() {
            self.status = crate::i18n::say(
                "нужен Chrome, Edge, Brave или Opera: Firefox не отдаёт страницу",
            )
            .to_string();
            return;
        }
        self.status = crate::i18n::say(
            "ListenBrainz: войдите в открывшемся окне — токен подхватится сам",
        )
        .to_string();
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-listenbrainz-login".into())
            .spawn(move || {
                crate::paths::mark_background_thread();
                let result = (|| -> Result<String, String> {
                    let mut child = crate::browser_login::open_with_debug(
                        &browser,
                        "https://listenbrainz.org/settings/",
                        "listenbrainz",
                    )?;
                    for _ in 0..150 {
                        std::thread::sleep(std::time::Duration::from_secs(2));
                        if let Some(token) = crate::cookies::listenbrainz_token_from_page(
                            crate::browser_login::DEBUG_PORT,
                        ) {
                            let checked = crate::listenbrainz::validate(&token);
                            let _ = child.kill();
                            match checked {
                                Ok(name) => {
                                    crate::cookies::save_token("listenbrainz", &token)?;
                                    return Ok(name);
                                }
                                Err(error) => return Err(error),
                            }
                        }
                    }
                    let _ = child.kill();
                    Err("токен не появился на странице за 5 минут".to_string())
                })();
                let _ = sender.send(NetEvent::Connected("listenbrainz".to_string(), result));
            })
            .ok();
    }

    pub fn connect_yandex(&mut self) {
        let sender = self.net_sender.clone();
        self.status = crate::i18n::say("открываю браузер для входа в Яндекс.Музыку…").to_string();
        std::thread::Builder::new()
            .name("musicol-yandex-login".into())
            .spawn(move || {
                let result = (|| -> Result<String, String> {
                    let browser = crate::browser_login::preferred()
                        .ok_or_else(|| crate::i18n::say("не нашёл ни одного браузера").to_string())?;
                    if !browser.chromium() {
                        // Firefox не отдаёт адрес вкладки сторонним программам:
                        // открываем вход и просим вставить адрес из строки браузера.
                        crate::browser_login::open_with(
                            &browser,
                            crate::accounts::yandex_oauth_url(),
                            "yandex",
                        )?;
                        return Err(format!(
                            "в Firefox: войдите и скопируйте адрес из строки браузера в поле входа — токен достанем из него ({}минуты)",
                            3
                        ));
                    }
                    let mut child = crate::browser_login::open_with_debug(
                        &browser,
                        crate::accounts::yandex_oauth_url(),
                        "yandex",
                    )?;
                    let token = crate::browser_login::capture_token(
                        crate::browser_login::DEBUG_PORT,
                        Duration::from_secs(180),
                    )
                    .ok_or_else(|| {
                        crate::i18n::say("токен не появился в адресной строке за 3 минуты").to_string()
                    })?;
                    let _ = child.kill();
                    crate::cookies::save_token("yandex", &token)?;
                    Ok(browser.name.to_string())
                })();
                let _ = sender.send(NetEvent::Connected("yandex".to_string(), result));
            })
            .ok();
    }

    /// Ищет текст играющего трека в фоне, если его ещё нет.
    /// Запускается при старте трека: до сети дело доходит только один раз на трек.
    pub fn ensure_lyrics(&mut self, track_id: i64) {
        if !self.config.settings.auto_lyrics
            || self.auto_lyrics_busy
            || self.lyrics_asked.contains(&track_id)
        {
            return;
        }
        let Some(track) = self.track_index.get(&track_id) else {
            return;
        };
        // Сначала свой файл рядом с треком: он точнее любого сетевого поиска.
        let sidecar = track.path.with_extension("lrc");
        if let Ok(text) = std::fs::read_to_string(&sidecar) {
            let text = text.trim().to_string();
            if !text.is_empty() {
                if let Some(db) = self.db.as_ref() {
                    db.set_lyrics(track_id, &text);
                }
                if let Some(item) = self.track_index.get_mut(&track_id) {
                    item.lyrics = Some(text.clone());
                }
                if let Some(item) = self.tracks.iter_mut().find(|item| item.id == track_id) {
                    item.lyrics = Some(text);
                }
                log_line(&format!("текст трека {track_id}: свой файл .lrc"));
                return;
            }
        }
        let has_lyrics = track
            .lyrics
            .as_deref()
            .map(|text| !text.trim().is_empty())
            .unwrap_or(false);
        if has_lyrics {
            return;
        }
        let query = crate::net::make_query(track);
        if query.title.trim().is_empty() && query.artist.trim().is_empty() {
            return;
        }
        self.lyrics_asked.insert(track_id);
        self.auto_lyrics_busy = true;
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-lyrics-auto".into())
            .spawn(move || {
                let found = crate::net::lyrics_options_for(&query);
                let best = crate::net::best_lyrics(&found);
                let _ = sender.send(NetEvent::AutoLyrics(track_id, best));
            })
            .ok();
    }

    /// Ищет обложку и текст для играющего трека.
    pub fn search_for_current(&mut self) {
        if let Some(id) = self.playing {
            self.search_for_track(id);
        }
    }

    /// Ищет обложку и текст для указанного трека.
    pub fn search_for_track(&mut self, track_id: i64) {
        let Some(track) = self.track_index.get(&track_id).cloned() else {
            return;
        };
        let query = crate::net::make_query(&track);
        if crate::net::looks_like_noise(&query.title) && query.artist.is_empty() {
            self.status = crate::i18n::say("у трека нет названия — искать нечего").to_string();
            return;
        }
        self.meta_error = None;
        self.action_log(&format!(
            "поиск | трек «{} — {}» | запрос «{}»",
            query.artist, query.title, query.text()
        ));
        // Повторный поиск по тому же треку открывает уже существующую вкладку.
        self.show_search = true;
        if let Some(index) = self
            .search_tabs
            .iter()
            .position(|search| search.track_id == track.id)
        {
            self.search_active = index;
            return;
        }
        // Больше восьми вкладок не держим: закрываем самую старую.
        if self.search_tabs.len() >= 8 {
            self.search_tabs.remove(0);
        }
        self.search_tabs.push(SearchResults {
            track_id: track.id,
            ..SearchResults::default()
        });
        self.search_active = self.search_tabs.len() - 1;

        let sources = Sources::from_settings(&self.config.settings);
        let sender = self.net_sender.clone();
        let id = track.id;
        if sources.any() {
            let covers_query = query.clone();
            std::thread::Builder::new()
                .name("musicol-covers".into())
                .spawn(move || {
                    let found = crate::net::cover_options(&covers_query, sources, 8);
                    let _ = sender.send(NetEvent::Covers(id, found));
                })
                .ok();
        }

        let sender = self.net_sender.clone();
        let lyrics_query = crate::net::make_query(&track);
        std::thread::Builder::new()
            .name("musicol-lyrics".into())
            .spawn(move || {
                let found = crate::net::lyrics_options_for(&lyrics_query);
                let _ = sender.send(NetEvent::Lyrics(id, found));
            })
            .ok();

        let pending = self.spawn_track_sources(id, query, sources);
        if let Some(search) = self.search_tabs.get_mut(self.search_active) {
            search.pending = pending;
        }
    }

    /// Запускает площадки по одной: окно заполняется по мере ответов.
    /// Возвращает число запущенных потоков — по нему видно, все ли ответили.
    fn spawn_track_sources(
        &self,
        id: i64,
        query: crate::net::Query,
        sources: Sources,
    ) -> usize {
        let mut pending = 0;
        let mut spawn = |name: &'static str,
                         query: crate::net::Query,
                         work: Box<dyn Fn(&crate::net::Query) -> Vec<TrackCandidate> + Send>| {
            let sender = self.net_sender.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("musicol-tracks-{name}").into())
                .spawn(move || {
                    let found = work(&query);
                    let _ = sender.send(NetEvent::TracksFrom(id, found));
                })
                .is_ok();
            if spawned {
                pending += 1;
            }
        };
        if sources.deezer {
            spawn("deezer", query.clone(), Box::new(|q| crate::net::deezer_tracks(q, 10)));
        }
        if sources.itunes {
            spawn("itunes", query.clone(), Box::new(|q| crate::net::itunes_tracks(q, 10)));
        }
        if sources.musicbrainz {
            spawn(
                "musicbrainz",
                query.clone(),
                Box::new(|q| crate::net::musicbrainz_tracks(q, 10)),
            );
        }
        if let Some(token) = crate::cookies::load_token("yandex") {
            spawn(
                "yandex",
                query.clone(),
                Box::new(move |q| {
                    let text = format!("{} {}", q.artist, q.title);
                    let Ok(list) = crate::net::yandex_search_options(&text, &token, 10) else {
                        return Vec::new();
                    };
                    list.into_iter()
                        .map(|option| TrackCandidate {
                            source: crate::i18n::say("Яндекс").to_string(),
                            artist: option.uploader,
                            title: option.title,
                            album: String::new(),
                            year: String::new(),
                            duration_ms: (option.duration_s * 1000.0) as u64,
                            url: option.url,
                        })
                        .collect()
                }),
            );
        }
        // YouTube выручает там, где площадки молчат: канал, название и длина ролика.
        spawn(
            "youtube",
            query.clone(),
            Box::new(|q| crate::net::youtube_tracks(q, 15)),
        );
        // SoundCloud даёт редкие русские треки, если сеть до него доходит.
        spawn(
            "soundcloud",
            query,
            Box::new(|q| crate::net::soundcloud_tracks(q, 8)),
        );
        pending
    }

    /// Записывает в теги автора, название и альбом выбранного варианта.
    pub fn apply_metadata(&mut self, index: usize) {
        let Some(search) = self.search_tabs.get(self.search_active) else {
            return;
        };
        let Some(candidate) = search.tracks.get(index).cloned() else {
            return;
        };
        let Some(track) = self.track_index.get(&search.track_id).cloned() else {
            return;
        };
        let id = track.id;
        let file = track.path.clone();
        let cover_query = crate::net::Query::new(&candidate.artist, &candidate.title);
        let sources = Sources::from_settings(&self.config.settings);
        let mut edit = crate::tags::TagEdit {
            artist: Some(candidate.artist.clone()).filter(|value| !value.trim().is_empty()),
            title: Some(candidate.title.clone()).filter(|value| !value.trim().is_empty()),
            // Альбом пишем всегда: если у выбранного варианта его нет,
            // старый чужой альбом из файла убирается.
            album: Some(candidate.album.clone()),
            year: Some(candidate.year.clone()).filter(|value| value.len() == 4),
            ..Default::default()
        };
        self.status = crate::i18n::fill("пишу теги из {}", &[&candidate.source]);
        log_line(&format!(
            "теги трека {id}: пишу «{}» — «{}»",
            candidate.artist, candidate.title
        ));
        self.pending_meta = Some((
            id,
            candidate.artist.clone(),
            candidate.title.clone(),
            candidate.album.clone(),
        ));
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-tags".into())
            .spawn(move || {
                // Обложка из того же поиска — пишется вместе с тегами.
                if sources.any() {
                    let covers = crate::net::cover_options(&cover_query, sources, 3);
                    if let Some(cover) = covers.first() {
                        if let Some(bytes) = crate::net::download_bytes(&cover.url) {
                            edit.cover = Some(bytes);
                        }
                    }
                }
                let result = crate::tags::write_tags(&file, &edit)
                    .map(|_| ())
                    .map_err(|error| error);
                let _ = sender.send(NetEvent::MetadataApplied(id, result));
            })
            .ok();
    }

    /// Ставит выбранную обложку рядом с файлом трека.
    pub fn apply_cover(&mut self, index: usize) {
        let Some(search) = self.search_tabs.get(self.search_active) else {
            return;
        };
        let Some(candidate) = search.covers.get(index).cloned() else {
            return;
        };
        let Some(track) = self.track_index.get(&search.track_id).cloned() else {
            return;
        };
        let sender = self.net_sender.clone();
        let id = track.id;
        self.status = crate::i18n::say("ставлю обложку…").to_string();
        std::thread::Builder::new()
            .name("musicol-cover-apply".into())
            .spawn(move || {
                let result = match crate::net::download_bytes(&candidate.url) {
                    Some(bytes) if !bytes.is_empty() => {
                        crate::tags::write_cover_file(&track.path, &bytes)
                            .map(|_| ())
                            .map_err(|error| error)
                    }
                    _ => Err("картинка не скачалась".to_string()),
                };
                let _ = sender.send(NetEvent::CoverApplied(id, result));
            })
            .ok();
    }

    /// Сохраняет выбранный текст песни в базе.
    pub fn apply_lyrics(&mut self, index: usize) {
        let Some(search) = self.search_tabs.get(self.search_active) else {
            return;
        };
        let Some(candidate) = search.lyrics.get(index).cloned() else {
            return;
        };
        let id = search.track_id;
        if let Some(db) = self.db.as_ref() {
            db.set_lyrics(id, &candidate.text);
        }
        if let Some(track) = self.track_index.get_mut(&id) {
            track.lyrics = Some(candidate.text);
        }
        if let Some(track) = self.tracks.iter_mut().find(|track| track.id == id) {
            track.lyrics = self.track_index.get(&id).and_then(|track| track.lyrics.clone());
        }
        self.status = crate::i18n::fill("текст сохранён ({})", &[&candidate.source]);
        self.show_search = false;
    }

    /// Куда складывать скачанное: папка из настроек или «Музыка».
    pub fn download_dir(&self) -> PathBuf {
        if !self.config.download_dir.trim().is_empty() {
            return PathBuf::from(&self.config.download_dir);
        }
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .map(|home| home.join("Music").join("Musicol"))
            .unwrap_or_else(|| data_dir().join("downloads"))
    }

    /// Треки, которым есть что дооформить: нет автора или обложки.
    pub fn tracks_needing_repair(&self, limit: usize) -> Vec<crate::model::Track> {
        self.tracks
            .iter()
            .filter(|track| track.artist.trim().is_empty() || !track.has_art)
            .take(limit)
            .cloned()
            .collect()
    }

    /// Дооформляет треки без обложки и автора: ищет сведения на площадках и пишет в теги.
    pub fn start_repair(&mut self) {
        if self.repairing {
            return;
        }
        let needs = self.tracks_needing_repair(60);
        if needs.is_empty() {
            self.status = crate::i18n::say("всем трекам уже есть что показать").to_string();
            return;
        }
        self.repairing = true;
        self.repair_done = 0;
        self.repair_total = needs.len();
        self.status = crate::i18n::fill("дооформляю треки: 0 из {}", &[&needs.len()]);
        log_line(&format!("дооформление: треков {}", needs.len()));
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.repair_cancel = Some(cancel.clone());
        let sources = Sources::from_settings(&self.config.settings);
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-repair".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let total = needs.len();
                let mut done = 0usize;
                for track in needs.iter() {
                    if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                    let result = crate::net::repair_file(track, sources, Duration::from_secs(8));
                    if let Err(error) = &result {
                        log_line(&format!("дооформление «{}»: {error}", track.title));
                    }
                    done += 1;
                    let _ = sender.send(NetEvent::Repaired(done, total, result));
                    std::thread::sleep(Duration::from_millis(250));
                }
                let _ = sender.send(NetEvent::RepairFinished(done));
            })
            .ok();
    }

    /// Останавливает дооформление после текущего трека.
    pub fn stop_repair(&mut self) {
        if let Some(cancel) = self.repair_cancel.as_ref() {
            cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            self.status = crate::i18n::say("дооформление остановится после текущего трека").to_string();
        }
    }

    /// Ищет, в каких плейлистах аккаунта лежит играющий трек.
    pub fn find_in_playlists(&mut self) {
        let Some(track) = self.current_track().cloned() else {
            self.status = crate::i18n::say("включите трек — плейлисты ищутся по нему").to_string();
            return;
        };
        let Some(token) = crate::cookies::load_token("yandex") else {
            self.status = crate::i18n::say("для поиска по плейлистам войдите в Яндекс.Музыку").to_string();
            return;
        };
        let query = crate::net::make_query(&track);
        let id = track.id;
        self.playlist_matches.clear();
        self.playlist_matches_done = false;
        self.playlist_matches_for = Some(id);
        self.show_playlist_matches = true;
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-playlist-matches".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let found = crate::net::yandex_playlists_with(
                    &token,
                    &query.artist,
                    &query.title,
                    Duration::from_secs(40),
                );
                let _ = sender.send(NetEvent::PlaylistMatches(id, found));
            })
            .ok();
    }

    /// Ищет похожие треки: другие записи того же исполнителя на площадках
    /// и в аккаунте Яндекс.Музыки.
    pub fn search_similar(&mut self) {
        let Some(track) = self.current_track().cloned() else {
            self.status = crate::i18n::say("включите трек — похожие ищутся по нему").to_string();
            return;
        };
        let query = crate::net::make_query(&track);
        if query.artist.trim().is_empty() {
            self.status = crate::i18n::say("у трека нет исполнителя — похожие не ищутся").to_string();
            return;
        }
        let id = track.id;
        self.similar.clear();
        self.similar_done = false;
        self.similar_id = Some(id);
        self.show_similar = true;
        let sources = Sources::from_settings(&self.config.settings);
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-similar".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let found = crate::net::similar_options_for(&query, sources, crate::net::SEARCH_BUDGET);
                let _ = sender.send(NetEvent::Similar(id, found));
            })
            .ok();
    }

    /// Ищет варианты трека на выбранной площадке, ничего не скачивая.
    pub fn search_download_options(&mut self) {
        let query = self.download_target.trim().to_string();
        if query.is_empty() {
            self.download_status = crate::i18n::say("вставьте ссылку или название").to_string();
            return;
        }
        if self.download_searching || self.downloading {
            return;
        }
        self.download_searching = true;
        self.download_options.clear();
        self.download_status = crate::i18n::say("ищу варианты…").to_string();
        let sender = self.net_sender.clone();
        if let Some(plugin) = self.download_plugin() {
            std::thread::Builder::new()
                .name("musicol-plugin-search".into())
                .spawn(move || {
                    crate::app::mark_background_thread();
                    let report = match crate::plugins::search_with(&plugin, &query, 6) {
                        Ok(hits) => crate::net::DownloadSearch {
                            options: hits
                                .into_iter()
                                .map(|hit| {
                                    let mut option = crate::net::DownloadOption::new(
                                        crate::net::Platform::Youtube,
                                        hit.target,
                                        hit.title,
                                        hit.duration_s,
                                    );
                                    option.uploader = hit.author;
                                    option
                                })
                                .collect(),
                            error: None,
                            soundcloud_failed: false,
                            yandex_failed: false,
                            yandex_missing: false,
                        },
                        Err(error) => crate::net::DownloadSearch {
                            options: Vec::new(),
                            error: Some(error),
                            soundcloud_failed: false,
                            yandex_failed: false,
                            yandex_missing: false,
                        },
                    };
                    let _ = sender.send(NetEvent::DownloadOptions(report));
                })
                .ok();
            return;
        }
        std::thread::Builder::new()
            .name("musicol-download-search".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let found = crate::net::search_everything(&query, 6, Duration::from_secs(24));
                let _ = sender.send(NetEvent::DownloadOptions(found));
            })
            .ok();
    }

    /// Скачивает вариант из списка найденного.
    pub fn download_option(&mut self, index: usize) {
        let Some(option) = self.download_options.get(index).cloned() else {
            return;
        };
        self.download_target = option.url;
        self.start_download();
    }

    /// Читает чужой плейлист, чтобы выбрать из него треки.
    pub fn load_playlist(&mut self) {
        let url = self.playlist_url.trim().to_string();
        if url.is_empty() {
            self.playlist_status = crate::i18n::say("вставьте ссылку на плейлист").to_string();
            return;
        }
        if self.playlist_loading {
            return;
        }
        self.playlist_loading = true;
        self.playlist_options.clear();
        self.playlist_selected.clear();
        self.playlist_status = crate::i18n::say("читаю плейлист…").to_string();
        let sender = self.net_sender.clone();
        std::thread::Builder::new()
            .name("musicol-playlist".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let found = crate::net::playlist_options(&url);
                let _ = sender.send(NetEvent::Playlist(found));
            })
            .ok();
    }

    /// Ставит в очередь выбранные треки плейлиста.
    pub fn download_selected(&mut self) {
        let picked: Vec<String> = self
            .playlist_options
            .iter()
            .zip(self.playlist_selected.iter())
            .filter(|(_, selected)| **selected)
            // С Яндекс.Музыки качать нечем: ищем тот же трек по названию.
            .map(|(option, _)| {
                if option.platform == crate::net::Platform::Yandex {
                    option.title.clone()
                } else {
                    option.url.clone()
                }
            })
            .collect();
        if picked.is_empty() {
            self.playlist_status = crate::i18n::say("отметьте треки, которые нужны").to_string();
            return;
        }
        // Если что-то уже качается — просто дописываем в конец очереди.
        let mut added = 0usize;
        for target in picked {
            if self
                .download_queue
                .iter()
                .any(|queued| queued.eq_ignore_ascii_case(&target))
                || self
                    .download_current
                    .as_deref()
                    .map(|current| current.eq_ignore_ascii_case(&target))
                    .unwrap_or(false)
            {
                continue;
            }
            self.download_queue.push_back(target);
            added += 1;
        }
        self.playlist_status = crate::i18n::fill("в очередь добавлено треков: {}", &[&added]);
        if self.downloading {
            self.download_status =
                crate::i18n::fill("в очереди ещё {} треков", &[&self.download_queue.len()]);
            return;
        }
        self.download_status = crate::i18n::fill("в очереди треков: {}", &[&self.download_queue.len()]);
        self.next_queued_download();
    }

    /// Берёт из очереди следующий трек; когда очередь пуста — обновляет библиотеку.
    fn next_queued_download(&mut self) {
        match self.download_queue.pop_front() {
            Some(url) => self.begin_download(url),
            None => {
                self.downloading = false;
                self.download_status = crate::i18n::say("очередь закончилась").to_string();
                self.scan_library();
                self.finish_transfer();
            }
        }
    }

    fn begin_download(&mut self, target: String) {
        self.downloading = true;
        self.download_current = Some(target.clone());
        self.download_source = platform_of(&target);
        self.download_status = format!(
            "скачиваю…{}",
            if self.download_queue.is_empty() {
                String::new()
            } else {
                format!(" осталось {}", self.download_queue.len())
            }
        );
        let dir = self.download_dir();
        let sender = self.net_sender.clone();
        // Расширение, если оно выбрано, качает вместо встроенного загрузчика.
        if let Some(plugin) = self.download_plugin() {
            self.download_status = crate::i18n::fill("скачиваю через {}…", &[&plugin.manifest.name]);
            std::thread::Builder::new()
                .name("musicol-plugin-download".into())
                .spawn(move || {
                    crate::app::mark_background_thread();
                    let result = crate::plugins::download_with(&plugin, &target, &dir).map(|path| {
                        if let Ok(what) = crate::net::tag_external_file(&path) {
                            crate::app::log_line(&format!(
                                "расширение: теги записаны ({what})"
                            ));
                        }
                        path
                    });
                    let _ = sender.send(NetEvent::Downloaded(result));
                })
                .ok();
            return;
        }
        let tolerance = self.config.settings.duration_tolerance_s;
        let platform = Platform::from_index(self.download_platform);
        std::thread::Builder::new()
            .name("musicol-download".into())
            .spawn(move || {
                crate::app::mark_background_thread();
                let result = crate::net::download_audio(&target, &dir, tolerance, platform);
                let _ = sender.send(NetEvent::Downloaded(result));
            })
            .ok();
    }

    /// Скачивает трек по ссылке или запросу и добавляет его в библиотеку.
    pub fn start_download(&mut self) {
        let target = self.download_target.trim().to_string();
        if target.is_empty() {
            self.download_status = crate::i18n::say("вставьте ссылку или название").to_string();
            return;
        }
        // Кнопка «Скачать» всегда ставит в очередь: если сейчас ничего не
        // качается — стартует сразу, иначе ждёт своей очереди.
        let same_current = self
            .download_current
            .as_deref()
            .map(|current| current.eq_ignore_ascii_case(&target))
            .unwrap_or(false);
        let in_queue = self
            .download_queue
            .iter()
            .any(|queued| queued.eq_ignore_ascii_case(&target));
        if same_current || in_queue {
            self.download_status = crate::i18n::fill("уже в очереди: {}", &[&target]);
            return;
        }
        self.download_queue.push_back(target.clone());
        self.download_target.clear();
        if self.downloading {
            self.download_status = format!(
                "в очереди: {target} (ждёт {})",
                self.download_queue.len()
            );
        } else {
            self.next_queued_download();
        }
    }

    pub(crate) fn poll_net(&mut self, ctx: &egui::Context) {
        let mut arrived = false;
        while let Ok(event) = self.net_receiver.try_recv() {
            arrived = true;
            match event {
                NetEvent::Covers(id, covers) => {
                    self.action_log(&format!("обложки | трек {id} | нашлось {}", covers.len()));
                    if let Some(search) = self.search_tabs.get_mut(self.search_active) {
                        if search.track_id == id {
                            search.covers = covers;
                            search.covers_done = true;
                        }
                    }
                }
                NetEvent::Lyrics(id, lyrics) => {
                    self.action_log(&format!("тексты | трек {id} | нашлось {}", lyrics.len()));
                    if let Some(search) = self.search_tabs.get_mut(self.search_active) {
                        if search.track_id == id {
                            search.lyrics = lyrics;
                            search.lyrics_done = true;
                        }
                    }
                }
                NetEvent::AutoLyrics(id, found) => {
                    self.auto_lyrics_busy = false;
                    let Some(candidate) = found else {
                        log_line(&format!("текст трека {id}: не нашёлся"));
                        continue;
                    };
                    let already = self
                        .track_index
                        .get(&id)
                        .and_then(|track| track.lyrics.clone())
                        .map(|text| !text.trim().is_empty())
                        .unwrap_or(false);
                    if already {
                        continue;
                    }
                    if let Some(db) = self.db.as_ref() {
                        db.set_lyrics(id, &candidate.text);
                    }
                    if let Some(track) = self.track_index.get_mut(&id) {
                        track.lyrics = Some(candidate.text.clone());
                    }
                    if let Some(track) = self.tracks.iter_mut().find(|track| track.id == id) {
                        track.lyrics = Some(candidate.text.clone());
                    }
                    log_line(&format!(
                        "текст трека {id}: {} из {}",
                        if candidate.synced { "синхронизированный" } else { "обычный" },
                        candidate.source
                    ));
                }
                NetEvent::TracksFrom(id, tracks) => {
                    if !tracks.is_empty() {
                        self.action_log(&format!(
                            "поиск | трек {id} | пришло вариантов {}",
                            tracks.len()
                        ));
                    }
                    let query = self.track_index.get(&id).map(crate::net::make_query);
                    let duration = self
                        .track_index
                        .get(&id)
                        .map(|track| track.duration_ms)
                        .unwrap_or(0);
                    let mut retry = None;
                    let mut done: Option<usize> = None;
                    if let Some(search) = self.search_tabs.get_mut(self.search_active) {
                        if search.track_id == id {
                            // Ролик с YouTube — это и есть картинка трека: добавляем
                            // его превью в обложки, иначе окно остаётся пустым.
                            let mut thumbs = Vec::new();
                            for candidate in tracks.iter() {
                                if !candidate.source.contains("YouTube") {
                                    continue;
                                }
                                // Мусорные ролики («Uncensored AI», «Chemical Recipe»)
                                // не должны попадать в обложки: нужно совпадение
                                // названия или та же длительность.
                                let same_title = query.as_ref().map_or(false, |query| {
                                    title_matches_query(&candidate.title, &query.title)
                                });
                                let same_length = duration > 0
                                    && candidate.duration_ms > 0
                                    && candidate.duration_ms.abs_diff(duration) <= 5_000;
                                if !same_title && !same_length {
                                    continue;
                                }
                                let Some(id) = candidate.url.rsplit('=').next() else {
                                    continue;
                                };
                                if id.is_empty() {
                                    continue;
                                }
                                thumbs.push(crate::net::CoverCandidate {
                                    source: "YouTube",
                                    url: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
                                    title: candidate.title.clone(),
                                    artist: candidate.artist.clone(),
                                    album: candidate.album.clone(),
                                });
                            }
                            for thumb in thumbs {
                                if !search.covers.iter().any(|cover| cover.url == thumb.url) {
                                    search.covers.push(thumb);
                                }
                            }
                            if let Some(query) = query.as_ref() {
                                accept_candidates(&mut search.tracks, tracks, query, duration);
                            }
                            search.pending = search.pending.saturating_sub(1);
                            search.tracks_done = search.pending == 0;
                            // Порядок строк меняем только когда все ответили: иначе
                            // под курсором оказывался другой вариант и в теги уходило
                            // чужое название.
                            if search.tracks_done {
                                if let Some(query) = query.as_ref() {
                                    sort_candidates(&mut search.tracks, query, duration);
                                }
                                done = Some(search.tracks.len());
                            }
                            // Ничего не нашлось — пробуем другой запрос:
                            // сначала написание цифрами («5opka» вместо «Sopka»),
                            // потом только название, без исполнителя.
                            if search.tracks.is_empty() && search.pending == 0 {
                                if let Some(query) = query.as_ref() {
                                    match search.retry_stage {
                                        0 => {
                                            let artist =
                                                crate::net::digits_for_letters(&query.artist);
                                            if artist != query.artist {
                                                search.retry_stage = 1;
                                                retry = Some(crate::net::Query {
                                                    artist,
                                                    title: query.title.clone(),
                                                    duration_ms: query.duration_ms,
                                                });
                                            } else {
                                                search.retry_stage = 2;
                                                retry = Some(crate::net::Query {
                                                    artist: String::new(),
                                                    title: query.title.clone(),
                                                    duration_ms: query.duration_ms,
                                                });
                                            }
                                        }
                                        1 => {
                                            search.retry_stage = 2;
                                            retry = Some(crate::net::Query {
                                                artist: String::new(),
                                                title: query.title.clone(),
                                                duration_ms: query.duration_ms,
                                            });
                                        }
                                        // Дальше — другая азбука: «Нерпка» → «nerpka»,
                                        // «kruche chem vy» → «круче чем вы».
                                        2 => {
                                            let title = crate::names::to_latin(&query.title);
                                            if title != query.title {
                                                search.retry_stage = 3;
                                                retry = Some(crate::net::Query {
                                                    artist: crate::names::to_latin(&query.artist),
                                                    title,
                                                    duration_ms: query.duration_ms,
                                                });
                                            } else {
                                                search.retry_stage = 4;
                                                retry = Some(crate::net::Query {
                                                    artist: crate::names::to_cyrillic(&query.artist),
                                                    title: crate::names::to_cyrillic(&query.title),
                                                    duration_ms: query.duration_ms,
                                                });
                                            }
                                        }
                                        3 => {
                                            search.retry_stage = 4;
                                            retry = Some(crate::net::Query {
                                                artist: crate::names::to_cyrillic(&query.artist),
                                                title: crate::names::to_cyrillic(&query.title),
                                                duration_ms: query.duration_ms,
                                            });
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                    if let Some(left) = done {
                        self.action_log(&format!("поиск | итог: {left} вариантов в списке"));
                    }
                    if let Some(variant) = retry {
                        let sources = Sources::from_settings(&self.config.settings);
                        let pending = self.spawn_track_sources(id, variant, sources);
                        if let Some(search) = self.search_tabs.get_mut(self.search_active) {
                            search.pending = pending;
                            search.tracks_done = pending == 0;
                        }
                    }
                }
                NetEvent::Tracks(id, tracks) => {
                    if let Some(search) = self.search_tabs.get_mut(self.search_active) {
                        if search.track_id == id {
                            search.tracks = tracks;
                            search.tracks_done = true;
                        }
                    }
                }
                NetEvent::MetadataApplied(id, result) => match result {
                    Ok(()) => {
                        log_line(&format!("теги трека {id}: записаны"));
                        if let Some((track_id, artist, title, album)) = self.pending_meta.take() {
                            if track_id == id {
                                // Пишем и в базу сразу: сканирование может занять время
                                // и до него список показывал старые значения.
                                if let Some(db) = self.db.as_ref() {
                                    db.update_track_fields(id, &artist, &title, &album);
                                }
                                let path = self
                                    .track_index
                                    .get(&id)
                                    .map(|track| track.path_display())
                                    .unwrap_or_default();
                                self.action_log(&format!(
                                    "теги | трек {id} | файл {path} | стало: «{artist}» — «{title}», альбом «{album}» | результат: записано"
                                ));
                                if let Some(track) = self.track_index.get_mut(&id) {
                                    if !artist.trim().is_empty() {
                                        track.artist = artist;
                                    }
                                    if !title.trim().is_empty() {
                                        track.title = title;
                                    }
                                    if !album.trim().is_empty() {
                                        track.album = album;
                                    }
                                }
                                if let Some(existing) =
                                    self.tracks.iter_mut().find(|track| track.id == id)
                                {
                                    if let Some(fresh) = self.track_index.get(&id) {
                                        existing.artist = fresh.artist.clone();
                                        existing.title = fresh.title.clone();
                                        existing.album = fresh.album.clone();
                                    }
                                }
                            }
                        }
                        self.status = crate::i18n::say("теги обновлены — перечитываю библиотеку").to_string();
                        self.show_search = false;
                        self.scan_library();
                    }
                    Err(error) => {
                        log_line(&format!("теги трека {id}: {error}"));
                        self.status = crate::i18n::fill("теги не записались: {}", &[&error]);
                        self.action_log(&format!("теги | трек {id} | результат: ошибка {error}"));
                    }
                },
                NetEvent::Transfer(options) => {
                    self.transfer_items = options
                        .into_iter()
                        .map(|option| {
                            let label = format!("{} — {}", option.uploader, option.title);
                            let target = if option.platform == crate::net::Platform::Yandex {
                                format!("{} - {}", option.uploader, option.title)
                            } else {
                                option.url.clone()
                            };
                            let in_library = self.track_index.values().any(|track| {
                                track.title.eq_ignore_ascii_case(&option.title)
                                    && track.artist.eq_ignore_ascii_case(&option.uploader)
                            });
                            crate::app::TransferItem {
                                label,
                                target,
                                selected: !in_library,
                                in_library,
                            }
                        })
                        .collect();
                    self.transfer_status = format!(
                        "{}: треков {}",
                        crate::i18n::say("нашлось"),
                        self.transfer_items.len()
                    );
                }
                NetEvent::UpdateAvailable(result) => {
                    self.update_checking = false;
                    match result {
                        Ok(Some(tag)) => {
                            log_line(&format!("обновление: доступна версия {tag}"));
                            let message = crate::i18n::fill("доступна новая версия: {}", &[&tag]);
                            self.status = message.clone();
                            self.update_status = message;
                            self.update_available = Some(tag);
                        }
                        Ok(None) => {
                            log_line("обновление: установлена последняя версия");
                            let message = crate::i18n::fill(
                                "у вас последняя версия ({})",
                                &[&crate::app::VERSION],
                            );
                            self.status = message.clone();
                            self.update_status = message;
                            self.update_available = None;
                        }
                        Err(error) => {
                            log_line(&format!("обновление: {error}"));
                            let message = crate::i18n::fill("ошибка проверки обновлений: {}", &[&error]);
                            self.status = message.clone();
                            self.update_status = message;
                        }
                    }
                }
                NetEvent::Connected(engine, result) => match result {
                    Ok(browser) => {
                        self.close_login_window();
                        self.status = crate::i18n::fill("{}: токен получен из {}", &[&engine, &browser]);
                        log_line(&format!("вход: {engine} подключён через {browser}"));
                        if engine == "listenbrainz" {
                            // Токен уже в защищённом хранилище: чистим открытый в настройках.
                            self.config.settings.listenbrainz_token.clear();
                            self.config.settings.listenbrainz_enabled = true;
                            self.mark_dirty();
                            self.status =
                                crate::i18n::fill("ListenBrainz: скробблинг включён ({})", &[&browser]);
                        }
                    }
                    Err(error) => {
                        self.status = format!("{engine}: {error}");
                        log_line(&format!("вход: {engine} не подключён: {error}"));
                    }
                },
                NetEvent::Repaired(done, total, result) => {
                    self.repair_done = done;
                    self.repair_total = total;
                    self.status = match &result {
                        Ok(what) => format!("дооформлено {done} из {total}: {what}"),
                        Err(_) => format!("дооформлено {done} из {total}"),
                    };
                }
                NetEvent::RepairFinished(done) => {
                    self.repairing = false;
                    self.repair_cancel = None;
                    self.repair_done = done;
                    self.status = crate::i18n::fill("дооформление закончено: {} треков", &[&done]);
                    self.scan_library();
                    log_line(&format!("дооформление: закончено, треков {done}"));
                }
                NetEvent::PlaylistMatches(id, playlists) => {
                    if self.playlist_matches_for == Some(id) {
                        self.playlist_matches = playlists;
                        self.playlist_matches_done = true;
                    }
                }
                NetEvent::Similar(id, tracks) => {
                    if self.similar_id == Some(id) {
                        self.similar = tracks;
                        self.similar_done = true;
                    }
                }
                NetEvent::DownloadOptions(report) => {
                    self.download_searching = false;
                    self.download_options = report.options;
                    if let Some(error) = report.error {
                        self.download_note = error;
                    } else {
                    let mut notes: Vec<&str> = Vec::new();
                    if report.soundcloud_failed {
                        notes.push(crate::i18n::say("SoundCloud не ответил — проверьте сеть"));
                    }
                    if report.yandex_missing {
                        notes.push(crate::i18n::say("Яндекс.Музыка: войдите в аккаунт"));
                    } else if report.yandex_failed {
                        notes.push(crate::i18n::say("Яндекс.Музыка не ответила"));
                    }
                    self.download_note = notes.join(", ");
                    }
                    self.download_status = if self.download_options.is_empty() {
                        crate::i18n::say("ничего не нашлось").to_string()
                    } else {
                        crate::i18n::fill("нашлось вариантов: {}", &[&self.download_options.len()])
                    };
                }
                NetEvent::Downloaded(result) => match result {
                    Ok(path) => {
                        // Тот же трек уже может лежать в библиотеке.
                        if let Some(meta) = crate::library::read_meta(&path) {
                            let duration = meta.duration_ms;
                            let duplicate = self.tracks.iter().find(|track| {
                                track.path != path
                                    && crate::app::normalize_title(&track.title)
                                        == crate::app::normalize_title(&meta.title)
                                    && track.duration_ms.abs_diff(duration) <= 2_000
                            });
                            if let Some(track) = duplicate {
                                self.download_note = format!(
                                    "похоже, этот трек уже есть: {}",
                                    track.path_display()
                                );
                                log_line(&format!(
                                    "скачивание: {path:?} похож на {}",
                                    track.path.display()
                                ));
                            }
                        }
                        let name = path
                            .file_name()
                            .map(|value| value.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        self.download_status = crate::i18n::fill("готово: {}", &[&name]);
                        self.download_target.clear();
                        if let Some(target) = self.download_current.take() {
                            self.download_log.push((target, true));
                            if self.download_log.len() > 12 {
                                self.download_log.remove(0);
                            }
                        }
                        if !self.download_source.is_empty() {
                            if let Some(db) = self.db.as_ref() {
                                db.set_source(&path, &self.download_source);
                            }
                            self.track_sources
                                .insert(path.clone(), self.download_source.clone());
                        }
                        if let Some(parent) = path.parent() {
                            if self.db.as_ref().map(|db| db.add_folder(parent)) == Some(0) {
                                log_line("скачивание: папка не записалась в базу");
                            }
                        }
                        if self.download_queue.is_empty() {
                            self.downloading = false;
                            self.scan_library();
                        } else {
                            self.next_queued_download();
                        }
                    }
                    Err(error) => {
                        if let Some(target) = self.download_current.take() {
                            self.download_log.push((target, false));
                            if self.download_log.len() > 12 {
                                self.download_log.remove(0);
                            }
                        }
                        log_line(&format!("скачивание: {error}"));
                        let network = error.contains("10054")
                            || error.contains("Connection")
                            || error.contains("timed out")
                            || error.contains("Timeout");
                        self.download_status = if network {
                            // Частая причина: VPN включён только для Musicol, а качает yt-dlp.
                            format!("не вышло: {error} — если включён режим VPN «для отдельных программ», добавьте туда yt-dlp.exe из папки %LOCALAPPDATA%/Musicol")
                        } else {
                            crate::i18n::fill("не вышло: {}", &[&error])
                        };
                        if self.download_queue.is_empty() {
                            self.downloading = false;
                        } else {
                            self.next_queued_download();
                        }
                    }
                },
                NetEvent::Playlist(options) => {
                    self.playlist_loading = false;
                    self.playlist_selected = vec![false; options.len()];
                    self.playlist_options = options;
                    self.playlist_status = if self.playlist_options.is_empty() {
                        crate::i18n::say("в плейлисте ничего не нашлось").to_string()
                    } else {
                        crate::i18n::fill("треков в плейлисте: {}", &[&self.playlist_options.len()])
                    };
                }
                NetEvent::CoverApplied(id, result) => {
                    match result {
                        Ok(()) => {
                            self.art.invalidate(&crate::art::track_key(id));
                            if let Some(track) = self.track_index.get_mut(&id) {
                                track.has_art = true;
                                let path = track.path.clone();
                                if let Some(db) = self.db.as_ref() {
                                    db.set_has_art(id, true);
                                }
                                let _ = path;
                            }
                            self.status = crate::i18n::say("обложка поставлена").to_string();
                        }
                        Err(error) => {
                            self.status = crate::i18n::fill("обложка не поставлена: {}", &[&error]);
                        }
                    }
                }
            }
        }
        if arrived {
            ctx.request_repaint();
        }
    }

    /// Сколько процентов у текущей загрузки; `None` — ничего не качается.
    pub fn download_percent(&self) -> Option<u8> {
        if !self.downloading {
            return None;
        }
        Some(crate::net::download_progress())
    }

    /// Готовность дооформления треков.
    pub fn repair_percent(&self) -> Option<u8> {
        if !self.repairing || self.repair_total == 0 {
            return None;
        }
        Some((self.repair_done * 100 / self.repair_total).min(100) as u8)
    }

}
