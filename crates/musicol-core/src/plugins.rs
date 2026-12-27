//! Расширения: установка, реестр и связь с внешним процессом по stdio.
//!
//! Ядро не знает, что внутри расширения. Оно запускает `command` из `plugin.toml`
//! и обменивается с ним строками JSON: запрос — `{"id","method","params"}`,
//! ответ — `{"id","result"}` или `{"id","error"}`, события — `{"event":…}`.
//! Ни портов, ни прав администратора: только два канала процесса.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Версия протокола. Расширение с другой версией приложение не запускает.
pub const API: u32 = 1;

/// Сколько ждём ответа на служебные вызовы.
const CALL_TIMEOUT: Duration = Duration::from_secs(6);

fn default_api() -> u32 {
    API
}

/// `plugin.toml` из папки расширения.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default = "default_api")]
    pub api: u32,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    /// Что умеет: `search`, `download`, `lyrics` и так далее.
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// Файл внутри папки расширения: `.exe`, `.py`, `.cmd`.
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

/// Установленное расширение: манифест и папка, где оно лежит.
#[derive(Clone, Debug)]
pub struct Installed {
    pub manifest: Manifest,
    pub dir: PathBuf,
}

impl Installed {
    pub fn program(&self) -> PathBuf {
        let path = Path::new(&self.manifest.command);
        if path.is_absolute() {
            return path.to_path_buf();
        }
        let local = self.dir.join(path);
        // Имя без пути (`python`, `node`) берётся из PATH — так плагин может быть скриптом.
        if local.exists() || path.components().count() > 1 {
            local
        } else {
            path.to_path_buf()
        }
    }

    pub fn has(&self, capability: &str) -> bool {
        self.manifest
            .capabilities
            .iter()
            .any(|item| item.eq_ignore_ascii_case(capability))
    }

    /// Строка для списка в настройках: «Загрузки с площадок 1.0.0».
    pub fn title(&self) -> String {
        if self.manifest.version.trim().is_empty() {
            self.manifest.name.clone()
        } else {
            format!("{} {}", self.manifest.name, self.manifest.version)
        }
    }
}

/// Где живут расширения.
pub fn plugins_dir() -> PathBuf {
    crate::paths::data_dir().join("plugins")
}

/// Всё, что установлено и понятно этой версии приложения.
pub fn installed() -> Vec<Installed> {
    let mut list = scan(&plugins_dir());
    list.sort_by(|left, right| left.manifest.name.cmp(&right.manifest.name));
    list
}

fn scan(base: &Path) -> Vec<Installed> {
    let Ok(entries) = std::fs::read_dir(base) else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() || dir.file_name().map(|name| name.to_string_lossy().starts_with('.')).unwrap_or(false) {
            continue;
        }
        if let Ok(manifest) = read_manifest(&dir) {
            list.push(Installed { manifest, dir });
        }
    }
    list
}

fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join("plugin.toml");
    let text = std::fs::read_to_string(&path).map_err(|error| format!("нет plugin.toml: {error}"))?;
    let manifest: Manifest =
        toml::from_str(&text).map_err(|error| format!("plugin.toml не разобрался: {error}"))?;
    if manifest.id.trim().is_empty() {
        return Err("в plugin.toml пустой id".to_string());
    }
    if manifest.name.trim().is_empty() {
        return Err("в plugin.toml пустое name".to_string());
    }
    if manifest.command.trim().is_empty() {
        return Err("в plugin.toml пустой command".to_string());
    }
    Ok(manifest)
}

/// Папка с манифестом: сам корень или единственная вложенная папка.
fn manifest_root(dir: &Path) -> Option<PathBuf> {
    if dir.join("plugin.toml").is_file() {
        return Some(dir.to_path_buf());
    }
    let entries = std::fs::read_dir(dir).ok()?;
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.join("plugin.toml").is_file() {
            found.push(path);
        }
    }
    if found.len() == 1 {
        found.pop()
    } else {
        None
    }
}

/// Оставляет в идентификаторе только безопасные символы — он становится именем папки.
pub fn safe_id(id: &str) -> String {
    id.chars()
        .map(|symbol| {
            if symbol.is_ascii_alphanumeric() || symbol == '-' || symbol == '_' {
                symbol
            } else {
                '-'
            }
        })
        .collect()
}

/// Ставит расширение из папки или `.zip`. Старая версия заменяется.
pub fn install_from_path(path: &Path) -> Result<Installed, String> {
    install_into(&plugins_dir(), path)
}

