import { useEffect, useState } from "react";
import { Plus, Trash2, Layers, ArrowRight, Loader2, ChevronUp, ChevronDown, SlidersHorizontal } from "lucide-react";
import type {
  StageConfig,
  PriorityCriterion,
  GameMode,
  TeamFormationRule,
  AdvancementRule,
  Tiebreaker,
  ReadinessCondition,
  DrawOrder,
  FillPool,
} from "../lib/types";
import { api } from "../lib/api";
import { toast } from "../lib/toast";
import { MODES } from "../lib/domain";
import TiebreakersPanel from "./TiebreakersPanel";

interface Props {
  tournamentId: number;
  stages: StageConfig[];
  priorityRules: PriorityCriterion[];
  onUpdated: () => void;
}

function advancementQualifiers(adv?: AdvancementRule): number {
  if (!adv) return 4;
  if (adv.type === "top_n") return Math.max(1, adv.count);
  if (adv.type === "top_n_per_group") return Math.max(1, adv.groups * adv.per_group);
  return 4;
}

const EMPTY_STAGE = (index = 1, prevStage?: StageConfig): StageConfig => ({
  name: `Fase ${index}`,
  format: "knockout",
  team_size: prevStage?.team_size ?? 2,
  team_formation:
    index > 1
      ? {
          type: "promote_top_n",
          from_stage_index: index - 2,
          count: advancementQualifiers(prevStage?.advancement),
          tiebreakers: ["wins", "point_diff"],
          draw_order: "seeded",
        }
      : { type: "register_all", draw_order: "shuffle" },
  advancement:
    index > 1
      ? { type: "winning_team" }
      : { type: "top_n", count: 4, tiebreakers: ["wins", "point_diff"] },
  scheduling: { conditions: [], logic: "all", enabled: false },
  match_priority: index > 1 ? Math.max(0, 100 - (index - 1) * 40) : 100,
});

function buildFormation(
  type: TeamFormationRule["type"],
  prev: TeamFormationRule,
  stageIndex: number,
  teamSize: number
): TeamFormationRule {
  const prevDrawOrder: DrawOrder = "draw_order" in prev ? prev.draw_order : "shuffle";
  const prevCount = "count" in prev && typeof prev.count === "number" ? prev.count : 4;
  const prevFromStage =
    "from_stage_index" in prev && typeof prev.from_stage_index === "number"
      ? prev.from_stage_index
      : Math.max(0, stageIndex - 1);
  const prevTiebreakers: Tiebreaker[] =
    "tiebreakers" in prev ? prev.tiebreakers : ["wins", "point_diff"];

  switch (type) {
    case "register_all":
      return { type: "register_all", draw_order: prevDrawOrder };
    case "promote_top_n":
      return {
        type: "promote_top_n",
        from_stage_index: prevFromStage,
        count: prevCount,
        tiebreakers: prevTiebreakers,
        draw_order: prevDrawOrder,
      };
    case "winners_plus_fill":
      return {
        type: "winners_plus_fill",
        from_stage_index: prevFromStage,
        target_team_size: prev.type === "winners_plus_fill" ? prev.target_team_size : teamSize,
        fill_from:
          prev.type === "winners_plus_fill"
            ? prev.fill_from
            : { type: "all_eliminated_from", stage_index: prevFromStage },
      };
    case "consolation_from_losers":
      return {
        type: "consolation_from_losers",
        from_stage_index: prevFromStage,
        count: prevCount,
      };
    case "manual":
      return { type: "manual" };
  }
}

function buildFillPool(type: FillPool["type"], prev: FillPool, defaultStageIndex: number): FillPool {
  const stageIndex = "stage_index" in prev ? prev.stage_index : defaultStageIndex;
  const count = "count" in prev ? prev.count : 4;
  switch (type) {
    case "all_eliminated_from":
      return { type: "all_eliminated_from", stage_index: stageIndex };
    case "top_eliminated_from":
      return { type: "top_eliminated_from", stage_index: stageIndex, count };
    case "fresh_registrations":
      return { type: "fresh_registrations" };
  }
}

