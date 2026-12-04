import { create } from "zustand";

export type NavSection =
  | "home"
  | "categories"
  | "nodes"
  | "network"
  | "more"
  | "route"
  | "inspector"
  | "settings";

export type RoutingMode = "rule" | "global" | "direct";
export type ProxyMode = "vpn" | "local";
export type ConnectionState = "disconnected" | "connecting" | "connected" | "error";
export type ToastVariant = "info" | "success" | "warning" | "error";

export interface ToastItem {
  id: string;
  title: string;
  description?: string;
  variant: ToastVariant;
}

export interface CoreConfigOptions {
  routingMode: RoutingMode;
  proxyMode: ProxyMode;
  blockQuic: boolean;
  ipv6: boolean;
  dohUrl: string;
  smartDnsAiEnabled: boolean;
  smartDnsAiUrl: string;
  localProxyEnabled: boolean;
  localProxyPort: number;
  disallowedApps: string[];
}

export interface TrafficPoint {
  up: number;
  down: number;
}

export interface CoreConnectionItem {
  id: string;
  metadata: {
    network?: string;
    type?: string;
    sourceIP?: string;
    sourcePort?: string;
    destinationIP?: string;
    destinationPort?: string;
    host?: string;
    processPath?: string;
  };
  upload: number;
  download: number;
  chains: string[];
  rule: string;
  rulePayload?: string;
  start?: string;
}

export interface CoreLogEntry {
  timestamp: string;
  level: string;
  message: string;
}

export interface SubscriptionMeta {
  title: string;
  upload?: number | null;
  download?: number | null;
  total?: number | null;
  expire?: number | null;
  updateIntervalHours?: number | null;
  updateAlways: boolean;
  supportUrl?: string | null;
  announce?: string | null;
  announceColor?: string | null;
}

export interface ImportedProxy {
  id: string;
  name: string;
  protocol: string;
  server: string;
  port: number;
  description?: string | null;
  delayMs?: number | null;
}

export interface SubscriptionProfile {
  id: string;
  source: string;
  isUrl: boolean;
  meta: SubscriptionMeta;
  proxies: ImportedProxy[];
  updatedAt: number;
}

const HWID_STORAGE_KEY = "aether_send_hwid";
const DNS_PREFS_STORAGE_KEY = "aether_dns_prefs_v1";

interface SavedDnsPrefs {
  dohUrl?: string;
  customMainDns?: string;
  smartDnsAiEnabled?: boolean;
  smartDnsAiUrl?: string;
  customSmartDns?: string;
}

export function loadSavedDnsPrefs(): SavedDnsPrefs {
  try {
    const raw = localStorage.getItem(DNS_PREFS_STORAGE_KEY);
    if (raw) return JSON.parse(raw) as SavedDnsPrefs;
  } catch {
    // Ignore storage read errors
  }
  return {};
}

export function saveDnsPrefs(patch: SavedDnsPrefs): void {
  try {
    const next = { ...loadSavedDnsPrefs(), ...patch };
    localStorage.setItem(DNS_PREFS_STORAGE_KEY, JSON.stringify(next));
  } catch {
    // Ignore storage errors
  }
}

function loadSendHwid(): boolean {
  try {
    const val = localStorage.getItem(HWID_STORAGE_KEY);
    return val === null ? true : val === "true";
  } catch {
    return true;
  }
}

interface AppState {
  activeSection: NavSection;
  routingMode: RoutingMode;
  proxyMode: ProxyMode;
  connectionState: ConnectionState;
  appVersion: string;
  appDataDir: string;
  mixedPort: number;
  controllerPort: number;
  vpnPermissionGranted: boolean;
  lastError: string | null;
  appVisible: boolean;

  configOptions: CoreConfigOptions;
  trafficUp: number;
  trafficDown: number;
  trafficUpTotal: number;
  trafficDownTotal: number;
  trafficHistory: TrafficPoint[];
  connections: CoreConnectionItem[];
  connectionsUploadTotal: number;
  connectionsDownloadTotal: number;
  logs: CoreLogEntry[];
  toasts: ToastItem[];

