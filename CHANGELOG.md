# LinDeck 更新日志

本文件记录 **LinDeck**（面向 SteamOS 3.5+ / Steam Deck 桌面模式与通用 x86_64 桌面 Linux 的原生系统控制中心）自 `v0.1.0` 起的全部正式版本变更。

---

## [v0.9.22] - 2026-12-19

### 原神跑图助手 v0.7.1 修复地形加载失败

- 更新 LinDeck 后，请到「游戏专区 → 原神」点 **更新到 0.7.1**。首次使用可点「安装跑图助手」。安装会重启 Decky，保留收集记录和路线断点。
- 修复部分掌机首次打开圆图只看到锚点和文字的问题。插件会加载 Decky 自带的根证书，继续校验地图服务的 HTTPS 连接。地图版本接口暂时不可用时，仍可用缓存版本或随插件记录的地图版本加载地形。
- 详细地形缺图时，圆图会尝试其他缩放级别。遇到网络中断会自动重试三次，恢复联网后也可以点「重新加载地形」。重试会停留在当前步骤。
- 已在 Linux 模拟证书缺失和断网恢复，核对蒙德宝箱 3 的传送锚点和后续路线。首次加载未缓存区域仍需要联网，掌机游戏内效果待复测。

---

## [v0.9.21] - 2026-12-19

### 原神跑图助手 v0.7.0 新增朝前导航

- **安装或升级**。更新 LinDeck 后，在「游戏专区 → 原神」点「更新到 0.7.0」或「安装跑图助手」。确认后会重启 Decky，保留收集记录和路线断点。
- **选国家直接连跑**。首页选蒙德或璃月，按影月月攻略顺序出发。分段、其他地区、单项地图和最近断点收在「更多路线与断点」。升级会保留原路线，可一键切回攻略连跑。
- **看圆图转向**。将游戏小地图固定为北向上，点「按路线出发」。识别到位置和朝向后，青色箭头朝上，周围地形随角色转向。金色标记指向当前目标，卡片显示编号、转向和操作提示。打开侧栏时只显示一张导航图。
- **定位与缓存**。改进角色箭头识别和野外小地图匹配。只有青点时按北向上看图，丢失定位后暂停自动切点。首次加载地形需要联网，已缓存区域可以离线查看。视觉定位仍为实验功能，尚未在 Steam Deck 游戏内实测。

---

## [v0.9.20] - 2026-12-18

### 原神跑图助手 v0.6.0 支持蒙德、璃月分段跟跑

- **安装或升级**。更新 LinDeck 后，进入「游戏专区 → 原神」，点击「安装跑图助手」或「更新到 0.6.0」。确认后会重启 Decky，保留已有设置和收集记录。
- **按攻略出发**。在游戏模式按「…」，打开「原神跑图助手 → 收集地图」。蒙德 43 段、璃月 158 段，包含沉玉谷，共 2,175 个不同地图目标。可以连跑，也可以只选一段。浮窗提示传送、攀爬和解谜步骤，侧栏标出「你的影月月」原片分集和参考时间。
- **从上一步继续**。暂停后可从断点续跑。跳过已开过的箱子时，后面仍会用到的传送和穿门步骤会保留。自动切点只记为待核，手动确认后才计入收集。不同路线共享标记，可在「只看待核」里复查。
- **离线查看与定位**。另有 8 条区域一条龙和 24 张单项地图。文字路线可离线查看，视觉定位按需开启。已通过自动化测试，尚未在 Steam Deck 游戏内实测。遇到洞穴、高差或旧船位偏差，请按地标手动推进。

---

## [v0.9.19] - 2026-12-18

### Steam + X 中文键盘与游戏模式小插头修复

- **中文键盘仍提示加入预览通道**。在「软件专区 → 输入法与键盘 → 软键盘与游戏模式」点击「检查 Steam 软键盘」。如果 Fcitx5 兼容接口已关闭，旧连接记录仍让 IBus 无法启动，确认后可备份并移走失效记录，启动系统输入法服务，复检拼音和桌面输入法。无需切换 SteamOS 更新通道。
- **更新后插件入口消失**。在「游戏模式与插件 → 找回小插头」检查新版 Steam 界面和 Decky 启动日志。国内、国际镜像已同步 Decky Loader 4.0.0 正式版。安装前核对版本和校验值，拦截旧镜像降级。已用 4.0.0 且入口正常的设备无需重装。
- **插件加载失败或持续报错**。按本次启动日志列出匹配的插件，确认后备份配置、临时停用并重启 Decky。还原时只撤销本次操作，保留原先停用的插件和其他设置。内置原神跑图助手仍为 v0.2.0。

---

## [v0.9.18] - 2026-12-18

### 跑图助手安装检查与 Steam 中文软键盘排障

- **跑图助手已安装却提示权限错误**。LinDeck 现在会在写入插件前检查 Decky 服务目录、主程序和启动配置。若已看到助手 v0.2.0，进入「游戏专区 → 原神」，按提示点「检查 Decky 修复方案」，无需反复安装助手。修复会在确认后重启 Decky，请按复检提示回到游戏模式确认插件已加载。
- **Steam + X 提示加入预览通道**。先保留稳定通道，在「桌面输入法 Fcitx5」或「软键盘与游戏模式」中点击「检查 Steam 软键盘」。检测会区分系统拼音组件缺失、IBus 未运行和 Fcitx5 兼容接口冲突。按结果选择本次启动 IBus 或分开使用两套输入接口。兼容接口调整可还原，修改后请保存工作，切回游戏模式再返回桌面复检。
- **保留桌面输入偏好**。保存 Fcitx5 配置时保留已有附加组件设置。在 KWin 接管输入法的 Wayland 桌面中，使用热重载，避免强制重启导致输入法断开。

---

## [v0.9.17] - 2026-12-18

### 原神跑图助手、Decky 入口修复和经典原生移植

- **原神跑图助手 v0.2.0**。更新 LinDeck 后，进入「游戏专区 → 原神」，点击「安装跑图助手」。已安装旧版的用户请选择「重新安装」。确认后会重启 Decky，保留已有进度。内置蒙德、璃月的 9 条路线，覆盖 46 个宝箱和神瞳。
- **视觉导航（实验）**。将游戏小地图固定为北向上，前往所选路线附近。按「…」打开 Decky 中的「原神跑图助手」，开启米游社底图和游戏内悬浮路线，再打开「视觉导航 · 本次游戏」。此功能默认关闭，只在本机从 Gamescope 画面裁取小地图估算位置和朝向，不保存或上传画面，不读取游戏内存或操控角色。指引为水平直线方向，识别不可靠时可继续手动跑图。
- **找回小插头**。如果系统更新后插件都不见了，打开「游戏模式与插件 → 找回小插头」。按本地检测结果处理服务、自启、端口冲突或 Steam 调试标记。重建服务或重装 Decky 前会备份现有配置，完成后请按提示完全重启 Steam。
- **经典原生移植**。新增 Ship of Harkinian 和 DevilutionX 的安装、中文资源、玩家自备素材导入、存档备份与 Steam 入库。遇到重名素材或无法确认归属的快捷方式会停止操作。导入目录需支持硬链接，建议使用 ext4。

---

## [v0.9.16] - 2026-12-18

### Epic 游戏库封面加载提速，新增 Steam Deck 兼容性说明

- **封面逐张显示**。打开 Epic 专区时优先显示本地缓存，缺少的封面按当前页顺序并行加载。中文名、兼容性和备用图片分别在后台获取，一款游戏加载慢时也能继续浏览其他游戏。
- **再次打开更快**。近期浏览过的封面可以从内存直接显示。新下载的卡片优先使用小尺寸横图，Steam 游戏模式仍使用独立的高清封面。翻页或切换搜索结果后，旧页面会停止排队下载。
- **每张卡片都有 Steam Deck 兼容性说明**。点开评级即可查看对应 Steam 游戏名、查询日期和游玩提示。评级仅供参考，Epic 版的启动器和反作弊组件可能影响实际运行。没有可靠匹配或尚未评级的游戏会单独标明。
- **支持离线查看**。已有评级保存在本地，断网时仍可查看。点击「刷新资料」可以重新获取当前页的封面、评级和中文名。

---

## [v0.9.15] - 2026-12-17

### Epic 游戏库与全能输入助手深度打磨：Steam 封面与隔离启动加固 · Plasma 6 Wayland / X11 Fcitx5+Rime 与手机远程键盘全面升级

针对 Steam Deck 实机高频使用场景，对 **「Epic 游戏库」** 与 **「输入法与键盘」** 两大模块进行了多轮内核审计、Linux/SteamOS 兼容性加固与 `1280×800` 掌机体验精修：

- **Epic 游戏库：Steam 封面同步、启动隔离、掌机登录与中文译名全面加固**：
  - **Steam 游戏模式封面与快捷方式保真度提升**：强制请求 JPEG/PNG 并规范 2:3 竖版封面尺寸，同步 Steam Grid 时自动忽略并清理旧版 `.webp` 缓存，补全 Steam CDN（竖图 / 横图 / 英雄图 / Logo）多级回退与多线程预抓取；批量入库改为合并单次原子写入 `shortcuts.vdf`（完整保留 `.lindeck.bak` 备份）并序列化中文译名缓存写入，消除并发覆盖竞态。
  - **包装脚本环境隔离与健康巡检**：新版 `launch-epic-game.sh` 启动 Legendary/Python 时主动清除 Steam `LD_LIBRARY_PATH` / `LD_PRELOAD` 污染并固定 UTF-8 编码，联网换票增加 12 秒超时后自动回退 `--offline` 离线启动，拦截可能破坏 Proton 的环境变量覆盖并落盘脱敏启动日志；健康检查自动识别旧版脚本并提供一键「修复 Steam 快捷方式」。
  - **掌机登录体验与安全加固**：内置自动登录窗口适配掌机 `860×660` 视口并兼容 `epicgames.com` / `www.epicgames.com` 回调，自动处理空授权码与报错重试；认证过程加互斥锁并在失败时自动回滚原有 `user.json`；备用登录区新增纯离线原生矢量二维码方便手机扫码授权。
  - **安装、云存档与卸载防呆**：支持按是否勾选 DLC 实时重算安装体积，拦阻向未挂载 `/run/media/*` 路径盲写；云存档同步严格绑定目标游戏真实 Steam `compatdata/<appid>/pfx` 前缀并汇总同步结果，防止误落 `~/.wine`；卸载任务加并发互斥保护。
  - **主流中文译名去重与 1280×800 交互精修**：去重校对 **845 条**核心中文译名词典（支持多轮版本后缀剥离与 Steam 英文原名严格核验防误匹配，失败记录 24 小时冷却并支持「刷封面」强制重查）；升级为 1280×800 友好 3 列布局，新增按体积降序排列、单游戏 Proton 切换抽屉与一键清理筛选。

- **输入法与键盘：SteamOS Plasma 6 Wayland/X11 Fcitx5+Rime 实机兼容与手机远程键盘升级**：
  - **SteamOS Plasma 6 Wayland / X11 与 Flatpak 作用域修复**：Wayland 下精准绑定 `kwinrc [Wayland] InputMethod[$e]`、触发 `KWin.reconfigure` 并清理冲突自启项，防止 KWin 虚拟输入法套接字竞争；同步写入 `environment.d/90-lindeck-fcitx5.conf` 覆盖 `systemd --user` 与 Flatpak 应用；修复安装中 `--user` 回退时 Fcitx5 本体与 Rime 插件跨作用域分裂的问题。
  - **Rime 雾凇拼音真实自动部署、左 Shift 切换与候选框定位修复**：改为调用上游真实 D-Bus `org.fcitx.Fcitx.Controller1.SetConfig` 触发 Rime 词库部署（附 `busctl` 回退与页面「重新部署词库」按钮），动态解析繁简转换开关索引；生成 `conf/rime.conf` 真实上游配置项（`PreeditMode` / `InputState=No` / `PreeditCursorPositionAtBeginning=True`）消除候选框跳动；禁用全局 Shift 时显式写入空 `AltTriggerKeys=` 杜绝与 Rime 左 Shift 双重触发，并将向前切换快捷键调整为 `Ctrl+Alt+Space` 消除与 Konsole `Ctrl+Shift+V` 的冲突。
  - **Chromium / Electron / Flatpak Wayland 输入法一键适配与下载安全加固**：新增可逆的 Chromium/Electron/Flatpak Wayland IME 启动参数配置及常见应用排查指南；雾凇词库下载改为逐跳校验 HTTPS 443 白名单域名（支持 GitCode 直连），解压脚本增加实时解压字节上限与符号链接拦截。
  - **手机扫码远程键盘安全性与移动端手感全面升级**：补全 Wayland `ydotool` 按键映射与 `ydotoold` 探测，为 `wl-copy`/`xclip`/`xsel` 加超时保护；服务端强制校验内网来源、请求体上限与 `X-LinDeck-Token` 请求头（加载后自动剥离地址栏令牌），实时刷新局域网网卡并过滤虚拟网卡，支持一键轮换令牌、清空历史与从 Deck 主动推送剪贴板；移动端网页修复 iOS Safari 明文 HTTP 复制、新增 Shift 切换、Konsole `Ctrl+Shift+C/V`、回车发送与本地可编辑常用短语；桌面端已装 Fcitx5 时自动折叠安装区，使核心调优与实时打字测试框直接呈现在首屏，并完善 CoreKeyboard 安装/启动/卸载与还原弹窗交互。

---

## [v0.9.14] - 2026-12-17

### 全站排版与视觉易读性深度重构（专为 Steam Deck 7 寸 1280×800 精调）

针对 Steam Deck 7 寸掌机屏幕与桌面模式阅读痛点，历经三轮 `1280×800` 实机视口全页面视觉审计与像素级迭代，全面重建 LinDeck 排版体系、对比度层级与页面信息架构：

