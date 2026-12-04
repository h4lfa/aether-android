import React, { useEffect, useState } from "react";
import {
  AlertTriangle,
  ArrowRight,
  FlaskConical,
  Loader2,
  Network,
  RefreshCw,
  ShieldAlert,
  Smartphone,
  Sparkles,
} from "lucide-react";
import { ToggleSwitch } from "../components/ui/ToggleSwitch";
import { SplitTunnelingPanel } from "../components/network/SplitTunnelingPanel";
import {
  loadSavedDnsPrefs,
  saveDnsPrefs,
  useAppStore,
} from "../store/appStore";
import {
  invokeSafe,
  type CoreStatusPayload,
  type SmartDnsTestResult,
} from "../lib/tauriBridge";
import {
  CUSTOM_DNS_SENTINEL,
  MAIN_DNS_PRESETS,
  SMART_DNS_AI_PRESETS,
  normalizeDnsInput,
} from "../lib/dnsUtils";

export const NetworkDnsPage: React.FC = () => {
  const configOptions = useAppStore((s) => s.configOptions);
  const connectionState = useAppStore((s) => s.connectionState);
  const setConfigOptions = useAppStore((s) => s.setConfigOptions);
  const applyCoreStatus = useAppStore((s) => s.applyCoreStatus);
  const addToast = useAppStore((s) => s.addToast);

  const [subTab, setSubTab] = useState<"dns" | "apps">("dns");
  const [busy, setBusy] = useState(false);
  const [testingSmartDns, setTestingSmartDns] = useState(false);
  const [smartTestResult, setSmartTestResult] = useState<SmartDnsTestResult | null>(null);

  const isMainPreset = MAIN_DNS_PRESETS.some((p) => p.value === configOptions.dohUrl);
  const [mainSelect, setMainSelect] = useState<string>(
    isMainPreset ? configOptions.dohUrl : CUSTOM_DNS_SENTINEL
  );
  const [customMainInput, setCustomMainInput] = useState<string>(
    () => loadSavedDnsPrefs().customMainDns ?? (isMainPreset ? "" : configOptions.dohUrl)
  );

  const isSmartPreset = SMART_DNS_AI_PRESETS.some(
    (p) => p.value === configOptions.smartDnsAiUrl
  );
  const [smartSelect, setSmartSelect] = useState<string>(
    isSmartPreset ? configOptions.smartDnsAiUrl : CUSTOM_DNS_SENTINEL
  );
  const [customSmartInput, setCustomSmartInput] = useState<string>(
    () =>
      loadSavedDnsPrefs().customSmartDns ??
      (isSmartPreset ? "" : configOptions.smartDnsAiUrl)
  );

  useEffect(() => {
    const matchedMain = MAIN_DNS_PRESETS.some((p) => p.value === configOptions.dohUrl);
    if (matchedMain) {
      setMainSelect(configOptions.dohUrl);
    } else if (configOptions.dohUrl) {
      setMainSelect(CUSTOM_DNS_SENTINEL);
      setCustomMainInput(configOptions.dohUrl);
    }
  }, [configOptions.dohUrl]);

  useEffect(() => {
    const matchedSmart = SMART_DNS_AI_PRESETS.some(
      (p) => p.value === configOptions.smartDnsAiUrl
    );
    if (matchedSmart) {
      setSmartSelect(configOptions.smartDnsAiUrl);
    } else if (configOptions.smartDnsAiUrl) {
      setSmartSelect(CUSTOM_DNS_SENTINEL);
      setCustomSmartInput(configOptions.smartDnsAiUrl);
    }
  }, [configOptions.smartDnsAiUrl]);

  const saveOptions = async (patch: Partial<typeof configOptions>) => {
    const merged = { ...configOptions, ...patch };
    setConfigOptions(patch);
    const res = await invokeSafe<CoreStatusPayload>(
      "update_core_options",
      { options: merged, applyNow: connectionState === "connected" },
      { errorTitle: "Не удалось применить сетевые настройки" }
    );
    if (res) {
      applyCoreStatus(res);
    }
    return res;
  };

  const mainValidation =
    mainSelect === CUSTOM_DNS_SENTINEL ? normalizeDnsInput(customMainInput) : null;
  const smartValidation =
    smartSelect === CUSTOM_DNS_SENTINEL ? normalizeDnsInput(customSmartInput) : null;

  const handleMainSelectChange = async (val: string) => {
    setMainSelect(val);
    if (val !== CUSTOM_DNS_SENTINEL) {
      await saveOptions({ dohUrl: val });
    }
  };

  const handleApplyCustomMain = async () => {
    const check = normalizeDnsInput(customMainInput);
    if (!check.ok) {
      addToast({ variant: "error", title: "Некорректный DNS", description: check.error });
      return;
    }
    saveDnsPrefs({ customMainDns: customMainInput.trim(), dohUrl: check.normalized });
    setCustomMainInput(check.normalized);
    await saveOptions({ dohUrl: check.normalized });
    addToast({
      variant: "success",
      title: "Основной DNS сохранён",
      description: check.normalized,
    });
  };

  const handleSmartSelectChange = async (val: string) => {
    setSmartSelect(val);
    if (val !== CUSTOM_DNS_SENTINEL) {
      await saveOptions({ smartDnsAiUrl: val });
    }
  };

  const handleApplySmartAi = async () => {
    let targetSmartUrl = smartSelect;
    if (smartSelect === CUSTOM_DNS_SENTINEL) {
      const check = normalizeDnsInput(customSmartInput);
      if (!check.ok) {
        addToast({
          variant: "error",
          title: "Некорректный Smart DNS",
          description: check.error,
        });
        return;
      }
      targetSmartUrl = check.normalized;
      saveDnsPrefs({ customSmartDns: customSmartInput.trim(), smartDnsAiUrl: check.normalized });
      setCustomSmartInput(check.normalized);
    }

    setBusy(true);
    try {
      const catOk = await invokeSafe<boolean>(
        "select_category_proxy",
        { group: "AI", target: "DIRECT" },
        { errorTitle: "Не удалось переключить категорию AI на DIRECT" }
      );
      await saveOptions({
        smartDnsAiEnabled: true,
        smartDnsAiUrl: targetSmartUrl,
      });
      if (catOk !== null) {
        addToast({
          variant: "success",
          title: "Smart DNS для нейросетей применён",
          description: `Категория AI → DIRECT через ${targetSmartUrl}#DIRECT`,
        });
      }
    } finally {
      setBusy(false);
    }
  };

  const handleTestSmartDns = async () => {
    const rawTarget =
      smartSelect === CUSTOM_DNS_SENTINEL ? customSmartInput : smartSelect;
    const check = normalizeDnsInput(rawTarget);
    if (!check.ok) {
      addToast({
        variant: "error",
        title: "Некорректный адрес Smart DNS",
        description: check.error,
      });
      return;
    }

    setTestingSmartDns(true);
    try {
      const res = await invokeSafe<SmartDnsTestResult>(
        "test_smart_dns",
        { dnsUrl: rawTarget },
        { errorTitle: "Ошибка проверки Smart DNS" }
      );
      if (res) {
        setSmartTestResult(res);
      }
    } finally {
      setTestingSmartDns(false);
    }
  };

  const handleFlushDns = async () => {
    setBusy(true);
    try {
      const ok = await invokeSafe<boolean>("flush_dns_caches", undefined, {
        errorTitle: "Ошибка очистки DNS-кэша",
      });
      if (ok) {
        addToast({
          variant: "success",
          title: "DNS-кэш ядра очищен",
          description: "Кэш DNS и таблица fake-ip в mihomo сброшены.",
        });
      }
    } finally {
      setBusy(false);
    }
  };

  const handleEmergencyReset = async () => {
    setBusy(true);
    try {
      const res = await invokeSafe<CoreStatusPayload>("emergency_network_reset", undefined, {
        errorTitle: "Ошибка аварийного сброса сети",
      });
      if (res) {
        applyCoreStatus(res);
        addToast({
          variant: "warning",
          title: "Туннель и ядро остановлены",
          description: "Выполнен аварийный сброс VPN-сессии.",
        });
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-zinc-100">Сеть и DNS</h1>
          <p className="mt-1 text-xs text-zinc-400">
            Управление Split DNS (fake-ip), Smart DNS для нейросетей и исключением приложений Android
          </p>
        </div>

        <div className="grid w-full grid-cols-2 gap-1.5 rounded-2xl border border-white/[0.08] bg-zinc-950/90 p-1 sm:w-auto sm:min-w-[320px]">
          <button
            type="button"
            onClick={() => setSubTab("dns")}
            className={`flex min-h-[44px] items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium transition ${
              subTab === "dns"
                ? "bg-[var(--accent)] text-[var(--accent-foreground)] shadow-glow"
                : "text-zinc-400 hover:bg-white/[0.05] hover:text-zinc-100"
            }`}
          >
            <Network className="h-3.5 w-3.5 shrink-0" />
            <span>DNS и туннель</span>
          </button>
          <button
            type="button"
            onClick={() => setSubTab("apps")}
            className={`flex min-h-[44px] items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium transition ${
              subTab === "apps"
                ? "bg-[var(--accent)] text-[var(--accent-foreground)] shadow-glow"
                : "text-zinc-400 hover:bg-white/[0.05] hover:text-zinc-100"
            }`}
          >
            <Smartphone className="h-3.5 w-3.5 shrink-0" />
            <span>Приложения ({configOptions.disallowedApps.length})</span>
          </button>
        </div>
      </div>

      {subTab === "apps" ? (
        <SplitTunnelingPanel />
      ) : (
        <>

      <section className="glass-card rounded-2xl p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
            <Sparkles className="h-4 w-4 text-[var(--accent)]" />
            <span>Smart DNS для нейросетей (AI)</span>
          </div>

          <ToggleSwitch
            checked={configOptions.smartDnsAiEnabled}
            onChange={() =>
              saveOptions({ smartDnsAiEnabled: !configOptions.smartDnsAiEnabled })
            }
            ariaLabel="Включить Smart DNS для нейросетей"
          />
        </div>

        <p className="mt-2 text-xs leading-relaxed text-zinc-400">
          Включает <code className="text-zinc-300">direct-nameserver-follow-policy: true</code>, направляет DNS-запросы доменов ChatGPT, Gemini, Claude, Grok, Cursor и др. на Smart DNS и добавляет их в <code className="text-zinc-300">fake-ip-filter</code> и <code className="text-zinc-300">sniffer.skip-domain</code>.
        </p>

        <div className="mt-3 grid gap-3 md:grid-cols-[1fr_auto] md:items-end">
          <div className="flex flex-col gap-2">
            <select
              value={smartSelect}
              onChange={(e) => handleSmartSelectChange(e.target.value)}
              aria-label="Пресет Smart DNS для нейросетей"
              className="min-h-[44px] rounded-xl border border-white/10 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 focus:border-[var(--accent)] focus:outline-none"
            >
              {SMART_DNS_AI_PRESETS.map((opt) => (
                <option key={opt.id} value={opt.value}>
                  {opt.label} ({opt.value})
                </option>
              ))}
              <option value={CUSTOM_DNS_SENTINEL}>Свой DNS</option>
            </select>

            {smartSelect === CUSTOM_DNS_SENTINEL && (
              <div className="flex flex-col gap-1">
                <input
                  type="text"
                  value={customSmartInput}
                  onChange={(e) => setCustomSmartInput(e.target.value)}
                  placeholder="IPv4, домен (dns.dns-ai.ru), https://..., tls://... или quic://..."
                  className="min-h-[44px] rounded-xl border border-white/10 bg-black/40 px-3 py-2 font-mono text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-[var(--accent)] focus:outline-none"
                />
                {smartValidation && !smartValidation.ok ? (
                  <span className="text-[11px] text-rose-400">{smartValidation.error}</span>
                ) : smartValidation && smartValidation.strippedTemplate ? (
                  <span className="text-[11px] text-emerald-400">
                    Шаблон {"{?dns}"} убран автоматически: {smartValidation.normalized}
                  </span>
                ) : smartValidation && smartValidation.autoDoH ? (
                  <span className="text-[11px] text-emerald-400">
                    Будет преобразовано в DoH: {smartValidation.normalized}
                  </span>
                ) : (
                  <span className="text-[11px] text-zinc-500">
                    Форматы: IPv4, https://.../dns-query, tls://..., quic://... или домен без схемы
                  </span>
                )}
              </div>
            )}
          </div>

          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              disabled={testingSmartDns || busy}
              onClick={handleTestSmartDns}
              className="inline-flex min-h-[44px] items-center justify-center gap-1.5 rounded-xl border border-white/10 bg-white/[0.04] px-3.5 py-2 text-xs font-medium text-zinc-200 transition hover:bg-white/[0.09] disabled:opacity-50"
            >
              {testingSmartDns ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <FlaskConical className="h-3.5 w-3.5 text-[var(--accent)]" />
              )}
              <span>Проверить Smart DNS</span>
            </button>

            <button
              type="button"
              disabled={busy}
              onClick={handleApplySmartAi}
              className="inline-flex min-h-[44px] items-center justify-center gap-1.5 rounded-xl bg-[var(--accent)] px-4 py-2 text-xs font-semibold text-[var(--accent-foreground)] shadow-glow transition hover:brightness-110 disabled:opacity-50"
            >
              <Sparkles className="h-3.5 w-3.5" />
              <span>Применить Smart DNS к AI</span>
            </button>
          </div>
        </div>

        {smartTestResult && (
          <div className="mt-3 rounded-xl border border-white/[0.08] bg-black/40 p-3 text-xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-mono text-[11px] text-zinc-300 selectable">
                {smartTestResult.cleanedUrl}
              </span>
              <div className="flex items-center gap-2 font-mono text-[11px]">
                <span
                  className={`rounded px-1.5 py-0.5 ${
                    smartTestResult.httpStatus >= 200 && smartTestResult.httpStatus < 300
                      ? "bg-emerald-500/15 text-emerald-300"
                      : "bg-rose-500/15 text-rose-300"
                  }`}
                >
                  HTTP {smartTestResult.httpStatus || "—"}
                </span>
                <span className="text-zinc-400">{smartTestResult.latencyMs} мс</span>
              </div>
            </div>
            <div className="mt-2 grid gap-1.5 sm:grid-cols-2">
              {smartTestResult.answers.map((ans) => (
                <div
                  key={ans.domain}
                  className="flex items-center justify-between gap-2 rounded-lg border border-white/[0.05] bg-white/[0.02] px-2.5 py-1.5 font-mono text-[11px]"
                >
                  <span className="text-zinc-300">{ans.domain}</span>
                  <span className={ans.error ? "text-rose-400" : "text-emerald-300"}>
                    {ans.error
                      ? ans.error
                      : ans.ips.length > 0
                        ? ans.ips.join(", ")
                        : "нет A-записей"}
                  </span>
                </div>
              ))}
            </div>
          </div>
        )}
      </section>

      <div className="grid gap-4 md:grid-cols-2">
        <section className="glass-card flex flex-col gap-4 rounded-2xl p-5">
          <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
            <Network className="h-4 w-4 text-[var(--accent)]" />
            <span>Split DNS и фильтрация</span>
          </div>

          <div className="flex flex-col gap-2">
            <label className="text-xs font-medium text-zinc-400">Основной DoH / DNS-резолвер</label>
            <select
              value={mainSelect}
              onChange={(e) => handleMainSelectChange(e.target.value)}
              className="min-h-[44px] rounded-xl border border-white/10 bg-zinc-900 px-3 py-2 text-xs text-zinc-100 focus:border-[var(--accent)] focus:outline-none"
            >
              {MAIN_DNS_PRESETS.map((opt) => (
                <option key={opt.id} value={opt.value}>
                  {opt.label}
                </option>
              ))}
              <option value={CUSTOM_DNS_SENTINEL}>Свой DNS</option>
            </select>

            {mainSelect === CUSTOM_DNS_SENTINEL && (
              <div className="flex flex-col gap-2 rounded-xl border border-white/[0.07] bg-black/30 p-2.5">
                <div className="flex flex-col gap-2 sm:flex-row">
                  <input
                    type="text"
                    value={customMainInput}
                    onChange={(e) => setCustomMainInput(e.target.value)}
                    placeholder="1.1.1.1, dns.malw.link или https://..."
                    className="min-h-[44px] min-w-0 flex-1 rounded-xl border border-white/10 bg-black/40 px-3 py-2 font-mono text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-[var(--accent)] focus:outline-none"
                  />
                  <button
                    type="button"
                    onClick={handleApplyCustomMain}
                    className="min-h-[44px] shrink-0 rounded-xl bg-[var(--accent)] px-4 py-2 text-xs font-semibold text-[var(--accent-foreground)] transition hover:brightness-110"
                  >
                    Применить
                  </button>
                </div>
                {mainValidation && !mainValidation.ok ? (
                  <span className="text-[11px] text-rose-400">{mainValidation.error}</span>
                ) : mainValidation && mainValidation.strippedTemplate ? (
                  <span className="text-[11px] text-emerald-400">
                    Шаблон {"{?dns}"} убран: {mainValidation.normalized}
                  </span>
                ) : mainValidation && mainValidation.autoDoH ? (
                  <span className="text-[11px] text-emerald-400">
                    DoH: {mainValidation.normalized}
                  </span>
                ) : null}
              </div>
            )}
          </div>

          <div className="flex items-center justify-between rounded-xl border border-white/[0.07] bg-black/30 p-3">
            <div>
              <div className="text-xs font-medium text-zinc-200">Блокировка QUIC (UDP 443)</div>
              <div className="text-[11px] text-zinc-500">
                Добавляет правило REJECT в начало rules для стабильной работы TLS
              </div>
            </div>
            <ToggleSwitch
              checked={configOptions.blockQuic}
              onChange={() => saveOptions({ blockQuic: !configOptions.blockQuic })}
              ariaLabel="Блокировка QUIC"
            />
          </div>

          <div className="flex items-center justify-between rounded-xl border border-white/[0.07] bg-black/30 p-3">
            <div>
              <div className="text-xs font-medium text-zinc-200">Поддержка IPv6</div>
              <div className="text-[11px] text-zinc-500">
                Включает маршрутизацию и AAAA-запросы в ядре mihomo
              </div>
            </div>
            <ToggleSwitch
              checked={configOptions.ipv6}
              onChange={() => saveOptions({ ipv6: !configOptions.ipv6 })}
              ariaLabel="Поддержка IPv6"
            />
          </div>

          <button
            type="button"
            disabled={busy}
            onClick={handleFlushDns}
            className="inline-flex min-h-[44px] w-fit items-center gap-2 rounded-xl border border-white/10 bg-white/[0.04] px-4 py-2 text-xs font-medium text-zinc-200 transition hover:bg-white/[0.08] disabled:opacity-50"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            <span>Очистить DNS-кэш</span>
          </button>
        </section>

        <section className="glass-card flex flex-col gap-4 rounded-2xl p-5">
          <div className="text-sm font-semibold text-zinc-100">Android VPN и Split Tunneling</div>

          <div className="rounded-xl border border-white/[0.07] bg-black/30 p-3.5">
            <div className="flex items-start justify-between gap-3">
              <div>
                <div className="text-xs font-semibold text-zinc-100">
                  Раздельное туннелирование приложений
                </div>
                <p className="mt-1 text-[11px] leading-relaxed text-zinc-400">
                  Системный VpnService (TUN 10.10.0.1/30, MTU 1280, mapdns 198.18.0.2). Выбрано исключений:{" "}
                  <span className="font-mono font-semibold text-zinc-200">
                    {configOptions.disallowedApps.length}
                  </span>
                </p>
              </div>
              <Smartphone className="h-4 w-4 shrink-0 text-[var(--accent)]" />
            </div>

            <button
              type="button"
              onClick={() => setSubTab("apps")}
              className="mt-3 inline-flex min-h-[44px] w-full items-center justify-center gap-2 rounded-xl border border-white/15 bg-white/[0.06] px-4 py-2 text-xs font-semibold text-zinc-100 transition hover:border-[var(--accent)]/60 hover:bg-white/[0.1]"
            >
              <span>Выбрать приложения в обход VPN</span>
              <ArrowRight className="h-3.5 w-3.5" />
            </button>
          </div>

          <div className="mt-auto rounded-xl border border-rose-500/25 bg-rose-500/[0.06] p-4">
            <div className="flex items-center gap-2 text-xs font-semibold text-rose-300">
              <ShieldAlert className="h-4 w-4" />
              <span>Аварийный сброс сети</span>
            </div>
            <p className="mt-1.5 text-[11px] leading-relaxed text-zinc-400">
              Останавливает службу VpnService, мост hev-socks5-tunnel и процесс libmihomo.so.
            </p>
            <button
              type="button"
              disabled={busy}
              onClick={handleEmergencyReset}
              className="mt-3 inline-flex min-h-[44px] items-center gap-2 rounded-xl border border-rose-500/40 bg-rose-500/20 px-4 py-2 text-xs font-semibold text-rose-100 transition hover:bg-rose-500/30 disabled:opacity-50"
            >
              <AlertTriangle className="h-3.5 w-3.5" />
              <span>Сбросить VPN немедленно</span>
            </button>
          </div>
        </section>
      </div>
        </>
      )}
    </div>
  );
};