function buildAdvancement(type: AdvancementRule["type"], prev: AdvancementRule): AdvancementRule {
  const prevCount = "count" in prev && typeof prev.count === "number" ? prev.count : 4;
  const prevTiebreakers: Tiebreaker[] = "tiebreakers" in prev ? prev.tiebreakers : ["wins", "point_diff"];
  switch (type) {
    case "top_n":
      return { type: "top_n", count: prevCount, tiebreakers: prevTiebreakers };
    case "top_n_per_group":
      return {
        type: "top_n_per_group",
        groups: prev.type === "top_n_per_group" ? prev.groups : 2,
        per_group: prev.type === "top_n_per_group" ? prev.per_group : 2,
        tiebreakers: prevTiebreakers,
      };
    case "winning_team":
      return { type: "winning_team" };
    case "none":
      return { type: "none" };
  }
}

export default function PipelineBuilder({ tournamentId, stages, priorityRules, onUpdated }: Props) {
  const [draft, setDraft] = useState<StageConfig[]>(stages.length > 0 ? stages : [EMPTY_STAGE(1)]);
  const [expandedTiebreakers, setExpandedTiebreakers] = useState<Record<number, boolean>>({});
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (stages.length > 0) setDraft(stages);
  }, [stages]);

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
    setDraft((prev) => {
      const next = prev.map((s, i) => (i === idx ? { ...s, ...patch } : s));
      if (patch.advancement && idx + 1 < next.length) {
        const nextStage = next[idx + 1];
        if (
          nextStage.team_formation.type === "promote_top_n" &&
          nextStage.team_formation.from_stage_index === idx &&
          (patch.advancement.type === "top_n" || patch.advancement.type === "top_n_per_group")
        ) {
          next[idx + 1] = {
            ...nextStage,
            team_formation: {
              ...nextStage.team_formation,
              count: advancementQualifiers(patch.advancement),
            },
          };
        }
      }
      if (patch.team_formation?.type === "promote_top_n") {
        const srcIdx = patch.team_formation.from_stage_index;
        if (srcIdx >= 0 && srcIdx < next.length && next[srcIdx].advancement.type === "top_n") {
          next[srcIdx] = {
            ...next[srcIdx],
            advancement: {
              ...next[srcIdx].advancement,
              count: patch.team_formation.count,
            },
          };
        }
      }
      return next;
    });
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
      <div
        className="px-4 py-2.5 border-b border-[var(--border-subtle)] flex items-center justify-between gap-3"
        style={{ background: "color-mix(in oklab, var(--violet) 8%, var(--bg-subtle))" }}
      >
        <span className="flex items-center gap-2 text-xs font-bold" style={{ color: "var(--violet)" }}>
          <Layers size={14} /> Pipeline Multi-Stage
        </span>
        <div className="flex gap-1.5">
          <button
            type="button"
            onClick={() => setDraft([...draft, EMPTY_STAGE(draft.length + 1, draft[draft.length - 1])])}
            className="btn h-7 text-[10px]"
          >
            <Plus size={11} /> Stage
          </button>
          <button type="button" onClick={save} disabled={busy} className="btn btn-go h-7 text-[10px]">
            {busy ? <Loader2 size={11} className="animate-spin" /> : <ArrowRight size={11} />}
            Guardar Pipeline
          </button>
        </div>
      </div>

      <div className="p-4 space-y-3">
        {draft.map((stage, idx) => {
          const restMinutes =
            stage.scheduling.conditions.find(
              (c): c is Extract<ReadinessCondition, { type: "min_minutes_elapsed" }> =>
                c.type === "min_minutes_elapsed"
            )?.minutes ?? 0;

          return (
            <div key={idx} className="rounded-lg surface-subtle p-3 space-y-3">
              <div className="flex items-center gap-2">
                <div className="flex flex-col gap-0.5 text-[var(--text-muted)]">
                  <button
                    type="button"
                    onClick={() => moveStage(idx, -1)}
                    disabled={idx === 0}
                    aria-label="Mover fase para cima"
                    className="hover:text-[var(--text-primary)] disabled:opacity-30"
                  >
                    <ChevronUp size={13} />
                  </button>
                  <button
                    type="button"
                    onClick={() => moveStage(idx, 1)}
                    disabled={idx === draft.length - 1}
                    aria-label="Mover fase para baixo"
                    className="hover:text-[var(--text-primary)] disabled:opacity-30"
                  >
                    <ChevronDown size={13} />
                  </button>
                </div>
                <span className="font-mono text-[10px] text-[var(--text-muted)] shrink-0">Stage {idx + 1}</span>
                <input
                  value={stage.name}
                  onChange={(e) => updateStage(idx, { name: e.target.value })}
                  className="field flex-1 h-8 text-sm font-bold"
                />
                <button
                  type="button"
                  onClick={() => setDraft(draft.filter((_, i) => i !== idx))}
                  disabled={draft.length === 1}
                  aria-label="Remover fase"
                  className="w-7 h-7 rounded grid place-items-center text-[var(--text-muted)] hover:text-[var(--clay)] hover:bg-[color-mix(in_oklab,var(--clay)_12%,transparent)] disabled:opacity-30"
                >
                  <Trash2 size={13} />
                </button>
              </div>

              <div className="grid grid-cols-2 gap-2 text-xs">
                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Formato</label>
                  <select
                    value={stage.format}
                    onChange={(e) => updateStage(idx, { format: e.target.value as GameMode })}
                    className="field h-8"
                  >
                    {MODES.map((m) => (
                      <option key={m.id} value={m.id}>
                        {m.label}
                      </option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Tamanho Equipa</label>
                  <input
                    type="number"
                    min={1}
                    max={11}
                    value={stage.team_size}
                    onChange={(e) => updateStage(idx, { team_size: Math.max(1, Math.min(11, Number(e.target.value) || 1)) })}
                    className="field h-8"
                  />
                </div>
                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Formação</label>
                  <select
                    value={stage.team_formation.type}
                    onChange={(e) =>
                      updateStage(idx, {
                        team_formation: buildFormation(
                          e.target.value as TeamFormationRule["type"],
                          stage.team_formation,
                          idx,
                          stage.team_size
                        ),
                      })
                    }
                    className="field h-8"
                  >
                    <option value="register_all">Todos os inscritos</option>
                    <option value="promote_top_n">Top N do stage anterior</option>
                    <option value="winners_plus_fill">Vencedores + preencher</option>
                    <option value="consolation_from_losers">Consolação (perdedores)</option>
                    <option value="manual">Manual</option>
                  </select>
                </div>
                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Avançam</label>
                  <select
                    value={stage.advancement.type}
                    onChange={(e) =>
                      updateStage(idx, {
                        advancement: buildAdvancement(e.target.value as AdvancementRule["type"], stage.advancement),
                      })
                    }
                    className="field h-8"
                  >
                    <option value="top_n">Top N geral</option>
                    <option value="top_n_per_group">Top N por grupo</option>
                    <option value="winning_team">Equipa vencedora</option>
                    <option value="none">Ninguém (final)</option>
                  </select>
                </div>

                {stage.team_formation.type === "register_all" && (
                  <div>
                    <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Ordem Sorteio</label>
                    <select
                      value={stage.team_formation.draw_order}
                      onChange={(e) =>
                        updateStage(idx, {
                          team_formation: {
                            type: "register_all",
                            draw_order: e.target.value as DrawOrder,
                          },
                        })
                      }
                      className="field h-8"
                    >
                      <option value="shuffle">Aleatório</option>
                      <option value="arrival">Ordem de chegada</option>
                      <option value="pots">Potes</option>
                      <option value="seeded">Cabeças de série</option>
                    </select>
                  </div>
                )}

                {stage.team_formation.type === "promote_top_n" && (
                  <>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                        Stage de Origem
                      </label>
                      <input
                        type="number"
                        min={1}
                        max={Math.max(1, draft.length)}
                        value={stage.team_formation.from_stage_index + 1}
                        onChange={(e) => {
                          const from_stage_index = Math.max(0, (Number(e.target.value) || 1) - 1);
                          updateStage(idx, {
                            team_formation: { ...stage.team_formation, from_stage_index } as TeamFormationRule,
                          });
                        }}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                        Vagas na Formação (N)
                      </label>
                      <input
                        type="number"
                        min={1}
                        max={128}
                        value={stage.team_formation.count}
                        onChange={(e) => {
                          const count = Math.max(1, Number(e.target.value) || 1);
                          updateStage(idx, {
                            team_formation: { ...stage.team_formation, count } as TeamFormationRule,
                          });
                        }}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Ordem Sorteio</label>
                      <select
                        value={stage.team_formation.draw_order}
                        onChange={(e) =>
                          updateStage(idx, {
                            team_formation: {
                              ...stage.team_formation,
                              draw_order: e.target.value as DrawOrder,
                            } as TeamFormationRule,
                          })
                        }
                        className="field h-8"
                      >
                        <option value="shuffle">Aleatório</option>
                        <option value="arrival">Ordem de chegada</option>
                        <option value="pots">Potes</option>
                        <option value="seeded">Cabeças de série</option>
                      </select>
                    </div>
                  </>
                )}

                {stage.team_formation.type === "winners_plus_fill" && (
                  <>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                        Stage de Origem
                      </label>
                      <input
                        type="number"
                        min={1}
                        max={Math.max(1, draft.length)}
                        value={stage.team_formation.from_stage_index + 1}
                        onChange={(e) => {
                          const from_stage_index = Math.max(0, (Number(e.target.value) || 1) - 1);
                          updateStage(idx, {
                            team_formation: { ...stage.team_formation, from_stage_index } as TeamFormationRule,
                          });
                        }}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                        Tamanho Alvo Equipa
                      </label>
                      <input
                        type="number"
                        min={1}
                        max={11}
                        value={stage.team_formation.target_team_size}
                        onChange={(e) => {
                          const target_team_size = Math.max(1, Math.min(11, Number(e.target.value) || 1));
                          updateStage(idx, {
                            team_formation: { ...stage.team_formation, target_team_size } as TeamFormationRule,
                          });
                        }}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                        Preencher Com
                      </label>
                      <select
                        value={stage.team_formation.fill_from.type}
                        onChange={(e) => {
                          const fill_from = buildFillPool(
                            e.target.value as FillPool["type"],
                            (stage.team_formation as Extract<TeamFormationRule, { type: "winners_plus_fill" }>).fill_from,
                            Math.max(0, idx - 1)
                          );
                          updateStage(idx, {
                            team_formation: { ...stage.team_formation, fill_from } as TeamFormationRule,
                          });
                        }}
                        className="field h-8"
                      >
                        <option value="all_eliminated_from">Todos eliminados do stage</option>
                        <option value="top_eliminated_from">Top N eliminados do stage</option>
                        <option value="fresh_registrations">Novos inscritos</option>
                      </select>
                    </div>
                    {stage.team_formation.fill_from.type === "top_eliminated_from" && (
                      <div>
                        <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                          Qtd. Eliminados
                        </label>
                        <input
                          type="number"
                          min={1}
                          max={128}
                          value={stage.team_formation.fill_from.count}
                          onChange={(e) => {
                            const count = Math.max(1, Number(e.target.value) || 1);
                            const prevFill = (stage.team_formation as Extract<TeamFormationRule, { type: "winners_plus_fill" }>).fill_from;
                            if (prevFill.type === "top_eliminated_from") {
                              updateStage(idx, {
                                team_formation: {
                                  ...stage.team_formation,
                                  fill_from: { ...prevFill, count },
                                } as TeamFormationRule,
                              });
                            }
                          }}
                          className="field h-8"
                        />
                      </div>
                    )}
                  </>
                )}

                {stage.team_formation.type === "consolation_from_losers" && (
                  <>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                        Stage de Origem
                      </label>
                      <input
                        type="number"
                        min={1}
                        max={Math.max(1, draft.length)}
                        value={stage.team_formation.from_stage_index + 1}
                        onChange={(e) => {
                          const from_stage_index = Math.max(0, (Number(e.target.value) || 1) - 1);
                          updateStage(idx, {
                            team_formation: { ...stage.team_formation, from_stage_index } as TeamFormationRule,
                          });
                        }}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                        Limite Perdedores (opc.)
                      </label>
                      <input
                        type="number"
                        min={1}
                        max={128}
                        value={stage.team_formation.count ?? ""}
                        onChange={(e) => {
                          const raw = e.target.value;
                          const count = raw === "" ? undefined : Math.max(1, Number(raw) || 1);
                          updateStage(idx, {
                            team_formation: { ...stage.team_formation, count } as TeamFormationRule,
                          });
                        }}
                        className="field h-8"
                      />
                    </div>
                  </>
                )}

                {stage.advancement.type === "top_n" && (
                  <div>
                    <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                      Apurados (Top N)
                    </label>
                    <input
                      type="number"
                      min={1}
                      max={128}
                      value={stage.advancement.count}
                      onChange={(e) => {
                        const count = Math.max(1, Number(e.target.value) || 1);
                        updateStage(idx, {
                          advancement: { ...stage.advancement, count } as AdvancementRule,
                        });
                      }}
                      className="field h-8"
                    />
                  </div>
                )}

                {stage.advancement.type === "top_n_per_group" && (
                  <>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                        Nº de Grupos
                      </label>
                      <input
                        type="number"
                        min={2}
                        max={64}
                        value={stage.advancement.groups}
                        onChange={(e) => {
                          const groups = Math.max(2, Number(e.target.value) || 2);
                          updateStage(idx, {
                            advancement: { ...stage.advancement, groups } as AdvancementRule,
                          });
                        }}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">
                        Apurados / Grupo
                      </label>
                      <input
                        type="number"
                        min={1}
                        max={32}
                        value={stage.advancement.per_group}
                        onChange={(e) => {
                          const per_group = Math.max(1, Number(e.target.value) || 1);
                          updateStage(idx, {
                            advancement: { ...stage.advancement, per_group } as AdvancementRule,
                          });
                        }}
                        className="field h-8"
                      />
                    </div>
                  </>
                )}

                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Prioridade (0=final)</label>
                  <input
                    type="number"
                    min={0}
                    max={100}
                    value={stage.match_priority}
                    onChange={(e) => updateStage(idx, { match_priority: Math.max(0, Math.min(100, Number(e.target.value) || 0)) })}
                    className="field h-8"
                  />
                </div>
                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Descanso (min)</label>
                  <input
                    type="number"
                    min={0}
                    max={120}
                    value={restMinutes}
                    onChange={(e) => {
                      const mins = Math.max(0, Number(e.target.value) || 0);
                      const others = stage.scheduling.conditions.filter((c) => c.type !== "min_minutes_elapsed");
                      const conditions: ReadinessCondition[] =
                        mins > 0 ? [...others, { type: "min_minutes_elapsed", minutes: mins }] : others;
                      updateStage(idx, {
                        scheduling: {
                          ...stage.scheduling,
                          conditions,
                          enabled: conditions.length > 0,
                        },
                      });
                    }}
                    className="field h-8"
                  />
                </div>
              </div>

              {"tiebreakers" in stage.advancement && (
                <div className="pt-2 border-t border-[var(--border-subtle)]">
                  <button
                    type="button"
                    onClick={() =>
                      setExpandedTiebreakers((prev) => ({ ...prev, [idx]: !prev[idx] }))
                    }
                    className="text-[11px] font-semibold text-[var(--text-secondary)] hover:text-[var(--text-primary)] flex items-center gap-1.5"
                  >
                    <SlidersHorizontal size={12} />
                    {expandedTiebreakers[idx]
                      ? "Ocultar desempates da fase"
                      : `Critérios de desempate (${stage.advancement.tiebreakers.length})`}
                  </button>
                  {expandedTiebreakers[idx] && (
                    <div className="mt-2">
                      <TiebreakersPanel
                        value={stage.advancement.tiebreakers}
                        onChange={(tiebreakers) =>
                          updateStage(idx, {
                            advancement: { ...stage.advancement, tiebreakers } as AdvancementRule,
                          })
                        }
                      />
                    </div>
                  )}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
