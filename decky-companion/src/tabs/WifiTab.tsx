import { FC, useCallback, useEffect, useState } from "react";
import { toaster, useQuickAccessVisible } from "@decky/api";
import {
  ButtonItem,
  ConfirmModal,
  DialogButton,
  Focusable,
  PanelSection,
  PanelSectionRow,
  ToggleField,
  showModal,
} from "@decky/ui";
import {
  FaCheckCircle,
  FaExclamationTriangle,
  FaLock,
  FaLockOpen,
  FaPlus,
  FaSyncAlt,
  FaTrashAlt,
  FaWifi,
} from "react-icons/fa";
import {
  NearbyWifiNetwork,
  SavedWifiNetwork,
  WifiStateResponse,
  wifiConnect,
  wifiConnectSaved,
  wifiDisconnect,
  wifiForget,
  wifiGetState,
  wifiToggleRadio,
} from "../api";
import { HiddenWifiModal, WifiPasswordModal } from "../components/WifiModals";

function formatConnectivityText(connectivity?: string): string {
  switch (connectivity) {
    case "full":
      return "网络畅通";
    case "portal":
      return "需网页认证";
    case "limited":
      return "访问受限";
    case "none":
      return "无互联网";
    default:
      return "状态未知";
  }
}

export const WifiTab: FC = () => {
  const qamVisible = useQuickAccessVisible();
  const [state, setState] = useState<WifiStateResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [busyLabel, setBusyLabel] = useState("");
  const [errorMsg, setErrorMsg] = useState("");

  const notify = useCallback((title: string, body: string) => {
    try {
      toaster.toast({ title, body, duration: 3500 });
    } catch {
      // Ignore if toaster is unavailable in headless/test runtime
    }
  }, []);

  const refreshState = useCallback(
    async (rescan: boolean) => {
      setLoading(true);
      setErrorMsg("");
      try {
        const res = await wifiGetState(rescan);
        setState(res);
        if (!res.ok && res.message) {
          setErrorMsg(res.message);
        } else if (rescan && res.message) {
          notify("Wi-Fi 扫描提示", res.message);
        }
      } catch (err) {
        setErrorMsg(`获取 Wi-Fi 状态失败：${String(err)}`);
      } finally {
        setLoading(false);
      }
    },
    [notify]
  );

  // Fast cached open on QAM visibility (rescan = false to avoid streaming stutter)
  useEffect(() => {
    if (qamVisible) {
      void refreshState(false);
    }
  }, [qamVisible, refreshState]);

  const handleToggleRadio = async (enabled: boolean) => {
    setBusyLabel(enabled ? "正在开启 Wi-Fi..." : "正在关闭 Wi-Fi...");
    try {
      const res = await wifiToggleRadio(enabled);
      notify("Wi-Fi 开关", res.message);
      await refreshState(false);
    } catch (err) {
      notify("Wi-Fi 开关失败", String(err));
    } finally {
      setBusyLabel("");
    }
  };

  const handleDisconnect = async () => {
    setBusyLabel("正在断开当前 Wi-Fi...");
    try {
      const res = await wifiDisconnect();
      notify("Wi-Fi 断开", res.message);
      await refreshState(false);
    } catch (err) {
      notify("断开失败", String(err));
    } finally {
      setBusyLabel("");
    }
  };

  const promptPasswordAndConnect = useCallback(
    (ssid: string, initialError?: string, hidden = false, security?: string | null) => {
      showModal(
        <WifiPasswordModal
          ssid={ssid}
          initialError={initialError}
          onSubmit={(password) => {
            void (async () => {
              setBusyLabel(`正在连接 ${ssid}...`);
              try {
                const res = await wifiConnect(ssid, password, hidden, security ?? null);
                if (res.ok) {
                  notify("Wi-Fi 已连接", res.message);
                  await refreshState(false);
                } else if (res.needs_password) {
                  promptPasswordAndConnect(ssid, res.message, hidden, security);
                } else {
                  notify("连接失败", res.message);
                }
              } catch (err) {
                notify("连接失败", String(err));
              } finally {
                setBusyLabel("");
              }
            })();
          }}
        />
      );
    },
    [notify, refreshState]
  );

  const handleConnectSaved = async (uuid: string, ssid: string) => {
    setBusyLabel(`正在切换到 ${ssid}...`);
    try {
      const res = await wifiConnectSaved(uuid);
      if (res.ok) {
        notify("Wi-Fi 已切换", `已连接到 ${ssid}`);
        await refreshState(false);
      } else if (res.needs_password) {
        promptPasswordAndConnect(ssid, res.message);
      } else {
        notify("切换失败", res.message);
      }
    } catch (err) {
      notify("切换失败", String(err));
    } finally {
      setBusyLabel("");
    }
  };

  const handleConnectNearby = async (net: NearbyWifiNetwork) => {
    if (net.in_use) {
      notify("Wi-Fi 快切", `当前已连接到 ${net.ssid}`);
      return;
    }
    if (net.is_enterprise) {
      showModal(
        <ConfirmModal
          strTitle="暂不支持直接连接企业网络"
          strDescription="企业 802.1X 网络需要配置证书或 EAP 身份参数，请前往「SteamOS 设置 -> 互联网」中完成配置。"
          bAlertDialog={true}
          strOKButtonText="我知道了"
        />
      );
      return;
    }
    if (net.saved && net.saved_uuid) {
      await handleConnectSaved(net.saved_uuid, net.ssid);
      return;
    }
    if (net.is_open) {
      setBusyLabel(`正在连接开放网络 ${net.ssid}...`);
      try {
        const res = await wifiConnect(net.ssid, null, false, net.security);
        notify(res.ok ? "Wi-Fi 已连接" : "连接失败", res.message);
        await refreshState(false);
      } catch (err) {
        notify("连接失败", String(err));
      } finally {
        setBusyLabel("");
      }
      return;
    }
    promptPasswordAndConnect(net.ssid, undefined, false, net.security);
  };

  const handleForgetSaved = (saved: SavedWifiNetwork) => {
    showModal(
      <ConfirmModal
        strTitle="忘记 Wi-Fi 网络"
        strDescription={`确定要删除已保存的「${saved.ssid}」配置吗？删除后再次连接需要重新输入密码。`}
        bDestructiveWarning={true}
        strOKButtonText="确认忘记"
        strCancelButtonText="取消"
        onOK={() => {
          void (async () => {
            setBusyLabel(`正在删除 ${saved.ssid}...`);
            try {
              const res = await wifiForget(saved.uuid);
              notify(res.ok ? "已忘记网络" : "操作失败", res.message);
              await refreshState(false);
            } catch (err) {
              notify("忘记网络失败", String(err));
            } finally {
              setBusyLabel("");
            }
          })();
        }}
      />
    );
  };

  const openHiddenModal = () => {
    showModal(
      <HiddenWifiModal
        onSubmit={(ssid, password) => {
          void (async () => {
            setBusyLabel(`正在连接隐藏网络 ${ssid}...`);
            try {
              const res = await wifiConnect(ssid, password, true, null);
              if (res.ok) {
                notify("隐藏网络已连接", res.message);
                await refreshState(false);
              } else if (res.needs_password) {
                promptPasswordAndConnect(ssid, res.message, true, null);
              } else {
                notify("连接隐藏网络失败", res.message);
              }
            } catch (err) {
              notify("连接隐藏网络失败", String(err));
            } finally {
              setBusyLabel("");
            }
          })();
        }}
      />
    );
  };

  const isBusy = loading || busyLabel.length > 0;
  const radioEnabled = state?.radio_enabled ?? false;
  const active = state?.active ?? null;
  const savedNetworks = state?.saved_networks ?? [];
  const nearbyNetworks = state?.networks ?? [];

  return (
    <div>
      <PanelSection title="无线状态">
        <PanelSectionRow>
          <ToggleField
            label="Wi-Fi 开关"
            description={
              state?.interface ? `网卡：${state.interface}` : "自动识别无线网卡"
            }
            checked={radioEnabled}
            disabled={isBusy}
            onChange={(checked) => void handleToggleRadio(checked)}
          />
        </PanelSectionRow>

        {busyLabel ? (
          <PanelSectionRow>
            <div
              style={{
                fontSize: "12px",
                color: "#67c1f5",
                padding: "4px 2px",
              }}
            >
              {busyLabel}
            </div>
          </PanelSectionRow>
        ) : null}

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

        {radioEnabled && active ? (
          <PanelSectionRow>
            <div
              style={{
                backgroundColor: "rgba(26, 159, 255, 0.12)",
                border: "1px solid rgba(26, 159, 255, 0.35)",
                borderRadius: "8px",
                padding: "10px",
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
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: "6px",
                    fontWeight: 700,
                    fontSize: "14px",
                    color: "#ffffff",
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                  }}
                >
                  <FaCheckCircle color="#4ade80" size={13} />
                  <span>{active.ssid}</span>
                </div>
                <span
                  style={{
                    fontSize: "11px",
                    padding: "2px 6px",
                    borderRadius: "4px",
                    backgroundColor: active.is_portal
                      ? "rgba(251, 191, 36, 0.22)"
                      : "rgba(74, 222, 128, 0.2)",
                    color: active.is_portal ? "#fbbf24" : "#86efac",
                    flexShrink: 0,
                  }}
                >
                  {formatConnectivityText(active.connectivity)}
                </span>
              </div>

              <div
                style={{
                  fontSize: "11px",
                  color: "#c7d5e0",
                  marginTop: "6px",
                  display: "flex",
                  flexWrap: "wrap",
                  gap: "8px",
                }}
              >
                {active.signal > 0 ? <span>信号 {active.signal}%</span> : null}
                {active.band ? <span>频段 {active.band}</span> : null}
                {active.rate ? <span>速率 {active.rate}</span> : null}
              </div>

              {active.ipv4 ? (
                <div
                  style={{
                    fontSize: "11px",
                    color: "#9ca3af",
                    marginTop: "4px",
                  }}
                >
                  IP：{active.ipv4}
                  {active.gateway ? ` · 网关 ${active.gateway}` : ""}
                </div>
              ) : null}

              {active.is_portal ? (
                <div
                  style={{
                    marginTop: "6px",
                    fontSize: "11px",
                    color: "#fbbf24",
                    display: "flex",
                    alignItems: "center",
                    gap: "5px",
                  }}
                >
                  <FaExclamationTriangle size={11} />
                  <span>当前为认证门户网络，请在浏览器完成登录。</span>
                </div>
              ) : null}

              <div style={{ marginTop: "8px" }}>
                <DialogButton
                  disabled={isBusy}
                  onClick={() => void handleDisconnect()}
                  style={{ width: "100%", padding: "6px 10px", fontSize: "12px" }}
                >
                  断开当前连接
                </DialogButton>
              </div>
            </div>
          </PanelSectionRow>
        ) : radioEnabled ? (
          <PanelSectionRow>
            <div style={{ fontSize: "12px", color: "#9ca3af", padding: "2px 0" }}>
              当前未连接任何 Wi-Fi 网络。
            </div>
          </PanelSectionRow>
        ) : null}

        {radioEnabled ? (
          <PanelSectionRow>
            <Focusable
              flow-children="row"
              style={{ display: "flex", gap: "8px", width: "100%" }}
            >
              <DialogButton
                disabled={isBusy}
                onClick={() => void refreshState(true)}
                style={{
                  flex: 1,
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  gap: "6px",
                  fontSize: "12px",
                  padding: "7px 8px",
                }}
              >
                <FaSyncAlt size={11} />
                <span>{loading ? "扫描中..." : "扫描网络"}</span>
              </DialogButton>
              <DialogButton
                disabled={isBusy}
                onClick={openHiddenModal}
                style={{
                  flex: 1,
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  gap: "6px",
                  fontSize: "12px",
                  padding: "7px 8px",
                }}
              >
                <FaPlus size={11} />
                <span>隐藏网络</span>
              </DialogButton>
            </Focusable>
          </PanelSectionRow>
        ) : null}
      </PanelSection>

      {radioEnabled && savedNetworks.length > 0 ? (
        <PanelSection title={`已保存网络 (${savedNetworks.length})`}>
          {savedNetworks.map((saved) => (
            <PanelSectionRow key={saved.uuid}>
              <Focusable
                flow-children="row"
                style={{
                  display: "flex",
                  alignItems: "center",
                  gap: "6px",
                  width: "100%",
                }}
              >
                <DialogButton
                  disabled={isBusy || saved.is_active}
                  onClick={() => void handleConnectSaved(saved.uuid, saved.ssid)}
                  style={{
                    flex: 1,
                    textAlign: "left",
                    padding: "7px 10px",
                    minWidth: 0,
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
                        fontWeight: 600,
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        whiteSpace: "nowrap",
                      }}
                    >
                      {saved.ssid}
                    </span>
                    <span
                      style={{
                        fontSize: "11px",
                        color: saved.is_active
                          ? "#4ade80"
                          : saved.in_range
                          ? "#93c5fd"
                          : "#9ca3af",
                        flexShrink: 0,
                      }}
                    >
                      {saved.is_active
                        ? "已连接"
                        : saved.in_range
                        ? `${saved.signal}%`
                        : "离线"}
                    </span>
                  </div>
                  <div
                    style={{
                      fontSize: "11px",
                      color: "#9ca3af",
                      marginTop: "2px",
                    }}
                  >
                    {saved.bands.length > 0 ? saved.bands.join("/") : "已保存配置"}
                    {saved.hidden ? " · 隐藏" : ""}
                  </div>
                </DialogButton>
                <DialogButton
                  disabled={isBusy}
                  onClick={() => handleForgetSaved(saved)}
                  style={{
                    width: "40px",
                    minWidth: "40px",
                    padding: "8px 0",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                  }}
                >
                  <FaTrashAlt size={12} />
                </DialogButton>
              </Focusable>
            </PanelSectionRow>
          ))}
        </PanelSection>
      ) : null}

      {radioEnabled ? (
        <PanelSection title={`附近网络 (${nearbyNetworks.length})`}>
          {nearbyNetworks.length === 0 ? (
            <PanelSectionRow>
              <ButtonItem
                layout="below"
                disabled={isBusy}
                onClick={() => void refreshState(true)}
              >
                {loading ? "正在扫描附近 Wi-Fi..." : "暂无缓存结果，点击立即扫描"}
              </ButtonItem>
            </PanelSectionRow>
          ) : (
            nearbyNetworks.map((net) => (
              <PanelSectionRow key={`${net.ssid}-${net.bssid}`}>
                <ButtonItem
                  layout="below"
                  disabled={isBusy}
                  onClick={() => void handleConnectNearby(net)}
                >
                  <div
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                      width: "100%",
                      gap: "6px",
                    }}
                  >
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        gap: "6px",
                        minWidth: 0,
                        flex: 1,
                      }}
                    >
                      <FaWifi
                        size={12}
                        color={net.in_use ? "#4ade80" : "#c7d5e0"}
                      />
                      <span
                        style={{
                          fontSize: "13px",
                          fontWeight: net.in_use ? 700 : 500,
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                          whiteSpace: "nowrap",
                        }}
                      >
                        {net.ssid}
                      </span>
                    </div>

                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        gap: "6px",
                        flexShrink: 0,
                        fontSize: "11px",
                        color: "#c7d5e0",
                      }}
                    >
                      {net.is_open ? (
                        <FaLockOpen size={10} color="#86efac" />
                      ) : (
                        <FaLock
                          size={10}
                          color={net.is_enterprise ? "#fbbf24" : "#9ca3af"}
                        />
                      )}
                      <span>{net.signal}%</span>
                    </div>
                  </div>

                  <div
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      fontSize: "11px",
                      color: "#9ca3af",
                      marginTop: "3px",
                      width: "100%",
                    }}
                  >
                    <span>
                      {net.bands.length > 0 ? net.bands.join("/") : "Wi-Fi"} ·{" "}
                      {net.security_label}
                    </span>
                    <span
                      style={{
                        color: net.in_use
                          ? "#4ade80"
                          : net.saved
                          ? "#67c1f5"
                          : "#9ca3af",
                      }}
                    >
                      {net.in_use ? "当前连接" : net.saved ? "已保存 · 一键切" : "输入密码"}
                    </span>
                  </div>
                </ButtonItem>
              </PanelSectionRow>
            ))
          )}
        </PanelSection>
      ) : null}
    </div>
  );
};
