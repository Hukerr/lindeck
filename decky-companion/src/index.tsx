import { FC, useState } from "react";
import { definePlugin } from "@decky/api";
import { DialogButton, Focusable, staticClasses } from "@decky/ui";
import { FaCubes, FaWifi } from "react-icons/fa";
import { ModsTab } from "./tabs/ModsTab";
import { WifiTab } from "./tabs/WifiTab";

type CompanionTab = "wifi" | "mods";

const Content: FC = () => {
  const [activeTab, setActiveTab] = useState<CompanionTab>("wifi");

  return (
    <div style={{ paddingTop: "2px" }}>
      <div style={{ padding: "0 12px 8px 12px" }}>
        <Focusable
          flow-children="row"
          style={{
            display: "flex",
            gap: "6px",
            backgroundColor: "rgba(255, 255, 255, 0.08)",
            borderRadius: "8px",
            padding: "4px",
          }}
        >
          <DialogButton
            onClick={() => setActiveTab("wifi")}
            style={{
              flex: 1,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              gap: "6px",
              padding: "7px 8px",
              fontSize: "12px",
              fontWeight: activeTab === "wifi" ? 700 : 500,
              backgroundColor:
                activeTab === "wifi" ? "#1a9fff" : "transparent",
              color: activeTab === "wifi" ? "#ffffff" : "#c7d5e0",
              borderRadius: "6px",
              minWidth: 0,
            }}
          >
            <FaWifi size={12} />
            <span>Wi-Fi 快切</span>
          </DialogButton>

          <DialogButton
            onClick={() => setActiveTab("mods")}
            style={{
              flex: 1,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              gap: "6px",
              padding: "7px 8px",
              fontSize: "12px",
              fontWeight: activeTab === "mods" ? 700 : 500,
              backgroundColor:
                activeTab === "mods" ? "#1a9fff" : "transparent",
              color: activeTab === "mods" ? "#ffffff" : "#c7d5e0",
              borderRadius: "6px",
              minWidth: 0,
            }}
          >
            <FaCubes size={12} />
            <span>模组开关</span>
          </DialogButton>
        </Focusable>
      </div>

      {activeTab === "wifi" ? <WifiTab /> : <ModsTab />}
    </div>
  );
};

export default definePlugin(() => ({
  name: "LinDeck 助手",
  titleView: <div className={staticClasses.Title}>LinDeck 助手</div>,
  content: <Content />,
  icon: <FaWifi />,
  onDismount() {
    // Cleanup handled by React component unmount
  },
}));
