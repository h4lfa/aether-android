import React from "react";
import { AlertCircle, AlertTriangle, CheckCircle2, Info, X } from "lucide-react";
import { useAppStore, type ToastVariant } from "../../store/appStore";

const ICON_MAP: Record<ToastVariant, React.ReactNode> = {
  info: <Info className="h-4 w-4 shrink-0 text-[var(--accent)]" />,
  success: <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />,
  warning: <AlertTriangle className="h-4 w-4 shrink-0 text-amber-400" />,
  error: <AlertCircle className="h-4 w-4 shrink-0 text-rose-400" />,
};

const BORDER_MAP: Record<ToastVariant, string> = {
  info: "border-white/15",
  success: "border-emerald-500/30",
  warning: "border-amber-500/30",
  error: "border-rose-500/35",
};

export const ToastContainer: React.FC = () => {
  const toasts = useAppStore((s) => s.toasts);
  const removeToast = useAppStore((s) => s.removeToast);

  if (toasts.length === 0) return null;

  return (
    <div className="pointer-events-none fixed bottom-[calc(5.1rem+var(--safe-bottom))] left-3 right-3 z-[9998] flex flex-col gap-2 wide:bottom-4 wide:left-auto wide:right-4 wide:w-80">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          className={`pointer-events-auto flex items-start gap-2.5 rounded-xl border bg-zinc-950/95 p-3.5 shadow-2xl backdrop-blur-xl ${BORDER_MAP[toast.variant]}`}
        >
          <div className="mt-0.5">{ICON_MAP[toast.variant]}</div>
          <div className="min-w-0 flex-1">
            <div className="text-xs font-semibold text-zinc-100">{toast.title}</div>
            {toast.description && (
              <div className="mt-1 break-words text-[11px] leading-relaxed text-zinc-400 selectable">
                {toast.description}
              </div>
            )}
          </div>
          <button
            type="button"
            onClick={() => removeToast(toast.id)}
            className="flex min-h-[44px] min-w-[44px] items-center justify-center rounded-xl text-zinc-500 transition hover:bg-white/10 hover:text-zinc-200"
            aria-label="Закрыть уведомление"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      ))}
    </div>
  );
};
