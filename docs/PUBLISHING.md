# Публикация на GitHub

## Что публикуем

В репозиторий идёт **официальная сборка** `--no-default-features`: без встроенного
загрузчика, без `yt-dlp`, `ffmpeg`, `musicol-tokens` и обхода площадок. В ней нет
строк `ytsearch`, `ffmpeg-static`, `SHA2-256SUMS`, `CryptProtectData`,
`remote-debugging-port` — это проверяется перед релизом.

Загрузки — стороннее расширение в отдельном репозитории (пользователь ставит сам).
Исходники в репозитории содержат `crates/musicol-fetch` (поиск обложек/текстов,
аккаунты) — загрузчик по умолчанию выключен флагом.

## Чек-лист релиза

```bash

cargo test --workspace
cargo build --release --no-default-features
grep -c -a ytsearch target/x86_64-pc-windows-gnu/release/musicol.exe        # 0
grep -c -a ffmpeg-static target/x86_64-pc-windows-gnu/release/musicol.exe   # 0
grep -c -a CryptProtectData target/x86_64-pc-windows-gnu/release/musicol.exe # 0
grep -c -a remote-debugging-port target/x86_64-pc-windows-gnu/release/musicol.exe # 0
cp target/x86_64-pc-windows-gnu/release/musicol.exe ../release/Musicol.exe

```

Перед публикацией проверить:
- `VERSION` в `src/app.rs` совпадает с тегом (`0.1-0.3R1B`).
- В `README.md`, `CHANGELOG.md` нет обещаний встроенного скачивания.
- В `release/` лежит `Musicol.exe` (официальная).
- В репозиторий не попали `target/`, `*.log`, личные данные из `%APPDATA%`.

## Файлы репозитория

| Файл | Назначение |
| --- | --- |
| `README.md` | что это, как скачать, собрать, возможности |
| `LICENSE` | MIT |
| `CHANGELOG.md` | что менялось по версиям |
| `.gitignore` | `target/`, логи, архивы |
| `docs/` | архитектура, тесты, локализация, гайды по плагинам, VPN, баги |
| `examples/` | примеры расширений |

## Ветка и тег

```bash
git tag -a v0.1-0.3R1B -m "Musicol 0.1-0.3R1B"
git push origin master --tags   # пушить только когда владелец разрешил
```
