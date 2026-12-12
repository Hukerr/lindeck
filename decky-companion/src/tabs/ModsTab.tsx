import { FC, useCallback, useEffect, useMemo, useState } from "react";
import { toaster, useQuickAccessVisible } from "@decky/api";
import {
  ButtonItem,
  DropdownItem,
  PanelSection,
  PanelSectionRow,
  Router,
  SingleDropdownOption,
  ToggleField,
} from "@decky/ui";
import {
  FaCubes,
  FaExclamationTriangle,
  FaLock,
  FaSyncAlt,
  FaWrench,
} from "react-icons/fa";
import { ModGameSummary, modsList, modsToggle } from "../api";

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let idx = 0;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx += 1;
  }
  return `${value >= 10 || idx === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[idx]}`;
}

function getFrontendRunningAppIds(): Set<string> {
  const ids = new Set<string>();
  try {
    const mainAppId = Router.MainRunningApp?.appid ?? Router.MainRunningAppID;
    if (mainAppId) {
      ids.add(String(mainAppId));
    }
    for (const app of Router.RunningApps ?? []) {
      if (app?.appid) {
        ids.add(String(app.appid));
      }
    }
  } catch {
    // Ignore if Steam UI store is not initialized
  }
  return ids;
}

export const ModsTab: FC = () => {
  const qamVisible = useQuickAccessVisible();
  const [games, setGames] = useState<ModGameSummary[]>([]);
  const [selectedAppId, setSelectedAppId] = useState<string>("");
  const [loading, setLoading] = useState(false);
  const [togglingModId, setTogglingModId] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState("");

  const notify = useCallback((title: string, body: string) => {
    try {
      toaster.toast({ title, body, duration: 3500 });
    } catch {
      // Ignore outside SteamOS QAM
    }
  }, []);

  const refreshMods = useCallback(async () => {
    setLoading(true);
    setErrorMsg("");
    try {
      const res = await modsList();
      if (!res.ok) {
        setErrorMsg(res.message || "读取模组列表失败。");
        return;
      }
      const nextGames = res.games ?? [];
      setGames(nextGames);

      const frontendRunning = getFrontendRunningAppIds();
      setSelectedAppId((prev) => {
        // Pin currently running modded game automatically when opening QAM
        const runningGame = nextGames.find(
          (g) => g.is_running || frontendRunning.has(g.appid)
        );
        if (runningGame) {
          return runningGame.appid;
        }
        if (prev && nextGames.some((g) => g.appid === prev)) {
          return prev;
        }
        return nextGames[0]?.appid ?? "";
      });
    } catch (err) {
      setErrorMsg(`加载模组注册表失败：${String(err)}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (qamVisible) {
      void refreshMods();
    }
  }, [qamVisible, refreshMods]);

  const frontendRunningIds = useMemo(
    () => getFrontendRunningAppIds(),
    [games, qamVisible]
  );

  const selectedGame = useMemo(() => {
    if (!games.length) {
      return null;
    }
    return games.find((g) => g.appid === selectedAppId) ?? games[0];
  }, [games, selectedAppId]);

  const dropdownOptions: SingleDropdownOption[] = useMemo(
    () =>
      games.map((g) => ({
        data: g.appid,
        label: `${g.name} (${g.enabled_mods}/${g.total_mods})`,
      })),
    [games]
  );

  const isSelectedGameRunning = Boolean(
    selectedGame &&
      (selectedGame.is_running || frontendRunningIds.has(selectedGame.appid))
  );

  const handleToggleMod = async (
    game: ModGameSummary,
    modId: string,
    enabled: boolean
  ) => {
    if (game.is_running || frontendRunningIds.has(game.appid)) {
      notify("模组开关已锁定", "游戏正在运行中，请先退出游戏后再开关模组。");
      return;
    }
    if (!game.storage_available) {
      notify("游戏目录不可用", "请确认安装该游戏的 TF 卡或磁盘已正确挂载。");
      return;
    }

    setTogglingModId(modId);
    try {
      const res = await modsToggle(game.appid, modId, enabled);
      if (res.ok && res.game) {
        setGames((prev) =>
          prev.map((item) => (item.appid === game.appid ? res.game! : item))
        );
        notify("模组状态已更新", res.message);
      } else {
        notify("模组切换失败", res.message || "无法完成模组切换。");
        await refreshMods();
      }
    } catch (err) {
      notify("模组切换失败", String(err));
    } finally {
      setTogglingModId(null);
    }
  };

  return (
    <div>
      <PanelSection title="游戏模组">
        <PanelSectionRow>
          <ButtonItem
            layout="below"
            disabled={loading || togglingModId !== null}
            onClick={() => void refreshMods()}
          >
            <div
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                gap: "6px",
              }}
            >
              <FaSyncAlt size={11} />
              <span>{loading ? "刷新模组列表中..." : "刷新模组列表"}</span>
            </div>
          </ButtonItem>
        </PanelSectionRow>

        {errorMsg ? (
          <PanelSectionRow>
            <div
              style={{
                fontSize: "12px",
                color: "#ff8585",
                backgroundColor: "rgba(255, 85, 85, 0.14)",
                borderRadius: "6px",
                padding: "8px",
              }}
            >
              {errorMsg}
            </div>
          </PanelSectionRow>
        ) : null}

        {!loading && games.length === 0 ? (
          <PanelSectionRow>
            <div
              style={{
                backgroundColor: "rgba(255, 255, 255, 0.06)",
                borderRadius: "8px",
                padding: "12px",
                textAlign: "center",
              }}
            >
              <FaCubes size={20} color="#67c1f5" style={{ marginBottom: "6px" }} />
              <div
                style={{
                  fontSize: "13px",
                  fontWeight: 600,
                  color: "#ffffff",
                  marginBottom: "4px",
                }}
              >
                暂未检测到已托管的游戏模组
              </div>
              <div style={{ fontSize: "11px", color: "#b8bcbf", lineHeight: 1.5 }}>
                请先切换到桌面模式打开 LinDeck 桌面端，在「模组管理」中导入并安全安装模组，随后即可在此游戏模式快捷菜单一键开关。
              </div>
            </div>
          </PanelSectionRow>
        ) : null}

        {games.length > 1 && selectedGame ? (
          <PanelSectionRow>
            <DropdownItem
              label="选择游戏"
              rgOptions={dropdownOptions}
              selectedOption={selectedGame.appid}
              onChange={(opt) => setSelectedAppId(String(opt.data))}
            />
          </PanelSectionRow>
        ) : null}

        {selectedGame ? (
          <PanelSectionRow>
            <div
              style={{
                backgroundColor: "rgba(255, 255, 255, 0.06)",
                borderRadius: "8px",
                padding: "9px 10px",
              }}
            >
              <div
                style={{
                  display: "flex",
                  justifyContent: "space-between",
                  alignItems: "center",
                  gap: "6px",
                }}
              >
                <span
                  style={{
                    fontSize: "13px",
                    fontWeight: 700,
                    color: "#ffffff",
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                  }}
                >
                  {selectedGame.name}
                </span>
                <span
                  style={{
                    fontSize: "11px",
                    color: "#67c1f5",
                    flexShrink: 0,
                  }}
                >
                  已开 {selectedGame.enabled_mods}/{selectedGame.total_mods}
                </span>
              </div>

              <div
                style={{
                  fontSize: "11px",
                  color: "#9ca3af",
                  marginTop: "4px",
                  display: "flex",
                  flexWrap: "wrap",
                  gap: "8px",
                }}
              >
                <span>AppID {selectedGame.appid}</span>
                {selectedGame.engine ? <span>引擎 {selectedGame.engine}</span> : null}
                {selectedGame.conflict_count > 0 ? (
                  <span style={{ color: "#fbbf24" }}>
                    文件冲突 {selectedGame.conflict_count} 处
                  </span>
                ) : null}
              </div>
            </div>
          </PanelSectionRow>
        ) : null}

        {selectedGame && isSelectedGameRunning ? (
          <PanelSectionRow>
            <div
              style={{
                backgroundColor: "rgba(251, 191, 36, 0.16)",
                border: "1px solid rgba(251, 191, 36, 0.45)",
                borderRadius: "8px",
                padding: "8px 10px",
                display: "flex",
                alignItems: "flex-start",
                gap: "8px",
                fontSize: "11px",
                color: "#fde68a",
                lineHeight: 1.45,
              }}
            >
              <FaLock size={12} style={{ marginTop: "2px", flexShrink: 0 }} />
              <span>
                检测到该游戏正在运行，为防止损坏游戏文件已自动锁定模组开关。请先退出游戏后再切换。
              </span>
            </div>
          </PanelSectionRow>
        ) : null}

        {selectedGame && !selectedGame.storage_available ? (
          <PanelSectionRow>
            <div
              style={{
                backgroundColor: "rgba(255, 85, 85, 0.15)",
                border: "1px solid rgba(255, 85, 85, 0.4)",
                borderRadius: "8px",
                padding: "8px 10px",
                display: "flex",
                alignItems: "flex-start",
                gap: "8px",
                fontSize: "11px",
                color: "#fca5a5",
                lineHeight: 1.45,
              }}
            >
              <FaExclamationTriangle
                size={12}
                style={{ marginTop: "2px", flexShrink: 0 }}
              />
              <span>游戏安装目录当前不可访问（如位于 TF 卡，请确认已插卡挂载）。</span>
            </div>
          </PanelSectionRow>
        ) : null}

        {selectedGame && selectedGame.dll_overrides.length > 0 ? (
          <PanelSectionRow>
            <div
              style={{
                backgroundColor: "rgba(103, 193, 245, 0.12)",
                border: "1px solid rgba(103, 193, 245, 0.32)",
                borderRadius: "8px",
                padding: "8px 10px",
                fontSize: "11px",
                color: "#bae6fd",
                lineHeight: 1.45,
              }}
            >
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  gap: "6px",
                  fontWeight: 600,
                  marginBottom: "4px",
                }}
              >
                <FaWrench size={11} />
                <span>已启用 DLL 注入模组，请确保 Steam 启动项包含：</span>
              </div>
              <div
                style={{
                  fontFamily: "monospace",
                  fontSize: "10px",
                  backgroundColor: "rgba(0, 0, 0, 0.35)",
                  padding: "5px 6px",
                  borderRadius: "4px",
                  wordBreak: "break-all",
                  color: "#e0f2fe",
                }}
              >
                {selectedGame.recommended_launch_options}
              </div>
            </div>
          </PanelSectionRow>
        ) : null}
      </PanelSection>

      {selectedGame ? (
        <PanelSection title={`模组开关 (${selectedGame.mods.length})`}>
          {selectedGame.mods.length === 0 ? (
            <PanelSectionRow>
              <div style={{ fontSize: "12px", color: "#9ca3af" }}>
                该游戏当前没有已安装的托管模组。
              </div>
            </PanelSectionRow>
          ) : (
            selectedGame.mods.map((mod) => {
              const descParts = [
                `${mod.file_count} 文件`,
                formatBytes(mod.total_bytes),
                `优先级 ${mod.priority}`,
              ];
              if (mod.conflict_count > 0) {
                descParts.push(
                  mod.overridden_count > 0
                    ? `冲突 ${mod.conflict_count}（被高优先级覆盖 ${mod.overridden_count}）`
                    : `冲突 ${mod.conflict_count}（当前优先）`
                );
              }
              if (mod.dll_overrides.length > 0) {
                descParts.push(`DLL: ${mod.dll_overrides.join(",")}`);
              }

              return (
                <PanelSectionRow key={mod.id}>
                  <ToggleField
                    label={mod.name}
                    description={descParts.join(" · ")}
                    checked={mod.enabled}
                    disabled={
                      isSelectedGameRunning ||
                      !selectedGame.storage_available ||
                      togglingModId !== null
                    }
                    onChange={(checked) =>
                      void handleToggleMod(selectedGame, mod.id, checked)
                    }
                  />
                </PanelSectionRow>
              );
            })
          )}
        </PanelSection>
      ) : null}
    </div>
  );
};
