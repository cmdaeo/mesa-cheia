import { useEffect, useState } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import {
  ArrowRight, ArrowLeft, Dices, AlertTriangle, Loader2, Sparkles, Sliders,
  Users, User, Layers, Check, Trophy, Target, Plus, Trash2, ChevronUp, ChevronDown,
  ChevronRight,
} from "lucide-react";
import { api } from "../lib/api";
import {
  getBehaviorConfig,
  type GameMode, type Preset, type ScoringConfig, type BehaviorConfig, type BehaviorPatch,
  type Tournament, type StageConfig, type PriorityCriterion, type DrawOrder, type Pairing,
  type TeamFormationRule, type AdvancementRule, type FillPool, type Tiebreaker, type ReadinessCondition,
} from "../lib/types";
import { MODES, modeMeta, sizeBounds } from "../lib/domain";
import { defaultScoring, normalizeScoring, rulerLabel, scoringError, victoryLabel } from "../lib/scoring";
import AppShell from "../components/AppShell";
import ModePicker from "../components/ModePicker";
import ScoringPanel from "../components/ScoringPanel";
import AdvancedBehaviorPanel from "../components/AdvancedBehaviorPanel";
import FormatSimulator from "../components/FormatSimulator";
import ModePlaybook from "../components/ModePlaybook";
import { toast } from "../lib/toast";

type SetupView = "wizard" | "advanced";
type AdvancedTab = "basic" | "scoring" | "behavior" | "pipeline";
type RegKind = "teams" | "solo";
type SoloMode = "1v1" | "random_once" | "rotating";
type PipelineRecipe = "ffa_to_2v2" | "groups_to_ko" | "ffa_to_final" | "consolation";

const VIEW_KEY = "mc.setup.view";
const YEAR = () => String(new Date().getFullYear()).slice(-2);

const CARDS = [
  `World Series ${YEAR()}`,
  `Grand Slam ${YEAR()}`,
  `Masters ${YEAR()}`,
  "Jogo Fino",
  "Com Finos e Finas",
  "Preferes finos ou finas?",
  "Mesa pros Finos",
  "Puxa-Trunfo",
  "Torneio dos Campeões",
  "Bandeira Branca",
  "Wimbledon",
  "Roland Garros",
  "US Open",
  "Australian Open",
  "World Poker Tour",
  "Royal Flush",
  "All-In",
  "Quatro Ases",
  "Mão de Ferro",
  "Vaza Seca",
  "Bisca Limpa",
  "Cartada Final",
  "Rei da Mesa",
  "Sem Renúncia",
  "Ases & Manilhas",
];

const BALL = [
  `Champions League ${YEAR()}`,
  `Libertadores ${YEAR()}`,
  `Mundial ${YEAR()}`,
  `Euro ${YEAR()}`,
  `Supertaça ${YEAR()}`,
  "World Cup",
  "FA Cup",
  "Copa del Rey",
  "Taça de Portugal",
  "Copa Europa",
  "Europa League",
  "Conference League",
  "Taça Intercontinental",
  "Mundial de Clubes",
  "O Clássico",
  "Mata-Mata",
  "Taça de Ouro",
];

const LEAGUE = [
  `Premier League ${YEAR()}`,
  `La Liga ${YEAR()}`,
  `Serie A ${YEAR()}`,
  `Bundesliga ${YEAR()}`,
  `Liga Portugal ${YEAR()}`,
  `Nations League ${YEAR()}`,
  "Brasileirão",
  "Ligue 1",
  "Eredivisie",
  "Superliga",
  "Liga dos Campeões",
  "Diamond League",
  "MLS",
  "Primeira Liga",
  "Divisão de Honra",
];

const pool = (m: string) => (m === "knockout" ? BALL : m === "league" ? LEAGUE : CARDS);
const pick = (m: string, cur: string) => {
  const p = pool(m).filter((x) => x !== cur);
  return p[Math.floor(Math.random() * p.length)] ?? pool(m)[0];
};

const ALL_TIEBREAKERS: { id: Tiebreaker; label: string }[] = [
  { id: "wins", label: "Vitórias" },
  { id: "point_diff", label: "Dif. Pontos" },
  { id: "points_for", label: "Pts Marcados" },
  { id: "head_to_head", label: "Confronto Direto" },
  { id: "buchholz", label: "Buchholz" },
  { id: "points_against", label: "Pts Sofridos" },
];

const PRIORITY_OPTIONS: { id: PriorityCriterion["type"]; label: string }[] = [
  { id: "by_stage_importance", label: "Fases finais primeiro" },
  { id: "by_round_descending", label: "Rondas avançadas primeiro" },
  { id: "by_team_idle_time_descending", label: "Equipas há mais tempo paradas" },
  { id: "by_team_activity_descending", label: "Equipas com menos jogos" },
];

function makeRecipe(recipe: PipelineRecipe, qualifiers = 8): StageConfig[] {
  const sched = { conditions: [], logic: "all" as const, enabled: false };
  switch (recipe) {
    case "ffa_to_2v2":
      return [
        {
          name: "Qualificação FFA",
          format: "rotating",
          team_size: 1,
          team_formation: { type: "register_all", draw_order: "shuffle" },
          advancement: { type: "top_n", count: qualifiers, tiebreakers: ["wins", "point_diff"] },
          scheduling: sched,
          match_priority: 100,
        },
        {
          name: "Eliminatórias 2v2",
          format: "knockout",
          team_size: 2,
          team_formation: {
            type: "promote_top_n",
            from_stage_index: 0,
            count: qualifiers,
            tiebreakers: ["wins", "point_diff"],
            draw_order: "seeded",
          },
          advancement: { type: "winning_team" },
          scheduling: sched,
          match_priority: 10,
        },
      ];
    case "groups_to_ko":
      return [
        {
          name: "Fase de Grupos",
          format: "league",
          team_size: 2,
          team_formation: { type: "register_all", draw_order: "shuffle" },
          advancement: { type: "top_n", count: qualifiers, tiebreakers: ["wins", "point_diff", "head_to_head"] },
          scheduling: sched,
          match_priority: 100,
        },
        {
          name: "Fase Final",
          format: "knockout",
          team_size: 2,
          team_formation: {
            type: "promote_top_n",
            from_stage_index: 0,
            count: qualifiers,
            tiebreakers: ["wins", "point_diff"],
            draw_order: "seeded",
          },
          advancement: { type: "winning_team" },
          scheduling: sched,
          match_priority: 10,
        },
      ];
    case "ffa_to_final":
      return [
        {
          name: "Qualificação Solo",
          format: "rotating",
          team_size: 1,
          team_formation: { type: "register_all", draw_order: "shuffle" },
          advancement: { type: "top_n", count: qualifiers, tiebreakers: ["wins", "point_diff"] },
          scheduling: sched,
          match_priority: 100,
        },
        {
          name: "Eliminatórias 2v2",
          format: "knockout",
          team_size: 2,
          team_formation: {
            type: "promote_top_n",
            from_stage_index: 0,
            count: qualifiers,
            tiebreakers: ["wins", "point_diff"],
            draw_order: "shuffle",
          },
          advancement: { type: "winning_team" },
          scheduling: sched,
          match_priority: 50,
        },
        {
          name: "Grande Final + Repescagem",
          format: "knockout",
          team_size: 4,
          team_formation: {
            type: "winners_plus_fill",
            from_stage_index: 1,
            target_team_size: 4,
            fill_from: { type: "all_eliminated_from", stage_index: 0 },
          },
          advancement: { type: "winning_team" },
          scheduling: sched,
          match_priority: 0,
        },
      ];
    case "consolation":
      return [
        {
          name: "Quadro Principal",
          format: "knockout",
          team_size: 2,
          team_formation: { type: "register_all", draw_order: "shuffle" },
          advancement: { type: "winning_team" },
          scheduling: sched,
          match_priority: 20,
        },
        {
          name: "Taça de Consolação",
          format: "knockout",
          team_size: 2,
          team_formation: { type: "consolation_from_losers", from_stage_index: 0 },
          advancement: { type: "winning_team" },
          scheduling: sched,
          match_priority: 40,
        },
      ];
  }
}

