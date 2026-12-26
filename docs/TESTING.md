# Тесты Musicol

Два уровня: обычные юнит-тесты (быстрые, без сети) и живые (помечены `#[ignore]`, ходят в сеть,
к файлам и к аудиоустройству). Полный прогон обычных — обязателен перед каждым ответом.

```bash
export PATH="/c/Users/Ivan/.cargo/bin:/c/Users/Ivan/Desktop/Musicol/tools/mingw64/bin:$PATH"
cd /c/Users/Ivan/Desktop/Musicol/src

cargo test --workspace                        # ~1 секунда, 218 тестов (+32 живых ignored)
cargo test -p musicol-fetch <имя> -- --ignored --nocapture   # один живой тест с выводом
```

Проект — workspace из четырёх пакетов, поэтому тесты разложены по ним:

| Пакет | Тестов | Что проверяет |
| --- | ---: | --- |
| `src` (окно) | 124 | `app::*_tests`, `ui::settings_tests`, `keys`, `system`, страж локализации |
| `crates/musicol-fetch` | 45 | разбор площадок и дат, SoundCloud со страницы, тексты, сверка длительности, хеши |
| `crates/musicol-core` | 12 | звук, имена, база, теги, тема, декор |
| `crates/musicol-tokens` | 37 | хранилище токенов, браузер, ListenBrainz, аккаунты |

Живые тесты после переезда ищутся по пакетам: сеть — `crates/musicol-fetch/src/net/`,
токены — `crates/musicol-tokens/src/`.

Проверка «в официальной сборке нет загрузчика» — по строкам бинарника:

```bash
cargo build --release --no-default-features
grep -c -a "ytsearch" target/x86_64-pc-windows-gnu/release/musicol.exe        # 0
grep -c -a "ffmpeg-static" target/x86_64-pc-windows-gnu/release/musicol.exe   # 0
```

## Юнит-тесты: что покрыто

| Модуль | Проверяет |
| --- | --- |
| `audio` (пакет `musicol-core`) | темп и позиция источника, реверс, конверсия скорости, плавное начало, кроссфейд (живой), WAV-генератор |
| `names` (пакет `musicol-core`) | разбор «Исполнитель — Название», чистка мусорных хвостов, поиск известного артиста |
| `net::tests` (пакет `musicol-fetch`) | варианты запроса, релевантность и порядок вариантов, разбор HTML/JSON, urlencode, ошибки yt-dlp, прогресс загрузки, превью, подбор текста по автору и длительности, разбор Яндекс.Музыки |
| `lyrics` (пакет `musicol-core`) | разбор LRC (включая несколько меток на строку) |
| `decor` (пакет `musicol-core`) | главный цвет обложки: насыщенный оттенок, серая обложка без цвета, подъём тёмного |
| `decor::background_tests` | подготовка фона: уменьшение картинки и размытие |
| `model` (пакет `musicol-core`) | сортировка списка по ключам и направлению, похожие треки из библиотеки |
| `m3u` (пакет `musicol-core`) | разбор и запись плейлистов, сравнение путей без учёта регистра |
| `ui::settings_tests` (окно) | выбор подстраницы настроек по поиску, слова для поиска |
| `db` (пакет `musicol-core`) | миграции схемы, плейлисты, избранное |
| `library` (пакет `musicol-core`) | длительность и битрейт из файла, разбор имён |
| `tags` (пакет `musicol-core`) | запись тегов и обложек в m4a/mp3 |
| `theme` (пакет `musicol-core`) | разбор цветов, палитра, пресеты |
| `app::*_tests` (окно) | очередь, удаление дубликатов, настройки, «какие файлы стали сиротами» |
| `system::tests` (окно) | количество ядер |
| `sync` | восстановление отравленного мьютекса (косвенно через остальные тесты) |

## Живые тесты (`--ignored`)

### Звук и сеть

