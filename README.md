![LinDeck — Native System Control Center for SteamOS & Linux](docs/assets/hero.png)

<p align="center">
  <a href="https://gitcode.com/alltogether/lindeck/releases/latest"><strong>GitCode 国内高速下载</strong></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/Hukerr/lindeck/releases/latest"><strong>GitHub Releases</strong></a>
  &nbsp;·&nbsp;
  <a href="CHANGELOG.md">更新日志</a>
  &nbsp;·&nbsp;
  <a href="#02--核心能力">核心能力</a>
  &nbsp;·&nbsp;
  <a href="#04--架构与安全模型">架构与安全</a>
  &nbsp;·&nbsp;
  <a href="#05--从源码构建与验证">源码构建</a>
</p>

<br />

> **SteamOS 是一个极其优秀的掌机操作系统，但它的桌面端日常维护不该是一场终端命令与路径迷宫的苦役。**
>
> **LinDeck** 是为 **SteamOS 3.5+（Steam Deck / KDE Plasma）** 与通用 x86_64 桌面 Linux 打造的原生系统控制中心。它以单文件便携 **`x86_64.AppImage`** 形态分发，绝不触碰 SteamOS 只读根分区 `/usr`，将硬件遥测、类 Windows 文件与存储管理、**114+ 国内直连 Decky 插件镜像**、一键安全汉化、系统更新无损恢复、桌面模组引擎与合规游戏专区收束于一套克制、可审计的原生界面之中。

<br />

![LinDeck Live Interface — Titanium Liquid Glass 1280×800](docs/assets/showcase-hero.png)

---

## 01 · 设计原则

| 原则 | 工程实现 |
| :--- | :--- |
| **免疫只读系统更新** | 配置、快捷启动台、模组注册表与操作审计全部落盘于 `$XDG_DATA_HOME/lindeck/`（SQLite WAL），**零 `/usr` 分区写入**；Polkit 规则与 Decky 服务同步写入 `/etc/atomic-update.conf.d/`，SteamOS 大版本更新后状态不丢失。 |
| **国内网络原生闭环** | 应用自更新与 **114+ 款 Decky 开源插件**全量分片镜像至 **GitCode 国内直连源**（GitHub 自动并行测速兜底）；游戏专区内置免浏览器官方 CDN 直连下载，不依赖第三方代理或外部浏览器。 |
| **两级最小权限边界** | 90% 日常能力 **0-root 用户态运行**；可选插件免密严格收敛于 `/etc/lindeck/decky-plugin-op.sh`（执行前校验 `uid=0` 与 SHA-256）；Decky Loader 二进制替换与 `sshd` 始终独立走显式单次 `pkexec`。 |
| **本地可审计、零遥测** | 无账号体系、无云端上报、无常驻轮询守护（空闲守护通过 `Condvar` 零唤醒挂起）；每一次文件变更、空间清理、服务切换与权限操作均写入本地 SQLite 审计日志，可随时核查与导出。 |

---

## 02 · 核心能力

![LinDeck Core Modules — Live 1280×800 Showcase](docs/assets/showcase-bento.png)

### 系统总览、硬件配置单与桌面控制
- **内核级硬件遥测**：直读 `/proc`、`/sys/class/hwmon` 与 `/sys/class/power_supply/BAT*`，实时呈现 APU/GPU 温度、风扇 RPM、整机功耗、真实电池健康度与充电上限，自动过滤蓝牙外设电量与 EC 桩值。
- **完整硬件配置单**：一键展开 APU、显卡驱动、内存、屏幕面板、NVMe / microSD 健康状态、BIOS 与 SteamOS 精确版本。
- **桌面运维快捷开关**：`sshd.service` 白名单启停、`systemd-inhibit` 管道托管防休眠（退出 LinDeck 即自动释放锁），以及可自定义 `.AppImage` / `.desktop` / 脚本 / 目录的 **Bento 快捷启动台**。