fn install_into(base: &Path, path: &Path) -> Result<Installed, String> {
    if !path.exists() {
        return Err(format!("нет такой папки или файла: {}", path.display()));
    }
    std::fs::create_dir_all(base).map_err(|error| error.to_string())?;
    let staging = base.join(".staging");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|error| error.to_string())?;

    let zipped = path
        .extension()
        .map(|extension| extension.eq_ignore_ascii_case("zip"))
        .unwrap_or(false);
    if zipped {
        let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
        let mut archive = zip::ZipArchive::new(file).map_err(|error| format!("архив не открылся: {error}"))?;
        archive
            .extract(&staging)
            .map_err(|error| format!("архив не распаковался: {error}"))?;
    } else {
        copy_tree(path, &staging)?;
    }

    let root = manifest_root(&staging).ok_or("внутри нет plugin.toml")?;
    let manifest = read_manifest(&root)?;
    if manifest.api != API {
        return Err(format!(
            "расширение для протокола {}, приложение понимает {}",
            manifest.api, API
        ));
    }
    let target = base.join(safe_id(&manifest.id));
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|error| format!("старая версия не удалилась: {error}"))?;
    }
    if std::fs::rename(&root, &target).is_err() {
        copy_tree(&root, &target)?;
    }
    let _ = std::fs::remove_dir_all(&staging);
    Ok(Installed { manifest, dir: target })
}

/// Убирает расширение вместе с папкой.
pub fn remove(plugin: &Installed) -> Result<(), String> {
    let base = plugins_dir();
    let dir = plugin.dir.clone();
    if !dir.starts_with(&base) {
        return Err("расширение лежит вне папки приложения".to_string());
    }
    std::fs::remove_dir_all(&dir).map_err(|error| format!("не удалилось: {error}"))
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|error| error.to_string())?;
    let entries = std::fs::read_dir(from).map_err(|error| error.to_string())?;
    for entry in entries.flatten() {
        let source = entry.path();
        let target = to.join(entry.file_name());
        if source.is_dir() {
            copy_tree(&source, &target)?;
        } else {
            std::fs::copy(&source, &target).map_err(|error| format!("{}: {error}", source.display()))?;
        }
    }
    Ok(())
}

/// Что прислало расширение во время работы.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Progress { target: String, percent: u8 },
    Done { target: String, path: Option<String> },
    Message(String),
}

fn text_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

impl Event {
    fn parse(value: &Value) -> Option<Event> {
        match value.get("event")?.as_str()? {
            "progress" => {
                let percent = value
                    .get("percent")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
                    .clamp(0.0, 100.0) as u8;
                Some(Event::Progress {
                    target: text_of(value, "target"),
                    percent,
                })
            }
            "done" => {
                let path = value.get("path").and_then(Value::as_str).map(str::to_string);
                Some(Event::Done {
                    target: text_of(value, "target"),
                    path,
                })
            }
            "log" | "message" => Some(Event::Message(text_of(value, "text"))),
            _ => None,
        }
    }
}

/// Живой процесс расширения.
pub struct Client {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    next_id: u64,
}

