# Musicol

Плеер локальной музыки для Windows на Rust: egui + rodio + SQLite.
Никакой телеметрии, всё лежит в `%APPDATA%\Musicol`.

## Сборка

```bash
export PATH="/c/Users/Ivan/.cargo/bin:/c/Users/Ivan/Desktop/Musicol/tools/mingw64/bin:$PATH"
cargo test --workspace                  # 180 тестов, без сети
cargo build --release                   # полная сборка
cargo build --release --no-default-features   # без встроенного загрузчика и входа
```

Готовый файл — `target\x86_64-pc-windows-gnu\release\musicol.exe`.

## Пакеты

| Пакет | Что внутри |
| --- | --- |
| `src\` | окно: `app`, `ui`, `mini`, `keys`, `icons`, `system` |
| `crates\musicol-core` | модель, база, звук, теги, тема, пути |
| `crates\musicol-fetch` | обложки, тексты, площадки, скачивание |
| `crates\musicol-tokens` | токены аккаунтов и вход через браузер |

Зависимости идут в одну сторону: окно → сеть → ядро → токены.

## Расширения

Качать можно как встроенным загрузчиком (полная сборка), так и расширением:
Настройки → Система → **Расширения**.

- `crates\downloads-plugin` — готовое расширение на Rust (`downloader.exe`): поиск и
  скачивание через yt-dlp, инструменты находит или скачивает сам с проверкой SHA-256.
- `examples\downloads-plugin` — пример того же протокола на Python.
- Протокол — `docs\PLUGINS.md`.

## Документы

`docs\PRODUCT.md` — что и зачем; `docs\ARCHITECTURE.md` — устройство;
`docs\PITFALLS.md` — разобранные баги и запреты; `docs\CORE.md` — как шёл перенос
на пакеты; `docs\TESTING.md` — тесты; `docs\ROLLBACK.md` — откат; `docs\VPN.md` — какие процессы добавить в VPN;
`docs\AGENT_LESSONS.md` — ошибки процесса.

Лицензия — MIT (`LICENSE`).