- **全局字号阶梯重构与三档掌机阅读字号**：
  - 彻底清空全应用 **1,341 处** 9–11px 不可读微小硬编码字号，升级为基于 `rem` 的中文 CJK 黄金排版阶梯（页标题 23px、分区标题 17px、正文 14.5px / 1.62 行高、最小标签底线 13px）。
  - 侧边栏左下角与「偏好设置」新增**「全局阅读字号」即时切换**（`标准清晰 14.8px` / `掌机舒适 16px（默认推荐）` / `超大护眼 17.5px`），即时缩放不乱版、本地持久化记忆。
  - 全面校准暗色 OLED（Dusk / Titanium / Warm）与浅色模式四级文字对比度（全档达到 WCAG AA+/AAA 标准）与三层玻璃纵深分离，告别灰底灰字与多层套娃边框。
- **侧边栏分组导航与切页体验升级**：
  - 侧边栏重构为「系统与设备 / 游戏与生态 / 维护与设置」三大清晰分组，移除冗杂小字副标与低对比边框，新增左侧高亮指示条与切页自动置顶滚动。
  - 新增结构化更新日志渲染组件，设置页与更新弹窗内的更新日志完整呈现标题、圆点列表与行内代码标签（告别原始 Markdown 源码显示）。
- **全 10 大页面首屏减噪与像素级排版重构**：
  - **系统总览**：修复 `1280px` 视口下 4 张遥测卡片折行成 2×2 的断点缺陷，整页（遥测 + 运维开关 + 存储卷 + 4 张快捷启动卡片）在 `1280×800` 下零滚动条完整呈现。
  - **游戏专区 · 原神与 Epic 游戏库**：压缩 Epic 顶部冗余工具栏近一半高度，合并为紧凑两行（高对比选中盘符 + 统一单行卡片元信息 + 优雅空封面图标），首屏直接完整展示游戏库卡片；《原神》单行化顶部切换与底部主按钮，修复阶段一步骤截断与「兼容层与运行时」折字，整个装前体检一屏到底。
  - **软件专区与输入法助手**：消除头部药丸标签堆砌与重复启动按钮，折叠只读生态规划；「输入法与键盘」升级为「手机扫码打字 / 桌面输入法 Fcitx5 / 游戏模式键盘」三分区零滚动视图，修复二维码顶部按钮错位与下拉框折行高度不齐。
  - **游戏模式插件商店 · 存储与 Steam · 模组 · 网络 · 文件 · 审计**：插件卡片精简为清晰点分元信息 + 至多 2 枚状态标签，搜索栏并入筛选行；存储页去除重复清理卡片并按回收空间大小校准按钮视觉主次，两项孤立前缀直出首屏；同步精修模组管理、双通道网络诊断、文件管理侧栏宽度与单行审计筛选条。

---

## [v0.9.13] - 2026-12-17

### 新增「全能输入助手」· Epic 主流中文译名与封面全修复 · 原神启动器 HYP.exe 2-0 报错根治

围绕 Steam Deck 掌机高频实机痛点，一次性交付三大核心能力与修复：

- **软件专区新增「输入法与键盘」全能输入助手**：
  - **手机扫码远程中文键盘 & 双向剪贴板**：纯局域网离线二维码直连（默认关闭、256-bit 一次性令牌、零外链 CDN），手机扫一下即可直接用手机搜狗 / 讯飞 / 微信输入法及**语音听写**实时上屏到 Steam Deck；内置回车、退格、方向键、`Ctrl+A/C/V/Z` 与 Konsole 终端粘贴模式（X11 下利用内置 `libX11`/`libXtst` 免装工具自动模拟按键，剪贴板优先走 KDE Klipper D-Bus 兼容 X11/Wayland），并支持一键把 Steam Deck 复制的内容拷回手机。
  - **桌面模式一键替换 Fcitx5 + 雾凇拼音（Flatpak 沙盒）**：免密码安装 `org.fcitx.Fcitx5` + `Rime` 雾凇拼音（配套 GitCode `ime-assets` 国内直连镜像）或 `ChineseAddons` 中文拼音，不改 SteamOS 只读分区、系统更新不丢失；自动按 X11 / Plasma 6 Wayland 写入环境变量、开机自启与 KWin 绑定，默认配置**左 Shift 秒切中英文**与掌机适配候选框字号，并支持一键安装/唤起 `CoreKeyboard` 桌面悬浮软键盘与一键无痕还原。
  - **游戏模式虚拟键盘联动与实操优化**：自动检测并一键联动内置 Decky 插件 `Better Keyboard`，附带掌机防遮挡（`Menu ☰` 秒挪上下位置）与两键位快切中英指南。
- **Epic 游戏库：封面全链路修复 + 权威主流中文译名**：
  - **修复封面全部不显示问题**：兼容含空格的 Epic CDN 图片链接（自动百分号编码）、补全 `OfferImage_Portrait`/`CodeRedemption_340x440` 等全类型 `keyImages` 识别并支持从 Legendary 本地 `metadata/*.json` 自动补齐旧缓存；改用代理友好、浏览器 UA、6 线程并发单次拉取引擎（带原图/横图/Steam CDN 多级回退）与前端「刷新本页封面」重试入口，同时同步修复 Steam 游戏模式 Grid 封面写入。
  - **权威主流中文译名（绝不瞎翻译）**：内置 420+ 人工校对的主流 Epic/Steam 中文译名词典（支持导演剪辑版/终极版/年度版等版本后缀精准拼接），自动写入 Legendary `locale = zh-CN` 配置，对未收录游戏通过 Wikidata 视频游戏实体与 Steam 国区官方 API（带续作编号校验）在线查词并本地缓存；支持中英文双语搜索，加入 Steam 游戏库时直接以中文名展示，并附带 `PlayTime` 非 Steam 游戏时长统计说明。
- **《原神》大版本更新中心：根治米哈游启动器 `HYP.EXE`「2-0 找不到文件」报错**：
  - 修复跨 `compatdata` 前缀拉起 `launcher.exe` 导致虚拟 C 盘找不到 `C:\Program Files\miHoYo Launcher\1.20.1.392\HYP.EXE` 的核心缺陷：自动优先选用当前快捷方式同前缀启动器，或自动切换至启动器真实所属 `compatdata` 前缀运行。
  - 自动注入中文 UTF-8 环境（`LANG`/`LC_CTYPE` 启用 Wine CP936 编码，防止含中文路径乱码）与 microSD `STEAM_COMPAT_MOUNTS`；当 `config.ini` 或 Wine 注册表指向过期版本目录时自动直连磁盘上真实存在的最新版本 `HYP.exe`；若目录内确已缺失 `HYP.exe`，提前给出中文诊断并在卡片内提供「一键覆盖修复启动器（不删 120 GB 本体）」入口。

---

## [v0.9.12] - 2026-12-17

### Epic 游戏库登录体验重做：Steam Deck 一键自动登录（免复制粘贴）与认证诊断修复

针对 Steam Deck 实机反馈，彻底重构「Epic 游戏库」登录链路，消除掌机上手动复制/粘贴 `authorizationCode` 的操作障碍，并修复 Legendary 静默退出码 `0` 掩盖真实登录失败原因的问题：

- **Steam Deck 零复制粘贴「一键自动登录 Epic 账号」**：
  - 内置独立安全登录窗口新增页面完成钩子（`on_page_load`）与本地回调拦截（`on_navigation`）：用户在弹窗内完成 Epic 官方登录跳转至 `/id/api/redirect` 的瞬间，系统自动提取新鲜 `authorizationCode`、安全关闭登录窗口并立刻完成认证与游戏库拉取，全程无需手动框选、复制或粘贴，亦彻底消除因耗时手动复制导致 Epic 授权码过期的问题。
  - 新增「切换其他账号」入口（先安全登出 WebView 旧会话再登录新 Epic 账号），原外部浏览器 / 手机手动粘贴方式收纳为可折叠备用选项。
- **修复 Legendary `auth --code` 失败返回退出码 0 掩盖报错及无昵称账号兼容**：
  - 上游 `legendary auth --code` 在授权码过期/网络异常时仍以状态码 `0` 退出且不写入 `user.json`。现每次登录前先清理过期 `user.json` 并附带 `--disable-webview`，未生成有效会话时自动解析脱敏后的真实错误日志，精准区分「授权码过期/已用」「需完成 Epic 网页条款或安全验证」「无法连接 Epic 认证服务器（需代理/加速器）」等病因并展示清晰中文提示。
  - 兼容未设置 `displayName`（仅含 `account_id` / `access_token`）的 Epic 账号会话文件；登录成功后若首次拉取游戏库偶发网络超时不再回滚已成功的登录状态。

---

## [v0.9.11] - 2026-12-17

### 新增「Epic Games 游戏库」板块：桌面端登录、下载安装并一键入库 Steam 游戏模式直启

在「游戏专区」新增独立大类标签页 **「Epic 游戏库」**，复用 LinDeck 既有的 Steam VDF、Proton、存储卷探测与安全下载底座，集成开源 GPL-3.0 `Heroic-Games-Launcher/legendary` 独立引擎，打通桌面端登录 Epic 账号 → 获取全量游戏库 → 下载至内置 SSD / microSD 卡 → 自动写入 Steam 快捷方式、Proton 兼容层与全套封面图 → 游戏模式直接打开游玩的完整闭环：

- **托管开源 Epic 核心引擎（Legendary）与双源镜像流水线**：
  - 支持从 **GitCode 国内镜像**（GitHub 镜像与官方 `Heroic-Games-Launcher/legendary` 自动兜底）一键下载独立单文件 `legendary_linux_x86_64`，强制校验 ELF64 x86_64 文件头与常量时间 SHA-256，部署于 `<data_dir>/runtimes/epic/`（零 `/usr` 写入、免疫 SteamOS 更新），并提供一键权限与启动脚本修复。
  - 新增 `scripts/sync_epic_runtime.py`、配套单元测试与 `.github/workflows/sync-epic-runtime.yml` 定时镜像工作流。

- **桌面端多方式安全登录与 Heroic 会话一键复用**：
  - 新增 **应用内安全登录窗口**（独立零 IPC 权限 WebView，即使全新 SteamOS 未安装桌面浏览器也能完成 Epic 官方登录），同步支持系统浏览器打开（防 Discover 陷阱）与复制登录链接。
  - 智能解析粘贴内容，直接粘贴整段 JSON、回调 URL 或纯 `authorizationCode` 均可自动提取；凭证严格存放于 `0700` / `0600` 本地私有目录，绝不写入 SQLite 或操作审计日志。
  - 自动探测本机已有的 **Heroic Games Launcher（原生 / Flatpak）或 Legendary** 登录配置，支持一键复用免重登并合并已装游戏路径。

- **Epic 全库浏览、本地封面缓存、断点续传下载与维护**：
  - 拉取账号下全部正版 Windows Epic 游戏（自动过滤 DLC 与 UE 资产），支持本地缓存秒开、关键词搜索、状态筛选（全部 / 已下载 / 已在 Steam / 可更新 / 未安装）与分页懒加载本地封面图（严格遵循现有 CSP，不放宽外部图片域名）。
  - 下载前自动探测所需下载体积、安装占用与目标盘剩余空间；支持内置 SSD、microSD（TF 卡）与自定义目录安装，实时展示进度百分比、速率、已下载/已写入体积与剩余时间，支持随时暂停与断点续传；同时支持一键更新、文件校验修复、关联 Steam Proton 前缀同步 Epic 云存档及安全卸载。

- **Steam 游戏库深度集成、封面图自动写入与游戏模式直启**：
  - 在 `core/steam_vdf.rs` 新增通用的 `userdata/<uid>/config/grid/` 封面原子写入与清理引擎，同步 Epic 游戏至 Steam 时自动写入竖版封面（`<appid>p`）、横版封面（`<appid>`）、英雄背景（`<appid>_hero`）、Logo（`<appid>_logo`）与快捷方式图标。
  - 将游戏真实 `.exe` 写入 `shortcuts.vdf` 并自动绑定最优 Proton（优先 `Proton Experimental` / `GE-Proton` / `Proton 10`），外置 TF 卡游戏自动注入安全 `STEAM_COMPAT_MOUNTS`；通过 `launch-epic-game.sh "<app_name>" -- %command%` 包装脚本在游戏模式启动时自动刷新单次 Epic 换票凭据（断网自动回退 `--offline` 离线模式），原生兼容 Steam Input 手柄、性能浮层与 Steam 属性内自由切换 Proton；支持下载完成自动入库与一键批量同步全部已装游戏。

- **全链路质量验证**：纯核心架构门禁通过、Rust 全量核心单测 **257/257** 通过（0 警告）、`svelte-check` 0 错误 0 警告、`vite build` 与全量 Python 镜像脚本单测通过。

---

## [v0.9.10] - 2026-12-15

### 《血源诅咒》原生专版稳定性深度审计修复（P1 / P2 / P3 全量加固）

本版本针对 `LinDeck v0.9.9` 上线的「《血源诅咒》原生 Linux 掌机优化版」进行了全链路代码审计与故障路径加固，集中修复定时构建降级、升级前备份错误吞没、回滚版本覆写、存档新旧文件混合、跨区导档错位、路径优先级差异、备份恢复上限不一致及日志诊断误报等 **11 项稳定性与体验问题**：

