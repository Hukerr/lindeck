# 原神跑图助手 0.5.0 开发交接

2026-12-18 · LinDeck 桌面端 0.9.19 · Decky 插件 0.5.0 · 功能提交 `727eba0`

**接手后先验证 Steam Deck 上的断点恢复。** 当前有本地测试包，尚未在掌机实测这一版，未发布。玩家希望看右上角提示就能走完路线，中途去做任务，再回来能找到上次停留的位置和正在做的动作。历史开箱识别暂不做。

## 从哪里接手

在分支 `codex/genshin-atlas` 继续。本地 `main` 的基线为 `06b4d0b`（`v0.9.19`），当时内置的插件为 0.2.0。以下四次功能提交相互依赖，合并时应保留完整改动。

| 提交 | 内容 |
|---|---|
| `f41a98c` | 区域地图、本机视觉定位和自动切点 |
| `d798a43` | 就近连跑、纠错和离线恢复 |
| `dbf919c` | 全境一条龙、地段划分和攻略来源 |
| `727eba0` | 蒙德与璃月攻略跟跑、动作断点、浮窗和桌面安装入口 |

本机安装包在 `decky-genshin/out/LinDeckGenshinRoutes-0.5.0.zip`，模拟浮窗预览在 `decky-genshin/out/guide-0.5.0.png`。两者均由 Git 忽略。换机器后按文末步骤重新打包。

## 掌机验收顺序

1. **保留原进度。** 备份 Decky 为该插件分配的设置目录中的 `progress.json`，实际路径由 `DECKY_PLUGIN_SETTINGS_DIR` 决定。各游戏账号共用本机记录，重置本线会清除其他路线里相同 ID 的收集标记。优先选择尚未走过的目标测试。
2. **安装与进入。** 在 LinDeck 桌面端选择「游戏模式与插件 → 导入本地 .zip」。安装会重启 Decky。进入游戏模式，从 Steam 启动原神，按「…」打开小插头和「原神跑图助手」。升级可能保留原来的地图，需在「收集地图」选「蒙德攻略跟跑」或「璃月攻略跟跑」。
3. **先跑手动模式。** 只开「游戏内悬浮路线」，验证右上角浮窗不遮队伍栏。「完成这一步」推进途经动作，「确认完成」记录目标。「范围」选单段只跑该段。选「精选连跑」后用「从这段接着跑」可跨段继续。
4. **再测视觉导航。** 小地图固定北向上，点「按路线出发」，关闭侧栏。开侧栏、校准或失去定位时应暂停自动推进。退出游戏再进需要重新开启视觉导航。定位失败时保留文字和手动切步。

| 要验证的场景 | 操作与通过条件 |
|---|---|
| 誓言岬两次升空 | 送回三只仙灵，第一次升空越过蓝门去取箱 5。取完箱 6 后回到风场，箱 7 才提示穿门去马斯克礁。传送阶段不显示跨海直行箭头。 |
| 中断后续跑 | 在箱 7 的「第二次升空」和「穿过空中传送门」之间离开。分别试主动暂停和直接走远。换图、退出再进，选「从最近断点继续」，应恢复到进门这一步。已有可靠坐标时地图显示粉色小旗，偏航后坐标不应跟着玩家跑远。 |
| 璃月上下层 | 保留默认「复杂目标等我确认」。望舒客栈核对屋脊、楼梯下木梁和南桥桥底，石门核对锚点旁的瞭望台。平面位置接近不能直接记为已收集。 |
| 同地多次操作 | 望舒客栈的丹迪挑战 460–462 应分别确认。庆云顶岩神瞳 99 应能在第二只石鹤处暂停并恢复，已开风场时可手动跳过前置动作。 |
| 共享进度与离线 | 在精选连跑确认珠钿舫岩神瞳，再切到独立岩神瞳段查看该标记。关闭联网并切到无缓存区域，应仍能看简图和文字。 |

记录异常时写下插件版本、显示分辨率、路线和范围、目标编号、当前步骤、浮窗提示和复现操作。提供截图前遮住 UID 和账号。未验证的重点还有 Gamescope 取帧、背键事件、休眠唤醒和其他浮窗共存。

