import { useEffect, useMemo, useRef, useState } from "react";
import { Check, Handshake, Users } from "lucide-react";
import { SCORE_MAX, type ScoringConfig } from "../lib/types";
import { clamp, scoreModeMeta, openingScore, resolveScore } from "../lib/scoring";

interface Props {
  teamAName: string;
  teamBName: string;
  sizeA: number;
  sizeB: number;
  scoring: ScoringConfig;
  mode: string;
  onSubmit: (a: number, b: number) => void;
}

const STEPS = [-10, -1, 1, 10] as const;

export default function ScoreEditor({ teamAName, teamBName, sizeA, sizeB, scoring, mode, onSubmit }: Props) {
  const [a, setA] = useState(() => openingScore(scoring)[0]);
  const [b, setB] = useState(() => openingScore(scoring)[1]);
  const firstInput = useRef<HTMLInputElement>(null);
  const meta = scoreModeMeta(scoring.mode);
  const split = scoring.mode === "split";
  const perPlayer = scoring.unit === "player";

  useEffect(() => {
    const [x, y] = openingScore(scoring);
    setA(x); setB(y);
    firstInput.current?.focus();
    firstInput.current?.select();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scoring.mode, scoring.target, scoring.unit, teamAName, teamBName]);

  const setSide = (side: "a" | "b", value: number) => {
    const v = clamp(value, 0, SCORE_MAX);
    if (split) {
      const capped = clamp(v, 0, scoring.target);
      if (side === "a") { setA(capped); setB(scoring.target - capped); }
      else { setB(capped); setA(scoring.target - capped); }
      return;
    }
    if (side === "a") setA(v); else setB(v);
  };

  const resolved = useMemo(
    () => resolveScore(scoring, a, b, sizeA, sizeB, mode),
    [scoring, a, b, sizeA, sizeB, mode]
  );

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && !resolved.error) {
        e.preventDefault();
        onSubmit(a, b);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [a, b, resolved.error, onSubmit]);

  const verdict = resolved.error ? resolved.error
    : resolved.winner === "draw" ? "Empate - os dois lados somam o valor de empate"
    : `Vence ${resolved.winner === "a" ? teamAName : teamBName}`;

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-2 flex-wrap">
        <span className="chip" style={{ color: meta.hue }}>{meta.label}</span>
        <span className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
          {perPlayer ? `por pessoa · máx. ${SCORE_MAX}` : `por equipa · máx. ${SCORE_MAX}`}
          {split && ` · total ${scoring.target}`}
          {scoring.mode === "race" && ` · alvo ${scoring.target}`}
        </span>
      </div>

      <div className="space-y-2">
        <ScoreRow ref={firstInput} label={teamAName} raw={a} total={resolved.a} members={sizeA}
          perPlayer={perPlayer} max={split ? scoring.target : SCORE_MAX}
          winner={resolved.winner === "a"} onChange={(v) => setSide("a", v)} />
        <ScoreRow label={teamBName} raw={b} total={resolved.b} members={sizeB}
          perPlayer={perPlayer} max={split ? scoring.target : SCORE_MAX}
          winner={resolved.winner === "b"} onChange={(v) => setSide("b", v)} />
      </div>

      {split && (
        <div className="flex items-center gap-2">
          <div className="flex-1 h-1.5 rounded-full overflow-hidden bg-[var(--border-strong)]">
            <div className="h-full transition-all duration-200"
              style={{ width: `${scoring.target ? (resolved.a / scoring.target) * 100 : 0}%`, background: "var(--felt)" }} />
          </div>
          <span className="font-mono text-[10px] tabular-nums text-[var(--text-muted)] shrink-0">
            {resolved.a + resolved.b}/{scoring.target}
          </span>
        </div>
      )}

      <div className="flex items-center justify-between gap-3 pt-0.5">
        <span className="text-xs font-semibold leading-snug flex items-center gap-1.5 min-w-0"
          style={{ color: resolved.error ? "var(--brass)" : resolved.winner === "draw" ? "var(--azure)" : "var(--felt)" }}>
          {resolved.winner === "draw" && !resolved.error && <Handshake size={13} className="shrink-0" />}
          <span className="truncate">{verdict}</span>
        </span>
        <button type="button" onClick={() => onSubmit(a, b)} disabled={!!resolved.error}
          className="btn btn-go shrink-0" title="Ctrl+Enter">
          <Check size={14} /> Confirmar
        </button>
      </div>
    </div>
  );
}

interface RowProps {
  label: string; raw: number; total: number; members: number;
  perPlayer: boolean; max: number; winner: boolean; onChange: (v: number) => void;
}

const ScoreRow = ({ ref, ...p }: RowProps & { ref?: React.Ref<HTMLInputElement> }) => {
  const { label, raw, total, members, perPlayer, max, winner, onChange } = p;
  function onKey(e: React.KeyboardEvent<HTMLInputElement>) {
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      onChange(raw + (e.shiftKey ? 10 : 1) * (e.key === "ArrowUp" ? 1 : -1));
    }
  }
  return (
    <div className="rounded-lg border px-3 py-2.5 transition"
      style={{
        background: winner ? "color-mix(in oklab, var(--felt) 10%, var(--bg-surface))" : "var(--bg-surface)",
        borderColor: winner ? "color-mix(in oklab, var(--felt) 42%, transparent)" : "var(--border-subtle)",
      }}>
      <div className="flex items-center justify-between gap-2 mb-2">
        <span className="text-xs font-bold truncate" title={label}>{label}</span>
        {perPlayer ? (
          <span className="chip shrink-0" style={{ color: "var(--violet)" }}>
            <Users size={9} /> {raw} × {members} = {total}
          </span>
        ) : (
          <span className="font-mono text-lg font-black tabular-nums shrink-0" style={{ color: winner ? "var(--felt)" : "var(--text-muted)" }}>{total}</span>
        )}
      </div>
      <div className="flex items-center gap-1.5">
        <div className="flex gap-1 shrink-0">
          {STEPS.filter((s) => s < 0).map((s) => (
            <button key={s} type="button" onClick={() => onChange(raw + s)} disabled={raw <= 0}
              className="w-10 h-9 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-subtle)] hover:bg-[var(--bg-hover)] font-mono text-[11px] font-bold disabled:opacity-25 transition"
              aria-label={`${s} em ${label}`}>{s}</button>
          ))}
        </div>
        <input ref={ref} type="number" inputMode="numeric" min={0} max={max} value={raw}
          onChange={(e) => onChange(Number(e.target.value))} onKeyDown={onKey}
          onFocus={(e) => e.currentTarget.select()}
          className="flex-1 min-w-0 h-9 text-center text-base font-mono font-black rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none focus:border-[var(--felt)] tabular-nums"
          aria-label={`Marcador de ${label}`} />
        <div className="flex gap-1 shrink-0">
          {STEPS.filter((s) => s > 0).map((s) => (
            <button key={s} type="button" onClick={() => onChange(raw + s)} disabled={raw >= max}
              className="w-10 h-9 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-subtle)] hover:bg-[var(--bg-hover)] font-mono text-[11px] font-bold disabled:opacity-25 transition"
              aria-label={`+${s} em ${label}`}>+{s}</button>
          ))}
        </div>
      </div>
    </div>
  );
};