import { useEffect, useMemo, useRef, useState } from "react";
import { Check, Handshake, Users, Flag, Layers, Plus, Trash2, Shield } from "lucide-react";
import { SCORE_MAX, type ScoringConfig } from "../lib/types";
import { clamp, scoreModeMeta, openingScore, resolveScore, resolveSets } from "../lib/scoring";

interface Props {
  teamAName: string;
  teamBName: string;
  sizeA: number;
  sizeB: number;
  scoring: ScoringConfig;
  mode: string;
  isAdmin?: boolean;
  allowForfeit?: boolean;
  matchKey?: string | number;
  submitLabel?: string;
  onSubmit: (
    a: number,
    b: number,
    resultType: string,
    sets?: [number, number][],
    winner?: "a" | "b"
  ) => void;
}

const STEPS = [-10, -1, 1, 10] as const;

export default function ScoreEditor({
  teamAName,
  teamBName,
  sizeA,
  sizeB,
  scoring,
  mode,
  isAdmin = true,
  allowForfeit = true,
  matchKey,
  submitLabel = "Confirmar",
  onSubmit,
}: Props) {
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
  const hasMinLead = scoring.mode === "race" && (scoring.min_lead ?? 1) >= 2;
  const uncappedDeuce = hasMinLead && !(scoring.point_cap && scoring.point_cap > 0);
  const scoreCeiling: number | undefined = split
    ? scoring.target
    : scoring.mode === "race" && hasMinLead
    ? scoring.point_cap && scoring.point_cap > 0
      ? scoring.point_cap
      : undefined
    : SCORE_MAX;

  const hasSets = !isForfeit && showSets && sets.length > 0;
  const forfeitWinScore = scoring.mode === "split" || scoring.mode === "race" ? scoring.target : 3;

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
  }, [scoring.mode, scoring.target, scoring.min_lead, scoring.point_cap, scoring.unit, teamAName, teamBName, matchKey]);

  const setSide = (side: "a" | "b", value: number) => {
    const clean = Number.isFinite(value) ? Math.max(0, Math.round(value)) : 0;
    const v = scoreCeiling !== undefined ? clamp(clean, 0, scoreCeiling) : clean;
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

  const setsSummary = useMemo(
    () => (hasSets ? resolveSets(sets, { scoring }) : null),
    [hasSets, sets, scoring]
  );

  const softDrawSetsSummary = useMemo(
    () => (hasSets ? resolveSets(sets, { scoring, softDraw: true }) : null),
    [hasSets, sets, scoring]
  );

  const resolved = useMemo(() => {
    if (isForfeit) {
      return {
        a: forfeitWinner === "a" ? forfeitWinScore : 0,
        b: forfeitWinner === "a" ? 0 : forfeitWinScore,
        error: null,
        winner: forfeitWinner,
      };
    }
    if (hasSets && setsSummary) {
      return {
        a: setsSummary.setsA,
        b: setsSummary.setsB,
        error: setsSummary.error,
        winner: setsSummary.winner,
      };
    }
    return resolveScore(scoring, a, b, sizeA, sizeB, mode);
  }, [hasSets, setsSummary, scoring, isForfeit, forfeitWinner, forfeitWinScore, a, b, sizeA, sizeB, mode]);

  const canShowSoftDraw = isAdmin && mode !== "knockout" && !isForfeit && Boolean(scoring.allow_soft_draw);
  const canSubmitSoftDraw = useMemo(() => {
    if (!canShowSoftDraw) return false;
    if (hasSets) {
      return Boolean(softDrawSetsSummary && !softDrawSetsSummary.error);
    }
    return resolveScore(scoring, a, b, sizeA, sizeB, mode, { softDraw: true }).error === null;
  }, [canShowSoftDraw, hasSets, softDrawSetsSummary, scoring, a, b, sizeA, sizeB, mode]);

  const handleSubmit = () => {
    if (resolved.error) return;
    if (isForfeit) {
      onSubmit(
        forfeitWinner === "a" ? forfeitWinScore : 0,
        forfeitWinner === "a" ? 0 : forfeitWinScore,
        "forfeit",
        undefined,
        forfeitWinner
      );
    } else if (hasSets && setsSummary) {
      onSubmit(setsSummary.setsA, setsSummary.setsB, "manual", sets);
    } else {
      onSubmit(a, b, "manual", undefined);
    }
  };

  const handleSoftDraw = () => {
    if (!canSubmitSoftDraw) return;
    if (hasSets && softDrawSetsSummary) {
      onSubmit(softDrawSetsSummary.setsA, softDrawSetsSummary.setsB, "soft_draw", sets);
    } else {
      onSubmit(a, b, "soft_draw", undefined);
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
    ? `Forfeit: Vence ${forfeitWinner === "a" ? teamAName : teamBName} (${
        forfeitWinner === "a" ? `${forfeitWinScore}:${0}` : `${0}:${forfeitWinScore}`
      })`
    : resolved.winner === "draw"
    ? "Empate - os dois lados somam o valor de empate"
    : `Vence ${resolved.winner === "a" ? teamAName : teamBName}`;

  const addSet = () => {
    if (split) {
      setSets([...sets, openingScore(scoring)]);
    } else {
      setSets([...sets, [0, 0]]);
    }
  };
  const removeSet = (idx: number) => setSets(sets.filter((_, i) => i !== idx));
  const updateSet = (idx: number, side: "a" | "b", val: number) => {
    const clean = Number.isFinite(val) ? Math.max(0, Math.round(val)) : 0;
    const newSets = [...sets];
    if (split) {
      const capped = clamp(clean, 0, scoring.target);
      newSets[idx] = side === "a" ? [capped, scoring.target - capped] : [scoring.target - capped, capped];
    } else {
      const capped = scoreCeiling !== undefined ? clamp(clean, 0, scoreCeiling) : clean;
      newSets[idx] = side === "a" ? [capped, newSets[idx][1]] : [newSets[idx][0], capped];
    }
    setSets(newSets);
  };

  const sideAOutcome =
    setsSummary?.setsA === setsSummary?.setsB
      ? "Empate"
      : (setsSummary?.setsA ?? 0) > (setsSummary?.setsB ?? 0)
      ? "Vitória"
      : "Derrota";
  const sideBOutcome =
    setsSummary?.setsA === setsSummary?.setsB
      ? "Empate"
      : (setsSummary?.setsB ?? 0) > (setsSummary?.setsA ?? 0)
      ? "Vitória"
      : "Derrota";
  const pointsDiff = (setsSummary?.pointsA ?? 0) - (setsSummary?.pointsB ?? 0);

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-2 flex-wrap">
        <div className="flex items-center gap-1.5 flex-wrap">
          <span className="chip" style={{ color: meta.hue }}>{meta.label}</span>
          {hasMinLead && (
            <span className="chip" style={{ color: "var(--azure)" }}>
              Dif. ≥ {scoring.min_lead}
              {scoring.point_cap ? ` · Teto ${scoring.point_cap}` : ""}
            </span>
          )}
        </div>
        <div className="flex items-center gap-3">
          {!isForfeit && (
            <label className="flex items-center gap-1.5 text-xs cursor-pointer select-none">
              <input
                type="checkbox"
                checked={showSets}
                onChange={(e) => {
                  const next = e.target.checked;
                  setShowSets(next);
                  if (next && sets.length === 0) {
                    setSets([split ? openingScore(scoring) : [0, 0]]);
                  }
                }}
                className="accent-[var(--felt)]"
              />
              <span className="text-[var(--text-secondary)]">Registar Sets</span>
            </label>
          )}
          {allowForfeit && (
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
          )}
        </div>
      </div>

      {isForfeit ? (
        <div className="p-4 rounded-lg surface-subtle flex items-center justify-center gap-3 flex-wrap">
          <span className="text-sm font-bold text-[var(--text-secondary)]">
            Vencedor por forfeit ({forfeitWinScore}:0):
          </span>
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
      ) : hasSets && setsSummary ? (
        <div className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3">
          <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-3">
            <div className="min-w-0">
              <div className="text-xs font-bold truncate" title={teamAName}>
                {teamAName}
              </div>
              <span
                className="inline-block mt-1 px-2 py-0.5 rounded text-[10px] font-mono font-bold uppercase tracking-wider"
                style={{
                  background:
                    sideAOutcome === "Vitória"
                      ? "color-mix(in oklab, var(--felt) 16%, transparent)"
                      : sideAOutcome === "Empate"
                      ? "color-mix(in oklab, var(--azure) 16%, transparent)"
                      : "color-mix(in oklab, var(--clay) 16%, transparent)",
                  color:
                    sideAOutcome === "Vitória"
                      ? "var(--felt)"
                      : sideAOutcome === "Empate"
                      ? "var(--azure)"
                      : "var(--clay)",
                }}
              >
                {sideAOutcome}
              </span>
            </div>

            <div className="text-center px-3 py-1.5 rounded-md surface-subtle border border-[var(--border-subtle)]">
              <div className="text-[9px] font-mono uppercase tracking-widest text-[var(--text-muted)]">Sets</div>
              <div className="font-mono text-xl font-black tabular-nums">
                <span style={{ color: setsSummary.setsA > setsSummary.setsB ? "var(--felt)" : undefined }}>
                  {setsSummary.setsA}
                </span>
                <span className="mx-1.5 text-[var(--text-muted)]">:</span>
                <span style={{ color: setsSummary.setsB > setsSummary.setsA ? "var(--felt)" : undefined }}>
                  {setsSummary.setsB}
                </span>
              </div>
            </div>

            <div className="min-w-0 text-right">
              <div className="text-xs font-bold truncate" title={teamBName}>
                {teamBName}
              </div>
              <span
                className="inline-block mt-1 px-2 py-0.5 rounded text-[10px] font-mono font-bold uppercase tracking-wider"
                style={{
                  background:
                    sideBOutcome === "Vitória"
                      ? "color-mix(in oklab, var(--felt) 16%, transparent)"
                      : sideBOutcome === "Empate"
                      ? "color-mix(in oklab, var(--azure) 16%, transparent)"
                      : "color-mix(in oklab, var(--clay) 16%, transparent)",
                  color:
                    sideBOutcome === "Vitória"
                      ? "var(--felt)"
                      : sideBOutcome === "Empate"
                      ? "var(--azure)"
                      : "var(--clay)",
                }}
              >
                {sideBOutcome}
              </span>
            </div>
          </div>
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
            max={scoreCeiling}
            winner={resolved.winner === "a"}
            onChange={(v) => setSide("a", v)}
          />
          <ScoreRow
            label={teamBName}
            raw={b}
            total={resolved.b}
            members={sizeB}
            perPlayer={perPlayer}
            max={scoreCeiling}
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
              {uncappedDeuce && (
                <span className="text-[10px] font-mono font-normal text-[var(--text-muted)]">(prolongamento livre)</span>
              )}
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
                max={scoreCeiling}
                value={set[0]}
                onChange={(e) => updateSet(idx, "a", Number(e.target.value))}
                className="flex-1 h-8 text-center font-mono font-bold rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)] tabular-nums"
              />
              <span className="text-[var(--text-muted)] font-bold">-</span>
              <input
                type="number"
                min={0}
                max={scoreCeiling}
                value={set[1]}
                onChange={(e) => updateSet(idx, "b", Number(e.target.value))}
                className="flex-1 h-8 text-center font-mono font-bold rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)] tabular-nums"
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

          {hasSets && setsSummary && (
            <div className="pt-2 mt-2 border-t border-[var(--border-subtle)] flex items-center justify-between text-[11px] font-mono text-[var(--text-secondary)] tabular-nums">
              <span>
                Pontos acumulados:{" "}
                <strong className="text-[var(--text-primary)]">
                  {setsSummary.pointsA} : {setsSummary.pointsB}
                </strong>
              </span>
              <span>
                Diferencial:{" "}
                <strong
                  style={{
                    color:
                      pointsDiff > 0 ? "var(--felt)" : pointsDiff < 0 ? "var(--clay)" : "var(--text-primary)",
                  }}
                >
                  {pointsDiff > 0 ? `+${pointsDiff}` : pointsDiff}
                </strong>
              </span>
            </div>
          )}
        </div>
      )}

      {split && !isForfeit && !hasSets && (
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

      <div className="flex items-center justify-between gap-2 pt-2 border-t border-[var(--border-subtle)] flex-wrap">
        <span
          className="text-xs font-semibold leading-snug flex items-center gap-1.5 min-w-0 flex-1"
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
        <div className="flex items-center gap-2 shrink-0">
          {canShowSoftDraw && (
            <button
              type="button"
              onClick={handleSoftDraw}
              disabled={!canSubmitSoftDraw}
              className="btn h-9 px-3 text-xs"
              style={{
                borderColor: canSubmitSoftDraw ? "var(--azure)" : undefined,
                color: canSubmitSoftDraw ? "var(--azure)" : undefined,
              }}
              title={
                canSubmitSoftDraw
                  ? "Fechar partida empatada como Soft Draw administrativo"
                  : "Iguala as pontuações (ou os sets) para ativar o Soft Draw"
              }
            >
              <Shield size={13} /> Soft Draw (Admin)
            </button>
          )}
          <button type="button" onClick={handleSubmit} disabled={!!resolved.error} className="btn btn-go shrink-0" title="Ctrl+Enter">
            <Check size={14} /> {submitLabel}
          </button>
        </div>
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
  max?: number;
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
              disabled={max !== undefined && raw >= max}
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
