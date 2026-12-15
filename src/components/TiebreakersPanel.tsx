import { Trash2, Plus, ChevronUp, ChevronDown } from "lucide-react";
import type { Tiebreaker } from "../lib/types";

const TIEBREAKERS: { id: Tiebreaker; label: string; hint: string }[] = [
  { id: "head_to_head", label: "Confronto Direto", hint: "Resultado direto entre os empatados" },
  { id: "buchholz", label: "Buchholz (SOS)", hint: "Soma dos pontos dos adversários" },
  { id: "point_diff", label: "Diferença de Pontos", hint: "Pontos marcados - Pontos sofridos" },
  { id: "points_for", label: "Pontos Marcados", hint: "Total de pontos a favor" },
  { id: "points_against", label: "Pontos Sofridos", hint: "Menor total de pontos contra" },
  { id: "wins", label: "Vitórias", hint: "Maior número de vitórias" },
];

interface Props {
  value: Tiebreaker[];
  onChange: (next: Tiebreaker[]) => void;
}

export default function TiebreakersPanel({ value, onChange }: Props) {
  const available = TIEBREAKERS.filter((t) => !value.includes(t.id));

  const move = (idx: number, dir: -1 | 1) => {
    const next = [...value];
    const target = idx + dir;
    if (target >= 0 && target < next.length) {
      [next[idx], next[target]] = [next[target], next[idx]];
      onChange(next);
    }
  };

  const remove = (idx: number) => {
    onChange(value.filter((_, i) => i !== idx));
  };

  const add = (id: Tiebreaker) => {
    onChange([...value, id]);
  };

  return (
    <div className="space-y-3">
      <div className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] flex items-center gap-1.5">
        Critérios de Desempate (por ordem de prioridade)
      </div>

      {value.length === 0 ? (
        <div className="text-[11px] text-[var(--text-muted)] italic p-3 rounded-lg surface-subtle">
          Nenhum critério adicionado. O sistema usará a ordem padrão.
        </div>
      ) : (
        <div className="space-y-1.5">
          {value.map((tb, idx) => {
            const meta = TIEBREAKERS.find((t) => t.id === tb) ?? { id: tb, label: tb, hint: "" };
            return (
              <div key={tb} className="flex items-center gap-2 p-2 rounded-lg surface-subtle group">
                <div className="flex flex-col gap-0.5 text-[var(--text-muted)]">
                  <button
                    type="button"
                    onClick={() => move(idx, -1)}
                    disabled={idx === 0}
                    aria-label="Subir prioridade"
                    className="hover:text-[var(--text-primary)] disabled:opacity-30"
                  >
                    <ChevronUp size={13} />
                  </button>
                  <button
                    type="button"
                    onClick={() => move(idx, 1)}
                    disabled={idx === value.length - 1}
                    aria-label="Descer prioridade"
                    className="hover:text-[var(--text-primary)] disabled:opacity-30"
                  >
                    <ChevronDown size={13} />
                  </button>
                </div>
                <div className="flex-1 min-w-0">
                  <div className="text-xs font-bold truncate">
                    {idx + 1}º: {meta.label}
                  </div>
                  {meta.hint && <div className="text-[10px] text-[var(--text-muted)] truncate">{meta.hint}</div>}
                </div>
                <button
                  type="button"
                  onClick={() => remove(idx)}
                  aria-label={`Remover ${meta.label}`}
                  className="opacity-70 group-hover:opacity-100 p-1.5 rounded hover:bg-[var(--bg-hover)] text-[var(--clay)] transition"
                >
                  <Trash2 size={14} />
                </button>
              </div>
            );
          })}
        </div>
      )}

      {available.length > 0 && (
        <div className="relative">
          <select
            className="w-full h-9 px-3 pr-8 rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] text-xs appearance-none cursor-pointer"
            onChange={(e) => {
              if (e.target.value) {
                add(e.target.value as Tiebreaker);
                e.target.value = "";
              }
            }}
            value=""
          >
            <option value="" disabled>
              Adicionar critério...
            </option>
            {available.map((t) => (
              <option key={t.id} value={t.id}>
                {t.label}
              </option>
            ))}
          </select>
          <Plus size={14} className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)] pointer-events-none" />
        </div>
      )}
    </div>
  );
}