impl Client {
    pub fn start(plugin: &Installed) -> Result<Client, String> {
        let program = plugin.program();
        if program.components().count() > 1 && !program.exists() {
            return Err(format!("нет файла расширения: {}", program.display()));
        }
        let mut command = Command::new(&program);
        command
            .args(&plugin.manifest.args)
            .current_dir(&plugin.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("расширение не запустилось: {error}"))?;
        let stdin = child.stdin.take().ok_or("нет канала ввода")?;
        let stdout = child.stdout.take().ok_or("нет канала вывода")?;
        let (sender, lines) = channel();
        std::thread::Builder::new()
            .name("musicol-plugin".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if sender.send(line).is_err() {
                        break;
                    }
                }
            })
            .ok();
        Ok(Client {
            child,
            stdin,
            lines,
            next_id: 1,
        })
    }

    /// Отправляет вызов и ждёт ответа с этим же id, собирая события по пути.
    pub fn call(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<(Value, Vec<Event>), String> {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({ "id": id, "method": method, "params": params });
        writeln!(self.stdin, "{request}").map_err(|error| format!("запрос не ушёл: {error}"))?;
        self.stdin
            .flush()
            .map_err(|error| format!("запрос не ушёл: {error}"))?;
        let deadline = Instant::now() + timeout;
        let mut events = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("расширение не ответило вовремя".to_string());
            }
            let line = self
                .lines
                .recv_timeout(left)
                .map_err(|_| "расширение не ответило вовремя".to_string())?;
            let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            if value.get("event").is_some() {
                if let Some(event) = Event::parse(&value) {
                    events.push(event);
                }
                continue;
            }
            if value.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(error) = value.get("error").and_then(Value::as_str) {
                return Err(error.to_string());
            }
            let result = value.get("result").cloned().unwrap_or(Value::Null);
            return Ok((result, events));
        }
    }

    pub fn hello(&mut self) -> Result<Vec<String>, String> {
        let (result, _) = self.call("hello", json!({}), CALL_TIMEOUT)?;
        let capabilities = result
            .get("capabilities")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Ok(capabilities)
    }

    pub fn search(&mut self, query: &str, limit: usize) -> Result<Vec<Value>, String> {
        let (result, _) = self.call(
            "search",
            json!({ "query": query, "limit": limit }),
            Duration::from_secs(20),
        )?;
        Ok(result
            .as_array()
            .map(|items| items.to_vec())
            .unwrap_or_default())
    }

    /// Просит расширение скачать и ждёт файл. Возвращает путь к готовому файлу.
    pub fn download(&mut self, target: &str, dir: &Path, timeout: Duration) -> Result<PathBuf, String> {
        let (result, events) = self.call(
            "download",
            json!({ "target": target, "out": dir.to_string_lossy() }),
            timeout,
        )?;
        let from_event = events.iter().rev().find_map(|event| match event {
            Event::Done { path: Some(path), .. } => Some(path.clone()),
            _ => None,
        });
        let from_result = result
            .get("path")
            .and_then(Value::as_str)
            .map(str::to_string);
        let path = from_event.or(from_result).ok_or("расширение не вернуло путь к файлу")?;
        let path = PathBuf::from(path);
        if !path.is_file() {
            return Err(format!("файла нет: {}", path.display()));
        }
        Ok(path)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Быстрая проверка расширения: запускает, спрашивает возможности, гасит.
pub fn probe(plugin: &Installed) -> Result<Vec<String>, String> {
    let mut client = Client::start(plugin)?;
    client.hello()
}

/// Скачивание через расширение: запускает процесс, ждёт файл, гасит.
/// Найденный плагином вариант трека.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginHit {
    pub target: String,
    pub title: String,
    pub author: String,
    pub duration_s: f64,
}

/// Поиск через расширение: `search` должен вернуть список вариантов.
pub fn search_with(plugin: &Installed, query: &str, limit: usize) -> Result<Vec<PluginHit>, String> {
    let mut client = Client::start(plugin)?;
    let capabilities = client.hello()?;
    if !capabilities.iter().any(|item| item.eq_ignore_ascii_case("search")) {
        return Err("расширение не умеет искать".to_string());
    }
    let items = client.search(query, limit)?;
    Ok(items
        .into_iter()
        .filter_map(|item| {
            let target = item
                .get("hit")
                .and_then(Value::as_str)
                .or_else(|| item.get("url").and_then(Value::as_str))?
                .to_string();
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let author = item
                .get("author")
                .and_then(Value::as_str)
                .or_else(|| item.get("uploader").and_then(Value::as_str))
                .unwrap_or_default()
                .to_string();
            let duration_s = item
                .get("duration_s")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            Some(PluginHit {
                target,
                title,
                author,
                duration_s,
            })
        })
        .collect())
}