  sendHwid: boolean;
  profiles: SubscriptionProfile[];
  nodeDelays: Record<string, number>;
  pendingRouteDomain: string;
  installedApps: { name: string; packageName: string; isSystem: boolean }[];
  installedAppsLoaded: boolean;

  setActiveSection: (section: NavSection) => void;
  setRoutingMode: (mode: RoutingMode) => void;
  setProxyMode: (mode: ProxyMode) => void;
  setConnectionState: (state: ConnectionState) => void;
  setAppVisible: (visible: boolean) => void;
  setConfigOptions: (opts: Partial<CoreConfigOptions>) => void;
  setSendHwid: (enabled: boolean) => void;
  setProfiles: (profiles: SubscriptionProfile[]) => void;
  mergeNodeDelays: (delays: Record<string, number>) => void;
  setPendingRouteDomain: (domain: string) => void;
  setInstalledApps: (apps: { name: string; packageName: string; isSystem: boolean }[]) => void;
  applyCoreStatus: (status: {
    connectionState: ConnectionState;
    routingMode: RoutingMode;
    proxyMode: ProxyMode;
    mixedPort: number;
    controllerPort: number;
    vpnPermissionGranted: boolean;
    lastError?: string | null;
  }) => void;
  setBootstrapInfo: (info: {
    version: string;
    routingMode: RoutingMode;
    proxyMode: ProxyMode;
    connectionState: ConnectionState;
    appDataDir: string;
    mixedPort: number;
    controllerPort: number;
    vpnPermissionGranted: boolean;
    configOptions: CoreConfigOptions;
  }) => void;
  pushTraffic: (p: { up: number; down: number; upTotal: number; downTotal: number }) => void;
  setConnectionsSnapshot: (snap: {
    connections?: CoreConnectionItem[];
    uploadTotal?: number;
    downloadTotal?: number;
  }) => void;
  pushLog: (entry: CoreLogEntry) => void;
  setLogs: (entries: CoreLogEntry[]) => void;
  addToast: (toast: Omit<ToastItem, "id">, durationMs?: number) => void;
  removeToast: (id: string) => void;
}

const savedDns = loadSavedDnsPrefs();

const DEFAULT_CONFIG_OPTIONS: CoreConfigOptions = {
  routingMode: "rule",
  proxyMode: "vpn",
  blockQuic: false,
  ipv6: false,
  dohUrl: savedDns.dohUrl ?? "https://1.1.1.1/dns-query",
  smartDnsAiEnabled: savedDns.smartDnsAiEnabled ?? false,
  smartDnsAiUrl: savedDns.smartDnsAiUrl ?? "https://dns.dns-ai.ru/dns-query",
  localProxyEnabled: false,
  localProxyPort: 10810,
  disallowedApps: [],
};

