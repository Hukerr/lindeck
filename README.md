# LinDeck

面向 **SteamOS 3.5+（Steam Deck 桌面模式 / KDE Plasma）** 与通用桌面 Linux（x86_64）的轻量、统一、本地可审计原生系统控制中心。

- **分发形态**：单文件便携 `x86_64.AppImage`（在 `ubuntu-22.04` / glibc 2.35 环境下构建，兼容 SteamOS 3.5+ 与主流桌面 Linux）。
- **持久化策略**：配置、Bento 快捷卡片与操作审计日志均写入 `$XDG_DATA_HOME/lindeck/lindeck.db`（SQLite WAL），**绝不写入 SteamOS 只读根分区 `/usr`**，免疫系统更新。
- **当前版本**：`v0.4.0`（内置类 Windows 11 资源管理器 + 存储感知与一键批量清理 + SteamOS AppImage 环境隔离全链路修复）。

---

## v0.4.0 核心能力（桌面模式）

1. **系统总览与桌面快捷控制**
   - `/proc` + `/sys` 实时 CPU / 内存 / 内置盘与 `/run/media/*` microSD 容量遥测，并清晰标注 **「设备本次开机」** 时长。
   - `/sys/class/hwmon`（Steam Deck APU 温度、风扇 RPM、功耗）与 `/sys/class/power_supply/BAT*`（自动忽略蓝牙外设电量与 Steam Deck EC 桩值 `0 次循环`，展示真实电量、健康度、实时 Wh 能量与功耗）。
   - **SSH（`sshd`）一键启停**（严格白名单固定参数 `pkexec`，点击时才显式授权，绝不静默提权）。
   - **临时防休眠（`systemd-inhibit`）**（管道托管子进程，退出 LinDeck 即自动释放锁）。
   - **Bento 自定义快捷卡片**：一键打开目录或启动本地 `.AppImage` / `.desktop` / 可执行脚本。