- **P1 关键稳定性与防降级修复**：
  - **云端定时任务防自动降级与独立签名续签（`sync-bloodborne-runtime.yml` + `sync_bloodborne_runtime.py`）**：
    - 新增自然版本号比较（`compare_build_versions`）与 `check-plan` 决策子命令：定时任务先拉取并 **强制执行 Ed25519 验签** 历史清单；当线上已发布版本高于仓库固定目标版本（如线上 `0.70-linux.12-lindeck.2` / `0.70-linux.13-lindeck.1`）时自动跳过构建，彻底杜绝自动回退并签发更高 `release_sequence` 诱导客户端降级。
    - 将 **清单签名续签** 与 **运行器重建升级** 分离：新增 `renew-manifest` 与 `--manifest-only` 发布模式，在清单临期时仅保留线上原版运行器与分片、单独续签元数据有效期与序号，且在隔离 `sign` 任务内新增防降级硬门禁（仅手动 `workflow_dispatch` 显式勾选 `allow_downgrade=true` 才允许受控降级）。
  - **升级前存档备份不再吞掉真实错误（`core/bloodborne.rs`）**：
    - 彻底移除 `commit_verified_bloodborne_runtime_with_roots` 中吞掉异常的 `Err(_) => {}`，新增显式 `PreUpgradeSaveBackupOutcome`（`Created` / `NoSavesPresent`）。仅当默认内置 SSD 路径确实尚未产生存档时跳过快照；若自定义/外置 `user_dir` 未挂载、磁盘空间不足、发生 I/O 或权限错误、ZIP/CRC32 校验失败或触发安全拦截，均立即中止升级并向用户回报具体中文原因。
  - **重复安装 / 修复损坏版本时完整保护上一健康回滚版 + 全量事务回滚**：
    - 替换运行器前先强制重算当前本体 SHA-256 与健康态：相同版本且校验健康时直接提示已安装、跳过重复下载且不触碰 `.previous`；当前版本损坏（无论同版修复或跨版升级）均原地替换当前文件、绝不用损坏副本覆盖健康的上一回滚版本；将 AppImage、`.previous`、`runtime-meta.json`、`previous-meta.json` 与 `launch-bloodborne.sh` 纳入统一事务切换，任一步骤失败自动按逆序完整恢复原运行器与元数据。
  - **存档恢复升级为目标同盘 `SPRJ0005` 目录级事务替换**：
    - 解压与树组装暂存目录改为创建于目标 `user_dir` 同文件系统下（避免跨分区 `EXDEV`），对每个存档 ID 的 `SPRJ0005`（及完整快照中的 `trophies` 与可选 `bbport.ini`）先完整暂存并校验、再将旧目录改名留存并原子切换新目录，彻底消除旧备份恢复后残留多余 `userdata*` 角色槽位导致的新旧时间点混合问题；恢复中途任何异常均自动回滚全部已切换目录。

- **P2 兼容性、容量一致性与归属安全加固**：
  - **上游兼容 ZIP 跨地区导档确认与多 ID 选择（新增 `inspect_bloodborne_backup_zip` IPC）**：
    - 恢复前先预检 ZIP 结构与源存档 ID，并在前端确认区直观展示：LinDeck 完整快照继续保留原始地区 ID；外部上游兼容包（`<存档ID>_SPRJ0005/` 或 `SPRJ0005/`）默认匹配当前游戏的有效存档 ID（`INSTALL_DIR_SAVEDATA` → `TITLE_ID`），跨地区导入时明确展示源/目标 ID 并要求用户确认（可选导入到当前游戏或保留原目录），含多个地区 ID 时要求先选定单一版本。
  - **严格对齐上游 `bbport_launcher.py` 存档路径解析优先级**：
    - 调整为与上游启动器实际 `game_environment()` 完全一致的覆盖顺序：`settings.json["extra_env"]` 中的 `BB_USER_DIR`（支持空白分隔 `KEY=VAL` 且后者覆盖前者）→ `settings.json["user_dir"]` → 进程环境变量 `BB_USER_DIR` → 内置 SSD 默认目录；多处覆盖并存时在界面展示不含任何敏感字段的中文提醒，并在 `extra_env` 覆盖 `BB_USER_DIR` 时阻止盲目迁移回 SSD（全程绝不读取或泄露 `extra_env` 中其余凭据/变量）。
  - **统一备份写入与恢复的 ZIP 安全上限并增加写后可恢复性校验**：
    - 在 `core/save_archive.rs` 新增 `write_stored_zip_archive_with_policy`，与血源恢复共用同一套 `BB_ZIP_SECURITY_POLICY`（2,000 条目、单文件 64 MiB、总计 512 MiB，含元数据条目计数），写出 `.tmp` 后立刻回读中央目录与血源路径白名单校验通过才发布最终 ZIP，确保「凡能生成的快照必可恢复」。
  - **收紧 Steam 快捷方式归属识别**：
    - 移除「仅凭 `LinDeck` + `Bloodborne` 标签即认领托管入口」的宽松判断，同步与删除均强制核验快捷方式实际可执行路径严格指向 LinDeck 托管的 `launch-bloodborne.sh` 并绑定当前 Steam 账号与已记录 AppID，杜绝误改或误删用户自建快捷方式。

- **P3 界面展示、日志诊断与并发保护修正**：
  - **动态展示签名清单真实运行器体积**：新增 `latest_remote_size_bytes` 字段，移除界面中写死的「约 146 MB」，按已验签清单实时显示精确体积（当前 `0.70-linux.12-lindeck.1` 为 `187,285,504` 字节 / `178.6 MB`）。
  - **消除日志诊断误报并优先读取 `.log` 文件**：修复 `contains("lance")` 误匹配 `balanced`、普通日志提及 `.prx` / `.dcx` / `01.00` 即误报损坏的问题，改为按行结合具体错误特征精准匹配；读取最近日志时严格优先选取最新 `.log` 文件并跳过上游 `run.sh` 同目录生成的 `.frames.csv` / `.readbacks.csv` 性能统计文件。
  - **防止上游启动器并发覆盖配置并修复刷新后输入框残留旧值**：保存游戏/DLC 路径、应用或还原 Steam Deck 预设前强制检测 `bb-probe` 与 `bbport_launcher.py` 已退出（前端按钮同步置灰防误点）；目录输入框新增未保存修改追踪，无未保存草稿时刷新自动同步最新外部路径，有草稿时提供一键「同步最新路径」。

- **全链路回归测试**：新增 Rust 单元与故障注入回归测试覆盖磁盘空间不足、未挂载自定义存档目录、同版重装/损坏修复保留回滚版、运行器事务切换失败回滚、目录级存档恢复去残留与中断回滚、跨区与多 ID 导档、`extra_env` 优先级脱敏、标签隔离快捷方式、日志防误报及启动器并发保护（Rust 单测 **249/249**、Python 供应链与镜像单测 **60/60**、`svelte-check` 0 错误 0 警告）。

---

## [v0.9.9] - 2026-12-15

### 新增「《血源诅咒》Steam Deck 原生专版（实验性 · 无 DLSS）」与 Ed25519 签名供应链基础设施

在「游戏专区 → 非 Steam 游戏」中与《原神》并列新增 **《血源诅咒》原生 Linux 掌机优化版（基于 `ayozetr/bloodborne_linux`）** 独立工作台，围绕国内直连、开源合规、存档防泄露、版本离线回滚与 Steam Deck OLED 16:10 掌机体验完成了从云端构建供应链到本地核心引擎的全链路建设：

- **4 阶段特权隔离的无 DLSS 纯开源云端自构建与 Ed25519 签名镜像（`sync-bloodborne-runtime.yml`）**：
  - **严格合规自构建**：锁定上游 `ayozetr/bloodborne_linux@0.70-linux.12`（commit `d9778b8d`）及子模块，在独立 Arch Linux 容器中跳过并清除全部 NVIDIA DLSS 闭源二进制与桥接库，同步移除附带非商用限制的 Dommo Xbox/Switch 手柄素材（改用上游内置字母提示回退），保留 AMD MIT 协议 FSR 3.1 / FSR 4 与开源组件，并在 `AppImage` 入口内置 `RECOMPLAUNCHER=1` 由 LinDeck 统一托管更新；同步发布 GPLv3 第 5/6 条要求的完整对应源码包、修改补丁、`LICENSE`、`NOTICE`、`ATTRIBUTION.md` 与 `BUILD.md`。
  - **特权隔离与零降级 Ed25519 验签**：拆分 `build`（只读）→ `audit`（解包扫描拦截一切闭源/违禁文件并核验修改声明）→ `sign`（独立 `runtime-signing` 环境私钥签发 64 字节 Ed25519 签名）→ `publish`（双端同步 GitCode 与 GitHub 预发布标签 `bloodborne-runtime`，严格守护 `/releases/latest` 指向正式版，且远端至少保留 2 个历史版本分片防止续传断链）。
  - **客户端强制防篡改与防重放**：内置 32 字节 Ed25519 公钥（支持 `key_id` 轮换），对清单原始 UTF-8 字节执行 `verify_strict` 严格验签、拒绝 UTF-8 BOM 与无签名降级，配合单调递增 `release_sequence` 与 180 天有效期校验彻底拦截旧清单重放；采用单 `.part` 顺序追加 70 MiB 分片续传（切换镜像源自动清理异常分片缓存）+ 整包常量时间 SHA-256 与 ELF64 校验。

- **三阶段《血源诅咒》掌机部署与运行工作台（`core/bloodborne.rs` + `BloodborneSection.svelte`）**：
  - **阶段 ① · 本机环境、动态路径总览与离线回滚**：自动检测 Vulkan 1.3 显卡、可用内存（~6 GB 提醒线）、宿主机中文字体与内置 SSD / TF 卡挂载空间；顶部 4 格总览实时展示游戏目录、运行器、存档目录与 Steam 入口位置；升级运行器前自动校验游戏与上游启动器已退出、自动生成 `pre-upgrade` 存档快照并保留 `Bloodborne-bbport.previous.AppImage`，支持 **一键离线回滚上一可用版本**（不回退存档、不降低安全序号）与 **FUSE 免挂载兜底开关（`APPIMAGE_EXTRACT_AND_RUN=1`）**。
  - **阶段 ② · v1.09 解包目录体检、Steam Deck 均衡预设与原生游戏模式入口**：
    - 支持内置 SSD 与 TF 卡上的已解包游戏目录，纯 Rust 一次核验 `eboot.bin`、`sce_module/libc.prx`、`sce_module/libSceFios2.prx`、`sce_sys/param.sfo`（识别 `01.09` 版本、地区、老猎人版/本体+DLC，区分「已验证 1.09 基准版」与「支持的零售版」）及 `dvdroot_ps4/shader/`，对误选 `.pkg` 给出清晰中文引导。
    - 仅在用户主动设置或清空目录时以 `0600` 原子同步 `settings.json`（取消 DLC 时显式清空 `dlc_dir`），日常 Steam 快捷方式 **`血源诅咒 · LinDeck`** 仅传 `--play` 直启并强制剥离残留 Proton 映射，绝不覆盖用户通过上游自带 `Add to Steam` 创建的外部入口；「已托管快捷方式」同步识别为 **`原生 Linux`**。
    - 提供 **Steam Deck 均衡预设**（`output_res=auto` 16:10 自适应、`aspect_ratio=auto`、`FSR 3.1 Quality`、`40 FPS` 上限、关闭帧生成、全屏 + 简体中文），支持 **字段级差值预览**、**一键应用（绝不触碰联机凭据与其余配置）** 与 **一键恢复原配置**。
  - **阶段 ③ · 双入口启动、2 秒中文诊断与安全双格式存档备份**：
    - 提供「直接开始游戏（`--play`）」与「打开中文设置启动器（调画质/联机/Mod）」双入口及 `L3 + R3` 悬浮菜单提示，桌面启动持续观察 2 秒并自动将旧版 60 FPS 硬改补丁、损坏 `.dcx`、缺少 `.prx`、FUSE 挂载失败、权限不足与驱动异常翻译为中文病因诊断，同时支持一键读取并诊断最近一次运行日志。
    - **凭据零泄露的安全双格式存档备份**：动态解析真实 `user_dir`（位于 TF 卡等外置介质时醒目告警并提供 SHA-256 校验一键迁回内置 SSD）；提供 **「LinDeck 完整安全快照」**（存档 + 奖杯 + 可选 `bbport.ini`）与 **「上游兼容存档导出」**（`<存档ID>_SPRJ0005/userdata*`），**严格排除 `settings.json` 中的联机密码/账户/Token、`recompachievements`、日志与着色器缓存**；恢复同时兼容 LinDeck 快照与上游 `DEFLATED` 导出包（强制先检游戏与启动器已关闭并先生成 `pre-restore` 快照）。

- **底层公共核心模块抽取与跨模块安全加固**：
  - 最小安全抽离 `core/param_sfo.rs`（PSP/PS4 通用 PSF 解析）、`core/save_archive.rs`（`Stored` + 受限 `DEFLATED` 通用安全 ZIP 引擎，新增 Windows Reparse Point 与伪造 `host_os` 符号链接拦截）与 `core/runtime_download.rs`（Ed25519 签名清单与分片续传引擎），`core/archive.rs` 同步优化 ZIP 工具探测优先级为 `bsdtar → 7z → unzip` 并支持按策略上限无截断检视条目。

---

## [v0.9.8] - 2026-12-15

### 经典模拟器 · PSP（PPSSPP）稳定性全面加固、存档备份恢复与 TF 卡多游戏库

围绕 Steam Deck OLED 实机长期使用体验，完成 PSP（PPSSPP v2.0）专区全部 8 项稳定性与体验修复，并新增 **存档/即时存档一键备份恢复**、**`3× (1440×816)` 掌机均衡分辨率** 与 **MicroSD（TF 卡）/ 自定义多游戏库扫描及无损迁移**，同时收录「软件专区 · 哔哩哔哩」在 `v0.9.7` 之后的 4 项体验加固：

- **PSP 配置、快捷方式与运行时 8 项核心修复**：
  - **修复 UTF-8 BOM 配置解析与重复配置节**：PPSSPP v2.0 保存 `ppsspp.ini` / `controls.ini` 时会自动写入 UTF-8 BOM（`\u{FEFF}`），此前导致首个配置节检测失效与重复写入。现统一在读写解析链路剥离 BOM 并幂等合并历史重复配置节，同时完整保留用户原有设置与自动备份。
  - **修正 `VulkanDisableImplicitLayers` 配置节归位**：依据 PPSSPP v2.0 上游 `Core/Config.cpp`，将 `VulkanDisableImplicitLayers = False` 移回 `[General]` 并自动清理旧版误写在 `[Graphics]` 中的同名条目。
  - **严格隔离 Steam 快捷方式归属（防误接管、防误删）**：精确区分「LinDeck 受管 PSP 入口」「用户自行添加的外部 PPSSPP」「其他工具创建的入口」，同步时不再覆盖用户自建 PPSSPP（改为展示提示并由用户手动确认接管），移除接口严格核验归属，杜绝传入无关 AppID 误删其他快捷方式。
  - **新增 `3× (1440×816)` 掌机均衡档与独立分辨率切换**：快捷切换 `1× / 2× / 3× / 4×` 内部分辨率改走独立后端接口 `set_psp_internal_resolution`，只修改 `[Graphics] InternalResolution` 绝不覆写语言、全屏、垂直同步、跳帧或当前游戏目录；完整重置画质/手柄仍保留给「一键写入黄金预设」。
  - **细化模拟器本体健康态体检与一键修复**：启动状态不再只判断文件是否存在，而是按元数据缓存 + ELF64 x86_64 魔数 + SHA-256 + 所有者可执行位（`u+x`）+ 启动脚本完整度细分为「未安装 / 就绪 / 本体损坏 / 缺少执行权限 / 启动脚本缺失 / 可升级」，并提供一键修复权限与重建 `launch-ppsspp.sh` 入口。
  - **桌面启动 2 秒异常捕获与中文病因诊断**：桌面模式拉起 `launch-ppsspp.sh` 后持续观察 2 秒并捕获 `stderr`，第一时间识别并提示权限不足（126）、AppImage FUSE 挂载异常或缺失依赖，不再出现「刚提示启动成功却已闪退」的误报。
  - **切页自动恢复安装进度 & 删游戏残留快捷方式显式提示**：安装/更新 PPSSPP 期间切换其他页面再返回时自动续接后台进度条；删除游戏镜像移入回收站后，若因未重启 Steam 等原因导致 Steam 快捷方式清理失败，页面将显式弹出提示并提供一键重试清理。