## 路线覆盖与下一批工作

| 攻略跟跑 | 段数 | 地图目标 | 详解 | 仅按图排序 | 神瞳 |
|---|---:|---:|---:|---:|---:|
| 蒙德 | 39 | 575 | 101 | 474 | 风神瞳 65 |
| 璃月 | 54 | 242 | 126 | 116 | 岩神瞳 131 |
| 合计 | 93 | 817 | 227 | 590 | 196 |

按米游社地图 ID 去重。一个箱子可能要送回多只仙灵，攻略编号、地图目标数和成就计数不能互换。全境「一条龙」另有蒙德 968、璃月 1,757 个标记，适合补漏。现有精选路线尚未覆盖两地全部收集内容。

- **先补复杂动作。** 蒙德从[达达乌帕谷 P3–7](VALLEY.md)的多仙灵与剑冢封印开始。再核对[千风神殿 P13](MONDSTADT.md)缺失的 134、135 号和风龙废墟塔内重叠点。P1 主线及后续补充分集尚未编入。
- **璃月优先核对高差和前置任务。** [岩神瞳攻略](https://www.bilibili.com/video/BV1Df4y1i7jB/) P2、11、18、19、20、32 共 15 个目标有详解，余下 116 个按图排序。核对[璃月港与望舒客栈](HARBOR.md)的船位、室内与楼层，以及[沉玉谷未确认清单](LIYUE.md)里的任务奖励和重叠点。
- **补录方法。** 对照原片中的地标、计数变化、解说和[米游社点位](ATLAS.md)。写能直接执行的简短提示，保留视频编号 `bvid`、分集 `page` 和核实动作的参考秒数 `t`。只有片头图时省略 `t`，界面据此区分详解与按图。无法确定地图 ID 时留下缺号和原因。插件无需播放视频，仓库只收录整理后的数据与说明。

## 代码与存档

### 路线数据入口

| 来源 | 对应文件 |
|---|---|
| [蒙德攻略](https://www.bilibili.com/video/BV1cE4m197fY/) | P2 [誓言岬](src/cape.json)，P3–7 [达达乌帕谷](src/valley.json)，P8、15 [海滩与无人岛](src/islands.json)，P9–12、23–24 [风起地与蒙德城](src/mondstadt.json)，P13–14、16–22 [坠星山谷](src/starfell.json)，P25–32 [苍风高地](src/highlands.json)，P33–40 [明冠山地与地灵龛](src/crown.json) |
| [璃月宝箱](https://www.bilibili.com/video/BV1Ah41117hc/)与[沉玉谷](https://www.bilibili.com/video/BV13A4m1j7d8/) | [harbor.json](src/harbor.json) 记录璃月港、望舒客栈 53 个目标，[liyue.json](src/liyue.json) 记录沉玉谷 58 个目标。两个系列的分集号分别计数。 |
| [岩神瞳](https://www.bilibili.com/video/BV1Df4y1i7jB/) | [oculiOrder.json](src/oculiOrder.json) 保存攻略编号与地图 ID 的对应关系，[oculiTips.json](src/oculiTips.json) 按地图 ID 补充动作。精校已有神瞳时在后者补录，避免重复添加目标。 |

上次分析的临时素材仍在本机 `src-tauri/target/mdly-analysis-*`，自动审批拦截了目录清理。该目录已被 Git 忽略，构建和测试均不依赖其中的文件。

### 运行逻辑

| 入口 | 维护要点 |
|---|---|
| [index.tsx](src/index.tsx)、[courses.ts](src/courses.ts) | 组装路线。蒙德按分集排序，璃月将港口、沉玉谷和岩神瞳串联。`joinLiyue` 在精选连跑中穿插 5 个岩神瞳，独立章节保留各自起点。改顺序时同步检查前后两站的提示。 |
| [planner.ts](src/planner.ts)、[cape.json](src/cape.json) | 章节 `id` 需稳定，`anchor` 和目标 `id` 必须属于本国地图。重复或错误 ID 会导致路线构建失败。`no` 用于显示，`via` 按序记录中途动作，`finish` 可指定仙灵归座等终点。传送和穿门分别用 `teleport`、`portal`。 |
| [guide.ts](src/guide.ts)、[journey.ts](src/journey.ts)、[checkpoints.ts](src/checkpoints.ts) | 控制会话、收集状态和断点。只有攻略跟跑按动作存断点，原有全境与单项路线按目标续跑。 |
| [tracking.ts](src/tracking.ts)、[vision.ts](src/vision.ts)、[heading.ts](src/heading.ts)、[capture.py](capture.py) | 从 Gamescope 画面裁出小地图，在本机估算平面位置与朝向。小地图无法区分所有高度和楼层。不要读取游戏内存、查询账号、模拟按键或自动移动角色。 |
| [hud.ts](src/hud.ts)、[AtlasMap.tsx](src/AtlasMap.tsx)、[overlay.py](overlay.py)、[main.py](main.py) | 浮窗、侧栏地图、取帧和存档接口。底图请求按公开路线选区。玩家坐标只在本机使用，取景画面不落盘、不上传。 |

**续跑分两步。** 先按 `ledger.cursor` 找到该路线下一个未完成目标，跳过已确认和待核标记，再按路线 ID、目标 ID 与 `via` 恢复动作。整条路线与单段共享收集标记，各有自己的断点。跨路线恢复断点会停止原视觉会话，需要重新点「按路线出发」。自动到点只记待核。主动确认才算已收集。

**位置有采样间隔。** 暂停会冻结推进并保留之前的可靠位置。稳定至少 3 帧且持续 550 毫秒后才可记录位置，同一步常规更新还需间隔至少 5 秒并移动至少 8 个地图坐标单位。没有可靠坐标时仍可按步骤继续。断点最多保留 128 条路线的最新记录和最近 10 个步骤。目标坐标、显示编号或途经步骤签名变化时，旧动作序号回到该目标开头。

## 构建、验证与发布边界

功能提交 `727eba0` 的本地结果为 Node 95 项、Python 53 项、Rust 330 项通过。插件类型检查、桌面端检查和前端构建通过。已核对本地 Rust 调试构建嵌入的 ZIP 与独立包字节一致。Linux AppImage 和掌机实测另行验收。

从仓库根目录执行以下命令。Windows 可将 `python3` 换成 `python`。构建后不启动应用。

```sh
pnpm install --frozen-lockfile
cd decky-genshin
pnpm install --frozen-lockfile
pnpm run typecheck
node --experimental-strip-types --test tests/*.test.mjs
python3 -m unittest discover -s tests
python3 package_plugin.py --build --verify
cd ..
pnpm check
pnpm build
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib
```

- 修改点位后检查 [courses.test.mjs](tests/courses.test.mjs) 中的数量、唯一性和衔接断言。修改续跑逻辑时优先看 [checkpoints.test.mjs](tests/checkpoints.test.mjs)、[guide.test.mjs](tests/guide.test.mjs) 和 [hud.test.mjs](tests/hud.test.mjs)。
- **先打插件包再构建桌面端。** [build.rs](../src-tauri/build.rs) 在缺包时仍能生成不含插件的构建。升级插件版本时同步检查 [plugin.json](plugin.json)、[package.json](package.json)、[build.rs](../src-tauri/build.rs)、[commands.rs](../src-tauri/src/commands.rs) 和[安装组件](../src/lib/components/GenshinRoutesPlugin.svelte)。
- 此次本地 ZIP 为 226,881 字节，含 7 个运行文件。SHA-256 为 `a9e4396baf659dc4e60f6a453760318b967767d20d3cc3d71f6bff70bb3deacc`。该值只用于核对此次产物。
- [发布工作流](../.github/workflows/ci-release.yml) 校验桌面端版本标签和编译产物里的插件包。插件版本与宿主版本独立。本次仅本地交接，未推送、未打标签，等用户明确要求再发布。
