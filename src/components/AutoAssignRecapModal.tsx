import { useEffect, useState } from "react";
import { AlertTriangle, Check, Loader2, RefreshCw, Table2, X } from "lucide-react";
import type { AutoAssignReport, TableConfig } from "../lib/types";

interface Props {
  tables: TableConfig[];
  preview: AutoAssignReport;
  onConfirm: () => Promise<void>;
  onCancel: () => void;
}

export default function AutoAssignRecapModal({
  tables,
  preview,
  onConfirm,
  onCancel,
}: Props) {
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape" && !busy) onCancel();
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [busy, onCancel]);

  const activeOrders = tables
    .filter((tb) => tb.is_active)
    .map((tb) => tb.display_order)
    .sort((a, b) => a - b);

  const missingNumbers: number[] = [];
  if (activeOrders.length > 0) {
    const maxOrder = activeOrders[activeOrders.length - 1];
    const orderSet = new Set(activeOrders);
    for (let n = 1; n <= maxOrder; n++) {
      if (!orderSet.has(n)) missingNumbers.push(n);
    }
  }

  async function handleConfirm() {
    if (busy || preview.assigned.length === 0) return;
    setBusy(true);
    try {
      await onConfirm();
    } finally {
      setBusy(false);
    }
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="auto-assign-recap-title"
      className="fixed inset-0 z-[115] grid place-items-center p-4"
      style={{ background: "var(--scrim)" }}
      onClick={() => !busy && onCancel()}
    >
      <div
        className="surface-overlay rounded-xl p-5 max-w-lg w-full animate-rise"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-start justify-between gap-3 mb-3">
          <div className="flex items-center gap-2 min-w-0">
            <RefreshCw size={17} className="shrink-0" style={{ color: "var(--felt)" }} />
            <div className="min-w-0">
              <h2 id="auto-assign-recap-title" className="text-base font-bold truncate">
                Resumo da Atribuição Automática
              </h2>
              <p className="text-[11px] text-[var(--text-secondary)]">
                Confirma a sequência de mesas antes de atribuir.
              </p>
            </div>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={onCancel}
            aria-label="Fechar"
            className="w-7 h-7 rounded grid place-items-center hover:bg-[var(--bg-hover)] shrink-0 disabled:opacity-40"
          >
            <X size={15} />
          </button>
        </div>

        {missingNumbers.length > 0 && (
          <div
            className="rounded-lg px-3 py-2 mb-3 text-[11px] flex items-start gap-2"
            style={{
              background: "color-mix(in oklab, var(--azure) 10%, transparent)",
              border: "1px solid color-mix(in oklab, var(--azure) 28%, transparent)",
              color: "var(--text-secondary)",
            }}
          >
            <Table2 size={14} className="shrink-0 mt-0.5" style={{ color: "var(--azure)" }} />
            <span>
              Ordem sequencial nas mesas ativas:{" "}
              <strong>
                {missingNumbers.map((n) => `Mesa ${n}`).join(", ")}
              </strong>{" "}
              não existe(m), por isso o sistema salta diretamente para as mesas disponíveis seguintes.
            </span>
          </div>
        )}

        {preview.assigned.length > 0 ? (
          <div className="space-y-1.5 max-h-60 overflow-y-auto mb-4">
            {preview.assigned.map((item) => (
              <div
                key={`${item.match_id}-${item.table_id}`}
                className="rounded-lg surface-subtle px-3 py-2 flex items-center justify-between gap-3 text-xs"
              >
                <div className="min-w-0 flex-1">
                  <div className="font-bold truncate">
                    {item.team_a_name} <span className="text-[var(--text-muted)] font-normal">vs</span>{" "}
                    {item.team_b_name}
                  </div>
                  <div className="text-[10px] font-mono text-[var(--text-muted)]">
                    Jogo #{item.match_id} · Ronda {item.round}
                  </div>
                </div>
                <span
                  className="chip shrink-0 font-mono font-bold"
                  style={{ color: "var(--felt)" }}
                >
                  <Table2 size={11} /> {item.table_name} (#{item.table_order})
                </span>
              </div>
            ))}
          </div>
        ) : (
          <div className="rounded-lg surface-subtle p-4 text-center text-xs text-[var(--text-secondary)] mb-4">
            Não há jogos elegíveis para atribuir às mesas livres neste momento.
          </div>
        )}

        {preview.skipped.length > 0 && (
          <div className="mb-4 rounded-lg border border-[var(--border-subtle)] p-3 space-y-1.5 max-h-36 overflow-y-auto">
            <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] flex items-center gap-1.5">
              <AlertTriangle size={11} style={{ color: "var(--brass)" }} />
              Em espera ({preview.skipped.length})
            </div>
            {preview.skipped.map((sk) => (
              <div key={sk.match_id} className="text-[11px] flex items-center justify-between gap-2">
                <span className="truncate font-medium">
                  {sk.team_a_name} vs {sk.team_b_name}
                </span>
                <span className="text-[10px] text-[var(--text-muted)] shrink-0">{sk.reason}</span>
              </div>
            ))}
          </div>
        )}

        <div className="flex justify-end gap-2">
          <button type="button" disabled={busy} onClick={onCancel} className="btn">
            {preview.assigned.length > 0 ? "Cancelar" : "Fechar"}
          </button>
          {preview.assigned.length > 0 && (
            <button
              type="button"
              disabled={busy}
              onClick={handleConfirm}
              className="btn btn-go"
            >
              {busy ? <Loader2 size={13} className="animate-spin" /> : <Check size={13} />}
              Confirmar {preview.assigned.length} atribuição(ões)
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