- **新增 PSP 存档与即时存档一键备份 / 恢复**：
  - **全量与单游戏 ZIP 备份**：支持一键备份全部 `SAVEDATA` 游戏存档与 `PPSSPP_STATE` 即时存档，或按单款游戏单独备份，并支持直接导出到已插入的 MicroSD（TF 卡）目录（兼容 EmuDeck 目录结构）；使用纯 Rust 流式 `Stored` ZIP + 双轮 CRC32 校验，无外部工具依赖。
  - **重装与恢复前自动安全快照**：重新安装 PPSSPP 或恢复任意备份包前，若检测到本地存在有效存档将自动先生成 `pre-reinstall` / `pre-restore` 安全快照；恢复时严格校验 ZIP 防目录穿越、防符号链接/特殊设备、磁盘剩余空间（`statvfs`）与压缩炸弹上限，经隔离暂存目录原子落盘。
  - **即时存档（`.ppst`）可视化管理**：支持展开查看每款游戏存档槽位与全部即时存档（含大小与修改时间），按需安全移入回收站清理。

- **新增 MicroSD（TF 卡）与自定义多游戏库支持及无损迁移**：
  - **多目录联合扫描与热插拔识别**：自动探测 `/run/media/<user>/*`（严格校验独立挂载设备 `st_dev`，防止误写未挂载的 `tmpfs` 内存空目录），兼容 LinDeck 与 EmuDeck 的 TF 卡目录布局，并支持自由增删 `$HOME` 或外置存储下的自定义游戏目录（同时兼容 Bazzite / Fedora Atomic `/var/home`）。
  - **导入与扫码直传目标可选**：点击「本地导入」或「手机扫码直传」前可一键切换当前导入目标库（内置 SSD / TF 卡 / 自定义目录）；同时 **所有游戏存档与配置始终固定保存在内置 SSD（`~/Games/PSP/memstick/`）**，拔出 TF 卡也绝不丢失进度。
  - **SHA-256 校验跨盘无损迁移 + Steam 快捷方式自动更新**：游戏列表支持一键将单款游戏在内置 SSD 与 TF 卡之间互迁，全程先校验目标盘剩余空间、流式写入 `.part` 临时文件并常量时间比对源/目标 `SHA-256` 一致后才原子替换并删除源文件，迁移完成自动更新对应的 Steam 游戏模式直启快捷方式路径。

- **软件专区 · 哔哩哔哩持续加固（合入 `v0.9.7` 后续修复）**：
  - **展示层 SHA-256 缓存降卡顿**：概览面板展示安装包摘要时复用本地元数据缓存，实际复用与启动安装器前仍执行全量重算核验。
  - **断点续传强 ETag 绑定与断网保护**：仅在续传时附带 `If-Match` 头，遇到网络断开等临时异常时完整保留已校验分片，不再误删重下。
  - **失效快捷方式自动退场与悬空字体修复**：当重新扫描发现 Windows 客户端主程序已不存在时自动清理 LinDeck 生成的失效桌面入口；自动修复悬空的 Noto CJK 字体软链接并对齐 `wineboot` / Proton 状态判定。

---

## [v0.9.7] - 2026-12-15

### 软件专区 · 哔哩哔哩

- 修复 Wine 注册表中包含中文安装路径时可能导致 LinDeck 退出的问题。定位主程序时检查 Windows PE 文件格式，并排除更新器和辅助程序。
- 安装包下载完成后记录 SHA-256，复用和启动前重新计算并比对。摘要只用于发现本地文件变化，无法验证发布者签名。续传前核对版本、总长度、强 ETag 与分片摘要，无法确认时重新下载。下载期间禁止清理或卸载相关文件，返回软件专区可继续查看进度。
- `--no-sandbox` 仅用于手动发起的单次诊断。升级后首次打开 LinDeck 会从旧版托管脚本中移除该参数。更换浏览器、渲染参数或主程序时同步更新已有启动入口，重置 Windows 容器时移除对应快捷方式。
- 自动选择 Proton 时跳过缺少必需运行时的版本。固定的 Proton 或浏览器缺失时提示重新选择。启动后短时间内异常退出会显示错误，视频播放状态仍需实际确认。
- 加强前缀初始化和中文字体检查。备份前要求 Windows 客户端已退出，备份成功后目录内包含 `system.reg`、`user.reg` 和 `profile.json`。
- 按默认模式打开控制台和启动软件。清理网页缓存或卸载网页模式时再次核对隔离目录，避免误删其他浏览器的数据。

---

## [v0.9.6] - 2026-12-15

### 新增「软件专区」顶层板块与「哔哩哔哩（Windows 官方客户端 + 网页独立窗口）」双模式托管

新增与「游戏专区」并列的顶层侧边栏板块 **「软件专区」**，面向 SteamOS 3.5+ / Steam Deck 桌面模式打造配置驱动、严格合规、绝不触碰只读根分区的桌面软件独立托管中心，首发接入 **哔哩哔哩（Bilibili）双模式工作台**：

- **全新「软件专区」可扩展双模式架构（`core/software.rs` + `SoftwareView.svelte`）**：
  - 左侧主导航新增 **「软件专区」**（位于「游戏专区」正下方），同步在「操作审计」新增 **「软件专区」** 分类筛选，所有软件配置与验证状态通过本地 SQLite WAL（`kv_store`）持久化，绝不向日志或数据库写入账号 Cookie/Token。
  - 采用「软件目录 × 多运行模式」解耦设计，同一款软件可并行托管独立数据与桌面图标；首发上线 **哔哩哔哩（Windows 官方端 + 网页独立窗口双模式）**，并展示后续生态规划（QQ、微信、网易云音乐、WPS Office）。

- **模式一：哔哩哔哩 Windows 官方客户端（官网直连 · 独立 Proton 容器 · 零污染 Steam 库）**：
  - **官方直连下载与格式检查**：优先请求 B 站官网版本查询接口（`api.bilibili.com/x/web-frontend/getappversion`）获取带版本号的官方直链，失败自动回退固定下载地址（`dl.hdslb.com/mobile/fixed/bili_win/bili_win-install.exe`）；全链路强制 HTTPS-443 逐跳域名白名单、Windows PE 头（`MZ`/`PE\0\0`）检查，并记录安装包的 `SHA-256` 摘要，不经第三方二次打包或镜像分发。
  - **独立容器与运行时自动匹配**：所有容器与安装包统一落盘于 `~/.local/share/lindeck/software/bilibili/`（与 Steam 游戏前缀彻底隔离，免重启 Steam，也不会被存储清理误删）；自动解析所选 Proton 目录下的 `toolmanifest.vdf`（`require_tool_appid`）精准匹配对应的 Steam Linux Runtime（Soldier / Sniper / SLR4），并锁定用户选定版本绝不自动乱切导致容器迁移损坏。
  - **安全前缀初始化、Noto CJK 中文字体与 Wine 注册表转义兼容**：首次启动自动通过 Proton `wineboot` 完成真实前缀初始化（绝不预建空壳 `user.reg` 阻断 `copy_pfx()`），再将宿主机 `Noto Sans / Serif CJK SC` 字体非破坏性链接入容器并幂等写入 `user.reg` 字体替换表（完整支持 Wine Registry v2 `\xXXXX` UTF-16 转义，避免中文方块字与重复键值）。
  - **交互式 NSIS 安装 + 5 级主程序自动定位**：引导运行官方交互安装器后，按 `system.reg`/`user.reg` 卸载项（兼容 `\xXXXX` 中文键名）→ 桌面/开始菜单 `.lnk` → 标准安装目录（同时识别 `哔哩哔哩.exe` 与 `Bilibili.exe`）自动定位主程序，并严格过滤 `uninstall.exe`/`updater.exe`/`crashpad_handler.exe` 与容器外符号链接逃逸，支持 `kdialog`/`zenity` 手动兜底选择。
  - **4 档渲染兼容模式与高级排障区**：默认以 **「自动模式」**（不默认关闭沙盒、不强制禁 GPU）运行，并按需提供 **「视频兼容（`--disable-accelerated-video-decode`）」**、**「图形兼容（`--disable-gpu`）」**、**「WineD3D（`PROTON_USE_WINED3D=1`）」** 四档切换；折叠高级排障区按需开放 **Fcitx5 中文输入法 XIM 桥接**（仅作用于 Windows 子进程，不污染原生 Wayland/Flatpak）、`PROTON_LOG=1` 独立日志目录、`--in-process-gpu` 与带安全警示的诊断项 `--no-sandbox`。
  - **稳定桌面图标与失败回退**：自动生成 `0755` 托管启动脚本 `launch-windows.sh` 与独立桌面/应用菜单 `.desktop` 快捷方式（动态解析 XDG 桌面目录，兼容中文「桌面」目录，不受 LinDeck 单实例与 AppImage 临时挂载路径影响）；Windows 客户端启动失败时直接给出 **「改用网页独立窗口打开」** 快捷按钮。

- **模式二：原生 Linux 网页独立窗口（Edge / Chrome / Chromium Flatpak 即开即用）**：
  - **优先适配 SteamOS 已装 Microsoft Edge**：自动探测 `com.microsoft.Edge`、`com.google.Chrome`、`org.chromium.Chromium` 及系统原生浏览器，默认将 B 站独立配置目录严格隔离在浏览器自身 Flatpak 私有路径（如 `~/.var/app/com.microsoft.Edge/config/lindeck-bilibili`），无需 `flatpak override --filesystem=home`，与主浏览器 Cookie/书签完全互不干扰。
  - **KDE 任务栏规范分组与内置解码诊断**：对齐 `.desktop` 主名、`--class` 与 `StartupWMClass`（`io.github.hukerr.lindeck.BilibiliWeb`），配套内嵌独立几何矢量图标与 **「打开解码诊断（`edge://media-internals`）」** 入口（共享同一独立配置目录方便核验 `kVideoDecoderName` 硬件解码状态），并提供默认关闭的实验性 VA-API 开关。

- **双模式独立存储明细、安全备份与无误删清理**：
  - 分项统计 Windows 客户端（安装包 / 独立容器 / 日志 / 备份）与网页独立窗口（私有配置 / 磁盘缓存）真实占用体积，附宿主机桌面会话（X11/Wayland）、Fcitx5、UTF-8 Locale 与 Noto CJK 字体体检条。
  - 支持一键备份容器注册表、独立清理安装包缓存或网页磁盘缓存（保留登录状态）、以及带内联二次确认的容器重置与双模式独立卸载——全程执行运行态进程防删检查与非跟随符号链接删除（绝不触及 Wine `dosdevices/z:`、绝不卸载主浏览器或触碰主浏览器配置目录）。

---

## [v0.9.5] - 2026-12-13

### 新增「经典模拟器」专区（首推原生 Linux PSP / PPSSPP v2.0）与纯局域网扫码直传

正式上线「游戏专区 → 经典模拟器」独立板块，围绕 Steam Deck 掌机实机体验推出首款零 BIOS、开箱即玩的原生 Linux **PlayStation Portable（PPSSPP v2.0）** 一站式工作台，并配套全新 **纯局域网扫码直传（Pure-LAN QR Drop）** 与安全压缩包自动提取引擎：

- **全新「游戏专区 → 经典模拟器」板块与 PPSSPP v2.0 原生 Linux 一键部署**：
  - 在「游戏专区」顶栏新增 **「经典模拟器」** 分类板块，首推 **PlayStation Portable · PPSSPP v2.0**（原生 x86_64 Linux AppImage，无需 Proton 转译、零 BIOS 依赖），并规划展示 PS2（PCSX2）与 PS1（DuckStation）后续路线图；内置三阶段引导页（**① 环境体检 → ② 三步上手 → ③ 运行与游戏库**），新手可按步零踩坑完成配置。
  - **国内优先双源镜像一键下载与强校验**：内置 GitCode 国内直连优先 / GitHub 自动兜底的 `emulator-runtimes` 运行时拉取，全链路执行 HTTPS-443 逐跳域名白名单、常量时间 `SHA-256` 完整性核验与 `ELF64 x86_64` 可执行头校验，实时汇报分片下载进度。
  - **便携式 `~/Games/PSP/` 目录与版本升级无损包装脚本**：运行时、配置与存档统一隔离存放于 `~/Games/PSP/`（`bin/`、`roms/`、`memstick/`），并自动生成 `launch-ppsspp.sh` 启动包装脚本（固化 `DISABLE_AUTO_UPDATES=1` 禁用 PPSSPP 内置更新弹窗、自动绑定 `--memstick` 便携存档目录，后续升级模拟器本体无损保留所有存档、金手指与按键设置）。

- **Steam Deck 黄金一键预设（画质 · 中文 · 掌机键位全修复）**：
  - **一键写入幂等 `ppsspp.ini` 黄金配置**：自动设置简体中文界面（`Language = zh_CN`）与 PSP 系统语言（`GameLanguage = 11`），启用 **Vulkan 后端 + 4× 超清渲染分辨率**（同时提供 **1× / 2× / 4×** 一键速切，兼顾续航与高画质，并保留用户已有确认键习惯）及垂直同步，且严格保留 **Buffered Rendering（`SkipBufferEffects = False`）**，确保《寂静岭：起源》手电筒光影等特效完整不丢帧。
  - **完整 24 键位 `[ControlMapping]` 掌机修复**：彻底修复 Steam Deck 在 SDL3 下默认 `L1 / R1` 肩键失灵问题，并贴心映射 **`L2` 或 `L3 + R3`** 一键唤出掌机暂停菜单、**`R2`** 键即时倍速加速，打开游戏即享全手柄零触屏操控。

