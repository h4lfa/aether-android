import React from "react";
import { useAppStore } from "../../store/appStore";
import { AetherLogo } from "../ui/AetherLogo";
import { GithubAuthorButton } from "../ui/GithubAuthorButton";

export const MobileHeader: React.FC = () => {
  const connectionState = useAppStore((s) => s.connectionState);
  const setActiveSection = useAppStore((s) => s.setActiveSection);

  const badge =
    connectionState === "connected"
      ? {
          dot: "bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.7)]",
          text: "Активен",
          pill: "border-emerald-500/35 bg-emerald-500/10 text-emerald-300",
        }
      : connectionState === "connecting"
        ? {
            dot: "bg-amber-400 animate-pulse",
            text: "Запуск...",
            pill: "border-amber-500/35 bg-amber-500/10 text-amber-300",
          }
        : connectionState === "error"
          ? {
              dot: "bg-rose-400",
              text: "Ошибка",
              pill: "border-rose-500/35 bg-rose-500/10 text-rose-300",
            }
          : {
              dot: "bg-zinc-500",
              text: "Отключён",
              pill: "border-white/15 bg-white/[0.04] text-zinc-400",
            };

  return (
    <header
      style={{
        paddingTop: "var(--safe-top)",
        paddingLeft: "var(--safe-left)",
        paddingRight: "var(--safe-right)",
      }}
      className="relative z-30 flex wide:hidden shrink-0 border-b border-white/[0.08] bg-black/95 backdrop-blur-xl"
    >
      <div className="flex min-h-[54px] w-full items-center justify-between gap-2 px-3.5 py-1.5">
        <button
          type="button"
          onClick={() => setActiveSection("home")}
          className="flex min-h-[44px] items-center gap-2 rounded-xl pr-2 text-left transition active:scale-[0.98]"
          aria-label="Перейти на главную"
        >
          <AetherLogo className="h-6 w-6 shrink-0" />
          <span className="text-sm font-semibold tracking-tight text-zinc-100">Aether</span>
          <span
            className={`inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium ${badge.pill}`}
          >
            <span className={`h-1.5 w-1.5 rounded-full ${badge.dot}`} />
            <span>{badge.text}</span>
          </span>
        </button>

        <GithubAuthorButton compact className="min-h-[44px] shrink-0 px-3 text-xs" />
      </div>
    </header>
  );
};
