@echo off
rem Резервная копия Musicol: git bundle + исходники + данные пользователя.
rem Запуск: backup.cmd "D:\Musicol-backup"
rem Куда копировать — знает только запускающий: скрипт ничего не запоминает.

setlocal
if "%~1"=="" (
  echo Укажите папку для копий: backup.cmd "D:\Musicol-backup"
  exit /b 1
)

set TARGET=%~1
set SOURCE=%~dp0..
set STAMP=%DATE:~6,4%-%DATE:~3,2%-%DATE:~0,2%
for /f "tokens=1-3 delims=:., " %%a in ("%TIME%") do set CLOCK=%%a%%b

if not exist "%TARGET%" mkdir "%TARGET%"
if errorlevel 1 (
  echo Не удалось создать папку %TARGET%
  exit /b 1
)

echo Копии в %TARGET%
cd /d "%SOURCE%"

rem 1. Вся история git одним файлом: ветки, теги, коммиты.
git bundle create "%TARGET%\musicol-%STAMP%.bundle" --all
if errorlevel 1 (
  echo ОШИБКА: git bundle не создался
  exit /b 1
)

rem 2. Рабочие исходники без каталога сборки и без инструментов.
if exist "%TARGET%\sources-%STAMP%.zip" del "%TARGET%\sources-%STAMP%.zip"
powershell -NoProfile -Command "Compress-Archive -Path 'src','crates','assets','docs','examples','Cargo.toml','Cargo.lock','build.rs','LICENSE','README.md' -DestinationPath '%TARGET%\sources-%STAMP%.zip' -Force"
if errorlevel 1 (
  echo ВНИМАНИЕ: архив исходников не создался, bundle на месте
)

rem 3. Данные пользователя: библиотека и настройки.
if exist "%APPDATA%\Musicol\library.db" (
  copy /y "%APPDATA%\Musicol\library.db" "%TARGET%\library-%STAMP%.db" >nul
  copy /y "%APPDATA%\Musicol\config.json" "%TARGET%\config-%STAMP%.json" >nul
)

echo.
echo Готово. Файлы:
dir /b "%TARGET%\*%STAMP%*"
echo.
echo Проверка bundle:  git clone "%TARGET%\musicol-%STAMP%.bundle" test-restore
endlocal
