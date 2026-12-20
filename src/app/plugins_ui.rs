//! Расширения: список, установка, проверка и выбор источника скачивания.

use super::*;

impl App {
    /// Перечитывает папку расширений.
    pub fn reload_plugins(&mut self) {
        self.plugins = crate::plugins::installed();
    }

    /// Какое расширение скачивает: выбранное в настройках или первое подходящее.
    pub fn download_plugin(&self) -> Option<crate::plugins::Installed> {
        let chosen = self.config.settings.plugin_download.trim();
        if !chosen.is_empty() {
            if let Some(plugin) = self
                .plugins
                .iter()
                .find(|plugin| plugin.manifest.id == chosen && plugin.has("download"))
            {
                return Some(plugin.clone());
            }
        }
        self.plugins.iter().find(|plugin| plugin.has("download")).cloned()
    }

    /// Установка из выбранной папки или `.zip`.
    pub fn install_plugin_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title(crate::i18n::say("Папка расширения или архив .zip"))
            .pick_file()
            .or_else(|| rfd::FileDialog::new().set_title(crate::i18n::say("Папка расширения")).pick_folder());
        if let Some(path) = picked {
            self.install_plugin_path(path);
        }
    }

    pub fn install_plugin_path(&mut self, path: PathBuf) {
        self.plugin_busy = true;
        self.plugin_status = format!("ставлю {}", path.display());
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("musicol-plugin-install".into())
            .spawn(move || {
                let result = crate::plugins::install_from_path(&path)
                    .map(|plugin| plugin.title())
                    .map_err(|error| error);
                let _ = sender.send((crate::i18n::say("установка").to_string(), result));
            })
            .ok();
        self.plugin_job = Some(receiver);
    }

    /// Проверка: запускает расширение и спрашивает, что оно умеет.
    pub fn check_plugin(&mut self, id: &str) {
        let Some(plugin) = self.plugins.iter().find(|plugin| plugin.manifest.id == id).cloned() else {
            return;
        };
        self.plugin_busy = true;
        self.plugin_status = format!("проверяю {}", plugin.manifest.name);
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("musicol-plugin-probe".into())
            .spawn(move || {
                let result = crate::plugins::probe(&plugin)
                    .map(|capabilities| {
                        if capabilities.is_empty() {
                            crate::i18n::say("ответило, но возможностей не назвало").to_string()
                        } else {
                            format!("работает: {}", capabilities.join(", "))
                        }
                    });
                let _ = sender.send((plugin.manifest.name.clone(), result));
            })
            .ok();
        self.plugin_job = Some(receiver);
    }

    /// Удаление расширения вместе с папкой.
    pub fn remove_plugin(&mut self, id: &str) {
        let Some(plugin) = self.plugins.iter().find(|plugin| plugin.manifest.id == id).cloned() else {
            return;
        };
        match crate::plugins::remove(&plugin) {
            Ok(()) => {
                self.plugin_status = format!("удалено: {}", plugin.manifest.name);
                if self.config.settings.plugin_download == id {
                    self.config.settings.plugin_download.clear();
                    self.mark_dirty();
                }
            }
            Err(error) => self.plugin_status = error,
        }
        self.reload_plugins();
    }

    /// Делает расширение источником скачивания.
    pub fn use_plugin_for_downloads(&mut self, id: &str) {
        self.config.settings.plugin_download = id.to_string();
        self.mark_dirty();
        self.plugin_status = crate::i18n::say("скачивание пойдёт через это расширение").to_string();
    }

    pub fn open_plugins_dir(&self) {
        let dir = crate::plugins::plugins_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::process::Command::new("explorer").arg(&dir).spawn();
    }

    /// Забирает результат установки или проверки, если он уже готов.
    pub fn poll_plugins(&mut self) {
        let Some(receiver) = self.plugin_job.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok((name, result)) => {
                self.plugin_job = None;
                self.plugin_busy = false;
                self.plugin_status = match result {
                    Ok(text) => format!("{name}: {text}"),
                    Err(error) => format!("{name}: {error}"),
                };
                self.reload_plugins();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.plugin_job = None;
                self.plugin_busy = false;
            }
        }
    }
}
