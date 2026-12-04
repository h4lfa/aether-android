import React, { useCallback, useEffect, useState } from "react";
import { CheckCircle2, Compass, Loader2, Pin, Search, Trash2 } from "lucide-react";
import {
  invokeSafe,
  isTauriRuntime,
  type CustomDomainRule,
  type DiagnoseRouteResult,
} from "../lib/tauriBridge";
import { useAppStore } from "../store/appStore";

export const RouteFinderPage: React.FC = () => {
  const pendingRouteDomain = useAppStore((s) => s.pendingRouteDomain);
  const setPendingRouteDomain = useAppStore((s) => s.setPendingRouteDomain);
  const addToast = useAppStore((s) => s.addToast);

  const [domain, setDomain] = useState("");
  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<DiagnoseRouteResult | null>(null);
  const [customRules, setCustomRules] = useState<CustomDomainRule[]>([]);

  const loadCustomRules = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const rules = await invokeSafe<CustomDomainRule[]>("get_custom_rules", undefined, {
      silent: true,
    });
    if (rules) setCustomRules(rules);
  }, []);

  useEffect(() => {
    loadCustomRules();
  }, [loadCustomRules]);

  const runDiagnose = useCallback(async (targetDomain: string) => {
    if (!targetDomain.trim()) return;
    setLoading(true);
    try {
      const res = await invokeSafe<DiagnoseRouteResult>(
        "diagnose_route",
        { domain: targetDomain },
        { errorTitle: "Ошибка диагностики маршрута" }
      );
      if (res) setResult(res);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (pendingRouteDomain) {
      const target = pendingRouteDomain;
      setDomain(target);
      setPendingRouteDomain("");
      runDiagnose(target);
    }
  }, [pendingRouteDomain, setPendingRouteDomain, runDiagnose]);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    runDiagnose(domain);
  };

  const handlePinBest = async (target: string) => {
    if (!result) return;
    const updated = await invokeSafe<CustomDomainRule[]>(
      "pin_domain_route",
      { domain: result.domain, target },
      { errorTitle: "Не удалось закрепить маршрут" }
    );
    if (updated) {
      setCustomRules(updated);
      addToast({
        variant: "success",
        title: `Закреплён маршрут для ${result.domain}`,
        description: `Правило DOMAIN-SUFFIX,${result.domain},${target} применено.`,
      });
    }
  };

  const handleDeleteRule = async (dom: string) => {
    const updated = await invokeSafe<CustomDomainRule[]>(
      "delete_custom_rule",
      { domain: dom },
      { errorTitle: "Ошибка удаления правила" }
    );
    if (updated) setCustomRules(updated);
  };

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <div>
        <h1 className="text-xl font-semibold text-zinc-100">Умный поиск маршрута</h1>
        <p className="mt-1 text-xs text-zinc-400">
          Проверка прямого TCP+TLS, сверка через DoH 1.1.1.1 и замер задержки по активным маршрутам Aether (таймаут 3.5 с)
        </p>
      </div>

      <section className="glass-card rounded-2xl p-5">
        <form onSubmit={handleSubmit} className="flex flex-col gap-2.5 sm:flex-row">
          <input
            type="text"
            value={domain}
            onChange={(e) => setDomain(e.target.value)}
            placeholder="Введите домен для диагностики (например, chatgpt.com)"
            className="min-h-[44px] min-w-0 flex-1 rounded-xl border border-white/10 bg-black/30 px-3.5 py-2.5 text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-[var(--accent)] focus:outline-none"
          />
          <button
            type="submit"
            disabled={loading || !domain.trim()}
            className="inline-flex min-h-[44px] items-center justify-center gap-1.5 rounded-xl bg-[var(--accent)] px-5 py-2.5 text-xs font-semibold text-[var(--accent-foreground)] transition hover:brightness-110 disabled:opacity-50"
          >
            {loading ? <Loader2 className="h-4 w-4 animate-spin" /> : <Search className="h-4 w-4" />}
            <span>Диагностика</span>
          </button>
        </form>

        {!result ? (
          <div className="mt-5 flex flex-col items-center justify-center rounded-xl border border-dashed border-white/[0.08] bg-black/20 py-10 text-center">
            <Compass className="h-7 w-7 text-zinc-600" />
            <p className="mt-2.5 text-xs text-zinc-400">
              Введите домен и нажмите «Диагностика», чтобы выявить блокировку ТСПУ, DNS-подмену и лучший узел
            </p>
          </div>
        ) : (
          <div className="mt-5 flex flex-col gap-4">
            <div className="grid gap-3 md:grid-cols-2">
              {/* Direct result */}
              <div className="rounded-xl border border-white/[0.08] bg-black/25 p-4">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-semibold text-zinc-200">Прямой тест (Direct)</span>
                  <span
                    className={`rounded-md px-2 py-0.5 text-[11px] font-medium ${
                      result.direct.status === "Доступен"
                        ? "bg-emerald-500/15 text-emerald-300"
                        : "bg-rose-500/15 text-rose-300"
                    }`}
                  >
                    {result.direct.status}
                  </span>
                </div>
                <p className="mt-2 text-xs text-zinc-400">{result.direct.detail}</p>
                <div className="mt-2 flex flex-wrap gap-3 font-mono text-[11px] text-zinc-500">
                  {result.direct.tcpMs !== null && result.direct.tcpMs !== undefined && (
                    <span>TCP: {result.direct.tcpMs} мс</span>
                  )}
                  {result.direct.tlsMs !== null && result.direct.tlsMs !== undefined && (
                    <span>TLS: {result.direct.tlsMs} мс</span>
                  )}
                  {result.direct.resolvedIps.length > 0 && (
                    <span>IP: {result.direct.resolvedIps.slice(0, 2).join(", ")}</span>
                  )}
                </div>
              </div>

              {/* DoH result */}
              <div className="rounded-xl border border-white/[0.08] bg-black/25 p-4">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-semibold text-zinc-200">Тест DoH (1.1.1.1)</span>
                  <span
                    className={`rounded-md px-2 py-0.5 text-[11px] font-medium ${
                      result.doh.dnsSpoofed
                        ? "bg-amber-500/20 text-amber-300"
                        : result.doh.ok
                          ? "bg-emerald-500/15 text-emerald-300"
                          : "bg-zinc-500/20 text-zinc-300"
                    }`}
                  >
                    {result.doh.dnsSpoofed
                      ? "DNS-подмена"
                      : result.doh.ok
                        ? "Совпадает"
                        : "Ошибка"}
                  </span>
                </div>
                <p className="mt-2 text-xs text-zinc-400">{result.doh.detail}</p>
                {result.doh.dohIps.length > 0 && (
                  <p className="mt-2 font-mono text-[11px] text-zinc-500">
                    DoH IP: {result.doh.dohIps.slice(0, 3).join(", ")}
                  </p>
                )}
              </div>
            </div>

            {/* Routes tested */}
            <div className="rounded-xl border border-white/[0.08] bg-black/25 p-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-xs font-semibold text-zinc-200">
                  Маршруты Aether для {result.domain}
                </span>
                {result.recommendedTarget && (
                  <button
                    type="button"
                    onClick={() => handlePinBest(result.recommendedTarget!)}
                    className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl bg-[var(--accent)] px-4 py-2 text-xs font-semibold text-[var(--accent-foreground)] transition hover:brightness-110"
                  >
                    <Pin className="h-3.5 w-3.5" />
                    <span>Закрепить лучший маршрут ({result.recommendedTarget})</span>
                  </button>
                )}
              </div>

              {result.routes.length === 0 ? (
                <p className="mt-2 text-xs text-zinc-500">
                  Запустите ядро mihomo с узлами, чтобы проверить задержку через маршруты Aether.
                </p>
              ) : (
                <div className="mt-3 grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
                  {result.routes.map((rt) => (
                    <div
                      key={rt.name}
                      className="flex items-center justify-between rounded-lg border border-white/[0.06] bg-white/[0.02] px-3 py-2 text-xs"
                    >
                      <div className="min-w-0">
                        <div className="truncate font-medium text-zinc-200">{rt.name}</div>
                        <div className="text-[10px] text-zinc-500">{rt.kind}</div>
                      </div>
                      <span
                        className={`font-mono text-[11px] ${
                          rt.reachable ? "text-emerald-300" : "text-rose-400"
                        }`}
                      >
                        {rt.delayMs ? `${rt.delayMs} мс` : "Таймаут"}
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
        )}
      </section>

      {/* Pinned custom domains */}
      <section className="glass-card rounded-2xl p-5">
        <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
          <CheckCircle2 className="h-4 w-4 text-[var(--accent)]" />
          <span>Закреплённые пользовательские домены ({customRules.length})</span>
        </div>

        {customRules.length === 0 ? (
          <p className="mt-2 text-xs text-zinc-500">
            Список пуст. Закреплённые домены автоматически добавляются в config.yaml как DOMAIN-SUFFIX.
          </p>
        ) : (
          <div className="mt-3 grid gap-2 sm:grid-cols-2">
            {customRules.map((rule) => (
              <div
                key={rule.domain}
                className="flex items-center justify-between rounded-xl border border-white/[0.07] bg-black/25 px-3.5 py-2 text-xs"
              >
                <div className="min-w-0 font-mono">
                  <span className="text-zinc-200">{rule.domain}</span>
                  <span className="mx-2 text-zinc-600">→</span>
                  <span className="text-[var(--accent)]">{rule.target}</span>
                </div>
                <button
                  type="button"
                  onClick={() => handleDeleteRule(rule.domain)}
                  className="flex min-h-[44px] min-w-[44px] items-center justify-center rounded-xl text-zinc-500 hover:bg-rose-500/20 hover:text-rose-300"
                  aria-label={`Удалить правило ${rule.domain}`}
                >
                  <Trash2 className="h-4 w-4" />
                </button>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
};
