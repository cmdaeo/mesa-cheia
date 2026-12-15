import { useCallback, useEffect, useMemo, useState } from "react";
import { useNavigate, useParams, Link } from "react-router-dom";
import {
  Maximize2, Settings2, List, GitBranch, Play, Trophy, Smartphone, Table2,
  Search, Undo2, X, Layers, Users, Loader2, Info, KeyRound, Zap, UserX, UserPlus,
} from "lucide-react";
import { api, isDesktop } from "../lib/api";
import {
  getTournamentConfig,
  type Match, type Player, type TableConfig, type TeamView, type Tournament as T,
} from "../lib/types";
import {
  diff, eliminatedTeams, gamesPlayed, groupByRound, isBracket, isBye, isLeague,
  isReady, knockoutChampion, modeMeta, outcome, roundName, roundsOf, sortPlayers, sortTeams,
  standingsValue, statusHue, STATUS_LABEL, teamLabel, teamShort, usesManualRounds,
} from "../lib/domain";
import { rulerLabel, victoryLabel } from "../lib/scoring";
import { nextAction, progressOf, TONE, PLAYBOOK } from "../lib/playbook";
import BracketView from "../components/BracketView";
import AppShell from "../components/AppShell";
import ScoreEditor from "../components/ScoreEditor";
import ExportMenu from "../components/ExportMenu";
import ModePlaybook from "../components/ModePlaybook";
import RefereePinModal from "../components/RefereePinModal";
import PenaltyModal from "../components/PenaltyModal";
import { toast } from "../lib/toast";
import { useAuth } from "../lib/auth";