2. **文件管理（内置类 Windows 资源管理器）**
   - **应用内原生浏览与虚拟盘符**：自动将用户主目录映射为 `C: 用户主盘 (内置 SSD)`、将 `/run/media/*` 映射为 `D:/E: microSD / 外置盘`，搭配 Windows 风格可点击面包屑地址栏与前进/后退/上一级导航。
   - **完整安全文件操作**：支持新建文件夹、F2 重命名、多选复制/剪切/粘贴（含 SSD ↔ microSD 跨文件系统复制移动与自动重名保护 `file (1).ext`）、移入标准 Freedesktop XDG 回收站（写 `.trashinfo`，拒绝直接操作 `/`、`/usr`、`/etc`、`$HOME` 等受保护路径），并全量写入 SQLite 操作审计。
   - **内置文本/配置只读预览抽屉**：无需切出即可预览 `.ini` / `.cfg` / `.toml` / `.json` / `.md` / `.desktop` / `.sh` / `.vdf` / `.acf` 等常见配置与存档脚本（上限 64 KB，自动拦截二进制文件）。
   - **极速检索、AppImage 赋权与 Steam 存档直达**：集成类 Everything 快速搜索、Steam 游戏本体与 Proton 模拟 `C:\users\steamuser\` 存档快捷跳转、`.AppImage` 一键安全赋予执行权限（`u+x`）并启动，以及按需调用 KDE Dolphin 高亮定位。
3. **存储感知与 Steam 空间管理**
   - **Windows 存储感知风格全景条**：按内置 SSD（`/home`）与 microSD 分盘呈现 6 段比例堆积条（游戏本体 / 着色器缓存 / Proton 前缀 / 可安全回收孤立残留与缓存 / 其他已用 / 剩余空间）。
   - **游戏空间排行**：自动解析多库 `libraryfolders.vdf` 与 `appmanifest_*.acf`，汇总每款已安装游戏的本体 + 跨盘 `shadercache` + `compatdata` 总占用，支持一键清理单游戏着色器与定位安装目录。
   - **一键批量安全清理**：提供 **「一键清理全部孤立 Proton 前缀」** 与 **「一键清空全部系统/Flatpak 缓存」**，带可滚动明细清单二次确认弹窗；全部路径经由符号链接防逃逸、白名单与 Steam/Proton 运行时保护校验。
   - **物理硬件与分区视图**：`lsblk`（叠加纯 Rust `/sys/block` 兜底解析）展示 NVMe / microSD / USB 设备及 SteamOS `/` 只读标识。
4. **网络与双通道分流诊断**
   - **双通道隔离公网 IP 监控**：国内直连（`--noproxy '*'` 仅查国内 HTTPS-443 白名单，含 `ipip.net` / 百度 / `useragentinfo` / `ipw.cn`）与海外/代理出口（仅查海外白名单，含 `ip.sb` / `ipapi.co` / `ifconfig.co` / `ipify`），**严禁跨区回退**。
   - 自动识别 `tun0` / `wg` / `tailscale` 接口与 `mihomo` / `sing-box` 等代理核心分流状态。
   - 免 root 连续 Ping 实时 SVG 抖动图、逐跳 TTL 路由追踪（`ping -4 -n -c 1 -t <ttl>`）、4 流并发零写盘 HTTPS 测速（`-o /dev/null`）、`nmcli` 网卡/DNS 与 `ss -tulpnH` 监听端口视图。
5. **SteamOS AppImage 环境隔离 + 智能双源校验自更新 & 本地审计**
   - **宿主机命令环境隔离（`core::host_cmd`）**：所有子进程调用（`curl` / `ping` / `nmcli` / `ss` / `lsblk` / `systemctl` / `pkexec` / `systemd-inhibit` / `dolphin` / `xdg-open` / 自更新重启）自动剥离 AppImage 注入的 `LD_LIBRARY_PATH` / `LD_PRELOAD` / `QT_PLUGIN_PATH` / `GTK_PATH` / `APPDIR` / `OPENSSL_CONF` 等变量并按需恢复 `ORIG_LD_LIBRARY_PATH`，避免 Ubuntu 22.04 打包库污染 Arch 系 SteamOS 宿主机二进制。
   - **智能双源并行测速择优更新**：自动并行探测 **GitCode 国内直连源（`--noproxy '*'`）** 与 **GitHub 国际源**，择优下载并执行强制 HTTPS-443、逐跳域名白名单、`SHA256SUMS.txt` 常量时间 SHA-256（`subtle`）与 ELF 魔数 `7f454c46` 校验后原子替换 `$APPIMAGE` 重启。
   - 所有文件操作、单条与批量清理、开关切换、`.AppImage` 赋权、测速、更新与配置修改全量落盘 SQLite WAL 审计日志；支持深/浅/跟随系统与 3 套暗色玻璃底调（`Dusk` / `Titanium` / `Warm`）及 KDE SNI 托盘优雅降级。

---

## Steam Deck 桌面模式快速上手

### 方式一：浏览器直接下载（零命令行）
1. 在 Steam Deck 桌面模式打开浏览器，访问 [GitHub Releases 最新版](https://github.com/Hukerr/lindeck/releases/latest) 下载 `LinDeck-0.4.0-x86_64.AppImage`。
2. 打开 Dolphin 文件管理器进入 `Downloads`，右键该文件 → **属性 (Properties) → 权限 (Permissions) → 勾选「可执行 (Is executable)」** → 确定后双击即可运行。

### 方式二：Konsole 终端一键安装并启动
```bash
mkdir -p ~/Applications && cd ~/Applications
curl -fL -o LinDeck.AppImage "https://github.com/Hukerr/lindeck/releases/latest/download/LinDeck-0.4.0-x86_64.AppImage"
chmod +x LinDeck.AppImage
./LinDeck.AppImage
```

首次运行后，后续升级直接点击 LinDeck 左下角 **「检查更新」** 即可自动择优下载、校验并原子重启更新。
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
