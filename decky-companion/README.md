# LinDeck 助手 (`LinDeckCompanion`)

LinDeck 官方开源 Decky Loader v3 游戏模式伴侣插件（MIT 协议），专为 SteamOS 3.6/3.7+ 快捷菜单（QAM `...` 侧边栏）打造。

## 核心功能

### 1. Wi-Fi 快切
- **免离游戏切换网络**：在快捷菜单直接查看当前连接的 SSID、频段（2.4G / 5G / 6G）、信号强度、连接速率与 IPv4 地址，以及网络连通性（含校园网/酒店认证门户提示）。
- **默认零掉帧读取**：打开侧边栏默认使用 `nmcli --rescan no` 读取缓存列表，避免串流/游戏卡顿；需要时可手动点击「扫描附近网络」。
- **智能连接与防重复配置**：已保存网络按 UUID 一键切换，避免生成重复配置；新网络调起 SteamOS 原生虚拟键盘输入密码；支持连接隐藏 SSID；自动识别企业 802.1X 网络并给出设置引导。
- **支持 Wi-Fi 开关、断开连接与忘记网络**（含二次确认防误触）。

### 2. 模组开关
- **共享桌面端 LinDeck 模组注册表**：直接读取 `$XDG_DATA_HOME/lindeck/mods/registry.json`（默认 `~/.local/share/lindeck/mods/registry.json`），与桌面端「模组管理」保持 100% 一致。
- **游戏模式秒切模组**：基于同盘硬链接（跨分区自动原子复制回退）与原版文件自动备份，一键启用/停用单个模组，自动处理优先级冲突与空目录清理。
- **零 root 权限模组 I/O（纵深防御）**：尽管插件为 `nmcli` 声明了 `flags: ["root"]`，但所有模组读取与文件部署均通过 `subprocess` 强制降权至 `DECKY_USER`（`deck:deck`）子进程执行，绝不以 `root` 读写用户游戏或注册表文件，彻底杜绝桌面端权限锁定与符号链接提权风险。
- **运行中游戏保护**：通过 `/proc/<pid>/environ`（`SteamAppId` / `STEAM_COMPAT_APP_ID`）与前端运行状态双重检测，游戏运行期间自动锁定开关并提示先退出游戏。
- **冲突与启动项提示**：清晰显示模组文件冲突数量及需要的 `WINEDLLOVERRIDES` 列表。

## 目录结构

```text
decky-companion/
├── plugin.json             # Decky v3 插件清单 (api_version: 1, flags: ["root"])
├── package.json            # ESM 前端依赖与 Rollup 构建脚本
├── rollup.config.js        # @decky/rollup 构建配置
├── tsconfig.json           # TypeScript 严格模式配置
├── LICENSE                 # MIT 许可证
├── main.py                 # Decky 异步 RPC 入口（薄路由 + 降权调度）
├── py_modules/
│   ├── wifi_nmcli.py       # 纯异步 nmcli 封装与状态机解析器
│   └── mod_worker.py       # 仅以 deck 用户运行的模组注册表与部署子进程
├── src/                    # React + @decky/ui / @decky/api 前端源码
├── tests/                  # Python 单元测试（Wi-Fi & 模组核心逻辑）
└── package_plugin.py       # 产物打包与结构校验脚本
```

## 本地构建与验证

```bash
cd decky-companion
pnpm install
pnpm run build
npx tsc --noEmit
python -m unittest discover -s tests
python package_plugin.py --verify
```

打包完成后会生成 `out/LinDeckCompanion-<version>.zip`，内部仅包含单一顶层目录 `LinDeckCompanion/` 及运行所需的精简文件（无 `node_modules`、`src`、`tests`、`__pycache__` 或符号链接），可直接通过 LinDeck 桌面端一键部署或导入 Decky Loader。

## 许可证

本项目基于 [MIT License](./LICENSE) 开源。
