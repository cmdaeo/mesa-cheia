import { Minus, Plus, AlertTriangle, Layers, Timer, Grid3x3 } from "lucide-react";
import { formatShape, formatWarnings, isBracket, isIndividual, isLeague, modeMeta } from "../lib/domain";

interface Props {
  mode: string;
  teamSize: number;
  targetWins: number;
  participants: number;
  onParticipants: (n: number) => void;
  compact?: boolean;
  readOnly?: boolean;
}

export default function FormatSimulator({
  mode, teamSize, targetWins, participants, onParticipants, compact, readOnly,
}: Props) {
  const meta = modeMeta(mode);
  const individual = isIndividual(mode);
  const shape = formatShape(mode, participants, teamSize, targetWins);
  const warnings = formatWarnings(mode, participants, teamSize);
  const max = individual ? 64 : 32;
  const step = individual ? Math.max(1, teamSize) : 1;

  return (
    <div className="surface-card rounded-xl overflow-hidden">
      <div
        className="px-4 py-2.5 border-b border-[var(--border-subtle)] flex items-center justify-between"
        style={{ background: `color-mix(in oklab, ${meta.hue} 9%, var(--bg-subtle))` }}
      >
        <span className="text-[10px] font-mono uppercase tracking-[0.2em] font-bold" style={{ color: meta.hue }}>
          Simulador de formato
        </span>
        <span className="chip" style={{ color: meta.hue }}>{meta.glyph} {meta.short}</span>
      </div>

      <div className="p-4 space-y-3.5">
        <div>
          <div className="flex items-center justify-between mb-1.5">
            <label className="text-xs font-semibold flex items-center gap-1.5">
              <Layers size={13} /> {individual ? "Pessoas inscritas" : "Equipas inscritas"}
            </label>
            <span className="font-mono text-lg font-black tabular-nums" style={{ color: meta.hue }}>{participants}</span>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={readOnly}
              onClick={() => onParticipants(Math.max(0, participants - step))}
              className="btn w-9 px-0"
              aria-label="Menos"
            >
              <Minus size={13} />
            </button>
            <input
              type="range"
              min={0}
              max={max}
              step={1}
              disabled={readOnly}
              value={Math.min(participants, max)}
              onChange={(e) => onParticipants(Number(e.target.value))}
              className="flex-1"
            />
            <button
              type="button"
              disabled={readOnly}
              onClick={() => onParticipants(Math.min(max, participants + step))}
              className="btn w-9 px-0"
              aria-label="Mais"
            >
              <Plus size={13} />
            </button>
          </div>
          {!readOnly && (
            <div className="flex gap-1 mt-2 flex-wrap">
              {(individual ? [8, 12, 16, 22, 24] : [2, 4, 6, 8, 16]).map((n) => (
                <button
                  key={n}
                  type="button"
                  onClick={() => onParticipants(n)}
                  className="h-6 px-2 rounded font-mono text-[10px] font-bold border transition"
                  style={{
                    background: participants === n ? meta.hue : "var(--bg-subtle)",
                    color: participants === n ? "#fff" : "var(--text-secondary)",
                    borderColor: participants === n ? meta.hue : "var(--border-subtle)",
                  }}
                >
                  {n}
                </button>
              ))}
            </div>
          )}
        </div>

        <div className="grid grid-cols-2 gap-2">
          <Metric label="Equipas" value={shape.teams} hue={meta.hue} />
          <Metric label={isLeague(mode) ? "Jornadas" : "Rondas"} value={shape.rounds} hue="var(--violet)" />
          <Metric label="Jogos" value={shape.games} hue="var(--azure)" />
          <Metric label={isBracket(mode) ? "Isenções R1" : "Isenções"} value={shape.byes} hue="var(--brass)" />
        </div>

        {!compact && <Diagram mode={mode} teams={shape.teams} rounds={shape.rounds} hue={meta.hue} />}

        <div className="flex items-center gap-2 text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] flex-wrap">
          <Grid3x3 size={11} /> {shape.perRound} mesa(s) por ronda
          <span className="opacity-40">·</span>
          <Timer size={11} /> ~{Math.max(1, shape.rounds * 12)} min
          {shape.loose > 0 && (
            <>
              <span className="opacity-40">·</span>
              <span style={{ color: "var(--clay)" }}>{shape.loose} sobram</span>
            </>
          )}
        </div>

        {warnings.length > 0 && (
          <ul className="space-y-1.5">
            {warnings.map((w) => (
              <li
                key={w}
                className="flex gap-2 text-[11px] leading-snug rounded-md px-2.5 py-1.5"
                style={{
                  background: "color-mix(in oklab, var(--brass) 11%, transparent)",
                  border: "1px solid color-mix(in oklab, var(--brass) 26%, transparent)",
                  color: "var(--text-secondary)",
                }}
              >
                <AlertTriangle size={12} className="shrink-0 mt-0.5" style={{ color: "var(--brass)" }} />
                <span>{w}</span>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

function Metric({ label, value, hue }: { label: string; value: number; hue: string }) {
  return (
    <div
      className="rounded-lg px-2 py-2 text-center"
      style={{
        background: `color-mix(in oklab, ${hue} 10%, transparent)`,
        border: `1px solid color-mix(in oklab, ${hue} 24%, transparent)`,
      }}
    >
      <div className="font-mono text-xl font-black tabular-nums leading-none" style={{ color: hue }}>{value}</div>
      <div className="text-[9px] font-mono uppercase tracking-wider text-[var(--text-muted)] mt-1">{label}</div>
    </div>
  );
}

function Diagram({ mode, teams, rounds, hue }: { mode: string; teams: number; rounds: number; hue: string }) {
  const w = 268, h = 74;
  if (teams < 2) {
    return <div className="h-[74px] rounded-lg surface-subtle grid place-items-center text-[10px] font-mono text-[var(--text-muted)]">sem quadro</div>;
  }
  if (isBracket(mode)) {
    const cols = Math.max(1, Math.min(rounds, 5));
    const nodes: Array<{ x: number; y: number }> = [];
    const lines: string[] = [];
    for (let c = 0; c < cols; c++) {
      const count = Math.max(1, Math.pow(2, cols - 1 - c));
      const x = 14 + (c * (w - 28)) / Math.max(1, cols - 1 || 1);
      for (let i = 0; i < count; i++) {
        const y = ((i + 0.5) * h) / count;
        nodes.push({ x, y });
        if (c < cols - 1) {
          const nx = 14 + ((c + 1) * (w - 28)) / Math.max(1, cols - 1 || 1);
          const ny = ((Math.floor(i / 2) + 0.5) * h) / Math.max(1, count / 2);
          lines.push(`M ${x} ${y} H ${(x + nx) / 2} V ${ny} H ${nx}`);
        }
      }
    }
    return (
      <svg viewBox={`0 0 ${w} ${h}`} className="w-full h-[74px] rounded-lg surface-subtle">
        {lines.map((d, i) => <path key={i} d={d} fill="none" stroke="var(--border-strong)" strokeWidth="1" />)}
        {nodes.map((n, i) => <circle key={i} cx={n.x} cy={n.y} r="3.2" fill={hue} opacity={0.85} />)}
      </svg>
    );
  }
  if (isLeague(mode)) {
    const n = Math.min(teams, 10);
    const cells: Array<{ x: number; y: number; on: boolean }> = [];
    for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) cells.push({ x: i, y: j, on: i !== j });
    const s = Math.min((w - 20) / n, (h - 12) / n);
    return (
      <svg viewBox={`0 0 ${w} ${h}`} className="w-full h-[74px] rounded-lg surface-subtle">
        {cells.map((c, i) => (
          <rect
            key={i}
            x={10 + c.x * s}
            y={6 + c.y * s}
            width={s - 1.2}
            height={s - 1.2}
            rx="1"
            fill={c.on ? hue : "var(--border-strong)"}
            opacity={c.on ? 0.55 : 0.25}
          />
        ))}
      </svg>
    );
  }
  const cols = Math.max(1, Math.min(rounds, 8));
  const rows = Math.max(1, Math.min(Math.floor(teams / 2), 5));
  return (
    <svg viewBox={`0 0 ${w} ${h}`} className="w-full h-[74px] rounded-lg surface-subtle">
      {Array.from({ length: cols }).map((_, c) =>
        Array.from({ length: rows }).map((_, r) => {
          const bw = (w - 20) / cols - 4;
          const bh = (h - 12) / rows - 3;
          return (
            <rect
              key={`${c}-${r}`}
              x={10 + c * ((w - 20) / cols)}
              y={6 + r * ((h - 12) / rows)}
              width={Math.max(3, bw)}
              height={Math.max(3, bh)}
              rx="2"
              fill={hue}
              opacity={0.28 + (c / cols) * 0.5}
            />
          );
        })
      )}
    </svg>
  );
}
