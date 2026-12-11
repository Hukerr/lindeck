# LinDeck

面向 **SteamOS 3.5+（Steam Deck 桌面模式 / KDE Plasma）** 与通用桌面 Linux（x86_64）的轻量、统一、本地可审计原生系统控制中心。

- **分发形态**：单文件便携 `x86_64.AppImage`（在 `ubuntu-22.04` / glibc 2.35 环境下构建，兼容 SteamOS 3.5+ 与主流桌面 Linux）。
- **持久化策略**：配置、Bento 快捷卡片与操作审计日志均写入 `$XDG_DATA_HOME/lindeck/lindeck.db`（SQLite WAL），**绝不写入 SteamOS 只读根分区 `/usr`**，免疫系统更新。
- **当前版本**：`v0.2.0`（SteamOS / 桌面模式控制中心 + Windows 习惯文件速找，非桌面/游戏模式插件暂缓于后续规划）。

---

## v0.2.0 核心能力（桌面模式）

1. **系统总览与桌面快捷控制**
   - `/proc` + `/sys` 实时 CPU / 内存 / 内置盘与 `/run/media/*` microSD 容量遥测。
   - `/sys/class/hwmon`（Steam Deck APU 温度、风扇 RPM、功耗）与 `/sys/class/power_supply/BAT*`（电量、充放电状态、电池健康度、循环次数、充电上限）。
   - **SSH（`sshd`）一键启停**（严格白名单固定参数 `pkexec`，点击时才显式授权，绝不静默提权）。
   - **临时防休眠（`systemd-inhibit`）**（管道托管子进程，退出 LinDeck 即自动释放锁）。
   - **Bento 自定义快捷卡片**：一键打开目录或启动本地 `.AppImage` / `.desktop` / 可执行脚本。
2. **文件速找（Windows 习惯文件助手）**
   - **Windows 视角常用位置直达**：把 Linux 路径翻译成常用中文入口（下载、桌面、用户主目录、文档、microSD/外置盘当 D/E 盘、Steam 游戏安装目录、Steam 截图目录、Discover/Flatpak 应用数据），一键打开或复制真实路径。
   - **类 Everything 极速文件搜索**：支持按文件名、盘符范围、文件类型（`AppImage` / 游戏存档 / 压缩包 / 图片 / 视频 / 文档 / >100MB 大文件）及是否包含 Linux 隐藏点文件快速检索。
   - **KDE Dolphin 精准高亮定位**：点击「定位文件」优先调用 `dolphin --select <文件>` 直接选中目标文件（与 Windows「打开文件所在位置」一致），并支持对下载的 `.AppImage` 一键安全赋予执行权限（`u+x`）并启动。
   - **Steam 游戏目录 & Proton 模拟 C 盘存档速查**：自动把数字 AppID 映射成游戏真名，一键直达游戏本体安装目录与 Proton 模拟 Windows `C:\Users\steamuser\` 存档目录。
3. **存储分析与 Steam 专项清理**
   - 挂载卷（含 SteamOS `/` 只读标识）与 `lsblk` 物理存储设备（NVMe / microSD / USB）展示。
   - 自动解析内置盘 + microSD 多库 `libraryfolders.vdf` 与 `appmanifest_*.acf`，将 AppID 映射为游戏真名。
   - 统计每个游戏的 `shadercache` 与 `compatdata` 体积，**重点标出已卸载游戏的孤立 Proton 前缀**并保护 Proton / Steam Linux Runtime 组件。
   - 严格路径白名单 + 符号链接防逃逸校验，支持 `~/.cache`（Mesa 着色器、KDE 缩略图等）与 `~/.var/app/*/cache` Flatpak 缓存清理。
4. **网络与双通道分流诊断**
   - **双通道隔离公网 IP 监控**：国内直连（`--noproxy '*'` 仅查国内 HTTPS-443 白名单）与海外/代理出口（仅查海外白名单），**严禁跨区回退**。
   - 自动识别 `tun0` / `wg` / `tailscale` 接口与 `mihomo` / `sing-box` 等代理核心分流状态。
   - 免 root 连续 Ping 实时 SVG 抖动图、逐跳 TTL 路由追踪（`ping -4 -n -c 1 -t <ttl>`）、4 流并发零写盘 HTTPS 测速（`-o /dev/null`）、`nmcli` 网卡/DNS 与 `ss -tulpnH` 监听端口视图。
5. **本地操作审计与 Liquid Glass 外观**
   - 所有清理、开关切换、`.AppImage` 赋权、测速与配置修改全量落盘 SQLite WAL 审计日志，支持分类筛选与 JSON 导出。
   - 支持深色 / 浅色 / 跟随系统与 3 套暗色玻璃底调（`Dusk` / `Titanium` / `Warm`），支持 KDE SNI 系统托盘（无托盘或 Gamescope 环境下自动优雅降级为关窗退出）。

---

## Steam Deck 桌面模式快速上手

1. 从 [Releases](https://github.com/Hukerr/lindeck/releases) 下载最新 `LinDeck-0.2.0-x86_64.AppImage` 与 `SHA256SUMS.txt`。
2. 校验完整性并赋予执行权限：
   ```bash
   sha256sum -c SHA256SUMS.txt
   chmod +x LinDeck-0.2.0-x86_64.AppImage
   ./LinDeck-0.2.0-x86_64.AppImage
   ```
3. 也可直接将 AppImage 放入 `~/Applications/` 并在 Dolphin 中双击运行。

---

## 架构与安全红线

- `src-tauri/src/core/` 为纯 Rust 核心层，**严禁依赖 `tauri::`**，核心解析逻辑跨平台可测（`cargo test --lib`）。
- 绝不修改 SteamOS 只读根分区 `/usr`；特权操作仅走白名单固定参数 `pkexec`，绝不拼接 shell。
- 所有 `kv_store` 反序列化结构体均带 `#[serde(default)]`，保证跨版本向前/向后兼容。
- 后台守护原语（`core::daemon::ParkedDaemon`）默认关闭且禁用时 `Condvar` 零唤醒挂起。

---

## 本地开发与校验

```bash
pnpm install
pnpm check
pnpm build
cd src-tauri && cargo test --lib
```