- **全新纯局域网扫码直传（Pure-LAN QR Drop）与压缩包安全自动提取**：
  - **默认关闭、零后台监听、关闭即释放端口**：平时完全不占用任何网络端口；开启后于本地动态端口启动纯 Rust 局域网传输服务，界面直接渲染离线矢量二维码与复制地址，支持多网卡（如 `wlan0` / `eth0`）一键切换，退出应用、托盘关闭或更新重启均确定性立即停服。
  - **手机 / 电脑同 Wi-Fi 扫码即传 GB 级大文件**：采用 128 位随机口令常量时间鉴权（`subtle`）、并发连接限流、严格的 Nonce CSP 安全上传页与 **O(1) 恒定内存 256 KiB 流式写盘**（配合 `O_NOFOLLOW` + `.part` 原子落盘与失败自动清理），轻松直传数 GB 的 `.iso` / `.cso` / `.chd` / `.pbp` 镜像，不爆掌机内存。
  - **压缩包安全自动提取**：局域网上传或本地导入 `.zip` / `.7z` / `.rar` 时，自动执行防目录穿越、防符号链接/设备节点、防压缩炸弹与剩余空间（`statvfs`）安全预检，自动安全解压提取内部 PSP 游戏镜像至 `~/Games/PSP/roms/` 并保留安全并发文件锁。

- **PSP 游戏库自动扫描、纯 Rust `PARAM.SFO` 解析与 Steam 游戏模式直启**：
  - **自动识别游戏标题与编号**：内置纯 Rust 的 ISO9660 / PBP / `PARAM.SFO` 元数据解析器（64 KiB 严格边界防护），自动扫描 `~/Games/PSP/roms/` 并展示游戏原名、光盘编号（如 `ULJM-05800`）、格式、体积与多盘区分。
  - **一键加入 Steam 游戏模式（主机入口或单游戏首页直启）**：支持将 **PPSSPP 主机入口**（`--fullscreen`）或任意单个 PSP 游戏（`--fullscreen --pause-menu-exit`）一键写入 `shortcuts.vdf` 加入 Steam 游戏模式大屏，支持快捷删除游戏镜像与安全移除快捷方式。
  - **原生 Linux 快捷方式识别与旧 Proton 绑定清理**：「已托管快捷方式」视图新增 **`原生 Linux`** 专属标识与 **「打开 PSP 专区」** 快捷跳转，不再对原生 Linux 模拟器误弹 Windows/Proton 兼容层提示，并保留一键修复清理历史误绑 Proton 配置的能力；同步在「审计日志」新增「经典模拟器」分类筛选。

- **新增开源模拟器双端镜像 CI 流水线（`.github/workflows/sync-emulator-runtimes.yml`）**：
  - 独立维护 `emulator-runtimes` 预发布镜像同步工作流（`scripts/sync_emulator_runtimes.py` 及全套单测），自动拉取上游官方开源 PPSSPP Linux AppImage，经 SHA-256 与 ELF64 校验后同步发布至 **GitCode 国内镜像与 GitHub**，且自动守护 `/releases/latest` 始终指向 LinDeck 正式版本。
  - **严格开源合规**：流水线仅分发上游开源模拟器程序本体与校验清单，绝不含任何受版权保护的 BIOS 固件或游戏 ROM 镜像。

---

## [v0.9.4] - 2026-12-13

### Decky 插件汉化引擎重构与全商店 114 款插件 100% 实包覆盖

针对此前真机反馈的「部分插件只汉化了一半、部分插件完全没汉化」问题，对镜像商店全部 **114 款**真实插件的最新版 `dist/index.js` 做了逐包实测，并从引擎、词典到升级体验完成了彻底重构：

- **全商店 114 款插件 100% 实包验证覆盖（30 套手写残缺词典 → 87 套实包提取高覆盖词典）**：
  - 全商店 **114 款**插件中：**27 款**原生中文（严格保护不误改）、**1 款**跟随 Steam 原生中文（修复 `Bluetooth` 单次封装调用 `LocalizationManager.m_mapTokens` 漏检为纯英文的问题）、**全部 86 款英文插件 + `Volume Mixer`** 均已基于真实 `dist/index.js` AST 安全提取并逐条精翻为简体中文，彻底消除此前 9 款旧词典 0~2 条命中直接失效与 58 款英文插件无词典可用的问题。
  - **5,120 处实包命中 / 5,957 处安全 UI 替换**（此前仅约 150 处）：`CSS Loader`（9→95）、`Decky LSFG-VK`（11→153）、`TabMaster`（17→131）、`Wine Cellar`（5→54）、`PlayTime`（8→292）、`MoonDeck`（3→393）、`AutoFlatpaks`（3→113）、`Junk-Store`（7→98）、`Deck Settings`（4→97）、`MicroSDeck`（3→226）、`AutoSuspend`（1→83）、`MuraDeck`（2→60）、`Decky Ludusavi`（0→49）、`Pause Games`（0→16）、`DeckMTP`（2→7）、`Decky-Clipper`（0→5），并新增 `EmuDecky`、`Decky-Undervolt`、`XR Gaming`、`LetMeReShade`、`Syncthing`、`PlayCount`、`SuggestMe`、`AlarMe`、`Docky`、`DeckSP`、`Steamback` 等全量 57 款新词典。
  - 全部 87 套词典由 `src-tauri/build.rs` 编译期自动离线内嵌，且同步推送至 GitHub / GitCode 的 `plugins-catalog` (`i18n-packs.json`)，全量实跑 Rust `lex_js` 与括号平衡校验 0 失败。

- **Rust 安全汉化引擎升级（`core/decky_i18n.rs`）**：
  - **支持 Rollup 提升变量与内联语言表（`ctx: "i18n_table"`）**：安全识别 `zhCn`/`en`/`enUS`/`template` 等内联嵌套语言表及 `@rollup/plugin-json` 提升到顶层的单赋值常量 `var foo$1 = "..."`（根治 `HLTB for Deck`、`Decky-Undervolt`、`Decky LSFG-VK`、`Decky Cloud Save` 等插件语言表漏翻问题），同时严格跳过 `ja`/`ko`/`de`/`fr`/`es`/`ru`/`zhTw` 等外语表。
  - **扩充安全 UI 文本上下文**：新增弹窗正文 `body`、`subTitle`、`helperText`、`errorText`、`statusText`、`buttonText`、`dialogTitle` 等 30+ 常见 Decky UI 属性，支持嵌套三元（`a ? "X" : b ? "Y" : "Z"`）与逻辑短路（`cond && "文案"` / `val || "文案"`）及 `createElement` / `children: [...]` 括号内文案。
  - **外部 gettext 目录补全**：`detect_external_zh_locale` 补齐 `localization/` 目录与 `locales/zh_CN/LC_MESSAGES/*.mo` 探测。

- **「词典可升级」无损重打机制与防降级保护（`decky_i18n.rs` + `GameModeView.svelte`）**：
  - **一键从原版备份无损补全**：对旧版 LinDeck 已经汉化过的插件，自动对比新版词典并基于未修改的 `dist/index.js.lindeck-orig` 原版备份预检命中数；当新版词典更完整时，在「已装管理、汉化与小黄鸭」页显示 **`词典可升级 (旧→新 处)`** 标签与 **`升级汉化`** 按钮，且顶部 **`一键汉化 / 升级词典`** 按钮可一次性全部重翻补全，同时完整保留原版英文备份随时可还原。
  - **防旧缓存降级**：`load_effective_i18n_packs` 合并远端缓存 `i18n-packs.json` 时按版本号与词条数择优，防止离线旧缓存覆盖 AppImage 内置的新版词典；同步修复 `sync_decky_plugins.py` 仅在真实命中 `>= min_matches` 时才标记 `patch_available`。

---

## [v0.9.3] - 2026-12-13

### 全栈深度安全加固与稳定性重构（10 项 P0 缺陷 + 25 项 P1 高危缺陷全量闭环）

- **Steam 存储清理、进程生命周期与《原神》/游戏专区数据防线（P0-01 · P0-02 · P1-07 · P1-08 · P1-09 · P1-10 · P1-20 · P1-21 · P1-22 · P1-25）**：
  - **非 Steam 游戏与未挂载 TF 卡存档防误删**：合并 `userdata/*/config/shortcuts.vdf` 的 `appid_u32` 与全部 `libraryfolders.vdf` `"apps"` 登记项，不再将《原神》等非 Steam 游戏前缀或拔出 TF 卡时的游戏存档误判为孤立 `compatdata`；单项与批量清理统一强制执行受保护游戏文件扫描（覆盖 `drive_c/users`、突破 depth=5 上限至 32 层、扩展常见游戏可执行文件与大型 `.pck`/`.pak` 资源包识别，并新增 10 GiB 大体积前缀自动删除安全熔断）。
  - **Steam 进程防僵尸与准确探测**：所有 `steam -shutdown` / `-silent` / `rungameid` 子进程统一由回收线程 `wait()` 回收；`is_steam_running` 严格解析 `/proc/<pid>/stat` 与 `status` 并剔除 `'Z'`/`'X'` 僵尸与已退出进程，移除误判僵尸进程的 `pgrep` 回退。
  - **兼容层/注册表/下载器/账户切换全面加固**：新增独立的 Proton `.tar.xz` 逐项安全校验（允许包内合法 `.so` 符号链接链的同时拦截设备节点、多根目录及逃逸链接）；Wine `user.reg` 改用字节容错解码并在未初始化前缀时自动补全 `#arch=win64` 与 Shell Folders 头部、全量更新重复节与键值（杜绝非 UTF-8 字符导致注册表被清空为 0 字节）；官方安装器下载改用 `m.len() >= total_bytes` 防 HTTP 416 死循环、`HEAD` 失败不复用残片、`-r 0-0` 探测防止 302 跳转与整包误下载；`inspect_game_hub` 支持按所选 Steam 账号实时刷新托管快捷方式，修复 `GenshinSection` Proton 选择回弹/路径清空回填与轮询定时器泄漏，并将《原神》闪退诊断与快捷标签严格限定于原神配方。

- **Game Mode、Polkit 提权安全与 Decky 插件汉化引擎（P0-03 · P0-04 · P0-05 · P1-01 · P1-03 · P1-04 · P1-05 · P1-06 · P1-14 · P1-15 · P1-16）**：
  - **消除 Root 提权 TOCTOU 与符号链接攻击面**：Polkit 提权脚本与安装器改用 `std::thread::scope` 通过 `stdin` 管道向 `pkexec /usr/bin/bash -s` 注入静态脚本（消除用户目录脚本被篡改窗口）；所有特权文件操作先以 `O_NOFOLLOW` 无解引用复制到 root `0700` 临时目录内完成 SHA-256 / ELF 魔数 / `flags` 校验，再通过 `dir_fd` 逐级 `O_NOFOLLOW`、`mktemp` 与 `mv -fT` 原子提交，杜绝 `.tmp.$$` 与 `check_homebrew_dirs` 父目录替换竞态；严格禁止 `"flags": ["root"]` 插件通过免密 `install`/`enable`/`safe-mode-restore` 路径安装启用（自动升阶至 Tier-2 密码授权 `pkexec`），重启 `plugin_loader.service` 前严格核验 `REAL_HOME`（兼容 `/var/home`）至 `PluginLoader` 链路无符号链接及 `ExecStart` 一致性；修正新建 `~/homebrew` 属主为当前用户而非 `root:root`，并用 `cp -r --no-dereference` + `chmod`/`setfacl` 剥离 `0777` 与 ACL 权限隐患；完善非 root `ss -tulpnH` 对 `:1337` 端口的误报识别、`?`/`#` 域名白名单绕过拦截及空 `sha256` 拒收。
  - **JS AST/词法级插件汉化引擎修复与词库提纯**：彻底区分经典 `createElement` 与现代 `jsx`/`jsxs`/`jsxDEV`（绝不改写第 3 参数 React `key`），收敛单字母 `h`/`t` 误匹配并支持 `(0, api.call)(...)` 间接调用；修复词法分析器对 `U+00A0`/`U+2028`/`U+FEFF` 等 Unicode 空白字符的拼接 bug 与 `if (...) /re/`、`obj.default / 2` 正则判定；升级插件重汉化时同步传递 `refresh-orig` 刷新 `.lindeck-orig` 备份；清理 30 套词库中高误伤通用词。

- **文件管理器、归档安全、Mod 管理器与伴侣插件（P0-06 · P0-07 · P0-08 · P1-11 · P1-12 · P1-13 · P1-17 · P1-19）**：
  - **归档安全解析与防死锁**：立即透传 `SecurityViolation` 不再静默回落其他解压器；强制列表与解压使用同一工具并补齐 `unrar lt` 元数据解析、`-p-` 非交互密码拒绝、8 GiB 炸弹体积上限、进程超时控制、`zip -y` 保留符号链接（防打包 Proton `z: -> /`）以及并发 `stderr` 排空防管道死锁；拦截所有 `p`/`c`/`b` 设备/FIFO 节点、多 `" -> "` 伪造文件名、链接链穿透与根相对硬链接逃逸；`files.rs` 移动叶节点符号链接时仅规范化父目录而不解引用目标，完善 `ext4/btrfs` 大小写重命名冲突与 `EXDEV` 跨盘移动/回收站回滚。
  - **Mod 管理器原子调度与伴侣插件权限收敛**：Rust（`mods.rs`）与 Python（`mod_worker.py`）统一先捕获全量 `.orig` 原版备份并落盘预提交检查点，待 `registry.json` 原子写入成功后再清理已还原 `.orig`，部署改用同目录临时文件原子 `rename`（不再先删后写）；统一双方大小写折叠冲突键、SHA-256 内容比对与符号链接拒绝逻辑；修复 `walk_folder_files_bounded` 深层 `break` 误弃兄弟目录；`decky-companion` 降权执行严格拒绝 `gid == 0` 并通过 `os.getgrouplist` + `extra_groups` 剥离 root 附属组同时保留 `deck` 权限组；`wifi_nmcli.py` 新增完整 **WPA3-SAE** 与 **6 GHz Wi-Fi 6E** 频段支持。

