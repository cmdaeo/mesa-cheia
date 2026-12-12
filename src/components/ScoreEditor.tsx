import { useEffect, useMemo, useRef, useState } from "react";
import { Check, Handshake, Users, Flag, Layers, Plus, Trash2 } from "lucide-react";
import { SCORE_MAX, type ScoringConfig } from "../lib/types";
import { clamp, scoreModeMeta, openingScore, resolveScore } from "../lib/scoring";

interface Props {
  teamAName: string;
  teamBName: string;
  sizeA: number;
  sizeB: number;
  scoring: ScoringConfig;
  mode: string;
  onSubmit: (a: number, b: number, resultType: string, sets?: [number, number][]) => void;
}

const STEPS = [-10, -1, 1, 10] as const;

export default function ScoreEditor({ teamAName, teamBName, sizeA, sizeB, scoring, mode, onSubmit }: Props) {
  const [isForfeit, setIsForfeit] = useState(false);
  const [forfeitWinner, setForfeitWinner] = useState<"a" | "b">("a");
  const [a, setA] = useState(() => openingScore(scoring)[0]);
  const [b, setB] = useState(() => openingScore(scoring)[1]);
  const [sets, setSets] = useState<[number, number][]>([]);
  const [showSets, setShowSets] = useState(false);
  const firstInput = useRef<HTMLInputElement>(null);
  const submitRef = useRef<() => void>(() => {});
  const meta = scoreModeMeta(scoring.mode);
  const split = scoring.mode === "split";
  const perPlayer = scoring.unit === "player";

  useEffect(() => {
    const [x, y] = openingScore(scoring);
    setA(x);
    setB(y);
    setIsForfeit(false);
    setForfeitWinner("a");
    setSets([]);
    setShowSets(false);
    firstInput.current?.focus();
    firstInput.current?.select();
  }, [scoring.mode, scoring.target, scoring.unit, teamAName, teamBName]);

  const setSide = (side: "a" | "b", value: number) => {
    const v = clamp(value, 0, SCORE_MAX);
    if (split) {
      const capped = clamp(v, 0, scoring.target);
      if (side === "a") {
        setA(capped);
        setB(scoring.target - capped);
      } else {
        setB(capped);
        setA(scoring.target - capped);
      }
      return;
    }
    if (side === "a") setA(v);
    else setB(v);
  };

  const resolved = useMemo(
    () =>
      resolveScore(
        scoring,
        isForfeit ? (forfeitWinner === "a" ? 3 : 0) : a,
        isForfeit ? (forfeitWinner === "a" ? 0 : 3) : b,
        sizeA,
        sizeB,
        mode
      ),
    [scoring, isForfeit, forfeitWinner, a, b, sizeA, sizeB, mode]
  );

  const handleSubmit = () => {
    if (resolved.error) return;
    const validSets = !isForfeit && showSets && sets.length > 0 ? sets : undefined;
    if (isForfeit) {
      onSubmit(forfeitWinner === "a" ? 3 : 0, forfeitWinner === "a" ? 0 : 3, "forfeit", undefined);
    } else {
      onSubmit(a, b, "manual", validSets);
    }
  };

  submitRef.current = handleSubmit;

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
        e.preventDefault();
        submitRef.current();
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const verdict = resolved.error
    ? resolved.error
    : isForfeit
    ? `Forfeit: Vence ${forfeitWinner === "a" ? teamAName : teamBName}`
    : resolved.winner === "draw"
    ? "Empate - os dois lados somam o valor de empate"
    : `Vence ${resolved.winner === "a" ? teamAName : teamBName}`;

  const addSet = () => setSets([...sets, [0, 0]]);
  const removeSet = (idx: number) => setSets(sets.filter((_, i) => i !== idx));
  const updateSet = (idx: number, side: "a" | "b", val: number) => {
    const newSets = [...sets];
    newSets[idx] = side === "a" ? [clamp(val, 0, 99), newSets[idx][1]] : [newSets[idx][0], clamp(val, 0, 99)];
    setSets(newSets);
  };

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-2 flex-wrap">
        <span className="chip" style={{ color: meta.hue }}>{meta.label}</span>
        <div className="flex items-center gap-3">
          {!isForfeit && (
            <label className="flex items-center gap-1.5 text-xs cursor-pointer select-none">
              <input
                type="checkbox"
                checked={showSets}
                onChange={(e) => setShowSets(e.target.checked)}
                className="accent-[var(--felt)]"
              />
              <span className="text-[var(--text-secondary)]">Registar Sets</span>
            </label>
          )}
          <label className="flex items-center gap-1.5 text-xs cursor-pointer select-none">
            <input
              type="checkbox"
              checked={isForfeit}
              onChange={(e) => setIsForfeit(e.target.checked)}
              className="accent-[var(--clay)]"
            />
            <Flag size={12} className="text-[var(--clay)]" />
            <span className="text-[var(--clay)]">Forfeit / W.O.</span>
          </label>
        </div>
      </div>

      {isForfeit ? (
        <div className="p-4 rounded-lg surface-subtle flex items-center justify-center gap-3 flex-wrap">
          <span className="text-sm font-bold text-[var(--text-secondary)]">Vencedor por forfeit:</span>
          <button
            type="button"
            onClick={() => setForfeitWinner("a")}
            className={`px-4 py-2 rounded-md font-bold transition ${
              forfeitWinner === "a" ? "bg-[var(--felt)] text-white" : "bg-[var(--bg-canvas)] text-[var(--text-secondary)]"
            }`}
          >
            {teamAName}
          </button>
          <button
            type="button"
            onClick={() => setForfeitWinner("b")}
            className={`px-4 py-2 rounded-md font-bold transition ${
              forfeitWinner === "b" ? "bg-[var(--felt)] text-white" : "bg-[var(--bg-canvas)] text-[var(--text-secondary)]"
            }`}
          >
            {teamBName}
          </button>
        </div>
      ) : (
        <div className="space-y-2">
          <ScoreRow
            ref={firstInput}
            label={teamAName}
            raw={a}
            total={resolved.a}
            members={sizeA}
            perPlayer={perPlayer}
            max={split ? scoring.target : SCORE_MAX}
            winner={resolved.winner === "a"}
            onChange={(v) => setSide("a", v)}
          />
          <ScoreRow
            label={teamBName}
            raw={b}
            total={resolved.b}
            members={sizeB}
            perPlayer={perPlayer}
            max={split ? scoring.target : SCORE_MAX}
            winner={resolved.winner === "b"}
            onChange={(v) => setSide("b", v)}
          />
        </div>
      )}

      {showSets && !isForfeit && (
        <div className="p-3 rounded-lg surface-subtle space-y-2">
          <div className="flex items-center justify-between">
            <span className="text-xs font-bold text-[var(--text-secondary)] flex items-center gap-1.5">
              <Layers size={12} /> Sets
            </span>
            <button type="button" onClick={addSet} className="btn h-7 px-2 text-[10px]">
              <Plus size={12} /> Adicionar Set
            </button>
          </div>
          {sets.map((set, idx) => (
            <div key={idx} className="flex items-center gap-2">
              <span className="text-xs font-mono text-[var(--text-muted)] w-12">Set {idx + 1}</span>
              <input
                type="number"
                min={0}
                max={99}
                value={set[0]}
                onChange={(e) => updateSet(idx, "a", Number(e.target.value))}
                className="flex-1 h-8 text-center font-mono font-bold rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)]"
              />
              <span className="text-[var(--text-muted)] font-bold">-</span>
              <input
                type="number"
                min={0}
                max={99}
                value={set[1]}
                onChange={(e) => updateSet(idx, "b", Number(e.target.value))}
                className="flex-1 h-8 text-center font-mono font-bold rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)]"
              />
              <button
                type="button"
                onClick={() => removeSet(idx)}
                aria-label={`Remover set ${idx + 1}`}
                className="w-8 h-8 rounded grid place-items-center hover:bg-[var(--bg-hover)] text-[var(--clay)]"
              >
                <Trash2 size={14} />
              </button>
            </div>
          ))}
        </div>
      )}

      {split && !isForfeit && (
        <div className="flex items-center gap-2">
          <div className="flex-1 h-1.5 rounded-full overflow-hidden bg-[var(--border-strong)]">
            <div
              className="h-full transition-all duration-200"
              style={{ width: `${scoring.target ? (resolved.a / scoring.target) * 100 : 0}%`, background: "var(--felt)" }}
            />
          </div>
          <span className="font-mono text-[10px] tabular-nums text-[var(--text-muted)] shrink-0">
            {resolved.a + resolved.b}/{scoring.target}
          </span>
        </div>
      )}

      <div className="flex items-center justify-between gap-3 pt-2 border-t border-[var(--border-subtle)]">
        <span
          className="text-xs font-semibold leading-snug flex items-center gap-1.5 min-w-0"
          style={{
            color: resolved.error
              ? "var(--brass)"
              : isForfeit || resolved.winner === "draw"
              ? "var(--azure)"
              : "var(--felt)",
          }}
        >
          {resolved.winner === "draw" && !resolved.error && !isForfeit && <Handshake size={13} className="shrink-0" />}
          <span className="truncate">{verdict}</span>
        </span>
        <button type="button" onClick={handleSubmit} disabled={!!resolved.error} className="btn btn-go shrink-0" title="Ctrl+Enter">
          <Check size={14} /> Confirmar
        </button>
      </div>
    </div>
  );
}

