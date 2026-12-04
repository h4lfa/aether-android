import React, { useCallback, useEffect, useState } from "react";
import { Gauge, LayoutGrid, Loader2 } from "lucide-react";
import {
  invokeSafe,
  isTauriRuntime,
  type CategoryItemState,
  type CategoryStatePayload,
} from "../lib/tauriBridge";
import { useAppStore } from "../store/appStore";

const CATEGORY_DESCRIPTIONS: Record<string, string> = {
  AI: "ChatGPT, Claude, Gemini, Grok, Perplexity, GitHub Copilot, Cursor",
  YouTube: "youtube.com, googlevideo.com, ytimg.com, youtu.be",
  Discord: "Веб-интерфейс, медиа-серверы и голосовой UDP-трафик",
  Telegram: "Домены и официальные подсети дата-центров (91.108.0.0/16)",
  Meta: "Instagram, Facebook, Threads, WhatsApp",
  Twitch: "Стриминг, плеер и CDN-сегменты",
  Игры: "Steam, Epic Games, Riot, EA, Battle.net",
  Геоблок: "Notion, Spotify, X/Twitter, TikTok и зарубежные сервисы",
  "Сервисы РФ": ".ru, .рф, .su, банки, Госуслуги, VK, Яндекс, маркетплейсы",
  Torrent: "P2P-трафик (по умолчанию DIRECT)",
  "Всё остальное": "Финальное правило MATCH для прочих адресов",
};

const DEFAULT_FALLBACK_CATEGORIES: CategoryItemState[] = Object.keys(
  CATEGORY_DESCRIPTIONS
).map((name) => ({
  name,
  defaultTarget:
    name === "Сервисы РФ" || name === "Torrent" || name === "Всё остальное"
      ? "DIRECT"
      : "PROXY",
  current:
    name === "Сервисы РФ" || name === "Torrent" || name === "Всё остальное"
      ? "DIRECT"
      : "PROXY",
  options: ["PROXY", "DIRECT"],
}));

export const CategoriesPage: React.FC = () => {
  const connectionState = useAppStore((s) => s.connectionState);
  const nodeDelays = useAppStore((s) => s.nodeDelays);
  const mergeNodeDelays = useAppStore((s) => s.mergeNodeDelays);
  const addToast = useAppStore((s) => s.addToast);

  const [categories, setCategories] = useState<CategoryItemState[]>(
    DEFAULT_FALLBACK_CATEGORIES
  );
  const [testingDelays, setTestingDelays] = useState(false);

  const loadState = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const data = await invokeSafe<CategoryStatePayload>("get_category_state", undefined, {
      silent: true,
    });
    if (data) {
      setCategories(data.categories);
      if (Object.keys(data.nodeDelays).length > 0) {
        mergeNodeDelays(data.nodeDelays);
      }
    }
  }, [mergeNodeDelays]);

  useEffect(() => {
    loadState();
  }, [loadState, connectionState]);

  const handleSelect = async (group: string, target: string) => {
    setCategories((prev) =>
      prev.map((c) => (c.name === group ? { ...c, current: target } : c))
    );
    const res = await invokeSafe<boolean>(
      "select_category_proxy",
      { group, target },
      { errorTitle: `Ошибка выбора узла для «${group}»` }
    );
    if (res && connectionState === "connected") {
      addToast({
        variant: "success",
        title: `${group} → ${target}`,
        description: "Маршрут переключён мгновенно без перезапуска ядра.",
      });
    }
  };

  const handleTestAll = async () => {
    const uniqueNodes = Array.from(
      new Set(
        categories
          .flatMap((c) => c.options)
          .filter((n) => n !== "DIRECT" && n !== "PROXY")
      )
    );
    if (uniqueNodes.length === 0) {
      addToast({
        variant: "info",
        title: "Нет узлов для проверки",
        description: "Сначала импортируйте подписку или включите WARP.",
      });
      return;
    }
    setTestingDelays(true);
    try {
      const delays = await invokeSafe<Record<string, number>>(
        "test_proxies_delay",
        { names: uniqueNodes },
        { errorTitle: "Ошибка замера задержки" }
      );
      if (delays) {
        mergeNodeDelays(delays);
      }
    } finally {
      setTestingDelays(false);
    }
  };

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-zinc-100">Категории маршрутизации</h1>
          <p className="mt-1 text-xs text-zinc-400">
            11 независимых групп селекторов (proxy-groups) с мгновенным переключением без перезапуска ядра
          </p>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={testingDelays || connectionState !== "connected"}
            onClick={handleTestAll}
            className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl bg-[var(--accent)] px-4 py-2 text-xs font-semibold text-[var(--accent-foreground)] transition hover:brightness-110 disabled:opacity-50"
          >
            {testingDelays ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Gauge className="h-3.5 w-3.5" />
            )}
            <span>Замерить пинг узлов</span>
          </button>

          <span className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl border border-white/10 bg-white/[0.03] px-3 py-2 text-xs text-zinc-400">
            <LayoutGrid className="h-3.5 w-3.5 text-[var(--accent)]" />
            {categories.length} групп
          </span>
        </div>
      </div>

      <div className="grid gap-3.5 sm:grid-cols-2 lg:grid-cols-3">
        {categories.map((cat) => {
          const delay = nodeDelays[cat.current];
          return (
            <div
              key={cat.name}
              className="glass-card glass-card-hover flex flex-col justify-between rounded-2xl p-4"
            >
              <div>
                <div className="flex items-center justify-between gap-2">
                  <h3 className="text-sm font-semibold text-zinc-100">{cat.name}</h3>
                  <span
                    className={`rounded-md px-2 py-0.5 font-mono text-[11px] font-medium ${
                      delay
                        ? delay < 180
                          ? "bg-emerald-500/15 text-emerald-300"
                          : "bg-amber-500/15 text-amber-300"
                        : "border border-white/10 bg-white/[0.04] text-zinc-400"
                    }`}
                  >
                    {delay ? `${delay} мс` : cat.current === "DIRECT" ? "Напрямую" : "—"}
                  </span>
                </div>
                <p className="mt-1.5 text-xs leading-relaxed text-zinc-500">
                  {CATEGORY_DESCRIPTIONS[cat.name] ?? ""}
                </p>
              </div>

              <div className="mt-4 border-t border-white/[0.06] pt-3">
                <select
                  value={cat.current}
                  onChange={(e) => handleSelect(cat.name, e.target.value)}
                  aria-label={`Выбор маршрута для ${cat.name}`}
                  className="min-h-[44px] w-full rounded-xl border border-white/10 bg-zinc-900/90 px-3 py-2 text-xs font-medium text-zinc-100 focus:border-[var(--accent)] focus:outline-none"
                >
                  {cat.options.map((opt) => {
                    const optDelay = nodeDelays[opt];
                    return (
                      <option key={opt} value={opt}>
                        {opt}
                        {optDelay ? ` (${optDelay} мс)` : ""}
                      </option>
                    );
                  })}
                </select>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
};
