# Тесты Musicol

Два уровня: обычные юнит-тесты (быстрые, без сети) и живые (помечены `#[ignore]`, ходят в сеть,
к файлам и к аудиоустройству). Полный прогон обычных — обязателен перед каждым ответом.

```bash
export PATH="/c/Users/Ivan/Desktop/musicol/tools/mingw64/bin:$PATH"
cargo test                                    # ~2 секунды, 135 тестов
cargo test -- --ignored --nocapture <имя>     # один живой тест с выводом
```

## Юнит-тесты: что покрыто

| Модуль | Проверяет |
| --- | --- |
| `audio::tests` | темп и позиция источника, реверс, конверсия скорости, WAV-генератор |
| `names::tests` | разбор «Исполнитель — Название», чистка мусорных хвостов, поиск известного артиста |
| `net::tests`, `net::helpers_tests` | варианты запроса, релевантность, разбор HTML/JSON, urlencode, ошибки yt-dlp |
| `lyrics::tests` | разбор LRC (включая несколько меток на строку) |
| `db::tests` | миграции схемы, плейлисты, избранное |
| `library::tests` | длительность и битрейт из файла, разбор имён |
| `tags::tests` | запись тегов и обложек в m4a/mp3 |
| `theme::tests` | разбор цветов, палитра, пресеты |
| `app::*_tests` | очередь, удаление дубликатов, настройки, «какие файлы стали сиротами» |
| `system::tests` | количество ядер |
| `sync` | восстановление отравленного мьютекса (косвенно через остальные тесты) |

## Живые тесты (`--ignored`)

### Звук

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