type View = "list" | "bracket";
type Filter = "all" | "draft" | "pending" | "playing" | "finished";
const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export default function Tournament() {
  const { id } = useParams();
  const navigate = useNavigate();
  const tid = Number(id);
  const { isAdmin, refresh: refreshAuth } = useAuth();

  const [t, setT] = useState<T | null>(null);
  const [matches, setMatches] = useState<Match[]>([]);
  const [teams, setTeams] = useState<TeamView[]>([]);
  const [players, setPlayers] = useState<Player[]>([]);
  const [tables, setTables] = useState<TableConfig[]>([]);
  const [missing, setMissing] = useState(false);
  const [loading, setLoading] = useState(true);
  const [view, setView] = useState<View>("list");
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [sel, setSel] = useState<Set<number>>(new Set());
  const [bulkTable, setBulkTable] = useState("1");
  const [scoring, setScoring] = useState<Match | null>(null);
  const [drawer, setDrawer] = useState<TeamView | null>(null);
  const [rules, setRules] = useState(false);
  const [pinTable, setPinTable] = useState<TableConfig | null>(null);
  const [showPenalty, setShowPenalty] = useState(false);
  
  // GAP 1 FIX: State for table picker modal before starting match
  const [pendingStartMatch, setPendingStartMatch] = useState<Match | null>(null);

  const mode = t?.mode ?? "fixed_pairs";
  const meta = modeMeta(mode);
  const pb = PLAYBOOK[mode];
  const cfg = useMemo(() => getTournamentConfig(t), [t]);
  const s = cfg.scoring;
  const bracket = isBracket(mode);
  const league = isLeague(mode);
  const manual = usesManualRounds(mode);
  const individual = mode === "rotating";
  const byPoints = league || s.victory === "points";
  const raceTarget = manual && s.victory !== "rounds";

  const progress = useCallback(
    (x: { wins: number; draws: number; losses: number }) => progressOf(s, x), [s]
  );

  const refresh = useCallback(async () => {
    refreshAuth();
    try {
      const [tt, ms, ts, ps, tbls] = await Promise.all([
        api.getTournament(tid),
        api.listMatches(tid),
        api.listTeams(tid),
        api.listPlayers(tid),
        api.listTables(tid).catch(() => []),
      ]);
      setT(tt); setMatches(ms); setTeams(ts); setPlayers(ps); setTables(tbls); setMissing(false);
    } catch (e) {
      const m = errText(e);
      if (m.includes("404") || m.toLowerCase().includes("não encontrado")) setMissing(true);
      else toast.error(m);
    } finally { setLoading(false); }
  }, [tid, refreshAuth]);

  useEffect(() => {
    if (!Number.isFinite(tid) || tid <= 0) { setMissing(true); setLoading(false); return; }
    const v = localStorage.getItem(`mc.view.${tid}`);
    if (v === "list" || v === "bracket") setView(v);
    refresh();
  }, [tid, refresh]);

  useEffect(() => {
    if (!Number.isFinite(tid) || tid <= 0) return;
    if (isDesktop) {
      const h = window.setInterval(refresh, 3500);
      return () => clearInterval(h);
    }
    let ws: WebSocket | null = null, closedSock = false, retry = 1000;
    const url = `${window.location.protocol === "https:" ? "wss:" : "ws:"}//${window.location.host}/api/ws`;
    const connect = () => {
      if (closedSock) return;
      ws = new WebSocket(url);
      ws.onmessage = (ev) => {
        try {
          const m = JSON.parse(ev.data);
          if (m?.type === "refresh" && (m.tournament_id === tid || m.tournament_id == null)) refresh();
        } catch { /* ignora */ }
      };
      ws.onclose = () => { if (!closedSock) { window.setTimeout(connect, retry); retry = Math.min(retry * 2, 15000); } };
      ws.onerror = () => {};
    };
    connect();
    return () => { closedSock = true; ws?.close(); };
  }, [tid, refresh]);

  useEffect(() => { if (Number.isFinite(tid)) localStorage.setItem(`mc.view.${tid}`, view); }, [tid, view]);

  const byRound = useMemo(() => groupByRound(matches), [matches]);
  const rounds = useMemo(() => roundsOf(matches), [matches]);
  const current = useMemo(
    () => rounds.find((r) => byRound[r].some((m) => m.status !== "finished")) ?? rounds[rounds.length - 1] ?? 0,
    [rounds, byRound]
  );
  const currentMatches = byRound[current] ?? [];
  const past = rounds.filter((r) => r !== current);
  const playingCount = matches.filter((m) => m.status === "playing").length;
  const byId = useMemo(() => new Map(teams.map((x) => [x.id, x])), [teams]);
  const rankedTeams = useMemo(() => sortTeams(teams, mode, s), [teams, mode, s]);
  const rankedPlayers = useMemo(() => sortPlayers(players, s), [players, s]);
  const championId = bracket ? knockoutChampion(matches) : null;
  const out = useMemo(() => (bracket ? eliminatedTeams(matches) : new Set<number>()), [bracket, matches]);
  const finished = t?.status === "finished";

  useEffect(() => { setSel(new Set()); }, [current]);

  const winnerName = useMemo<string | null>(() => {
    if (championId) return teamLabel(byId.get(championId), championId);
    if (raceTarget) {
      if (individual) {
        const p = rankedPlayers.find((x) => progress(x) >= s.target_wins);
        if (p) return p.name;
      } else {
        const x = rankedTeams.find((v) => progress(v) >= s.target_wins);
        if (x) return teamLabel(x);
      }
    }
    if (!finished) return null;
    if (individual) return rankedPlayers[0]?.name ?? null;
    return rankedTeams[0] ? teamLabel(rankedTeams[0]) : null;
  }, [championId, byId, raceTarget, individual, rankedPlayers, rankedTeams, progress, s.target_wins, finished]);

  const roundDone = currentMatches.length > 0 && currentMatches.every((m) => m.status === "finished");
  const canNext = isAdmin && manual && roundDone && !winnerName;

  const action = useMemo(() => nextAction({
    mode, isAdmin, status: t?.status ?? "registration", round: current,
    total: currentMatches.length,
    draft: currentMatches.filter((m) => m.status === "draft").length,
    pending: currentMatches.filter((m) => m.status === "pending").length,
    playing: currentMatches.filter((m) => m.status === "playing").length,
    finished: currentMatches.filter((m) => m.status === "finished").length,
    hasWinner: !!winnerName, scoring: s,
  }), [mode, isAdmin, t?.status, current, currentMatches, winnerName, s]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return currentMatches.filter((m) => {
      if (filter !== "all" && m.status !== filter) return false;
      if (!q) return true;
      return teamLabel(byId.get(m.team_a_id), m.team_a_id).toLowerCase().includes(q)
        || teamLabel(byId.get(m.team_b_id ?? 0), m.team_b_id).toLowerCase().includes(q)
        || String(m.table_no).includes(q)
        || (m.table_name ?? "").toLowerCase().includes(q);
    });
  }, [currentMatches, filter, query, byId]);

  const selectable = useMemo(
    () => filtered.filter((m) => m.status === "draft" && isReady(m)).map((m) => m.id), [filtered]
  );

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      const el = e.target as HTMLElement | null;
      if (el && ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName)) return;
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && canNext) { e.preventDefault(); nextRound(); }
      if (e.key === "Escape") { setScoring(null); setDrawer(null); setPinTable(null); setShowPenalty(false); setPendingStartMatch(null); }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [canNext]);

  async function guard(fn: () => Promise<unknown>, ok?: string) {
    try { await fn(); if (ok) toast.success(ok); await refresh(); }
    catch (e) { toast.error(errText(e)); }
  }
  const assign = (mid: number, n: number) => guard(() => api.assignTable(mid, n));
  const unassign = (mid: number) => guard(() => api.unassignTable(mid));
  
  // GAP 1 FIX: Intercept startMatch to prompt for table if needed
  const startMatch = async (m: Match) => {
    if (tables.length > 0 && !m.table_id && m.table_no <= 0) {
      setPendingStartMatch(m);
      return;
    }
    await guard(() => api.startMatch(m.id), "Partida iniciada");
  };

  const nextRound = () => guard(() => api.nextRound(tid), "Nova ronda gerada");
  const revert = async (mid: number) => {
    if (!window.confirm("Reverter este resultado? A classificação é recalculada.")) return;
    await guard(() => api.revertResult(mid), "Resultado revertido");
  };
  async function submitScore(a: number, b: number, resultType = "manual", sets?: [number, number][]) {
    if (!scoring) return;
    const mid = scoring.id;
    setScoring(null);
    const okLabel =
      resultType === "forfeit"
        ? "Forfeit / W.O. registado"
        : resultType === "soft_draw"
        ? "Soft Draw registado"
        : "Resultado registado";
    await guard(() => api.registerResult(mid, resultType, a, b, undefined, sets), okLabel);
  }

  async function handleAutoAssign() {
    try {
      const r = await api.autoAssignNext(tid);
      const rawItems = !r
        ? []
        : Array.isArray(r)
        ? typeof r[0] === "number"
          ? [{ match_id: r[0] as number, table_id: r[1] as number, table_name: "" }]
          : (r as [number, number][]).map((pair) => ({ match_id: pair[0], table_id: pair[1], table_name: "" }))
        : ((r as { assigned?: Array<{ id?: number; match_id?: number; table_id?: number; table_name?: string }> }).assigned ?? []);

      const assigned = rawItems.map((item) => {
        const matchId = item.match_id ?? item.id;
        const tableId = item.table_id;
        const resolvedTableName =
          item.table_name?.trim() ||
          (tableId !== undefined ? tables.find((tb) => tb.id === tableId)?.name : undefined) ||
          (tableId !== undefined ? `Mesa #${tableId}` : "Mesa");
        return { matchId, tableName: resolvedTableName };
      });

      if (assigned.length === 1) {
        toast.success(`Jogo #${assigned[0].matchId} → ${assigned[0].tableName}`);
      } else if (assigned.length > 1) {
        toast.success(
          `${assigned.length} jogos atribuídos (${assigned.map((a) => `#${a.matchId} → ${a.tableName}`).join(", ")})`
        );
      } else {
        toast.info("Nenhum jogo disponível para auto-atribuir");
      }
      await refresh();
    } catch (e) {
      toast.error(errText(e));
    }
  }

  async function handleWithdraw(teamId: number) {
    if (!window.confirm("Retirar esta equipa? Os jogos futuros ficam marcados como desistência, mas o histórico mantém-se.")) return;
    setDrawer(null);
    await guard(() => api.withdrawTeam(teamId), "Equipa retirada");
  }

  async function handleSubstitute(teamId: number, oldPlayerId: number, currentName: string) {
    const newName = window.prompt(`Substituir "${currentName}" por (novo nome):`, "");
    if (!newName?.trim()) return;
    await guard(() => api.substitutePlayer(teamId, oldPlayerId, newName.trim()), "Jogador substituído (histórico preservado)");
  }

  async function bulkAssign() {
    const start = parseInt(bulkTable, 10);
    if (!Number.isFinite(start) || start <= 0) { toast.error("Mesa inicial inválida"); return; }
    let n = start, done = 0;
    for (const mid of [...sel]) {
      try { await api.assignTable(mid, n); done++; n++; }
      catch (e) { toast.error(errText(e)); break; }
    }
    setSel(new Set());
    await refresh();
    if (done) toast.success(`${done} mesa(s) atribuída(s)`);
  }

  async function openBig() {
    const url = `/tournament/${tid}/bigscreen`;
    if (isDesktop) {
      try {
        const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
        const label = `bigscreen-${tid}`;
        const ex = await WebviewWindow.getByLabel(label);
        if (ex) { await ex.setFocus(); return; }
        new WebviewWindow(label, { url, title: `Mesa Cheia - ${t?.name ?? "Painel"}`, width: 1440, height: 900 });
        return;
      } catch { navigate(url); return; }
    }
    window.open(url, "_blank", "noopener,noreferrer");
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

  const activeDrawer = drawer ? (byId.get(drawer.id) ?? drawer) : null;

  const subtitle = bracket
    ? `${roundName(current, rounds.length)} · ${matches.filter((m) => m.status === "finished").length}/${matches.length} jogos · ${rulerLabel(s)}`
    : league
    ? `Jornada ${current} de ${rounds.length} · ${playingCount} em jogo · ${rulerLabel(s)}`
    : `${playingCount} mesa(s) a jogar · ronda ${current} · ${victoryLabel(s, mode)}`;

  return (
    <AppShell wide title={t?.name ?? "…"} subtitle={subtitle} showBack
      actions={
        <div className="flex items-center gap-1.5">
          {isAdmin && tables.length > 0 && (
            <button onClick={handleAutoAssign} className="btn" title="Auto-atribuir próxima mesa">
              <Zap size={14} /><span className="hidden sm:inline">Auto</span>
            </button>
          )}
          {isAdmin && (
            <button onClick={() => setShowPenalty(true)} className="btn" title="Aplicar penalização">
              <UserX size={14} /><span className="hidden sm:inline">Penalizar</span>
            </button>
          )}
          {isAdmin && <ExportMenu tournamentId={tid} tournamentName={t?.name ?? "torneio"} />}
          <Link to={`/tournament/${tid}/manage`} className="btn" title="Editar formato, equipas e pontuação">
            <Settings2 size={14} /><span className="hidden sm:inline">Gestão</span>
          </Link>
          {isDesktop && (
            <Link to={`/session/${tid}`} className="btn" title="Acesso remoto">
              <Smartphone size={14} /><span className="hidden sm:inline">Remoto</span>
            </Link>
          )}
          <button onClick={openBig} className="btn">
            <Maximize2 size={14} /><span className="hidden sm:inline">Ecrã grande</span>
          </button>
        </div>
      }
    >
      {winnerName && (
        <div className="mb-4 p-5 rounded-xl relative overflow-hidden flex items-center gap-4 flex-wrap animate-rise"
          style={{ border: "2px solid var(--brass)", background: "color-mix(in oklab, var(--brass) 12%, transparent)" }}>
          <div className="absolute inset-0 champion-sheen pointer-events-none" />
          <Trophy className="w-11 h-11 shrink-0 relative z-10" style={{ color: "var(--brass)" }} />
          <div className="min-w-0 flex-1 relative z-10">
            <div className="text-[10px] font-mono uppercase tracking-[0.2em] font-bold" style={{ color: "var(--brass)" }}>
              {bracket ? "Campeão do quadro" : league ? "Vencedor da liga" : "Vencedor do torneio"}
            </div>
            <div className="text-2xl sm:text-3xl font-black truncate tracking-tight">{winnerName}</div>
          </div>
          <div className="font-mono text-lg font-black relative z-10" style={{ color: "var(--brass)" }}>
            {bracket ? "🏆 FINAL" : victoryLabel(s, mode).toUpperCase()}
          </div>
        </div>
      )}

      {!loading && (
        <div className="mb-4 rounded-xl px-4 py-3 flex items-start gap-3"
          style={{
            background: `color-mix(in oklab, ${TONE[action.tone]} 10%, var(--bg-surface))`,
            border: `1px solid color-mix(in oklab, ${TONE[action.tone]} 32%, transparent)`,
          }}>
          <span className="w-7 h-7 rounded-lg grid place-items-center shrink-0"
            style={{ background: `color-mix(in oklab, ${TONE[action.tone]} 20%, transparent)`, color: TONE[action.tone] }}>
            <Info size={14} />
          </span>
          <div className="min-w-0 flex-1">
            <div className="text-xs font-bold" style={{ color: TONE[action.tone] }}>{action.title}</div>
            <p className="text-[11px] text-[var(--text-secondary)] leading-snug mt-0.5">{action.detail}</p>
          </div>
          <button onClick={() => setRules((v) => !v)} className="btn h-8 px-2.5 shrink-0">
            {rules ? "Fechar regras" : "Como funciona"}
          </button>
        </div>
      )}

      {rules && pb && (
        <div className="mb-4 animate-rise">
          <ModePlaybook mode={mode} teamSize={cfg.team_size}
            participants={individual ? players.length : teams.length} scoring={s} />
        </div>
      )}

      <div className="grid grid-cols-1 xl:grid-cols-[1fr_330px] gap-5 items-start">
        <div className="space-y-4 min-w-0">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="seg">
              <button className="seg-item px-3" data-on={view === "list"} onClick={() => setView("list")}>
                <List size={13} /> Lista
              </button>
              <button className="seg-item px-3" data-on={view === "bracket"} onClick={() => setView("bracket")}>
                <GitBranch size={13} /> {bracket ? "Quadro" : "Jornadas"}
              </button>
            </div>
            <div className="flex items-center gap-1.5">
              {t?.status === "registration" && (
                <button onClick={() => navigate(`/registration/${tid}`)} className="btn btn-wine">
                  <Play size={13} /> Inscrições
                </button>
              )}
              {canNext && (
                <button onClick={nextRound} className="btn btn-go" title="Ctrl+Enter">
                  <Play size={13} /> Próxima ronda
                </button>
              )}
            </div>
          </div>

          {view === "list" && current > 0 && (
            <div className="flex items-center gap-2 flex-wrap">
              <div className="relative flex-1 min-w-[170px]">
                <Search size={13} className="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)]" />
                <input value={query} onChange={(e) => setQuery(e.target.value)}
                  placeholder="Filtrar por equipa ou mesa…" className="field h-9 pl-8 text-xs" />
              </div>
              <select value={filter} onChange={(e) => setFilter(e.target.value as Filter)} className="field h-9 w-auto text-xs">
                <option value="all">Todos</option>
                <option value="draft">Sem mesa</option>
                <option value="pending">À espera</option>
                <option value="playing">A jogar</option>
                <option value="finished">Terminados</option>
              </select>
              {selectable.length > 0 && (
                <button onClick={() => setSel((v) => (v.size === selectable.length ? new Set() : new Set(selectable)))} className="btn h-9">
                  <Layers size={13} /> {sel.size === selectable.length ? "Limpar" : "Selecionar"}
                </button>
              )}
            </div>
          )}

          {view === "list" && sel.size > 0 && (
            <div className="rounded-lg px-3 py-2.5 flex items-center gap-2 flex-wrap animate-rise"
              style={{ background: "color-mix(in oklab, var(--wine) 10%, transparent)", border: "1px solid color-mix(in oklab, var(--wine) 28%, transparent)" }}>
              <span className="text-xs font-bold" style={{ color: "var(--wine)" }}>{sel.size} jogo(s)</span>
              <span className="text-xs text-[var(--text-secondary)]">mesas a partir de</span>
              <input type="number" min="1" value={bulkTable} onChange={(e) => setBulkTable(e.target.value)}
                className="field h-8 w-20 text-xs font-mono" />
              <button onClick={bulkAssign} className="btn btn-wine h-8"><Table2 size={12} /> Atribuir em série</button>
              <button onClick={() => setSel(new Set())} className="btn h-8 px-2"><X size={12} /></button>
            </div>
          )}

          {loading ? (
            <div className="surface-card rounded-xl p-14 text-center text-xs font-mono text-[var(--text-muted)] flex items-center justify-center gap-2">
              <Loader2 size={14} className="animate-spin" /> A carregar torneio…
            </div>
          ) : current === 0 ? (
            <div className="surface-card rounded-xl p-14 text-center">
              <p className="text-sm font-bold mb-1">Torneio ainda não arrancou</p>
              <p className="text-xs text-[var(--text-secondary)] mb-4">Inscreve os participantes e inicia a primeira ronda.</p>
              <button onClick={() => navigate(`/registration/${tid}`)} className="btn btn-wine">
                <Play size={13} /> Ir para inscrições
              </button>
            </div>
          ) : view === "bracket" ? (
            <BracketView matches={matches} teams={teams} mode={mode} isAdmin={isAdmin}
              onAssign={assign} onUnassign={unassign} onStart={(mid) => {
                const m = matches.find(x => x.id === mid);
                if (m) startMatch(m);
              }} onRevert={revert} onScore={setScoring} />
          ) : (
            <div className="space-y-2.5">
              <div className="text-[11px] font-mono uppercase tracking-wider text-[var(--text-secondary)] font-bold px-1">
                {bracket ? roundName(current, rounds.length) : league ? `Jornada ${String(current).padStart(2, "0")}` : `Ronda ${String(current).padStart(2, "0")}`} · {filtered.length} jogo(s)
              </div>
              {filtered.length === 0 ? (
                <div className="surface-card rounded-xl p-10 text-center text-xs text-[var(--text-muted)]">
                  Nenhum jogo corresponde ao filtro.
                </div>
              ) : filtered.map((m) => (
                <Row key={m.id} m={m} byId={byId} tables={tables} isAdmin={isAdmin}
                  showTarget={raceTarget} target={s.target_wins} progress={progress}
                  selected={sel.has(m.id)}
                  onToggle={() => setSel((v) => { const n = new Set(v); if (n.has(m.id)) n.delete(m.id); else n.add(m.id); return n; })}
                  onAssign={assign} onUnassign={unassign} onStart={() => startMatch(m)} onRevert={revert} onScore={setScoring}
                  onPin={setPinTable} />
              ))}
            </div>
          )}

          {past.length > 0 && view === "list" && (
            <details className="surface-card rounded-xl overflow-hidden">
              <summary className="px-4 py-3 cursor-pointer list-none flex items-center justify-between text-xs font-bold text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] [&::-webkit-details-marker]:hidden">
                <span>Histórico · {past.length} ronda(s)</span>
                <span className="text-[10px] font-mono">ver</span>
              </summary>
              <div className="border-t border-[var(--border-subtle)] divide-y divide-[var(--border-subtle)]">
                {past.slice().reverse().map((r) => (
                  <div key={r} className="p-3">
                    <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] mb-1.5 font-bold">
                      {bracket ? roundName(r, rounds.length) : `Ronda ${String(r).padStart(2, "0")}`}
                    </div>
                    <div className="space-y-1">
                      {byRound[r].map((m) => {
                        const w = outcome(m);
                        return (
                          <div key={m.id} className="flex items-center gap-2 text-xs py-1 px-2 rounded hover:bg-[var(--bg-subtle)]">
                            <span className={`truncate flex-1 ${w === "a" ? "font-bold" : "text-[var(--text-secondary)]"}`}>
                              {teamLabel(byId.get(m.team_a_id), m.team_a_id)}
                            </span>
                            <div className="shrink-0 text-center">
                              <span className="font-mono tabular-nums font-bold">{m.score_a ?? "-"} : {m.score_b ?? "-"}</span>
                              {m.sets && m.sets.length > 0 && (
                                <div className="text-[9px] font-mono text-[var(--text-muted)] tabular-nums">
                                  ({m.sets.map((st) => `${st.a}-${st.b}`).join(", ")})
                                </div>
                              )}
                            </div>
                            <span className={`truncate flex-1 text-right ${w === "b" ? "font-bold" : "text-[var(--text-secondary)]"}`}>
                              {isBye(m) ? "Isento" : teamLabel(byId.get(m.team_b_id ?? 0), m.team_b_id)}
                            </span>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                ))}
              </div>
            </details>
          )}
        </div>

        <aside className="space-y-2 xl:sticky xl:top-20">
          <div className="flex items-center justify-between px-1">
            <span className="text-[11px] font-mono uppercase tracking-wider font-bold" style={{ color: meta.hue }}>
              {individual ? "Individual" : league ? "Classificação" : "Percurso"}
            </span>
            <span className="text-[10px] font-mono text-[var(--text-muted)] uppercase">{byPoints ? "Pts" : "Vit"}</span>
          </div>

          {individual
            ? rankedPlayers.map((p, i) => {
                const champ = winnerName === p.name;
                return (
                  <div key={p.id} className="surface-card rounded-lg px-3 py-2 flex items-center gap-2"
                    style={champ ? { background: "color-mix(in oklab, var(--brass) 12%, transparent)" } : undefined}>
                    <span className="font-mono text-xs font-bold text-[var(--text-muted)] w-6">{String(i + 1).padStart(2, "0")}</span>
                    <span className="flex-1 min-w-0 truncate text-sm font-medium">{p.name}</span>
                    <span className="font-mono font-black text-sm" style={{ color: champ ? "var(--brass)" : "var(--felt)" }}>
                      {standingsValue(p, mode, s)}
                      {raceTarget && <span className="text-[var(--text-muted)] text-[10px] font-normal">/{s.target_wins}</span>}
                    </span>
                  </div>
                );
              })
            : rankedTeams.map((x, i) => {
                const champ = championId === x.id || (finished && i === 0 && !!winnerName);
                const gone = out.has(x.id);
                return (
                  <button key={x.id} onClick={() => setDrawer(x)}
                    className="w-full surface-card rounded-lg px-3 py-2 flex items-center gap-2 text-left hover:border-[var(--border-strong)] transition"
                    style={champ ? { background: "color-mix(in oklab, var(--brass) 14%, transparent)" } : gone ? { opacity: 0.5 } : undefined}>
                    <span className="font-mono text-xs font-bold text-[var(--text-muted)] w-6">{String(i + 1).padStart(2, "0")}</span>
                    <span className="flex-1 min-w-0 truncate text-sm font-medium">{teamShort(x)}</span>
                    {champ && <span className="text-sm shrink-0">🏆</span>}
                    {gone && !champ && <span className="chip shrink-0" style={{ color: "var(--clay)" }}>Fora</span>}
                    <span className="font-mono font-black text-sm shrink-0" style={{ color: champ ? "var(--brass)" : "var(--felt)" }}>
                      {standingsValue(x, mode, s)}
                      {raceTarget && <span className="text-[var(--text-muted)] text-[10px] font-normal">/{s.target_wins}</span>}
                    </span>
                  </button>
                );
              })}

          {teams.length === 0 && players.length === 0 && (
            <div className="surface-card rounded-lg p-6 text-center text-xs text-[var(--text-muted)]">Ainda sem participantes.</div>
          )}

          <div className="surface-card rounded-lg px-3 py-2.5 text-[10px] font-mono text-[var(--text-muted)] leading-relaxed">
            <div>{rulerLabel(s)}</div>
            <div>tabela {s.win_points}/{s.draw_points}/{s.loss_points} · {victoryLabel(s, mode)}</div>
            <div className="mt-1 pt-1 border-t border-[var(--border-subtle)] normal-case font-sans text-[11px] text-[var(--text-secondary)]">
              {pb?.pillars[1].detail}
            </div>
          </div>

          <Link to={`/tournament/${tid}/manage`} className="btn w-full">
            <Users size={13} /> Gerir equipas e formato
          </Link>
        </aside>
      </div>

      {scoring && (
        <div className="fixed inset-0 z-[100] grid place-items-center p-4" style={{ background: "var(--scrim)" }} onClick={() => setScoring(null)}>
          <div className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise" onClick={(e) => e.stopPropagation()}>
            <div className="flex items-center justify-between mb-3 pb-2 border-b border-[var(--border-subtle)]">
              <h2 className="text-base font-bold">Registar resultado</h2>
              <button onClick={() => setScoring(null)} className="w-7 h-7 rounded grid place-items-center hover:bg-[var(--bg-hover)]"><X size={16} /></button>
            </div>
            <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] mb-3">
              {scoring.table_name ? scoring.table_name : scoring.table_no > 0 ? `Mesa ${scoring.table_no}` : "Sem mesa"} ·{" "}
              {bracket ? roundName(scoring.round, rounds.length) : `Ronda ${scoring.round}`}
            </div>
            <ScoreEditor
              teamAName={teamLabel(byId.get(scoring.team_a_id), scoring.team_a_id)}
              teamBName={teamLabel(byId.get(scoring.team_b_id ?? 0), scoring.team_b_id)}
              sizeA={byId.get(scoring.team_a_id)?.members.length ?? 1}
              sizeB={byId.get(scoring.team_b_id ?? 0)?.members.length ?? 1}
              scoring={s}
              mode={mode}
              isAdmin={isAdmin}
              onSubmit={submitScore}
            />
          </div>
        </div>
      )}

      {/* GAP 1 FIX: Table Picker Modal for "Começar partida" */}
      {pendingStartMatch && (
        <div className="fixed inset-0 z-[100] grid place-items-center p-4" style={{ background: "var(--scrim)" }} onClick={() => setPendingStartMatch(null)}>
          <div className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise" onClick={(e) => e.stopPropagation()}>
            <h2 className="text-base font-bold mb-3">Atribuir mesa para começar</h2>
            <p className="text-xs text-[var(--text-secondary)] mb-4">
              Escolhe uma mesa livre ou inicia a partida sem mesa atribuída.
            </p>
            <div className="space-y-2 mb-4 max-h-60 overflow-y-auto">
              {tables.filter(t => t.is_active).map(t => (
                <button
                  key={t.id}
                  onClick={async () => {
                    await api.assignTable(pendingStartMatch.id, t.display_order);
                    await guard(() => api.startMatch(pendingStartMatch.id), "Partida iniciada");
                    setPendingStartMatch(null);
                  }}
                  className="w-full text-left px-3 py-2 rounded-md surface-subtle hover:bg-[var(--bg-hover)] transition text-sm font-medium"
                >
                  {t.name}
                </button>
              ))}
            </div>
            <div className="flex gap-2">
              <button onClick={() => setPendingStartMatch(null)} className="btn flex-1">Cancelar</button>
              <button
                onClick={async () => {
                  await guard(() => api.startMatch(pendingStartMatch.id), "Partida iniciada");
                  setPendingStartMatch(null);
                }}
                className="btn btn-go flex-1"
              >
                Começar sem mesa
              </button>
            </div>
          </div>
        </div>
      )}

      {activeDrawer && (
        <div className="fixed inset-0 z-[100] flex justify-end" style={{ background: "var(--scrim)" }} onClick={() => setDrawer(null)}>
          <div className="w-full max-w-md h-full overflow-y-auto surface-overlay animate-rise p-5" onClick={(e) => e.stopPropagation()}>
            <div className="flex items-start justify-between gap-3 mb-4">
              <div className="min-w-0">
                <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)]">Equipa #{activeDrawer.id}</div>
                <h2 className="text-xl font-black tracking-tight truncate">{teamLabel(activeDrawer)}</h2>
              </div>
              <button onClick={() => setDrawer(null)} className="w-8 h-8 rounded grid place-items-center hover:bg-[var(--bg-hover)] shrink-0"><X size={16} /></button>
            </div>
            <div className="grid grid-cols-4 gap-2 mb-4">
              {([["V", activeDrawer.wins, "var(--felt)"], ["E", activeDrawer.draws, "var(--azure)"],
                 ["D", activeDrawer.losses, "var(--clay)"], ["DG", diff(activeDrawer), "var(--brass)"]] as const)
                .map(([l, v, c]) => (
                  <div key={l} className="rounded-lg surface-subtle px-2 py-2 text-center">
                    <div className="font-mono text-lg font-black tabular-nums" style={{ color: c }}>{v}</div>
                    <div className="text-[9px] font-mono uppercase text-[var(--text-muted)]">{l}</div>
                  </div>
                ))}
            </div>
            <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)] mb-2">Plantel · {activeDrawer.members.length}</div>
            <div className="space-y-1.5 mb-5">
              {activeDrawer.members.map((m) => (
                <div key={m.player_id} className="flex items-center gap-1.5">
                  <span className="px-2.5 py-1 rounded-md text-xs font-medium surface-subtle flex-1 truncate">{m.name}</span>
                  {isAdmin && (
                    <button
                      onClick={() => handleSubstitute(activeDrawer.id, m.player_id, m.name)}
                      className="w-7 h-7 rounded grid place-items-center text-[var(--text-muted)] hover:text-[var(--azure)] hover:bg-[color-mix(in_oklab,var(--azure)_12%,transparent)]"
                      title="Substituir jogador (preserva histórico)"
                    >
                      <UserPlus size={12} />
                    </button>
                  )}
                </div>
              ))}
            </div>
            <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)] mb-2">Percurso</div>
            <div className="space-y-1.5">
              {matches.filter((m) => m.team_a_id === activeDrawer.id || m.team_b_id === activeDrawer.id)
                .sort((a, b) => b.round - a.round)
                .map((m) => {
                  const isA = m.team_a_id === activeDrawer.id;
                  const opp = isA ? m.team_b_id : m.team_a_id;
                  const w = outcome(m);
                  const won = (isA && w === "a") || (!isA && w === "b");
                  const drew = w === "draw";
                  const tone = m.status !== "finished" ? "var(--text-muted)" : won ? "var(--felt)" : drew ? "var(--azure)" : "var(--clay)";
                  
                  // GAP 3 FIX: Invert score orientation so wins always read from the selected team's side
                  const [scoreOwn, scoreOpp] = isA 
                    ? [m.score_a, m.score_b] 
                    : [m.score_b, m.score_a];

                  return (
                    <div key={m.id} className="surface-card rounded-lg px-3 py-2 flex items-center gap-2">
                      <span className="chip shrink-0" style={{ color: tone }}>
                        {m.status !== "finished" ? STATUS_LABEL[m.status] : won ? "V" : drew ? "E" : "D"}
                      </span>
                      <span className="text-xs flex-1 truncate">{isBye(m) ? "Isento (bye)" : teamLabel(byId.get(opp ?? 0), opp)}</span>
                      <span className="font-mono text-xs font-bold tabular-nums shrink-0">
                        {scoreOwn ?? "-"}:{scoreOpp ?? "-"}
                      </span>
                      <span className="text-[9px] font-mono text-[var(--text-muted)] shrink-0">R{m.round}</span>
                    </div>
                  );
                })}
              {gamesPlayed(activeDrawer) === 0 && <p className="text-xs text-[var(--text-muted)]">Ainda sem jogos concluídos.</p>}
            </div>
            <div className="flex gap-2 mt-5">
              {isAdmin && (
                <button onClick={() => handleWithdraw(activeDrawer.id)} className="btn btn-danger flex-1">
                  <UserX size={13} /> Retirar equipa
                </button>
              )}
              <Link to={`/tournament/${tid}/manage`} className="btn flex-1"><Settings2 size={13} /> Editar na Gestão</Link>
            </div>
          </div>
        </div>
      )}

      {pinTable && (
        <RefereePinModal table={pinTable} onClose={() => setPinTable(null)} />
      )}
      {showPenalty && (
        <PenaltyModal
          teams={teams}
          players={players}
          onClose={() => setShowPenalty(false)}
          onApplied={refresh}
        />
      )}
    </AppShell>
  );
}

