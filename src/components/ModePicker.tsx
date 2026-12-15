import { useState } from "react";
import { Users, Shuffle, Lock, Repeat, Table2 } from "lucide-react";
import { MODES, sizeBounds } from "../lib/domain";
import { PLAYBOOK } from "../lib/playbook";
import type { GameMode, ScoringConfig } from "../lib/types";
import ModePlaybook from "./ModePlaybook";
import ModeCompare from "./ModeCompare";

interface Props {
  value: GameMode;
  onChange: (m: GameMode) => void;
  teamSize: number;
  participants?: number;
  scoring?: ScoringConfig;
  disabled?: boolean;
}

export default function ModePicker({ value, onChange, teamSize, participants = 8, scoring, disabled }: Props) {
  const [compare, setCompare] = useState(false);

  return (
    <div className="space-y-3">
      <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-3 gap-2.5">
        {MODES.map((m) => {
          const on = m.id === value;
          const b = sizeBounds(m.id);
          const fits = teamSize >= b.min && teamSize <= b.max;
          const pb = PLAYBOOK[m.id];
          return (
            <button
              key={m.id}
              type="button"
              disabled={disabled}
              onClick={() => onChange(m.id)}
              aria-pressed={on}
              className="text-left rounded-xl p-3.5 relative overflow-hidden transition group disabled:opacity-50"
              style={{
                background: on ? `color-mix(in oklab, ${m.hue} 12%, var(--bg-surface))` : "var(--bg-surface)",
                border: `1px solid ${on ? m.hue : "var(--border-subtle)"}`,
                boxShadow: on ? `0 0 0 1px ${m.hue}, var(--lift)` : "var(--lift)",
              }}
            >
              <div className="absolute inset-x-0 top-0 h-[3px]" style={{ background: on ? m.hue : "transparent" }} />
              <div className="flex items-start justify-between gap-2 mb-2">
                <span
                  className="w-9 h-9 rounded-lg grid place-items-center text-lg shrink-0"
                  style={{
                    background: `color-mix(in oklab, ${m.hue} 16%, transparent)`,
                    border: `1px solid color-mix(in oklab, ${m.hue} 32%, transparent)`,
                  }}
                >
                  {m.glyph}
                </span>
                <span className="chip" style={{ color: on ? m.hue : "var(--text-muted)" }}>
                  {m.registration === "individual" ? <Shuffle size={9} /> : <Users size={9} />}
                  {m.registration === "individual" ? "pessoas" : "equipas"}
                </span>
              </div>

              <div className="text-sm font-bold tracking-tight mb-1" style={{ color: on ? m.hue : "var(--text-primary)" }}>
                {m.label}
              </div>

              <dl className="space-y-1 mb-2">
                {pb.pillars.slice(1).map((p) => (
                  <div key={p.label} className="flex gap-1.5 text-[10px] leading-snug">
                    <dt className="font-mono uppercase tracking-wider text-[var(--text-muted)] shrink-0 w-[52px]">{p.label}</dt>
                    <dd className="font-semibold flex-1" style={{ color: on ? "var(--text-primary)" : "var(--text-secondary)" }}>
                      {p.value}
                    </dd>
                  </div>
                ))}
              </dl>

              <div className="flex items-center gap-1.5 flex-wrap text-[9px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
                <span className="inline-flex items-center gap-0.5"><Users size={8} />{b.min}-{b.max}</span>
                <span className="opacity-40">·</span>
                <span className="inline-flex items-center gap-0.5">
                  {m.closed ? <Lock size={8} /> : <Repeat size={8} />}
                  {m.closed ? "fechado" : "rondas manuais"}
                </span>
                {!fits && <span style={{ color: "var(--brass)" }}>ajusta tamanho</span>}
              </div>
            </button>
          );
        })}

        <button
          type="button"
          onClick={() => setCompare((v) => !v)}
          aria-pressed={compare}
          className="rounded-xl p-3.5 border border-dashed text-left transition hover:bg-[var(--bg-subtle)] flex flex-col justify-center gap-1.5"
          style={{
            borderColor: compare ? "var(--azure)" : "var(--border-strong)",
            background: compare ? "color-mix(in oklab, var(--azure) 8%, transparent)" : "transparent",
          }}
        >
          <Table2 size={18} style={{ color: "var(--azure)" }} />
          <span className="text-sm font-bold" style={{ color: "var(--azure)" }}>
            {compare ? "Fechar comparação" : "Comparar os 5"}
          </span>
          <span className="text-[11px] text-[var(--text-secondary)] leading-snug">
            Tabela com inscrição, rondas, isenções, empates, fecho e o que podes mudar a meio.
          </span>
        </button>
      </div>

      {compare && (
        <div className="animate-rise">
          <ModeCompare value={value} onPick={disabled ? undefined : onChange} />
        </div>
      )}

      {scoring && (
        <ModePlaybook mode={value} teamSize={teamSize} participants={participants} scoring={scoring} />
      )}
    </div>
  );
}
