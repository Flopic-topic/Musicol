# Musicol

[Русский](README.md) · [English](README.en.md) · [中文](README.zh.md)

用 Rust 编写的 Windows 本地音乐播放器：egui + rodio + SQLite。
无遥测，所有数据都在 `%APPDATA%\Musicol`。

## 下载与安装

1. 从 `release` 文件夹（或 Releases 页面）获取 `Musicol.exe` 并运行。
2. 添加音乐文件夹：顶部的“+”按钮。
3. 想从平台下载曲目？安装插件：`downloads-plugin.zip` →
   **设置 → 系统 → 扩展 → 从文件夹或 .zip 安装** →
   “检查” → “通过它下载”。简短说明：
   [`docs/PLUGIN_DOWNLOAD_SHORT.md`](docs/PLUGIN_DOWNLOAD_SHORT.md)。

官方（主）版本**不包含下载器和账号登录**：没有 `yt-dlp`、没有 `ffmpeg`、没有
平台绕过代码。下载功能是用户自行安装的独立扩展。开发源码可以构建完整版
（`cargo build --release`），但 GitHub 发布的是官方版。
详见 [`docs/PUBLISHING.md`](docs/PUBLISHING.md)。

## 功能

| | |
|---|---|
| 音乐库 | 文件夹、标签、封面、艺术家、专辑、搜索；仅重新扫描变化的文件 |
| 播放器 | 播放控制、进度拖动、音量、不变调变速、交叉淡入淡出、无缝播放 |
| 音频 | 输出设备选择、WASAPI 独占、10 段均衡器、ReplayGain（标签与测量） |
| 格式 | mp3、flac、m4a、opus、ogg、wav；通过 `.cue` 打开整轨专辑 |
| 歌词 | 自动搜索、曲目旁的本地 `.lrc`、同步高亮、`−0.5/+0.5` 偏移、全屏卡拉OK、点击行跳转、保存 `.lrc` |
| 下载 | 通过插件：搜索并下载 YouTube、SoundCloud、Yandex Music；发行日期、队列、时长校验、标签和封面 |
| 标签修复 | “查找曲目”（Deezer、iTunes、MusicBrainz、SoundCloud、Yandex）、封面选择、标签编辑器、批量修复 |
| 播放列表 | 自建、智能（最近添加、播放最多、从未播放 + 自定义规则：流派、年份、时长、日期、播放次数、收藏）、封面、`.m3u` 导入导出 |
| 统计 | 最近 30 天播放：小时数、热门艺术家、热门曲目、每日柱状图 |
| 艺术家 | 来自 SoundCloud/Yandex Music 的头像，带磁盘缓存和人物占位图 |
| 外观 | 预设主题、自定义配色、渐变、背景图、波浪、字体、圆角、列表密度 |
| 系统 | 托盘、迷你播放器、Windows 媒体键（SMTC）、开机启动、自定义和全局热键（含鼠标按键）、后退/前进导航、便携模式、文件关联、设置导入导出 |
| 扩展 | 基于 `plugin.toml` 协议的外部程序：搜索、下载和 UI 屏幕；指南 — [`docs/PLUGIN_GUIDE.md`](docs/PLUGIN_GUIDE.md) |
| 数据 | 每日库备份并可从设置恢复，`tools\backup.cmd` 完整备份 |
| 语言 | 俄语、英语、中文 — 界面全部翻译，可即时切换 |
| Scrobbling 与状态 | ListenBrainz、Discord Rich Presence（曲目、艺术家、时间） |

## 与其他播放器的区别

| | Musicol | MusicBee | foobar2000 | Dopamine |
|---|---|---|---|---|
| 在应用内补充音乐库 | **有**（三个平台、队列；通过插件） | 无 | 无 | 无 |
| 标签与封面修复 | **有**（“查找曲目”、Deezer/iTunes/MusicBrainz） | 部分，靠插件 | 无 | 无 |
| 同步歌词与卡拉OK | **有** | 无 | 插件 | 无 |
| 智能播放列表 | 有，三个内置 + 自定义规则 | **规则更多** | 插件 | 无 |
| 插件与主题生态 | 自有协议扩展 | **大** | **巨大** | 无 |
| 均衡器、ReplayGain、WASAPI | 有 | **更完整（ASIO、DSP）** | **标杆** | 部分 |
| 跨平台 | 无，仅 Windows | 无 | Windows（有其他系统构建） | Windows、macOS、Linux |
| 体积与启动 | 25 MB，单个 exe | ~10 MB | ~5 MB | ~60 MB |