function buildFormation(
  type: TeamFormationRule["type"],
  prev: TeamFormationRule,
  stageIndex: number,
  teamSize: number
): TeamFormationRule {
  const prevDraw: DrawOrder = "draw_order" in prev ? prev.draw_order : "shuffle";
  const prevCount = "count" in prev && typeof prev.count === "number" ? prev.count : 4;
  const fromStage =
    "from_stage_index" in prev && typeof prev.from_stage_index === "number"
      ? prev.from_stage_index
      : Math.max(0, stageIndex - 1);
  const tbs: Tiebreaker[] = "tiebreakers" in prev ? prev.tiebreakers : ["wins", "point_diff"];

  switch (type) {
    case "register_all":
      return { type: "register_all", draw_order: prevDraw };
    case "promote_top_n":
      return { type: "promote_top_n", from_stage_index: fromStage, count: prevCount, tiebreakers: tbs, draw_order: prevDraw };
    case "winners_plus_fill":
      return {
        type: "winners_plus_fill",
        from_stage_index: fromStage,
        target_team_size: prev.type === "winners_plus_fill" ? prev.target_team_size : teamSize,
        fill_from: prev.type === "winners_plus_fill" ? prev.fill_from : { type: "all_eliminated_from", stage_index: fromStage },
      };
    case "consolation_from_losers":
      return { type: "consolation_from_losers", from_stage_index: fromStage, count: prevCount };
    case "manual":
      return { type: "manual" };
  }
}

function buildAdvancement(type: AdvancementRule["type"], prev: AdvancementRule): AdvancementRule {
  const prevCount = "count" in prev && typeof prev.count === "number" ? prev.count : 4;
  const tbs: Tiebreaker[] = "tiebreakers" in prev ? prev.tiebreakers : ["wins", "point_diff"];
  switch (type) {
    case "top_n":
      return { type: "top_n", count: prevCount, tiebreakers: tbs };
    case "top_n_per_group":
      return {
        type: "top_n_per_group",
        groups: prev.type === "top_n_per_group" ? prev.groups : 2,
        per_group: prev.type === "top_n_per_group" ? prev.per_group : 2,
        tiebreakers: tbs,
      };
    case "winning_team":
      return { type: "winning_team" };
    case "none":
      return { type: "none" };
  }
}

function buildFillPool(type: FillPool["type"], prev: FillPool, defaultStage: number): FillPool {
  const stage_index = "stage_index" in prev ? prev.stage_index : defaultStage;
  const count = "count" in prev ? prev.count : 4;
  switch (type) {
    case "all_eliminated_from":
      return { type: "all_eliminated_from", stage_index };
    case "top_eliminated_from":
      return { type: "top_eliminated_from", stage_index, count };
    case "fresh_registrations":
      return { type: "fresh_registrations" };
  }
}

