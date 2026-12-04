import React, { useCallback, useEffect, useState } from "react";
import {
  AlertTriangle,
  Copy,
  Download,
  ExternalLink,
  Gauge,
  Globe,
  KeyRound,
  Loader2,
  Play,
  Plus,
  Radar,
  RefreshCw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import {
  invokeSafe,
  isTauriRuntime,
  openExternalUrl,
  type CoreStatusPayload,
  type ScannedEndpoint,
  type WarpConstructorSettings,
  type WarpExportBundle,
  type WarpStateBundle,
  type WarpStateStore,
} from "../lib/tauriBridge";
import { useAppStore, type SubscriptionProfile } from "../store/appStore";
import { Tooltip } from "../components/ui/Tooltip";
import { ToggleSwitch } from "../components/ui/ToggleSwitch";
import {
  CUSTOM_DNS_SENTINEL,
  MAIN_DNS_PRESETS,
  normalizeDnsInput,
} from "../lib/dnsUtils";

type ImportUaMode = "auto" | "clash" | "v2raytun" | "happ" | "v2rayn";

const IMPORT_UA_STORAGE_KEY = "aether_import_ua_mode_v1";
const CUSTOM_HWID_STORAGE_KEY = "aether_custom_hwid_v1";

function loadSavedCustomHwid(): string {
  try {
    return localStorage.getItem(CUSTOM_HWID_STORAGE_KEY) || "";
  } catch {
    return "";
  }
}

const IMPORT_UA_OPTIONS: { id: ImportUaMode; label: string; uaLabel: string }[] = [
  { id: "auto", label: "Авто", uaLabel: "clash-verge/v2.0 → v2RayTun/3.12.0 → Happ/4.0.1 → v2rayN/7.12" },
  { id: "clash", label: "Clash / Mihomo", uaLabel: "clash-verge/v2.0" },
  { id: "v2raytun", label: "v2RayTun", uaLabel: "v2RayTun/3.12.0" },
  { id: "happ", label: "Happ", uaLabel: "Happ/4.0.1" },
  { id: "v2rayn", label: "v2rayN", uaLabel: "v2rayN/7.12" },
];

function loadSavedImportUaMode(): ImportUaMode {
  try {
    const val = localStorage.getItem(IMPORT_UA_STORAGE_KEY);
    if (
      val === "auto" ||
      val === "clash" ||
      val === "v2raytun" ||
      val === "happ" ||
      val === "v2rayn"
    ) {
      return val;
    }
  } catch {
    // Ignore storage issues
  }
  return "auto";
}

const PROTOCOL_FILTERS = [
  { id: "all", label: "Все" },
  { id: "vless", label: "VLESS" },
  { id: "hysteria2", label: "Hysteria2" },
  { id: "tuic", label: "TUIC" },
  { id: "trojan", label: "Trojan" },
  { id: "vmess", label: "VMess" },
  { id: "ss", label: "Shadowsocks" },
  { id: "wireguard", label: "WireGuard/AWG" },
  { id: "socks5", label: "SOCKS5" },
];

const WARP_PRESETS: {
  id: WarpConstructorSettings["preset"];
  title: string;
  desc: string;
}[] = [
  {
    id: "masque_h2",
    title: "MASQUE HTTP/2 (TCP) (рекомендуется)",
    desc: "Стабильный TLS/HTTP/2 162.159.198.2:443 — работает даже при блокировке UDP",
  },
  {
    id: "masque_quic",
    title: "MASQUE QUIC (UDP)",
    desc: "Быстрый UDP-режим HTTP/3 MASQUE (может ограничиваться провайдером)",
  },
  {
    id: "awg_cps",
    title: "AmneziaWG (WARP + CPS I1)",
    desc: "s1..s4=0, h1..h4=1..4 + пакет QUIC Initial (≥1200 байт) i1",
  },
  {
    id: "awg_junk",
    title: "AmneziaWG (WARP Junk)",
    desc: "Усиленный мусорный пресет jc=120, jmin=23, jmax=911 без i1",
  },
  {
    id: "wireguard",
    title: "Чистый WireGuard",
    desc: "Стандартный WARP WireGuard с байтами reserved и MTU 1280",
  },
];

const WARP_STORAGE_KEY = "aether_warp_constructor_v1";
const WARP_CUSTOM_DNS_KEY = "aether_warp_custom_dns_v1";

const DEFAULT_WARP_SETTINGS: WarpConstructorSettings = {
  enabled: true,
  preset: "masque_h2",
  dns: "https://1.1.1.1/dns-query",
  endpointMode: "default",
  customEndpoint: "",
  scannedEndpoint: "",
  dialerProxy: "",
  apiMirror: "",
};

function migrateLegacyWarpDns(dns: string): string {
  const norm = normalizeDnsInput(dns);
  if (!norm.ok) return "https://1.1.1.1/dns-query";
  if (dns.trim() === "1.1.1.1") return "https://1.1.1.1/dns-query";
  if (dns.trim() === "8.8.8.8") return "https://dns.google/dns-query";
  if (dns.trim() === "9.9.9.9") return "https://dns.quad9.net/dns-query";
  return norm.normalized;
}

function loadSavedWarpSettings(): WarpConstructorSettings {
  try {
    const raw = localStorage.getItem(WARP_STORAGE_KEY);
    if (raw) {
      const parsed = { ...DEFAULT_WARP_SETTINGS, ...JSON.parse(raw) };
      parsed.dns = migrateLegacyWarpDns(parsed.dns);
      return parsed;
    }
  } catch {
    // Ignore storage read issues
  }
  return DEFAULT_WARP_SETTINGS;
}

function loadSavedWarpCustomDns(fallback: string): string {
  try {
    const val = localStorage.getItem(WARP_CUSTOM_DNS_KEY);
    if (val !== null) return val;
  } catch {
    // Ignore storage read issues
  }
  return MAIN_DNS_PRESETS.some((p) => p.value === fallback) ? "" : fallback;
}

function formatBytesGiB(bytes: number): string {
  const gb = bytes / (1024 * 1024 * 1024);
  if (gb >= 1) return `${gb.toFixed(2)} ГБ`;
  const mb = bytes / (1024 * 1024);
  return `${mb.toFixed(1)} МБ`;
}

function formatExpire(ts: number): { text: string; expiringSoon: boolean } {
  const nowSec = Math.floor(Date.now() / 1000);
  const diffDays = Math.ceil((ts - nowSec) / 86400);
  const dateStr = new Date(ts * 1000).toLocaleDateString("ru-RU");
  return {
    text: dateStr,
    expiringSoon: diffDays <= 3,
  };
}

export const NodesWarpPage: React.FC = () => {
  const profiles = useAppStore((s) => s.profiles);
  const sendHwid = useAppStore((s) => s.sendHwid);
  const setSendHwid = useAppStore((s) => s.setSendHwid);
  const connectionState = useAppStore((s) => s.connectionState);
  const globalDohUrl = useAppStore((s) => s.configOptions.dohUrl);
  const nodeDelays = useAppStore((s) => s.nodeDelays);

  const setProfiles = useAppStore((s) => s.setProfiles);
  const mergeNodeDelays = useAppStore((s) => s.mergeNodeDelays);
  const applyCoreStatus = useAppStore((s) => s.applyCoreStatus);
  const addToast = useAppStore((s) => s.addToast);

  const [importInput, setImportInput] = useState("");
  const [importUaMode, setImportUaMode] = useState<ImportUaMode>(loadSavedImportUaMode);
  const [customHwid, setCustomHwid] = useState<string>(loadSavedCustomHwid);
  const [deviceHwid, setDeviceHwid] = useState<string>("");
  const [showHwidEditor, setShowHwidEditor] = useState(false);
  const [importing, setImporting] = useState(false);
  const [protocolFilter, setProtocolFilter] = useState("all");
  const [testingAll, setTestingAll] = useState(false);

  // WARP Constructor state
  const [warpSettings, setWarpSettings] = useState<WarpConstructorSettings>(
    loadSavedWarpSettings
  );
  const [warpDnsSelect, setWarpDnsSelect] = useState<string>("__global__");
  const [warpCustomDns, setWarpCustomDns] = useState<string>(() =>
    loadSavedWarpCustomDns(warpSettings.dns)
  );
  const [warpKeys, setWarpKeys] = useState<WarpStateStore>({});
  const [registeringWarp, setRegisteringWarp] = useState(false);
  const [scanningEndpoints, setScanningEndpoints] = useState(false);
  const [scannedList, setScannedList] = useState<ScannedEndpoint[]>([]);
  const [applyingWarp, setApplyingWarp] = useState(false);
  const [exportBundle, setExportBundle] = useState<WarpExportBundle | null>(null);
  const [exportTab, setExportTab] = useState<"conf" | "yaml" | "json">("yaml");

  const persistWarpLocal = useCallback((next: WarpConstructorSettings) => {
    setWarpSettings(next);
    try {
      localStorage.setItem(WARP_STORAGE_KEY, JSON.stringify(next));
    } catch {
      // Ignore storage quota errors
    }
  }, []);

  const loadProfiles = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const list = await invokeSafe<SubscriptionProfile[]>("get_profiles", undefined, {
      silent: true,
    });
    if (list) setProfiles(list);
  }, [setProfiles]);

  const loadWarpState = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const bundle = await invokeSafe<WarpStateBundle>("get_warp_state", undefined, {
      silent: true,
    });
    if (bundle) {
      setWarpKeys(bundle.state);
    }
  }, []);

  const loadDeviceHwid = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const hwid = await invokeSafe<string>("get_device_hwid", undefined, {
      silent: true,
    });
    if (hwid) setDeviceHwid(hwid);
  }, []);

  useEffect(() => {
    loadProfiles();
    loadWarpState();
    loadDeviceHwid();
  }, [loadProfiles, loadWarpState, loadDeviceHwid]);

  const effectiveCustomHwid = customHwid.trim() || null;

  const handleImport = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!importInput.trim()) return;
    setImporting(true);
    try {
      const profile = await invokeSafe<SubscriptionProfile>(
        "import_subscription",
        {
          input: importInput,
          options: {
            sendHwid,
            hwid: effectiveCustomHwid,
            userAgentMode: importUaMode,
          },
          userAgent: importUaMode,
        },
        { errorTitle: "Ошибка импорта" }
      );
      if (profile) {
        setImportInput("");
        await loadProfiles();
        addToast({
          variant: "success",
          title: `Импортировано: ${profile.meta.title}`,
          description: `Загружено узлов: ${profile.proxies.length}`,
        });
      }
    } finally {
      setImporting(false);
    }
  };

  const handleRefresh = async (profileId: string) => {
    const updated = await invokeSafe<SubscriptionProfile>(
      "refresh_subscription",
      {
        profileId,
        options: {
          sendHwid,
          hwid: effectiveCustomHwid,
          userAgentMode: importUaMode,
        },
        userAgent: importUaMode,
      },
      { errorTitle: "Ошибка обновления подписки" }
    );
    if (updated) {
      await loadProfiles();
      addToast({
        variant: "success",
        title: "Подписка обновлена",
        description: `${updated.meta.title}: ${updated.proxies.length} узлов`,
      });
    }
  };

  const handleDelete = async (profileId: string) => {
    const updated = await invokeSafe<SubscriptionProfile[]>(
      "delete_subscription",
      { profileId },
      { errorTitle: "Ошибка удаления профиля" }
    );
    if (updated) {
      setProfiles(updated);
    }
  };

  const allProxies = profiles.flatMap((p) => p.proxies);
  const filteredProxies = allProxies.filter((n) =>
    protocolFilter === "all" ? true : n.protocol === protocolFilter
  );

  const handleTestAllDelays = async () => {
    if (filteredProxies.length === 0) return;
    setTestingAll(true);
    try {
      const delays = await invokeSafe<Record<string, number>>(
        "test_proxies_delay",
        { names: filteredProxies.map((p) => p.name) },
        { errorTitle: "Ошибка теста задержек" }
      );
      if (delays) {
        mergeNodeDelays(delays);
        addToast({
          variant: "success",
          title: "Проверка задержек завершена",
          description: `Ответили узлов: ${Object.keys(delays).length} из ${filteredProxies.length}`,
        });
      }
    } finally {
      setTestingAll(false);
    }
  };

  const handleRegisterWarp = async (force = false) => {
    setRegisteringWarp(true);
    try {
      const mirrorTrimmed = (warpSettings.apiMirror ?? "").trim();
      const res = await invokeSafe<WarpStateStore>(
        "register_warp",
        { force, apiMirror: mirrorTrimmed || null },
        { errorTitle: "Ошибка регистрации WARP в Cloudflare API" }
      );
      if (res) {
        setWarpKeys(res);
        addToast({
          variant: "success",
          title: "Устройства WARP зарегистрированы",
          description: "Созданы отдельные Device ID для WireGuard/AWG и MASQUE.",
        });
      }
    } finally {
      setRegisteringWarp(false);
    }
  };

  const isMasquePreset =
    warpSettings.preset === "masque_quic" || warpSettings.preset === "masque_h2";

  const handleScanEndpoints = async () => {
    setScanningEndpoints(true);
    try {
      const list = await invokeSafe<ScannedEndpoint[]>(
        "scan_warp_endpoints",
        { mode: isMasquePreset ? "masque" : "wg" },
        { errorTitle: "Ошибка сканирования эндпоинтов" }
      );
      if (list) {
        setScannedList(list);
        if (list.length > 0) {
          persistWarpLocal({
            ...warpSettings,
            endpointMode: "auto",
            scannedEndpoint: list[0].endpoint,
          });
          addToast({
            variant: "success",
            title: `Найдено живых точек: ${list.length}`,
            description: `Лучший: ${list[0].endpoint} (${list[0].rttMs} мс)`,
          });
        } else {
          addToast({
            variant: "warning",
            title: "Эндпоинты не ответили по UDP",
            description:
              "Если провайдер глушит UDP, переключитесь на MASQUE HTTP/2 (TCP).",
          });
        }
      }
    } finally {
      setScanningEndpoints(false);
    }
  };

  const resolveEffectiveWarpDns = (): string | null => {
    if (warpDnsSelect === "__global__") {
      return globalDohUrl || "https://1.1.1.1/dns-query";
    }
    if (warpDnsSelect !== CUSTOM_DNS_SENTINEL) {
      return warpDnsSelect;
    }
    const check = normalizeDnsInput(warpCustomDns);
    if (!check.ok) {
      addToast({
        variant: "error",
        title: "Некорректный DNS в Конструкторе WARP",
        description: check.error,
      });
      return null;
    }
    try {
      localStorage.setItem(WARP_CUSTOM_DNS_KEY, warpCustomDns.trim());
    } catch {
      // Ignore storage error
    }
    return check.normalized;
  };

  const handleApplyAndRunWarp = async () => {
    const dnsVal = resolveEffectiveWarpDns();
    if (!dnsVal) return;

    setApplyingWarp(true);
    try {
      const next = { ...warpSettings, dns: dnsVal, enabled: true };
      persistWarpLocal(next);
      const status = await invokeSafe<CoreStatusPayload>(
        "apply_warp_settings",
        { settings: next, startCoreNow: true },
        { errorTitle: "Ошибка запуска WARP в Aether" }
      );
      if (status) {
        applyCoreStatus(status);
        await loadWarpState();
        addToast({
          variant: "success",
          title: "WARP применён и запущен",
          description: `Пресет: ${
            WARP_PRESETS.find((p) => p.id === next.preset)?.title ?? next.preset
          }`,
        });
      }
    } finally {
      setApplyingWarp(false);
    }
  };

  const handleExportConfigs = async () => {
    const dnsVal = resolveEffectiveWarpDns();
    if (!dnsVal) return;
    const next = { ...warpSettings, dns: dnsVal };
    persistWarpLocal(next);
    const res = await invokeSafe<WarpExportBundle>(
      "export_warp_configs",
      { settings: next },
      { errorTitle: "Ошибка генерации экспорта WARP" }
    );
    if (res) {
      setExportBundle(res);
    }
  };

  const activeExportText = exportBundle
    ? exportTab === "conf"
      ? exportBundle.awgConf
      : exportTab === "json"
        ? exportBundle.xrayJson
        : exportBundle.clashYaml
    : "";

  const handleCopyExport = async () => {
    if (!activeExportText) return;
    try {
      await navigator.clipboard.writeText(activeExportText);
      addToast({ variant: "success", title: "Конфиг скопирован в буфер обмена" });
    } catch {
      addToast({ variant: "error", title: "Не удалось скопировать в буфер обмена" });
    }
  };

  const handleDownloadExport = () => {
    if (!activeExportText) return;
    const ext = exportTab === "conf" ? "conf" : exportTab === "json" ? "json" : "yaml";
    const blob = new Blob([activeExportText], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `aether-warp.${ext}`;
    a.click();
    URL.revokeObjectURL(url);
  };

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <div>
        <h1 className="text-xl font-semibold text-zinc-100">Узлы и конструктор WARP</h1>
        <p className="mt-1 text-xs text-zinc-400">
          Автономный конструктор Cloudflare WARP (MASQUE + AmneziaWG) и универсальный импорт сторонних подписок/ключей
        </p>
      </div>

      {/* Autonomous WARP Constructor */}
      <section className="glass-card rounded-2xl p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-5 w-5 text-[var(--accent)]" />
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">
                Автономный конструктор WARP (Cloudflare v0a4471)
              </h2>
              <p className="text-[11px] text-zinc-500">
                Прямая регистрация без ботов • WG/AWG ID: {warpKeys.wg ? warpKeys.wg.deviceId.slice(0, 8) : "не создан"} • MASQUE ID:{" "}
                {warpKeys.masque ? warpKeys.masque.deviceId.slice(0, 8) : "не создан"}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={registeringWarp}
              onClick={() => handleRegisterWarp(!warpKeys.wg || !warpKeys.masque ? false : true)}
              className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl border border-white/10 bg-white/[0.04] px-3.5 py-2 text-xs font-medium text-zinc-200 transition hover:bg-white/[0.09] disabled:opacity-50"
            >
              {registeringWarp ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <KeyRound className="h-3.5 w-3.5 text-[var(--accent)]" />
              )}
              <span>
                {warpKeys.wg && warpKeys.masque
                  ? "Перевыпустить ключи"
                  : "Зарегистрировать WARP"}
              </span>
            </button>

            <button
              type="button"
              disabled={applyingWarp}
              onClick={handleApplyAndRunWarp}
              className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl bg-[var(--accent)] px-4 py-2 text-xs font-semibold text-[var(--accent-foreground)] shadow-glow transition hover:brightness-110 disabled:opacity-50"
            >
              {applyingWarp ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Play className="h-3.5 w-3.5" />
              )}
              <span>Применить и запустить в Aether</span>
            </button>
          </div>
        </div>

        {/* Presets */}
        <div className="mt-4 grid gap-2 sm:grid-cols-2 lg:grid-cols-5">
          {WARP_PRESETS.map((p) => {
            const active = warpSettings.preset === p.id;
            return (
              <button
                key={p.id}
                type="button"
                onClick={() => persistWarpLocal({ ...warpSettings, preset: p.id })}
                className={`flex min-h-[44px] flex-col justify-between rounded-xl border p-3 text-left transition ${
                  active
                    ? "border-[var(--accent)] bg-white/[0.08]"
                    : "border-white/[0.07] bg-black/25 hover:bg-white/[0.04]"
                }`}
              >
                <div className="text-xs font-semibold text-zinc-100">{p.title}</div>
                <div className="mt-1.5 text-[10px] leading-relaxed text-zinc-400">
                  {p.desc}
                </div>
              </button>
            );
          })}
        </div>

        {/* Endpoint + Relay + Scanner (DNS managed in Network & DNS, optional override in export spoiler) */}
        <div className="mt-4 grid gap-3 md:grid-cols-2">
          <div className="rounded-xl border border-white/[0.07] bg-black/25 p-3">
            <label className="text-xs font-medium text-zinc-400">Конечная точка (Endpoint)</label>
            <select
              value={warpSettings.endpointMode}
              onChange={(e) =>
                persistWarpLocal({
                  ...warpSettings,
                  endpointMode: e.target.value as WarpConstructorSettings["endpointMode"],
                })
              }
              className="mt-2 min-h-[44px] w-full rounded-lg border border-white/10 bg-zinc-900 px-2.5 py-2 text-xs text-zinc-100 focus:border-[var(--accent)] focus:outline-none"
            >
              <option value="default">По умолчанию</option>
              <option value="auto">Автоскан лучшего порта/IP</option>
              <option value="relay">Через мой Relay-узел (dialer-proxy)</option>
              <option value="custom">Свой IP:порт</option>
            </select>
          </div>

          <div className="rounded-xl border border-white/[0.07] bg-black/25 p-3">
            {warpSettings.endpointMode === "custom" ? (
              <>
                <label className="text-xs font-medium text-zinc-400">Свой IP:порт</label>
                <input
                  type="text"
                  value={warpSettings.customEndpoint}
                  onChange={(e) =>
                    persistWarpLocal({ ...warpSettings, customEndpoint: e.target.value })
                  }
                  placeholder="162.159.193.10:2408"
                  className="mt-2 min-h-[44px] w-full rounded-lg border border-white/10 bg-black/40 px-3 py-2 font-mono text-xs text-zinc-100 focus:border-[var(--accent)] focus:outline-none"
                />
              </>
            ) : warpSettings.endpointMode === "relay" ? (
              <>
                <label className="text-xs font-medium text-zinc-400">
                  Узел-прокладка (dialer-proxy)
                </label>
                <select
                  value={warpSettings.dialerProxy}
                  onChange={(e) =>
                    persistWarpLocal({ ...warpSettings, dialerProxy: e.target.value })
                  }
                  className="mt-2 min-h-[44px] w-full rounded-lg border border-white/10 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 focus:border-[var(--accent)] focus:outline-none"
                >
                  <option value="">Выберите сторонний узел...</option>
                  {allProxies.map((p) => (
                    <option key={p.id} value={p.name}>
                      {p.name} ({p.protocol})
                    </option>
                  ))}
                </select>
              </>
            ) : (
              <div className="flex h-full flex-col justify-between">
                <span className="text-xs font-medium text-zinc-400">
                  Локальный сканер эндпоинтов
                </span>
                <button
                  type="button"
                  disabled={scanningEndpoints}
                  onClick={handleScanEndpoints}
                  className="mt-2 inline-flex min-h-[44px] items-center justify-center gap-1.5 rounded-lg border border-white/10 bg-white/[0.05] px-3 py-2 text-xs font-medium text-zinc-100 transition hover:bg-white/[0.1] disabled:opacity-50"
                >
                  {scanningEndpoints ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Radar className="h-3.5 w-3.5 text-[var(--accent)]" />
                  )}
                  <span>
                    {isMasquePreset
                      ? "Сканировать порты home-edge + H2"
                      : "Сканировать Anycast Cloudflare (топ-10)"}
                  </span>
                </button>
              </div>
            )}
          </div>
        </div>

        {scannedList.length > 0 && (
          <div className="mt-3 rounded-xl border border-white/[0.07] bg-black/25 p-3">
            <div className="mb-2 text-[11px] font-medium text-zinc-400">
              Найденные точки подключения (клик — выбрать):
            </div>
            <div className="flex flex-wrap gap-1.5">
              {scannedList.map((ep) => {
                const selected = warpSettings.scannedEndpoint === ep.endpoint;
                return (
                  <button
                    key={`${ep.endpoint}-${ep.transport}`}
                    type="button"
                    onClick={() =>
                      persistWarpLocal({
                        ...warpSettings,
                        endpointMode: "auto",
                        scannedEndpoint: ep.endpoint,
                      })
                    }
                    className={`min-h-[44px] rounded-xl px-3 py-2 font-mono text-xs transition ${
                      selected
                        ? "bg-[var(--accent)] text-[var(--accent-foreground)]"
                        : "border border-white/10 bg-white/[0.03] text-zinc-300 hover:bg-white/[0.08]"
                    }`}
                  >
                    {ep.endpoint} • {ep.rttMs} мс ({ep.transport})
                  </button>
                );
              })}
            </div>
          </div>
        )}

        {/* Export section */}
        <details className="mt-4 rounded-xl border border-white/[0.07] bg-black/20 p-3">
          <summary className="cursor-pointer text-xs font-medium text-zinc-300 select-none">
            Параметры экспорта (DNS для .conf / .yaml / .json)
          </summary>
          <div className="mt-3 flex flex-col gap-2">
            <select
              value={warpDnsSelect}
              onChange={(e) => {
                const val = e.target.value;
                setWarpDnsSelect(val);
                if (val === "__global__") {
                  persistWarpLocal({ ...warpSettings, dns: globalDohUrl });
                } else if (val !== CUSTOM_DNS_SENTINEL) {
                  persistWarpLocal({ ...warpSettings, dns: val });
                }
              }}
              className="min-h-[44px] rounded-lg border border-white/10 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 focus:border-[var(--accent)] focus:outline-none"
            >
              <option value="__global__">
                Использовать общий DNS из «Сеть и DNS» ({globalDohUrl})
              </option>
              {MAIN_DNS_PRESETS.map((d) => (
                <option key={d.id} value={d.value}>
                  {d.label}
                </option>
              ))}
              <option value={CUSTOM_DNS_SENTINEL}>Свой DNS</option>
            </select>

            {warpDnsSelect === CUSTOM_DNS_SENTINEL && (() => {
              const check = normalizeDnsInput(warpCustomDns);
              return (
                <div className="flex flex-col gap-1">
                  <input
                    type="text"
                    value={warpCustomDns}
                    onChange={(e) => {
                      const val = e.target.value;
                      setWarpCustomDns(val);
                      try {
                        localStorage.setItem(WARP_CUSTOM_DNS_KEY, val);
                      } catch {
                        // Ignore storage errors
                      }
                      const n = normalizeDnsInput(val);
                      if (n.ok) {
                        persistWarpLocal({ ...warpSettings, dns: n.normalized });
                      }
                    }}
                    placeholder="1.1.1.1, dns.malw.link или https://..."
                    className="min-h-[44px] w-full rounded-lg border border-white/10 bg-black/40 px-3 py-2 font-mono text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-[var(--accent)] focus:outline-none"
                  />
                  {!check.ok ? (
                    <span className="text-[10px] text-rose-400">{check.error}</span>
                  ) : check.strippedTemplate ? (
                    <span className="text-[10px] text-emerald-400">
                      Шаблон {"{?dns}"} убран: {check.normalized}
                    </span>
                  ) : check.autoDoH ? (
                    <span className="text-[10px] text-emerald-400">
                      DoH: {check.normalized}
                    </span>
                  ) : (
                    <span className="text-[10px] text-zinc-500">
                      IPv4, DoH (https://), DoT (tls://) или DoQ (quic://)
                    </span>
                  )}
                </div>
              );
            })()}
          </div>
        </details>

        {/* Advanced API mirror spoiler */}
        <details className="mt-2.5 rounded-xl border border-white/[0.07] bg-black/20 p-3">
          <summary className="cursor-pointer text-xs font-medium text-zinc-300 select-none">
            Дополнительно: свой URL зеркала API WARP
          </summary>
          <div className="mt-3 flex flex-col gap-1.5">
            <label className="text-[11px] text-zinc-400">
              Свой URL зеркала API WARP (если провайдер режет IP Cloudflare)
            </label>
            <input
              type="text"
              value={warpSettings.apiMirror ?? ""}
              onChange={(e) =>
                persistWarpLocal({ ...warpSettings, apiMirror: e.target.value })
              }
              placeholder="https://api.cloudflareclient.com (по умолчанию пусто)"
              className="min-h-[44px] w-full rounded-lg border border-white/10 bg-black/40 px-3 py-2 font-mono text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-[var(--accent)] focus:outline-none"
            />
            <span className="text-[10px] text-zinc-500">
              Оставьте пустым: сначала используется DoH + встроенная фрагментация TLS ClientHello, затем прямой запрос и активный прокси mihomo.
            </span>
          </div>
        </details>

        <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-white/[0.07] pt-3.5">
          <button
            type="button"
            onClick={handleExportConfigs}
            className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl border border-white/10 bg-white/[0.04] px-3.5 py-2 text-xs font-medium text-zinc-200 transition hover:bg-white/[0.09]"
          >
            <Download className="h-3.5 w-3.5" />
            <span>Сформировать экспорт (.conf / .yaml / .json)</span>
          </button>

          {exportBundle && (
            <div className="flex flex-wrap items-center gap-1.5">
              {(["yaml", "conf", "json"] as const).map((t) => (
                <button
                  key={t}
                  type="button"
                  onClick={() => setExportTab(t)}
                  className={`min-h-[44px] rounded-xl px-3 py-2 text-xs font-medium ${
                    exportTab === t
                      ? "bg-[var(--accent)] text-[var(--accent-foreground)]"
                      : "bg-white/[0.04] text-zinc-400"
                  }`}
                >
                  {t === "conf" ? "AmneziaWG .conf" : t === "json" ? "Xray .json" : "Clash .yaml"}
                </button>
              ))}
              <button
                type="button"
                onClick={handleCopyExport}
                className="flex min-h-[44px] min-w-[44px] items-center justify-center rounded-xl border border-white/10 bg-white/[0.04] p-2 text-zinc-300 hover:bg-white/[0.09]"
                aria-label="Копировать конфиг"
              >
                <Copy className="h-4 w-4" />
              </button>
              <button
                type="button"
                onClick={handleDownloadExport}
                className="flex min-h-[44px] min-w-[44px] items-center justify-center rounded-xl border border-white/10 bg-white/[0.04] p-2 text-zinc-300 hover:bg-white/[0.09]"
                aria-label="Скачать файл конфига"
              >
                <Download className="h-4 w-4" />
              </button>
            </div>
          )}
        </div>

        {exportBundle && (
          <pre className="mt-3 max-h-56 overflow-auto rounded-xl border border-white/[0.07] bg-black/40 p-3 font-mono text-[11px] text-zinc-300 selectable">
            {activeExportText}
          </pre>
        )}
      </section>

      {/* Universal Importer */}
      <section className="glass-card rounded-2xl p-5">
        <h2 className="text-sm font-semibold text-zinc-100">Универсальный импорт</h2>
        <p className="mt-1 text-xs text-zinc-500">
          Вставьте HTTPS-подписку, диплинк (aether://, v2raytun://, happ://, clash://), прямую ссылку ключа или содержимое YAML / AWG .conf
        </p>

        <form onSubmit={handleImport} className="mt-3 flex flex-col gap-2.5">
          <textarea
            rows={2}
            value={importInput}
            onChange={(e) => setImportInput(e.target.value)}
            placeholder="https://..., vless://..., hy2://..., aether://import/..., или вставьте YAML / AmneziaWG .conf"
            className="w-full rounded-xl border border-white/10 bg-black/30 px-3.5 py-2.5 font-mono text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-[var(--accent)] focus:outline-none"
          />
          <div className="flex flex-wrap items-center justify-between gap-2.5">
            <div className="flex flex-wrap items-center gap-3">
              <div className="flex items-center gap-2 rounded-lg border border-white/10 bg-black/25 px-2.5 py-1">
                <span className="text-[11px] text-zinc-400">X-HWID</span>
                <ToggleSwitch
                  checked={sendHwid}
                  onChange={() => setSendHwid(!sendHwid)}
                  ariaLabel="Отправлять заголовок X-HWID при импорте"
                />
                <button
                  type="button"
                  onClick={() => setShowHwidEditor((v) => !v)}
                  className="min-h-[44px] rounded-lg border border-white/10 bg-white/[0.04] px-3 py-2 text-xs text-zinc-300 transition hover:bg-white/[0.1]"
                >
                  {customHwid.trim() ? "Свой ID" : "Задать"}
                </button>
              </div>
              <span className="text-[11px] text-zinc-500">
                {importUaMode === "auto"
                  ? "Auto-UA: clash-verge/v2.0 → v2RayTun/3.12.0 → Happ/4.0.1 → v2rayN/7.12"
                  : `Клиент: ${IMPORT_UA_OPTIONS.find((o) => o.id === importUaMode)?.uaLabel} (строго 1 запрос)`}
              </span>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <select
                value={importUaMode}
                onChange={(e) => {
                  const nextMode = e.target.value as ImportUaMode;
                  setImportUaMode(nextMode);
                  try {
                    localStorage.setItem(IMPORT_UA_STORAGE_KEY, nextMode);
                  } catch {
                    // Ignore storage issues
                  }
                }}
                aria-label="Выбор User-Agent клиента"
                className="min-h-[44px] rounded-xl border border-white/10 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 focus:border-[var(--accent)] focus:outline-none"
              >
                {IMPORT_UA_OPTIONS.map((opt) => (
                  <option key={opt.id} value={opt.id}>
                    {opt.label}
                  </option>
                ))}
              </select>

              <button
                type="submit"
                disabled={importing || !importInput.trim()}
                className="inline-flex min-h-[44px] items-center justify-center gap-1.5 rounded-xl bg-[var(--accent)] px-5 py-2 text-xs font-semibold text-[var(--accent-foreground)] transition hover:brightness-110 disabled:opacity-50"
              >
                {importing ? <Loader2 className="h-4 w-4 animate-spin" /> : <Plus className="h-4 w-4" />}
                <span>Импортировать</span>
              </button>
            </div>
          </div>

          {showHwidEditor && (
            <div className="rounded-xl border border-white/[0.08] bg-black/30 p-3 text-xs">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-[11px] text-zinc-400">
                  Активный X-HWID:{" "}
                  <code className="font-mono text-zinc-200 selectable">
                    {customHwid.trim() || deviceHwid || "авто-UUID устройства"}
                  </code>
                </span>
                <button
                  type="button"
                  onClick={async () => {
                    const val = customHwid.trim() || deviceHwid;
                    if (!val) return;
                    try {
                      await navigator.clipboard.writeText(val);
                      addToast({ variant: "success", title: "X-HWID скопирован" });
                    } catch {
                      addToast({ variant: "error", title: "Не удалось скопировать" });
                    }
                  }}
                  className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl border border-white/10 bg-white/[0.04] px-3 py-2 text-xs text-zinc-300 hover:bg-white/[0.09]"
                >
                  <Copy className="h-3 w-3" />
                  <span>Копировать</span>
                </button>
              </div>
              <div className="mt-2 flex items-center gap-2">
                <input
                  type="text"
                  value={customHwid}
                  onChange={(e) => {
                    const v = e.target.value;
                    setCustomHwid(v);
                    try {
                      localStorage.setItem(CUSTOM_HWID_STORAGE_KEY, v);
                    } catch {
                      // Ignore storage issues
                    }
                  }}
                  placeholder="Свой X-HWID (оставьте пустым для ID этого устройства)"
                  className="min-h-[44px] w-full rounded-lg border border-white/10 bg-black/40 px-3 py-2 font-mono text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-[var(--accent)] focus:outline-none"
                />
                {customHwid.trim() && (
                  <button
                    type="button"
                    onClick={() => {
                      setCustomHwid("");
                      try {
                        localStorage.removeItem(CUSTOM_HWID_STORAGE_KEY);
                      } catch {
                        // Ignore storage issues
                      }
                    }}
                    className="min-h-[44px] shrink-0 rounded-xl border border-white/10 bg-white/[0.04] px-3.5 py-2 text-xs text-zinc-300 hover:bg-white/[0.09]"
                  >
                    Сбросить
                  </button>
                )}
              </div>
            </div>
          )}
        </form>
      </section>

      {/* Subscription Cards */}
      {profiles.length > 0 && (
        <section className="grid gap-3.5 md:grid-cols-2">
          {profiles.map((prof) => {
            const used = (prof.meta.upload ?? 0) + (prof.meta.download ?? 0);
            const total = prof.meta.total ?? 0;
            const pct = total > 0 ? Math.min(100, (used / total) * 100) : 0;
            const exp = prof.meta.expire ? formatExpire(prof.meta.expire) : null;

            return (
              <div key={prof.id} className="glass-card flex flex-col gap-3 rounded-2xl p-4">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <h3 className="truncate text-sm font-semibold text-zinc-100">
                        {prof.meta.title}
                      </h3>
                      <span className="rounded-md bg-white/[0.06] px-2 py-0.5 text-[11px] text-zinc-300">
                        {prof.proxies.length} узл.
                      </span>
                    </div>
                    <p className="mt-0.5 truncate font-mono text-[11px] text-zinc-500">
                      {prof.source}
                    </p>
                  </div>

                  <div className="flex items-center gap-1">
                    {prof.isUrl && (
                      <Tooltip content="Обновить подписку" placement="top">
                        <button
                          type="button"
                          onClick={() => handleRefresh(prof.id)}
                          className="flex min-h-[44px] min-w-[44px] items-center justify-center rounded-xl text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-100"
                          aria-label="Обновить подписку"
                        >
                          <RefreshCw className="h-4 w-4" />
                        </button>
                      </Tooltip>
                    )}
                    <Tooltip content="Удалить профиль" placement="top">
                      <button
                        type="button"
                        onClick={() => handleDelete(prof.id)}
                        className="flex min-h-[44px] min-w-[44px] items-center justify-center rounded-xl text-zinc-400 hover:bg-rose-500/20 hover:text-rose-300"
                        aria-label="Удалить профиль"
                      >
                        <Trash2 className="h-4 w-4" />
                      </button>
                    </Tooltip>
                  </div>
                </div>

                {total > 0 && (
                  <div>
                    <div className="mb-1 flex justify-between text-[11px] text-zinc-400">
                      <span>
                        Использовано: {formatBytesGiB(used)} / {formatBytesGiB(total)}
                      </span>
                      <span>{pct.toFixed(0)}%</span>
                    </div>
                    <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/[0.08]">
                      <div
                        className="h-full rounded-full bg-[var(--accent)]"
                        style={{ width: `${pct}%` }}
                      />
                    </div>
                  </div>
                )}

                <div className="flex flex-wrap items-center gap-2 text-[11px]">
                  {exp && (
                    <span
                      className={`inline-flex items-center gap-1 rounded-md px-2 py-0.5 ${
                        exp.expiringSoon
                          ? "bg-amber-500/20 text-amber-300"
                          : "bg-white/[0.04] text-zinc-400"
                      }`}
                    >
                      {exp.expiringSoon && <AlertTriangle className="h-3 w-3" />}
                      До {exp.text}
                    </span>
                  )}
                  {prof.meta.supportUrl && (
                    <button
                      type="button"
                      onClick={() => void openExternalUrl(prof.meta.supportUrl!)}
                      className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl px-2 text-xs text-zinc-300 hover:bg-white/[0.06] hover:text-zinc-100"
                    >
                      <ExternalLink className="h-3.5 w-3.5" />
                      Поддержка
                    </button>
                  )}
                </div>

                {prof.meta.announce && (
                  <div
                    className="rounded-xl border border-white/[0.08] bg-white/[0.03] px-3 py-2 text-[11px]"
                    style={{
                      color: prof.meta.announceColor ?? "#d4d4d8",
                    }}
                  >
                    {prof.meta.announce}
                  </div>
                )}
              </div>
            );
          })}
        </section>
      )}

      {/* Nodes list with protocol filter + batch delay test */}
      <section className="glass-card rounded-2xl p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
            <Globe className="h-4 w-4 text-[var(--accent)]" />
            <span>Импортированные узлы ({filteredProxies.length})</span>
          </div>

          <button
            type="button"
            disabled={testingAll || connectionState !== "connected" || filteredProxies.length === 0}
            onClick={handleTestAllDelays}
            className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl bg-[var(--accent)] px-4 py-2 text-xs font-semibold text-[var(--accent-foreground)] transition hover:brightness-110 disabled:opacity-50"
          >
            {testingAll ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Gauge className="h-3.5 w-3.5" />}
            <span>Тест задержек</span>
          </button>
        </div>

        <div className="mt-3 flex flex-wrap gap-1.5">
          {PROTOCOL_FILTERS.map((f) => {
            const active = protocolFilter === f.id;
            return (
              <button
                key={f.id}
                type="button"
                onClick={() => setProtocolFilter(f.id)}
                className={`min-h-[44px] rounded-xl px-3 py-2 text-xs font-medium transition ${
                  active
                    ? "bg-[var(--accent)] text-[var(--accent-foreground)]"
                    : "bg-white/[0.04] text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-200"
                }`}
              >
                {f.label}
              </button>
            );
          })}
        </div>

        {filteredProxies.length === 0 ? (
          <div className="mt-4 rounded-xl border border-dashed border-white/[0.08] bg-black/20 py-8 text-center text-xs text-zinc-500">
            Узлы не найдены. Импортируйте подписку или ключ выше.
          </div>
        ) : (
          <div className="mt-4 grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
            {filteredProxies.map((node) => {
              const ms = nodeDelays[node.name];
              return (
                <div
                  key={node.id}
                  className="flex items-center justify-between gap-2 rounded-xl border border-white/[0.07] bg-black/25 px-3 py-2.5"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span className="truncate text-xs font-medium text-zinc-100">
                        {node.name}
                      </span>
                      {node.description && (
                        <Tooltip content={node.description} placement="top">
                          <span className="cursor-help rounded bg-white/10 px-1 text-[10px] text-zinc-300">
                            i
                          </span>
                        </Tooltip>
                      )}
                    </div>
                    <div className="mt-0.5 flex items-center gap-1.5 font-mono text-[10px] text-zinc-500">
                      <span className="uppercase text-zinc-400">{node.protocol}</span>
                      <span>•</span>
                      <span className="truncate">
                        {node.server}:{node.port}
                      </span>
                    </div>
                  </div>

                  <span
                    className={`shrink-0 rounded-md px-2 py-0.5 font-mono text-[11px] ${
                      ms
                        ? ms < 180
                          ? "bg-emerald-500/15 text-emerald-300"
                          : "bg-amber-500/15 text-amber-300"
                        : "bg-white/[0.04] text-zinc-500"
                    }`}
                  >
                    {ms ? `${ms} мс` : "—"}
                  </span>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
};