interface RowProps {
  label: string;
  raw: number;
  total: number;
  members: number;
  perPlayer: boolean;
  max: number;
  winner: boolean;
  onChange: (v: number) => void;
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
    <div
      className="rounded-lg border px-3 py-2.5 transition"
      style={{
        background: winner ? "color-mix(in oklab, var(--felt) 10%, var(--bg-surface))" : "var(--bg-surface)",
        borderColor: winner ? "color-mix(in oklab, var(--felt) 42%, transparent)" : "var(--border-subtle)",
      }}
    >
      <div className="flex items-center justify-between gap-2 mb-2">
        <span className="text-xs font-bold truncate" title={label}>{label}</span>
        {perPlayer ? (
          <span className="chip shrink-0" style={{ color: "var(--violet)" }}>
            <Users size={9} /> {raw} × {members} = {total}
          </span>
        ) : (
          <span className="font-mono text-lg font-black tabular-nums shrink-0" style={{ color: winner ? "var(--felt)" : "var(--text-muted)" }}>
            {total}
          </span>
        )}
      </div>
      <div className="flex items-center gap-1.5">
        <div className="flex gap-1 shrink-0">
          {STEPS.filter((s) => s < 0).map((s) => (
            <button
              key={s}
              type="button"
              onClick={() => onChange(raw + s)}
              disabled={raw <= 0}
              className="w-10 h-9 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-subtle)] hover:bg-[var(--bg-hover)] font-mono text-[11px] font-bold disabled:opacity-25 transition"
              aria-label={`${s} em ${label}`}
            >
              {s}
            </button>
          ))}
        </div>
        <input
          ref={ref}
          type="number"
          inputMode="numeric"
          min={0}
          max={max}
          value={raw}
          onChange={(e) => onChange(Number(e.target.value))}
          onKeyDown={onKey}
          onFocus={(e) => e.currentTarget.select()}
          className="flex-1 min-w-0 h-9 text-center text-base font-mono font-black rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none focus:border-[var(--felt)] tabular-nums"
          aria-label={`Marcador de ${label}`}
        />
        <div className="flex gap-1 shrink-0">
          {STEPS.filter((s) => s > 0).map((s) => (
            <button
              key={s}
              type="button"
              onClick={() => onChange(raw + s)}
              disabled={raw >= max}
              className="w-10 h-9 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-subtle)] hover:bg-[var(--bg-hover)] font-mono text-[11px] font-bold disabled:opacity-25 transition"
              aria-label={`+${s} em ${label}`}
            >
              +{s}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
};