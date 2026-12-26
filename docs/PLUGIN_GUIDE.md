# Как сделать своё расширение для Musicol

Расширение — отдельная программа, которая читает строки JSON из `stdin` и пишет
ответы в `stdout`. Ядро Musicol ничего не знает о языке и библиотеках расширения.

## 1. Папка расширения

```
my-plugin/
├── plugin.toml      # манифест
└── plugin.py        # или .exe, .bat, что угодно запускаемое
```

`plugin.toml`:

```toml
id = "my-plugin"                # уникальный id (латиница, дефисы)
name = "Моё расширение"         # имя в списке
version = "1.0.0"
api = 1                         # 1 — обычное расширение, 2 — с экраном UI
description = "Что оно делает"
author = "Автор"
capabilities = ["search", "download"]   # можно ещё "ui"
command = "python"              # программа; или "downloader.exe" рядом с plugin.toml
args = ["plugin.py"]            # аргументы (для exe пусто: args = [])
```

Установка: **Настройки → Система → Расширения → Установить из папки или .zip**,
затем «Проверить». Ядро запустит расширение и спросит `hello`.

## 2. Минимальный протокол (api = 1)

Одна строка — один JSON-объект. Внутри строки не должно быть переводов строк.
Ответ обязан содержать тот же `id`, что и запрос. Ошибка:
`{"id": 3, "error": "текст ошибки"}`. События `{"event": ...}` приходят в любом
порядке и не завершают запрос.

```json
→ {"id":1,"method":"hello","params":{}}
← {"id":1,"result":{"capabilities":["search","download"]}}
→ {"id":2,"method":"search","params":{"query":"radiohead creep","limit":10}}
← {"id":2,"result":[{"hit":"https://…","title":"Creep","author":"Radiohead","duration_s":239}]}
→ {"id":3,"method":"download","params":{"target":"https://…","out":"C:\\Music"}}
← {"event":"progress","target":"https://…","percent":42}
← {"id":3,"result":{"path":"C:\\Music\\Radiohead - Creep.mp3"}}
```

| Метод | Что вернуть |
| --- | --- |
| `hello` | `{"capabilities": ["search", "download"]}` — какие возможности умеешь |
| `search` | массив `{hit, title, author, duration_s}`; `hit` уйдёт потом в `target` |
| `download` | `{"path": "полный путь к файлу"}`; прогресс — событиями `progress`, `percent` 0..100 |

## 3. Минимальный плагин на Python

```python
import json
import sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    req = json.loads(line)
    rid = req.get("id")
    method = req.get("method")
    if method == "hello":
        out = {"id": rid, "result": {"capabilities": ["search", "download"]}}
    elif method == "search":
        out = {"id": rid, "result": [{"hit": "https://example.com/track",
                                      "title": "Трек", "author": "Автор", "duration_s": 180}]}
    elif method == "download":
        out = {"id": rid, "result": {"path": r"C:\Music\Автор - Трек.mp3"}}
    else:
        out = {"id": rid, "result": {}}
    print(json.dumps(out, ensure_ascii=False), flush=True)
```

Запустите вручную: `python plugin.py` — ничего не должно падать при подаче строки
`{"id":1,"method":"hello","params":{}}`.

## 4. Экран расширения (api = 2, capability `ui`)

Добавьте в манифест `api = 2` и `capabilities = ["ui"]`. В левом меню появится
пункт с именем расширения. Ядро шлёт вызов `ui` с параметрами `now_playing`
(`title`, `artist`, `playing`, `position_ms`, `duration_ms`) и ждёт не дольше 2 секунд
ответ с примитивами в пикселях:

```json
{"id": 5, "result": {"items": [
  {"type": "text", "x": 20, "y": 16, "text": "Трек", "size": 18, "color": "#F2F5F3"},
  {"type": "rect", "x": 20, "y": 120, "w": 14, "h": 60, "r": 3, "fill": "#24D98A"}
]}}
```

В ответе `hello` для `ui`-расширения можно сообщать `"capabilities": ["ui"]`.
Рабочий пример — `examples/visualizer-plugin/` (`plugin.toml` + `visualizer.py`).

## 5. Готовое расширение загрузок

Исходник на Rust — `crates/downloads-plugin/`, собранный бинарник —
`release\plugin-downloads\` и архив `release\downloads-plugin.zip`. Он сам скачивает
`yt-dlp.exe` и `ffmpeg` с проверкой SHA-256, если их нет рядом.

## 6. Правила и подводные камни

- Не печатайте в `stdout` ничего, кроме строк JSON (отладку — в `stderr`).
- Не отвечайте дольше таймаута: `hello` — 5 с, поиск/скачивание — 600 с, кадр UI — 2 с.
- Процесс расширения гасится ядром при выходе; не плодите дочерние процессы без нужды.
- Относительные пути в `command` считаются от папки расширения; имя без пути
  (`python`, `node`) ищется в `PATH`.
- `api = 1` и `api = 2` совместимы: старые расширения продолжают работать.
