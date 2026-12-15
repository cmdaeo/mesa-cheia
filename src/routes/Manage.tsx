import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import {
  Settings2, Users, ShieldAlert, Search, Plus, Trash2, Pencil, X, Check,
  ClipboardPaste, Minus, Save, RotateCcw, AlertTriangle, Undo2,
  ArrowLeft, ArrowRight, Zap, Loader2, Layers, UserPlus, UserX, HeartHandshake,
  Table2, Sliders,
} from "lucide-react";
import { api } from "../lib/api";
import {
  getBehaviorConfig,
  getTournamentConfig,
  type BehaviorConfig, type GameMode, type Match, type Player,
  type PriorityCriterion, type ResetLevel, type ScoringConfig, type StageConfig,
  type TeamView, type Tournament, type TournamentPatch, type UpdatePlan,
} from "../lib/types";
import {
  formatDate, gamesPlayed, isClosed, isIndividual, modeMeta,
  sizeBounds, teamLabel, TOURNAMENT_STATUS,
} from "../lib/domain";
import {
  defaultScoring, describeScoringPatch, normalizeScoring, rulerChanged,
  rulerLabel, scoringError, scoringPatch, victoryLabel,
} from "../lib/scoring";
import AppShell from "../components/AppShell";
import ModePicker from "../components/ModePicker";
import FormatSimulator from "../components/FormatSimulator";
import ScoringPanel from "../components/ScoringPanel";
import AdvancedBehaviorPanel from "../components/AdvancedBehaviorPanel";
import TableManager from "../components/TableManager";
import PipelineBuilder from "../components/PipelineBuilder";
import PlayerPreferencesDrawer from "../components/PlayerPreferencesDrawer";
import { PromptModal } from "../components/ConfirmDialog";
import { toast } from "../lib/toast";
import { useAuth } from "../lib/auth";

type ManageTab = "roster" | "tables" | "rules" | "advanced";
type SortKey = "seed" | "name" | "wins" | "games" | "members";
type FilterKey = "all" | "complete" | "short" | "named";
interface ViewPrefs { q: string; sort: SortKey; filter: FilterKey }

const prefsKey = (tid: number) => `mc.manage.view.${tid}`;
const loadPrefs = (tid: number): ViewPrefs => {
  try {
    const raw = localStorage.getItem(prefsKey(tid));
    if (raw) return { q: "", sort: "seed", filter: "all", ...(JSON.parse(raw) as Partial<ViewPrefs>) };
  } catch { /* ignora */ }
  return { q: "", sort: "seed", filter: "all" };
};

const ATTN_CSS = `
@keyframes mcAttn {
  0%, 100% { box-shadow: 0 0 0 0 color-mix(in oklab, var(--brass) 62%, transparent); }
  70% { box-shadow: 0 0 0 9px transparent; }
}
.mc-attn { animation: mcAttn 1.9s ease-out infinite; }
@keyframes mcBar { from { opacity: 0; transform: translateY(-10px); } to { opacity: 1; transform: none; } }
.mc-bar { animation: mcBar 240ms cubic-bezier(.16,1,.3,1) both; }
`;

