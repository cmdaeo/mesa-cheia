import { useState } from "react";

interface Props {
  teamAName: string;
  teamBName: string;
  nearFinalA?: boolean;
  nearFinalB?: boolean;
  total?: number;
  onSubmit: (a: number, b: number) => void;
}

export default function ScoreEditor({
  teamAName,
  teamBName,
  nearFinalA,
  nearFinalB,
  total = 120,
  onSubmit,
}: Props) {
  const half = Math.floor(total / 2);
  const [a, setA] = useState(half);
  const [b, setB] = useState(total - half);

  function updateA(v: number) {
    const c = Math.max(0, Math.min(total, v));
    setA(c);
    setB(total - c);
  }

  function updateB(v: number) {
    const c = Math.max(0, Math.min(total, v));
    setB(c);
    setA(total - c);
  }

  const tie = a === b;
  const aWins = !tie && a > b;
  const bWins = !tie && b > a;

  return (
    <div className="space-y-3">
      {/* Atalhos rápidos por equipa */}
      <div className="grid grid-cols-2 gap-2">
        <div className="surface-subtle rounded-md p-2">
          <div className="text-[11px] font-bold truncate mb-1.5" title={teamAName}>
            Vitória: {teamAName}
          </div>
          <div className="grid grid-cols-3 gap-1">
            <button
              type="button"
              onClick={() => updateA(65)}
              className="h-7 rounded text-[11px] font-mono font-semibold border border-[var(--border-subtle)] bg-[var(--bg-surface)] hover:bg-[var(--bg-hover)]"
            >
              Normal
            </button>
            <button
              type="button"
              onClick={() => updateA(95)}
              className="h-7 rounded text-[11px] font-mono font-semibold border border-[var(--border-subtle)] bg-[var(--bg-surface)] hover:bg-[var(--bg-hover)]"
            >
              Capote
            </button>
            <button
              type="button"
              onClick={() => updateA(120)}
              className="h-7 rounded text-[11px] font-mono font-semibold border border-[var(--border-subtle)] bg-[var(--bg-surface)] hover:bg-[var(--bg-hover)]"
            >
              120-0
            </button>
          </div>
        </div>

        <div className="surface-subtle rounded-md p-2">
          <div className="text-[11px] font-bold truncate mb-1.5" title={teamBName}>
            Vitória: {teamBName}
          </div>
          <div className="grid grid-cols-3 gap-1">
            <button
              type="button"
              onClick={() => updateB(65)}
              className="h-7 rounded text-[11px] font-mono font-semibold border border-[var(--border-subtle)] bg-[var(--bg-surface)] hover:bg-[var(--bg-hover)]"
            >
              Normal
            </button>
            <button
              type="button"
              onClick={() => updateB(95)}
              className="h-7 rounded text-[11px] font-mono font-semibold border border-[var(--border-subtle)] bg-[var(--bg-surface)] hover:bg-[var(--bg-hover)]"
            >
              Capote
            </button>
            <button
              type="button"
              onClick={() => updateB(120)}
              className="h-7 rounded text-[11px] font-mono font-semibold border border-[var(--border-subtle)] bg-[var(--bg-surface)] hover:bg-[var(--bg-hover)]"
            >
              0-120
            </button>
          </div>
        </div>
      </div>

      {/* Ajuste manual de pontos */}
      <div className="surface-subtle rounded-md p-2.5 space-y-2">
        <div className="flex justify-between items-center text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
          <span>Ajuste Fino</span>
          <span>Total: {total} pts</span>
        </div>

        <ScoreRow
          label={teamAName}
          value={a}
          onChange={updateA}
          max={total}
          isWinner={aWins}
          nearFinal={nearFinalA}
        />
        <ScoreRow
          label={teamBName}
          value={b}
          onChange={updateB}
          max={total}
          isWinner={bWins}
          nearFinal={nearFinalB}
        />
      </div>

      <div className="flex items-center justify-between gap-3 pt-1">
        <span
          className={`text-xs font-medium truncate ${
            tie ? "text-amber-600 dark:text-amber-400" : "text-[var(--text-secondary)]"
          }`}
        >
          {tie
            ? "Empate não permitido - ajusta os pontos"
            : `Vencedor: ${aWins ? teamAName : teamBName}`}
        </span>
        <button
          onClick={() => onSubmit(a, b)}
          disabled={tie}
          className="h-9 px-4 text-xs font-semibold rounded-md bg-[#1b6e44] hover:bg-[#155836] text-white disabled:opacity-40 shrink-0 transition"
        >
          Confirmar Resultado
        </button>
      </div>
    </div>
  );
}

function ScoreRow({
  label,
  value,
  onChange,
  max,
  isWinner,
  nearFinal,
}: {
  label: string;
  value: number;
  onChange: (v: number) => void;
  max: number;
  isWinner: boolean;
  nearFinal?: boolean;
}) {
  return (
    <div
      className={`flex items-center justify-between gap-2 px-2.5 py-1.5 rounded border ${
        isWinner
          ? "bg-[#1b6e44]/10 border-[#1b6e44]/40"
          : "bg-[var(--bg-surface)] border-[var(--border-subtle)]"
      }`}
    >
      <div className="min-w-0 flex-1 flex items-center gap-1.5">
        <span
          className={`text-xs truncate ${
            isWinner ? "font-bold text-[var(--text-primary)]" : "font-medium text-[var(--text-secondary)]"
          }`}
          title={label}
        >
          {label}
        </span>
        {nearFinal && (
          <span className="text-[9px] font-mono uppercase px-1 py-0.5 rounded bg-amber-500/15 text-amber-700 dark:text-amber-300 font-bold shrink-0">
            Match Point
          </span>
        )}
      </div>

      <div className="flex items-center gap-1 shrink-0">
        <button
          type="button"
          onClick={() => onChange(value - 10)}
          disabled={value <= 0}
          className="w-8 h-8 text-[11px] font-mono font-semibold rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-hover)] disabled:opacity-30"
        >
          -10
        </button>
        <button
          type="button"
          onClick={() => onChange(value - 1)}
          disabled={value <= 0}
          className="w-7 h-8 text-[11px] font-mono font-semibold rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-hover)] disabled:opacity-30"
        >
          -1
        </button>
        <input
          type="number"
          min={0}
          max={max}
          value={value}
          onChange={(e) => onChange(Number(e.target.value) || 0)}
          className="w-12 h-8 text-center text-sm font-mono font-bold rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none"
        />
        <button
          type="button"
          onClick={() => onChange(value + 1)}
          disabled={value >= max}
          className="w-7 h-8 text-[11px] font-mono font-semibold rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-hover)] disabled:opacity-30"
        >
          +1
        </button>
        <button
          type="button"
          onClick={() => onChange(value + 10)}
          disabled={value >= max}
          className="w-8 h-8 text-[11px] font-mono font-semibold rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-hover)] disabled:opacity-30"
        >
          +10
        </button>
      </div>
    </div>
  );
}