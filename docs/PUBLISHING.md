# Публикация на GitHub

## Что публикуем

В репозиторий идёт **официальная сборка** `--no-default-features`: без встроенного
загрузчика, без `yt-dlp`, `ffmpeg`, `musicol-tokens` и обхода площадок. В ней нет
строк `ytsearch`, `ffmpeg-static`, `SHA2-256SUMS`, `CryptProtectData`,
`remote-debugging-port` — это проверяется перед релизом.

Загрузки — отдельное расширение `downloads-plugin.zip` (пользователь ставит сам).
Исходники в репозитории содержат `crates/musicol-fetch` (поиск обложек/текстов,
аккаунты) — загрузчик по умолчанию выключен флагом.

## Чек-лист релиза

```bash
export PATH="/c/Users/Ivan/.cargo/bin:/c/Users/Ivan/Desktop/Musicol/tools/mingw64/bin:$PATH"
cd /c/Users/Ivan/Desktop/Musicol/src

cargo test --workspace
cargo build --release --no-default-features
grep -c -a ytsearch target/x86_64-pc-windows-gnu/release/musicol.exe        # 0
grep -c -a ffmpeg-static target/x86_64-pc-windows-gnu/release/musicol.exe   # 0
grep -c -a CryptProtectData target/x86_64-pc-windows-gnu/release/musicol.exe # 0
grep -c -a remote-debugging-port target/x86_64-pc-windows-gnu/release/musicol.exe # 0
cp target/x86_64-pc-windows-gnu/release/musicol.exe /c/Users/Ivan/Desktop/Musicol/release/Musicol.exe

# плагин загрузок
cargo build --release -p downloads-plugin
cp target/x86_64-pc-windows-gnu/release/downloader.exe /c/Users/Ivan/Desktop/Musicol/release/plugin-downloads/
# упаковать release/plugin-downloads в release/downloads-plugin.zip
```

Перед публикацией проверить:
- `VERSION` в `src/app.rs` совпадает с тегом (`0.1-0.3R1B`).
- В `README.md`, `CHANGELOG.md` нет обещаний встроенного скачивания.
- В `release/` лежат `Musicol.exe` (официальная), `downloads-plugin.zip`.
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
| `crates/downloads-plugin/` | расширение загрузок (опционально) |

## Ветка и тег

```bash
git tag -a v0.1-0.3R1B -m "Musicol 0.1-0.3R1B"
git push origin master --tags   # пушить только когда владелец разрешил
```