export default function Setup() {
  const { presetId } = useParams();
  const [searchParams] = useSearchParams();
  const kindParam = searchParams.get("kind");
  const navigate = useNavigate();

  const [view, setView] = useState<SetupView>(() =>
    localStorage.getItem(VIEW_KEY) === "advanced" ? "advanced" : "wizard"
  );
  const [advTab, setAdvTab] = useState<AdvancedTab>("basic");
  const [step, setStep] = useState(0);
  const [showDrawOptions, setShowDrawOptions] = useState(false);

  const [presets, setPresets] = useState<Preset[]>([]);
  const [name, setName] = useState("");
  const [mode, setMode] = useState<GameMode>("fixed_pairs");
  const [size, setSize] = useState(2);
  const [scoring, setScoring] = useState<ScoringConfig>(defaultScoring("fixed_pairs"));
  const [behavior, setBehavior] = useState<BehaviorConfig>(getBehaviorConfig(null));
  const [forecast, setForecast] = useState(8);

  const [regKind, setRegKind] = useState<RegKind>("teams");
  const [soloMode, setSoloMode] = useState<SoloMode>("rotating");
  const [hasPipeline, setHasPipeline] = useState(false);
  const [stages, setStages] = useState<StageConfig[]>(() => makeRecipe("ffa_to_2v2", 8));
  const [priorityRules, setPriorityRules] = useState<PriorityCriterion[]>([
    { type: "by_stage_importance" },
    { type: "by_round_descending" },
  ]);

  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    localStorage.setItem(VIEW_KEY, view);
  }, [view]);

  useEffect(() => {
    api.listPresets().then((list) => {
      setPresets(list);
      const p = presetId && presetId !== "custom" ? list.find((x) => x.id === presetId) ?? null : null;

      if (p) {
        setMode(p.mode);
        setSize(p.team_size);
        setScoring(normalizeScoring(p.scoring, p.mode));
        setBehavior(getBehaviorConfig({ mode: p.mode } as unknown as Tournament));
        setName(pick(p.mode, ""));
        setForecast(p.registration === "individual" ? p.team_size * 4 : 8);
        setHasPipeline(false);
        if (p.registration === "individual") {
          setRegKind("solo");
          setSoloMode(p.mode === "random_once" ? "random_once" : p.team_size === 1 ? "1v1" : "rotating");
        } else {
          setRegKind("teams");
        }
        return;
      }

      if (kindParam === "solo") {
        setRegKind("solo");
        setSoloMode("rotating");
        setHasPipeline(false);
        applyModeDefaults("rotating", 2);
      } else if (kindParam === "pipeline") {
        setRegKind("solo");
        setSoloMode("1v1");
        setHasPipeline(true);
        const initial = makeRecipe("ffa_to_2v2", 8);
        setStages(initial);
        applyModeDefaults(initial[0].format, initial[0].team_size);
      } else {
        setRegKind("teams");
        setHasPipeline(false);
        applyModeDefaults("fixed_pairs", 2);
      }
    }).catch((e) => toast.error(e instanceof Error ? e.message : String(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [presetId, kindParam]);

  const bounds = sizeBounds(mode);
  const currentScoringError = scoringError(scoring, mode);

  function applyModeDefaults(nextMode: GameMode, nextSize?: number) {
    setMode(nextMode);
    const b = sizeBounds(nextMode);
    const resolved = Math.min(b.max, Math.max(b.min, nextSize ?? size));
    setSize(resolved);
    setScoring((s) =>
      normalizeScoring(
        {
          ...s,
          allow_draws: nextMode === "knockout" ? false : nextMode === "league" ? true : s.allow_draws,
          allow_soft_draw: nextMode === "knockout" ? false : s.allow_soft_draw,
          win_points: nextMode === "knockout" || nextMode === "league" ? 3 : s.win_points,
          draw_points: nextMode === "knockout" || nextMode === "league" ? 1 : s.draw_points,
        },
        nextMode,
      ),
    );
    setBehavior((prev) => ({
      ...getBehaviorConfig({ mode: nextMode } as unknown as Tournament),
      draw_order: prev.draw_order,
    }));
    setName((p) => (p ? pick(nextMode, p) : pick(nextMode, "")));
    setForecast(nextMode === "random_once" || nextMode === "rotating" ? Math.max(8, resolved * 4) : 8);
  }

  function selectRegKind(kind: RegKind) {
    setRegKind(kind);
    if (kind === "teams") {
      const nextMode = mode === "random_once" || mode === "rotating" ? "fixed_pairs" : mode;
      const nextSize = Math.max(2, size);
      applyModeDefaults(nextMode, nextSize);
      if (hasPipeline) syncStageZero({ format: nextMode, team_size: nextSize });
    } else {
      selectSoloMode(soloMode);
    }
  }

  function selectSoloMode(sm: SoloMode) {
    setSoloMode(sm);
    if (sm === "1v1") {
      const nextMode = mode === "random_once" || mode === "rotating" ? "knockout" : mode;
      applyModeDefaults(nextMode, 1);
      if (hasPipeline) syncStageZero({ format: nextMode, team_size: 1 });
    } else if (sm === "random_once") {
      const nextSize = Math.max(2, size);
      applyModeDefaults("random_once", nextSize);
      if (hasPipeline) syncStageZero({ format: "random_once", team_size: nextSize });
    } else {
      const nextSize = Math.max(1, size);
      applyModeDefaults("rotating", nextSize);
      if (hasPipeline) syncStageZero({ format: "rotating", team_size: nextSize });
    }
  }

  function syncStageZero(patch: Partial<StageConfig>) {
    setStages((prev) => {
      if (prev.length === 0) return prev;
      return prev.map((st, idx) => (idx === 0 ? { ...st, ...patch } : st));
    });
  }

  function togglePipeline(enable: boolean) {
    setHasPipeline(enable);
    if (enable) {
      setStages((prev) => {
        const base = prev.length > 0 ? prev : makeRecipe("ffa_to_2v2", 8);
        return base.map((st, idx) =>
          idx === 0
            ? {
                ...st,
                format: mode,
                team_size: size,
                team_formation: { type: "register_all", draw_order: behavior.draw_order },
              }
            : st
        );
      });
    }
  }

  function applyRecipe(recipe: PipelineRecipe) {
    const built = makeRecipe(recipe, 8);
    setStages(built);
    const first = built[0];
    if (first.format === "rotating" || first.format === "random_once" || first.team_size === 1) {
      setRegKind("solo");
      setSoloMode(first.format === "random_once" ? "random_once" : first.team_size === 1 ? "1v1" : "rotating");
    } else {
      setRegKind("teams");
    }
    applyModeDefaults(first.format, first.team_size);
  }

  function stageQualifiers(adv?: AdvancementRule): number {
    if (!adv) return 4;
    if (adv.type === "top_n") return Math.max(1, adv.count);
    if (adv.type === "top_n_per_group") return Math.max(1, adv.groups * adv.per_group);
    return 4;
  }

  function updateStage(idx: number, patch: Partial<StageConfig>) {
    setStages((prev) => {
      const next = prev.map((st, i) => (i === idx ? { ...st, ...patch } : st));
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
              count: stageQualifiers(patch.advancement),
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
      if (idx === 0) {
        const s0 = next[0];
        if (patch.format && patch.format !== mode) setMode(patch.format);
        if (patch.team_size && patch.team_size !== size) setSize(patch.team_size);
        if (s0.team_formation.type === "register_all") {
          setBehavior((b) => ({
            ...b,
            draw_order: s0.team_formation.type === "register_all" ? s0.team_formation.draw_order : b.draw_order,
          }));
        }
      }
      return next;
    });
  }

  function moveStage(idx: number, dir: -1 | 1) {
    setStages((prev) => {
      const next = [...prev];
      const target = idx + dir;
      if (target < 0 || target >= next.length) return prev;
      [next[idx], next[target]] = [next[target], next[idx]];
      if (next[0]) {
        setMode(next[0].format);
        setSize(next[0].team_size);
      }
      return next;
    });
  }

  function goToStep(nextStep: number) {
    if (nextStep > step && (step === 1 || step === 2) && currentScoringError) {
      setError(currentScoringError);
      toast.error(currentScoringError);
      return;
    }
    setError(null);
    setStep(nextStep);
  }

  async function submit(e?: React.FormEvent) {
    e?.preventDefault();
    setError(null);
    if (!name.trim()) { setError("O nome do torneio é obrigatório."); return; }
    if (size < bounds.min || size > bounds.max) { setError(`O tamanho da equipa deve estar entre ${bounds.min} e ${bounds.max}.`); return; }
    if (currentScoringError) { setError(currentScoringError); return; }

    setBusy(true);
    try {
      const normalized = normalizeScoring(scoring, mode);
      const t = await api.createTournament({
        preset_id: presetId ?? "custom",
        name: name.trim(),
        mode,
        team_size: size,
        scoring: normalized,
        behavior,
      });

      if (hasPipeline && stages.length > 0) {
        await api.setTournamentPipeline(t.id, stages, priorityRules);
      }

      navigate(`/registration/${t.id}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  const handleBehaviorChange = (patch: BehaviorPatch) => {
    setBehavior((prev) => ({ ...prev, ...patch }));
  };

  const STEPS = [
    "1. Formato & Equipas",
    "2. Pontuação",
    "3. Vitória",
    "4. Nome & Confirmar",
  ];

  const isOpenFormat = mode === "fixed_pairs" || mode === "random_once" || mode === "rotating";
  const presetBadge = presets.find((x) => x.id === presetId)?.name;

  const pipelineEditor = (
    <div className="space-y-4">
      <div>
        <div className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] mb-2">
          Receitas rápidas (ou personaliza abaixo)
        </div>
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
          {([
            ["ffa_to_2v2", "FFA → 2v2", "Solo rotativo, depois mata-mata 2v2"],
            ["groups_to_ko", "Grupos → Final", "Liga + eliminatórias"],
            ["ffa_to_final", "FFA → 2v2 → 4v4", "Solo, meias 2v2 e final 4v4"],
            ["consolation", "Principal + Prata", "Eliminatórias + consolação"],
          ] as const).map(([rec, title, desc]) => (
            <button
              key={rec}
              type="button"
              onClick={() => applyRecipe(rec)}
              className="rounded-lg p-2.5 text-left surface-subtle hover:border-[var(--violet)] border border-[var(--border-subtle)] transition"
            >
              <div className="text-xs font-bold">{title}</div>
              <div className="text-[10px] text-[var(--text-muted)] leading-snug mt-0.5">{desc}</div>
            </button>
          ))}
        </div>
      </div>

      <div className="space-y-2.5">
        {stages.map((st, idx) => {
          const restMinutes =
            st.scheduling.conditions.find(
              (c): c is Extract<ReadinessCondition, { type: "min_minutes_elapsed" }> =>
                c.type === "min_minutes_elapsed"
            )?.minutes ?? 0;

          return (
            <div key={idx} className="rounded-xl surface-subtle p-3.5 space-y-3 border border-[var(--border-subtle)]">
              <div className="flex items-center gap-2">
                <div className="flex flex-col text-[var(--text-muted)]">
                  <button type="button" disabled={idx === 0} onClick={() => moveStage(idx, -1)} className="hover:text-[var(--text-primary)] disabled:opacity-30">
                    <ChevronUp size={13} />
                  </button>
                  <button type="button" disabled={idx === stages.length - 1} onClick={() => moveStage(idx, 1)} className="hover:text-[var(--text-primary)] disabled:opacity-30">
                    <ChevronDown size={13} />
                  </button>
                </div>
                <span className="chip shrink-0" style={{ color: "var(--violet)" }}>Fase {idx + 1}</span>
                <input
                  value={st.name}
                  onChange={(e) => updateStage(idx, { name: e.target.value })}
                  className="field flex-1 h-8 text-xs font-bold"
                />
                <button
                  type="button"
                  disabled={stages.length <= 2}
                  onClick={() => setStages((prev) => prev.filter((_, i) => i !== idx))}
                  className="w-7 h-7 rounded grid place-items-center text-[var(--text-muted)] hover:text-[var(--clay)] disabled:opacity-25"
                  title="Remover fase"
                >
                  <Trash2 size={13} />
                </button>
              </div>

              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 text-xs">
                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Formato</label>
                  <select
                    value={st.format}
                    onChange={(e) => updateStage(idx, { format: e.target.value as GameMode })}
                    className="field h-8"
                  >
                    {MODES.map((m) => (
                      <option key={m.id} value={m.id}>{m.label}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Equipa</label>
                  <input
                    type="number"
                    min={1}
                    max={11}
                    value={st.team_size}
                    onChange={(e) => updateStage(idx, { team_size: Math.max(1, Math.min(11, Number(e.target.value) || 1)) })}
                    className="field h-8"
                  />
                </div>
                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Origem Equipas</label>
                  <select
                    value={st.team_formation.type}
                    disabled={idx === 0}
                    onChange={(e) =>
                      updateStage(idx, {
                        team_formation: buildFormation(e.target.value as TeamFormationRule["type"], st.team_formation, idx, st.team_size),
                      })
                    }
                    className="field h-8 disabled:opacity-60"
                  >
                    <option value="register_all">Todos os inscritos</option>
                    <option value="promote_top_n">Apurados (Top N)</option>
                    <option value="winners_plus_fill">Vencedores + repescagem</option>
                    <option value="consolation_from_losers">Perdedores (consolação)</option>
                    <option value="manual">Manual</option>
                  </select>
                </div>
                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Quem Avança</label>
                  <select
                    value={st.advancement.type}
                    onChange={(e) =>
                      updateStage(idx, {
                        advancement: buildAdvancement(e.target.value as AdvancementRule["type"], st.advancement),
                      })
                    }
                    className="field h-8"
                  >
                    <option value="top_n">Top N geral</option>
                    <option value="top_n_per_group">Top N por grupo</option>
                    <option value="winning_team">Equipa vencedora</option>
                    <option value="none">Fim do torneio</option>
                  </select>
                </div>

                {st.team_formation.type === "promote_top_n" && (
                  <>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Da Fase</label>
                      <input
                        type="number"
                        min={1}
                        max={Math.max(1, idx)}
                        value={st.team_formation.from_stage_index + 1}
                        onChange={(e) => updateStage(idx, {
                          team_formation: { ...st.team_formation, from_stage_index: Math.max(0, (Number(e.target.value) || 1) - 1) } as TeamFormationRule,
                        })}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Vagas (N)</label>
                      <input
                        type="number"
                        min={1}
                        max={128}
                        value={st.team_formation.count}
                        onChange={(e) => updateStage(idx, {
                          team_formation: { ...st.team_formation, count: Math.max(1, Number(e.target.value) || 1) } as TeamFormationRule,
                        })}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Sorteio Fase</label>
                      <select
                        value={st.team_formation.draw_order}
                        onChange={(e) => updateStage(idx, {
                          team_formation: { ...st.team_formation, draw_order: e.target.value as DrawOrder } as TeamFormationRule,
                        })}
                        className="field h-8"
                      >
                        <option value="seeded">Cabeças de série</option>
                        <option value="shuffle">Aleatório</option>
                        <option value="pots">Potes</option>
                        <option value="arrival">Ordem ranking</option>
                      </select>
                    </div>
                  </>
                )}

                {st.team_formation.type === "winners_plus_fill" && (
                  <>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Da Fase</label>
                      <input
                        type="number"
                        min={1}
                        max={Math.max(1, stages.length)}
                        value={st.team_formation.from_stage_index + 1}
                        onChange={(e) => updateStage(idx, {
                          team_formation: { ...st.team_formation, from_stage_index: Math.max(0, (Number(e.target.value) || 1) - 1) } as TeamFormationRule,
                        })}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Alvo Equipa</label>
                      <input
                        type="number"
                        min={1}
                        max={11}
                        value={st.team_formation.target_team_size}
                        onChange={(e) => updateStage(idx, {
                          team_formation: { ...st.team_formation, target_team_size: Math.max(1, Math.min(11, Number(e.target.value) || 1)) } as TeamFormationRule,
                        })}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Preencher com</label>
                      <select
                        value={st.team_formation.fill_from.type}
                        onChange={(e) => updateStage(idx, {
                          team_formation: {
                            ...st.team_formation,
                            fill_from: buildFillPool(
                              e.target.value as FillPool["type"],
                              (st.team_formation as Extract<TeamFormationRule, { type: "winners_plus_fill" }>).fill_from,
                              Math.max(0, idx - 1)
                            ),
                          } as TeamFormationRule,
                        })}
                        className="field h-8"
                      >
                        <option value="all_eliminated_from">Eliminados fase anterior</option>
                        <option value="top_eliminated_from">Top eliminados</option>
                        <option value="fresh_registrations">Novos inscritos</option>
                      </select>
                    </div>
                    {st.team_formation.fill_from.type === "top_eliminated_from" && (
                      <div>
                        <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Qtd. Eliminados</label>
                        <input
                          type="number"
                          min={1}
                          max={128}
                          value={st.team_formation.fill_from.count}
                          onChange={(e) => {
                            const count = Math.max(1, Number(e.target.value) || 1);
                            const prevFill = (st.team_formation as Extract<TeamFormationRule, { type: "winners_plus_fill" }>).fill_from;
                            if (prevFill.type === "top_eliminated_from") {
                              updateStage(idx, {
                                team_formation: {
                                  ...st.team_formation,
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

                {st.team_formation.type === "consolation_from_losers" && (
                  <>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Da Fase</label>
                      <input
                        type="number"
                        min={1}
                        max={Math.max(1, stages.length)}
                        value={st.team_formation.from_stage_index + 1}
                        onChange={(e) => updateStage(idx, {
                          team_formation: { ...st.team_formation, from_stage_index: Math.max(0, (Number(e.target.value) || 1) - 1) } as TeamFormationRule,
                        })}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Limite Perdedores</label>
                      <input
                        type="number"
                        min={1}
                        max={128}
                        placeholder="Todos"
                        value={st.team_formation.count ?? ""}
                        onChange={(e) => {
                          const raw = e.target.value;
                          const count = raw === "" ? undefined : Math.max(1, Number(raw) || 1);
                          updateStage(idx, {
                            team_formation: { ...st.team_formation, count } as TeamFormationRule,
                          });
                        }}
                        className="field h-8"
                      />
                    </div>
                  </>
                )}

                {st.advancement.type === "top_n" && (
                  <div>
                    <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Apurados (Top N)</label>
                    <input
                      type="number"
                      min={1}
                      max={128}
                      value={st.advancement.count}
                      onChange={(e) => updateStage(idx, {
                        advancement: { ...st.advancement, count: Math.max(1, Number(e.target.value) || 1) } as AdvancementRule,
                      })}
                      className="field h-8"
                    />
                  </div>
                )}

                {st.advancement.type === "top_n_per_group" && (
                  <>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Grupos</label>
                      <input
                        type="number"
                        min={2}
                        max={32}
                        value={st.advancement.groups}
                        onChange={(e) => updateStage(idx, {
                          advancement: { ...st.advancement, groups: Math.max(2, Number(e.target.value) || 2) } as AdvancementRule,
                        })}
                        className="field h-8"
                      />
                    </div>
                    <div>
                      <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Apurados / Grupo</label>
                      <input
                        type="number"
                        min={1}
                        max={16}
                        value={st.advancement.per_group}
                        onChange={(e) => updateStage(idx, {
                          advancement: { ...st.advancement, per_group: Math.max(1, Number(e.target.value) || 1) } as AdvancementRule,
                        })}
                        className="field h-8"
                      />
                    </div>
                  </>
                )}

                <div>
                  <label className="text-[10px] font-mono uppercase text-[var(--text-muted)] block mb-1">Descanso (min)</label>
                  <input
                    type="number"
                    min={0}
                    max={120}
                    value={restMinutes}
                    onChange={(e) => {
                      const mins = Math.max(0, Number(e.target.value) || 0);
                      const others = st.scheduling.conditions.filter((c) => c.type !== "min_minutes_elapsed");
                      const conditions: ReadinessCondition[] =
                        mins > 0 ? [...others, { type: "min_minutes_elapsed", minutes: mins }] : others;
                      updateStage(idx, {
                        scheduling: { ...st.scheduling, conditions, enabled: conditions.length > 0 },
                      });
                    }}
                    className="field h-8"
                  />
                </div>
              </div>

              {"tiebreakers" in st.advancement && (
                <details className="pt-2 border-t border-[var(--border-subtle)]">
                  <summary className="text-[10px] font-mono uppercase text-[var(--text-muted)] cursor-pointer select-none">
                    Critérios de desempate ({st.advancement.tiebreakers.length})
                  </summary>
                  <div className="flex items-center gap-1.5 flex-wrap mt-2">
                    {ALL_TIEBREAKERS.map((tb) => {
                      const currentTbs = "tiebreakers" in st.advancement ? st.advancement.tiebreakers : [];
                      const active = currentTbs.includes(tb.id);
                      return (
                        <button
                          key={tb.id}
                          type="button"
                          onClick={() => {
                            const nextTbs = active
                              ? currentTbs.filter((x) => x !== tb.id)
                              : [...currentTbs, tb.id];
                            updateStage(idx, {
                              advancement: { ...st.advancement, tiebreakers: nextTbs.length ? nextTbs : ["wins"] } as AdvancementRule,
                            });
                          }}
                          className="h-6 px-2 rounded text-[10px] font-semibold border transition"
                          style={{
                            background: active ? "color-mix(in oklab, var(--violet) 16%, transparent)" : "var(--bg-surface)",
                            color: active ? "var(--violet)" : "var(--text-muted)",
                            borderColor: active ? "var(--violet)" : "var(--border-subtle)",
                          }}
                        >
                          {tb.label}
                        </button>
                      );
                    })}
                  </div>
                </details>
              )}
            </div>
          );
        })}
      </div>

      <div className="flex items-center justify-between gap-2 flex-wrap">
        <button
          type="button"
          onClick={() =>
            setStages((prev) => {
              const lastStage = prev[prev.length - 1];
              const count = stageQualifiers(lastStage?.advancement);
              return [
                ...prev,
                {
                  name: `Fase ${prev.length + 1}`,
                  format: "knockout",
                  team_size: lastStage?.team_size ?? size,
                  team_formation: {
                    type: "promote_top_n",
                    from_stage_index: Math.max(0, prev.length - 1),
                    count,
                    tiebreakers: ["wins", "point_diff"],
                    draw_order: "seeded",
                  },
                  advancement: { type: "winning_team" },
                  scheduling: { conditions: [], logic: "all", enabled: false },
                  match_priority: Math.max(0, 100 - prev.length * 40),
                },
              ];
            })
          }
          className="btn h-8 text-xs"
        >
          <Plus size={13} /> Adicionar fase
        </button>

        <div className="flex items-center gap-1.5 flex-wrap">
          <span className="text-[10px] font-mono uppercase text-[var(--text-muted)]">Prioridade mesas:</span>
          {PRIORITY_OPTIONS.map((opt) => {
            const on = priorityRules.some((r) => r.type === opt.id);
            return (
              <button
                key={opt.id}
                type="button"
                onClick={() =>
                  setPriorityRules((prev) =>
                    on ? prev.filter((r) => r.type !== opt.id) : [...prev, { type: opt.id }]
                  )
                }
                className="h-6 px-2 rounded text-[10px] font-semibold border transition"
                style={{
                  background: on ? "color-mix(in oklab, var(--brass) 16%, transparent)" : "var(--bg-subtle)",
                  color: on ? "var(--brass)" : "var(--text-muted)",
                  borderColor: on ? "var(--brass)" : "var(--border-subtle)",
                }}
              >
                {opt.label}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );

  return (
    <AppShell
      wide
      title={presetBadge ? `Configurar · ${presetBadge}` : "Configurar Torneio"}
      subtitle={
        view === "wizard"
          ? `Passo ${step + 1} de ${STEPS.length} · ${STEPS[step].replace(/^\d+\.\s*/, "")}`
          : "Vista completa por secções"
      }
      showBack
      backTo="/new-tournament"
      actions={
        <div className="seg">
          <button type="button" className="seg-item px-3 whitespace-nowrap" data-on={view === "wizard"} onClick={() => setView("wizard")}>
            <Sparkles size={13} /> Assistente
          </button>
          <button type="button" className="seg-item px-3 whitespace-nowrap" data-on={view === "advanced"} onClick={() => setView("advanced")}>
            <Sliders size={13} /> Completo
          </button>
        </div>
      }
    >
      {view === "wizard" ? (
        <div className="max-w-3xl mx-auto space-y-5">
          <div className="grid grid-cols-2 sm:grid-cols-4 gap-1.5">
            {STEPS.map((label, i) => {
              const active = i === step;
              const done = i < step;
              return (
                <button
                  key={label}
                  type="button"
                  onClick={() => goToStep(i)}
                  className="rounded-lg px-3 py-2 text-left border transition"
                  style={{
                    background: active ? "color-mix(in oklab, var(--felt) 14%, var(--bg-surface))" : "var(--bg-surface)",
                    borderColor: active ? "var(--felt)" : done ? "color-mix(in oklab, var(--felt) 40%, var(--border-subtle))" : "var(--border-subtle)",
                  }}
                >
                  <div className="flex items-center justify-between text-[11px] font-bold">
                    <span className="truncate">{label}</span>
                    {done && <Check size={12} style={{ color: "var(--felt)" }} className="shrink-0" />}
                  </div>
                </button>
              );
            })}
          </div>

          {step === 0 && (
            <section className="surface-card rounded-xl p-6 space-y-5 animate-rise">
              <div>
                <h2 className="text-lg font-black tracking-tight">Participantes e Estrutura</h2>
                <p className="text-xs text-[var(--text-secondary)] mt-0.5">
                  Define quem joga e o formato do torneio.
                </p>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <ChoiceCard
                  selected={regKind === "teams"}
                  onClick={() => selectRegKind("teams")}
                  icon={<Users size={20} />}
                  title="Equipas formadas"
                  desc="Duplas, trios ou equipas completas que jogam juntas."
                  hue="var(--felt)"
                />
                <ChoiceCard
                  selected={regKind === "solo"}
                  onClick={() => selectRegKind("solo")}
                  icon={<User size={20} />}
                  title="Pessoas individuais"
                  desc="1v1 ou equipas formadas/rodadas pelo sistema."
                  hue="var(--azure)"
                />
              </div>

              {regKind === "solo" && (
                <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                  {([
                    ["1v1", "1v1 (Individual)", "Duelos 1 contra 1."],
                    ["random_once", "Sorteadas no início", "Forma equipas uma vez."],
                    ["rotating", "Rotativo (FFA)", "Troca parceiros a cada ronda."],
                  ] as const).map(([sm, title, desc]) => (
                    <MiniChoice
                      key={sm}
                      selected={soloMode === sm}
                      onClick={() => selectSoloMode(sm)}
                      title={title}
                      desc={desc}
                    />
                  ))}
                </div>
              )}

              {(regKind === "teams" || soloMode !== "1v1") && (
                <div className="flex items-center justify-between gap-3 flex-wrap pt-2 border-t border-[var(--border-subtle)]">
                  <span className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)]">
                    Pessoas por equipa
                  </span>
                  <div className="flex items-center gap-1.5 flex-wrap">
                    {[1, 2, 3, 4, 5, 7, 11].filter((n) => n >= bounds.min && n <= bounds.max).map((n) => (
                      <button
                        key={n}
                        type="button"
                        onClick={() => {
                          setSize(n);
                          if (hasPipeline) syncStageZero({ team_size: n });
                        }}
                        className="h-8 px-3 rounded-md font-mono text-xs font-black border transition"
                        style={{
                          background: size === n ? modeMeta(mode).hue : "var(--bg-subtle)",
                          color: size === n ? "#fff" : "var(--text-primary)",
                          borderColor: size === n ? modeMeta(mode).hue : "var(--border-subtle)",
                        }}
                      >
                        {n}v{n}
                      </button>
                    ))}
                  </div>
                </div>
              )}

              <div className="pt-3 border-t border-[var(--border-subtle)] space-y-3">
                <div className="flex items-center justify-between gap-2 flex-wrap">
                  <span className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)]">
                    Estrutura do torneio
                  </span>
                  <div className="seg">
                    <button type="button" className="seg-item px-3" data-on={!hasPipeline} onClick={() => togglePipeline(false)}>
                      <Trophy size={12} /> Fase única
                    </button>
                    <button type="button" className="seg-item px-3" data-on={hasPipeline} onClick={() => togglePipeline(true)}>
                      <Layers size={12} /> Várias fases
                    </button>
                  </div>
                </div>

                {!hasPipeline ? (
                  <>
                    {(regKind === "teams" || soloMode === "1v1") && (
                      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                        {([
                          ["knockout", "Eliminatórias", "Mata-mata até à final."],
                          ["league", "Liga", "Todos contra todos."],
                          ["fixed_pairs", "Rondas abertas", "Emparelhamento contínuo."],
                        ] as const).map(([m, title, desc]) => (
                          <MiniChoice
                            key={m}
                            selected={mode === m}
                            onClick={() => applyModeDefaults(m, regKind === "solo" ? 1 : size)}
                            title={title}
                            desc={desc}
                          />
                        ))}
                      </div>
                    )}

                    {isOpenFormat && (
                      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 pt-1">
                        {([
                          ["level", "Por Nível", "Desempenho próximo."],
                          ["random", "Aleatório", "Sorteio livre."],
                          ["mexicano", "Mexicano", "1º+4º vs 2º+3º."],
                          ["americano", "Americano", "Maximiza novidade."],
                        ] as const).map(([p, title, desc]) => (
                          <MiniChoice
                            key={p}
                            selected={behavior.pairing === p}
                            onClick={() => setBehavior((b) => ({ ...b, pairing: p as Pairing }))}
                            title={title}
                            desc={desc}
                          />
                        ))}
                      </div>
                    )}
                  </>
                ) : (
                  pipelineEditor
                )}
              </div>

              <div className="pt-2 border-t border-[var(--border-subtle)]">
                <button
                  type="button"
                  onClick={() => setShowDrawOptions((v) => !v)}
                  className="text-xs font-semibold text-[var(--text-secondary)] hover:text-[var(--text-primary)] flex items-center gap-1.5"
                >
                  <ChevronRight size={14} className={`transition-transform ${showDrawOptions ? "rotate-90" : ""}`} />
                  Opções de sorteio e rondas ({behavior.draw_order} · {behavior.bye_grants_win ? "bye dá vitória" : "bye neutro"})
                </button>

                {showDrawOptions && (
                  <div className="mt-3 space-y-3 animate-rise">
                    <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                      {([
                        ["shuffle", "Aleatório", "Baralha inscritos."],
                        ["arrival", "Chegada", "Ordem de entrada."],
                        ["pots", "Por Potes", "Equilibra por pote."],
                        ["seeded", "Cabeças série", "Separa os mais fortes."],
                      ] as const).map(([ord, title, desc]) => (
                        <MiniChoice
                          key={ord}
                          selected={behavior.draw_order === ord}
                          onClick={() => {
                            setBehavior((b) => ({ ...b, draw_order: ord }));
                            if (hasPipeline && stages[0]?.team_formation.type === "register_all") {
                              syncStageZero({ team_formation: { type: "register_all", draw_order: ord } });
                            }
                          }}
                          title={title}
                          desc={desc}
                        />
                      ))}
                    </div>

                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      {soloMode === "rotating" && regKind === "solo" && (
                        <ToggleRow
                          title="Repetir parceiros"
                          desc="Permite voltar a fazer dupla"
                          checked={behavior.repeat_partners}
                          onChange={(v) => setBehavior((b) => ({ ...b, repeat_partners: v }))}
                        />
                      )}
                      {isOpenFormat && (
                        <ToggleRow
                          title="Repetir adversários"
                          desc="Permite repetir confrontos"
                          checked={behavior.repeat_opponents}
                          onChange={(v) => setBehavior((b) => ({ ...b, repeat_opponents: v }))}
                        />
                      )}
                      <ToggleRow
                        title="Bye dá vitória"
                        desc="Equipa isenta soma 1 vitória (1:0)"
                        checked={behavior.bye_grants_win}
                        onChange={(v) => setBehavior((b) => ({ ...b, bye_grants_win: v }))}
                      />
                      <ToggleRow
                        title="Inscrições tardias"
                        desc="Entrar depois de arrancar"
                        checked={behavior.late_registration}
                        onChange={(v) => setBehavior((b) => ({ ...b, late_registration: v }))}
                      />
                      <ToggleRow
                        title="Reverter qualquer ronda"
                        desc="Corrigir rondas antigas"
                        checked={behavior.revert_any_round}
                        onChange={(v) => setBehavior((b) => ({ ...b, revert_any_round: v }))}
                      />
                      {isOpenFormat && !behavior.repeat_opponents && (
                        <div className="surface-subtle rounded-lg px-3.5 py-2 flex items-center justify-between gap-2">
                          <span className="text-xs font-semibold">Espera desforras:</span>
                          <select
                            value={behavior.rematch_cooldown}
                            onChange={(e) => setBehavior((b) => ({ ...b, rematch_cooldown: Number(e.target.value) }))}
                            className="field h-8 w-auto text-xs"
                          >
                            <option value={0}>Evitar sempre</option>
                            <option value={1}>1 ronda</option>
                            <option value={2}>2 rondas</option>
                            <option value={3}>3 rondas</option>
                          </select>
                        </div>
                      )}
                    </div>
                  </div>
                )}
              </div>
            </section>
          )}

          {step === 1 && (
            <section className="surface-card rounded-xl p-6 space-y-5 animate-rise">
              <div>
                <h2 className="text-lg font-black tracking-tight">Pontuação de cada partida</h2>
                <p className="text-xs text-[var(--text-secondary)] mt-0.5">
                  Escolhe um modelo pronto ou personaliza alvo, vantagem mínima, teto de pontos e empates.
                </p>
              </div>
              <ScoringPanel value={scoring} onChange={setScoring} mode={mode} teamSize={size} sections="match" />
              {currentScoringError && (
                <div
                  className="rounded-lg p-3 text-xs flex items-start gap-2"
                  style={{ background: "color-mix(in oklab, var(--clay) 12%, transparent)", border: "1px solid color-mix(in oklab, var(--clay) 30%, transparent)" }}
                >
                  <AlertTriangle size={15} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
                  <span>{currentScoringError}</span>
                </div>
              )}
            </section>
          )}

          {step === 2 && (
            <section className="surface-card rounded-xl p-6 space-y-5 animate-rise">
              <div>
                <h2 className="text-lg font-black tracking-tight">Condição de vitória & Tabela</h2>
                <p className="text-xs text-[var(--text-secondary)] mt-0.5">
                  Define quanto vale cada resultado e quando o torneio termina.
                </p>
              </div>

              {mode === "knockout" ? (
                <div
                  className="rounded-xl p-4 flex items-center gap-3"
                  style={{ background: "color-mix(in oklab, var(--brass) 12%, transparent)", border: "1px solid color-mix(in oklab, var(--brass) 32%, transparent)" }}
                >
                  <Trophy size={22} style={{ color: "var(--brass)" }} />
                  <div>
                    <div className="text-sm font-bold">Eliminação direta</div>
                    <div className="text-xs text-[var(--text-secondary)]">
                      Quem perde sai do quadro. O vencedor da final conquista {hasPipeline ? "esta fase" : "o torneio"}.
                    </div>
                  </div>
                </div>
              ) : (
                <>
                  {isOpenFormat && (
                    <div className="space-y-3">
                      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
                        {([
                          ["wins", "Meta de vitórias", "Primeiro a chegar a X vitórias vence."],
                          ["points", "Meta de pontos", "Primeiro a acumular X pontos vence."],
                          ["rounds", "Rondas fixas", "Disputa-se X rondas no total."],
                        ] as const).map(([v, title, desc]) => (
                          <MiniChoice
                            key={v}
                            selected={scoring.victory === v}
                            onClick={() => setScoring((s) => normalizeScoring({ ...s, victory: v }, mode))}
                            title={title}
                            desc={desc}
                          />
                        ))}
                      </div>

                      <div className="flex items-center justify-between surface-subtle rounded-lg px-4 py-3 flex-wrap gap-2">
                        <span className="text-xs font-bold flex items-center gap-2">
                          <Target size={14} style={{ color: "var(--felt)" }} />
                          {scoring.victory === "wins"
                            ? "Vitórias para vencer:"
                            : scoring.victory === "points"
                            ? "Pontos para vencer:"
                            : "Total de rondas:"}
                        </span>
                        <div className="flex items-center gap-1.5 flex-wrap">
                          {[3, 5, 7, 10, 15].map((n) => (
                            <button
                              key={n}
                              type="button"
                              onClick={() => setScoring((s) => normalizeScoring({ ...s, target_wins: n }, mode))}
                              className="h-8 px-3 rounded font-mono text-xs font-bold border transition"
                              style={{
                                background: scoring.target_wins === n ? "var(--felt)" : "var(--bg-surface)",
                                color: scoring.target_wins === n ? "#fff" : "var(--text-secondary)",
                                borderColor: scoring.target_wins === n ? "var(--felt)" : "var(--border-subtle)",
                              }}
                            >
                              {n}
                            </button>
                          ))}
                          <input
                            type="number"
                            min={1}
                            max={999}
                            value={scoring.target_wins}
                            onChange={(e) => setScoring((s) => normalizeScoring({ ...s, target_wins: Math.max(1, Number(e.target.value) || 1) }, mode))}
                            className="field h-8 w-16 font-mono text-xs text-center"
                          />
                        </div>
                      </div>
                    </div>
                  )}

                  <div className="space-y-3 pt-2 border-t border-[var(--border-subtle)]">
                    <div className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)]">
                      Pontos na classificação (Vitória / Empate / Derrota)
                    </div>
                    <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                      {([
                        [3, 1, 0, "Clássico (3 / 1 / 0)", "Padrão de liga"],
                        [2, 1, 0, "Tradicional (2 / 1 / 0)", "Vitória vale o dobro"],
                        [1, 0, 0, "Simples (1 / 0 / 0)", "Conta apenas vitórias"],
                      ] as const).map(([w, d, l, title, desc]) => (
                        <MiniChoice
                          key={title}
                          selected={scoring.win_points === w && scoring.draw_points === d && scoring.loss_points === l}
                          onClick={() => setScoring((s) => normalizeScoring({ ...s, win_points: w, draw_points: d, loss_points: l }, mode))}
                          title={title}
                          desc={desc}
                        />
                      ))}
                    </div>
                    <div className="grid grid-cols-3 gap-2">
                      <NumBox label="Vitória" value={scoring.win_points} onChange={(v) => setScoring((s) => normalizeScoring({ ...s, win_points: v }, mode))} />
                      <NumBox label="Empate" value={scoring.draw_points} onChange={(v) => setScoring((s) => normalizeScoring({ ...s, draw_points: v }, mode))} />
                      <NumBox label="Derrota" value={scoring.loss_points} onChange={(v) => setScoring((s) => normalizeScoring({ ...s, loss_points: v }, mode))} />
                    </div>
                  </div>
                </>
              )}

              {currentScoringError && (
                <div
                  className="rounded-lg p-3 text-xs flex items-start gap-2"
                  style={{ background: "color-mix(in oklab, var(--clay) 12%, transparent)", border: "1px solid color-mix(in oklab, var(--clay) 30%, transparent)" }}
                >
                  <AlertTriangle size={15} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
                  <span>{currentScoringError}</span>
                </div>
              )}
            </section>
          )}

          {step === 3 && (
            <section className="surface-card rounded-xl p-6 space-y-5 animate-rise">
              <div>
                <h2 className="text-lg font-black tracking-tight">Nome e confirmação</h2>
                <p className="text-xs text-[var(--text-secondary)] mt-0.5">
                  Revê as definições (clica em qualquer bloco para editar) e cria o torneio.
                </p>
              </div>

              <div>
                <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">
                  Nome do Torneio
                </label>
                <div className="flex gap-2">
                  <input
                    autoFocus
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="Ex.: Taça do Balcão"
                    className="field flex-1 h-12 text-base font-bold"
                  />
                  <button type="button" onClick={() => setName((p) => pick(mode, p))} className="btn h-12 px-3.5" title="Gerar nome aleatório">
                    <Dices size={17} />
                  </button>
                  <button type="button" onClick={() => setName("")} className="btn h-12 px-3.5" title="Limpar">
                    ✕
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5 text-xs">
                <ReceiptCard
                  label="1. Formato & Equipas"
                  value={hasPipeline ? `Pipeline (${stages.length} fases)` : `${modeMeta(mode).label} · ${size}v${size}`}
                  sub={regKind === "teams" ? "Equipas formadas" : `Individuais (${soloMode})`}
                  onClick={() => goToStep(0)}
                />
                <ReceiptCard
                  label="2. Pontuação"
                  value={rulerLabel(scoring)}
                  sub={[
                    scoring.min_lead && scoring.min_lead >= 2 ? `dif. mín. ${scoring.min_lead}` : null,
                    scoring.point_cap ? `teto ${scoring.point_cap}` : null,
                    scoring.allow_draws && mode !== "knockout" ? "Com empates" : scoring.allow_soft_draw && mode !== "knockout" ? "Soft Draw admin" : "Sem empates",
                  ].filter(Boolean).join(" · ")}
                  onClick={() => goToStep(1)}
                />
                <ReceiptCard
                  label="3. Vitória"
                  value={victoryLabel(scoring, mode)}
                  sub={`Tabela: ${scoring.win_points}V / ${scoring.draw_points}E / ${scoring.loss_points}D`}
                  onClick={() => goToStep(2)}
                />
              </div>

              {(error || currentScoringError) && (
                <div
                  className="rounded-lg p-3 text-xs flex items-start gap-2"
                  style={{ background: "color-mix(in oklab, var(--clay) 12%, transparent)", border: "1px solid color-mix(in oklab, var(--clay) 30%, transparent)" }}
                >
                  <AlertTriangle size={15} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
                  <span>{error ?? currentScoringError}</span>
                </div>
              )}
            </section>
          )}

          <div className="flex items-center justify-between gap-3">
            <button
              type="button"
              disabled={step === 0}
              onClick={() => goToStep(Math.max(0, step - 1))}
              className="btn h-11 px-4 disabled:opacity-30"
            >
              <ArrowLeft size={15} /> Anterior
            </button>

            <button
              type="button"
              onClick={() => setView("advanced")}
              className="text-xs font-semibold text-[var(--text-muted)] hover:text-[var(--text-primary)] transition hidden sm:inline"
            >
              Ver vista completa →
            </button>

            {step < 3 ? (
              <button
                type="button"
                onClick={() => goToStep(Math.min(3, step + 1))}
                className="btn btn-solid h-11 px-5"
              >
                Continuar <ArrowRight size={15} />
              </button>
            ) : (
              <button
                type="button"
                disabled={!name.trim() || busy || Boolean(currentScoringError)}
                onClick={() => submit()}
                className="btn btn-go h-11 px-6 font-bold"
              >
                {busy ? <Loader2 size={16} className="animate-spin" /> : <ArrowRight size={16} />}
                {busy ? "A criar…" : "Criar Torneio e Inscrever"}
              </button>
            )}
          </div>
        </div>
      ) : (
        <form onSubmit={submit} className="grid grid-cols-1 xl:grid-cols-[1fr_340px] gap-6 items-start">
          <div className="space-y-4 min-w-0">
            <div className="flex items-center gap-1.5 overflow-x-auto pb-1">
              {([
                ["basic", "Básico & Formato"],
                ["scoring", "Pontuação"],
                ["behavior", "Sorteio & Regras"],
                ["pipeline", hasPipeline ? `Fases (${stages.length})` : "Multi-Fases"],
              ] as const).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => setAdvTab(id)}
                  className="h-9 px-3.5 rounded-lg text-xs font-bold border transition whitespace-nowrap"
                  style={{
                    background: advTab === id ? "var(--text-primary)" : "var(--bg-surface)",
                    color: advTab === id ? "var(--bg-surface)" : "var(--text-secondary)",
                    borderColor: advTab === id ? "var(--text-primary)" : "var(--border-subtle)",
                  }}
                >
                  {label}
                </button>
              ))}
            </div>

            {advTab === "basic" && (
              <section className="surface-card rounded-xl p-5 space-y-5 animate-rise">
                <div>
                  <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">Nome do Torneio</label>
                  <div className="flex gap-2">
                    <input
                      autoFocus
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      placeholder="Ex.: Taça do Balcão"
                      className="field flex-1 h-11 text-base font-bold"
                    />
                    <button type="button" onClick={() => setName((p) => pick(mode, p))} className="btn h-11 px-3" title="Gerar nome aleatório">
                      <Dices size={16} />
                    </button>
                    <button type="button" onClick={() => setName("")} className="btn h-11 px-3" title="Limpar">
                      ✕
                    </button>
                  </div>
                </div>
                <div>
                  <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">Formato de Jogo</label>
                  <ModePicker
                    value={mode}
                    teamSize={size}
                    participants={forecast}
                    scoring={scoring}
                    onChange={(m) => applyModeDefaults(m)}
                  />
                </div>
                <div className="flex items-center justify-between gap-3 pt-2 border-t border-[var(--border-subtle)] flex-wrap">
                  <span className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)]">
                    Tamanho da Equipa
                  </span>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      disabled={size <= bounds.min}
                      onClick={() => setSize((v) => Math.max(bounds.min, v - 1))}
                      className="btn w-9 h-9 px-0 text-base"
                    >
                      −
                    </button>
                    <span className="font-mono text-lg font-black w-14 text-center tabular-nums" style={{ color: modeMeta(mode).hue }}>
                      {size}v{size}
                    </span>
                    <button
                      type="button"
                      disabled={size >= bounds.max}
                      onClick={() => setSize((v) => Math.min(bounds.max, v + 1))}
                      className="btn w-9 h-9 px-0 text-base"
                    >
                      +
                    </button>
                  </div>
                </div>
              </section>
            )}

            {advTab === "scoring" && (
              <section className="surface-card rounded-xl p-5 animate-rise">
                <ScoringPanel value={scoring} onChange={setScoring} mode={mode} teamSize={size} />
              </section>
            )}

            {advTab === "behavior" && (
              <section className="surface-card rounded-xl p-5 animate-rise">
                <AdvancedBehaviorPanel value={behavior} onChange={handleBehaviorChange} mode={mode} bare />
              </section>
            )}

            {advTab === "pipeline" && (
              <section className="surface-card rounded-xl p-5 space-y-4 animate-rise">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="text-sm font-bold">Torneio Multi-Fases (Pipeline)</div>
                    <p className="text-xs text-[var(--text-muted)]">
                      Combina qualificatórias, grupos e eliminatórias numa sequência automática.
                    </p>
                  </div>
                  <button
                    type="button"
                    className="switch shrink-0"
                    data-on={hasPipeline}
                    aria-pressed={hasPipeline}
                    aria-label="Ativar pipeline multi-fases"
                    onClick={() => togglePipeline(!hasPipeline)}
                  />
                </div>
                {hasPipeline && pipelineEditor}
              </section>
            )}
          </div>

          <div className="space-y-4 xl:sticky xl:top-20">
            <FormatSimulator
              mode={mode}
              teamSize={size}
              targetWins={scoring.target_wins}
              participants={forecast}
              onParticipants={setForecast}
            />
            <ModePlaybook
              mode={mode}
              teamSize={size}
              participants={forecast}
              scoring={scoring}
              compact
            />
            {(error || currentScoringError) && (
              <div
                className="rounded-lg p-3 text-[11px] leading-snug flex items-start gap-2"
                style={{ background: "color-mix(in oklab, var(--clay) 12%, transparent)", border: "1px solid color-mix(in oklab, var(--clay) 30%, transparent)", color: "var(--text-secondary)" }}
              >
                <AlertTriangle size={14} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
                <span>{error ?? currentScoringError}</span>
              </div>
            )}
            <button
              type="submit"
              disabled={!name.trim() || busy || Boolean(currentScoringError)}
              className="btn btn-go w-full h-11 text-sm font-bold"
            >
              {busy ? <Loader2 size={16} className="animate-spin" /> : <ArrowRight size={16} />}
              {busy ? "A criar…" : "Criar Torneio e Inscrever"}
            </button>
          </div>
        </form>
      )}
    </AppShell>
  );
}

function ChoiceCard({ selected, onClick, icon, title, desc, hue }: {
  selected: boolean; onClick: () => void; icon: React.ReactNode; title: string; desc: string; hue: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="rounded-xl p-4 text-left border transition flex flex-col gap-2.5"
      style={{
        background: selected ? `color-mix(in oklab, ${hue} 12%, var(--bg-surface))` : "var(--bg-subtle)",
        borderColor: selected ? hue : "var(--border-subtle)",
      }}
    >
      <span
        className="w-9 h-9 rounded-lg grid place-items-center"
        style={{ background: `color-mix(in oklab, ${hue} 18%, transparent)`, color: hue }}
      >
        {icon}
      </span>
      <div>
        <div className="text-sm font-bold">{title}</div>
        <div className="text-[11px] text-[var(--text-secondary)] leading-snug mt-0.5">{desc}</div>
      </div>
    </button>
  );
}

function MiniChoice({ selected, onClick, title, desc }: {
  selected: boolean; onClick: () => void; title: string; desc: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="rounded-lg p-3 text-left border transition"
      style={{
        background: selected ? "color-mix(in oklab, var(--felt) 12%, var(--bg-surface))" : "var(--bg-subtle)",
        borderColor: selected ? "var(--felt)" : "var(--border-subtle)",
      }}
    >
      <div className="text-xs font-bold">{title}</div>
      <div className="text-[11px] text-[var(--text-muted)] leading-snug mt-0.5">{desc}</div>
    </button>
  );
}

function ToggleRow({ title, desc, checked, onChange }: {
  title: string; desc: string; checked: boolean; onChange: (v: boolean) => void;
}) {
  return (
    <label className="flex items-center justify-between gap-3 surface-subtle rounded-lg px-3.5 py-2.5 cursor-pointer">
      <div className="min-w-0">
        <div className="text-xs font-bold">{title}</div>
        <div className="text-[10px] text-[var(--text-muted)] leading-snug">{desc}</div>
      </div>
      <input
        type="checkbox"
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
        className="w-4 h-4 accent-[var(--felt)] shrink-0"
      />
    </label>
  );
}

function NumBox({ label, value, onChange }: { label: string; value: number; onChange: (v: number) => void }) {
  return (
    <div className="surface-subtle rounded-lg px-3 py-2 flex items-center justify-between gap-2">
      <span className="text-[11px] font-semibold text-[var(--text-secondary)]">{label}</span>
      <input
        type="number"
        min={0}
        max={99}
        value={value}
        onChange={(e) => onChange(Math.max(0, Math.min(99, Number(e.target.value) || 0)))}
        className="field h-7 w-14 font-mono text-xs text-center tabular-nums"
      />
    </div>
  );
}

function ReceiptCard({ label, value, sub, onClick }: {
  label: string; value: string; sub: string; onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="surface-subtle rounded-lg p-3.5 text-left hover:border-[var(--border-strong)] border border-[var(--border-subtle)] transition"
    >
      <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">{label}</div>
      <div className="text-sm font-bold truncate mt-0.5">{value}</div>
      <div className="text-[11px] text-[var(--text-secondary)] truncate mt-0.5">{sub}</div>
    </button>
  );
}