const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export default function Manage() {
  const { id } = useParams();
  const tid = Number(id);
  const navigate = useNavigate();
  const { isAdmin } = useAuth();

  const [tab, setTab] = useState<ManageTab>("roster");
  const tabInitialized = useRef(false);

  const [t, setT] = useState<Tournament | null>(null);
  const [teams, setTeams] = useState<TeamView[]>([]);
  const [players, setPlayers] = useState<Player[]>([]);
  const [matches, setMatches] = useState<Match[]>([]);
  const [pipeline, setPipeline] = useState<StageConfig[]>([]);
  const [priorityRules, setPriorityRules] = useState<PriorityCriterion[]>([
    { type: "by_stage_importance" },
    { type: "by_round_descending" },
  ]);
  const [prefsOpen, setPrefsOpen] = useState(false);
  const [missing, setMissing] = useState(false);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);

  const [name, setName] = useState("");
  const [mode, setMode] = useState<GameMode>("fixed_pairs");
  const [size, setSize] = useState(2);
  const [scoring, setScoring] = useState<ScoringConfig>(defaultScoring("fixed_pairs"));
  const [behavior, setBehavior] = useState<BehaviorConfig>(getBehaviorConfig(null));
  const [forecast, setForecast] = useState(8);

  const [plan, setPlan] = useState<UpdatePlan | null>(null);
  const [planError, setPlanError] = useState<string | null>(null);
  const [planLoading, setPlanLoading] = useState(false);

  const [prefs, setPrefs] = useState<ViewPrefs>(() => loadPrefs(Number.isFinite(tid) ? tid : 0));
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [memberDraft, setMemberDraft] = useState<string[]>(["", ""]);
  const [teamName, setTeamName] = useState("");
  const [soloName, setSoloName] = useState("");
  const [bulkOpen, setBulkOpen] = useState(false);
  const [bulk, setBulk] = useState("");
  const [drawer, setDrawer] = useState<TeamView | null>(null);
  const [substituteTarget, setSubstituteTarget] = useState<{
    teamId: number;
    playerId: number;
    currentName: string;
  } | null>(null);
  const [confirm, setConfirm] = useState<{
    title: string; body: string[]; danger?: boolean; label?: string; run: () => Promise<void>;
  } | null>(null);

  const firstField = useRef<HTMLInputElement>(null);

  const cfg = useMemo(() => getTournamentConfig(t), [t]);
  const liveSize = cfg.team_size;
  const liveScoring = cfg.scoring;
  const liveBehavior = cfg.behavior;
  const liveMode = (t?.mode ?? mode) as GameMode;
  const meta = modeMeta(mode);
  const liveMeta = modeMeta(liveMode);
  const draftIndividual = isIndividual(mode);
  const formIndividual = isIndividual(liveMode);

  const refresh = useCallback(async () => {
    try {
      const [tt, ts, ps, ms] = await Promise.all([
        api.getTournament(tid), api.listTeams(tid), api.listPlayers(tid), api.listMatches(tid),
      ]);
      setT(tt); setTeams(ts); setPlayers(ps); setMatches(ms); setMissing(false);
      if (!tabInitialized.current) {
        tabInitialized.current = true;
        setTab(tt.status === "registration" ? "rules" : "roster");
      }
      const c = getTournamentConfig(tt);
      setName(tt.name); setMode(tt.mode); setSize(c.team_size);
      setScoring(normalizeScoring(c.scoring, tt.mode));
      setBehavior(c.behavior);
      setForecast(isIndividual(tt.mode) ? Math.max(c.team_size * 2, ps.length) : Math.max(2, ts.length));
    } catch (e) {
      const m = errText(e);
      if (m.includes("404") || m.toLowerCase().includes("não encontrado")) setMissing(true);
      else toast.error(m);
    } finally { setLoading(false); }
  }, [tid]);

  useEffect(() => {
    tabInitialized.current = false;
    if (!Number.isFinite(tid) || tid <= 0) { setMissing(true); setLoading(false); return; }
    refresh();
    api
      .getTournamentPipeline(tid)
      .then((p) => {
        setPipeline(p.stages);
        const rules = (p as { priority_rules?: PriorityCriterion[] }).priority_rules;
        if (rules && rules.length > 0) setPriorityRules(rules);
      })
      .catch(() => setPipeline([]));
  }, [tid, refresh]);

  useEffect(() => {
    if (Number.isFinite(tid)) localStorage.setItem(prefsKey(tid), JSON.stringify(prefs));
  }, [tid, prefs]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") {
        setDrawer(null);
        setConfirm(null);
        setSubstituteTarget(null);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const sPatch = useMemo(() => scoringPatch(scoring, liveScoring), [scoring, liveScoring]);
  const bPatch = useMemo(() => {
    if (!t) return undefined;
    const out: Record<string, unknown> = {};
    (Object.keys(behavior) as Array<keyof BehaviorConfig>).forEach((k) => {
      if (behavior[k] !== liveBehavior[k]) out[k] = behavior[k];
    });
    return Object.keys(out).length > 0 ? out : undefined;
  }, [t, behavior, liveBehavior]);

  const patch: TournamentPatch = useMemo(() => {
    const p: TournamentPatch = {};
    if (t && name.trim() && name.trim() !== t.name) p.name = name.trim();
    if (t && mode !== t.mode) p.mode = mode;
    if (t && size !== liveSize) p.team_size = size;
    if (t && sPatch) p.scoring = sPatch;
    if (t && bPatch) p.behavior = bPatch;
    return p;
  }, [t, name, mode, size, liveSize, sPatch, bPatch]);

  const dirty = Object.keys(patch).length > 0;
  const localError = scoringError(scoring, mode);
  const patchKey = JSON.stringify(patch);

  useEffect(() => {
    if (!t) return;
    if (!dirty) { setPlan(null); setPlanError(null); setPlanLoading(false); return; }
    if (localError) { setPlan(null); setPlanError(localError); setPlanLoading(false); return; }
    let alive = true;
    setPlanLoading(true);
    const h = window.setTimeout(async () => {
      try {
        const p = await api.planTournamentUpdate(tid, JSON.parse(patchKey) as TournamentPatch);
        if (alive) { setPlan(p); setPlanError(null); }
      } catch (e) {
        if (alive) { setPlan(null); setPlanError(errText(e)); }
      } finally { if (alive) setPlanLoading(false); }
    }, 240);
    return () => { alive = false; clearTimeout(h); };
  }, [tid, patchKey, dirty, localError, t]);

  const shapeChanged = formIndividual !== draftIndividual;
  const sizeChanged = size !== liveSize;
  const rulerPending = rulerChanged(scoring, liveScoring);
  const needsApply = shapeChanged || (!formIndividual && sizeChanged) || rulerPending;
  const fieldCount = shapeChanged ? liveSize : size;

  useEffect(() => {
    setMemberDraft((prev) => Array.from({ length: fieldCount }, (_, i) => prev[i] ?? ""));
  }, [fieldCount]);

  const running = t?.status === "running";
  const lockedNow = running && isClosed(liveMode) && !formIndividual;
  const applyUnlocks = dirty && !!plan && plan.will_reset;
  const rosterLocked = lockedNow && !applyUnlocks;
  const attention = dirty && !planError && (needsApply || rosterLocked || applyUnlocks);
  const resetLevel: ResetLevel = plan?.reset_scope === "full" ? "full" : "matches";
  const activeTeamsCount = useMemo(() => teams.filter((x) => !x.withdrawn).length, [teams]);
  const activePlayersCount = useMemo(() => players.filter((p) => !p.withdrawn).length, [players]);
  const rosterCount = formIndividual ? activePlayersCount : activeTeamsCount;

  const loosePlayers = useMemo(() => {
    const inTeam = new Set(teams.flatMap((x) => x.members.map((m) => m.player_id)));
    return players.filter((p) => !inTeam.has(p.id));
  }, [players, teams]);

  const visibleTeams = useMemo(() => {
    const q = prefs.q.trim().toLowerCase();
    const list = teams.filter((x) => {
      if (prefs.filter === "complete" && x.members.length !== liveSize) return false;
      if (prefs.filter === "short" && x.members.length >= liveSize) return false;
      if (prefs.filter === "named" && !x.name) return false;
      if (!q) return true;
      return teamLabel(x).toLowerCase().includes(q) || x.members.some((m) => m.name.toLowerCase().includes(q));
    });
    return [...list].sort((a, b) => {
      switch (prefs.sort) {
        case "name": return teamLabel(a).localeCompare(teamLabel(b), "pt");
        case "wins": return b.wins - a.wins;
        case "games": return gamesPlayed(b) - gamesPlayed(a);
        case "members": return b.members.length - a.members.length;
        default: return a.id - b.id;
      }
    });
  }, [teams, prefs, liveSize]);

  const visiblePlayers = useMemo(() => {
    const q = prefs.q.trim().toLowerCase();
    const src = formIndividual ? players : loosePlayers;
    const list = q ? src.filter((p) => p.name.toLowerCase().includes(q)) : src;
    return [...list].sort((a, b) =>
      prefs.sort === "name" ? a.name.localeCompare(b.name, "pt")
        : prefs.sort === "wins" ? b.wins - a.wins : a.id - b.id);
  }, [players, loosePlayers, formIndividual, prefs]);

  async function guard(fn: () => Promise<unknown>, ok?: string) {
    setBusy(true);
    try { await fn(); if (ok) toast.success(ok); await refresh(); }
    catch (e) { toast.error(errText(e)); }
    finally { setBusy(false); }
  }

  async function runApply(level: ResetLevel, after?: () => Promise<unknown>, okMsg?: string) {
    setBusy(true);
    try {
      await api.updateTournament(tid, patch, level === "none" ? null : level);
      await refresh();
      if (after) { await after(); await refresh(); }
      toast.success(okMsg ?? "Definições guardadas");
    } catch (e) { toast.error(errText(e)); await refresh(); }
    finally { setBusy(false); }
  }

  async function apply(after?: () => Promise<unknown>, okMsg?: string) {
    if (!dirty) { if (after) await guard(after, okMsg); return; }
    if (planError) { toast.error(planError); return; }
    if (!plan) { toast.info("A calcular o impacto da alteração…"); return; }
    if (plan.will_reset) {
      setConfirm({
        title: plan.reset_scope === "full" ? "Aplicar e dissolver equipas" : "Aplicar e reiniciar jogos",
        body: [
          ...(plan.reason ? [plan.reason] : []),
          ...(after ? ["Depois de aplicar, o registo que preencheste é inscrito automaticamente."] : []),
        ],
        danger: plan.reset_scope === "full",
        label: after ? "Aplicar e inscrever" : "Aplicar",
        run: () => runApply(plan.reset_scope, after, okMsg),
      });
      return;
    }
    await runApply("none", after, okMsg);
  }

  function revertDraft() {
    if (!t) return;
    const c = getTournamentConfig(t);
    setName(t.name); setMode(t.mode); setSize(c.team_size);
    setScoring(normalizeScoring(c.scoring, t.mode));
    setBehavior(c.behavior);
    setPlan(null); setPlanError(null);
  }

  async function submitRoster(e: React.FormEvent) {
    e.preventDefault();
    if (shapeChanged || rulerPending) { await apply(); return; }
    if (formIndividual) {
      const n = soloName.trim();
      if (!n) return;
      await guard(async () => { await api.addPlayer(tid, n); setSoloName(""); firstField.current?.focus(); });
      return;
    }
    const names = memberDraft.map((x) => x.trim());
    if (names.length !== size || names.some((x) => !x)) {
      toast.error(`Preenche os ${size} nomes da equipa`); return;
    }
    const label = teamName.trim() || null;
    const clear = () => {
      setMemberDraft(Array.from({ length: size }, () => ""));
      setTeamName(""); firstField.current?.focus();
    };
    if (needsApply) {
      await apply(async () => { await api.addTeam(tid, names, label); },
        `Alterações aplicadas e equipa de ${size} inscrita`);
      clear(); return;
    }
    await guard(async () => { await api.addTeam(tid, names, label); clear(); }, "Equipa inscrita");
  }

  async function importBulk() {
    const lines = bulk.split("\n").map((l) => l.trim()).filter(Boolean);
    if (!lines.length) return;
    const job = async () => {
      let ok = 0, skipped = 0;
      for (const line of lines) {
        if (draftIndividual) { await api.addPlayer(tid, line); ok++; continue; }
        let label: string | null = null, body = line;
        if (line.includes("|")) { const [l, r] = line.split("|"); label = l.trim() || null; body = r; }
        const names = body.split(/[&,;\t]/).map((x) => x.trim()).filter(Boolean);
        if (names.length !== size) { skipped++; continue; }
        await api.addTeam(tid, names, label); ok++;
      }
      setBulk(""); setBulkOpen(false);
      toast.success(`${ok} registo(s)${skipped ? ` · ${skipped} linha(s) ignorada(s)` : ""}`);
    };
    if (needsApply) { await apply(job, "Alterações aplicadas e lista importada"); return; }
    setBusy(true);
    try { await job(); await refresh(); }
    catch (e) { await refresh(); toast.error(errText(e)); }
    finally { setBusy(false); }
  }

  async function removeTeam(x: TeamView) {
    const label = teamLabel(x), names = x.members.map((m) => m.name), saved = x.name;
    setTeams((l) => l.filter((y) => y.id !== x.id));
    try {
      await api.removeTeam(x.id);
      toast.undo(`"${label}" removida`, async () => {
        try { await api.addTeam(tid, names, saved); await refresh(); toast.success("Equipa reposta"); }
        catch (e) { toast.error(errText(e)); }
      });
      await refresh();
    } catch (e) { await refresh(); toast.error(errText(e)); }
  }

  async function removeSolo(p: Player) {
    setPlayers((l) => l.filter((y) => y.id !== p.id));
    try {
      await api.removePlayer(p.id);
      toast.undo(`"${p.name}" removido`, async () => {
        try { await api.addPlayer(tid, p.name); await refresh(); toast.success("Jogador reposto"); }
        catch (e) { toast.error(errText(e)); }
      });
      await refresh();
    } catch (e) { await refresh(); toast.error(errText(e)); }
  }

  function handleWithdraw(x: TeamView) {
    setConfirm({
      title: `Retirar "${teamLabel(x)}"?`,
      body: [
        "Os jogos pendentes ou a decorrer desta equipa ficam fechados como desistência.",
        "O histórico de jogos concluídos mantém-se intacto.",
      ],
      danger: true,
      label: "Retirar equipa",
      run: async () => {
        await api.withdrawTeam(x.id);
        toast.success("Equipa retirada");
        await refresh();
      },
    });
  }

  function handleWithdrawPlayer(p: Player) {
    setConfirm({
      title: `Retirar "${p.name}"?`,
      body: [
        "Os jogos pendentes ou a decorrer deste jogador ficam fechados como desistência.",
        "O histórico de jogos concluídos mantém-se intacto.",
      ],
      danger: true,
      label: "Retirar jogador",
      run: async () => {
        await api.withdrawPlayer(p.id);
        toast.success("Jogador retirado");
        await refresh();
      },
    });
  }

  async function confirmSubstitute(newName: string) {
    if (!substituteTarget) return;
    const { teamId, playerId } = substituteTarget;
    setSubstituteTarget(null);
    await guard(() => api.substitutePlayer(teamId, playerId, newName), "Jogador substituído");
  }

  function bulkRemove() {
    const ids = [...selected];
    const snapshot = teams.filter((x) => ids.includes(x.id));
    setConfirm({
      title: `Remover ${ids.length} equipa(s)?`,
      body: ["Os jogos dessas equipas são apagados.", "Podes desfazer logo a seguir pelo aviso."],
      danger: true,
      run: async () => {
        setTeams((l) => l.filter((x) => !ids.includes(x.id)));
        setSelected(new Set());
        for (const id of ids) {
          try { await api.removeTeam(id); }
          catch (e) { toast.error(errText(e)); break; }
        }
        await refresh();
        toast.undo(`${ids.length} equipa(s) removida(s)`, async () => {
          for (const x of snapshot) {
            try { await api.addTeam(tid, x.members.map((m) => m.name), x.name); } catch { /* já reposta */ }
          }
          await refresh();
        });
      },
    });
  }

  function softReset() {
    const body = [
      `${matches.length} jogo(s) apagado(s). As estatísticas voltam a zero.`,
      "O torneio volta a «Inscrições».",
    ];
    if (dirty) {
      body.push("As alterações por aplicar são gravadas ao mesmo tempo:");
      body.push(plan?.reason ? plan.reason : describePatch());
    } else {
      body.push("As equipas inscritas mantêm-se.");
    }
    setConfirm({
      title: dirty ? "Reiniciar jogos e aplicar alterações" : "Reiniciar jogos, manter equipas",
      body, danger: dirty && resetLevel === "full",
      label: dirty ? "Reiniciar e aplicar" : "Reiniciar",
      run: async () => {
        if (dirty) await api.updateTournament(tid, patch, resetLevel === "none" ? null : resetLevel);
        else await api.restartTournament(tid, false);
        toast.success(dirty ? "Jogos reiniciados e alterações aplicadas" : "Jogos reiniciados");
        await refresh();
      },
    });
  }

  function dissolve() {
    setConfirm({
      title: dirty ? "Dissolver equipas e aplicar alterações" : "Dissolver equipas",
      body: [
        "Todas as equipas e jogos são apagados.",
        `As ${players.length} pessoas ficam inscritas para voltares a formar equipas.`,
        ...(dirty ? ["As alterações por aplicar são gravadas ao mesmo tempo:", describePatch()] : []),
      ],
      danger: true, label: dirty ? "Dissolver e aplicar" : "Dissolver",
      run: async () => {
        await api.updateTournament(tid, dirty ? patch : {}, "full");
        toast.success("Plantel dissolvido"); await refresh();
      },
    });
  }

  function destroy() {
    setConfirm({
      title: `Apagar "${t?.name}"?`,
      body: ["Torneio, equipas, pessoas e histórico desaparecem.", "Esta ação não pode ser desfeita."],
      danger: true, label: "Apagar",
      run: async () => { await api.deleteTournament(tid); toast.success("Torneio apagado"); navigate("/"); },
    });
  }

  function describePatch() {
    const bits: string[] = [];
    if (patch.name !== undefined) bits.push(`nome → "${patch.name}"`);
    if (patch.mode !== undefined) bits.push(`formato → ${modeMeta(patch.mode).label}`);
    if (patch.team_size !== undefined) bits.push(`equipas de ${patch.team_size}`);
    if (patch.scoring) bits.push(...describeScoringPatch(patch.scoring));
    if (patch.behavior) bits.push("regras de emparelhamento");
    return bits.join(" · ") || "alterações pendentes";
  }

  if (missing) {
    return (
      <AppShell title="Torneio não encontrado" showBack>
        <div className="text-center py-16">
          <p className="text-[var(--text-secondary)] mb-4">Este torneio já não existe.</p>
          <button onClick={() => navigate("/")} className="btn btn-solid">Ir para o início</button>
        </div>
      </AppShell>
    );
  }

  const st = TOURNAMENT_STATUS[t?.status ?? "registration"] ?? TOURNAMENT_STATUS.registration;
  const hasPipeline = Boolean((t as (Tournament & { has_pipeline?: boolean }) | null)?.has_pipeline) || pipeline.length > 0;
  const submitLabel = shapeChanged ? `Aplicar ${meta.label}`
    : rulerPending ? "Aplicar pontuação"
    : needsApply ? `Aplicar ${size}v${size} e inscrever`
    : formIndividual ? "Inscrever"
    : `Inscrever equipa de ${liveSize}`;
  const finishedGames = matches.filter((m) => m.status === "finished").length;

  return (
    <AppShell
      wide
      title={t ? `Gestão · ${t.name}` : "Gestão"}
      subtitle={t ? `${liveMeta.label} · ${rulerLabel(liveScoring)} · ${rosterCount} ativo(s)` : "…"}
      showBack
      backTo={`/tournament/${tid}`}
      actions={
        <div className="flex items-center gap-1.5">
          <span className="chip hidden sm:inline-flex" style={{ color: st.hue }}>{st.label}</span>
          <button onClick={() => navigate(`/tournament/${tid}`)} className="btn whitespace-nowrap">
            <ArrowLeft size={14} /> Torneio
          </button>
        </div>
      }
    >
      <style>{ATTN_CSS}</style>

      <div className="max-w-5xl mx-auto space-y-4">
        {!isAdmin && (
          <div className="surface-card rounded-xl p-4 text-xs" style={{ borderColor: "var(--brass)" }}>
            Estás em modo leitura. Entra como operador no computador principal para editar.
          </div>
        )}

        {dirty && (
          <div
            className="mc-bar sticky top-[62px] z-30 rounded-xl px-4 py-3 space-y-2 backdrop-blur-xl"
            style={{
              background: "color-mix(in oklab, var(--brass) 14%, var(--bg-surface))",
              border: `1px solid ${planError ? "var(--clay)" : "color-mix(in oklab, var(--brass) 48%, transparent)"}`,
              boxShadow: "0 12px 30px -18px rgba(0,0,0,.6)",
            }}
          >
            <div className="flex items-center gap-3 flex-wrap">
              <span
                className="w-7 h-7 rounded-lg grid place-items-center shrink-0"
                style={{ background: "color-mix(in oklab, var(--brass) 22%, transparent)", color: planError ? "var(--clay)" : "var(--brass)" }}
              >
                {planError ? <AlertTriangle size={14} /> : planLoading ? <Loader2 size={14} className="animate-spin" /> : <Zap size={14} />}
              </span>
              <div className="min-w-0 flex-1">
                <div className="text-xs font-bold leading-tight">
                  {planError ? "Esta combinação não é válida" : `${Object.keys(patch).length} alteração(ões) por aplicar`}
                  {attention && !planError && <span className="ml-2 chip" style={{ color: "var(--brass)" }}>a bloquear inscrições</span>}
                </div>
                <div className="text-[11px] text-[var(--text-secondary)] truncate">{planError ?? describePatch()}</div>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <button onClick={revertDraft} disabled={busy} className="btn h-8 whitespace-nowrap">
                  <Undo2 size={12} /> Repor
                </button>
                <button
                  onClick={() => apply()}
                  disabled={!isAdmin || busy || !!planError || !plan}
                  className={`btn btn-go h-8 whitespace-nowrap ${attention ? "mc-attn" : ""}`}
                  style={attention ? { borderColor: "var(--brass)", background: "var(--brass)", color: "#fff" } : undefined}
                >
                  {busy ? <Loader2 size={12} className="animate-spin" /> : <Save size={12} />}
                  {planLoading ? "A calcular…" : plan?.will_reset ? "Aplicar e reiniciar" : "Aplicar"}
                </button>
              </div>
            </div>
            {plan?.will_reset && plan.reason && (
              <div className="text-[11px] text-[var(--text-secondary)] pt-1 border-t border-[var(--border-subtle)] flex items-center gap-2 flex-wrap">
                <span className="font-bold" style={{ color: plan.reset_scope === "full" ? "var(--clay)" : "var(--brass)" }}>
                  {plan.reset_scope === "full" ? "Dissolve o plantel:" : "Reinicia os jogos:"}
                </span>
                <span>{plan.reason}</span>
              </div>
            )}
          </div>
        )}

        {!loading && t && (
          <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
            <MetricPill label="Estado" value={st.label} sub={`Criado ${formatDate(t.created_at)}`} hue={st.hue} />
            <MetricPill label="Formato" value={`${liveMeta.label} · ${liveSize}v${liveSize}`} sub={victoryLabel(liveScoring, liveMode)} hue={liveMeta.hue} />
            <MetricPill label="Pontuação" value={rulerLabel(liveScoring)} sub={`Tabela ${liveScoring.win_points}/${liveScoring.draw_points}/${liveScoring.loss_points}`} />
            <MetricPill label="Progresso" value={`${rosterCount} ativo(s)`} sub={`${finishedGames}/${matches.length} jogos`} hue="var(--felt)" />
          </div>
        )}

        <div className="flex items-center gap-1.5 overflow-x-auto pb-1">
          {([
            ["roster", `Plantel (${rosterCount})`, <Users size={13} key="r" />],
            ["tables", hasPipeline ? `Mesas & Fases (${pipeline.length})` : "Mesas & Fases", <Table2 size={13} key="t" />],
            ["rules", "Formato & Pontuação", <Sliders size={13} key="s" />],
            ["advanced", "Simulador & Risco", <ShieldAlert size={13} key="a" />],
          ] as const).map(([id, label, icon]) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className="h-9 px-3.5 rounded-lg text-xs font-bold border transition flex items-center gap-1.5 whitespace-nowrap"
              style={{
                background: tab === id ? "var(--text-primary)" : "var(--bg-surface)",
                color: tab === id ? "var(--bg-surface)" : "var(--text-secondary)",
                borderColor: tab === id ? "var(--text-primary)" : "var(--border-subtle)",
              }}
            >
              {icon}
              {label}
            </button>
          ))}
        </div>

        {loading ? (
          <div className="surface-card rounded-xl p-14 text-center text-xs font-mono text-[var(--text-muted)] flex items-center justify-center gap-2">
            <Loader2 size={14} className="animate-spin" /> A carregar gestão…
          </div>
        ) : (
          <>
            {tab === "roster" && (
              <section className="surface-card rounded-xl overflow-hidden animate-rise">
                {needsApply && !rosterLocked && (
                  <div
                    className="px-4 py-3 flex items-start gap-3 border-b border-[var(--border-subtle)]"
                    style={{ background: "color-mix(in oklab, var(--brass) 12%, transparent)" }}
                  >
                    <Zap size={15} className="shrink-0 mt-0.5" style={{ color: "var(--brass)" }} />
                    <div className="flex-1 min-w-0 text-[11px] leading-snug text-[var(--text-secondary)]">
                      <b style={{ color: "var(--brass)" }}>Alterações pendentes:</b>{" "}
                      {shapeChanged ? (
                        <>o formato passa de <b>{liveMeta.label}</b> para <b>{meta.label}</b>.</>
                      ) : rulerPending ? (
                        <>a régua do jogo passa para <b>{rulerLabel(scoring)}</b>.</>
                      ) : (
                        <>já podes preencher <b>{size}</b> nomes; ao inscrever, a equipa atualiza automaticamente.</>
                      )}
                    </div>
                    <div className="flex gap-1.5 shrink-0">
                      <button onClick={revertDraft} disabled={busy} className="btn h-7 px-2">Descartar</button>
                      <button
                        onClick={() => apply()}
                        disabled={!isAdmin || busy || !plan || !!planError}
                        className="btn btn-go h-7 px-2.5 mc-attn"
                        style={{ background: "var(--brass)", borderColor: "var(--brass)", color: "#fff" }}
                      >
                        <Save size={11} /> Aplicar
                      </button>
                    </div>
                  </div>
                )}

                {rosterLocked && (
                  <div
                    className="px-4 py-3 flex items-start gap-3 text-[11px] leading-snug border-b border-[var(--border-subtle)]"
                    style={{ background: "color-mix(in oklab, var(--brass) 11%, transparent)", color: "var(--text-secondary)" }}
                  >
                    <AlertTriangle size={14} className="shrink-0 mt-0.5" style={{ color: "var(--brass)" }} />
                    <div className="flex-1">
                      <b>{liveMeta.label}</b> tem quadro fechado em andamento - substituições ou desistências fazem-se na lista abaixo.
                    </div>
                    <button
                      onClick={softReset}
                      disabled={!isAdmin || busy}
                      className="btn h-7 px-2.5 shrink-0"
                    >
                      <RotateCcw size={11} /> {dirty ? "Reiniciar e aplicar" : "Reiniciar jogos"}
                    </button>
                  </div>
                )}

                {!rosterLocked && (
                  <div className="p-4 space-y-3 border-b border-[var(--border-subtle)]">
                    {formIndividual ? (
                      <form onSubmit={submitRoster} className="flex gap-2">
                        <input
                          ref={firstField}
                          value={soloName}
                          onChange={(e) => setSoloName(e.target.value)}
                          disabled={!isAdmin}
                          placeholder="Nome da pessoa - Enter para inscrever"
                          className="field flex-1"
                        />
                        <button
                          type="submit"
                          disabled={!isAdmin || busy || (!shapeChanged && !rulerPending && !soloName.trim())}
                          className={`btn h-10 px-4 whitespace-nowrap ${shapeChanged || rulerPending ? "btn-go mc-attn" : "btn-solid"}`}
                        >
                          {shapeChanged || rulerPending ? <Save size={15} /> : <Plus size={15} />} {submitLabel}
                        </button>
                      </form>
                    ) : (
                      <form onSubmit={submitRoster} className="space-y-2">
                        <input
                          value={teamName}
                          onChange={(e) => setTeamName(e.target.value)}
                          disabled={!isAdmin}
                          placeholder="Nome da equipa (opcional) - ex.: Os Finos FC"
                          className="field font-semibold"
                        />
                        <div className="grid gap-2" style={{ gridTemplateColumns: "repeat(auto-fit, minmax(160px, 1fr))" }}>
                          {memberDraft.map((m, i) => (
                            <div key={i} className="relative">
                              <input
                                ref={i === 0 ? firstField : undefined}
                                value={m}
                                disabled={!isAdmin}
                                onChange={(e) => setMemberDraft((prev) => prev.map((x, j) => (j === i ? e.target.value : x)))}
                                placeholder={`Pessoa ${i + 1}`}
                                className="field pr-8"
                              />
                              {i >= liveSize && sizeChanged && (
                                <span className="absolute right-2 top-1/2 -translate-y-1/2 chip pointer-events-none" style={{ color: "var(--brass)" }}>novo</span>
                              )}
                            </div>
                          ))}
                        </div>
                        <button
                          type="submit"
                          disabled={!isAdmin || busy}
                          className={`btn w-full h-10 ${needsApply ? "btn-go mc-attn" : "btn-solid"}`}
                          style={needsApply ? { background: "var(--brass)", borderColor: "var(--brass)", color: "#fff" } : undefined}
                        >
                          {needsApply ? <Save size={15} /> : <Plus size={15} />} {submitLabel}
                        </button>
                      </form>
                    )}

                    <div className="flex items-center justify-between">
                      <button
                        type="button"
                        onClick={() => setBulkOpen((v) => !v)}
                        className="text-xs font-semibold text-[var(--text-secondary)] hover:text-[var(--text-primary)] flex items-center gap-1.5"
                      >
                        <ClipboardPaste size={13} /> {bulkOpen ? "Fechar colagem" : "Colar lista"}
                      </button>
                      <span className="text-[10px] font-mono text-[var(--text-muted)]">
                        {draftIndividual ? "1 pessoa por linha" : `${size} nomes por linha, separados por & , ;`}
                      </span>
                    </div>

                    {bulkOpen && (
                      <div className="animate-rise">
                        <textarea
                          value={bulk}
                          onChange={(e) => setBulk(e.target.value)}
                          rows={4}
                          disabled={!isAdmin}
                          placeholder={draftIndividual ? "João\nMaria\nPedro" : size === 2 ? "João & Maria\nPedro & Ana" : "Os Finos FC | Rui, Zé, Toni, Nuno"}
                          className="field font-mono text-xs"
                        />
                        <div className="flex justify-end mt-2">
                          <button
                            type="button"
                            onClick={importBulk}
                            disabled={!isAdmin || busy || !bulk.trim()}
                            className={`btn ${needsApply ? "btn-go mc-attn" : ""}`}
                          >
                            {needsApply ? <Save size={13} /> : null}
                            {needsApply ? "Aplicar e importar" : "Importar linhas"}
                          </button>
                        </div>
                      </div>
                    )}
                  </div>
                )}

                <div className="px-4 py-2.5 flex items-center gap-2 flex-wrap border-b border-[var(--border-subtle)] bg-[var(--bg-subtle)]/40">
                  <div className="relative flex-1 min-w-[160px]">
                    <Search size={13} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)]" />
                    <input
                      value={prefs.q}
                      onChange={(e) => setPrefs((p) => ({ ...p, q: e.target.value }))}
                      placeholder="Procurar…"
                      className="field h-8 pl-8 text-xs"
                    />
                  </div>
                  <select
                    value={prefs.sort}
                    onChange={(e) => setPrefs((p) => ({ ...p, sort: e.target.value as SortKey }))}
                    className="field h-8 w-auto text-xs"
                  >
                    <option value="seed">Ordem de inscrição</option>
                    <option value="name">Nome A-Z</option>
                    <option value="wins">Vitórias</option>
                    <option value="games">Jogos</option>
                    <option value="members">Nº de pessoas</option>
                  </select>
                  {!formIndividual && (
                    <select
                      value={prefs.filter}
                      onChange={(e) => setPrefs((p) => ({ ...p, filter: e.target.value as FilterKey }))}
                      className="field h-8 w-auto text-xs"
                    >
                      <option value="all">Todas</option>
                      <option value="complete">Completas</option>
                      <option value="short">Incompletas</option>
                      <option value="named">Com nome</option>
                    </select>
                  )}
                  {players.length > 0 && (
                    <button type="button" onClick={() => setPrefsOpen(true)} className="btn h-8 px-2.5 whitespace-nowrap" title="Preferências de emparelhamento">
                      <HeartHandshake size={13} /> Preferências
                    </button>
                  )}
                  {!formIndividual && visibleTeams.length > 0 && (
                    <button
                      onClick={() => setSelected((s) => s.size === visibleTeams.length ? new Set() : new Set(visibleTeams.map((x) => x.id)))}
                      className="btn h-8 px-2.5 whitespace-nowrap"
                    >
                      {selected.size === visibleTeams.length ? "Limpar" : "Selecionar"}
                    </button>
                  )}
                </div>

                {selected.size > 0 && t?.status === "registration" && (
                  <div
                    className="px-4 py-2.5 flex items-center gap-2 flex-wrap animate-rise border-b border-[var(--border-subtle)]"
                    style={{ background: "color-mix(in oklab, var(--wine) 10%, transparent)" }}
                  >
                    <span className="text-xs font-bold" style={{ color: "var(--wine)" }}>{selected.size} selecionada(s)</span>
                    <button onClick={bulkRemove} disabled={!isAdmin || busy} className="btn btn-danger h-8">
                      <Trash2 size={12} /> Remover
                    </button>
                    <button onClick={() => setSelected(new Set())} className="btn h-8 px-2"><X size={12} /></button>
                  </div>
                )}

                {formIndividual || teams.length === 0 ? (
                  visiblePlayers.length === 0 ? (
                    <Empty text={formIndividual ? "Ninguém inscrito ainda." : "Sem equipas. Inscreve acima ou muda o formato para sorteio."} />
                  ) : (
                    <div className="divide-y divide-[var(--border-subtle)]">
                      {visiblePlayers.map((p, i) => {
                        const isWithdrawn = p.withdrawn;
                        const inRegistration = t?.status === "registration";
                        return (
                          <div
                            key={p.id}
                            className="flex items-center gap-3 px-4 py-2.5 text-sm hover:bg-[var(--bg-subtle)]/50 transition"
                            style={isWithdrawn ? { opacity: 0.45 } : undefined}
                          >
                            <span className="w-7 text-xs font-mono text-[var(--text-muted)]">#{String(i + 1).padStart(2, "0")}</span>
                            <span className="font-semibold flex-1 truncate flex items-center gap-2">
                              {p.name}
                              {isWithdrawn && <span className="chip" style={{ color: "var(--clay)" }}>Retirada</span>}
                            </span>
                            {formIndividual && (
                              <span className="font-mono text-[11px] text-[var(--text-muted)] shrink-0">{p.wins}V · {p.draws}E · {p.losses}D</span>
                            )}
                            {!isWithdrawn && (
                              inRegistration ? (
                                <button
                                  onClick={() => removeSolo(p)}
                                  disabled={!isAdmin || busy}
                                  className="w-8 h-8 rounded-md grid place-items-center text-[var(--text-muted)] hover:text-[var(--clay)] hover:bg-[color-mix(in_oklab,var(--clay)_12%,transparent)] transition disabled:opacity-30"
                                  title="Remover"
                                >
                                  <Trash2 size={14} />
                                </button>
                              ) : (
                                <button
                                  onClick={() => handleWithdrawPlayer(p)}
                                  disabled={!isAdmin || busy}
                                  className="w-8 h-8 rounded-md grid place-items-center text-[var(--text-muted)] hover:text-[var(--brass)] hover:bg-[color-mix(in_oklab,var(--brass)_12%,transparent)] transition disabled:opacity-30"
                                  title="Retirar jogador (desistência)"
                                >
                                  <UserX size={14} />
                                </button>
                              )
                            )}
                          </div>
                        );
                      })}
                    </div>
                  )
                ) : visibleTeams.length === 0 ? (
                  <Empty text="Nada corresponde ao filtro." />
                ) : (
                  <div className="divide-y divide-[var(--border-subtle)]">
                    {visibleTeams.map((x, i) => {
                      const isWithdrawn = x.withdrawn;
                      return (
                        <div
                          key={x.id}
                          className="flex items-start gap-3 px-4 py-3 hover:bg-[var(--bg-subtle)]/50 transition"
                          style={isWithdrawn ? { opacity: 0.45 } : undefined}
                        >
                            <input
                              type="checkbox"
                              disabled={t?.status !== "registration"}
                              checked={selected.has(x.id)}
                              onChange={() => setSelected((s) => { const n = new Set(s); if (n.has(x.id)) n.delete(x.id); else n.add(x.id); return n; })}
                              className="mt-1.5 w-4 h-4 accent-[var(--wine)] shrink-0 disabled:opacity-30"
                              aria-label="Selecionar"
                            />
                          <span className="w-7 text-xs font-mono text-[var(--text-muted)] pt-1 shrink-0">#{String(i + 1).padStart(2, "0")}</span>
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2 flex-wrap mb-1">
                              <span className="text-sm font-bold truncate">{teamLabel(x)}</span>
                              {isWithdrawn && <span className="chip" style={{ color: "var(--clay)" }}>Retirada</span>}
                              {!isWithdrawn && x.members.length !== liveSize && (
                                <span className="chip" style={{ color: "var(--brass)" }}>{x.members.length}/{liveSize}</span>
                              )}
                              {gamesPlayed(x) > 0 && (
                                <span className="chip" style={{ color: "var(--felt)" }}>{x.wins}V {x.draws}E {x.losses}D</span>
                              )}
                            </div>
                            <div className="flex flex-wrap gap-1">
                              {x.members.map((m) => (
                                <span key={m.player_id} className="px-2 py-0.5 rounded text-[11px] font-medium surface-subtle flex items-center gap-1">
                                  {m.name}
                                  {isAdmin && !isWithdrawn && (
                                    <button
                                      type="button"
                                      onClick={() => setSubstituteTarget({ teamId: x.id, playerId: m.player_id, currentName: m.name })}
                                      disabled={busy}
                                      className="opacity-40 hover:opacity-100 transition disabled:opacity-20"
                                      title="Substituir jogador"
                                    >
                                      <UserPlus size={9} />
                                    </button>
                                  )}
                                </span>
                              ))}
                            </div>
                          </div>
                          <div className="flex items-center gap-1 shrink-0">
                            <button
                              onClick={() => setDrawer(x)}
                              disabled={!isAdmin}
                              className="w-8 h-8 rounded-md grid place-items-center text-[var(--text-muted)] hover:text-[var(--azure)] hover:bg-[color-mix(in_oklab,var(--azure)_12%,transparent)] transition disabled:opacity-30"
                              title="Editar"
                            >
                              <Pencil size={14} />
                            </button>
                            {!isWithdrawn && (
                              <button
                                onClick={() => handleWithdraw(x)}
                                disabled={!isAdmin || busy}
                                className="w-8 h-8 rounded-md grid place-items-center text-[var(--text-muted)] hover:text-[var(--brass)] hover:bg-[color-mix(in_oklab,var(--brass)_12%,transparent)] transition disabled:opacity-30"
                                title="Retirar equipa (mantém histórico)"
                              >
                                <UserX size={14} />
                              </button>
                            )}
                            {t?.status === "registration" && (
                              <button
                                onClick={() => removeTeam(x)}
                                disabled={!isAdmin || busy}
                                className="w-8 h-8 rounded-md grid place-items-center text-[var(--text-muted)] hover:text-[var(--clay)] hover:bg-[color-mix(in_oklab,var(--clay)_12%,transparent)] transition disabled:opacity-30"
                                title="Remover"
                              >
                                <Trash2 size={14} />
                              </button>
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}

                {!formIndividual && loosePlayers.length > 0 && (
                  <div className="px-4 py-3 border-t border-[var(--border-subtle)]">
                    <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] mb-2">
                      {loosePlayers.length} pessoa(s) sem equipa
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {loosePlayers.map((p) => (
                        <span key={p.id} className="chip" style={{ color: "var(--brass)" }}>
                          {p.name}
                          {!p.withdrawn && (
                            <button
                              onClick={() => (t?.status === "registration" ? removeSolo(p) : handleWithdrawPlayer(p))}
                              disabled={!isAdmin}
                              className="ml-0.5 opacity-60 hover:opacity-100"
                              title={t?.status === "registration" ? "Remover" : "Retirar jogador"}
                            >
                              <X size={9} />
                            </button>
                          )}
                        </span>
                      ))}
                    </div>
                  </div>
                )}
              </section>
            )}

            {tab === "tables" && (
              <div className="space-y-4 animate-rise">
                <TableManager tournamentId={tid} onAutoAssign={refresh} />

                {hasPipeline ? (
                  <PipelineBuilder
                    tournamentId={tid}
                    stages={pipeline}
                    priorityRules={priorityRules}
                    onUpdated={() => {
                      api
                        .getTournamentPipeline(tid)
                        .then((p) => {
                          setPipeline(p.stages);
                          const rules = (p as { priority_rules?: PriorityCriterion[] }).priority_rules;
                          if (rules && rules.length > 0) setPriorityRules(rules);
                        })
                        .catch(() => {});
                      refresh();
                    }}
                  />
                ) : (
                  <section className="surface-card rounded-xl p-5 flex items-center justify-between gap-4 flex-wrap">
                    <div>
                      <div className="flex items-center gap-2 text-sm font-bold" style={{ color: "var(--violet)" }}>
                        <Layers size={15} /> Torneio Multi-Fases (Pipeline)
                      </div>
                      <p className="text-xs text-[var(--text-secondary)] mt-1">
                        Encadeia fases automáticas (ex.: Grupos → Eliminatórias ou Qualificação Solo → 2v2).
                      </p>
                    </div>
                    <button
                      disabled={!isAdmin}
                      onClick={() => setPipeline([{
                        name: "Qualificatórias",
                        format: mode,
                        team_size: size,
                        team_formation: { type: "register_all", draw_order: "shuffle" },
                        advancement: { type: "top_n", count: 4, tiebreakers: ["wins", "point_diff"] },
                        scheduling: { conditions: [], logic: "all", enabled: false },
                        match_priority: 100,
                      }])}
                      className="btn btn-go shrink-0 whitespace-nowrap"
                    >
                      <Plus size={13} /> Criar Pipeline
                    </button>
                  </section>
                )}
              </div>
            )}

            {tab === "rules" && (
              <div className="space-y-4 animate-rise">
                <section className="surface-card rounded-xl p-5 space-y-5">
                  <div>
                    <label className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] block mb-1.5">
                      Nome do torneio
                    </label>
                    <input
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      disabled={!isAdmin}
                      className="field h-11 text-base font-bold"
                      placeholder="Ex.: Taça do Balcão"
                    />
                  </div>

                  <div className="border-t border-[var(--border-subtle)] pt-4 space-y-4">
                    <div className="flex items-center justify-between gap-2 flex-wrap">
                      <span className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] flex items-center gap-1.5">
                        <Settings2 size={14} /> Formato de jogo
                      </span>
                      {running && (
                        <span className="text-[11px] text-[var(--brass)]">
                          Alterar formato ou tamanho da equipa reinicia jogos em curso.
                        </span>
                      )}
                    </div>
                    <ModePicker
                      value={mode}
                      teamSize={size}
                      participants={forecast}
                      scoring={scoring}
                      disabled={!isAdmin}
                      onChange={(m) => {
                        setMode(m);
                        const b = sizeBounds(m);
                        setSize((s) => Math.min(b.max, Math.max(b.min, s)));
                        setScoring((s) => normalizeScoring({
                          ...s,
                          allow_draws: m === "knockout" ? false : s.allow_draws,
                          allow_soft_draw: m === "knockout" ? false : s.allow_soft_draw,
                        }, m));
                        setForecast(isIndividual(m) ? Math.max(8, activePlayersCount) : Math.max(2, activeTeamsCount));
                      }}
                    />

                    <div className="pt-2">
                      <div className="flex items-center justify-between mb-2">
                        <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)]">Pessoas por equipa</label>
                        <span className="font-mono text-base font-black flex items-center gap-1.5 tabular-nums" style={{ color: meta.hue }}>
                          {sizeChanged && <span className="text-[var(--text-muted)] line-through text-xs">{liveSize}</span>}
                          {sizeChanged && <ArrowRight size={12} className="text-[var(--text-muted)]" />}
                          {size}v{size}
                        </span>
                      </div>
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          disabled={!isAdmin || size <= sizeBounds(mode).min}
                          onClick={() => setSize((v) => Math.max(sizeBounds(mode).min, v - 1))}
                          className="btn w-9 px-0"
                          aria-label="Menos um"
                        >
                          <Minus size={13} />
                        </button>
                        <input
                          type="range"
                          min={sizeBounds(mode).min}
                          max={sizeBounds(mode).max}
                          value={size}
                          disabled={!isAdmin}
                          onChange={(e) => setSize(Number(e.target.value))}
                          className="flex-1"
                        />
                        <button
                          type="button"
                          disabled={!isAdmin || size >= sizeBounds(mode).max}
                          onClick={() => setSize((v) => Math.min(sizeBounds(mode).max, v + 1))}
                          className="btn w-9 px-0"
                          aria-label="Mais um"
                        >
                          <Plus size={13} />
                        </button>
                      </div>
                    </div>
                  </div>
                </section>

                <section className="surface-card rounded-xl p-5">
                  <ScoringPanel value={scoring} onChange={setScoring} mode={mode} teamSize={size} disabled={!isAdmin} />
                </section>

                <section className="surface-card rounded-xl p-5">
                  <AdvancedBehaviorPanel
                    value={behavior}
                    onChange={(bp) => setBehavior((prev) => ({ ...prev, ...bp }))}
                    mode={mode}
                    disabled={!isAdmin}
                    bare
                  />
                </section>
              </div>
            )}

            {tab === "advanced" && (
              <div className="space-y-4 animate-rise">
                <FormatSimulator
                  mode={mode}
                  teamSize={size}
                  targetWins={scoring.target_wins}
                  participants={forecast}
                  onParticipants={setForecast}
                />

                <section
                  className="surface-card rounded-xl overflow-hidden"
                  style={{ borderColor: "color-mix(in oklab, var(--clay) 35%, var(--border-subtle))" }}
                >
                  <div
                    className="px-4 py-2.5 border-b border-[var(--border-subtle)] flex items-center justify-between gap-3"
                    style={{ background: "color-mix(in oklab, var(--clay) 8%, var(--bg-subtle))" }}
                  >
                    <span className="flex items-center gap-2 text-xs font-bold" style={{ color: "var(--clay)" }}>
                      <ShieldAlert size={14} /> Zona de risco
                    </span>
                    <span className="text-[10px] font-mono text-[var(--text-muted)]">Ações irreversíveis</span>
                  </div>
                  <div className="p-4 space-y-2.5">
                    <DangerRow
                      title={dirty ? "Reiniciar jogos + aplicar alterações" : "Reiniciar jogos"}
                      body={dirty ? `Apaga ${matches.length} jogo(s) e grava ${describePatch()}.` : "Apaga jogos e estatísticas. Mantém as equipas inscritas."}
                      action={
                        <button
                          onClick={softReset}
                          disabled={!isAdmin || busy}
                          className={`btn ${dirty ? "mc-attn" : ""}`}
                          style={dirty ? { background: "var(--brass)", borderColor: "var(--brass)", color: "#fff" } : undefined}
                        >
                          <RotateCcw size={13} /> {dirty ? "Reiniciar e aplicar" : "Reiniciar"}
                        </button>
                      }
                    />
                    <DangerRow
                      title={dirty ? "Dissolver equipas + aplicar alterações" : "Dissolver equipas"}
                      body="Apaga equipas e jogos. As pessoas ficam inscritas."
                      action={
                        <button onClick={dissolve} disabled={!isAdmin || busy} className="btn btn-danger">
                          <Undo2 size={13} /> Dissolver
                        </button>
                      }
                    />
                    <DangerRow
                      title="Apagar torneio"
                      body="Remove tudo, incluindo histórico e auditoria deste torneio."
                      action={
                        <button onClick={destroy} disabled={!isAdmin || busy} className="btn btn-danger">
                          <Trash2 size={13} /> Apagar
                        </button>
                      }
                    />
                  </div>
                </section>
              </div>
            )}
          </>
        )}
      </div>

      {drawer && (
        <TeamDrawer
          team={drawer}
          size={liveSize}
          hasGames={matches.some((m) => m.team_a_id === drawer.id || m.team_b_id === drawer.id)}
          onClose={() => setDrawer(null)}
          onSave={async (n, names) => {
            await api.updateTeam(drawer.id, n, names);
            toast.success("Equipa atualizada"); setDrawer(null); await refresh();
          }}
        />
      )}

      {prefsOpen && (
        <PlayerPreferencesDrawer
          tournamentId={tid}
          players={players}
          onClose={() => setPrefsOpen(false)}
          onUpdated={refresh}
        />
      )}

      {substituteTarget && (
        <PromptModal
          title={`Substituir "${substituteTarget.currentName}"`}
          message="O histórico de jogos e estatísticas da equipa será preservado."
          label="Nome do jogador substituto"
          placeholder="Novo nome"
          confirmLabel="Substituir"
          busy={busy}
          onConfirm={confirmSubstitute}
          onCancel={() => setSubstituteTarget(null)}
        />
      )}

      {confirm && (
        <Confirm
          title={confirm.title}
          body={confirm.body}
          danger={confirm.danger}
          label={confirm.label}
          busy={busy}
          onCancel={() => setConfirm(null)}
          onConfirm={async () => {
            setBusy(true);
            try { await confirm.run(); setConfirm(null); }
            catch (e) { toast.error(errText(e)); }
            finally { setBusy(false); }
          }}
        />
      )}
    </AppShell>
  );
}

