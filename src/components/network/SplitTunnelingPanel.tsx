import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertCircle,
  Check,
  Landmark,
  Loader2,
  RefreshCw,
  Search,
  Smartphone,
  X,
} from "lucide-react";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useAppStore } from "../../store/appStore";
import {
  getInstalledApps,
  invokeSafe,
  isTauriRuntime,
  type CoreStatusPayload,
} from "../../lib/tauriBridge";

const RU_BANKS_AND_SERVICES_PACKAGES = new Set<string>([
  "ru.sberbankmobile",
  "com.idamob.tinkoff.android",
  "ru.tinkoff.investing",
  "ru.gosuslugi",
  "ru.rostel",
  "ru.ozon.app.android",
  "com.wildberries.ru",
  "ru.alfabank.mobile.android",
  "ru.vtb24.mobilebanking.android",
  "ru.yandex.taxi",
  "ru.yandex.searchplugin",
  "ru.yandex.yandexmaps",
  "com.yandex.bank",
  "ru.raiffeisennews",
  "ru.gazprombank.android.mobilebank.app",
  "com.vkontakte.android",
  "ru.avito",
  "ru.sbermarket.android",
  "ru.mts.mymts",
  "ru.megafon.mlk",
]);

function samePackageSet(a: string[], b: string[]): boolean {
  if (a.length !== b.length) return false;
  const setA = new Set(a);
  if (setA.size !== new Set(b).size) return false;
  return b.every((pkg) => setA.has(pkg));
}