- `live_crossfade_switches_track` — после кроссфейда играет новый трек с ненулевой позицией.
- `live_restart_storm_keeps_playing` — 30 перезапусков со сменой скорости и перемоткой за <1 с, позиция не уезжает.
- `live_media_info_and_embed` — yt-dlp отдаёт название, канал и превью, теги и обложка пишутся в файл.
- `live_download_with_progress` — скачивание с прогрессом 100 %, теги и обложка на месте.
- `live_soundcloud_download_tags` — скачивание по ссылке SoundCloud: «автор — название» и теги в файле.
- `live_repair_file` — дооформление файла: автор, альбом и обложка.
- `live_cover_color` — главный цвет обложки реального файла.
- `live_lyrics_search`, `live_metadata_search`, `live_similar_search`, `live_platform_search` — сетевые поиски.
- `live_yandex_download_search` — Яндекс.Музыка по сохранённому токену.

### Прочее

```bash
cargo test -- --ignored --nocapture live_engine_tempo_matches_clock
# за 1500 мс реального времени позиция должна вырасти примерно на 1500 мс

cargo test -- --ignored --nocapture live_engine_playback_duration
# файл на 3,0 с должен отыграть за ~3000 мс (проверка 44,1 → 48 кГц)

cargo test -- --ignored --nocapture live_engine_plays_file
# движок играет первый файл библиотеки, позиция растёт

MUSICOL_ANALYZE="путь к файлу" cargo test -- --ignored --nocapture live_pipeline_is_transparent
# уровень и тембр через движок совпадают с декодированием файла

MUSICOL_ANALYZE="путь к файлу" cargo test -- --ignored --nocapture live_probe_duration
# заголовок файла против полного декодирования
```

### Поиск обложек и текстов

```bash
cargo test -- --ignored --nocapture live_cover_search_speed
# 4 контрольных запроса: обложки и тексты, каждый не дольше 20 секунд

cargo test -- --ignored --nocapture live_cover_search_trace
# печатает кандидатов YouTube по проблемному запросу

cargo test -- --ignored --nocapture live_every_second_track
# каждый второй трек библиотеки: обложки + текст, ~3,5 минуты, падает при зависании >30 с
```

### Сеть и загрузка

```bash
cargo test -- --ignored --nocapture live_downloads_short_audio   # скачивает короткий трек
cargo test -- --ignored --nocapture live_download_url_meta       # ссылка → теги, обложка, длительность
cargo test -- --ignored --nocapture live_online_search           # поиск по источникам
cargo test -- --ignored live_related_from_both_catalogs          # похожие из Яндекса и SoundCloud
cargo test -- --ignored live_soundcloud_site_search
cargo test -- --ignored live_preview_audio_downloads             # отрывок 30 секунд
```

### Аккаунты и система

```bash
cargo test -- --ignored live_autostart_round_trip    # реестр: включить, прочитать, выключить
cargo test -- --ignored live_yandex_token_from_window
# нужен залогиненный профиль %APPDATA%\Musicol\web\yandex-app

MUSICOL_TEST_DEVTOOLS=9223 cargo test -- --ignored live_devtools_reads_cookies
# без запущенного Chrome с отладкой тест сам пропускается
```

### Замеры производительности

```bash
cargo test --release bench_hot_paths -- --ignored --nocapture
```

Ориентиры на этой машине: разбор LRC 800 строк — 0,13 мс, чистка имени — 2,5 мкс,
варианты запроса — 11 мкс, проверка релевантности — 1,5 мкс, сортировка 3000 треков — 35 мс
против 171 мс у прежнего варианта.

## Что делать, если живой тест упал

1. Прочитать его вывод: все живое печатает ключевые числа (длительность, кбит/с, источники, мс).
2. Проверить `%APPDATA%\Musicol\musicol.log` — там те же маркеры, что и в приложении.
3. Не «успокаивать» тест ослаблением проверки. Если проверка про длительность — значит
   действительно скачалось не то; чинить нужно загрузчик.