简而言之：它们胜在成熟与生态，我们胜在下载、标签修复和外观都集成在一个应用里。

## 扩展与下载

官方版**不包含** `yt-dlp`、`ffmpeg` 或下载代码。下载是独立扩展：
[设置 → 系统 → 扩展] → 安装 `downloads-plugin.zip` → “检查” → “通过它下载”。
插件会自行查找或下载 `yt-dlp.exe` 和 `ffmpeg` 并校验 SHA-256；它们不随 Musicol
分发。

- `crates/downloads-plugin` — 现成的 Rust 扩展（`downloader.exe`）。
- `examples/downloads-plugin` — Python 协议示例。
- `examples/visualizer-plugin` — UI 屏幕示例（`capabilities = ["ui"]`）。
- 指南：[`docs/PLUGIN_GUIDE.md`](docs/PLUGIN_GUIDE.md)，协议：[`docs/PLUGINS.md`](docs/PLUGINS.md)，
  简短说明：[`docs/PLUGIN_DOWNLOAD_SHORT.md`](docs/PLUGIN_DOWNLOAD_SHORT.md)。

- yt-dlp — Unlicense：https://github.com/yt-dlp/yt-dlp
- ffmpeg — 独立程序（LGPL/GPL）：https://ffmpeg.org/legal.html

从平台下载可能违反其使用条款。使用者自行承担责任。本项目与 YouTube、SoundCloud、
Yandex Music 及版权方无关。

## 关于 AI 的提示

本项目几乎全部内容——代码、界面、文字和文档——都是在人工智能帮助下完成的。
可能存在 bug、奇怪之处和未完善的地方：请谨慎使用，并备份音乐和设置。欢迎反馈问题。

## Bug 反馈

发现 bug 或无法使用？请在 GitHub Issues（https://github.com/Flopic-topic/Musicol/issues）反馈，或发送邮件至 **botftthree@gmail.com**，主题写 **Musicol**。 请附上 `%APPDATA%\Musicol\` 目录中的 `musicol.log`（以及 `crash.log`，如果有）。

## 支持项目

- DonationAlerts：https://www.donationalerts.com/r/8flopic_topic8
- DonateX：https://donatex.gg/donate/ZimerRU

加密货币：

- **TRON (TRC20)：** `TKPmpnkdTdsBP6DDTVpnPNa7zYVkuXve1o`
- **GRAM (TONCOIN)：** `UQAjYtMlg6jd9BkPUeZTaXmdiT-5Vcm8RDCk3VrdIAgNE_-Y`
- **BITCOIN (BTC)：** `bc1qehhmvv85sk4y0zhppujrr4hjadrvs0k06cumqt`
- **ETHEREUM (ETH)：** `0xEa8bF28178FF9D5e0a1AF86f5544CC6829ad9171`

## 面向开发者

### 构建

```bash
cargo test --workspace                  # 227 个测试，无网络
cargo build --release --no-default-features   # 官方版（无下载器、无登录）
cargo build --release                   # 开发用完整版（内置下载器）
```

产物：`target\x86_64-pc-windows-gnu\release\musicol.exe`。发布请使用
`--no-default-features`。

## 包结构

| 包 | 内容 |
| --- | --- |
| `src\` | 窗口：`app`、`ui`、`mini`、`keys`、`icons`、`system` |
| `crates\musicol-core` | 模型、数据库、音频、标签、主题、路径 |
| `crates\musicol-fetch` | 封面、歌词、平台、下载 |
| `crates\musicol-tokens` | 账号令牌与浏览器登录 |

依赖单向：窗口 → 网络 → 核心 → 令牌。

## 作者、版本与签名

- 作者：**Flopic_topic**
- 版本：**0.1-0.3R1B**（exe 属性 → 详细信息 → 产品版本）
- 许可证：MIT（[LICENSE](LICENSE)）

exe **尚未数字签名**（需要代码签名证书）。因此 SmartScreen 会提示“Windows 已保护
你的电脑”——这是正常的：点击“更多信息” → “仍要运行”。

## 文档

`docs/PRODUCT.md` — 是什么与为什么；`docs/ARCHITECTURE.md` — 架构；
`docs/PITFALLS.md` — 已解决的 bug 与规则；`docs/CORE.md` — 拆包过程；
`docs/TESTING.md` — 测试；`docs/ROLLBACK.md` — 回滚；`docs/VPN.md` — VPN 进程列表；
`docs/AGENT_LESSONS.md` — 过程教训；`docs/BUGS.md` — bug 登记；`docs/FEATURES.md` — 功能计划。

许可证 — MIT（`LICENSE`）。
