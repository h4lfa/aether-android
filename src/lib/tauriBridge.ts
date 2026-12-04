import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  useAppStore,
  type ConnectionState,
  type CoreConfigOptions,
  type CoreConnectionItem,
  type CoreLogEntry,
  type ProxyMode,
  type RoutingMode,
  type SubscriptionProfile,
} from "../store/appStore";

export interface BootstrapPayload {
  version: string;
  routingMode: RoutingMode;
  proxyMode: ProxyMode;
  connectionState: ConnectionState;
  appDataDir: string;
  mixedPort: number;
  controllerPort: number;
  vpnPermissionGranted: boolean;
  configOptions: CoreConfigOptions;
  pendingDeepLink?: string | null;
}

export interface VpnPermissionState {
  granted: boolean;
  notificationsGranted: boolean;
}

export interface InstalledAppInfo {
  name: string;
  packageName: string;
  isSystem: boolean;
}

export interface SafeAreaInsets {
  top: number;
  right: number;
  bottom: number;
  left: number;
}

export interface VpnStateEvent {
  state: ConnectionState;
  running: boolean;
  permissionGranted: boolean;
  mixedPort: number;
  lastError?: string | null;
}

export interface VpnLogEvent {
  level: string;
  message: string;
}

export interface CoreStatusPayload {
  connectionState: ConnectionState;
  routingMode: RoutingMode;
  proxyMode: ProxyMode;
  mixedPort: number;
  controllerPort: number;
  vpnPermissionGranted: boolean;
  lastError?: string | null;
}

export interface CategoryItemState {
  name: string;
  defaultTarget: string;
  current: string;
  options: string[];
}

export interface CategoryStatePayload {
  categories: CategoryItemState[];
  nodeDelays: Record<string, number>;
}

export interface CustomDomainRule {
  domain: string;
  target: string;
}

export interface DiagnoseRouteResult {
  domain: string;
  direct: {
    status: string;
    resolvedIps: string[];
    tcpMs?: number | null;
    tlsMs?: number | null;
    detail: string;
  };
  doh: {
    ok: boolean;
    dohIps: string[];
    dnsSpoofed: boolean;
    detail: string;
  };
  routes: {
    name: string;
    kind: string;
    delayMs?: number | null;
    reachable: boolean;
  }[];
  recommendedTarget?: string | null;
}

export interface MrsCacheStatus {
  totalCount: number;
  readyCount: number;
  lastCheckedAt: number;
  cachedNames: string[];
}

export interface WarpWgProfile {
  deviceId: string;
  accessToken: string;
  privateKey: string;
  publicKey: string;
  peerPublicKey: string;
  addressV4: string;
  addressV6: string;
  endpointIp: string;
  endpointPort: number;
  reserved: [number, number, number];
}

export interface WarpMasqueProfile {
  deviceId: string;
  accessToken: string;
  privateKeySec1B64: string;
  publicKeyPkixB64: string;
  peerPublicKeyB64: string;
  addressV4: string;
  addressV6: string;
  homeEndpointIp: string;
  homeEndpointPort: number;
}

export interface WarpStateStore {
  wg?: WarpWgProfile | null;
  masque?: WarpMasqueProfile | null;
}

export interface WarpConstructorSettings {
  enabled: boolean;
  preset: "masque_quic" | "masque_h2" | "awg_cps" | "awg_junk" | "wireguard";
  dns: string;
  endpointMode: "auto" | "default" | "relay" | "custom";
  customEndpoint: string;
  scannedEndpoint: string;
  dialerProxy: string;
  apiMirror: string;
}

export interface WarpStateBundle {
  state: WarpStateStore;
  settings: WarpConstructorSettings;
}

export interface ScannedEndpoint {
  endpoint: string;
  ip: string;
  port: number;
  rttMs: number;
  transport: string;
}

export interface WarpExportBundle {
  awgConf: string;
  clashYaml: string;
  xrayJson: string;
}

export interface SmartDnsDomainAnswer {
  domain: string;
  ips: string[];
  error?: string | null;
}

export interface SmartDnsTestResult {
  cleanedUrl: string;
  httpStatus: number;
  latencyMs: number;
  answers: SmartDnsDomainAnswer[];
}

export function isTauriRuntime(): boolean {
  return isTauri();
}

export async function openExternalUrl(url: string): Promise<boolean> {
  if (!isTauri()) {
    window.open(url, "_blank", "noopener,noreferrer");
    return true;
  }
  const res = await invokeSafe<boolean>(
    "open_external_url",
    { url },
    { errorTitle: "Не удалось открыть ссылку" }
  );
  return Boolean(res);
}

export async function invokeSafe<T>(
  command: string,
  args?: Record<string, unknown>,
  options?: { errorTitle?: string; silent?: boolean }
): Promise<T | null> {
  if (!isTauri()) {
    return null;
  }
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    const message =
      err instanceof Error ? err.message : typeof err === "string" ? err : JSON.stringify(err);
    if (!options?.silent) {
      useAppStore.getState().addToast({
        variant: "error",
        title: options?.errorTitle ?? "Ошибка выполнения команды",
        description: message,
      });
    }
    return null;
  }
}

let lastHandledDeepLink = { url: "", ts: 0 };

