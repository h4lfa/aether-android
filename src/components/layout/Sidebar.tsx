import React from "react";
import {
  Activity,
  Compass,
  Globe,
  Home,
  LayoutGrid,
  Network,
  Settings,
} from "lucide-react";
import { useAppStore, type NavSection } from "../../store/appStore";
import { AetherLogo } from "../ui/AetherLogo";
import { GithubAuthorButton } from "../ui/GithubAuthorButton";

interface NavItem {
  id: NavSection;
  label: string;
  icon: React.FC<{ className?: string }>;
}

const NAV_ITEMS: NavItem[] = [
  { id: "home", label: "Главная", icon: Home },
  { id: "categories", label: "Категории", icon: LayoutGrid },
  { id: "nodes", label: "Узлы и WARP", icon: Globe },
  { id: "network", label: "Сеть и DNS", icon: Network },
  { id: "route", label: "Поиск маршрута", icon: Compass },
  { id: "inspector", label: "Инспектор и логи", icon: Activity },
  { id: "settings", label: "Настройки", icon: Settings },
];

export const Sidebar: React.FC = () => {
  const activeSection = useAppStore((s) => s.activeSection);
  const setActiveSection = useAppStore((s) => s.setActiveSection);
  const appVersion = useAppStore((s) => s.appVersion);

  const normalizedSection: NavSection =
    activeSection === "more" ? "settings" : activeSection;

  return (
    <aside
      style={{
        paddingTop: "calc(0.75rem + var(--safe-top))",
        paddingBottom: "calc(0.75rem + var(--safe-bottom))",
        paddingLeft: "calc(0.75rem + var(--safe-left))",
      }}
      className="hidden wide:flex w-52 lg:w-56 shrink-0 flex-col justify-between overflow-y-auto border-r border-white/[0.08] bg-zinc-950/85 p-3 backdrop-blur-xl"
    >
      <div className="flex flex-col gap-3">
        <div className="flex items-center gap-2.5 px-2 py-1.5">
          <AetherLogo className="h-6 w-6" />
          <span className="text-sm font-semibold tracking-tight text-zinc-100">Aether</span>
          <span className="rounded-full border border-white/15 bg-white/[0.05] px-2 py-0.5 text-[10px] font-medium text-zinc-300">
            Android
          </span>
        </div>

        <nav className="flex flex-col gap-1" aria-label="Основная навигация">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const isActive = normalizedSection === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setActiveSection(item.id)}
                className={`group flex min-h-[44px] items-center gap-2.5 rounded-xl px-3 py-2 text-left text-[13px] font-medium transition-all duration-150 ${
                  isActive
                    ? "bg-[var(--accent)] text-[var(--accent-foreground)] shadow-glow"
                    : "text-zinc-400 hover:bg-white/[0.05] hover:text-zinc-100"
                }`}
              >
                <Icon
                  className={`h-4 w-4 shrink-0 ${
                    isActive
                      ? "text-[var(--accent-foreground)]"
                      : "text-zinc-500 group-hover:text-zinc-200"
                  }`}
                />
                <span className="whitespace-nowrap">{item.label}</span>
              </button>
            );
          })}
        </nav>
      </div>

      <div className="mt-3 flex flex-col gap-2 border-t border-white/[0.07] pt-3">
        <div className="flex items-center justify-between gap-2 px-1">
          <GithubAuthorButton compact className="min-h-[44px] px-3 text-[12px]" />
          <span className="text-[11px] text-zinc-500">v{appVersion}</span>
        </div>
      </div>
    </aside>
  );
};
