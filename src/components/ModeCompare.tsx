import { MODES, modeMeta } from "../lib/domain";
import { COMPARE_AXES } from "../lib/playbook";
import type { GameMode } from "../lib/types";

export default function ModeCompare({ value, onPick }: { value: GameMode; onPick?: (m: GameMode) => void }) {
  return (
    <div className="surface-card rounded-xl overflow-hidden">
      <div className="px-4 py-2.5 border-b border-[var(--border-subtle)] bg-[var(--bg-subtle)] flex items-center justify-between gap-3">
        <span className="text-[10px] font-mono uppercase tracking-[0.2em] font-bold text-[var(--text-secondary)]">
          Os 5 formatos, lado a lado
        </span>
        <span className="text-[10px] font-mono text-[var(--text-muted)] hidden sm:inline">desliza para o lado →</span>
      </div>
      <div className="overflow-x-auto">
        <table className="cmp-table">
          <thead>
            <tr>
              <th className="cmp-sticky cmp-corner"> </th>
              {MODES.map((m) => {
                const on = m.id === value;
                return (
                  <th key={m.id} style={on ? { background: `color-mix(in oklab, ${m.hue} 14%, var(--bg-surface))` } : undefined}>
                    <button
                      type="button"
                      onClick={() => onPick?.(m.id)}
                      disabled={!onPick}
                      className="w-full text-left disabled:cursor-default"
                    >
                      <span className="block text-base leading-none mb-1">{m.glyph}</span>
                      <span className="block text-[11px] font-bold leading-tight" style={{ color: on ? m.hue : "var(--text-primary)" }}>
                        {m.label}
                      </span>
                      <span className="block text-[9px] font-mono uppercase tracking-wider text-[var(--text-muted)] mt-0.5">
                        {m.minSize}-{m.maxSize} por equipa
                      </span>
                    </button>
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody>
            {COMPARE_AXES.map((axis) => (
              <tr key={axis.label}>
                <th className="cmp-sticky cmp-rowhead">{axis.label}</th>
                {MODES.map((m) => {
                  const on = m.id === value;
                  return (
                    <td key={m.id} style={on ? { background: `color-mix(in oklab, ${m.hue} 7%, transparent)` } : undefined}>
                      <span className={on ? "font-semibold" : ""} style={on ? { color: modeMeta(m.id).hue } : undefined}>
                        {axis.get(m.id)}
                      </span>
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
