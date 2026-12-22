//! Строки интерфейса: русский и английский.
//!
//! Основа локализации: любая подпись берётся по ключу, а не пишется в коде.
//! Язык хранится в настройках (`settings.lang`) и переключается на лету.
//!
//! Правило: добавил строку в интерфейс — добавь ключ в обе таблицы. Тест
//! `tables_have_the_same_keys` не даст забыть вторую.

use std::sync::atomic::{AtomicU8, Ordering};

/// Язык интерфейса.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
    Zh,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
            Lang::Zh => "zh",
        }
    }

    pub fn from_code(code: &str) -> Lang {
        let code = code.trim();
        if code.eq_ignore_ascii_case("en") {
            Lang::En
        } else if code.eq_ignore_ascii_case("zh") {
            Lang::Zh
        } else {
            Lang::Ru
        }
    }
}

/// Перевод по исходному русскому тексту: `say("Перемешать")`.
///
/// Так переводится всё, что уже написано в интерфейсе: русский текст остаётся
/// ключом, английский берётся из таблицы ниже. Нет перевода — вернётся тот же
/// русский текст, интерфейс не ломается.
pub fn say(text: &'static str) -> &'static str {
    match lang() {
        Lang::Ru => text,
        Lang::En => lookup(EN_BY_RU, text).unwrap_or(text),
        // Нет китайского — показываем английский: он понятнее русского.
        Lang::Zh => lookup(ZH_BY_RU, text)
            .or_else(|| lookup(EN_BY_RU, text))
            .unwrap_or(text),
    }
}


/// Китайский: переводится постепенно, остальное берётся из английского.
const ZH_BY_RU: &[(&str, &str)] = &[
    ("Очередь", "队列"),
    ("Все треки", "全部曲目"),
    ("Избранное", "收藏"),
    ("Папки", "文件夹"),
    ("Альбомы", "专辑"),
    ("Исполнители", "艺术家"),
    ("Плейлисты", "播放列表"),
    ("Настройки", "设置"),
    ("Папка", "文件夹"),
    ("Плейлист", "播放列表"),
    ("Раздел", " раздел"),
    ("Недавно добавленные", "最近添加"),
    ("Чаще всего слушаю", "播放最多"),
    ("Ни разу не играли", "从未播放"),
    ("Умные", "智能"),
    ("Оформление", "外观"),
    ("Плеер", "播放器"),
    ("Источники", "来源"),
    ("Система", "系统"),
    ("Стили", "样式"),
    ("Фон", "背景"),
    ("Эффекты", "效果"),
    ("Шрифты", "字体"),
    ("Треки", "曲目"),
    ("Панели", "面板"),
    ("Звук", "声音"),
    ("Переходы", "过渡"),
    ("Сервисы", "服务"),
    ("Загрузки", "下载"),
    ("Тексты", "歌词"),
    ("Общие", "常规"),
    ("Клавиши", "快捷键"),
    ("Аккаунты", "账户"),
    ("Расширения", "扩展"),
    ("Найти", "查找"),
    ("Текст", "文本"),
    ("Шрифт", "字体"),
    ("Акцент", "强调色"),
    ("Забыть", "取消"),
    ("Играет", "播放中"),
    ("Играть", "播放"),
    ("Обычно", "普通"),
    ("Отмена", "取消"),
    ("Пресет", "预设"),
    ("Убрать", "移除"),
    ("Яндекс", "Yandex"),
    ("готово", "готово"),
    ("ошибка", "错误"),
    ("Включён", "开"),
    ("Выключен", "关"),
    ("Обложки", "封面"),
    ("Открыть", "打开"),
    ("Похожие", "相似"),
    ("Русский", "俄语"),
    ("Скачать", "下载"),
    ("Удалить", "删除"),
    ("Карточки", "卡片"),
    ("Линейный", "线性"),
    ("По треку", "按曲目"),
    ("Сбросить", "重置"),
    ("Скорость", "速度"),
    ("Дубликаты", "重复曲目"),
    ("Компактно", "紧凑"),
    ("Просторно", "宽松"),
    ("Сохранить", "保存"),
    ("Цвет волн", "波纹颜色"),
    ("не задано", "未设置"),
    ("установка", "安装"),
    ("В плейлист", "加入播放列表"),
    ("Найти трек", "查找曲目"),
    ("Остановить", "停止"),
    ("По альбому", "按专辑"),
    ("Радиальный", "径向"),
    ("Свои цвета", "自定义颜色"),
    ("Скругления", "圆角"),
    ("Толщина, %", "粗细 %"),
    ("Эквалайзер", "均衡器"),
    ("Яркость, %", "亮度 %"),
    ("не нашлось", "未找到"),
    ("скачивание", "下载"),
    ("В избранное", "加入收藏"),
    ("Импорт .m3u", "导入 .m3u"),
    ("Мягкость, %", "柔和度 %"),
    ("Найти текст", "查找歌词"),
    ("Под обложку", "来自封面"),
    ("Степень, px", "圆角 px"),
    ("Текст песни", "歌词"),
    ("не сохранён", "未保存"),
    ("убрать цвет", "移除颜色"),
    ("Открыть .cue", "打开 .cue"),
    ("Отметить все", "全选"),
    ("Предусиление", "预增益"),
    ("Скачать трек", "下载曲目"),
    ("Скрыть текст", "隐藏歌词"),
    ("дооформление", "补全标签"),
    ("по умолчанию", "默认"),
    ("сканирование", "扫描中"),
    ("Во весь экран", "全屏"),
    ("Волны на фоне", "背景波纹"),
    ("Высота строки", "行高"),
    ("Переименовать", "重命名"),
    ("Показать файл", "显示文件"),
    ("Похожие треки", "相似曲目"),
    ("Разделы слева", "左侧分区"),
    ("Размытие фона", "背景模糊"),
    ("Точно удалить", "确认删除"),
    ("Яндекс.Музыка", "Yandex Music"),
    ("вход сохранён", "已登录"),
    ("ищу варианты…", "正在搜索…"),
    ("очередь пуста", "队列为空"),
    ("Источник цвета", "颜色来源"),
    ("Колонки списка", "列表列"),
    ("Обновить папку", "刷新文件夹"),
    ("Обычный размер", "普通大小"),
    ("Папка загрузок", "下载文件夹"),
    ("Пауза (пробел)", "暂停 (空格)"),
    ("Показать треки", "显示曲目"),
    ("Следующий трек", "下一首"),
    ("Трек не выбран", "未选择曲目"),
    ("Экспорт в .m3u", "导出为 .m3u"),
    ("Буфер звука, мс", "音频缓冲 ms"),
    ("Записать в теги", "写入标签"),
    ("Затемнение фона", "背景变暗"),
    ("Играть (пробел)", "播放 (空格)"),
    ("Количество волн", "波纹数量"),
    ("Обновить список", "刷新列表"),
    ("Очистить журнал", "清空日志"),
    ("Предыдущий трек", "上一首"),
    ("Прозрачность, %", "不透明度 %"),
    ("Недавно добавленные", "最近添加"),
    ("{} / {} альб.", "{} / {} 专辑"),
    ("Браузеры: {}", "浏览器：{}"),
    ("Данные: {}", "数据：{}"),
    ("Подождите {} с…", "Подождите {} с…"),
    ("{} из {}", "{} / {}"),
    ("групп: {}", "组：{}"),
    ("Удалить ({})", "删除 ({})"),
    ("{} кбит/с", "{} kbps"),
    ("Очередь {}", "队列 {}"),
];
/// Подставляет значения в переведённый шаблон: `fill("треков: {}", &[&count])`.
/// Так переводятся строки, которые собираются с числами.
pub fn fill(template: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let mut text = say(template).to_string();
    for value in args {
        if let Some(position) = text.find("{}") {
            text.replace_range(position..position + 2, &value.to_string());
        }
    }
    text
}

/// Русский текст → английский. Пополняется по разделам интерфейса.
const EN_BY_RU: &[(&str, &str)] = &[
    ("Ничего не играет", "Nothing playing"),
    ("Перемешать", "Shuffle"),
    ("Повтор", "Repeat"),
    ("Пауза (пробел)", "Pause (space)"),
    ("Играть (пробел)", "Play (space)"),
    ("Эквалайзер", "Equalizer"),
    ("Мини-плеер", "Mini player"),
    ("Свернуть в трей", "Minimize to tray"),
    ("Текст песни на весь экран", "Lyrics full screen"),
    (" дБ", " dB"),
    ("Вид", "View"),
    ("Фон", "Background"),
    ("Авто", "Auto"),
    ("Свои", "Custom"),
    ("Сила", "Strength"),
    ("Трек", "Track"),
    ("выше", "higher"),
    ("ищу…", "searching…"),
    ("ниже", "lower"),
    ("Найти", "Find"),
    ("Текст", "Text"),
    ("Шрифт", "Font"),
    ("Акцент", "Accent"),
    ("Забыть", "Forget"),
    ("Играет", "Playing"),
    ("Играть", "Play"),
    ("Обычно", "Normal"),
    ("Отмена", "Cancel"),
    ("Пресет", "Preset"),
    ("Тексты", "Lyrics"),
    ("Убрать", "Remove"),
    ("Яндекс", "Yandex"),
    ("готово", "done"),
    ("ошибка", "error"),
    ("Включён", "On"),
    ("Обложки", "Covers"),
    ("Открыть", "Open"),
    ("Очередь", "Queue"),
    ("Похожие", "Similar"),
    ("Русский", "Russian"),
    ("Скачать", "Download"),
    ("Угол, °", "Angle, °"),
    ("Удалить", "Delete"),
    ("Выключен", "Off"),
    ("Карточки", "Cards"),
    ("Линейный", "Linear"),
    ("По треку", "Per track"),
    ("Сбросить", "Reset"),
    ("Скорость", "Speed"),
    ("картинки", "images"),
    ("открываю", "opening"),
    ("Дубликаты", "Duplicates"),
    ("Компактно", "Compact"),
    ("Настройки", "Settings"),
    ("Поставить", "Set"),
    ("Проверить", "Check"),
    ("Просторно", "Spacious"),
    ("Сохранить", "Save"),
    ("Цвет волн", "Wave colour"),
    ("добавить:", "add:"),
    ("не задано", "not set"),
    ("установка", "installing"),
    ("В плейлист", "To playlist"),
    ("Как акцент", "As accent"),
    ("Найти трек", "Find track"),
    ("Остановить", "Stop"),
    ("По альбому", "Per album"),
    ("Радиальный", "Radial"),
    ("Свои цвета", "Custom colours"),
    ("Скругления", "Rounded corners"),
    ("Толщина, %", "Thickness, %"),
    ("Яркость, %", "Brightness, %"),
    ("не нашлось", "nothing found"),
    ("скачивание", "downloading"),
    ("В избранное", "Add to favorites"),
    ("Второй план", "Background layer"),
    ("Импорт .m3u", "Import .m3u"),
    ("Мягкость, %", "Softness, %"),
    ("Найти текст", "Find lyrics"),
    ("Под обложку", "From cover"),
    ("Степень, px", "Rounding, px"),
    ("Текст песни", "Lyrics"),
    ("не сохранён", "not saved"),
    ("убрать цвет", "remove colour"),
    ("Открыть .cue", "Open .cue"),
    ("Отметить все", "Select all"),
    ("Предусиление", "Preamp"),
    ("Скачать трек", "Download track"),
    ("Скрыть текст", "Hide lyrics"),
    ("дооформление", "repairing"),
    ("по умолчанию", "default"),
    ("сканирование", "scanning"),
    ("Во весь экран", "Full screen"),
    ("Волны на фоне", "Waves in background"),
    ("Высота строки", "Row height"),
    ("Переименовать", "Rename"),
    ("Показать файл", "Show file"),
    ("Похожие треки", "Similar tracks"),
    ("Разделы слева", "Sections on the left"),
    ("Размытие фона", "Background blur"),
    ("Точно удалить", "Delete for sure"),
    ("Яндекс.Музыка", "Yandex Music"),
    ("вход сохранён", "signed in"),
    ("ищу варианты…", "searching options…"),
    ("ничего не ищу", "nothing to search"),
    ("очередь пуста", "queue is empty"),
    ("Источник цвета", "Colour source"),
    ("Колонки списка", "List columns"),
    ("Обновить папку", "Refresh folder"),
    ("Обычный размер", "Normal size"),
    ("Папка загрузок", "Download folder"),
    ("Показать треки", "Show tracks"),
    ("Следующий трек", "Next track"),
    ("Трек не выбран", "No track selected"),
    ("Чужой плейлист", "Someone else's playlist"),
    ("Экспорт в .m3u", "Export to .m3u"),
    ("+ Добавить цвет", "+ Add colour"),
    ("Буфер звука, мс", "Audio buffer, ms"),
    ("Записать в теги", "Write to tags"),
    ("Затемнение фона", "Background dim"),
    ("Количество волн", "Wave count"),
    ("Обновить список", "Refresh list"),
    ("Очистить журнал", "Clear log"),
    ("Предыдущий трек", "Previous track"),
    ("Прозрачность, %", "Opacity, %"),
    ("Сбросить полосы", "Reset bands"),
    ("Ширина карточки", "Card width"),
    ("закрыть вкладку", "close tab"),
    ("настройки сняты", "settings cleared"),
    ("ставлю обложку…", "setting cover…"),
    ("текста пока нет", "no lyrics yet"),
    ("читаю плейлист…", "reading playlist…"),
    ("Войти в браузере", "Sign in with browser"),
    ("Градиент на фоне", "Gradient in background"),
    ("Да, восстановить", "Yes, restore"),
    ("Дооформить треки", "Fill in tags"),
    ("Обложки в списке", "Covers in list"),
    ("Папка расширения", "Extension folder"),
    ("Плотность списка", "List density"),
    ("Развернуть плеер", "Expand player"),
    ("Размер шрифта, %", "Font size, %"),
    ("Скачивает сейчас", "Downloading now"),
    ("Сохранить пресет", "Save preset"),
    ("Удалить плейлист", "Delete playlist"),
    ("Ширина навигации", "Navigation width"),
    ("название пресета", "preset name"),
    ("Скачать по ссылке", "Download by link"),
    ("Снять сохранённое", "Clear saved"),
    ("Сохранить на трек", "Save to track"),
    ("Сохранить очередь", "Save queue"),
    ("Точно удалить всё", "Delete everything"),
    ("Устройство вывода", "Output device"),
    ("В каких плейлистах", "In which playlists"),
    ("Идёт сканирование…", "Scanning…"),
    ("Масштаб интерфейса", "Interface scale"),
    ("Название плейлиста", "Playlist name"),
    ("Названия по-русски", "Russian titles"),
    ("Ничего не найдено.", "Nothing found."),
    ("Остановить подсчёт", "Stop counting"),
    ("Показать дубликаты", "Show duplicates"),
    ("Скачать отмеченные", "Download selected"),
    ("Скопировать список", "Copy list"),
    ("нажмите сочетание…", "press a shortcut…"),
    ("обложка поставлена", "cover applied"),
    ("очередь перемешана", "queue shuffled"),
    ("Добавить в плейлист", "Add to playlist"),
    ("Обновить библиотеку", "Refresh library"),
    ("Открыть папку копий", "Open backups folder"),
    ("Посчитать громкость", "Measure loudness"),
    ("Размер текста песни", "Lyrics size"),
    ("очередь закончилась", "queue finished"),
    ("Автозапуск с Windows", "Start with Windows"),
    ("Прозрачность панелей", "Panel opacity"),
    ("Размер шрифта списка", "List font size"),
    ("Скачать этот вариант", "Download this one"),
    ("Скачивать через него", "Download through it"),
    ("Убрать из избранного", "Remove from favorites"),
    ("Выбрать картинку фона", "Choose background image"),
    ("Добавить очередь сюда", "Add queue here"),
    ("Показать файл в папке", "Show file in folder"),
    ("Прочитать из браузера", "Read from browser"),
    ("Удалить с устройства…", "Delete from device…"),
    ("Восстановить из копии:", "Restore from backup:"),
    ("Выбрать папку загрузок", "Choose download folder"),
    ("Допуск длительности, с", "Duration tolerance, s"),
    ("Скругление панелей, px", "Panel rounding, px"),
    ("Эквалайзер и скорость…", "Equalizer and speed…"),
    ("журнал действий очищен", "action log cleared"),
    ("Без паузы между треками", "No gap between tracks"),
    ("Открыть журнал действий", "Open action log"),
    ("Свечение у нижнего края", "Glow at the bottom edge"),
    ("возможности не заявлены", "no capabilities declared"),
    ("0 — волны стоят на месте", "0 — waves stand still"),
    ("Добавить папку с музыкой", "Add music folder"),
    ("Открыть папку расширений", "Open extensions folder"),
    ("Убрать из этого плейлиста", "Remove from this playlist"),
    ("Экспорт библиотеки в .m3u", "Export library to .m3u"),
    ("Яндекс.Музыка не ответила", "Yandex Music did not respond"),
    ("поставит ссылку в очередь", "will queue the link"),
    ("Большой буфер (HDD и сеть)", "Big buffer (HDD and network)"),
    ("Копировать базу раз в день", "Back up the library daily"),
    ("Крестик сворачивает в трей", "Close button minimizes to tray"),
    ("Папка для скачанной музыки", "Folder for downloaded music"),
    ("Плавное начало и конец, мс", "Fade in and out, ms"),
    ("Удалить файл с устройства?", "Delete file from device?"),
    ("смотрю плейлисты аккаунта…", "reading account playlists…"),
    ("у обложки нет яркого цвета", "cover has no bright colour"),
    ("yt-dlp (SoundCloud и видео)", "yt-dlp (SoundCloud and video)"),
    ("Кроссфейд между треками, мс", "Crossfade between tracks, ms"),
    ("Эксклюзивный режим (WASAPI)", "Exclusive mode (WASAPI)"),
    ("вставьте ссылку на плейлист", "paste a playlist link"),
    ("не нашёл ни одного браузера", "no browser found"),
    ("Запускаться свёрнутым в трей", "Start minimized to tray"),
    ("Одинаковых треков не нашлось", "No identical tracks found"),
    ("Установить из папки или .zip", "Install from folder or .zip"),
    ("вставьте ссылку или название", "paste a link or a title"),
    ("токен не появился за 5 минут", "token did not appear in 5 minutes"),
    ("Клик по строке запускает трек", "Clicking a row starts the track"),
    ("Трек: автор, название, альбом", "Track: artist, title, album"),
    ("в очереди нечего перемешивать", "nothing to shuffle in the queue"),
    ("в плейлисте ничего не нашлось", "nothing found in the playlist"),
    ("отметьте треки, которые нужны", "check the tracks you need"),
    ("у трека — когда что-то играет", "for the track — while something is playing"),
    ("вставить в список программ VPN", "paste into the VPN app list"),
    ("звуковое устройство недоступно", "audio device unavailable"),
    ("это ссылка — нажмите «Скачать»", "this is a link — press Download"),
    ("Папка расширения или архив .zip", "Extension folder or .zip archive"),
    ("Скачать трек или чужой плейлист", "Download a track or someone's playlist"),
    ("Удалить приложение и все данные", "Delete the app and all data"),
    ("запустить и спросить, что умеет", "run it and ask what it can do"),
    ("стереть записи журнала действий", "erase action log entries"),
    ("эквалайзер и скорость сохранены", "equalizer and speed saved"),
    ("Яндекс.Музыка: войдите в аккаунт", "Yandex Music: sign in"),
    ("https://youtu.be/… или Кошка Пыль", "https://youtu.be/… or Cat Dust"),
    ("всем трекам уже есть что показать", "every track already has something"),
    ("по умолчанию папка Музыка/Musicol", "default folder Music/Musicol"),
    ("Включите трек, чтобы увидеть текст", "Play a track to see lyrics"),
    ("добавить чужие плейлисты как новые", "add someone's playlists as new ones"),
    ("список процессов для VPN скопирован", "VPN process list copied"),
    ("токен, cookie или адрес из браузера", "token, cookie or address from browser"),
    ("ответило, но возможностей не назвало", "responded but named no capabilities"),
    ("трек не нашёлся ни в одном плейлисте", "track not found in any playlist"),
    ("у трека нет названия — искать нечего", "track has no title — nothing to search"),
    ("Убрать из библиотеки (файлы остаются)", "Remove from library (files stay)"),
    ("по возрастанию — нажмите для убывания", "ascending — click for descending"),
    ("по убыванию — нажмите для возрастания", "descending — click for ascending"),
    ("шрифт применяется ко всему интерфейсу", "font applies to the whole interface"),
    ("SoundCloud не ответил — проверьте сеть", "SoundCloud did not respond — check your network"),
    ("Файл будет удалён с диска без корзины.", "The file will be deleted without the recycle bin."),
    ("включите трек — похожие ищутся по нему", "play a track — similar ones are searched for it"),
    ("скачивание пойдёт через это расширение", "downloads will go through this extension"),
    ("Искать текст песни сам при старте трека", "Search lyrics automatically on track start"),
    ("поиск одинаковых треков в разных папках", "find identical tracks across folders"),
    ("теги обновлены — перечитываю библиотеку", "tags updated — reloading the library"),
    ("текст открывается на центральном экране", "lyrics open on the central screen"),
    ("этот трек играет: переключите и удалите", "this track is playing: switch and delete"),
    ("включите трек — плейлисты ищутся по нему", "play a track — playlists are searched for it"),
    ("если выключить — все углы станут прямыми", "turn off to make every corner sharp"),
    ("нажмите и затем наберите сочетание клавиш", "click, then press a key combination"),
    ("Текст ищется сам — или найдите его вручную", "Lyrics are searched automatically — or find them by hand"),
    ("открываю браузер для входа в Яндекс.Музыку…", "opening the browser to sign in to Yandex Music…"),
    ("у трека нет исполнителя — похожие не ищутся", "no artist — similar tracks cannot be searched"),
    ("выбрать папку, которую Musicol будет слушать", "choose a folder Musicol will watch"),
    ("дооформление остановится после текущего трека", "tagging stops after the current track"),
    ("все треки из очереди встанут в конец плейлиста", "every queue track goes to the end of the playlist"),
    ("звук не открылся — проверьте устройство вывода", "audio did not open — check the output device"),
    ("следующий трек встаёт в очередь плеера заранее", "the next track is queued in the player in advance"),
    ("токен не появился в адресной строке за 3 минуты", "token did not appear in the address bar in 3 minutes"),
    ("этот набор полос будет включаться с этим треком", "these bands will be applied with this track"),
    ("0 — фон однотонный, 1 — цвета такие, как выбраны", "0 — flat background, 1 — colours as chosen"),
    ("для поиска по плейлистам войдите в Яндекс.Музыку", "sign in to Yandex Music to search playlists"),
    ("скачает эту ссылку или лучший вариант по названию", "downloads this link or the best match by title"),
    ("текст без таймкодов — подсветка строки недоступна", "lyrics without timecodes — line highlight unavailable"),
    ("эквалайзер выключен — поставьте галочку «Включён»", "equalizer is off — tick Enable"),
    ("dinastija → династия; английские слова не трогаются", "dinastija → династия; English words are left alone"),
    ("не нашлось — проверьте исполнителя и вход в аккаунты", "nothing found — check the artist and account sign-in"),
    ("меньше — отзывчивее, больше — устойчивее при нагрузке", "smaller is snappier, bigger survives load better"),
    ("https://soundcloud.com/…/sets/… или ссылка на плейлист", "https://soundcloud.com/…/sets/… or a playlist link"),
    ("что нажимали и что записалось: теги, скачивание, поиск", "what was pressed and written: tags, downloads, search"),
    ("альбом одним файлом: треки из разметки пойдут в очередь", "album as one file: cue tracks go to the queue"),
    ("если скачанный трек длиннее или короче — он отклоняется", "a downloaded track of the wrong length is rejected"),
    ("настройки запомнятся и применятся при следующем запуске", "settings are saved and applied on next start"),
    ("настройки, база, кэш, автозапуск и сам файл Musicol.exe", "settings, database, cache, autostart and Musicol.exe itself"),
    ("С Яндекс.Музыки не скачать — ищем этот трек на площадках", "Yandex Music cannot be downloaded — searching the platforms"),
    ("Когда очередь кончилась — продолжать похожими из библиотеки", "When the queue ends — continue with similar tracks from the library"),
    ("Съешь ещё этих мягких французских булок — 0123456789 ABCdef", "Pack my box with five dozen liquor jugs — 0123456789 ABCdef"),
    ("измерить треки без ReplayGain: усиление и пик пишутся в базу", "measure tracks without ReplayGain: gain and peak go to the database"),
    ("Библиотека пуста. Кнопка «+» в шапке добавит папку с музыкой.", "Library is empty. The + button in the header adds a music folder."),
    ("0 — без сглаживания, 200–400 мс убирает щелчки на стыке треков", "0 — no fading, 200–400 ms removes clicks at track joints"),
    ("весь список треков одним плейлистом — для переноса или резерва", "the whole track list as one playlist — for moving or backup"),
    ("перевести латинские названия, похожие на транслит, в кириллицу", "convert Latin titles that look like transliteration to Cyrillic"),
    ("нужен вход в аккаунт: поиск, плейлисты и тексты идут через него", "account sign-in needed: search, playlists and lyrics go through it"),
    ("SoundCloud в России блокируется: сработает только с системным VPN", "SoundCloud is blocked in Russia: only works with a system VPN"),
    ("«Под обложку» берёт самый насыщенный цвет обложки играющего трека", "From cover takes the most saturated colour of the playing track"),
    ("масштаб действует на весь интерфейс: списки, панели, кнопки, настройки", "scale applies to the whole interface: lists, panels, buttons, settings"),
    ("снимок library.db в папке backup рядом с данными, хранятся 7 последних", "a library.db snapshot in the backup folder, last 7 kept"),
    ("0 — обычная смена, 3000–6000 — следующий трек входит до конца предыдущего", "0 — a plain switch, 3000–6000 — the next track enters before the end"),
    ("для треков без обложки и автора: ищет сведения на площадках и пишет в теги", "for tracks missing cover and artist: looks up platforms and writes tags"),
    ("SoundCloud в России блокируется: вход и поиск сработают только с системным VPN", "SoundCloud is blocked in Russia: sign-in and search need a system VPN"),
    ("Ссылка на плейлист SoundCloud, YouTube или Яндекс.Музыки: отметьте нужные треки", "A SoundCloud, YouTube or Yandex Music playlist link: check the tracks you need"),
    ("Ссылка или «исполнитель — название»: варианты ищутся сразу на YouTube и SoundCloud", "A link or artist — title: options are searched on YouTube and SoundCloud at once"),
    ("в окне всегда работают: пробел — пауза, вверх/вниз — треки, влево/вправо — громкость", "always work in the window: space — pause, up/down — tracks, left/right — volume"),
    ("VPN по программам: добавьте Musicol.exe, yt-dlp.exe, ffmpeg.exe, ffprobe.exe, downloader.exe", "Per-app VPN: add Musicol.exe, yt-dlp.exe, ffmpeg.exe, ffprobe.exe, downloader.exe"),
    ("праздничные схемы включают свои украшения: снег, паутину, салют или сердца — отдельно их не выбрать", "festive themes bring their decorations: snow, web, fireworks or hearts — not chosen separately"),
    ("Расширение — отдельная программа, которая общается с Musicol по протоколу из plugin.toml. Плеер работает и без них.", "An extension is a separate program talking to Musicol over the plugin.toml protocol. The player works without them."),
    ("вдвое больше запаса звука и буфер вывода 200 мс: для медленных дисков и сетевых папок. Перемотка станет чуть менее отзывчивой", "twice the audio reserve and a 200 ms output buffer: for slow disks and network folders. Seeking becomes a bit less responsive"),
    ("звук идёт прямо в устройство, мимо микшера Windows: другие программы в это время звука не получат. Кроссфейд и мэшап в этом режиме не работают; при ошибке плеер вернётся к обычному выходу", "audio goes straight to the device, bypassing the Windows mixer: other apps get no sound meanwhile. Crossfade and mashup do not work here; on any error the player falls back"),
    ("ничего не нашлось", "nothing found"),
    ("Плейлистов пока нет", "No playlists yet"),
    ("{} / {} альб.", "{} / {} albums"),
    ("Браузеры: {}", "Browsers: {}"),
    ("Данные: {}", "Data: {}"),
    ("Заменить базу копией {}? Текущая уйдёт в library.old.db", "Replace the database with {}? The current one goes to library.old.db"),
    ("Подождите {} с…", "Wait {} s…"),
    ("{} из {}", "{} of {}"),
    ("групп: {}", "groups: {}"),
    ("Удалить ({})", "Delete ({})"),
    ("{} кбит/с", "{} kbps"),
    ("Очередь {}", "Queue {}"),
    ("Войти в Last.fm", "Sign in to Last.fm"),
    ("Ключ приложения", "Application key"),
    ("Секрет приложения", "Application secret"),
    ("Отправлять прослушивания", "Send listens"),
    ("Last.fm: впишите ключ и секрет приложения", "Last.fm: enter the application key and secret"),
    ("Last.fm: открываю браузер…", "Last.fm: opening the browser…"),
    ("ключ и секрет приложения берутся на last.fm/api/account/create", "the application key and secret come from last.fm/api/account/create"),
    ("прослушивания уходят в Last.fm: сервис строит рекомендации", "listens go to Last.fm: the service builds recommendations"),
    ("бесплатный скробблинг, ключ не нужен", "free scrobbling, no key needed"),
    ("Токен пользователя", "User token"),
    ("токен берётся в профиле listenbrainz.org — подписка не нужна", "the token comes from your listenbrainz.org profile — no subscription"),
    ("создать плейлист с этим набором", "create a playlist with this set"),
    ("название плейлиста", "playlist name"),
    ("Перенесённый плейлист", "Transferred playlist"),
    ("треков", "tracks"),
    ("перенос: скачано {}, пропущено {}", "transfer: {} downloaded, {} skipped"),
    ("{}: войдите в окне браузера", "{}: sign in in the browser window"),
    ("пишу теги из {}", "writing tags from {}"),
    ("текст сохранён ({})", "lyrics saved ({})"),
    ("дооформляю треки: 0 из {}", "filling tags: 0 of {}"),
    ("в очередь добавлено треков: {}", "tracks queued: {}"),
    ("в очереди ещё {} треков", "{} more tracks in queue"),
    ("в очереди треков: {}", "tracks in queue: {}"),
    ("скачиваю через {}…", "downloading via {}…"),
    ("уже в очереди: {}", "already queued: {}"),
    ("теги не записались: {}", "tags not written: {}"),
    ("{}: токен получен из {}", "{}: token received from {}"),
    ("ListenBrainz: скробблинг включён ({})", "ListenBrainz: scrobbling enabled ({})"),
    ("дооформление закончено: {} треков", "tag filling finished: {} tracks"),
    ("нашлось вариантов: {}", "options found: {}"),
    ("готово: {}", "done: {}"),
    ("не вышло: {}", "failed: {}"),
    ("треков в плейлисте: {}", "tracks in playlist: {}"),
    ("обложка не поставлена: {}", "cover not applied: {}"),
    ("пресет «{}» сохранён", "preset “{}” saved"),
    ("открываю «{}»", "opening “{}”"),
    ("не удалось открыть «{}»", "could not open “{}”"),
    ("продолжаю похожими: {}", "continuing with similar: {}"),
    ("открыл {}: войдите и вставьте токен ниже", "opened {}: sign in and paste the token below"),
    ("{}: токен сохранён", "{}: token saved"),
    ("{}: токен прочитан из {}", "{}: token read from {}"),
    ("{}: вход забыт", "{}: signed out"),
    ("id: {} · протокол {} · {}", "id: {} · protocol {} · {}"),
    ("эквалайзер «{}» сохранён на трек", "equalizer “{}” saved to track"),
    ("ошибка записи: {}", "write error: {}"),
    ("Поиск {}", "Search {}"),
    ("{} · синхронизированный", "{} · synced"),
];

static CURRENT: AtomicU8 = AtomicU8::new(0);

fn code_of(value: u8) -> Lang {
    match value {
        1 => Lang::En,
        2 => Lang::Zh,
        _ => Lang::Ru,
    }
}

/// Переключает язык интерфейса.
pub fn set(lang: Lang) {
    let value = match lang {
        Lang::Ru => 0,
        Lang::En => 1,
        Lang::Zh => 2,
    };
    CURRENT.store(value, Ordering::Relaxed);
}

/// Текущий язык интерфейса.
pub fn lang() -> Lang {
    code_of(CURRENT.load(Ordering::Relaxed))
}

/// Русские строки.
const RU: &[(&str, &str)] = &[
    ("nav.queue", "Очередь"),
    ("nav.songs", "Все треки"),
    ("nav.favorites", "Избранное"),
    ("nav.folders", "Папки"),
    ("nav.albums", "Альбомы"),
    ("nav.artists", "Исполнители"),
    ("nav.playlists", "Плейлисты"),
    ("nav.fallback", "Раздел"),
    ("top.search", "Поиск по названию, исполнителю, альбому… (Ctrl+F)"),
    ("top.search_settings", "Поиск по настройкам…"),
    ("header.shuffle", "Перемешать"),
    ("header.shuffle.hint", "перемешать все треки в очереди один раз"),
    ("header.to_playlist", "В плейлист"),
    ("header.to_playlist.hint", "сохранить очередь отдельным плейлистом"),
    ("header.duplicates", "Дубликаты"),
    ("header.names", "Имена из файлов"),
    ("header.names.hint", "перечитать исполнителя и название там, где остались адреса сайтов и мусор"),
    ("player.nothing", "Ничего не играет"),
    ("player.custom", "Свои"),
    ("player.eq_preset", "эквалайзер: {}"),
    ("player.to_tray", "Свернуть в трей"),
    ("player.mini", "Мини-плеер"),
    ("player.karaoke", "Текст песни на весь экран"),
    ("player.eq", "Эквалайзер"),
    ("player.shuffle", "Перемешать"),
    ("player.prev", "Предыдущий трек (стрелка вверх)"),
    ("player.pause", "Пауза (пробел)"),
    ("player.play", "Играть (пробел)"),
    ("player.next", "Следующий трек (стрелка вниз)"),
    ("player.repeat", "Повтор"),

    ("view.queue", "Очередь"),
    ("view.songs", "Все треки"),
    ("view.favorites", "Избранное"),
    ("view.folders", "Папки"),
    ("view.folder", "Папка"),
    ("view.albums", "Альбомы"),
    ("view.album", "Альбом"),
    ("view.artists", "Исполнители"),
    ("view.artist", "Исполнитель"),
    ("view.playlists", "Плейлисты"),
    ("view.playlist", "Плейлист"),
    ("view.settings", "Настройки"),
    ("smart.recent", "Недавно добавленные"),
    ("smart.recent.hint", "добавленные за последние 30 дней, свежие сверху"),
    ("smart.most_played", "Чаще всего слушаю"),
    ("smart.most_played.hint", "по числу прослушиваний"),
    ("smart.unplayed", "Ни разу не играли"),
    ("smart.unplayed.hint", "ни одного прослушивания"),
    ("smart.caption", "Умные"),
    ("tab.0", "Оформление"),
    ("tab.1", "Плеер"),
    ("tab.2", "Источники"),
    ("tab.3", "Система"),
    ("page.0.0", "Стили"),
    ("page.0.1", "Фон"),
    ("page.0.2", "Эффекты"),
    ("page.0.3", "Шрифты"),
    ("page.0.4", "Треки"),
    ("page.0.5", "Панели"),
    ("page.1.0", "Звук"),
    ("page.1.1", "Переходы"),
    ("page.2.0", "Сервисы"),
    ("page.2.1", "Загрузки"),
    ("page.2.2", "Тексты"),
    ("page.3.0", "Общие"),
    ("page.3.1", "Клавиши"),
    ("page.3.2", "Аккаунты"),
    ("page.3.3", "Расширения"),
    ("playlists.new", "Новый плейлист"),
    ("playlists.import", "Импорт .m3u"),
    ("playlists.export", "Экспорт в .m3u"),
    ("playlists.empty", "Плейлистов пока нет"),
    ("settings.export_library", "Экспорт библиотеки в .m3u"),
    ("settings.export_library.hint", "весь список треков одним плейлистом — для переноса или резерва"),
    ("settings.import_playlist", "Импорт .m3u"),
    ("settings.import_playlist.hint", "добавить чужие плейлисты как новые"),
    ("settings.language", "Язык"),
    ("settings.language.hint", "English — черновик: переведены меню, разделы и настройки"),
];

/// Английские строки.
const EN: &[(&str, &str)] = &[
    ("nav.queue", "Queue"),
    ("nav.songs", "All tracks"),
    ("nav.favorites", "Favorites"),
    ("nav.folders", "Folders"),
    ("nav.albums", "Albums"),
    ("nav.artists", "Artists"),
    ("nav.playlists", "Playlists"),
    ("nav.fallback", "Section"),
    ("top.search", "Search by title, artist, album… (Ctrl+F)"),
    ("top.search_settings", "Search settings…"),
    ("header.shuffle", "Shuffle"),
    ("header.shuffle.hint", "shuffle every track in the queue once"),
    ("header.to_playlist", "To playlist"),
    ("header.to_playlist.hint", "save the queue as a separate playlist"),
    ("header.duplicates", "Duplicates"),
    ("header.names", "Names from files"),
    ("header.names.hint", "re-read artist and title where site names and junk are left"),
    ("player.nothing", "Nothing playing"),
    ("player.custom", "Custom"),
    ("player.eq_preset", "equalizer: {}"),
    ("player.to_tray", "Minimize to tray"),
    ("player.mini", "Mini player"),
    ("player.karaoke", "Lyrics full screen"),
    ("player.eq", "Equalizer"),
    ("player.shuffle", "Shuffle"),
    ("player.prev", "Previous track (up arrow)"),
    ("player.pause", "Pause (space)"),
    ("player.play", "Play (space)"),
    ("player.next", "Next track (down arrow)"),
    ("player.repeat", "Repeat"),

    ("view.queue", "Queue"),
    ("view.songs", "All tracks"),
    ("view.favorites", "Favorites"),
    ("view.folders", "Folders"),
    ("view.folder", "Folder"),
    ("view.albums", "Albums"),
    ("view.album", "Album"),
    ("view.artists", "Artists"),
    ("view.artist", "Artist"),
    ("view.playlists", "Playlists"),
    ("view.playlist", "Playlist"),
    ("view.settings", "Settings"),
    ("smart.recent", "Recently added"),
    ("smart.recent.hint", "added in the last 30 days, newest first"),
    ("smart.most_played", "Most played"),
    ("smart.most_played.hint", "by play count"),
    ("smart.unplayed", "Never played"),
    ("smart.unplayed.hint", "not a single play"),
    ("smart.caption", "Smart"),
    ("tab.0", "Appearance"),
    ("tab.1", "Player"),
    ("tab.2", "Sources"),
    ("tab.3", "System"),
    ("page.0.0", "Styles"),
    ("page.0.1", "Background"),
    ("page.0.2", "Effects"),
    ("page.0.3", "Fonts"),
    ("page.0.4", "Tracks"),
    ("page.0.5", "Panels"),
    ("page.1.0", "Sound"),
    ("page.1.1", "Transitions"),
    ("page.2.0", "Services"),
    ("page.2.1", "Downloads"),
    ("page.2.2", "Lyrics"),
    ("page.3.0", "General"),
    ("page.3.1", "Hotkeys"),
    ("page.3.2", "Accounts"),
    ("page.3.3", "Extensions"),
    ("playlists.new", "New playlist"),
    ("playlists.import", "Import .m3u"),
    ("playlists.export", "Export to .m3u"),
    ("playlists.empty", "No playlists yet"),
    ("settings.export_library", "Export library to .m3u"),
    ("settings.export_library.hint", "the whole track list as one playlist — for backup or moving"),
    ("settings.import_playlist", "Import .m3u"),
    ("settings.import_playlist.hint", "add someone else's playlists as new ones"),
    ("settings.language", "Language"),
    ("settings.language.hint", "English is a draft: menus, sections and settings are translated"),
];

fn lookup(table: &'static [(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, text)| *text)
}

/// Подпись по ключу. Нет перевода — вернётся русская строка, затем сам ключ.
pub fn t(key: &str) -> &'static str {
    let tables = if lang() == Lang::En { EN } else { RU };
    lookup(tables, key)
        .or_else(|| lookup(RU, key))
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_have_the_same_keys() {
        for (key, _) in RU {
            assert!(lookup(EN, key).is_some(), "нет перевода для {key}");
        }
        for (key, _) in EN {
            assert!(lookup(RU, key).is_some(), "лишний ключ в английской таблице: {key}");
        }
    }

    #[test]
    fn strings_are_not_empty_and_switch_with_language() {
        set(Lang::Ru);
        assert_eq!(t("nav.queue"), "Очередь");
        set(Lang::En);
        assert_eq!(t("nav.queue"), "Queue");
        assert_eq!(t("page.3.3"), "Extensions");
        assert_eq!(t("нет.такого.ключа"), "");
        set(Lang::Ru);
    }

    /// Страж локализации: непереведённых строк в интерфейсе не должно становиться больше.
    /// Считаются только литералы вне `say(...)`: обёрнутые уже переводятся.
    #[test]
    fn unwrapped_cyrillic_only_decreases() {
        const BUDGET: usize = 232;
        let files = [
            include_str!("ui.rs"),
            include_str!("app/playback.rs"),
            include_str!("app/plugins_ui.rs"),
            include_str!("app/queue.rs"),
            include_str!("app/search.rs"),
        ];
        let mut count = 0;
        for text in files {
            for line in text.lines() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("//") {
                    continue;
                }
                let mut offset = 0;
                while let Some(found) = line[offset..].find('"') {
                    let start = offset + found;
                    let before = &line[..start];
                    let wrapped = before.ends_with("say(") || before.ends_with("fill(");
                    let rest = &line[start + 1..];
                    let Some(close) = rest.find('"') else { break };
                    let literal = &rest[..close];
                    let cyrillic = literal
                        .chars()
                        .any(|symbol| ('А'..='я').contains(&symbol) || symbol == 'Ё' || symbol == 'ё');
                    if cyrillic && !wrapped {
                        count += 1;
                    }
                    offset = start + 1 + close + 1;
                }
            }
        }
        assert!(
            count <= BUDGET,
            "непереведённых строк {count}, бюджет {BUDGET}: оберните текст в crate::i18n::say(\"...\")"
        );
    }

    #[test]
    fn language_codes_round_trip() {
        assert_eq!(Lang::from_code("en"), Lang::En);
        assert_eq!(Lang::from_code("EN"), Lang::En);
        assert_eq!(Lang::from_code("ru"), Lang::Ru);
        assert_eq!(Lang::from_code(""), Lang::Ru);
        assert_eq!(Lang::En.code(), "en");
    }
}
