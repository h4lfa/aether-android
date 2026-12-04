import React from "react";
import { Globe, Home, LayoutGrid, MoreHorizontal, Network } from "lucide-react";
import { useAppStore, type NavSection } from "../../store/appStore";

interface MobileTab {
  id: NavSection;
  label: string;
  icon: React.FC<{ className?: string }>;
  matchSections: NavSection[];
}

const MOBILE_TABS: MobileTab[] = [
  { id: "home", label: "Главная", icon: Home, matchSections: ["home"] },
  {
    id: "categories",
    label: "Категории",
    icon: LayoutGrid,
    matchSections: ["categories"],
  },
  { id: "nodes", label: "Узлы", icon: Globe, matchSections: ["nodes"] },
  { id: "network", label: "Сеть", icon: Network, matchSections: ["network"] },
  {
    id: "more",
    label: "Ещё",
    icon: MoreHorizontal,
    matchSections: ["more", "route", "inspector", "settings"],
  },
];

export const BottomNav: React.FC = () => {
  const activeSection = useAppStore((s) => s.activeSection);
  const setActiveSection = useAppStore((s) => s.setActiveSection);

  return (
    <nav
      aria-label="Мобильная навигация"
      style={{
        paddingBottom: "max(0.35rem, var(--safe-bottom))",
        paddingLeft: "var(--safe-left)",
        paddingRight: "var(--safe-right)",
      }}
      className="fixed bottom-0 left-0 right-0 z-40 flex wide:hidden border-t border-white/[0.12] bg-zinc-950/95 backdrop-blur-xl"
    >
      <div className="grid w-full grid-cols-5 gap-1 px-1.5 py-1.5">
        {MOBILE_TABS.map((tab) => {
          const Icon = tab.icon;
          const isActive = tab.matchSections.includes(activeSection);
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => setActiveSection(tab.id)}
              className={`flex min-h-[48px] flex-col items-center justify-center gap-1 rounded-xl px-1 py-1.5 text-[11px] font-medium transition active:scale-[0.96] ${
                isActive
                  ? "bg-[var(--accent)] text-[var(--accent-foreground)] shadow-glow"
                  : "text-zinc-400 hover:bg-white/[0.05] hover:text-zinc-100"
              }`}
            >
              <Icon className="h-4 w-4 shrink-0" />
              <span className="truncate leading-none">{tab.label}</span>
            </button>
          );
        })}
      </div>
    </nav>
  );
};
