import { useMemo } from "react";
import { Minus, Plus, Target, Users, Shield, Trophy, Handshake, AlertTriangle, Info } from "lucide-react";
import { POINTS_MAX, SCORE_MAX, type ScoringConfig } from "../lib/types";
import {
  clamp, isClosedMode, SCORE_MODES, scoreModeMeta, normalizeScoring, openingScore,
  resolveScore, scoringError, scoringSentence, UNITS, VICTORIES,
} from "../lib/scoring";

interface Props {
  value: ScoringConfig;
  onChange: (next: ScoringConfig) => void;
  mode: string;
  teamSize: number;
  disabled?: boolean;
}

export default function ScoringPanel({ value, onChange, mode, teamSize, disabled }: Props) {
  const set = (patch: Partial<ScoringConfig>) => onChange(normalizeScoring({ ...value, ...patch }, mode));
  const sm = scoreModeMeta(value.mode);
  const closed = isClosedMode(mode);
  const error = scoringError(value, mode);
  const sentence = scoringSentence(value, mode, teamSize);
  const preview = useMemo(() => {
    const [x, y] = openingScore(value);
    return resolveScore(value, x, y, teamSize, teamSize, mode);
  }, [value, teamSize, mode]);

  return (
    <div className="space-y-5">
      <div className="rounded-lg p-3" style={{ background: "color-mix(in oklab, var(--azure) 8%, transparent)", border: "1px solid color-mix(in oklab, var(--azure) 24%, transparent)" }}>
        <div className="flex items-center gap-1.5 text-[10px] font-mono uppercase tracking-[0.2em] font-bold mb-1.5" style={{ color: "var(--azure)" }}>
          <Info size={11} /> O que fica em vigor
        </div>
        <ul className="space-y-1">
          {sentence.map((l) => (
            <li key={l} className="flex gap-2 text-[11px] leading-snug text-[var(--text-secondary)]">
              <span className="shrink-0 mt-[5px] w-1 h-1 rounded-full" style={{ background: "var(--azure)" }} />
              <span>{l}</span>
            </li>
          ))}
        </ul>
      </div>

      <div>
        <Label icon={<Users size={12} />} text="O que se conta" />
        <div className="seg">
          {UNITS.map((u) => (
            <button key={u.id} type="button" className="seg-item" data-on={value.unit === u.id}
              disabled={disabled || value.mode === "split"} onClick={() => set({ unit: u.id })} title={u.hint}>
              {u.id === "team" ? <Shield size={12} /> : <Users size={12} />}{u.label}
            </button>
          ))}
        </div>
        <Hint>
          {value.mode === "split"
            ? "Total fixo divide um bolo entre as duas equipas - conta-se sempre por equipa."
            : UNITS.find((u) => u.id === value.unit)?.hint}
          {value.unit === "player" && value.mode !== "split" && (
            <> Com {teamSize} pessoa(s), cada ponto lançado vale <b>{teamSize}</b> para a equipa.</>
          )}
        </Hint>
      </div>

      <div>
        <Label icon={<Target size={12} />} text="Como fecha um jogo" />
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
          {SCORE_MODES.map((m) => {
            const on = value.mode === m.id;
            return (
              <button key={m.id} type="button" disabled={disabled}
                onClick={() => set({ mode: m.id, target: m.id === "split" ? 120 : m.id === "race" ? 11 : value.target })}
                className="text-left rounded-lg p-2.5 border transition disabled:opacity-40"
                style={{
                  background: on ? `color-mix(in oklab, ${m.hue} 12%, var(--bg-surface))` : "var(--bg-surface)",
                  borderColor: on ? m.hue : "var(--border-subtle)",
                  boxShadow: on ? `0 0 0 1px ${m.hue}` : "none",
                }}>
                <div className="text-xs font-bold mb-0.5" style={{ color: on ? m.hue : "var(--text-primary)" }}>{m.label}</div>
                <div className="text-[10px] text-[var(--text-secondary)] leading-snug">{m.hint}</div>
              </button>
            );
          })}
        </div>
        {value.mode !== "free" && (
          <div className="mt-3">
            <Label
              text={value.mode === "race" ? "Primeiro lado a chegar a" : "Total a dividir pelos dois lados"}
              trailing={<span className="font-mono text-sm font-black" style={{ color: sm.hue }}>{value.target}</span>}
            />
            <NumberStepper value={value.target} min={1} max={SCORE_MAX} steps={[10, 1]} disabled={disabled}
              onChange={(v) => set({ target: v })}
              presets={value.mode === "split" ? [40, 60, 120, 200] : [5, 11, 15, 21, 30]} />
            <Hint>
              {value.mode === "race"
                ? `O backend recusa qualquer resultado em que nenhum lado chegue a ${value.target}, ou em que os dois cheguem.`
                : `O backend recusa qualquer resultado cuja soma não seja exatamente ${value.target}.`}
            </Hint>
          </div>
        )}
      </div>

      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="text-xs font-bold flex items-center gap-1.5"><Handshake size={12} /> Permitir empates</div>
          <Hint>
            {mode === "knockout"
              ? "Eliminatória nunca admite empates - alguém tem de passar."
              : value.allow_draws
              ? `Um empate vale ${value.draw_points} ponto(s) para cada lado.`
              : "O jogo tem de ter um vencedor."}
          </Hint>
        </div>
        <button type="button" className="switch" data-on={value.allow_draws && mode !== "knockout"}
          disabled={disabled || mode === "knockout"} onClick={() => set({ allow_draws: !value.allow_draws })}
          aria-pressed={value.allow_draws} aria-label="Permitir empates" />
      </div>

      <div>
        <Label icon={<Trophy size={12} />} text="Quanto vale cada resultado" />
        <div className="grid grid-cols-3 gap-2">
          {([["win_points", "Vitória", "var(--felt)"], ["draw_points", "Empate", "var(--azure)"], ["loss_points", "Derrota", "var(--clay)"]] as const)
            .map(([key, label, hue]) => (
              <div key={key} className="rounded-lg surface-subtle p-2">
                <div className="text-[10px] font-mono uppercase tracking-wider mb-1.5" style={{ color: hue }}>{label}</div>
                <div className="flex items-center gap-1">
                  <button type="button" disabled={disabled || value[key] <= 0}
                    onClick={() => set({ [key]: clamp(value[key] - 1, 0, POINTS_MAX) } as Partial<ScoringConfig>)}
                    className="w-7 h-7 rounded border border-[var(--border-subtle)] grid place-items-center disabled:opacity-25 hover:bg-[var(--bg-hover)]"
                    aria-label={`Menos um ponto por ${label.toLowerCase()}`}><Minus size={11} /></button>
                  <input type="number" min={0} max={POINTS_MAX} value={value[key]} disabled={disabled}
                    onChange={(e) => set({ [key]: clamp(Number(e.target.value), 0, POINTS_MAX) } as Partial<ScoringConfig>)}
                    className="flex-1 min-w-0 h-7 text-center font-mono text-sm font-black rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none tabular-nums"
                    aria-label={`Pontos por ${label.toLowerCase()}`} />
                  <button type="button" disabled={disabled || value[key] >= POINTS_MAX}
                    onClick={() => set({ [key]: clamp(value[key] + 1, 0, POINTS_MAX) } as Partial<ScoringConfig>)}
                    className="w-7 h-7 rounded border border-[var(--border-subtle)] grid place-items-center disabled:opacity-25 hover:bg-[var(--bg-hover)]"
                    aria-label={`Mais um ponto por ${label.toLowerCase()}`}><Plus size={11} /></button>
                </div>
              </div>
            ))}
        </div>
        <Hint>
          Uma equipa com 3 vitórias e 1 empate soma <b>{3 * value.win_points + value.draw_points}</b> pontos.
          {" "}Regra: vitória ≥ empate ≥ derrota, e ganhar tem de valer mais do que perder.
        </Hint>
      </div>

      {!closed ? (
        <div>
          <Label icon={<Trophy size={12} />} text="Como fecha o torneio" />
          <div className="seg">
            {VICTORIES.map((v) => (
              <button key={v.id} type="button" className="seg-item" data-on={value.victory === v.id}
                disabled={disabled} onClick={() => set({ victory: v.id })} title={v.hint}>{v.label}</button>
            ))}
          </div>
          <div className="mt-2.5">
            <NumberStepper value={value.target_wins} min={1} max={SCORE_MAX} steps={[5, 1]} disabled={disabled}
              onChange={(v) => set({ target_wins: v })} presets={[3, 5, 7, 10, 15]} />
          </div>
          <Hint>{VICTORIES.find((v) => v.id === value.victory)?.hint}</Hint>
        </div>
      ) : (
        <div className="rounded-lg p-3 text-[11px] leading-snug"
          style={{ background: "color-mix(in oklab, var(--wine) 8%, transparent)", border: "1px solid color-mix(in oklab, var(--wine) 24%, transparent)", color: "var(--text-secondary)" }}>
          <b style={{ color: "var(--wine)" }}>Sem alvo de vitórias neste formato.</b>{" "}
          {mode === "knockout"
            ? "O quadro manda: ganha quem vencer a final. A tabela de pontos só serve para ordenar o percurso."
            : "O calendário manda: fecha na última jornada. Ganha quem somar mais pontos na tabela acima."}
        </div>
      )}

      <div className="rounded-lg surface-subtle p-3">
        <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] mb-2">Exemplo de lançamento</div>
        <div className="flex items-center justify-center gap-3 font-mono">
          <span className="text-2xl font-black tabular-nums" style={{ color: preview.winner === "a" ? "var(--felt)" : "var(--text-secondary)" }}>{preview.a}</span>
          <span className="text-[var(--text-muted)]">:</span>
          <span className="text-2xl font-black tabular-nums" style={{ color: preview.winner === "b" ? "var(--felt)" : "var(--text-secondary)" }}>{preview.b}</span>
        </div>
        <div className="text-[10px] text-center text-[var(--text-muted)] mt-1.5">
          {value.unit === "player"
            ? `${openingScore(value)[0]} × ${teamSize} pessoa(s) de cada lado`
            : "valores totais da equipa"}
        </div>
      </div>

      {error && (
        <div className="rounded-lg px-3 py-2 flex items-start gap-2 text-[11px] leading-snug"
          style={{ background: "color-mix(in oklab, var(--clay) 10%, transparent)", border: "1px solid color-mix(in oklab, var(--clay) 30%, transparent)", color: "var(--text-secondary)" }}>
          <AlertTriangle size={12} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
          <span>{error}</span>
        </div>
      )}
    </div>
  );
}