- **前端渲染稳定性、自更新锁竞态、SQLite 与 CI/镜像流水线（P0-09 · P0-10 · P1-02 · P1-18 · P1-23 · P1-24）**：
  - **消除 Svelte 5 `each_key_duplicate` 与竞态问题**：在后端对网络监听端口、Decky 双目录插件、归档条目、非 Steam 快捷方式及 SSD/microSD 双盘重复 `appid` 进行去重/规范化，前端全部 `{#each}` 绑定复合唯一索引键；`FilesView` 面包屑下拉与右键菜单接入 `use:portal` 解决 `.ld-main-glass` 滚动偏移与视口裁切；为 `FilesView`、`NetworkView` Ping 轮询补齐单调请求令牌、并发互斥锁、`onDestroy` 清理与翻页失败回滚。
  - **自更新与基础设施加固**：AppImage 原地更新重启改为脱离式 `setsid` 等待旧进程释放 `tauri-plugin-single-instance` D-Bus 锁，并在新进程启动入口解析 `--relaunch-wait-pid` 校验 `/proc/<pid>/stat` 后再获取单实例锁；`db.rs` 先设 `busy_timeout=5000` 再启 WAL，`import_config` 改为单锁单事务原子导入并保留本地 `gitcode_token`；`network.rs`/`hardware.rs` 统一显式注入 `LC_ALL=C`/`C.UTF-8` 并全量接入命令超时控制；`sync_proton_runtimes.py`、`sync_decky_plugins.py`、`sync_gitcode_release.py`、`extract_changelog.py` 与 GitHub Actions 工作流全面落实 `lstrip("./")` 精准前缀剥离、硬链接根相对校验、设备节点拦截、`try/finally` 恢复 `/releases/latest`、先上传分片/最后发布索引清单后清理旧资产、Decky Loader 瞬断保护、30 KiB UTF-8 字节安全截断及 Tag 与清单版本一致性强校验。

---

## [v0.9.2] - 2026-12-13

### 信息架构精简与《原神》三阶段清晰分层（移除星穹铁道 · 新手零困惑）
- **《原神》专区重构为「① 前提检查 → ② 安装步骤 → ③ 运行与更新」三阶段清晰分区（`GenshinSection`）**：
  - 彻底解决此前「前提体检、大版本更新 1-2-3、从零部署 1-2-3-4」纵向堆叠在一页导致新用户分不清先后顺序的痛点，改为顶部 3 阶段导航卡按需切换，单屏只展示当前阶段内容：
    - **阶段 1 · 前提检查**：聚合「磁盘空间体检（需 ≥ 140 GB）」「兼容层与运行时（DW-Proton / Sniper / 旧日志清理）」「当前《原神》运行模式」与「装前防丢 120 GB 外置路径铁律（一键复制 SSD / TF 卡路径）」，确认无误后一键进入安装步骤。
    - **阶段 2 · 安装步骤**：专注呈现经 Steam Deck 实机验证的「从零部署《原神》标准 4 步零踩坑流程」（先装国内镜像 DW-Proton → 免浏览器直下官方启动器 → 一键接入 Steam 绑定兼容层 → 装完本体切 `YuanShen.exe` 直启），无任何运行期运维按钮干扰。
    - **阶段 3 · 运行与更新**：聚焦日常运行与每 6 周版本维护，整合快捷启动与显示修复条、「大版本更新与模式切换中心（A. 兼容层同步 → B. 原前缀无损拉起 `launcher.exe` 更新 → C. 切回直启回游戏模式）」、Unity 闪退日志诊断以及手柄解锁（`STEAM + ←`）与 60 帧黄金画质实机速查。
  - 智能落地体验：本机已装好且就绪的用户默认直达「③ 运行与更新」，首次安装的新用户默认进入「① 前提检查」，三阶段随时一键互切。
- **精简「非 Steam 游戏」卡片库，移除《崩坏：星穹铁道》模块及资源**：
  - 按当前规划精简移除《崩坏：星穹铁道》专属页、后端配方与封面资源，聚焦已实机 100% 跑通的 **《原神》** 官方封面大卡，并在同排对称并置 **「自定义导入其他 Windows 游戏 (.exe)」** 伴生卡片；下方保留《绝区零》与《鸣潮》双列官方封面兼容观察卡，页面视觉更克制均衡。

---

## [v0.9.1] - 2026-12-13

### 游戏专区卡片库重构（「非 Steam 游戏」官方封面卡片墙 + 新增《崩坏：星穹铁道》完整卡片）
- **「游戏专区」升级为按大类分板块架构，默认首屏推出「非 Steam 游戏」官方封面卡片墙**：
  - 顶栏调整为清晰的分类板块：**「非 Steam 游戏」**（默认首屏封面卡片库）、**「已托管快捷方式」** 与 **「通用 Windows 导入」**；后续新增其他大类（如云游戏、模拟器等）可平级挂载新板块，新增单个非 Steam 游戏只需扩展一张封面卡片，不再撑爆顶栏。
  - 离线内嵌经优化的 16:9 高清无文字官方游戏封面图（本地静态 WebP 打包，遵循严格 `img-src 'self'` CSP，无外链加载延迟、国内及离线环境均 0ms 瞬开），点击任意游戏封面卡片直接进入该游戏专属部署与大版本更新控制台，顶部配备 **「← 返回非 Steam 游戏」** 面包屑与单点快捷切换栏。
  - 卡片实时反映本机接入状态（如是否已安装 `DW-Proton`、是否已检测到 `launcher.exe`、是否已切到本体直启），并在下方同步呈现《绝区零》（官方 Steam 版已上线）、《鸣潮》（ACE 兼容波动诚实标注）两张官方封面观察卡片与「自定义导入 Windows 游戏 (.exe)」快捷入口卡。
- **正式新增《崩坏：星穹铁道》专属游戏卡片与纯 Rust 后端全链路支持（`HsrSection` + `core::games`）**：
  - **复用本机米哈游启动器免重下**：若你此前已通过 LinDeck 为《原神》装好开源 `DW-Proton` 与米哈游启动器（`launcher.exe`），进入《崩坏：星穹铁道》卡片后自动识别并可直接点击 **「拉起已有米哈游启动器下载星铁」**，配合一键复制外置推荐路径 `Z:\home\deck\Games\StarRail`，免重复下载安装器、免改动《原神》快捷方式；同时为未装过启动器的新机器保留官方国内 CDN（`autopatchcn.bhsr.com`）内置免浏览器直连下载。
  - **诚实兼容风险告知 + 官方零风险《云·星穹铁道》一键接入**：在本地安装页顶部醒目告知 Steam 商店暂未上架《崩坏：星穹铁道》且本地直玩依赖开源 `DW-Proton 11.0-10+` Wine 层非官方兼容机制（零修改游戏文件，但存在理论协议与大版本波动风险），并内置一键切至 **《云·星穹铁道》**（`https://sr.mihoyo.com/cloud/`）官方零风险云游戏注册入口（共享官服星穹列车账号、免占 100 GB 硬盘）。
  - **完整闭环与数据安全防线**：自动扫描识别 `StarRail.exe`（与 `YuanShen.exe` 按 `recipe_hint` 严格隔离不混淆）、内置 **「大版本更新与模式切换中心」**（免改 `StarRail.exe` 直启原前缀拉起 `launcher.exe` 更新）、新增《星穹铁道》Unity `Player.log` 日志自动取证、沉淀 Steam Deck `STEAM + 十字键左 (←)` 切原生手柄与 60 帧画质参数，并将 **`StarRail.exe` 纳入 `compatdata` 前缀重置防误删白名单**，严防误删 100 GB 游戏本体。

---

## [v0.9.0] - 2026-12-12

### 架构升级与实机通关沉淀（游戏专区模块化 · 独立「原神」板块 · 大版本原前缀无损更新闭环）
- **「游戏专区」模块化重构，正式上线独立「原神」专属板块（`GenshinSection`）**：
  - 将原单页长表单拆分为清晰的可扩展顶栏分区：**「原神」（实机已通关验证）**、**「已托管游戏」** 与 **「通用导入与扩展榜」**；后续新增《绝区零》等新游戏配方可直接挂载为独立子板块。
  - 首屏新增 3 联实时状态卡，清晰展示磁盘空间体检、兼容层与运行时就绪态，以及当前《原神》运行模式（**日常直启 `YuanShen.exe`** / **启动器更新模式 `launcher.exe`** / **安装器阶段**）。
- **新增「大版本更新与模式切换中心」及后端 `launch_game_updater_in_prefix`（解决直启模式下的大版本更新痛点）**：
  - **免改直启 · 一键原前缀拉起米哈游启动器更新**：新增纯 Rust 核心能力 `core::games::launch_game_updater_in_prefix`（同步注册 IPC 并写入 SQLite 审计日志）。大版本更新时无需改动 Steam 游戏模式的 `YuanShen.exe` 直启快捷方式、也无需反复重启 Steam——直接按 **① 可选检查并更新 `DW-Proton` 镜像 → ② 一键复用原 `compatdata` 前缀拉起无边框 `launcher.exe` 下载更新包 → ③ 关掉启动器直接回「游戏模式」开玩新版本** 即可丝滑闭环！
  - 自动在拉起更新器前幂等写入 Wine `Decorated=N` 无边框规则（防 KDE 桌面顶部 30px 裁切），并保留 **「更新完 · 一键切回本体直启 (`YuanShen.exe`)」** 与 **「备选：改快捷方式为启动器 (`launcher.exe`)」** 双入口显式互切按钮。
- **重排并沉淀「从零部署《原神》实机验证 4 步零踩坑流程」与黄金参数速查**：
  - 按 Steam Deck 实机走通的最短闭环重排 4 步向导（**① 先装 GitCode 国内直连镜像 `DW-Proton` 直接跳过 Valve 原版 Proton 1 分钟 `mhypbase` 闪退坑 → ② 免浏览器直下官方启动器避开 Discover 占位 → ③ 一键接入 Steam 自动防无 TF 卡死挂载与 `PYTHONHOME` 污染 → ④ 外置路径防丢 120 GB + 切 `YuanShen.exe` 直启**）；本机已安装就绪时自动折叠 4 步首次安装向导（随时一键展开查看/重装），让日常首屏更克制清爽。
  - 在「原神」板块内完整沉淀实机通关避坑速查：**`STEAM + 十字键左 (←)` 一键解锁键鼠死循环切换原生手柄**、**60 帧黄金画质参数**（帧率 `60` + 关闭游戏内垂直同步防掉帧腰斩锁 30 + `FSR 2` + 低阴影）、以及 **Steam Deck 原生背键 `R4` 慢速连发切换护正面按键过剧情技巧**（免插件零风险）。

---

## [v0.8.5] - 2026-12-12

### 紧急热修（修复 GitCode 国内直连镜像安装开源 `DW-Proton` 时 JSON 解析为空报错）
- **根治 GitCode Release 资产 `HEAD` vs `GET` 响应分歧导致的 `EOF while parsing a value at line 1 column 0` 报错**：
  - **实机根因**：GitCode 边缘网关对 Release 下载地址的 `HEAD`（`curl -I`）请求会直接返回合成的 `HTTP 200 OK`（不带 `Location` 跳转头），但实际 `GET` 请求会返回 `HTTP 302 Found`（0 字节空响应体 + 签名 `Location: https://file-cdn.gitcode.com/...`）。`v0.8.4` 逐跳探测阶段使用 `HEAD` 导致未跟踪 `302`，随后 `GET --max-redirs 0` 拿到空响应体并触发 JSON 解析失败，进而回落 GitHub 源在国内直连环境下超时。
  - **彻底修复**：`resolve_mirror_redirect_chain` 改为 **`GET` + 1 字节范围探测（`-r 0-0`）+ `--http1.1 --tlsv1.2`**，严格校验每跳 HTTP 状态码（`301/302/303/307/308` 逐跳验证 HTTPS-443 域名白名单并支持绝对与相对跳转路径，`200/206` 确认落到真实签名 CDN 节点，零冗余流量），同时 `fetch_proton_runtime_manifest` 强制校验最终 `HTTP 200` 后再解析清单，实测 GitCode 国内直连与签名 URL 断点续传 100% 通过。
- **加固分片断点续传、归档校验与错误提示可读性**：
  - 分片下载前若本地残片体积 `>= part.size_bytes` 且未通过 SHA-256 校验，自动清理后再重新拉取，避免触发 `HTTP 416 Range Not Satisfiable`；下载链路显式启用 `--http1.1 --tlsv1.2` 提升国内宽带稳定性。
  - 解压校验阶段为 `tar` 附加 `LC_ALL=C.UTF-8`、`--quoting-style=literal`（不兼容时自动回退）与 `--no-same-owner`，避免 GNU `tar` 对非 ASCII 文件名输出八进制 `\NNN` 转义触发路径反斜杠误判。
  - 优化「游戏专区」DW-Proton 进度条错误态排版（折行展示完整诊断信息，不再被单行截断）。

---

## [v0.8.4] - 2026-12-12

### 重点根治与升级（《原神》国服 1 分钟 `mhypbase` 闪退终极修复、全局弹窗修复与显示优化）
- **根治《原神》国服启动约 1 分钟必现 `mhypbase` 闪退：内置开源 `DW-Proton` 国内分片直连镜像一键安装与自动绑定**：
  - **实机取证根因**：SteamOS 原版 Valve Proton（含 `Proton 11.0-3` / `Proton Experimental` / `Proton Hotfix`）目前均未合入上游 Wine `crypt32.dll` 数字证书签名属性排序修复；国服 `YuanShen.exe` 启动约 1 分钟后，`mhypbase.dll` 校验签名时因收到异常排序数据触发指针损坏与 `0xc0000005` 闪退（与内存/Swap 无关，零反作弊绕过问题）。
  - **合规纯开源方案**：新增独立 CI 同步流水线（`proton-runtimes` 预发布镜像），将基于开源 Proton-CachyOS / Wine、已合入 `crypt32.dll` 修复的 **`DW-Proton`**（约 326 MB）经上游 SHA-512 校验与安全目录穿越核验后，切分为 `<= 70 MB` 分片同步至 **GitCode 国内直连镜像**（GitHub 自动兜底，且自动保持 `/releases/latest` 指向正式 AppImage 版本）。
  - **一键直达**：在「游戏专区 → 国服官服」新增 **「一键国内直连安装并绑定 DW-Proton」**，支持实时分片进度、速率显示、断点续传、逐片与全量常量时间 `SHA-256` 校验、防路径穿越安全解压到 `compatibilitytools.d` 并自动为《原神》绑定兼容层与安全重启 Steam；同步在兼容层探测中将已装 `DW-Proton` 提权至首位，并将当前易闪退的 Valve `Proton 11` 降权避坑。