function MetricPill({ label, value, sub, hue }: { label: string; value: string; sub: string; hue?: string }) {
  return (
    <div className="surface-card rounded-xl px-3.5 py-2.5 min-w-0">
      <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">{label}</div>
      <div className="text-sm font-black truncate mt-0.5" style={hue ? { color: hue } : undefined}>{value}</div>
      <div className="text-[11px] text-[var(--text-secondary)] truncate">{sub}</div>
    </div>
  );
}

const Empty = ({ text }: { text: string }) => (
  <div className="py-12 text-center text-[var(--text-muted)]">
    <Users size={28} className="mx-auto mb-2 opacity-35" />
    <p className="text-xs">{text}</p>
  </div>
);

function DangerRow({ title, body, action }: { title: string; body: string; action: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3 surface-subtle rounded-lg px-3.5 py-2.5">
      <div className="min-w-0">
        <div className="text-xs font-bold">{title}</div>
        <div className="text-[11px] text-[var(--text-muted)] leading-snug">{body}</div>
      </div>
      <div className="shrink-0">{action}</div>
    </div>
  );
}

function Confirm({ title, body, danger, label, busy, onCancel, onConfirm }: {
  title: string; body: string[]; danger?: boolean; label?: string; busy: boolean;
  onCancel: () => void; onConfirm: () => void;
}) {
  return (
    <div className="fixed inset-0 z-[110] grid place-items-center p-4" style={{ background: "var(--scrim)" }} onClick={onCancel}>
      <div className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise" onClick={(e) => e.stopPropagation()}>
        <div className="flex items-center gap-2 mb-3">
          <AlertTriangle size={17} style={{ color: danger ? "var(--clay)" : "var(--brass)" }} />
          <h2 className="text-base font-bold">{title}</h2>
        </div>
        <ul className="space-y-1.5 text-xs text-[var(--text-secondary)] leading-relaxed list-disc pl-4 mb-4">
          {body.map((b, i) => <li key={`${i}-${b}`}>{b}</li>)}
        </ul>
        <div className="flex justify-end gap-2">
          <button onClick={onCancel} className="btn">Cancelar</button>
          <button onClick={onConfirm} disabled={busy} className={danger ? "btn btn-danger" : "btn btn-go"}>
            {busy ? <Loader2 size={13} className="animate-spin" /> : <Check size={13} />} {label ?? "Confirmar"}
          </button>
        </div>
      </div>
    </div>
  );
}

