import { FC, useState } from "react";
import {
  DialogButton,
  Focusable,
  ModalRoot,
  TextField,
  ToggleField,
} from "@decky/ui";

export interface WifiPasswordModalProps {
  ssid: string;
  initialError?: string;
  onSubmit: (password: string) => void;
  closeModal?: () => void;
}

export const WifiPasswordModal: FC<WifiPasswordModalProps> = ({
  ssid,
  initialError,
  onSubmit,
  closeModal,
}) => {
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);

  const handleConfirm = () => {
    if (!password) {
      return;
    }
    const submitted = password;
    closeModal?.();
    onSubmit(submitted);
  };

  return (
    <ModalRoot onCancel={closeModal} closeModal={closeModal}>
      <div style={{ padding: "4px 6px 28px 6px" }}>
        <div
          style={{
            fontSize: "17px",
            fontWeight: 700,
            marginBottom: "6px",
            color: "#ffffff",
          }}
        >
          连接 Wi-Fi：{ssid}
        </div>
        {initialError ? (
          <div
            style={{
              fontSize: "12px",
              color: "#ffb454",
              backgroundColor: "rgba(255, 180, 84, 0.14)",
              borderRadius: "6px",
              padding: "6px 8px",
              marginBottom: "10px",
            }}
          >
            {initialError}
          </div>
        ) : (
          <div
            style={{
              fontSize: "12px",
              color: "#b8bcbf",
              marginBottom: "10px",
            }}
          >
            请使用虚拟键盘输入无线网络密码（不会写入任何日志）。
          </div>
        )}

        <TextField
          label="Wi-Fi 密码"
          value={password}
          bIsPassword={!showPassword}
          focusOnMount={true}
          placeholder="输入 8 位及以上密码"
          onChange={(e) => setPassword(e.target.value)}
        />

        <div style={{ marginTop: "6px" }}>
          <ToggleField
            label="显示明文密码"
            checked={showPassword}
            onChange={(checked) => setShowPassword(checked)}
          />
        </div>

        <Focusable
          flow-children="row"
          style={{
            display: "flex",
            gap: "10px",
            marginTop: "14px",
            justifyContent: "flex-end",
          }}
        >
          <DialogButton onClick={() => closeModal?.()}>取消</DialogButton>
          <DialogButton
            disabled={!password}
            onClick={handleConfirm}
            style={{
              backgroundColor: password ? "#1a9fff" : undefined,
              color: password ? "#ffffff" : undefined,
            }}
          >
            立即连接
          </DialogButton>
        </Focusable>
      </div>
    </ModalRoot>
  );
};

export interface HiddenWifiModalProps {
  onSubmit: (ssid: string, password: string | null) => void;
  closeModal?: () => void;
}

export const HiddenWifiModal: FC<HiddenWifiModalProps> = ({
  onSubmit,
  closeModal,
}) => {
  const [ssid, setSsid] = useState("");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);

  const canConnect = ssid.trim().length > 0;

  const handleConfirm = () => {
    const cleanSsid = ssid.trim();
    if (!cleanSsid) {
      return;
    }
    const cleanPw = password.length > 0 ? password : null;
    closeModal?.();
    onSubmit(cleanSsid, cleanPw);
  };

  return (
    <ModalRoot onCancel={closeModal} closeModal={closeModal}>
      <div style={{ padding: "4px 6px 28px 6px" }}>
        <div
          style={{
            fontSize: "17px",
            fontWeight: 700,
            marginBottom: "6px",
            color: "#ffffff",
          }}
        >
          连接隐藏 Wi-Fi 网络
        </div>
        <div
          style={{
            fontSize: "12px",
            color: "#b8bcbf",
            marginBottom: "10px",
          }}
        >
          输入未广播 SSID 的无线网络名称；若为开放网络，密码留空即可。
        </div>

        <TextField
          label="网络名称（SSID）"
          value={ssid}
          focusOnMount={true}
          placeholder="区分大小写"
          onChange={(e) => setSsid(e.target.value)}
        />

        <div style={{ marginTop: "8px" }}>
          <TextField
            label="密码（可选）"
            value={password}
            bIsPassword={!showPassword}
            placeholder="开放网络可留空"
            onChange={(e) => setPassword(e.target.value)}
          />
        </div>

        <div style={{ marginTop: "6px" }}>
          <ToggleField
            label="显示明文密码"
            checked={showPassword}
            onChange={(checked) => setShowPassword(checked)}
          />
        </div>

        <Focusable
          flow-children="row"
          style={{
            display: "flex",
            gap: "10px",
            marginTop: "14px",
            justifyContent: "flex-end",
          }}
        >
          <DialogButton onClick={() => closeModal?.()}>取消</DialogButton>
          <DialogButton
            disabled={!canConnect}
            onClick={handleConfirm}
            style={{
              backgroundColor: canConnect ? "#1a9fff" : undefined,
              color: canConnect ? "#ffffff" : undefined,
            }}
          >
            连接隐藏网络
          </DialogButton>
        </Focusable>
      </div>
    </ModalRoot>
  );
};