function Row({ m, byId, tables, isAdmin, showTarget, target, progress, selected,
  onToggle, onAssign, onUnassign, onStart, onRevert, onScore, onPin }: {
  m: Match; byId: Map<number, TeamView>; tables: TableConfig[]; isAdmin: boolean;
  showTarget: boolean; target: number;
  progress: (x: { wins: number; draws: number; losses: number }) => number;
  selected: boolean; onToggle: () => void;
  onAssign: (id: number, n: number) => void; onUnassign: (id: number) => void;
  onStart: (m: Match) => void; onRevert: (id: number) => void; onScore: (m: Match) => void;
  onPin: (table: TableConfig) => void;
}) {
  const [table, setTable] = useState("");
  const [showTableInput, setShowTableInput] = useState(false);
  const ready = isReady(m), bye = isBye(m), w = outcome(m);
  const hasTable = (m.table_id !== null && m.table_id > 0) || m.table_no > 0;
  const canSelect = isAdmin && m.status === "draft" && ready;
  const canAssign = isAdmin && ready && (m.status === "draft" || (m.status === "pending" && !hasTable));
  const canStart = isAdmin && m.status === "pending" && ready;
  const canScore = isAdmin && m.status === "playing" && ready;
  const canRevert = isAdmin && m.status === "finished" && !bye;

  const tableCfg =
    (m.table_id ? tables.find((tb) => tb.id === m.table_id) : null) ??
    (m.table_no > 0
      ? tables.find((tb) => tb.display_order === m.table_no || tb.name === `Mesa ${m.table_no}`) ?? null
      : null);

  const resultType = m.result_type;
  const isWoResult =
    resultType === "forfeit" ||
    resultType === "forfeit_a" ||
    resultType === "forfeit_b" ||
    resultType === "wo_a" ||
    resultType === "wo_b";
  const statusText = isWoResult
    ? "Forfeit / W.O."
    : resultType === "soft_draw"
    ? "Soft Draw"
    : resultType === "withdrawal"
    ? "Desistência"
    : bye
    ? "Isento"
    : STATUS_LABEL[m.status] ?? m.status;

  const near = (id: number | null) => {
    if (!showTarget || !id || m.status === "finished") return false;
    const x = byId.get(id);
    return !!x && progress(x) >= target - 1;
  };

  return (
    <div className="surface-card rounded-xl transition"
      style={m.status === "playing"
        ? { borderColor: "color-mix(in oklab, var(--felt) 45%, var(--border-subtle))" }
        : selected ? { borderColor: "var(--wine)" } : undefined}>
      <div className="flex items-start gap-3 px-4 py-3">
        {canSelect && (
          <input type="checkbox" checked={selected} onChange={onToggle}
            className="mt-1 w-4 h-4 accent-[var(--wine)] shrink-0" aria-label="Selecionar jogo" />
        )}
        <div className="flex-1 min-w-0">
          <div className="flex items-center gap-2 mb-1.5 flex-wrap">
            <span className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] flex items-center gap-1">
              <Table2 size={10} />
              {m.table_name
                ? m.table_name
                : tableCfg?.name
                ? tableCfg.name
                : m.table_no > 0
                ? `Mesa ${String(m.table_no).padStart(2, "0")}`
                : "Sem mesa"}
            </span>
            <span
              className="chip"
              style={{ color: resultType === "soft_draw" ? "var(--azure)" : statusHue(m.status) }}
            >
              {m.status === "playing" && <span className="w-1.5 h-1.5 rounded-full bg-current animate-live" />}
              {statusText}
            </span>
            {m.bracket_position !== null && (
              <span className="text-[10px] font-mono text-[var(--text-muted)]">J{m.bracket_position + 1}</span>
            )}
            {m.sets && m.sets.length > 0 && (
              <span className="text-[10px] font-mono text-[var(--text-muted)] tabular-nums">
                ({m.sets.map((st) => `${st.a}-${st.b}`).join(", ")})
              </span>
            )}
          </div>
          <Line name={m.team_a_id > 0 ? teamLabel(byId.get(m.team_a_id), m.team_a_id) : "A definir"}
            score={m.score_a} win={w === "a"} muted={m.team_a_id <= 0} near={near(m.team_a_id)} />
          <Line name={bye ? "Isento (bye)" : m.team_b_id && m.team_b_id > 0 ? teamLabel(byId.get(m.team_b_id), m.team_b_id) : "A definir"}
            score={m.score_b} win={w === "b"} muted={!bye && (!m.team_b_id || m.team_b_id <= 0)} near={near(m.team_b_id)} />
        </div>
        <div className="flex items-center gap-1 shrink-0">
          {isAdmin && m.status === "playing" && tableCfg && (
            <button
              onClick={() => onPin(tableCfg)}
              className="btn h-8 px-2 text-[var(--text-muted)] hover:text-[var(--wine)]"
              title="Gerar PIN de árbitro para esta mesa"
            >
              <KeyRound size={13} />
            </button>
          )}
          {canRevert && (
            <button onClick={() => onRevert(m.id)} className="btn h-8 px-2 hover:text-[var(--clay)]" title="Reverter resultado">
              <Undo2 size={13} />
            </button>
          )}
        </div>
      </div>

      {canAssign && m.status === "draft" && (
        <form onSubmit={(e) => { e.preventDefault(); const n = parseInt(table, 10); if (n > 0) { onAssign(m.id, n); setTable(""); } }}
          className="px-4 pb-3 flex gap-2">
          <input type="number" min="1" placeholder="Mesa #" value={table} onChange={(e) => setTable(e.target.value)}
            className="field h-9 w-28 font-mono text-sm" />
          <button type="submit" disabled={!table || parseInt(table, 10) <= 0} className="btn btn-wine h-9">Atribuir mesa</button>
        </form>
      )}
      {canStart && (
        <div className="px-4 pb-3 space-y-2">
          <div className="flex gap-2">
            {hasTable ? (
              <button onClick={() => onUnassign(m.id)} className="btn h-9 px-2.5" title="Retirar mesa"><Undo2 size={13} /></button>
            ) : (
              <button type="button" onClick={() => setShowTableInput((v) => !v)} className="btn h-9 px-2.5" title="Atribuir mesa">
                <Table2 size={13} /> Mesa
              </button>
            )}
           <button onClick={() => onStart(m)} className="btn btn-go h-9 flex-1"><Play size={13} /> Começar partida</button>
          </div>
          {canAssign && showTableInput && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                const n = parseInt(table, 10);
                if (n > 0) {
                  onAssign(m.id, n);
                  setTable("");
                  setShowTableInput(false);
                }
              }}
              className="flex gap-2"
            >
              <input type="number" min="1" placeholder="Mesa #" value={table} onChange={(e) => setTable(e.target.value)}
                className="field h-8 w-28 font-mono text-xs" />
              <button type="submit" disabled={!table || parseInt(table, 10) <= 0} className="btn btn-wine h-8 text-xs">Atribuir</button>
            </form>
          )}
        </div>
      )}
      {canScore && (
        <div className="px-4 pb-3">
          <button onClick={() => onScore(m)} className="btn btn-solid w-full h-9">Lançar resultado</button>
        </div>
      )}
      {!ready && !bye && (
        <div className="px-4 pb-3 text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
          Aguarda apuramento dos participantes
        </div>
      )}
    </div>
  );
}

function Line({ name, score, win, muted, near }: { name: string; score: number | null; win: boolean; muted: boolean; near?: boolean }) {
  return (
    <div className="flex items-center gap-2">
      <span className={`font-semibold truncate flex-1 ${muted ? "italic text-[var(--text-muted)]" : ""}`}
        style={win ? { color: "var(--felt)" } : undefined} title={name}>{name}</span>
      {near && <span className="chip shrink-0" style={{ color: "var(--brass)" }}>Match point</span>}
      <span className="font-mono text-sm font-black tabular-nums shrink-0" style={{ color: win ? "var(--felt)" : "var(--text-muted)" }}>
        {score ?? "-"}
      </span>
    </div>
  );
}