import { Component, type ReactNode } from "react";
import { callable, definePlugin, routerHook } from "@decky/api";
import { findModuleExport, Router, staticClasses } from "@decky/ui";
import { FaFilm } from "react-icons/fa";
import catalog from "./catalog.json";
import { VideoGuide, type Host } from "./guide.ts";
import { type Save, type Series } from "./model.ts";
import { Panel } from "./Panel";
import { menuOpen, openSteamLoginPage, openSteamViews, overlayName, requestVideoComposition, runningGame } from "./steam.ts";

// Legacy clients exposed the notification hook through their UI modules.
function compositionHook(): ((mode: number) => void) | undefined {
  try {
    return findModuleExport(fn => {
      if (typeof fn !== "function") return false;
      const source = Function.prototype.toString.call(fn);
      return ["Add", "Change", "Remove"].every(action => source.includes(`${action}MinimumCompositionStateRequest`)) &&
        !source.includes("m_mapCompositionStateRequests");
    });
  } catch { return undefined; }
}

class OverlayBoundary extends Component<{ guide: VideoGuide; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  componentDidCatch() { this.props.guide.stop("无法在游戏中保持浮窗，请检查 Steam 客户端版本。"); }
  render() { return this.state.failed ? null : this.props.children; }
}

export default definePlugin(() => {
  const useComposition = compositionHook();
  function Composition() {
    useComposition!(1);
    return null;
  }
  const host: Host = {
    read: callable<[], unknown>("get_video_state"),
    write: callable<[Save], void>("save_video_state"),
    game: () => runningGame(Router),
    menuOpen: () => menuOpen(Router),
    openViews: preferred => openSteamViews(Router, preferred),
    openLoginPage: () => openSteamLoginPage(Router),
    requestComposition() {
      const release = requestVideoComposition(Router);
      if (release || !useComposition) return release;
      routerHook.addGlobalComponent(overlayName, () =>
        <OverlayBoundary guide={guide}><Composition /></OverlayBoundary>);
      return () => routerHook.removeGlobalComponent(overlayName);
    },
    listen(handler) { return window.SteamClient.Input.RegisterForControllerInputMessages(handler); },
  };
  const guide = new VideoGuide(catalog as Series[], host);
  void guide.start();
  return {
    name: "原神视频跟跑助手",
    titleView: <div className={staticClasses.Title}>原神视频跟跑助手</div>,
    icon: <FaFilm />,
    content: <Panel guide={guide} />,
    onDismount() {
      guide.close();
    },
  };
});