pub fn download_with(plugin: &Installed, target: &str, dir: &Path) -> Result<PathBuf, String> {
    let mut client = Client::start(plugin)?;
    let capabilities = client.hello()?;
    if !capabilities.iter().any(|item| item.eq_ignore_ascii_case("download")) {
        return Err("расширение не умеет скачивать".to_string());
    }
    client.download(target, dir, Duration::from_secs(600))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
id = "downloads"
name = "Загрузки с площадок"
version = "1.0.0"
api = 1
capabilities = ["search", "download"]
command = "downloader.exe"
"#;

    #[test]
    fn manifest_is_parsed_from_toml() {
        let manifest: Manifest = toml::from_str(SAMPLE).expect("манифест читается");
        assert_eq!(manifest.id, "downloads");
        assert_eq!(manifest.api, API);
        assert!(manifest.capabilities.contains(&"download".to_string()));
        assert!(manifest.args.is_empty());
    }

    #[test]
    fn manifest_without_api_gets_current_one() {
        let text = "id = \"x\"\nname = \"X\"\ncommand = \"x.exe\"\n";
        let manifest: Manifest = toml::from_str(text).expect("манифест без api читается");
        assert_eq!(manifest.api, API);
    }

    #[test]
    fn safe_id_keeps_only_folder_safe_symbols() {
        assert_eq!(safe_id("downloads"), "downloads");
        assert_eq!(safe_id("my plugin/../v2"), "my-plugin----v2");
        assert_eq!(safe_id("Загрузки"), "--------");
    }

    #[test]
    fn events_are_parsed_from_json() {
        let progress = json!({"event":"progress","target":"a1","percent":42.6});
        assert_eq!(
            Event::parse(&progress),
            Some(Event::Progress { target: "a1".to_string(), percent: 42 })
        );
        let done = json!({"event":"done","target":"a1","path":"C:/m/a.mp3"});
        assert_eq!(
            Event::parse(&done),
            Some(Event::Done { target: "a1".to_string(), path: Some("C:/m/a.mp3".to_string()) })
        );
        assert_eq!(Event::parse(&json!({"event":"unknown"})), None);
    }

    /// Заглушка расширения на Python: отвечает по протоколу и пишет файл-пустышку.
    const STUB: &str = r#"
import json, os, sys, wave
sys.stdout.reconfigure(encoding="utf-8")
sys.stdin.reconfigure(encoding="utf-8")
def send(payload):
    sys.stdout.write(json.dumps(payload, ensure_ascii=False) + "\n"); sys.stdout.flush()
while True:
    line = sys.stdin.readline()
    if not line:
        break
    line = line.strip()
    if not line:
        continue
    message = json.loads(line)
    method = message.get("method"); params = message.get("params") or {}; ident = message.get("id")
    if method == "hello":
        send({"id": ident, "result": {"capabilities": ["search", "download"]}})
    elif method == "search":
        send({"id": ident, "result": [{"hit": "a1", "title": "Тишина", "author": "Тест", "duration_s": 1.0}]})
    elif method == "download":
        out = params.get("out") or "."
        os.makedirs(out, exist_ok=True)
        path = os.path.join(out, "silence.wav")
        with wave.open(path, "wb") as file:
            file.setnchannels(1); file.setsampwidth(2); file.setframerate(22050)
            file.writeframes(b"\x00\x00" * 22050)
        send({"event": "progress", "target": params.get("target"), "percent": 50})
        send({"id": ident, "result": {"path": path}})
    else:
        send({"id": ident, "error": "неизвестный метод"})
"#;

    #[ignore]
    #[test]
    fn live_plugin_round_trip() {
        let base = std::env::temp_dir().join("musicol-plugin-live");
        let _ = std::fs::remove_dir_all(&base);
        let source = base.join("source");
        std::fs::create_dir_all(&source).expect("папка");
        std::fs::write(
            source.join("plugin.toml"),
            "id = \"probe\"\nname = \"Проверка\"\napi = 1\ncapabilities = [\"search\", \"download\"]\ncommand = \"python\"\nargs = [\"plugin.py\"]\n",
        )
        .expect("манифест");
        std::fs::write(source.join("plugin.py"), STUB).expect("плагин");
        let plugins = base.join("plugins");
        let plugin = install_into(&plugins, &source).expect("установка");

        let capabilities = probe(&plugin).expect("рукопожатие");
        assert!(capabilities.iter().any(|item| item == "download"));
        println!("возможности: {capabilities:?}");

        let out = base.join("out");
        std::fs::create_dir_all(&out).expect("папка загрузок");
        let path = download_with(&plugin, "тишина", &out).expect("скачивание через плагин");
        let size = std::fs::metadata(&path).expect("файл").len();
        println!("файл: {} ({size} байт)", path.display());
        assert!(size > 1000);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn folder_install_copies_manifest_and_files() {
        let base = std::env::temp_dir().join("musicol-plugin-test").join(format!("{}", std::process::id()));
        let source = base.join("source");
        std::fs::create_dir_all(&source).expect("папка");
        std::fs::write(source.join("plugin.toml"), SAMPLE).expect("манифест");
        std::fs::write(source.join("downloader.exe"), b"stub").expect("файл");
        let plugins = base.join("plugins");
        let plugin = install_into(&plugins, &source).expect("установка");
        assert_eq!(plugin.manifest.id, "downloads");
        assert!(plugin.dir.join("downloader.exe").is_file());
        assert_eq!(scan(&plugins).len(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }
}
