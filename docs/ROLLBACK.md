# Откат и восстановление конфига

Короткая памятка: что делать, если настройки пропали, съехала громкость или новая
сборка ведёт себя хуже прежней. Все действия — без запущенного плеера.

## Где что лежит

| Что | Путь |
| --- | --- |
| Конфиг | `%APPDATA%\Musicol\config.json` |
| Бэкап 1 (закрыли настройки) | `%APPDATA%\Musicol\config.backup1.json` |
| Бэкап 2 (выход из приложения) | `%APPDATA%\Musicol\config.backup2.json` |
| Библиотека | `%APPDATA%\Musicol\library.db` |
| Лог | `%APPDATA%\Musicol\musicol.log` |
| Паника | `%APPDATA%\Musicol\crash.log` |
| Сборка плеера | `C:\Users\Ivan\Desktop\Musicol\release\Musicol.exe` (полная) и `Musicol-official.exe` (без загрузчика и входа) |
| Исходники | `C:\Users\Ivan\Desktop\Musicol\src` (git) |
| Плагины | `%APPDATA%\Musicol\plugins\` |

## Вернуть настройки после сброса

```powershell
Get-Process musicol -ErrorAction SilentlyContinue | Stop-Process -Force
Copy-Item "$env:APPDATA\Musicol\config.backup1.json" "$env:APPDATA\Musicol\config.json" -Force
```

Плеер пишет два бэкапа сам, в двух разных моментах:

- `config.backup1.json` — когда ты закрыл окно настроек (закончил правку);
- `config.backup2.json` — когда вышел из приложения.

Слот 1 — это «до последнего изменения настроек», слот 2 — «на момент выхода».
Если бэкапа нет — значит настройки ещё не закрывали/приложение ещё не выходило.

Громкость и мьют живут прямо в конфиге отдельными полями:

```jsonc
"volume": 0.75,        // уровень, который слышно
"muted": false,        // выключен ли звук кнопкой
"muted_volume": 0.75,  // уровень, к которому вернёмся после включения
"playing": false,      // продолжать трек при старте
"position_ms": 0       // с какой секунды продолжать
```

Правка этих полей руками безопасна: остальные настройки не затрагиваются.

## Откатить саму сборку

Если новая версия хуже, а старая собиралась из этого же дерева:

```bash
export PATH="/c/Users/Ivan/.cargo/bin:/c/Users/Ivan/Desktop/Musicol/tools/mingw64/bin:$PATH"
cd /c/Users/Ivan/Desktop/Musicol/src
git log --oneline -10         # найти коммит, на котором было хорошо
git stash list                # незакоммиченное, если есть
git switch -c rollback <sha>  # отдельная ветка, чтобы не терять текущую работу
cargo test --workspace && cargo build --release
```

```powershell
# сначала закрыть окно штатно (крестик или «Выход»), не убивать процесс:
# убитая копия оставляет призрачный значок в трее
Copy-Item "C:\Users\Ivan\Desktop\Musicol\src\target\x86_64-pc-windows-gnu\release\musicol.exe" `
  "C:\Users\Ivan\Desktop\Musicol\release\Musicol.exe" -Force
```

Копировать exe можно только при закрытом плеере: иначе `Device or resource busy`.
Копировать нужно **после** сборки, иначе тестируется старый бинарник. Официальная сборка
(`--no-default-features`) кладётся рядом как `release\Musicol-official.exe`.

## Если пропал звук

1. Посмотреть `%APPDATA%\Musicol\musicol.log`: строки `старт трека …`, `трек N: … Гц`,
   `аудиоустройство открыто`, `громкость …`. Отсутствие `старт трека` при нажатом play —
   это движок без загруженного источника.
2. Проверить в конфиге `volume` и `muted`: `volume` около нуля при `muted: false` даёт
   тишину без ошибок в логе.
3. Включить диагностику: `MUSICOL_PROFILE=1` — в лог попадают тайминги кадров и звука.

## Чего не делать

- Не запускать несколько копий одновременно: замок `Local\MusicolSingleInstance` держит
  один экземпляр, но лишние копии, запущенные до него, оставляют значки в трее.
- Не перезаписывать `config.json` при работающем плеере: приложение пишет его целиком
  из памяти и затрёт правку.
- Не править `library.db` руками: там очередь и метаданные, ломается тихо.
