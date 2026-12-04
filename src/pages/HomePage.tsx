import React, { useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Compass,
  Loader2,
  Power,
  RefreshCw,
  Shield,
  Sliders,
} from "lucide-react";
import { useAppStore, type RoutingMode } from "../store/appStore";
import {
  invokeSafe,
  isTauriRuntime,
  requestVpnPermission,
  type CoreStatusPayload,
} from "../lib/tauriBridge";

const ROUTING_MODES: { id: RoutingMode; title: string; hint: string }[] = [
  {
    id: "rule",
    title: "По правилам",
    hint: "Умная маршрутизация по категориям, РФ и пользовательским доменам",
  },
  {
    id: "global",
    title: "Глобальный",
    hint: "Весь трафик направляется через выбранный прокси-маршрут",
  },
  {
    id: "direct",
    title: "Напрямую",
    hint: "Все соединения идут напрямую без туннелирования",
  },
];

function formatRate(bytesPerSec: number): string {
  if (bytesPerSec < 1024) return `${bytesPerSec} Б/с`;
  if (bytesPerSec < 1024 * 1024) return `${(bytesPerSec / 1024).toFixed(1)} КБ/с`;
  return `${(bytesPerSec / (1024 * 1024)).toFixed(2)} МБ/с`;
}

export const HomePage: React.FC = () => {
  const routingMode = useAppStore((s) => s.routingMode);
  const connectionState = useAppStore((s) => s.connectionState);
  const mixedPort = useAppStore((s) => s.mixedPort);
  const controllerPort = useAppStore((s) => s.controllerPort);
  const vpnPermissionGranted = useAppStore((s) => s.vpnPermissionGranted);
  const lastError = useAppStore((s) => s.lastError);
  const trafficUp = useAppStore((s) => s.trafficUp);
  const trafficDown = useAppStore((s) => s.trafficDown);
  const trafficHistory = useAppStore((s) => s.trafficHistory);

  const setRoutingMode = useAppStore((s) => s.setRoutingMode);
  const applyCoreStatus = useAppStore((s) => s.applyCoreStatus);
  const setActiveSection = useAppStore((s) => s.setActiveSection);
  const setPendingRouteDomain = useAppStore((s) => s.setPendingRouteDomain);
  const addToast = useAppStore((s) => s.addToast);

  const [busy, setBusy] = useState(false);
  const [quickDomain, setQuickDomain] = useState("");
  const [externalIp, setExternalIp] = useState<string>("—");
  const [ipLoading, setIpLoading] = useState(false);

  const handleModeChange = async (mode: RoutingMode) => {
    setRoutingMode(mode);
    await invokeSafe("set_routing_mode", { mode }, { errorTitle: "Не удалось сменить режим" });
  };

  const handleToggleConnect = async () => {
    if (!isTauriRuntime()) {
      addToast({
        variant: "info",
        title: "Предпросмотр в браузере",
        description: "Запуск VPN и libmihomo.so доступен в Android-приложении.",
      });
      return;
    }
    setBusy(true);
    try {
      if (connectionState === "connected") {
        const res = await invokeSafe<CoreStatusPayload>("stop_core", undefined, {
          errorTitle: "Ошибка остановки VPN",
        });
        if (res) {
          applyCoreStatus(res);
          addToast({
            variant: "info",
            title: "Подключение остановлено",
            description: "Android VPN и ядро mihomo отключены.",
          });
        }
      } else {
        const res = await invokeSafe<CoreStatusPayload>("start_core", undefined, {
          errorTitle: "Ошибка запуска ядра mihomo",
        });
        if (res) {
          applyCoreStatus(res);
          addToast({
            variant: "success",
            title: "Aether VPN подключён",
            description: `Туннель активен (mixed-port 127.0.0.1:${res.mixedPort}).`,
          });
        }
      }
    } finally {
      setBusy(false);
    }
  };

  const handleCheckIp = async () => {
    setIpLoading(true);
    try {
      const ip = await invokeSafe<string>("get_external_ip", undefined, {
        errorTitle: "Не удалось определить внешний IP",
      });
      if (ip) setExternalIp(ip);
    } finally {
      setIpLoading(false);
    }
  };

  const handleQuickDiagnose = (e: React.FormEvent) => {
    e.preventDefault();
    if (quickDomain.trim()) {
      setPendingRouteDomain(quickDomain.trim());
    }
    setActiveSection("route");
  };

  const isConnected = connectionState === "connected";
  const isConnecting = connectionState === "connecting" || busy;
  const maxVal = Math.max(1024, ...trafficHistory.map((p) => Math.max(p.down, p.up)));

  const buildPath = (key: "down" | "up") => {
    const w = 600;
    const h = 120;
    return trafficHistory
      .map((pt, idx) => {
        const x = (idx / Math.max(1, trafficHistory.length - 1)) * w;
        const y = h - Math.min(1, pt[key] / maxVal) * (h - 14) - 6;
        return `${idx === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(" ");
  };

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-4">
      <section className="glass-card relative overflow-hidden rounded-2xl p-5">
        <div
          className="pointer-events-none absolute -right-24 -top-24 h-64 w-64 rounded-full blur-3xl opacity-50"
          style={{ background: "var(--accent-glow)" }}
        />

        <div className="relative flex flex-col gap-5 lg:flex-row lg:items-center lg:justify-between">
          <div className="flex flex-col gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <span className="inline-flex items-center gap-1.5 rounded-full border border-white/10 bg-white/[0.04] px-3 py-1 text-xs font-medium text-zinc-300">
                <Shield className="h-3.5 w-3.5 text-[var(--accent)]" />
                MetaCubeX mihomo + VpnService
              </span>
              <span className="rounded-full border border-white/10 bg-white/[0.03] px-2.5 py-1 font-mono text-[11px] text-zinc-400">
                127.0.0.1:{mixedPort} • API :{controllerPort}
              </span>
            </div>
            <h1 className="text-2xl font-semibold tracking-tight text-zinc-100">
              {isConnected
                ? "Туннель активен"
                : isConnecting
                  ? "Подключение VPN..."
                  : connectionState === "error"
                    ? "Ошибка запуска ядра"
                    : "Готов к подключению"}
            </h1>
            <p className="max-w-xl text-sm text-zinc-400">
              Автономный VPN-клиент для Android (arm64-v8a) на базе системного VpnService, моста hev-socks5-tunnel и ядра libmihomo.so.
            </p>
            {lastError && connectionState === "error" && (
              <p className="rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-200 selectable">
                {lastError}
              </p>
            )}
            {!isConnected && !vpnPermissionGranted && (
              <div className="mt-1 flex flex-wrap items-center gap-2">
                <p className="text-[11px] text-zinc-400">
                  Требуется системное разрешение Android на создание VPN-подключения.
                </p>
                {isTauriRuntime() && (
                  <button
                    type="button"
                    onClick={() => void requestVpnPermission()}
                    className="inline-flex min-h-[44px] items-center rounded-xl border border-white/15 bg-white/[0.06] px-3.5 py-2 text-xs font-medium text-zinc-100 transition hover:border-[var(--accent)]/60 hover:bg-white/[0.1]"
                  >
                    Выдать разрешение VPN
                  </button>
                )}
              </div>
            )}
          </div>

          <button
            type="button"
            disabled={isConnecting}
            onClick={handleToggleConnect}
            className={`flex min-h-[52px] w-full shrink-0 items-center justify-center gap-2.5 rounded-2xl px-7 py-3.5 text-sm font-semibold transition active:scale-[0.98] disabled:opacity-60 lg:w-auto ${
              isConnected
                ? "border border-rose-500/40 bg-rose-500/20 text-rose-100 hover:bg-rose-500/30"
                : "bg-[var(--accent)] text-[var(--accent-foreground)] shadow-glow hover:brightness-110"
            }`}
          >
            {isConnecting ? (
              <Loader2 className="h-5 w-5 animate-spin" />
            ) : (
              <Power className="h-5 w-5" />
            )}
            <span>
              {isConnected
                ? "Отключить VPN"
                : isConnecting
                  ? "Подключение..."
                  : "Подключить VPN"}
            </span>
          </button>
        </div>

        <div className="relative mt-5 rounded-xl border border-white/[0.07] bg-black/30 p-3.5">
          <div className="mb-2.5 flex items-center gap-2 text-xs font-medium text-zinc-400">
            <Sliders className="h-3.5 w-3.5" />
            <span>Режим маршрутизации</span>
          </div>
          <div className="grid grid-cols-3 gap-2">
            {ROUTING_MODES.map((m) => {
              const active = routingMode === m.id;
              return (
                <button
                  key={m.id}
                  type="button"
                  onClick={() => handleModeChange(m.id)}
                  className={`min-h-[44px] rounded-xl px-3 py-2 text-xs font-medium transition ${
                    active
                      ? "bg-[var(--accent)] text-[var(--accent-foreground)] shadow-glow"
                      : "bg-white/[0.04] text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-200"
                  }`}
                >
                  {m.title}
                </button>
              );
            })}
          </div>
        </div>
      </section>

      <div className="grid gap-4 lg:grid-cols-3">
        <div className="glass-card rounded-2xl p-5 lg:col-span-2">
          <div className="flex items-center justify-between">
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">Поток трафика (1 Гц)</h2>
              <p className="text-xs text-zinc-500">Скорость загрузки и отдачи через mihomo</p>
            </div>
            <div className="flex items-center gap-4 text-xs">
              <span className="flex items-center gap-1 font-mono text-emerald-300">
                <ArrowDown className="h-3.5 w-3.5" />
                {formatRate(trafficDown)}
              </span>
              <span className="flex items-center gap-1 font-mono text-zinc-200">
                <ArrowUp className="h-3.5 w-3.5 text-[var(--accent)]" />
                {formatRate(trafficUp)}
              </span>
            </div>
          </div>

          <div className="mt-4 h-36 rounded-xl border border-white/[0.07] bg-black/30 p-2">
            <svg viewBox="0 0 600 120" className="h-full w-full" preserveAspectRatio="none">
              <path
                d={buildPath("down")}
                fill="none"
                stroke="#34d399"
                strokeWidth="2"
                strokeLinejoin="round"
              />
              <path
                d={buildPath("up")}
                fill="none"
                stroke="var(--accent)"
                strokeWidth="2"
                strokeLinejoin="round"
              />
            </svg>
          </div>
        </div>

        <div className="glass-card flex flex-col justify-between rounded-2xl p-5">
          <div>
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-semibold text-zinc-100">Внешний адрес</h2>
              <button
                type="button"
                onClick={handleCheckIp}
                disabled={ipLoading}
                className="flex min-h-[44px] min-w-[44px] items-center justify-center rounded-xl border border-white/10 bg-white/[0.04] p-2 text-zinc-300 transition hover:bg-white/[0.09] disabled:opacity-50"
                aria-label="Обновить внешний IP"
              >
                <RefreshCw className={`h-4 w-4 ${ipLoading ? "animate-spin" : ""}`} />
              </button>
            </div>
            <p className="mt-1.5 font-mono text-lg text-zinc-100 selectable">{externalIp}</p>
            <p className="mt-0.5 text-xs text-zinc-500">
              Запрос выполняется напрямую из Rust-модуля
            </p>
          </div>

          <form onSubmit={handleQuickDiagnose} className="mt-5 flex flex-col gap-2">
            <label className="text-xs font-medium text-zinc-400">
              Быстрый поиск маршрута
            </label>
            <div className="flex gap-2">
              <input
                type="text"
                value={quickDomain}
                onChange={(e) => setQuickDomain(e.target.value)}
                placeholder="например, youtube.com"
                className="min-h-[44px] min-w-0 flex-1 rounded-xl border border-white/10 bg-black/40 px-3 py-2 text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-[var(--accent)] focus:outline-none"
              />
              <button
                type="submit"
                className="flex min-h-[44px] items-center gap-1.5 rounded-xl bg-[var(--accent)] px-3.5 py-2 text-xs font-semibold text-[var(--accent-foreground)] transition hover:brightness-110"
              >
                <Compass className="h-3.5 w-3.5" />
                <span>Тест</span>
              </button>
            </div>
          </form>
        </div>
      </div>
    </div>
  );
};