export const SplitTunnelingPanel: React.FC = () => {
  const configOptions = useAppStore((s) => s.configOptions);
  const connectionState = useAppStore((s) => s.connectionState);
  const installedApps = useAppStore((s) => s.installedApps);
  const installedAppsLoaded = useAppStore((s) => s.installedAppsLoaded);

  const setInstalledApps = useAppStore((s) => s.setInstalledApps);
  const setConfigOptions = useAppStore((s) => s.setConfigOptions);
  const applyCoreStatus = useAppStore((s) => s.applyCoreStatus);
  const addToast = useAppStore((s) => s.addToast);

  const [loadingApps, setLoadingApps] = useState(false);
  const [applying, setApplying] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [showSystemApps, setShowSystemApps] = useState(false);
  const [draftDisallowed, setDraftDisallowed] = useState<string[]>(
    configOptions.disallowedApps
  );

  const savedDisallowed = configOptions.disallowedApps;
  const hasUnsavedChanges = useMemo(
    () => !samePackageSet(draftDisallowed, savedDisallowed),
    [draftDisallowed, savedDisallowed]
  );

  useEffect(() => {
    setDraftDisallowed((prev) =>
      samePackageSet(prev, savedDisallowed) ? prev : savedDisallowed
    );
  }, [savedDisallowed]);

  const loadApps = useCallback(async () => {
    if (!isTauriRuntime()) {
      setInstalledApps([]);
      return;
    }
    setLoadingApps(true);
    try {
      const list = await getInstalledApps();
      setInstalledApps(list);
    } finally {
      setLoadingApps(false);
    }
  }, [setInstalledApps]);

  useEffect(() => {
    if (!installedAppsLoaded) {
      void loadApps();
    }
  }, [installedAppsLoaded, loadApps]);

  const draftSet = useMemo(() => new Set(draftDisallowed), [draftDisallowed]);

  const togglePackage = (pkg: string) => {
    setDraftDisallowed((prev) =>
      prev.includes(pkg) ? prev.filter((item) => item !== pkg) : [...prev, pkg]
    );
  };

  const handleApplyRuPreset = () => {
    const installedMatch = installedApps
      .filter((app) => RU_BANKS_AND_SERVICES_PACKAGES.has(app.packageName))
      .map((app) => app.packageName);

    if (installedMatch.length === 0) {
      addToast({
        variant: "info",
        title: "Приложения РФ не обнаружены",
        description:
          "Ни один пакет из пресета банков и сервисов РФ не найден среди установленных приложений устройства.",
      });
      return;
    }

    let addedCount = 0;
    const merged = new Set(draftDisallowed);
    for (const pkg of installedMatch) {
      if (!merged.has(pkg)) {
        merged.add(pkg);
        addedCount += 1;
      }
    }
    setDraftDisallowed(Array.from(merged));
    addToast({
      variant: "success",
      title: "Пресет «Банки и сервисы РФ»",
      description:
        addedCount > 0
          ? `Добавлено в обход VPN: ${addedCount} (всего найдено ${installedMatch.length}). Нажмите «Применить к VPN».`
          : `Все найденные на устройстве сервисы РФ (${installedMatch.length}) уже выбраны.`,
    });
  };

  const handleClearSelection = () => {
    setDraftDisallowed([]);
  };

  const handleApplyChanges = async () => {
    if (!isTauriRuntime()) {
      setConfigOptions({ disallowedApps: draftDisallowed });
      addToast({
        variant: "info",
        title: "Предпросмотр в браузере",
        description: `Исключения (${draftDisallowed.length}) сохранены локально. Нативный VpnService работает на Android.`,
      });
      return;
    }

    const nextOptions = { ...configOptions, disallowedApps: draftDisallowed };
    setApplying(true);
    try {
      const res = await invokeSafe<CoreStatusPayload>(
        "update_core_options",
        {
          options: nextOptions,
          applyNow: connectionState === "connected",
        },
        { errorTitle: "Не удалось сохранить исключения VPN" }
      );
      if (res) {
        setConfigOptions({ disallowedApps: draftDisallowed });
        applyCoreStatus(res);
        addToast({
          variant: "success",
          title:
            connectionState === "connected"
              ? "Split Tunneling применён к VPN"
              : "Исключения приложений сохранены",
          description:
            connectionState === "connected"
              ? `Туннель обновлён • в обходе VPN: ${draftDisallowed.length} прил.`
              : `Выбрано приложений в обход VPN: ${draftDisallowed.length}. Будет применено при подключении.`,
        });
      }
    } finally {
      setApplying(false);
    }
  };

  const filteredApps = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return installedApps
      .filter((app) => {
        if (!showSystemApps && app.isSystem && !draftSet.has(app.packageName)) {
          return false;
        }
        if (!q) return true;
        return (
          app.name.toLowerCase().includes(q) ||
          app.packageName.toLowerCase().includes(q)
        );
      })
      .sort((a, b) => {
        const aChecked = draftSet.has(a.packageName) ? 0 : 1;
        const bChecked = draftSet.has(b.packageName) ? 0 : 1;
        if (aChecked !== bChecked) return aChecked - bChecked;
        return a.name.localeCompare(b.name, "ru");
      });
  }, [installedApps, showSystemApps, searchQuery, draftSet]);

  return (
    <section className="glass-card flex flex-col gap-4 rounded-2xl p-4 sm:p-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
            <Smartphone className="h-4 w-4 text-[var(--accent)]" />
            <span>Split Tunneling (Приложения в обход VPN)</span>
          </div>
          <p className="mt-1 text-xs leading-relaxed text-zinc-400">
            Отмеченные приложения подключаются напрямую мимо туннеля через{" "}
            <code className="text-zinc-300">addDisallowedApplication</code>.
          </p>
        </div>

        <button
          type="button"
          disabled={loadingApps}
          onClick={() => void loadApps()}
          className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl border border-white/10 bg-white/[0.04] px-3.5 py-2 text-xs font-medium text-zinc-200 transition hover:bg-white/[0.08] disabled:opacity-50"
        >
          {loadingApps ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          ) : (
            <RefreshCw className="h-3.5 w-3.5" />
          )}
          <span>Обновить список</span>
        </button>
      </div>

      {hasUnsavedChanges && (
        <div className="flex flex-col gap-2.5 rounded-xl border border-amber-400/40 bg-amber-400/10 p-3.5 sm:flex-row sm:items-center sm:justify-between">
          <div className="flex items-center gap-2 text-xs font-medium text-amber-200">
            <AlertCircle className="h-4 w-4 shrink-0 text-amber-300" />
            <span>
              Есть несохранённые изменения (выбрано {draftDisallowed.length}) — применить к VPN
            </span>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={applying}
              onClick={() => setDraftDisallowed(savedDisallowed)}
              className="inline-flex min-h-[44px] items-center gap-1 rounded-xl border border-white/15 bg-black/40 px-3 py-2 text-xs font-medium text-zinc-200 hover:bg-white/[0.08]"
            >
              <X className="h-3.5 w-3.5" />
              <span>Отменить</span>
            </button>
            <button
              type="button"
              disabled={applying}
              onClick={() => void handleApplyChanges()}
              className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl bg-[var(--accent)] px-4 py-2 text-xs font-semibold text-[var(--accent-foreground)] shadow-glow transition hover:brightness-110 disabled:opacity-50"
            >
              {applying ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Check className="h-3.5 w-3.5" />
              )}
              <span>Применить к VPN</span>
            </button>
          </div>
        </div>
      )}

      <div className="flex flex-col gap-3">
        <div className="relative">
          <Search className="pointer-events-none absolute left-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-zinc-500" />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="Поиск по названию или packageName..."
            className="min-h-[44px] w-full rounded-xl border border-white/10 bg-black/40 py-2 pl-10 pr-3.5 text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-[var(--accent)] focus:outline-none"
          />
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2.5">
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={handleApplyRuPreset}
              disabled={loadingApps}
              className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl border border-white/15 bg-white/[0.06] px-3.5 py-2 text-xs font-semibold text-zinc-100 transition hover:border-[var(--accent)]/60 hover:bg-white/[0.11] disabled:opacity-50"
            >
              <Landmark className="h-3.5 w-3.5 text-[var(--accent)]" />
              <span>Банки и сервисы РФ</span>
            </button>

            {draftDisallowed.length > 0 && (
              <button
                type="button"
                onClick={handleClearSelection}
                className="inline-flex min-h-[44px] items-center gap-1.5 rounded-xl border border-white/10 bg-white/[0.03] px-3 py-2 text-xs font-medium text-zinc-300 transition hover:bg-white/[0.08]"
              >
                <span>Сбросить ({draftDisallowed.length})</span>
              </button>
            )}
          </div>

          <div className="flex w-full items-center justify-between gap-2.5 rounded-xl border border-white/[0.07] bg-black/30 px-3 py-1 sm:w-auto">
            <span className="text-xs text-zinc-300">Показать системные приложения</span>
            <ToggleSwitch
              checked={showSystemApps}
              onChange={() => setShowSystemApps((v) => !v)}
              ariaLabel="Показать системные приложения"
            />
          </div>
        </div>
      </div>

      {loadingApps && installedApps.length === 0 ? (
        <div className="flex items-center justify-center gap-2 rounded-xl border border-white/[0.06] bg-black/25 py-10 text-xs text-zinc-400">
          <Loader2 className="h-4 w-4 animate-spin text-[var(--accent)]" />
          <span>Загрузка установленных приложений через PackageManager...</span>
        </div>
      ) : filteredApps.length === 0 ? (
        <div className="rounded-xl border border-dashed border-white/[0.08] bg-black/20 px-4 py-8 text-center text-xs text-zinc-500">
          {isTauriRuntime()
            ? "Приложения по заданному фильтру не найдены."
            : "Список установленных приложений Android доступен на устройстве Android."}
        </div>
      ) : (
        <div className="flex max-h-[54vh] flex-col divide-y divide-white/[0.06] overflow-y-auto rounded-xl border border-white/[0.08] bg-black/30">
          {filteredApps.map((app) => {
            const bypassed = draftSet.has(app.packageName);
            return (
              <div
                key={app.packageName}
                className="flex min-h-[56px] items-center justify-between gap-3 px-3.5 py-2 transition hover:bg-white/[0.03]"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="truncate text-xs font-semibold text-zinc-100">
                      {app.name}
                    </span>
                    {app.isSystem && (
                      <span className="shrink-0 rounded border border-white/10 bg-white/[0.04] px-1.5 py-0.5 text-[10px] text-zinc-400">
                        Системное
                      </span>
                    )}
                  </div>
                  <div className="mt-0.5 truncate font-mono text-[11px] text-zinc-500 selectable">
                    {app.packageName}
                  </div>
                </div>

                <ToggleSwitch
                  checked={bypassed}
                  onChange={() => togglePackage(app.packageName)}
                  ariaLabel={`В обход VPN: ${app.name}`}
                />
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
};
