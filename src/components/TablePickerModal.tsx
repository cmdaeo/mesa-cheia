import { useEffect, useMemo, useState } from "react";
import { Loader2, Play, Table2, X, Zap } from "lucide-react";
import type { Match, TableConfig } from "../lib/types";

interface Props {
  match: Match;
  teamAName: string;
  teamBName: string;
  tables: TableConfig[];
  matches: Match[];
  mode: "assign" | "start";
  onSelectTable: (tableNo: number) => Promise<void>;
  onAutoAssign?: () => Promise<void>;
  onNoTable: () => Promise<void>;
  onCancel: () => void;
}

export default function TablePickerModal({
  match,
  teamAName,
  teamBName,
  tables,
  matches,
  mode,
  onSelectTable,
  onAutoAssign,
  onNoTable,
  onCancel,
}: Props) {
  const [busy, setBusy] = useState(false);
  const [manualNo, setManualNo] = useState("");
  const [showManual, setShowManual] = useState(false);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape" && !busy) onCancel();
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [busy, onCancel]);

  const activeTables = useMemo(
    () => tables.filter((tb) => tb.is_active).sort((a, b) => a.display_order - b.display_order),
    [tables]
  );

  const busyMap = useMemo(() => {
    const map = new Map<number, Match>();
    for (const m of matches) {
      if (m.id === match.id) continue;
      if (m.status !== "playing" && m.status !== "pending") continue;
      if (m.table_id) {
        const tb = tables.find((t) => t.id === m.table_id);
        if (tb) map.set(tb.id, m);
      } else if (m.table_no > 0) {
        const tb = tables.find((t) => t.display_order === m.table_no);
        if (tb) map.set(tb.id, m);
      }
    }
    return map;
  }, [matches, match.id, tables]);

  const parsedManual = parseInt(manualNo, 10);

  async function run(fn: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    try {
      await fn();
    } finally {
      setBusy(false);
    }
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="table-picker-title"
      className="fixed inset-0 z-[115] grid place-items-center p-4"
      style={{ background: "var(--scrim)" }}
      onClick={() => !busy && onCancel()}
    >
      <div
        className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-start justify-between gap-3 mb-2">
          <div className="flex items-center gap-2 min-w-0">
            <Table2 size={17} className="shrink-0" style={{ color: "var(--wine)" }} />
            <div className="min-w-0">
              <h2 id="table-picker-title" className="text-base font-bold truncate">
                {mode === "start" ? "Selecionar mesa para começar" : "Selecionar mesa"}
              </h2>
              <p className="text-[11px] text-[var(--text-secondary)] truncate">
                {teamAName} vs {teamBName}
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

        <p className="text-xs text-[var(--text-secondary)] mb-3 leading-snug">
          {mode === "start"
            ? "Escolhe a mesa para esta partida, usa a atribuição automática sequencial ou inicia sem mesa."
            : "Escolhe uma mesa da lista, auto-atribui ou opta por jogar sem mesa."}
        </p>

        {activeTables.length > 0 ? (
          <div className="space-y-1.5 mb-3 max-h-60 overflow-y-auto">
            {activeTables.map((tb) => {
              const occupiedBy = busyMap.get(tb.id);
              const isCurrent =
                match.table_id === tb.id ||
                (match.table_id == null && match.table_no === tb.display_order);
              return (
                <button
                  key={tb.id}
                  type="button"
                  disabled={busy}
                  onClick={() => run(() => onSelectTable(tb.display_order))}
                  className="w-full text-left px-3 py-2.5 rounded-lg surface-subtle hover:bg-[var(--bg-hover)] transition flex items-center justify-between gap-2 disabled:opacity-50"
                  style={
                    isCurrent
                      ? { borderColor: "var(--felt)", borderWidth: "1px", borderStyle: "solid" }
                      : undefined
                  }
                >
                  <div className="min-w-0">
                    <div className="text-sm font-semibold truncate">{tb.name}</div>
                    <div className="text-[10px] font-mono text-[var(--text-muted)]">
                      Ordem #{tb.display_order}
                    </div>
                  </div>
                  <span
                    className="chip shrink-0"
                    style={{
                      color: occupiedBy
                        ? "var(--brass)"
                        : isCurrent
                        ? "var(--felt)"
                        : "var(--felt)",
                    }}
                  >
                    {isCurrent ? "Atual" : occupiedBy ? `Ocupada · R${occupiedBy.round}` : "Livre"}
                  </span>
                </button>
              );
            })}
          </div>
        ) : (
          <div className="rounded-lg surface-subtle p-3 mb-3 text-xs text-[var(--text-secondary)]">
            Não existem mesas configuradas neste torneio. Podes indicar um número de mesa ou avançar sem mesa.
          </div>
        )}

        {(activeTables.length === 0 || showManual) ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              if (Number.isInteger(parsedManual) && parsedManual > 0) {
                run(() => onSelectTable(parsedManual));
              }
            }}
            className="flex gap-2 mb-3"
          >
            <input
              type="number"
              min={1}
              step={1}
              value={manualNo}
              onChange={(e) => setManualNo(e.target.value)}
              placeholder="Nº da mesa (ex: 1)"
              className="field h-9 flex-1 font-mono text-xs"
              disabled={busy}
            />
            <button
              type="submit"
              disabled={busy || !Number.isInteger(parsedManual) || parsedManual <= 0}
              className="btn btn-wine h-9 text-xs"
            >
              {busy ? <Loader2 size={12} className="animate-spin" /> : <Table2 size={12} />}
              {mode === "start" ? "Atribuir e começar" : "Atribuir"}
            </button>
          </form>
        ) : (
          <div className="flex items-center justify-between gap-2 mb-3">
            <button
              type="button"
              disabled={busy}
              onClick={() => setShowManual(true)}
              className="text-[11px] font-semibold text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            >
              Introduzir número manual…
            </button>
            {onAutoAssign && (
              <button
                type="button"
                disabled={busy}
                onClick={() => run(onAutoAssign)}
                className="btn h-8 text-xs"
              >
                <Zap size={12} /> Auto-atribuir próxima
              </button>
            )}
          </div>
        )}

        <div className="flex gap-2 pt-2 border-t border-[var(--border-subtle)]">
          <button
            type="button"
            disabled={busy}
            onClick={onCancel}
            className="btn flex-1"
          >
            Cancelar
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => run(onNoTable)}
            className={mode === "start" ? "btn btn-go flex-1" : "btn flex-1"}
          >
            {busy ? (
              <Loader2 size={13} className="animate-spin" />
            ) : mode === "start" ? (
              <Play size={13} />
            ) : null}
            {mode === "start" ? "Começar sem mesa" : "Sem mesa"}
          </button>
        </div>
      </div>
    </div>
  );
}
