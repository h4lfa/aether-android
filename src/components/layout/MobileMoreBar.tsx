import React from "react";
import { Activity, Compass, Settings } from "lucide-react";
import { useAppStore, type NavSection } from "../../store/appStore";

interface MoreTab {
  id: NavSection;
  label: string;
  icon: React.FC<{ className?: string }>;
}

const MORE_TABS: MoreTab[] = [
  { id: "settings", label: "Настройки", icon: Settings },
  { id: "inspector", label: "Логи и трафик", icon: Activity },
  { id: "route", label: "Маршруты", icon: Compass },
];

export const MobileMoreBar: React.FC = () => {
  const activeSection = useAppStore((s) => s.activeSection);
  const setActiveSection = useAppStore((s) => s.setActiveSection);

  const isMoreArea =
    activeSection === "more" ||
    activeSection === "settings" ||
    activeSection === "inspector" ||
    activeSection === "route";

  if (!isMoreArea) return null;

  const effectiveTab: NavSection =
    activeSection === "more" ? "settings" : activeSection;

  return (
    <div className="mb-4 flex flex-col gap-2 wide:hidden">
      <div className="flex items-center justify-between gap-2 px-0.5">
        <span className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
          Ещё и диагностика
        </span>
      </div>

      <div className="grid grid-cols-3 gap-1.5 rounded-2xl border border-white/[0.08] bg-zinc-950/90 p-1.5">
        {MORE_TABS.map((item) => {
          const Icon = item.icon;
          const active = effectiveTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => setActiveSection(item.id)}
              className={`flex min-h-[44px] items-center justify-center gap-1.5 rounded-xl px-2 py-2 text-xs font-medium transition ${
                active
                  ? "bg-[var(--accent)] text-[var(--accent-foreground)] shadow-glow"
                  : "text-zinc-400 hover:bg-white/[0.05] hover:text-zinc-100"
              }`}
            >
              <Icon className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">{item.label}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
};