### 类 Windows 文件管理器与归档引擎
- **虚拟盘符与零门槛交互**：自动将主目录映射为 `C: 用户主盘 (SSD)`、外置卡映射为 `D:/E: microSD`，提供可点击面包屑地址栏、前进/后退、多选复制/剪切/粘贴（跨盘安全移动 + 重名保护）、F2 重命名、标准 Freedesktop XDG 回收站与详细文件属性。
- **内置压缩包在线预览与解压/打包**：无需切出终端即可预览 `.zip` / `.7z` / `.rar` / `.tar.*` 目录结构（内置 Zip-Slip 路径穿越拦截），支持一键解压到当前/指定目录与多选打包。
- **掌机专属直达**：一键定位 Steam 游戏安装目录、Proton 模拟 `C:\users\steamuser\` 存档目录，支持 `.AppImage` 一键安全赋权（`u+x`）运行及右键「发送到桌面快捷方式」。

### 存储感知与 Steam 专项清理
- **Windows 存储感知全景条**：按内置 SSD 与 microSD 分盘展示 **6 段空间分布**（游戏本体 / 着色器缓存 / Proton 前缀 / 可安全回收残留 / 其他已用 / 剩余空间）。
- **孤立 Proton 前缀自动识别**：解析多库 `libraryfolders.vdf` 与 `appmanifest_*.acf`，精准标出已卸载游戏遗留的 `compatdata` 与 `shadercache`，支持单游戏精准清理与**一键批量安全回收**（内置运行中游戏进程与 Proton 运行时保护白名单）。

### 114+ Decky 国内镜像商店、一键汉化与更新恢复
- **全量分片国内镜像**：每周自动同步上游开源仓库并分片发布至 GitCode（`s1` / `s2` / `s3`）与 GitHub，全量附带 `PLUGINS_SHA256SUMS.txt` 与 `ATTRIBUTION.md`。支持中文外号秒搜（如「红酒杯」→ `Wine Cellar`、「小黄鸭」→ `Decky LSFG-VK`、「风灵月影」→ `CheatDeck`）与热门下载榜单，诚实标注插件运行时网络分级。
- **安全一键汉化与无损还原**：内置 **30 套精选简体中文界面词典包**（支持云端热更新），通过 **5 路实测识别引擎**区分原生中文、Steam 原生词条、已汉化与纯英文，绝不误覆盖原生中文插件；JS 词法安全补丁器严守括号平衡与 RPC 调用完整性，支持安装自动汉化与一键无损回滚英文原版。
- **SteamOS / Steam 更新后 7 项深度体检与无损恢复**：0-root 排查服务状态、`.cef-enable-remote-debugging`、端口占用、Steam Beta 频道与 Decky 分支匹配度、权限漂移与日志故障取证；提供**一键修复服务与 CEF**、**国内镜像无损修复/切换正式版与测试版**（完整保留已装插件与数据）以及**一键安全模式**。
- **登录急救**：内置 Steam 卡登录转圈的三步处理指南与 SSH 恢复指引。

更新后整个插件入口消失时，打开 **游戏模式与插件 → 找回小插头**。先检查本机的 Steam 界面、菜单注册日志、后台服务、自启、调试标记和端口占用。新版模块界面配合 Decky Loader 4.0.0 或更新版本使用。联网检查后核对目标版本，安装时会备份设置并校验镜像。回到游戏模式按「…」查看入口。

若插件加载失败或反复报错，先核对本次启动的报错名单，再选择「临时停用并重启 Decky」。LinDeck 会备份 `~/homebrew/settings/loader.json`，把确认的插件加入 Decky 停用列表，保留文件和配置。同一页面可还原本次操作，原先停用的项目不受影响。

如果跑图助手已显示版本号，但重启时报 `Unsafe ~/homebrew/services directory ownership or permissions`，插件文件可能已经写入。在「游戏专区 → 原神」检查 Decky 修复方案。主程序通过校验时可离线修复服务目录，再到游戏模式确认助手是否出现。不要递归放宽整个 `homebrew` 的权限。

### 游戏性能与画质

在桌面模式打开 **游戏模式与插件 → 游戏性能与画质**。这里集中管理 MAKO 和小黄鸭。两套工具可分别安装，同一款游戏只开启一种补帧。切换前先关闭原工具的补帧和对应启动项，再重新启动游戏。

**MAKO**

1. 退出正在运行的游戏，确认 Decky 已启动。点 **一键安装**，LinDeck 从[国内镜像](https://gitcode.com/alltogether/lindeck/releases/tag/mako-decky)或[GitHub 备用镜像](https://github.com/Hukerr/lindeck/releases/tag/mako-decky)获取 MAKO Decky 正式版原包，校验 ZIP 和随包渲染器，安装面板、重启 Decky 并部署对应的 MAKO Renderer。独立版 Renderer 与插件共用文件，检测到独立安装时请在 MAKO 内管理。手动安装的面板需先确认交由 LinDeck 管理。
2. 回到游戏模式按 **··· → Decky → MAKO → 使用说明 → 为游戏添加启动选项**。找到要使用的游戏并开启。已有复杂启动项时请按 MAKO 提示手动合并。LinDeck 不批量修改 Steam 启动项。
3. 启动游戏并保存独立配置，在 MAKO 打开「启用帧生成（重启）」，重启游戏后在「实时状态」核对。日常使用可以关闭 LinDeck。详见[官方配置说明](https://github.com/eugeniosegala/MAKO/blob/main/plugin/docs/CONFIGURATION.md)。
4. MAKO FG、内置缩放和滤镜无需购买小黄鸭。LSFG 和 LS1 需要本机正版 Lossless Scaling。MAKO FG 模型和着色器仅限非商业研究与教育用途，运行时另有许可。镜像原样保留作者署名、许可和第三方声明，详见[来源、代码和完整条款](https://gitcode.com/alltogether/lindeck/releases/download/mako-decky/ATTRIBUTION.md)。

**MAKO 更新、回退与卸载**

- [仓库同步任务](.github/workflows/sync-mako.yml)计划每天北京时间 05:17 运行，也可手动触发。它只从 [MAKO Releases](https://github.com/eugeniosegala/MAKO/releases) 选最新的 `plugin-vX.Y.Z` 正式版，核对原包 SHA-256、权限、随包渲染器和模型许可。两个仓库在 `mako-decky` 下先上传原包与声明，再更新 `mako.json`。不会单独同步 `render-v*`、测试版或小黄鸭的付费文件。
- 客户端检查版本和下载 ZIP 时都先访问 LinDeck 的 GitCode。清单不可用、版本落后于本机已知记录、文件下载或校验失败时才尝试 LinDeck 的 GitHub 镜像。两边均失败时保留原安装。已校验的本机缓存和下载目录中的匹配文件可直接复用。
- 面板已启用且打开「每日检查更新」时，LinDeck 在启动、回到前台和运行期间核对时间。距上次成功检查满 24 小时后查询镜像稳定版，失败后至少等待一小时再自动重试。点「检查更新」可立即查询，点「立即更新」手动安装。关闭 LinDeck 后没有后台检查服务。
- 「空闲时自动安装」只作用于由 LinDeck 管理、面板和渲染器匹配的安装。检测到游戏运行、处于游戏模式或缺少有效的 Decky 免密授权时，更新包会留待稍后安装。无需开启免密即可手动授权。更新后请重启设备。
- 下载较慢时，把与页面版本一致的官方 `MAKO-Decky-v版本号.zip` 原包放进 `~/Downloads` 或 `~/下载`，再次点击安装。首次离线可用 [MAKO-Decky-v5.9.0.zip](https://gitcode.com/alltogether/lindeck/releases/download/mako-decky/MAKO-Decky-v5.9.0.zip)。LinDeck 只复用通过大小和 SHA-256 校验的文件。
- LinDeck 检查面板入口和 Vulkan 图层，并按随包清单核对渲染库、补帧程序和滤镜文件。文件缺失、内容损坏或版本不匹配时显示「待修复」，暂缓自动安装。点「修复」可按现有版本重新部署。更新前会核对上一版安装包。替换面板后部署失败时，LinDeck 会尝试恢复已管理的旧版。手动回退或安装中断后暂停自动安装，确认可用后再打开。
- 先在 MAKO 中关闭各游戏的启动项，再从本页卸载面板与渲染器。保留游戏配置和共享 Flatpak 扩展。「已装管理与汉化」中的通用卸载只移除面板。

**小黄鸭 LSFG-VK**

使用本机 Steam 正版 Lossless Scaling。按页面指引安装面板，核对 `lsfg-vk` 测试分支和 `lsfg-vk.dll`，再部署或修复 v2.0 底层。小黄鸭沿用插件商店的 GitCode 和 GitHub 双源，可在本页手动更新面板。

### 串流中心 · Windows PC

**玩电脑上的 Steam 游戏**

两边登录同一 Steam 账号，电脑开着 Steam，游戏只需装在电脑上。Steam Deck 游戏模式下按 **STEAM → 库**，选择游戏，点 **流式传输**。如果显示「安装」或「开始游戏」，点旁边的 **▼**，选择你的 Windows 电脑，再点「流式传输」。不用另装软件或先打开 LinDeck。

在 LinDeck 的 **游戏与生态 → 串流中心** 点 **打开 Steam 游戏库** 也能进入。选电脑和启动游戏都在 Steam 里完成。没看到电脑时，确认两端在线、连到同一路由器，在两边的 **Steam → 设置 → 远程畅玩** 检查开关。首次运行可先在电脑上打开一次游戏。详见 [Steam 远程畅玩](https://help.steampowered.com/zh-cn/faqs/view/0689-74B8-92AC-10F2)。

<details>
<summary>可选 · 串流 Windows 桌面或其他应用</summary>

需要看到整个 Windows 桌面或使用其他启动器时，再进入 **串流中心 → 串流 Windows 桌面**。这条路线需要在两端另装软件。首次配置请在掌机桌面模式操作，两台设备连接同一局域网。

1. **准备电脑。** 在 Windows 上安装并运行 [Sunshine](https://github.com/SunshineStream/Sunshine/releases/latest) 或 [Apollo](https://github.com/ClassicOldSong/Apollo/releases/latest) 中的一款。前者适合使用现有显示器，后者可创建虚拟显示器。在电脑上通过托盘打开管理页（默认 `https://localhost:47990`），在 **Applications** 确认有桌面或要玩的游戏。
2. **添加电脑。** 在掌机点 **安装 Moonlight**，已有 Flatpak 稳定版会直接识别。点 **添加电脑 → 查找局域网电脑**，选择后保存。没有搜到时，在电脑上运行 `ipconfig`，手动填入局域网 IPv4 地址。当前使用默认端口，无需开放公网端口。
3. **配对。** 点 **开始配对**，把 Moonlight 窗口显示的四位数字输入电脑管理页的 **PIN**。回到 LinDeck 点 **读取应用**。已经配对过可直接读取。LinDeck 只在本机保存电脑资料、应用列表和画质，不保存配对 PIN、证书或电脑密码。
4. **开始串流。** 选择电脑返回的应用，例如 Desktop 或 Steam Big Picture，点 **开始串流**。默认 1280×800、60 FPS、15 Mbps。OLED 机型可选 90 FPS，电脑显示器为 16:9 时可选 1280×720。画面卡顿时先降低码率，建议电脑接网线，掌机使用 5 GHz 或 6 GHz Wi-Fi。
5. **游戏模式直启。** 选择应用，点 **加入 Steam**，核对账号。Steam 正在运行时请先保存游戏进度，确认后 LinDeck 会退出 Steam、备份快捷方式文件、写入后再启动 Steam。回到 **游戏库 → 非 Steam 游戏** 就能直接启动，无需打开 LinDeck。断开串流默认保留电脑上的游戏。