function Label({ icon, text, trailing }: { icon?: React.ReactNode; text: string; trailing?: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-2 mb-2">
      <span className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] flex items-center gap-1.5">{icon}{text}</span>
      {trailing}
    </div>
  );
}

const Hint = ({ children }: { children: React.ReactNode }) => (
  <p className="text-[11px] text-[var(--text-muted)] mt-1.5 leading-snug">{children}</p>
);

function NumberStepper({ value, min, max, steps, presets, disabled, onChange }: {
  value: number; min: number; max: number; steps: [number, number];
  presets: number[]; disabled?: boolean; onChange: (v: number) => void;
}) {
  const [big, small] = steps;
  const btn = "rounded-md border border-[var(--border-subtle)] bg-[var(--bg-subtle)] hover:bg-[var(--bg-hover)] font-mono text-[11px] font-bold disabled:opacity-25";
  return (
    <div>
      <div className="flex items-center gap-1.5">
        <button type="button" disabled={disabled || value <= min} onClick={() => onChange(clamp(value - big, min, max))}
          className={`w-11 h-9 ${btn}`} aria-label={`Menos ${big}`}>−{big}</button>
        <button type="button" disabled={disabled || value <= min} onClick={() => onChange(clamp(value - small, min, max))}
          className={`w-9 h-9 ${btn}`} aria-label={`Menos ${small}`}>−{small}</button>
        <input type="number" min={min} max={max} value={value} disabled={disabled}
          onChange={(e) => onChange(clamp(Number(e.target.value), min, max))}
          className="flex-1 min-w-0 h-9 text-center font-mono text-base font-black rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none focus:border-[var(--felt)] tabular-nums" />
        <button type="button" disabled={disabled || value >= max} onClick={() => onChange(clamp(value + small, min, max))}
          className={`w-9 h-9 ${btn}`} aria-label={`Mais ${small}`}>+{small}</button>
        <button type="button" disabled={disabled || value >= max} onClick={() => onChange(clamp(value + big, min, max))}
          className={`w-11 h-9 ${btn}`} aria-label={`Mais ${big}`}>+{big}</button>
      </div>
      <div className="flex gap-1 mt-2 flex-wrap">
        {presets.map((n) => (
          <button key={n} type="button" disabled={disabled} onClick={() => onChange(n)}
            className="h-6 px-2 rounded font-mono text-[10px] font-bold border transition disabled:opacity-30"
            style={{
              background: value === n ? "var(--text-primary)" : "var(--bg-subtle)",
              color: value === n ? "var(--bg-surface)" : "var(--text-secondary)",
              borderColor: "var(--border-subtle)",
            }}>{n}</button>
        ))}
      </div>
    </div>
  );
}