export const useAppStore = create<AppState>((set) => ({
  activeSection: "home",
  routingMode: "rule",
  proxyMode: "vpn",
  connectionState: "disconnected",
  appVersion: "0.1.0",
  appDataDir: "",
  mixedPort: 7892,
  controllerPort: 9090,
  vpnPermissionGranted: false,
  lastError: null,
  appVisible: true,

  configOptions: DEFAULT_CONFIG_OPTIONS,
  trafficUp: 0,
  trafficDown: 0,
  trafficUpTotal: 0,
  trafficDownTotal: 0,
  trafficHistory: Array.from({ length: 30 }, () => ({ up: 0, down: 0 })),
  connections: [],
  connectionsUploadTotal: 0,
  connectionsDownloadTotal: 0,
  logs: [],
  toasts: [],

  sendHwid: loadSendHwid(),
  profiles: [],
  nodeDelays: {},
  pendingRouteDomain: "",
  installedApps: [],
  installedAppsLoaded: false,

  setActiveSection: (activeSection) => set({ activeSection }),
  setRoutingMode: (routingMode) =>
    set((s) => ({
      routingMode,
      configOptions: { ...s.configOptions, routingMode },
    })),
  setProxyMode: (proxyMode) =>
    set((s) => ({
      proxyMode,
      configOptions: { ...s.configOptions, proxyMode },
    })),
  setConnectionState: (connectionState) => set({ connectionState }),
  setAppVisible: (appVisible) => set({ appVisible }),
  setConfigOptions: (opts) =>
    set((s) => {
      const next = { ...s.configOptions, ...opts };
      if (
        opts.dohUrl !== undefined ||
        opts.smartDnsAiEnabled !== undefined ||
        opts.smartDnsAiUrl !== undefined
      ) {
        saveDnsPrefs({
          dohUrl: next.dohUrl,
          smartDnsAiEnabled: next.smartDnsAiEnabled,
          smartDnsAiUrl: next.smartDnsAiUrl,
        });
      }
      return {
        configOptions: next,
        routingMode: opts.routingMode ?? s.routingMode,
        proxyMode: opts.proxyMode ?? s.proxyMode,
      };
    }),
  setSendHwid: (enabled) => {
    try {
      localStorage.setItem(HWID_STORAGE_KEY, String(enabled));
    } catch {
      // Ignore storage errors
    }
    set({ sendHwid: enabled });
  },
  setProfiles: (profiles) => set({ profiles }),
  mergeNodeDelays: (delays) =>
    set((s) => ({ nodeDelays: { ...s.nodeDelays, ...delays } })),
  setPendingRouteDomain: (pendingRouteDomain) => set({ pendingRouteDomain }),
  setInstalledApps: (installedApps) =>
    set({ installedApps, installedAppsLoaded: true }),
  applyCoreStatus: (status) =>
    set((s) => ({
      connectionState: status.connectionState,
      routingMode: status.routingMode,
      proxyMode: status.proxyMode,
      mixedPort: status.mixedPort,
      controllerPort: status.controllerPort,
      vpnPermissionGranted: status.vpnPermissionGranted,
      lastError: status.lastError ?? null,
      configOptions: {
        ...s.configOptions,
        routingMode: status.routingMode,
        proxyMode: status.proxyMode,
      },
    })),
  setBootstrapInfo: (info) =>
    set(() => {
      const dns = loadSavedDnsPrefs();
      return {
        appVersion: info.version,
        routingMode: info.routingMode,
        proxyMode: info.proxyMode,
        connectionState: info.connectionState,
        appDataDir: info.appDataDir,
        mixedPort: info.mixedPort,
        controllerPort: info.controllerPort,
        vpnPermissionGranted: info.vpnPermissionGranted,
        configOptions: {
          ...info.configOptions,
          dohUrl: dns.dohUrl ?? info.configOptions.dohUrl,
          smartDnsAiEnabled: dns.smartDnsAiEnabled ?? info.configOptions.smartDnsAiEnabled,
          smartDnsAiUrl: dns.smartDnsAiUrl ?? info.configOptions.smartDnsAiUrl,
        },
      };
    }),
  pushTraffic: (p) =>
    set((s) => ({
      trafficUp: p.up,
      trafficDown: p.down,
      trafficUpTotal: p.upTotal,
      trafficDownTotal: p.downTotal,
      trafficHistory: [...s.trafficHistory.slice(-29), { up: p.up, down: p.down }],
    })),
  setConnectionsSnapshot: (snap) =>
    set({
      connections: Array.isArray(snap.connections) ? snap.connections : [],
      connectionsUploadTotal: snap.uploadTotal ?? 0,
      connectionsDownloadTotal: snap.downloadTotal ?? 0,
    }),
  pushLog: (entry) =>
    set((s) => ({
      logs: [...s.logs.slice(-499), entry],
    })),
  setLogs: (logs) => set({ logs }),
  addToast: (toast, durationMs = 5200) => {
    const id = `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    set((state) => ({
      toasts: [...state.toasts.slice(-4), { ...toast, id }],
    }));
    if (durationMs > 0) {
      window.setTimeout(() => {
        set((state) => ({
          toasts: state.toasts.filter((t) => t.id !== id),
        }));
      }, durationMs);
    }
  },
  removeToast: (id) =>
    set((state) => ({
      toasts: state.toasts.filter((t) => t.id !== id),
    })),
}));