每台电脑可保存不同画质，每个应用可各自加入游戏库。更换电脑地址后需要重新读取应用。更换地址、画质或 Moonlight 安装位置后，点已有入口旁的 **同步新设置**。不再使用时先逐个移除游戏库入口，再移除电脑记录。移除记录会保留 Moonlight 的配对，配对授权可在电脑端管理。

首次安装从 [Flathub](https://flathub.org/apps/com.moonlight_stream.Moonlight) 获取 Moonlight 稳定版，安装到当前用户。已有安装按原位置和软件源检查更新、更新或重新安装。系统同时装有两个版本时优先用当前用户的稳定版。发现功能依赖 Avahi，手动填写地址无需 Avahi。无法连接时检查两端是否在同一局域网、路由器是否开启设备隔离，以及 Windows 防火墙是否允许串流服务使用专用网络。详见 [Moonlight 配置指南](https://github.com/moonlight-stream/moonlight-docs/wiki/Setup-Guide)。

</details>

### 掌机触屏键盘

在桌面模式打开「软件专区 → 输入法与键盘 → 掌机触屏键盘」。点 **打开键盘** 即可使用 26 键全键盘，再点想输入文字的地方。输入全拼 `nihao` 或简拼 `nh` 都能选「你好」，混拼 `nihaosj` 可选「你好世界」。无需手机或联网，也无需替换系统输入法。

- 空格选首词，左右滑动候选栏翻页，点 **更多** 展开。带 **≈** 的是纠错建议，例如 `nihoa` 会提示「你好」。想保留刚打的字母，可以点 **原文**。
- 双指交替打字时，先按下的字母会排在前面。滑动空格或点方向键可在拼音中移动光标，改好后再选词。长按退格连续删除，删完拼音就会停下。点 **英** 切换英文。
- 点 **整句** 可以先在键盘中改字，点 **上屏** 发送整句。不能自动粘贴时，点 **复制**，再到应用内粘贴。
- 检测到目标窗口或授权变化时，键盘会暂停上屏，保留尚未发出的文字。点 **查看草稿** 核对内容，重新选中输入框，再点 **上屏**。同一应用里的不同输入框和部分原生 Wayland 窗口可能无法区分，切换前建议先用 **整句**。
- 点 **上移** 避开输入框。点 **收起** 后从屏幕右侧或 LinDeck 托盘菜单唤回。退出 LinDeck 会关闭键盘。
- **文字通过系统剪贴板上屏，会替换剪贴板内容，系统可能保留复制历史。请勿输入密码、验证码等敏感信息。**

浮窗需要 Linux 桌面、Python 3、GTK 3 和 X11 或 XWayland。X11 应用通过 XTest 模拟粘贴。原生 Wayland 应用可在打开键盘前勾选本次键盘控制授权，允许桌面通过系统门户发送按键，需要 KDE Klipper 支持。授权不含屏幕和指针，关闭键盘后结束。拒绝授权仍可使用整句复制。游戏模式继续使用 Steam + X。

离线词库基于 [Android PinyinIME](https://android.googlesource.com/platform/packages/inputmethods/PinyinIME/+/49aebad1c1cfbbcaa9288ffed5161e79e57c3679/jni/data/)，保留 [Apache 2.0 许可](src/lib/pinyin.NOTICE.txt)。`scripts/build_touch_pinyin.py` 将原始读音、词频和 `scripts/touch_phrases.txt` 的补充词编成索引。日常构建直接使用仓库内的 `pinyin.gz`。选词偏好与最近的接续词只在本次键盘进程中保留，关闭后清空。

### 桌面模式 Steam + X 提示加入预览通道

在「桌面输入法 Fcitx5」或「软键盘与游戏模式」点击 **检查 Steam 软键盘**。桌面雾凇拼音与 Steam 自带简体中文布局使用不同的输入接口。[Steam 的同类问题记录](https://github.com/ValveSoftware/steam-for-linux/issues/13350)显示，IBus 或其 `pinyin` 引擎不可用时也会出现这条提示。先保留当前稳定通道。

确认接口冲突后，才需要考虑分开使用。此选项只停用 Fcitx5 的 IBus 兼容接口，可能影响其他依赖该接口的应用。保存工作，切到游戏模式再返回桌面，重新检测并试打。若其他应用输入异常，可回到同一处还原。系统拼音已安装但服务未运行时，可选择只在当前桌面会话启动 IBus。

如果复检提示「IBus 连接记录已失效」，可按提示备份失效记录并启动桌面自带的 IBus 服务。LinDeck 只处理当前 Wayland 会话中经日志和服务状态确认失效的记录，备份位于 `~/.local/state/lindeck/ibus-recovery`。打开 Steam + X，选择简体中文，试打 `nihao`。

### 《原神》探索路线与经典原生移植

- **原神跑图助手** 是独立的 Decky 插件。LinDeck v0.9.36 内置跑图助手 0.18.1。需要安装或升级时，请到「游戏专区 → 原神」操作，按提示重启 Decky。在「地区」选一次国家，下次点「继续跑图」。八国全收集已加入挪德卡莱与霜月、至冬，璃月沿途新增 238 处木匣与石堆。空之神殿从「地区 → 更多功能 → 蒙德」进入。有旧进度时可点「接着全收集」。详见[全收集与旧档续跑](decky-genshin/README.md)。
- **任务指引** 可从「跟跑」或待回访的目标点开「查相关任务」。查完按 B 返回，做完前置可按原断点返程。侧栏还可展开机关操作步骤。「任务」页支持本机识别游戏左侧的简中目标，也可手动选任务和翻步。手动模式不读取画面。内置 2,715 条任务记录，支持离线查阅和按需联网更新。详见[任务库说明](decky-genshin/QUESTS.md)。
- **原神视频跟跑助手** 是另一个可单独安装的 Decky 插件，LinDeck v0.9.36 内置 0.1.1。在「游戏专区 → 原神」安装后，可在游戏内按地区、分 P 和点位播放 B 站「你的影月月」的攻略。支持官方扫码登录、清晰度选择、倍速和断点续播。如果扫码窗口打不开，可选「用 Steam 网页登录」。需要联网，播放权限由 B 站决定。详见[视频跟跑与登录说明](decky-genshin-video/README.md)。
- **经典原生移植**支持 Ship of Harkinian 和 DevilutionX。导入时先校验和暂存，遇到其他 ROM 或文件冲突会停止。原地转换前会把原件保存在素材目录的 `backups/import-*` 下。目标文件系统需支持硬链接，建议使用 SteamOS 默认的 ext4 分区。Steam 快捷方式仅管理完整路径和标签都匹配的条目。

### 官方自研伴侣插件 · `LinDeck 助手`（游戏模式 QAM）
- 随插件商店内置 MIT 开源 Decky v3 插件 [`LinDeckCompanion`](decky-companion/)，在游戏模式按下 **`...`** 键即可：
  - **Wi-Fi 热点快切**：基于异步 `nmcli` 秒扫周边与已保存热点，无需退回桌面或翻找系统设置即可切换网络，支持虚拟键盘输密与隐藏 SSID。
  - **模组实时开关**：通过统一文件锁与共享注册表（`registry.json` + `registry.lock`）与桌面端实时同步，游戏模式内直接启停已装游戏模组（内置运行中游戏写保护）。

### 傻瓜式桌面模组管理（Mod Engine）
- **自动识游戏与免解压探测**：内置 **46 款 Steam Deck 热门游戏画像**（UE4/5、RE Engine、Unity/BepInEx、Creation、SMAPI、LSPK 等）及未知游戏动态引擎识别，自动扫描 `~/Downloads` 候选模组包并智能剥离多层套娃目录。
- **零额外空间与不可变原版备份**：同盘优先采用硬链接部署（零额外体积），覆盖冲突支持优先级排序，所有被替换的原版文件自动落盘至不可变备份区，停用或卸载即毫秒级无损还原。
- **Proxy DLL 启动项助手**：自动识别 `dinput8` / `winhttp` / `version` / `dwmapi` 钩子库，一键生成 `WINEDLLOVERRIDES` 并只读核验 Steam `localconfig.vdf` 生效状态。

### 软件专区 · 哔哩哔哩 Windows 官方客户端

在「软件专区 → 桌面软件 → 哔哩哔哩」的 **Windows 官方客户端** 卡片上点击 **检查更新**。当前版本取自主程序，清理安装包缓存后仍可检查。检查只查询官方版本，不会下载安装包。

发现新版时，先退出客户端，再点击 **升级至…**。LinDeck 会校验或下载官方安装包，在原 Proton 容器中打开安装向导。请选择原安装目录，完成后点击 **重新检测版本**。若版本未变，请确认向导已完成，并在「设置与排障」中检查主程序路径。升级不涉及网页独立窗口。

如果桌面模式出现两排窗口按钮，或任务栏遮住弹幕发送框，打开 **设置与排障 → Windows 官方客户端 → 窗口与缩放**，点击 **应用掌机推荐**。从系统托盘完全退出哔哩哔哩，再通过 LinDeck 或它创建的桌面快捷方式启动。

- 掌机推荐会隐藏系统标题栏、保留客户端自己的窗口按钮，并让桌面按当前屏幕的可用区域最大化主窗口。两项可分别开关。
- 推荐缩放为 **90%**，也可选 **80%**、**100%** 或 **跟随系统**。**恢复默认** 会取消两项窗口调整和强制缩放，保留其他设置。已有用户升级后默认保持原样。
- 窗口调整需要 X11 或 XWayland、Python 3 和 libX11。若无法识别主窗口，LinDeck 会跳过调整并照常启动客户端。设置不影响 KDE 全局配置、网页独立窗口和其他程序。

### 游戏专区 & 双通道网络诊断
- **合规游戏专区（首期：《原神》国服官服首选）**：针对全新 SteamOS 未装浏览器导致跳转 Discover 的痛点，内置**免浏览器官方 CDN 直连下载器**（逐跳校验 HTTPS-443 白名单、断点续传、PE 文件头校验），自动检测 140 GB 空间并预警 `compatdata` 误删陷阱；无损读写二进制 `shortcuts.vdf` 与 `config.vdf`（写入前自动 `.lindeck.bak` 备份），一键绑定原生 Proton / GE-Proton、TF 卡挂载权限与 Steam Input 手柄模式，支持安装器到游戏本体两阶段无损切换目标，同时涵盖《云·原神》与通用 Windows `.exe` 一键导入。
- **双通道隔离网络诊断**：国内直连（`--noproxy '*'` 仅查国内白名单）与海外/代理出口严格隔离探测，绝不跨区回退；提供免 root 连续 Ping SVG 抖动图、逐跳 TTL 路由追踪、4 流零写盘 HTTPS 测速、`nmcli` 网卡/DNS 与 `ss` 监听端口视图。

---

## 03 · Steam Deck 极速上手

### 方式一：Konsole 终端一键下载运行（推荐）

**国内直连首选（GitCode 高速源）**

```bash
mkdir -p ~/Applications && cd ~/Applications
curl -fL -o LinDeck.AppImage "https://gitcode.com/alltogether/lindeck/releases/download/v0.9.36/LinDeck-0.9.36-x86_64.AppImage"
chmod +x LinDeck.AppImage
./LinDeck.AppImage
```

**国际源（GitHub Releases）**

```bash
mkdir -p ~/Applications && cd ~/Applications
curl -fL -o LinDeck.AppImage "https://github.com/Hukerr/lindeck/releases/download/v0.9.36/LinDeck-0.9.36-x86_64.AppImage"
chmod +x LinDeck.AppImage
./LinDeck.AppImage
```

### 方式二：图形化直接下载（零命令行）
1. 在 Steam Deck 桌面模式打开 [GitCode 最新版](https://gitcode.com/alltogether/lindeck/releases/latest) 或 [GitHub Releases](https://github.com/Hukerr/lindeck/releases/latest)，下载对应版本的 `LinDeck-版本号-x86_64.AppImage`。
2. 在 Dolphin 文件管理器右键文件 → **属性 (Properties)** → **权限 (Permissions)** → 勾选 **可执行 (Is executable)**，双击启动。

> 首次启动后，在 **偏好设置** 点击 **「创建桌面与开始菜单图标」** 即可从桌面启动。后续点击左下角 **「检查更新」**，LinDeck 会检查 GitCode 与 GitHub 的发行版本，校验 SHA-256 和 ELF 文件头后原子替换 AppImage 并重启。

公开版本信息在本机缓存 2 分钟。遇到 `429` 时，LinDeck 会暂停查询受限的接口，按服务器的 `Retry-After` 等待（最长 24 小时），未指定时等待 15 分钟。等待期间仍可检查另一个源。

默认 GitCode 仓库查询限流时，LinDeck 会用 GitHub 确认版本和 SHA-256，优先下载同版本的 GitCode 直链。若镜像尚未同步、下载失败或校验不符，会从 GitHub 重新下载并用同一份 SHA-256 校验。选择「优先 GitHub 国际」或使用自定义仓库时，LinDeck 不会推测国内直链。

---

## 04 · 架构与安全模型

![LinDeck Architecture & Two-Tier Security Boundary](docs/assets/architecture.png)

LinDeck 在架构层面强制执行以下可验证的工程不变量（均由 CI 自动门禁把关）：

- **纯 Rust 核心严格解耦**：`src-tauri/src/core/` 严禁引入任何 `tauri::` 运行时依赖，所有 `/proc`、`/sys`、VDF、归档、汉化词法、模组冲突与安全校验逻辑均可在无头 Linux 与 Windows 下通过 `cargo test --lib` 独立回归（当前 **111 项** 核心单测）。
- **宿主机命令环境隔离（`core::host_cmd`）**：项目唯一 `Command::new` 出口，调用 `curl` / `nmcli` / `pkexec` / `systemctl` / `dolphin` 等宿主机工具前自动剥离 AppImage 注入的 `LD_LIBRARY_PATH` / `LD_PRELOAD` / `QT_PLUGIN_PATH` / `OPENSSL_CONF` 等变量，彻底杜绝 Ubuntu 22.04 打包库污染 Arch 系 SteamOS 二进制。
- **两级提权与伴侣降权隔离**：
  - Tier-1 插件免密（可选）仅暴露固定受限子命令，且拒绝覆盖 `PluginLoader` 本体；
  - Tier-2 Decky Loader 恢复脚本永不写入 Polkit 规则，必须在 root 提权侧二次复验 `ELF64 x86_64` 与 SHA-256；
  - 游戏模式伴侣插件 `LinDeck 助手` 中的 `mod_worker.py` 强制降权至普通用户 UID/GID（硬性拒绝以 `UID 0` 执行），确保桌面端与游戏模式共享模组目录永不产生 `root:root` 权限锁死。
- **全量校验自更新**：仅信任 HTTPS-443 官方域名白名单并执行逐跳重定向域名校验，采用 `subtle` 常量时间比对来自 `SHA256SUMS.txt` 或 GitHub 官方发布信息的 SHA-256，校验通过后原子替换 `$APPIMAGE` 并自动保活桌面快捷方式。

---

## 05 · 从源码构建与验证

项目在 **Ubuntu 22.04（glibc 2.35）** 环境下通过 GitHub Actions 自动构建兼容 SteamOS 3.5+ 与主流发行版的单文件 `x86_64.AppImage`，并双端同步至 GitHub 与 GitCode。

```bash
# 1. 前端类型检查与构建（Svelte 5 + TypeScript + Tailwind CSS v4）
pnpm install
pnpm check
pnpm build

# 2. Rust 纯核心层单元测试（跨平台可运行）
cd src-tauri && cargo test --lib && cd ..

# 3. 自研游戏模式伴侣插件（LinDeck 助手）构建与校验
cd decky-companion && pnpm install && pnpm run build && python3 package_plugin.py --verify && cd ..

# 4. 分别准备原神跑图和视频跟跑插件 ZIP，供桌面应用内置安装
cd decky-genshin && pnpm install --frozen-lockfile && pnpm run build && python3 package_plugin.py --verify && cd ..
cd decky-genshin-video && pnpm install --frozen-lockfile && pnpm run build && python3 package_plugin.py --verify && cd ..

# 5. Linux 本地打包便携 AppImage（需 WebKitGTK / GTK3 开发依赖）
APPIMAGE_EXTRACT_AND_RUN=1 pnpm tauri build --bundles appimage
```

---

## 06 · 合规边界、仓库镜像与许可

- **严格合规原则**：LinDeck 仅集成开源合规项目与官方原版渠道。本项目**不提供、不内置、不引导**任何反作弊绕过补丁、破解启动器、代理/翻墙类插件，亦**不二次分发**任何付费专有二进制文件（如 `Lossless.dll` / `lsfg-vk.dll`）。
- **开源归属与变更追溯**：
  - 全部版本演进详见 [CHANGELOG.md](CHANGELOG.md)；
  - 镜像收录的所有第三方 Decky 开源插件均保留完整上游仓库、作者与开源协议清单（随 `plugins-catalog` Release 自动生成 `ATTRIBUTION.md` 与 `PLUGINS_SHA256SUMS.txt`）。
- **双端官方仓库**：
  - GitHub：`https://github.com/Hukerr/lindeck`
  - GitCode（国内镜像同步）：`https://gitcode.com/alltogether/lindeck`
- **开源协议**：基于 [MIT License](LICENSE) 发布。