function TeamDrawer({ team, size, hasGames, onClose, onSave }: {
  team: TeamView; size: number; hasGames: boolean;
  onClose: () => void; onSave: (name: string, names: string[] | null) => Promise<void>;
}) {
  const [name, setName] = useState(team.name ?? "");
  const [names, setNames] = useState<string[]>(() => {
    const base = team.members.map((m) => m.name);
    while (base.length < size) base.push("");
    return base.slice(0, size);
  });
  const [busy, setBusy] = useState(false);
  const stats = [
    ["V", team.wins, "var(--felt)"],
    ["E", team.draws, "var(--azure)"],
    ["D", team.losses, "var(--clay)"],
    ["J", gamesPlayed(team), "var(--brass)"],
  ] as const;

  return (
    <div className="fixed inset-0 z-[110] flex justify-end" style={{ background: "var(--scrim)" }} onClick={onClose}>
      <div className="w-full max-w-md h-full overflow-y-auto surface-overlay animate-rise p-5" onClick={(e) => e.stopPropagation()}>
        <div className="flex items-start justify-between gap-3 mb-4">
          <div className="min-w-0">
            <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)]">Equipa #{team.id}</div>
            <h2 className="text-xl font-black tracking-tight truncate">{teamLabel(team)}</h2>
          </div>
          <button onClick={onClose} className="w-8 h-8 rounded grid place-items-center hover:bg-[var(--bg-hover)] shrink-0"><X size={16} /></button>
        </div>

        <div className="grid grid-cols-4 gap-2 mb-4">
          {stats.map(([l, v, c]) => (
            <div key={l} className="rounded-lg surface-subtle px-2 py-2 text-center">
              <div className="font-mono text-lg font-black tabular-nums" style={{ color: c }}>{v}</div>
              <div className="text-[9px] font-mono uppercase text-[var(--text-muted)]">{l}</div>
            </div>
          ))}
        </div>

        <label className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] block mb-1.5">Nome da equipa</label>
        <input value={name} onChange={(e) => setName(e.target.value)} className="field mb-4" placeholder="(sem nome)" />

        <div className="flex items-center justify-between mb-1.5">
          <label className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">Plantel · {size}</label>
          {hasGames && <span className="chip" style={{ color: "var(--brass)" }}>bloqueado</span>}
        </div>

        {hasGames && (
          <p
            className="text-[11px] text-[var(--text-secondary)] mb-2 leading-snug rounded-md px-2.5 py-1.5"
            style={{ background: "color-mix(in oklab, var(--brass) 11%, transparent)", border: "1px solid color-mix(in oklab, var(--brass) 26%, transparent)" }}
          >
            Esta equipa já tem jogos. Podes mudar o nome; para trocar pessoas, usa substituir na lista ou reinicia os jogos.
          </p>
        )}

        <div className="space-y-2 mb-5">
          {names.map((n, i) => (
            <input
              key={i}
              value={n}
              disabled={hasGames}
              onChange={(e) => setNames((p) => p.map((x, j) => (j === i ? e.target.value : x)))}
              placeholder={`Pessoa ${i + 1}`}
              className="field"
            />
          ))}
        </div>

        <div className="flex gap-2">
          <button onClick={onClose} className="btn flex-1">Cancelar</button>
          <button
            disabled={busy}
            className="btn btn-go flex-1"
            onClick={async () => {
              setBusy(true);
              try { await onSave(name, hasGames ? null : names); }
              catch (e) { toast.error(e instanceof Error ? e.message : String(e)); }
              finally { setBusy(false); }
            }}
          >
            {busy ? <Loader2 size={13} className="animate-spin" /> : <Save size={13} />} Guardar
          </button>
        </div>
      </div>
    </div>
  );
}
