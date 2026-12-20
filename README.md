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

## Скачивание и внешние программы

Musicol не содержит yt-dlp и ffmpeg внутри себя. При первом скачивании
приложение загружает нужный бинарник с официального релиза проекта и сверяет
его SHA-256 с опубликованной суммой; при несовпадении установка отменяется.

- yt-dlp — Unlicense (public domain): https://github.com/yt-dlp/yt-dlp
- ffmpeg — отдельная программа, условия распространения зависят от сборки
  (LGPL или GPL): https://ffmpeg.org/legal.html

Оба инструмента лежат вне папки приложения (`%LOCALAPPDATA%\Musicol\`),
в поставку не входят и лицензией MIT не покрываются.

Официальная сборка (`cargo build --release --no-default-features`) не содержит
ни кода скачивания, ни входа в аккаунты: в ней нет ни одной строки `yt-dlp`,
`CryptProtectData` и `remote-debugging-port`.

Скачивание с площадок может нарушать их условия использования. Ответственность
за использование лежит на пользователе. Проект не связан с YouTube, SoundCloud,
Яндекс.Музыкой и правообладателями.

## Автор, версия и подпись

- Автор: **Flopic_topic**
- Версия: **0.1-0.2R** (в свойствах exe: «Подробно» → «Версия продукта»)
- Лицензия: MIT (`LICENSE`)

exe пока **не подписан** цифровой подписью: для этого нужен сертификат подписи кода.
Поэтому SmartScreen показывает «Windows защитила ваш компьютер» — это ожидаемо,
нужно нажать «Подробнее» → «Выполнить в любом случае». Когда появится сертификат,
подпись ставится так:

```powershell
signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /a Musicol.exe
```

## Резервная копия

```cmd
toolsackup.cmd "D:\Musicol-backup"
```

Одна команда: git bundle со всей историей, архив исходников, библиотека и настройки.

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
