import React, { useEffect, useState } from "react";
import { Activity, Terminal, Trash2, X } from "lucide-react";
import { useAppStore } from "../store/appStore";
import { invokeSafe, isTauriRuntime } from "../lib/tauriBridge";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} Б`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} КБ`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} МБ`;
}

export const InspectorLogsPage: React.FC = () => {
  const [tab, setTab] = useState<"connections" | "logs">("connections");
  const [filterText, setFilterText] = useState("");

  const connections = useAppStore((s) => s.connections);
  const logs = useAppStore((s) => s.logs);
  const setLogs = useAppStore((s) => s.setLogs);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    invokeSafe<typeof logs>("get_core_logs", undefined, { silent: true }).then((entries) => {
      if (entries) setLogs(entries);
    });
  }, [setLogs]);

  const handleCloseConnection = async (id: string) => {
    await invokeSafe("close_core_connection", { id }, { errorTitle: "Ошибка закрытия соединения" });
  };

  const handleClearLogs = async () => {
    await invokeSafe("clear_core_logs", undefined, { silent: true });
    setLogs([]);
  };

  const query = filterText.trim().toLowerCase();
  const visibleConnections = connections
    .filter((c) => {
      if (!query) return true;
      const host = c.metadata.host || c.metadata.destinationIP || "";
      const rule = c.rule || "";
      return host.toLowerCase().includes(query) || rule.toLowerCase().includes(query);
    })
    .slice(0, 120);

  const visibleLogs = logs
    .filter((l) => (!query ? true : l.message.toLowerCase().includes(query)))
    .slice(-200);

  return (
    <div className="mx-auto flex h-full max-w-5xl flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-zinc-100">Инспектор и логи</h1>
          <p className="mt-1 text-xs text-zinc-400">
            Активные соединения из /connections ({connections.length}) и журнал ядра mihomo ({logs.length})
          </p>
        </div>

        <div className="flex w-full flex-wrap items-center gap-2 sm:w-auto">
          <input
            type="text"
            value={filterText}
            onChange={(e) => setFilterText(e.target.value)}
            placeholder="Фильтр по домену или тексту..."
            className="min-h-[44px] w-full flex-1 rounded-xl border border-white/10 bg-black/30 px-3 py-2 text-xs text-zinc-100 placeholder:text-zinc-600 focus:border-[var(--accent)] focus:outline-none sm:w-56 sm:flex-none"
          />

          <div className="flex flex-1 rounded-xl border border-white/10 bg-black/30 p-1 sm:flex-none">
            <button
              type="button"
              onClick={() => setTab("connections")}
              className={`inline-flex min-h-[44px] flex-1 items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition sm:flex-none ${
                tab === "connections"
                  ? "bg-[var(--accent)] text-[var(--accent-foreground)]"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              <Activity className="h-3.5 w-3.5" />
              <span>Соединения</span>
            </button>
            <button
              type="button"
              onClick={() => setTab("logs")}
              className={`inline-flex min-h-[44px] flex-1 items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition sm:flex-none ${
                tab === "logs"
                  ? "bg-[var(--accent)] text-[var(--accent-foreground)]"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              <Terminal className="h-3.5 w-3.5" />
              <span>Логи ядра</span>
            </button>
          </div>

          {tab === "logs" && (
            <button
              type="button"
              onClick={handleClearLogs}
              className="flex min-h-[44px] min-w-[44px] items-center justify-center rounded-xl border border-white/10 bg-white/[0.03] p-2 text-zinc-400 transition hover:bg-white/[0.08] hover:text-zinc-100"
              aria-label="Очистить логи"
            >
              <Trash2 className="h-4 w-4" />
            </button>
          )}
        </div>
      </div>

      <section className="glass-card flex min-h-0 flex-1 flex-col overflow-hidden rounded-2xl">
        {tab === "connections" ? (
          visibleConnections.length === 0 ? (
            <div className="flex flex-1 items-center justify-center p-8 text-xs text-zinc-500">
              Нет активных соединений для отображения
            </div>
          ) : (
            <div className="flex-1 overflow-y-auto">
              {/* Mobile cards */}
              <div className="divide-y divide-white/[0.06] wide:hidden">
                {visibleConnections.map((conn) => {
                  const target =
                    conn.metadata.host ||
                    `${conn.metadata.destinationIP ?? "?"}:${conn.metadata.destinationPort ?? ""}`;
                  return (
                    <div key={conn.id} className="flex items-start justify-between gap-2 p-3.5">
                      <div className="min-w-0 flex-1">
                        <div className="truncate font-mono text-xs font-medium text-zinc-100 selectable">
                          {target}
                        </div>
                        <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-zinc-400">
                          <span>{conn.rule}</span>
                          <span className="text-zinc-600">•</span>
                          <span className="truncate text-zinc-300">{conn.chains.join(" → ")}</span>
                        </div>
                        <div className="mt-1 font-mono text-[11px] text-zinc-500">
                          ↓{formatBytes(conn.download)} / ↑{formatBytes(conn.upload)}
                        </div>
                      </div>
                      <button
                        type="button"
                        onClick={() => handleCloseConnection(conn.id)}
                        className="flex min-h-[44px] min-w-[44px] shrink-0 items-center justify-center rounded-xl text-zinc-500 hover:bg-rose-500/20 hover:text-rose-300"
                        aria-label="Закрыть соединение"
                      >
                        <X className="h-4 w-4" />
                      </button>
                    </div>
                  );
                })}
              </div>

              {/* Tablet / Landscape table */}
              <table className="hidden w-full text-left text-xs wide:table">
                <thead className="sticky top-0 border-b border-white/[0.08] bg-zinc-950/90 text-zinc-400">
                  <tr>
                    <th className="px-4 py-2.5 font-medium">Назначение</th>
                    <th className="px-3 py-2.5 font-medium">Правило</th>
                    <th className="px-3 py-2.5 font-medium">Цепочка</th>
                    <th className="px-3 py-2.5 font-medium">Трафик</th>
                    <th className="px-3 py-2.5 text-right font-medium">Действие</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-white/[0.05]">
                  {visibleConnections.map((conn) => {
                    const target =
                      conn.metadata.host ||
                      `${conn.metadata.destinationIP ?? "?"}:${conn.metadata.destinationPort ?? ""}`;
                    return (
                      <tr key={conn.id} className="hover:bg-white/[0.02]">
                        <td className="max-w-[240px] truncate px-4 py-2 font-mono text-zinc-200 selectable">
                          {target}
                        </td>
                        <td className="px-3 py-2 text-zinc-400">{conn.rule}</td>
                        <td className="max-w-[180px] truncate px-3 py-2 text-zinc-300">
                          {conn.chains.join(" → ")}
                        </td>
                        <td className="px-3 py-2 font-mono text-[11px] text-zinc-400">
                          ↓{formatBytes(conn.download)} / ↑{formatBytes(conn.upload)}
                        </td>
                        <td className="px-3 py-2 text-right">
                          <button
                            type="button"
                            onClick={() => handleCloseConnection(conn.id)}
                            className="inline-flex min-h-[44px] min-w-[44px] items-center justify-center rounded-xl p-1 text-zinc-500 hover:bg-rose-500/20 hover:text-rose-300"
                            aria-label="Закрыть соединение"
                          >
                            <X className="h-4 w-4" />
                          </button>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )
        ) : visibleLogs.length === 0 ? (
          <div className="flex flex-1 items-center justify-center p-8 text-xs text-zinc-500">
            Журнал ядра пуст
          </div>
        ) : (
          <div className="flex-1 overflow-y-auto p-3 font-mono text-[11px] leading-relaxed selectable">
            {visibleLogs.map((entry, idx) => (
              <div key={`${entry.timestamp}-${idx}`} className="flex gap-2.5 py-0.5">
                <span className="shrink-0 text-zinc-600">{entry.timestamp}</span>
                <span
                  className={`shrink-0 uppercase ${
                    entry.level === "error"
                      ? "text-rose-400"
                      : entry.level === "warning"
                        ? "text-amber-400"
                        : "text-emerald-400"
                  }`}
                >
                  [{entry.level}]
                </span>
                <span className="break-all text-zinc-300">{entry.message}</span>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
};
