import { useEffect } from "react";
import { Sidebar } from "./components/layout/Sidebar";
import { BottomNav } from "./components/layout/BottomNav";
import { MobileHeader } from "./components/layout/MobileHeader";
import { MobileMoreBar } from "./components/layout/MobileMoreBar";
import { ToastContainer } from "./components/ui/ToastContainer";
import { HomePage } from "./pages/HomePage";
import { CategoriesPage } from "./pages/CategoriesPage";
import { NodesWarpPage } from "./pages/NodesWarpPage";
import { RouteFinderPage } from "./pages/RouteFinderPage";
import { NetworkDnsPage } from "./pages/NetworkDnsPage";
import { InspectorLogsPage } from "./pages/InspectorLogsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { loadSavedDnsPrefs, useAppStore } from "./store/appStore";
import { useThemeStore } from "./store/themeStore";
import {
  handleDeepLinkUrl,
  invokeSafe,
  isTauriRuntime,
  subscribeAppEvents,
  syncSafeAreaInsets,
  type BootstrapPayload,
} from "./lib/tauriBridge";
import type { CoreLogEntry } from "./store/appStore";

export function App() {
  const activeSection = useAppStore((s) => s.activeSection);
  const setBootstrapInfo = useAppStore((s) => s.setBootstrapInfo);
  const setAppVisible = useAppStore((s) => s.setAppVisible);
  const setLogs = useAppStore((s) => s.setLogs);
  const initTheme = useThemeStore((s) => s.initTheme);

  useEffect(() => {
    initTheme();
  }, [initTheme]);

  useEffect(() => {
    if (!isTauriRuntime()) return;

    let disposed = false;
    let unlisteners: Array<() => void> = [];
    subscribeAppEvents().then((list) => {
      if (disposed) {
        list.forEach((fn) => fn());
      } else {
        unlisteners = list;
      }
    });

    invokeSafe<BootstrapPayload>("get_bootstrap_state", undefined, { silent: true }).then(
      async (data) => {
        if (data) {
          setBootstrapInfo(data);
          const dns = loadSavedDnsPrefs();
          if (
            dns.dohUrl !== undefined ||
            dns.smartDnsAiEnabled !== undefined ||
            dns.smartDnsAiUrl !== undefined
          ) {
            await invokeSafe(
              "update_core_options",
              {
                options: {
                  ...data.configOptions,
                  dohUrl: dns.dohUrl ?? data.configOptions.dohUrl,
                  smartDnsAiEnabled:
                    dns.smartDnsAiEnabled ?? data.configOptions.smartDnsAiEnabled,
                  smartDnsAiUrl: dns.smartDnsAiUrl ?? data.configOptions.smartDnsAiUrl,
                },
                applyNow: false,
              },
              { silent: true }
            );
          }
          if (data.pendingDeepLink) {
            await handleDeepLinkUrl(data.pendingDeepLink);
          }
        }
      }
    );

    invokeSafe<CoreLogEntry[]>("get_core_logs", undefined, { silent: true }).then((entries) => {
      if (entries && entries.length > 0) {
        setLogs(entries);
      }
    });

    const onVisibilityChange = () => {
      const visible = document.visibilityState !== "hidden";
      setAppVisible(visible);
      void invokeSafe("set_app_visibility", { visible }, { silent: true });
      if (visible) {
        void syncSafeAreaInsets();
      }
    };
    const onResizeOrOrientation = () => {
      void syncSafeAreaInsets();
    };
    void syncSafeAreaInsets();
    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("resize", onResizeOrOrientation);
    window.addEventListener("orientationchange", onResizeOrOrientation);

    return () => {
      disposed = true;
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("resize", onResizeOrOrientation);
      window.removeEventListener("orientationchange", onResizeOrOrientation);
      unlisteners.forEach((fn) => fn());
    };
  }, [setBootstrapInfo, setAppVisible, setLogs]);

  const renderPage = () => {
    switch (activeSection) {
      case "home":
        return <HomePage />;
      case "categories":
        return <CategoriesPage />;
      case "nodes":
        return <NodesWarpPage />;
      case "route":
        return <RouteFinderPage />;
      case "network":
        return <NetworkDnsPage />;
      case "inspector":
        return <InspectorLogsPage />;
      case "settings":
      case "more":
        return <SettingsPage />;
      default:
        return <HomePage />;
    }
  };

  return (
    <div className="relative flex h-screen w-screen flex-col overflow-hidden bg-black text-zinc-100">
      <div
        className="pointer-events-none fixed -left-40 -top-40 h-[420px] w-[420px] rounded-full opacity-30 blur-[120px]"
        style={{ background: "var(--accent-glow)" }}
      />

      <MobileHeader />

      <div className="relative z-10 flex min-h-0 flex-1 overflow-hidden">
        <Sidebar />
        <main className="min-w-0 flex-1 overflow-y-auto overflow-x-hidden pl-[calc(0.875rem+var(--safe-left))] pr-[calc(0.875rem+var(--safe-right))] pb-[calc(5.25rem+var(--safe-bottom))] pt-3.5 wide:pl-5 wide:pr-[calc(1.25rem+var(--safe-right))] wide:pt-[calc(1.25rem+var(--safe-top))] wide:pb-[calc(1.25rem+var(--safe-bottom))]">
          <MobileMoreBar />
          {renderPage()}
        </main>
      </div>

      <BottomNav />
      <ToastContainer />
    </div>
  );
}

export default App;
