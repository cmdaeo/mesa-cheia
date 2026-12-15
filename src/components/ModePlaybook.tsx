import { useState } from "react";
import { ChevronDown, Check, AlertTriangle, User, Cog, Table2 } from "lucide-react";
import type { ScoringConfig } from "../lib/types";
import { modeMeta } from "../lib/domain";
import { PLAYBOOK, TONE, workedExample, type Tone } from "../lib/playbook";

const ACTOR: Record<string, { label: string; icon: React.ReactNode; tone: Tone }> = {
  organizador: { label: "Tu", icon: <User size={10} />, tone: "wine" },
  sistema: { label: "Sistema", icon: <Cog size={10} />, tone: "azure" },
  mesa: { label: "Mesa", icon: <Table2 size={10} />, tone: "felt" },
};

interface Props {
  mode: string;
  teamSize: number;
  participants: number;
  scoring: ScoringConfig;
  compact?: boolean;
}

export default function ModePlaybook({ mode, teamSize, participants, scoring, compact }: Props) {
  const pb = PLAYBOOK[mode as keyof typeof PLAYBOOK];
  const meta = modeMeta(mode);
  const [open, setOpen] = useState(!compact);
  if (!pb) return null;
  const ex = workedExample(mode, participants, teamSize, scoring);

  return (
    <div className="surface-card rounded-xl overflow-hidden">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="w-full px-4 py-3 flex items-start gap-3 text-left border-b border-[var(--border-subtle)] hover:bg-[var(--bg-subtle)] transition"
        style={{ background: `color-mix(in oklab, ${meta.hue} 9%, var(--bg-subtle))` }}
        aria-expanded={open}
      >
        <span
          className="w-8 h-8 rounded-lg grid place-items-center text-base shrink-0"
          style={{
            background: `color-mix(in oklab, ${meta.hue} 18%, transparent)`,
            border: `1px solid color-mix(in oklab, ${meta.hue} 34%, transparent)`,
          }}
        >
          {meta.glyph}
        </span>
        <span className="flex-1 min-w-0">
          <span className="block text-[10px] font-mono uppercase tracking-[0.2em] font-bold mb-0.5" style={{ color: meta.hue }}>
            Como funciona · {meta.label}
          </span>
          <span className="block text-xs text-[var(--text-secondary)] leading-snug">{pb.headline}</span>
        </span>
        <ChevronDown size={15} className={`shrink-0 mt-1 text-[var(--text-muted)] transition-transform ${open ? "rotate-180" : ""}`} />
      </button>

      <div className="p-4 grid grid-cols-1 sm:grid-cols-3 gap-2.5">
        {pb.pillars.map((p) => (
          <div
            key={p.label}
            className="rounded-lg p-3"
            style={{
              background: `color-mix(in oklab, ${TONE[p.tone]} 8%, transparent)`,
              border: `1px solid color-mix(in oklab, ${TONE[p.tone]} 24%, transparent)`,
            }}
          >
            <div className="flex items-center gap-1.5 text-[9px] font-mono uppercase tracking-wider mb-1" style={{ color: TONE[p.tone] }}>
              <span>{p.icon}</span>{p.label}
            </div>
            <div className="text-sm font-bold leading-tight mb-1">{p.value}</div>
            <div className="text-[11px] text-[var(--text-secondary)] leading-snug">{p.detail}</div>
          </div>
        ))}
      </div>

      {open && (
        <div className="px-4 pb-4 space-y-4 animate-rise">
          <div>
            <SubTitle>Passo a passo, do criar ao campeão</SubTitle>
            <ol className="pb-rail">
              {pb.flow.map((s, i) => {
                const a = ACTOR[s.actor];
                return (
                  <li key={s.title} className="pb-step">
                    <span
                      className="pb-dot"
                      style={{
                        background: TONE[a.tone],
                        boxShadow: `0 0 0 4px color-mix(in oklab, ${TONE[a.tone]} 16%, transparent)`,
                      }}
                    >
                      {i + 1}
                    </span>
                    <div className="min-w-0 flex-1 pb-3">
                      <div className="flex items-center gap-2 flex-wrap mb-0.5">
                        <span className="text-xs font-bold">{s.title}</span>
                        <span className="chip" style={{ color: TONE[a.tone] }}>{a.icon}{a.label}</span>
                      </div>
                      <p className="text-[11px] text-[var(--text-secondary)] leading-relaxed">{s.detail}</p>
                    </div>
                  </li>
                );
              })}
            </ol>
          </div>

          <div>
            <SubTitle>Regras que o backend faz cumprir</SubTitle>
            <div className="rounded-lg overflow-hidden border border-[var(--border-subtle)] divide-y divide-[var(--border-subtle)]">
              {pb.rules.map((r) => (
                <div key={r.label} className="flex items-start gap-3 px-3 py-2 text-[11px] bg-[var(--bg-surface)]">
                  <span className="text-[var(--text-muted)] shrink-0 w-[42%]">{r.label}</span>
                  <span className="font-semibold flex-1" style={{ color: TONE[r.tone] }}>{r.value}</span>
                </div>
              ))}
            </div>
          </div>

          <div
            className="rounded-lg p-3"
            style={{
              background: "color-mix(in oklab, var(--brass) 8%, transparent)",
              border: "1px solid color-mix(in oklab, var(--brass) 26%, transparent)",
            }}
          >
            <SubTitle>Com os números que tens agora</SubTitle>
            <ul className="space-y-1.5">
              {ex.lines.map((l) => (
                <li key={l} className="flex gap-2 text-[11px] leading-snug text-[var(--text-secondary)]">
                  <span className="shrink-0 mt-[3px] w-1 h-1 rounded-full" style={{ background: "var(--brass)" }} />
                  <span>{l}</span>
                </li>
              ))}
            </ul>
            {ex.warning && (
              <p
                className="mt-2.5 flex items-start gap-2 text-[11px] leading-snug rounded-md px-2.5 py-1.5"
                style={{ background: "color-mix(in oklab, var(--clay) 12%, transparent)", color: "var(--text-secondary)" }}
              >
                <AlertTriangle size={12} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
                <span>{ex.warning}</span>
              </p>
            )}
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <div className="rounded-lg surface-subtle p-3">
              <div className="text-[10px] font-mono uppercase tracking-wider font-bold mb-1.5" style={{ color: "var(--felt)" }}>Bom para</div>
              <ul className="space-y-1">
                {pb.bestFor.map((b) => (
                  <li key={b} className="flex gap-1.5 text-[11px] text-[var(--text-secondary)] leading-snug">
                    <Check size={11} className="shrink-0 mt-0.5" style={{ color: "var(--felt)" }} />{b}
                  </li>
                ))}
              </ul>
            </div>
            <div className="rounded-lg surface-subtle p-3">
              <div className="text-[10px] font-mono uppercase tracking-wider font-bold mb-1.5" style={{ color: "var(--clay)" }}>Evita quando</div>
              <ul className="space-y-1">
                {pb.avoidWhen.map((b) => (
                  <li key={b} className="flex gap-1.5 text-[11px] text-[var(--text-secondary)] leading-snug">
                    <AlertTriangle size={11} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />{b}
                  </li>
                ))}
              </ul>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

const SubTitle = ({ children }: { children: React.ReactNode }) => (
  <div className="text-[10px] font-mono uppercase tracking-[0.2em] text-[var(--text-muted)] font-bold mb-2">{children}</div>
);