export async function handleDeepLinkUrl(rawUrl: string): Promise<void> {
  const cleanUrl = rawUrl.trim();
  if (!cleanUrl) return;
  const now = Date.now();
  if (lastHandledDeepLink.url === cleanUrl && now - lastHandledDeepLink.ts < 3000) {
    return;
  }
  lastHandledDeepLink = { url: cleanUrl, ts: now };

  const store = useAppStore.getState();
  store.setActiveSection("nodes");
  let savedUaMode = "auto";
  let savedCustomHwid: string | null = null;
  try {
    savedUaMode = localStorage.getItem("aether_import_ua_mode_v1") || "auto";
    savedCustomHwid = (localStorage.getItem("aether_custom_hwid_v1") || "").trim() || null;
  } catch {
    savedUaMode = "auto";
    savedCustomHwid = null;
  }
  const imported = await invokeSafe<SubscriptionProfile>(
    "import_subscription",
    {
      input: cleanUrl,
      options: {
        sendHwid: store.sendHwid,
        hwid: savedCustomHwid,
        userAgentMode: savedUaMode,
      },
      userAgent: savedUaMode,
    },
    { errorTitle: "Ошибка импорта по ссылке" }
  );
  if (imported) {
    const list = await invokeSafe<SubscriptionProfile[]>("get_profiles", undefined, {
      silent: true,
    });
    if (list) store.setProfiles(list);
    store.addToast({
      variant: "success",
      title: `Импортировано: ${imported.meta.title}`,
      description: `Добавлено узлов: ${imported.proxies.length}`,
    });
  }
}

export async function checkVpnPermission(): Promise<VpnPermissionState | null> {
  return invokeSafe<VpnPermissionState>("check_vpn_permission", undefined, { silent: true });
}

export async function requestVpnPermission(): Promise<VpnPermissionState | null> {
  return invokeSafe<VpnPermissionState>("request_vpn_permission", undefined, {
    errorTitle: "Ошибка запроса разрешения VPN",
  });
}

export async function getInstalledApps(): Promise<InstalledAppInfo[]> {
  const res = await invokeSafe<InstalledAppInfo[]>("get_installed_apps", undefined, {
    errorTitle: "Не удалось загрузить список приложений",
  });
  return res ?? [];
}

export async function syncSafeAreaInsets(): Promise<void> {
  if (!isTauri()) return;
  const insets = await invokeSafe<SafeAreaInsets>("get_safe_area_insets", undefined, {
    silent: true,
  });
  if (!insets) return;
  const root = document.documentElement;
  if (!root) return;
  root.style.setProperty("--safe-top", `${Math.max(0, Math.round(insets.top))}px`);
  root.style.setProperty("--safe-right", `${Math.max(0, Math.round(insets.right))}px`);
  root.style.setProperty("--safe-bottom", `${Math.max(0, Math.round(insets.bottom))}px`);
  root.style.setProperty("--safe-left", `${Math.max(0, Math.round(insets.left))}px`);
}

export async function subscribeAppEvents(): Promise<UnlistenFn[]> {
  if (!isTauri()) return [];
  const unlisteners: UnlistenFn[] = [];

  unlisteners.push(
    await listen<string>("routing-mode-changed", (event) => {
      const mode = event.payload as RoutingMode;
      if (mode === "rule" || mode === "global" || mode === "direct") {
        useAppStore.getState().setRoutingMode(mode);
      }
    })
  );

  unlisteners.push(
    await listen<CoreStatusPayload>("core-status-changed", (event) => {
      useAppStore.getState().applyCoreStatus(event.payload);
    })
  );

  unlisteners.push(
    await listen<VpnStateEvent>("vpn-state-changed", (event) => {
      const st = useAppStore.getState();
      st.applyCoreStatus({
        connectionState: event.payload.state,
        routingMode: st.routingMode,
        proxyMode: st.proxyMode,
        mixedPort: event.payload.mixedPort > 0 ? event.payload.mixedPort : st.mixedPort,
        controllerPort: st.controllerPort,
        vpnPermissionGranted: event.payload.permissionGranted,
        lastError: event.payload.lastError ?? null,
      });
    })
  );

  unlisteners.push(
    await listen<string>("core-watchdog-alert", (event) => {
      useAppStore.getState().addToast({
        variant: "error",
        title: "Сбой ядра mihomo",
        description: event.payload,
      });
    })
  );

  unlisteners.push(
    await listen<{ up: number; down: number; upTotal: number; downTotal: number }>(
      "core-traffic",
      (event) => {
        useAppStore.getState().pushTraffic(event.payload);
      }
    )
  );

  unlisteners.push(
    await listen<{
      connections?: CoreConnectionItem[];
      uploadTotal?: number;
      downloadTotal?: number;
    }>("core-connections", (event) => {
      useAppStore.getState().setConnectionsSnapshot(event.payload);
    })
  );

  unlisteners.push(
    await listen<CoreLogEntry>("core-log", (event) => {
      useAppStore.getState().pushLog(event.payload);
    })
  );

  unlisteners.push(
    await listen<VpnLogEvent>("vpn-log", (event) => {
      // core-log already receives filtered native logs from Rust; keep vpn-log listener active for diagnostic compatibility.
      void event.payload;
    })
  );

  unlisteners.push(
    await listen<{ url: string }>("deep-link-url", async (event) => {
      if (event.payload?.url) {
        await handleDeepLinkUrl(event.payload.url);
      }
    })
  );

  unlisteners.push(
    await listen<string>("deep-link-received", async (event) => {
      await handleDeepLinkUrl(event.payload);
    })
  );

  return unlisteners;
}