- **彻底修复全应用弹窗在页面滚动后「点击无反应 / 被锁在顶部」的 UI Bug（`use:portal`）**：
  - 根因定位：主内容区 `<main class="ld-main-glass overflow-y-auto">` 同时启用了液态玻璃 `backdrop-filter` 与纵向滚动条，在 WebKitGTK / Chromium 下会拦截子级 `fixed inset-0` 弹窗的定位包含块，导致页面向下滚动后点击 **「切换至此目标」** 等按钮时确认弹窗落到视口上方不可见区域。
  - 修复方案：新增轻量 `use:portal` 顶层挂载动作，将「游戏专区」及全应用全部 9 处视图/组件弹窗统一挂载至 `document.body`，无论页面滚动至任意位置均稳定居中覆盖整个窗口；并在《原神》快捷方式卡片上新增 **「一键切回本体直启 (`YuanShen.exe`)」** 与 **「切回米哈游启动器更新 (`launcher.exe`)」** 双入口快捷切换。
- **修复「智能启动」默认开启 `PROTON_LOG=1` 狂写数十 MB 调试日志的隐患 + 新增崩溃日志自动取证**：
  - `launch_game_smart_proton` 正常拉起时默认显式移除 `PROTON_LOG`，不再让游戏子进程持续向磁盘写入 30–40+ MB 全量 Wine 调试日志；在兼容层体检卡片新增 **「清理旧日志」** 一键释放空间。
  - 在快捷方式工具条新增 **「诊断闪退日志」**，自动读取前缀内《原神》Unity `output_log.txt` 尾部栈，命中 `mhypbase` / `c0000355` / `OutOfMemory` / `XIO` 时直接给出中文根因与一键装 `DW-Proton` 入口。
- **修复桌面模式下米哈游启动器顶部被 KDE 标题栏裁切 + 桌面键盘 1280×800 无边框预设**：
  - 新增 **「修复启动器裁切（无边框）」**：安全备份并向对应前缀的 Wine `user.reg` 写入 `[Software\\Wine\\X11 Driver] "Decorated"="N"`，消除 KDE Plasma 在 `1280×730` 无边框米哈游启动器顶部强加 30px 系统标题栏导致的按钮裁切。
  - 新增 **「桌面键盘 1280×800 无边框」** 一键开关（附加 `-popupwindow -screen-fullscreen 0 -screen-width 1280 -screen-height 800`），便于桌面模式下呼出 `Steam + X` 虚拟键盘，并同步补充了游戏模式扫码登录与触控板鼠标恢复指引。

---

## [v0.8.3] - 2026-12-12

### 紧急根治（Proton / 原神启动器秒退退出码 1 的真正元凶修复）
- **彻底清除 AppImage 注入的 `PYTHONHOME` / `PYTHONPATH` 与 `/tmp/.mount_*` 环境变量污染（`core::host_cmd`）**：
  - 根因定位：Tauri / `linuxdeploy` 打包的 AppImage 会在进程中注入 `PYTHONHOME=/tmp/.mount_LinDec.../usr` 与 `PYTHONPATH`（且每次原地自更新还会叠加多层旧挂载目录）。当 LinDeck 启动 Valve `proton`（Python 3 脚本）或自动重启 `steam` 客户端时，宿主机 `/usr/bin/python3` 继承了错误的 `PYTHONHOME`，在执行 Proton 第一行前即因找不到 Python 标准库而以 **退出码 1** 秒退——同时波及 Steam 内点击「开始游戏」与 LinDeck「智能启动」。
  - 修复方案：在全局唯一子进程隔离入口 `core::host_cmd::host_command` 中全量剥离 `PYTHONHOME`、`PYTHONPATH`、`PYTHONUSERBASE`、`PYTHONDONTWRITEBYTECODE`、`PYTHONNOUSERSITE`、`PERLLIB`、`GCONV_PATH`、`GSETTINGS_SCHEMA_DIR`、`GTK_*`、`GDK_PIXBUF_*`、`GST_PLUGIN_*`、`WEBKIT_EXEC_PATH`、`APPIMAGE`、`ARGV0`、`OWD`，并自动过滤 `PATH` / `XDG_DATA_DIRS` / `XDG_CONFIG_DIRS` / `ORIG_LD_LIBRARY_PATH` 中所有 `/tmp/.mount_*` 残留路径，一劳永逸杜绝任何子进程与自更新链路的环境污染。
- **自动检测已受旧版污染的运行中 Steam 进程并一键干净重启**：
  - 「游戏专区」自动巡检运行中 `steam` 进程的 `/proc/<pid>/environ`，若发现仍残留旧版 `PYTHONHOME=/tmp/.mount_*`，自动提示并在点击 **「一键自动修复配置」** 时以 100% 干净环境重启 Steam。

---

## [v0.8.2] - 2026-12-12

### 重点修复与升级（《原神》/非 Steam 游戏智能启动、兼容层自动适配与全新品牌图标）
- **根治「无 TF 卡装在内置硬盘却打不开」问题（`STEAM_COMPAT_MOUNTS` 智能按需挂载）**：
  - 修复 `v0.8.1` 默认勾选 TF 卡挂载、导致未插 TF 卡机器被写入失效 `STEAM_COMPAT_MOUNTS=/run/media/ %command%` 进而触发 Proton / `pressure-vessel` 容器启动失败的问题。
  - 现仅在真实检测到已挂载 TF 卡/外置盘时才自动开启，并精确写入实际存在的挂载路径（未插 TF 卡时自动关闭，绝不写入死路径）。
- **新增「智能启动（自动匹配并轮换兼容层）」与实时报错日志诊断**：
  - 无需用户再手动逐个切换测试 Proton！点击步骤 3 或快捷方式上的 **「智能启动」**，LinDeck 将共享同一 Steam `compatdata/<AppID>` 前缀，自动通过 `SteamLinuxRuntime_sniper` + 本机已安装的最佳 Proton（内置 `WINE_ENABLE_TIMEOUT_FIX=1` 与 `PROTON_LOG=1`）直接拉起运行。
  - 实时监测前 3.5 秒启动状态：若首个 Proton 异常早退，LinDeck 会**自动抓取日志诊断并自动轮换测试本机其余已安装 Proton（最多 3 个）**，直至成功拉起窗口；若全部受阻则直接展示中文病因诊断与报错日志摘录。
- **真实磁盘 Proton / Sniper 运行时核验与「一键自动修复配置」**：
  - 升级兼容层探测逻辑：核验 `appmanifest_*.acf` `StateFlags` 与磁盘真实 `proton` 可执行文件、新增 `Proton 7.0` 检测与 `Steam Linux Runtime 3.0 (sniper)` 独立体检；未安装运行时时提供 **「一键拉起 Steam 国内满速安装 Proton Experimental / Sniper」** 快捷按钮。
  - 对之前已添加但打不开的旧快捷方式自动体检并标出故障，提供 **「一键自动修复配置」**（自动清除失效 `STEAM_COMPAT_MOUNTS`、补齐 `StartDir` 末尾斜杠、自动切换为本机真实已安装的 Proton、并支持受 120 GB 本体防误删保护的安全前缀重建）；同时增强 Steam 关闭等待逻辑（等待 `steam` 与 `steamwebhelper` 完全退出 + 写入回读校验），杜绝配置被内存覆盖。
- **全新 LinDeck 几何品牌 Logo 与全套桌面/应用图标**：
  - 全面换装全新极简月牙拨钮 `LINDECK` 品牌图标（覆盖 AppImage 图标、KDE 桌面与开始菜单快捷方式、网页图标与侧边栏徽标），并全面焕新 GitHub / GitCode 双端主页自述文档与实机视觉展示。

---

## [v0.8.1] - 2026-12-12

### 重点体验修复（《原神》游戏专区实机反馈优化）
- **新增免浏览器「一键直接下载官方米哈游启动器」**：
  - 解决全新 SteamOS 桌面模式下未装浏览器时，点击官网跳转被系统导向 Discover 商店、卡住第一步的问题。
  - LinDeck 现可直接通过官方接口（`ys-api.mihoyo.com` / `sg-public-api.hoyoverse.com`）逐跳校验 HTTPS-443 白名单域名，直连官方 CDN（`autopatchcn.yuanshen.com` / `download-porter.hoyoverse.com`）下载最新官方 PC 启动器（`.exe`）至 `~/Downloads`，内置实时进度条、下载速度显示、断点续传、已有完整包自动复用与 Windows PE (`MZ`) 文件头校验，下载完成后自动填入步骤 2！
- **拦截 SteamOS Discover 伪浏览器跳转**：
  - 打开官网前主动探测已安装的真实原生/Flatpak 浏览器，若系统仅剩 `firefox-stub` / Discover 占位项，不再静默弹出 Discover，而是明确提醒使用内置一键下载，并新增 **「复制网址」** 快捷按钮。
- **全流程傻瓜式打通（步骤 1 → 2 → 3）**：
  - 步骤 2、通用 Windows 游戏导入与「改目标」弹窗均新增 **「浏览 .exe」** 原生文件选择器（`kdialog`/`zenity`），无需手敲路径；
  - 步骤 2 绑定安装器后，步骤 3 按钮自动变为 **「启动官方安装器」** 并提示安装完成后的切换指引；
  - 扩大已装程序扫描范围（自动覆盖 `~/Games`、`~/HoYoPlay`、TF 卡 `Games`/`HoYoPlay`/`GenshinImpact` 与 `HoYoPlay/games` 子目录）。

---

## [v0.8.0] - 2026-12-12

### 重大新增与核心升级
- **全量分片 Decky 插件国内镜像商店（110+ 款热门与官方商店插件）**：
  - 全量同步并分片镜像 **110+ 款** Decky Loader 热门插件至 GitCode 国内直连源（GitHub 自动兜底），全量附带 `SHA-256` 校验与来源归属清单，**全部插件安装包均支持国内 Wi-Fi 直连高速下载安装**。
  - 新增 **中文外号/别名检索**（搜索「红酒杯」秒出 `Wine Cellar`、搜「WiFi」直达 `LinDeck 助手`、搜「小黄鸭」「风灵月影」精准命中），支持 **「推荐排序 / 热门下载」** 榜单切换，并清晰区分 **「安装直连」与「运行时网络需求」** 标识。
  - 新增 **一键全量更新已装插件**，批量校验部署并仅统一重启 1 次 Decky Loader。
- **英文 Decky 插件一键安全汉化与无损还原**：
  - 内置 **30 套精选简体中文界面词典包**（覆盖 CSS Loader、Audio Loader、TabMaster、Storage Cleaner、Wine Cellar 红酒杯、Decky LSFG-VK、HLTB、PlayTime、MoonDeck、Junk-Store、Fantastic 等热门插件），同时支持随插件商店热更新 `i18n-packs.json`。
  - 采用 **5 路启发式实测自动识别**（准确区分原生中文、Steam 原生词条、已汉化、插件更新后需重新汉化、可一键汉化与纯英文，绝不误覆盖原生中文插件），内置 **JS 词法安全补丁引擎**（严守 RPC 调用、键名、正则与括号平衡校验）。
  - 支持 **「安装英文插件时自动汉化」**（默认开启）、已装列表 **「一键汉化全部英文插件」** 及随时 **「一键无损还原英文原版」**。
- **SteamOS / Steam 更新后 Decky 一键体检与国内镜像无损恢复**：
  - 新增 **7 项免密码（0-root）Decky 深度体检与崩溃取证**：自动排查 `plugin_loader.service` 服务/屏蔽状态、`.cef-enable-remote-debugging` 注入开关、8080/1337 端口冲突、Decky 核心版本与 Steam Beta 频道匹配度、SteamOS 更新防丢失规则、目录权限漂移，以及从 `journalctl` / `webhelper.txt` / 插件日志中自动定位疑似故障插件。
  - 提供 **4 项无损急救操作**（完整保留 `~/homebrew/plugins/`、`settings/`、`data/` 与配置）：
    1. **一键修复服务与 CEF**：免下载 1 秒重建服务单元、补齐 SteamOS 更新保留规则（`/etc/atomic-update.conf.d/lindeck-decky-loader.conf`）并修复权限。
    2. **国内镜像无损修复/升级 Decky（正式版 · 推荐）** 与 **切换抢先测试版（Pre-Release）**：通过 GitCode 国内镜像高速拉取，强制 ELF64 x86_64 魔数 + 常量时间 SHA-256 双重校验，独立显式 `pkexec` 授权（绝不纳入免密白名单）。
    3. **精准停用疑似故障插件** 与 **一键安全模式**：自动快照已启用插件列表至 `.lindeck-safemode.json`，排障完成后一键精确恢复。
- **自研官方「LinDeck 助手」(`LinDeckCompanion`) 游戏模式伴侣插件**：
  - 随本版本上线 LinDeck 官方原生中文 Decky 插件，在游戏模式按下 **`...`** 键即可：
    - **Wi-Fi 热点快切**：秒扫并一键切换已保存/周边 Wi-Fi 热点（含信号强度与当前连接状态），无需切出游戏或层层翻找系统设置。
    - **游戏模组一键开关**：通过统一共享注册表与文件锁（`registry.json` + `registry.lock`）实时同步桌面端已安装的游戏模组，按游戏直接启用/停用模组（内置运行中游戏保护）。
