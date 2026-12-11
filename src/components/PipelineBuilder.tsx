import { useState } from "react";
import { Plus, Trash2, GripVertical, Layers, ArrowRight, Loader2 } from "lucide-react";
import type { StageConfig, PriorityCriterion, GameMode, DrawOrder, Tiebreaker } from "../lib/types";
import { api } from "../lib/api";
import { toast } from "../lib/toast";
import { MODES } from "../lib/domain";

interface Props {
  tournamentId: number;
  stages: StageConfig[];
  priorityRules: PriorityCriterion[];
  onUpdated: () => void;
}

const EMPTY_STAGE = (): StageConfig => ({
  name: "Novo Stage",
  format: "knockout",
  team_size: 2,
  team_formation: { type: "register_all", draw_order: "shuffle" },
  advancement: { type: "top_n", count: 4, tiebreakers: ["wins", "point_diff"] },
  scheduling: { conditions: [], logic: "all", enabled: false },
  match_priority: 100,
});

export default function PipelineBuilder({ tournamentId, stages, priorityRules, onUpdated }: Props) {
  const [draft, setDraft] = useState<StageConfig[]>(stages.length > 0 ? stages : [EMPTY_STAGE()]);
  const [busy, setBusy] = useState(false);

  async function save() {
    setBusy(true);
    try {
      await api.setTournamentPipeline(tournamentId, draft, priorityRules);
      toast.success("Pipeline guardado");
      onUpdated();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  function updateStage(idx: number, patch: Partial<StageConfig>) {
    setDraft((prev) => prev.map((s, i) => (i === idx ? { ...s, ...patch } : s)));
  }

  function moveStage(idx: number, dir: -1 | 1) {
    const next = [...draft];
    const target = idx + dir;
    if (target < 0 || target >= next.length) return;
    [next[idx], next[target]] = [next[target], next[idx]];
    setDraft(next);
  }

  return (
    <div className="surface-card rounded-xl overflow-hidden">
      <div className="px-4 py-2.5 border-b border-[var(--border-subtle)] flex items-center justify-between gap-3"
        style={{ background: "color-mix(in oklab, var(--violet) 8%, var(--bg-subtle))" }}>
        <span className="flex items-center gap-2 text-xs font-bold" style={{ color: "var(--violet)" }}>
          <Layers size={14} /> Pipeline Multi-Stage
        </span>
        <div className="flex gap-1.5">
          <button onClick={() => setDraft([...draft, EMPTY_STAGE()])} className="btn h-7 text-[10px]">
            <Plus size={11} /> Stage
          </button>
          <button onClick={save} disabled={busy} className="btn btn-go h-7 text-[10px]">
            {busy ? <Loader2 size={11} className="animate-spin" /> : <ArrowRight size={11} />}
            Guardar Pipeline
          </button>
        </div>
      </div>

      <div className="p-4 space-y-3">
        {draft.map((stage, idx) => (
          <div key={idx} className="rounded-lg surface-subtle p-3">
            <div className="flex items-center gap-2 mb-3">
              <div className="flex flex-col gap-0.5 text-[var(--text-muted)]">
                <button onClick={() => moveStage(idx, -1)} disabled={idx === 0} className="hover:text-[var(--text-primary)] disabled:opacity-30">
                  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="m18 15-6-6-6 6"/></svg>
                </button>
                <button onClick={() => moveStage(idx, 1)} disabled={idx === draft.length - 1} className="hover:text-[var(--text-primary)] disabled:opacity-30">
                  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><path d="m6 9 6 6 6-6"/></svg>
                </button>
              </div>
              <span className="font-mono text-[10px] text-[var(--text-muted)]">Stage {idx}</span>
              <input value={stage.name} onChange={(e) => updateStage(idx, { name: e.target.value })}
                className="field flex-1 h-8 text-sm font-bold" />
              <button onClick={() => setDraft(draft.filter((_, i) => i !== idx))} disabled={draft.length === 1}
                className="w-7 h-7 rounded grid place-items-center text-[var(--text-muted)] hover:text-[var(--clay)] hover:bg-[color-mix(in_oklab,var(--clay)_12%,transparent)] disabled:opacity-30">
                <Trash2 size={13} />
              </button>
            </div>

            <div className="grid grid-cols-2 gap-2 text-xs">
              <div>
                <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Formato</label>
                <select value={stage.format} onChange={(e) => updateStage(idx, { format: e.target.value as GameMode })} className="field h-8">
                  {MODES.map((m) => <option key={m.id} value={m.id}>{m.label}</option>)}
                </select>
              </div>
              <div>
                <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Tamanho Equipa</label>
                <input type="number" min={1} max={11} value={stage.team_size}
                  onChange={(e) => updateStage(idx, { team_size: Number(e.target.value) })}
                  className="field h-8" />
              </div>
              <div>
                <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Formação</label>
                <select value={stage.team_formation.type}
                  onChange={(e) => updateStage(idx, { team_formation: { type: e.target.value as any, draw_order: "shuffle" } })}
                  className="field h-8">
                  <option value="register_all">Todos os inscritos</option>
                  <option value="promote_top_n">Top N do stage anterior</option>
                  <option value="winners_plus_fill">Vencedores + preencher</option>
                  <option value="consolation_from_losers">Consolação (perdedores)</option>
                  <option value="manual">Manual</option>
                </select>
              </div>
              <div>
                <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Avançam</label>
                <select value={stage.advancement.type}
                  onChange={(e) => updateStage(idx, { advancement: { type: e.target.value as any, count: 4, tiebreakers: [] } })}
                  className="field h-8">
                  <option value="top_n">Top N geral</option>
                  <option value="top_n_per_group">Top N por grupo</option>
                  <option value="winning_team">Equipa vencedora</option>
                  <option value="none">Ninguém (final)</option>
                </select>
              </div>
              <div>
                <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Prioridade (0=final)</label>
                <input type="number" min={0} max={100} value={stage.match_priority}
                  onChange={(e) => updateStage(idx, { match_priority: Number(e.target.value) })}
                  className="field h-8" />
              </div>
              <div>
                <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                  Descanso (min)
                </label>
                <input type="number" min={0} max={120}
                  value={stage.scheduling.conditions.find((c) => c.type === "min_minutes_elapsed")?.minutes ?? 0}
                  onChange={(e) => {
                    const mins = Number(e.target.value);
                    const conditions = mins > 0
                      ? [{ type: "min_minutes_elapsed", minutes: mins }]
                      : [];
                    updateStage(idx, { scheduling: { ...stage.scheduling, conditions, enabled: mins > 0 } });
                  }}
                  className="field h-8" />
              </div>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}