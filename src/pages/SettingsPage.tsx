import React, { useCallback, useEffect, useState } from "react";
import { Check, Database, Link2, Loader2, Palette, RefreshCw, Shield } from "lucide-react";
import {
  ACCENT_PRESETS,
  normalizeHex,
  useThemeStore,
} from "../store/themeStore";
import { useAppStore } from "../store/appStore";
import { invokeSafe, isTauriRuntime, type MrsCacheStatus } from "../lib/tauriBridge";
import { ToggleSwitch } from "../components/ui/ToggleSwitch";
import { GithubAuthorButton } from "../components/ui/GithubAuthorButton";

export const SettingsPage: React.FC = () => {
  const accentHex = useThemeStore((s) => s.accentHex);
  const yiq = useThemeStore((s) => s.yiq);
  const accentForeground = useThemeStore((s) => s.accentForeground);
  const setAccentHex = useThemeStore((s) => s.setAccentHex);

  const appVersion = useAppStore((s) => s.appVersion);
  const appDataDir = useAppStore((s) => s.appDataDir);
  const sendHwid = useAppStore((s) => s.sendHwid);
  const setSendHwid = useAppStore((s) => s.setSendHwid);
  const addToast = useAppStore((s) => s.addToast);

  const [hexDraft, setHexDraft] = useState(accentHex);
  const [mrsStatus, setMrsStatus] = useState<MrsCacheStatus | null>(null);
  const [syncingMrs, setSyncingMrs] = useState(false);

  useEffect(() => {
    setHexDraft(accentHex);
  }, [accentHex]);

  const loadSettingsState = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const mrs = await invokeSafe<MrsCacheStatus>("get_mrs_status", undefined, {
      silent: true,
    });
    if (mrs) setMrsStatus(mrs);
  }, []);

  useEffect(() => {
    loadSettingsState();
  }, [loadSettingsState]);

  const handleHexChange = (value: string) => {
    setHexDraft(value);
    const valid = normalizeHex(value);
    if (valid) {
      setAccentHex(valid);
    }
  };

  const handleSyncMrs = async () => {
    setSyncingMrs(true);
    try {
      const status = await invokeSafe<MrsCacheStatus>("sync_mrs_now", undefined, {
        errorTitle: "Ошибка обновления .mrs правил",
      });
      if (status) {
        setMrsStatus(status);
        addToast({
          variant: status.readyCount > 0 ? "success" : "warning",
          title: "Синхронизация .mrs завершена",
          description: `Доступно наборов правил: ${status.readyCount} из ${status.totalCount}`,
        });
      }
    } finally {
      setSyncingMrs(false);
    }
  };

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <div>
        <h1 className="text-xl font-semibold text-zinc-100">Настройки</h1>
        <p className="mt-1 text-xs text-zinc-400">
          Оформление интерфейса, диплинки Android и локальный кэш бинарных правил .mrs
        </p>
      </div>

      <section className="glass-card rounded-2xl p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Palette className="h-4 w-4 text-[var(--accent)]" />
            <h2 className="text-sm font-semibold text-zinc-100">
              Акцентный цвет и автоконтраст (YIQ)
            </h2>
          </div>
          <span className="rounded-lg border border-white/10 bg-white/[0.03] px-2.5 py-1 font-mono text-[11px] text-zinc-400">
            YIQ: {yiq.toFixed(0)} → текст {accentForeground}
          </span>
        </div>

        <div className="mt-4 grid grid-cols-2 gap-2.5 sm:grid-cols-3 lg:grid-cols-6">
          {ACCENT_PRESETS.map((preset) => {
            const active = accentHex.toLowerCase() === preset.hex.toLowerCase();
            return (
              <button
                key={preset.id}
                type="button"
                onClick={() => setAccentHex(preset.hex)}
                className={`flex min-h-[44px] items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left text-xs font-medium transition ${
                  active
                    ? "border-[var(--accent)] bg-white/[0.08] text-zinc-100"
                    : "border-white/[0.08] bg-white/[0.02] text-zinc-400 hover:bg-white/[0.05] hover:text-zinc-200"
                }`}
              >
                <span
                  className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full border border-white/20"
                  style={{ backgroundColor: preset.hex }}
                >
                  {active && (
                    <Check
                      className="h-3 w-3"
                      style={{ color: preset.hex === "#ffffff" ? "#09090b" : "#ffffff" }}
                    />
                  )}
                </span>
                <span className="truncate">{preset.name}</span>
              </button>
            );
          })}
        </div>

        <div className="mt-4 flex flex-wrap items-center gap-3 border-t border-white/[0.07] pt-4">
          <label className="text-xs font-medium text-zinc-400">
            Свой цвет (HEX):
          </label>
          <input
            type="color"
            value={accentHex}
            onChange={(e) => setAccentHex(e.target.value)}
            aria-label="Выбор произвольного акцентного цвета"
            className="h-11 w-12 cursor-pointer rounded-xl border border-white/15 bg-transparent p-0.5"
          />
          <input
            type="text"
            value={hexDraft}
            onChange={(e) => handleHexChange(e.target.value)}
            maxLength={7}
            placeholder="#ffffff"
            className="min-h-[44px] w-28 rounded-xl border border-white/10 bg-black/40 px-3 py-1.5 font-mono text-xs text-zinc-100 focus:border-[var(--accent)] focus:outline-none"
          />
          <span className="rounded-lg bg-[var(--accent)] px-3 py-1.5 text-xs font-semibold text-[var(--accent-foreground)]">
            Пример кнопки
          </span>
        </div>
      </section>

      <div className="grid gap-4 md:grid-cols-3">
        <div className="glass-card flex flex-col justify-between rounded-2xl p-4">
          <div>
            <div className="flex items-center gap-2 text-xs font-semibold text-zinc-200">
              <Shield className="h-4 w-4 text-[var(--accent)]" />
              <span>Совместимость подписок</span>
            </div>
            <p className="mt-2 text-xs leading-relaxed text-zinc-500">
              Отправлять обезличенный стабильный X-HWID устройства при загрузке HTTPS-подписок.
            </p>
          </div>
          <div className="mt-4 flex items-center justify-between border-t border-white/[0.06] pt-3">
            <span className="text-xs text-zinc-300">Отправлять X-HWID</span>
            <ToggleSwitch
              checked={sendHwid}
              onChange={() => setSendHwid(!sendHwid)}
              ariaLabel="Отправлять X-HWID"
            />
          </div>
        </div>

        <div className="glass-card flex flex-col justify-between rounded-2xl p-4">
          <div>
            <div className="flex items-center gap-2 text-xs font-semibold text-zinc-200">
              <Link2 className="h-4 w-4 text-[var(--accent)]" />
              <span>Диплинки Android</span>
            </div>
            <p className="mt-2 text-xs leading-relaxed text-zinc-500">
              Схемы <code className="text-zinc-300">aether://</code>, <code className="text-zinc-300">happ://</code>, <code className="text-zinc-300">v2raytun://</code>, <code className="text-zinc-300">clash://</code> и <code className="text-zinc-300">flclash://</code> перехватываются системой через AndroidManifest.
            </p>
          </div>
          <div className="mt-4 border-t border-white/[0.06] pt-3">
            <span className="inline-flex rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1 text-[11px] font-medium text-emerald-300">
              Активно в манифесте
            </span>
          </div>
        </div>

        <div className="glass-card flex flex-col justify-between rounded-2xl p-4">
          <div>
            <div className="flex items-center gap-2 text-xs font-semibold text-zinc-200">
              <Database className="h-4 w-4 text-[var(--accent)]" />
              <span>Кэш .mrs и данные</span>
            </div>
            <p className="mt-2 break-all font-mono text-[11px] text-zinc-400 selectable">
              {appDataDir || "filesDir"}
            </p>
            <p className="mt-1.5 text-[11px] text-zinc-500">
              Бинарных баз .mrs: {mrsStatus ? `${mrsStatus.readyCount} / ${mrsStatus.totalCount}` : "—"} (фоллбэк встроен)
            </p>
          </div>
          <div className="mt-4 border-t border-white/[0.06] pt-3">
            <button
              type="button"
              disabled={syncingMrs}
              onClick={handleSyncMrs}
              className="inline-flex min-h-[44px] w-full items-center justify-center gap-1.5 rounded-xl border border-white/10 bg-white/[0.04] px-3 py-2 text-xs font-medium text-zinc-200 transition hover:bg-white/[0.08] disabled:opacity-50"
            >
              {syncingMrs ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <RefreshCw className="h-3.5 w-3.5" />
              )}
              <span>Обновить .mrs правила</span>
            </button>
          </div>
        </div>
      </div>

      <section className="glass-card flex flex-wrap items-center justify-between gap-3 rounded-2xl p-5">
        <div>
          <div className="text-sm font-semibold text-zinc-100">Aether Android • v{appVersion}</div>
          <p className="mt-1 text-xs text-zinc-400">
            Движок: Android VpnService + hev-socks5-tunnel + libmihomo.so (arm64-v8a)
          </p>
        </div>
        <GithubAuthorButton />
      </section>
    </div>
  );
};