- **傻瓜式桌面「模组管理」（Mod Manager）**：
  - 左侧导航新增 **「模组管理」**，内置 **46 款热门 Steam Deck 游戏画像**（黑神话：悟空、赛博朋克 2077、星露谷物语、博德之门 3、艾尔登法环、怪猎荒野/崛起/世界、生化危机系列、幻兽帕鲁、剑星、老滚/辐射、小丑牌、空洞骑士等）及未知游戏动态引擎探测（UE4/5、Unity/BepInEx、RE 引擎、Creation、SMAPI、LSPK 等）。
  - 自动扫描 `~/Downloads` 候选模组包，支持免解压快速识别（`.zip` / `.7z` / `.rar` / `.tar.*` / 散装文件与文件夹）、智能剥离套娃目录与重复 `~mods`/`Data` 嵌套、危险 `.exe` 与 FOMOD 风险预警。
  - 采用 **隔离暂存 + 同盘硬链接 / 跨盘原子复制 + 原版游戏文件不可变自动备份** 机制，支持多模组覆盖冲突优先级上下调整、运行中进程防写保护、停用/卸载自动无损还原原版文件。
  - 自动检测 `dinput8` / `winhttp` / `version` / `dwmapi` 等 Proxy DLL，一键生成并复制 `WINEDLLOVERRIDES` 与 `-fileopenlog` 启动项，只读核验 Steam `localconfig.vdf` 配置状态；内置 **「去哪找模组」** 专栏（已装游戏 Steam 创意工坊一键直达 + 合规社区指引）。
- **可扩展「游戏专区」+《原神》国服官服一键合规配置与手柄映射**：
  - 左侧导航新增 **「游戏专区」**，首期重点打造 **《原神》（国服官服首选）** 官方合规游玩引导，同时支持 **《云·原神》零空间快捷方式**、国际服引导、B 服原生兼容现状如实说明，以及《绝区零》/《崩坏：星穹铁道》/《鸣潮》兼容状态矩阵（严格坚持官方方案，零反作弊绕过/零第三方破解）。
  - 内置内置 SSD / microSD 卡 **140 GB 空间自动核验**、Proton `compatdata` 误删陷阱红字预警与外置 Wine `Z:\` 安装路径一键复制。
  - 无损读写二进制 `shortcuts.vdf` 与文本 `config.vdf`（写入前自动 `.lindeck.bak` 备份与安全退出/重启 Steam），一键完成非 Steam 游戏注册、自动绑定 Proton / GE-Proton、自动注入 `STEAM_COMPAT_MOUNTS=/run/media/ %command%` TF 卡挂载与 `AllowDesktopConfig=0` 手柄模式，支持 **安装器 `.exe` → `launcher.exe` / `YuanShen.exe` 两阶段无缝切换目标（保留原 AppID 与 Proton 前缀）**、一键生成桌面与开始菜单 `steam://rungameid/` 图标，并附带通用 Windows `.exe` 一键导入入口。
  - 同步将 `Proton 10.0`（`3658110`）与 `Proton 11.0`（`4628710`）纳入存储清理受保护运行时白名单。

---

## [v0.7.1] - 2026-12-12

### 新增与优化
- **一键开启 Decky 插件免密管理（Polkit 最小权限白名单）**：
  - 在「游戏模式与插件 → 热门插件商店」顶部状态栏新增 **「开启免密安装」** 快捷按钮，在「已装管理与小黄鸭 → Decky Loader 控制条」新增 **「插件免密管理」** 专属控制面板。
  - **仅需输入最后 1 次密码**：通过 Linux 原生 Polkit 最小权限白名单，在可写 `/etc` 目录部署 `root:root` 只读受限脚本（`/etc/lindeck/decky-plugin-op.sh`）与规则（`/etc/polkit-1/rules.d/49-lindeck-decky.rules`，严格限定本机活跃桌面会话的当前用户、目标 `root` 与固定脚本路径），**绝不修改 SteamOS 只读根分区 `/usr`**。
  - 开启后，**安装商店插件、导入本地 `.zip`、启用/停用插件、卸载插件、以及启动/暂停/重启 `plugin_loader.service` 服务**全部一键直达，再也不重复弹出密码授权框。
  - 自动写入 SteamOS 3.6+ 更新保留清单（`/etc/atomic-update.conf.d/lindeck-polkit.conf`），SteamOS 系统升级后免密授权自动延续。
  - 每次运行前严格校验受限脚本属主（`uid=0`）、防写权限与 SHA-256 哈希，且支持随时一键 **「关闭免密」**（自动撤销规则并彻底清理 `/etc` 下的相关文件，全程记录本地 SQLite 审计日志）。

---

## [v0.7.0] - 2026-12-12

### 新增与优化
- **桌面快捷方式 & 开始菜单图标**：
  - 设置页新增「桌面快捷方式与开始菜单图标」管理卡片，一键创建或刷新 LinDeck 高清桌面图标（`~/Desktop/LinDeck.desktop`）与开始菜单入口（`~/.local/share/applications/lindeck.desktop`），自动设置可执行权限并尝试写入 KDE/GIO 信任标记。
  - 自更新原子替换 `$APPIMAGE` 后自动检测并保活刷新已有桌面快捷方式，防止更新后图标路径失效。
  - 文件管理器右键 `.AppImage` 与 `.sh` 文件新增 **「发送到桌面快捷方式」**，自动赋权并在桌面生成可双击启动的 `.desktop` 快捷方式。
- **正式中文更新日志体系**：
  - 建立根目录 `CHANGELOG.md` 与 `scripts/extract_changelog.py`，发版流水线按 Tag 自动提取对应版本的中文更新日志并同步至 GitHub Release 与 GitCode Release。
  - 软件顶部更新横幅新增 **「更新日志」** 弹窗，设置页更新卡片完整展示中文更新日志，升级前即可一目了然。
- **插帧专区聚焦「小黄鸭 (`Decky LSFG-VK` v2.0)」**：
  - 移除多余的 `Decky-Framegen`（OptiScaler）入口，插帧专区全面聚焦正版小黄鸭 `Decky LSFG-VK` v2.0 体验。
  - 自动检测 Steam 正版 `Lossless Scaling (993090)` 的 `lsfg-vk` 测试分支与 `lsfg-vk.dll` 核心文件，识别并清理旧版 v1 残留文件（`~/lsfg`、`liblsfg-vk.so`、`VkLayer_LS_frame_generation.json`）。
  - 支持零密码一键离线部署插件内置的 `lsfg-vk-2.0.0` Vulkan 底层并自动写入 `~/.config/lsfg-vk/conf.toml`，游戏模式按 `...` 即可一键开关补帧，告别旧版手填 `~/lsfg %command%`。
- **国内 Decky 插件镜像库大扩充（38 款 2025–2026 热门开源插件）**：
  - 重新梳理为「玩法与补帧」「美化、音乐与库」「性能、屏幕与存储」「传文件、音频与实用」四大分类，大幅扩充收录 **CheatDeck（风灵月影修改器）**、**Reroll（离线内存修改器）**、**Decky Guide（游民星空中文攻略）**、**Decky Music（QQ/网易云音乐）**、**Decky-LLM-Translator（大模型截屏翻译）**、**TabMaster**、**Deck Shelves**、**ThemeDeck**、**DeckyFontPicker**、**Audio Loader**、**Volume Mixer**、**DeckMTP**、**Friendeck**、**MoonDeck**、**WiFi Locker**、**PlayTime**、**Game Sync**、**Decky Ludusavi**、**Decky-Clipper**、**SimpleDeckyTDP**、**MangoPeel**、**MuraDeck**、**MagicPods**、**AutoSuspend**、**AutoFlatpaks**、**Web Browser** 等热门活跃开源插件。
  - 为每款插件诚实标注 **`🟢 国内直连可用`** / **`🟡 商店需外网`** / **`🔴 运行需外网`** 运行时网络分级角标与简明说明，并在插件商店筛选栏提供 **「仅看国内直连」** 一键开关。
  - 全面校正 `MagicBlack`、`Animation Changer`、`Bluetooth`、`ProtonDB Badges`、`HLTB for Deck`、`Pause Games`、`PowerTools` 等 7 项上游仓库与开源协议归属，并为 `Decky LSFG-VK` 内嵌的未修改 `lsfg-vk 2.0.0` 补充清晰的非商业署名说明。
- **Steam 卡登录急救增强**：
  - 新增「已卡在 Steam 转圈界面进不了桌面？3 步脱困指南」与 SSH 隔空逃生提示（断网切离线模式、外接键盘切 TTY 拉起 Plasma、`ssh` 远程执行 `steamos-session-select plasma`）。

---

## [v0.6.0] - 2026-12-12

### 新增与优化
- **游戏模式与 Decky 插件中心**：
  - 新增「游戏模式与插件」专属视图，支持一键检测 Decky Loader 运行状态、查看/启停/卸载已装插件，以及导入本地 `.zip` 插件包（内置 Zip-Slip 与符号链接安全拦截）。
  - 上线精选开源 Decky 插件双源镜像商店（GitCode 国内直连镜像优先、GitHub 兜底，全量 `PLUGINS_SHA256SUMS.txt` 校验与 `ATTRIBUTION.md` 开源归属清单）与每周自动同步流水线。
- **Steam 国内直连卡登录急救工具箱**：
  - 提供一键排查 Steam 连接与 DNS/代理残留、安全清理 Steam 登录状态缓存、恢复系统网络配置等急救方案，全量记录本地 SQLite 审计日志。
- **补帧环境检测与引导**：
  - 初版上线游戏补帧环境状态扫描与小黄鸭插件安装引导。
- **修复**：
  - 修复 Linux 端 `toggle_decky_plugin` 回退路径中 `enabled` 参数传递问题。

---

## [v0.5.0] - 2026-12-12

### 新增与优化
- **完整硬件规格面板（Hardware Spec Sheet）**：
  - 系统总览新增深度硬件信息抽屉，原生采集并展示 APU/CPU 规格、显卡与驱动、内存、屏幕面板、NVMe/microSD 存储健康、BIOS 与 SteamOS 版本。
- **类 Windows 压缩包在线预览与解压/打包**：
  - 文件管理器支持无需切出即可预览 `.zip` / `.tar.*` / `.7z` 归档目录结构（带路径穿越安全校验）、一键解压到当前或指定目录，以及多选右键打包压缩。
- **详细文件属性弹窗**：
  - 右键「属性」新增完整路径、占用大小、Unix 权限、时间戳与文件类别信息查看。

---

## [v0.4.0] - 2026-12-12

### 新增与修复
- **SteamOS AppImage 宿主机环境隔离全链路修复（`core::host_cmd`）**：
  - 调用宿主机命令时自动剥离 AppImage 注入的 `LD_LIBRARY_PATH` / `LD_PRELOAD` / `QT_PLUGIN_PATH` / `GTK_PATH` / `APPDIR` / `OPENSSL_CONF` 等环境变量，修复 SteamOS（Arch 系）下调用系统二进制库冲突、电池循环数桩值与网络探测异常。
- **内置类 Windows 11 文件管理器**：
  - 映射 `C: 用户主盘 (内置 SSD)` 与 `D:/E: microSD` 虚拟盘符，支持面包屑导航、前进/后退、新建文件夹、F2 重命名、多选复制/剪切/粘贴（支持跨盘安全移动）、标准 Freedesktop XDG 回收站，以及 64 KB 文本/配置文件只读预览抽屉。
- **存储感知（Storage Sense）重构**：
  - 分盘展示 6 段空间比例堆积条（游戏本体 / 着色器缓存 / Proton 前缀 / 可回收缓存与残留 / 其他已用 / 剩余空间），新增「一键清理全部孤立 Proton 前缀」与「一键清空全部系统/Flatpak 缓存」（含明细二次确认与运行时进程保护）。
- **发版流水线同步 GitCode**：
  - 修复 CI 条件判断，自动将构建产物 `AppImage` 与 `SHA256SUMS.txt` 同步至 GitCode 国内镜像源。

---

## [v0.3.0] - 2026-12-12

### 新增与优化
- **智能双源校验自更新**：
  - 新增 GitCode 国内直连源（`--noproxy '*'`）与 GitHub 国际源并行测速择优更新机制。
  - 下载全链路强制 HTTPS-443、逐跳域名白名单、`SHA256SUMS.txt` 常量时间 SHA-256 校验与 ELF 魔数 `7f454c46` 校验，验证通过后原子替换 `$APPIMAGE` 并重启。
  - 新增 `scripts/sync_gitcode_release.py` 自动对接 GitCode Release API v5。

---

## [v0.2.0] - 2026-12-12

### 新增与优化
- **类 Windows 极速文件检索与 Steam Proton 存档直达**：
  - 新增快速文件搜索、Steam 游戏安装目录与 Proton 模拟 `C:\users\steamuser\` 存档快捷定位，支持一键唤起 Dolphin 高亮显示。
- **`.AppImage` 一键安全赋权与启动**：
  - 支持在界面内一键为本地 `.AppImage` 添加用户可执行权限（`chmod u+x`）并直接运行，告别终端命令。

---

## [v0.1.0] - 2026-12-11

### 首个版本发布
- **LinDeck 桌面系统控制中心正式发布**：
  - 采用单文件便携 `x86_64.AppImage` 分发（基于 `ubuntu-22.04` / glibc 2.35 构建，兼容 SteamOS 3.5+ 与主流桌面 Linux）。
  - 数据持久化至 `$XDG_DATA_HOME/lindeck/lindeck.db`（SQLite WAL），绝不写入 SteamOS 只读根分区 `/usr`。
- **首批核心模块**：
  - **系统总览**：纯 Rust `/proc` + `/sys` 实时 CPU / 内存 / APU 温度 / 风扇 / 电池 / 磁盘遥测、SSH（`sshd`）白名单 `pkexec` 一键启停、临时防休眠（`systemd-inhibit`）与 Bento 自定义快捷卡片。
  - **存储管理**：Steam 多库解析与游戏空间排行、单游戏着色器缓存清理与物理块设备视图。
  - **网络诊断**：国内直连与海外/代理出口双通道隔离公网 IP 监测、代理分流核心识别、免 root 连续 Ping SVG 抖动图、逐跳路由追踪、零写盘并发测速与端口监听视图。
  - **本地可审计与外观**：全量关键操作写入 SQLite 审计日志，内置深/浅/跟随系统主题与 3 套暗色玻璃底调。
