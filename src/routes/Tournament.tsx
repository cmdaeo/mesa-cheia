import { useCallback, useEffect, useMemo, useState } from "react";
import { useNavigate, useParams, Link } from "react-router-dom";
import {
  Maximize2, Settings2, List, GitBranch, Play, Trophy, Smartphone, Table2,
  Search, Undo2, X, Layers, Users, Loader2, Info,
} from "lucide-react";
import { api, isDesktop } from "../lib/api";
import { getTournamentConfig, type Match, type Player, type TeamWithPlayers, type Tournament as T } from "../lib/types";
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
import { toast } from "../lib/toast";
import { useAuth } from "../lib/auth";

type View = "list" | "bracket";
type Filter = "all" | "draft" | "pending" | "playing" | "finished";
const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

// Update the Match Card rendering in Tournament.tsx:

// 1. Fetch table names if needed, or map them from a joined state.
// Assuming you have a `tables` state or can derive `table_name` from the match.

function Card({ m, byId, isAdmin, onAssign, onUnassign, onStart, onRevert, onScore }: any) {
  const [table, setTable] = useState("");
  const ready = m.team_a_id > 0 && !!m.team_b_id && m.team_b_id > 0;
  const bye = m.result_type === "bye" || m.result_type === "knockout_bye";
  const w = m.status === "finished" ? (m.score_a! > m.score_b! ? "a" : m.score_b! > m.score_a! ? "b" : "draw") : null;
  
  const canAssign = isAdmin && m.status === "draft" && ready;
  const canStart = isAdmin && m.status === "pending";
  const canScore = isAdmin && m.status === "playing" && ready;
  const canRevert = isAdmin && m.status === "finished" && !bye;

  // Determine display status
  let displayStatus = m.status === "draft" ? "Sem mesa" : 
                      m.status === "pending" ? "À espera" : 
                      m.status === "playing" ? "A jogar" : "Terminado";
  if (m.result_type === "forfeit") displayStatus = "Forfeit";
  if (m.result_type === "withdrawal") displayStatus = "Desistência";
  if (bye) displayStatus = "Isento";

  return (
    <div className={`bracket-card ${m.status === "playing" ? "is-live" : ""} ${!ready && !bye ? "is-void" : ""}`}>
      <div className="flex justify-between items-center gap-2 px-2.5 py-1.5 border-b border-[var(--border-subtle)] bg-[var(--bg-subtle)] text-[9px] font-mono uppercase tracking-widest">
        <span className="font-bold flex items-center gap-1">
          <Table2 size={10} />
          {m.table_no > 0 ? `Mesa ${String(m.table_no).padStart(2, "0")}` : "Sem mesa"}
        </span>
        <div className="flex items-center gap-1.5">
          <span style={{ color: statusHue(m.status) }} className="font-bold">{displayStatus}</span>
          {canRevert && (
            <button onClick={() => onRevert(m.id)} className="text-[var(--text-muted)] hover:text-[var(--clay)] transition" title="Reverter resultado">
              <Undo2 size={12} />
            </button>
          )}
        </div>
      </div>
      
      <Slot name={m.team_a_id > 0 ? teamShort(byId.get(m.team_a_id), m.team_a_id) : "A definir"} 
            score={m.score_a} win={w === "a"} lose={w === "b"} blank={m.team_a_id <= 0} />
      <div className="border-t border-[var(--border-subtle)]" />
      <Slot name={bye ? "Isento (bye)" : m.team_b_id && m.team_b_id > 0 ? teamShort(byId.get(m.team_b_id), m.team_b_id) : "A definir"}
            score={m.score_b} win={w === "b"} lose={w === "a"} blank={!bye && (!m.team_b_id || m.team_b_id <= 0)} />

      {canScore && (
        <div className="p-2 border-t border-[var(--border-subtle)]">
          <button onClick={() => onScore(m)} className="btn btn-solid w-full h-8">Lançar resultado</button>
        </div>
      )}
      {canAssign && (
        <form onSubmit={(e) => { e.preventDefault(); const n = parseInt(table, 10); if (n > 0) { onAssign(m.id, n); setTable(""); } }}
          className="p-2 border-t border-[var(--border-subtle)] flex gap-1.5">
          <input type="number" min="1" placeholder="Nº" value={table} onChange={(e) => setTable(e.target.value)}
            className="w-16 h-8 px-2 text-xs font-mono rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none" />
          <button type="submit" disabled={!table || parseInt(table, 10) <= 0} className="btn btn-wine flex-1 h-8">Atribuir mesa</button>
        </form>
      )}
      {canStart && (
        <div className="p-2 border-t border-[var(--border-subtle)] flex gap-1.5">
          <button onClick={() => onUnassign(m.id)} className="btn h-8 px-2.5" title="Retirar mesa"><Undo2 size={12} /></button>
          <button onClick={() => onStart(m.id)} className="btn btn-go flex-1 h-8"><Play size={12} /> Iniciar</button>
        </div>
      )}
      {!ready && !bye && (
        <div className="px-2.5 py-1.5 border-t border-[var(--border-subtle)] text-[9px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
          Aguarda apuramento
        </div>
      )}
      {(m.result_type === "forfeit" || m.result_type === "withdrawal") && (
        <div className="px-2.5 py-1.5 border-t border-[var(--border-subtle)] text-[9px] font-mono uppercase tracking-wider text-[var(--clay)]">
          {m.result_type === "forfeit" ? "Forfeit aplicado" : "Desistência registada"}
        </div>
      )}
    </div>
  );
}

export default function Tournament() {
  const { id } = useParams();
  const navigate = useNavigate();
  const tid = Number(id);
  const { isAdmin, refresh: refreshAuth } = useAuth();

  const [t, setT] = useState<T | null>(null);
  const [matches, setMatches] = useState<Match[]>([]);
  const [teams, setTeams] = useState<TeamWithPlayers[]>([]);
  const [players, setPlayers] = useState<Player[]>([]);
  const [missing, setMissing] = useState(false);
  const [loading, setLoading] = useState(true);
  const [view, setView] = useState<View>("list");
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [sel, setSel] = useState<Set<number>>(new Set());
  const [bulkTable, setBulkTable] = useState("1");
  const [scoring, setScoring] = useState<Match | null>(null);
  const [drawer, setDrawer] = useState<TeamWithPlayers | null>(null);
  const [rules, setRules] = useState(false);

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
      const [tt, ms, ts, ps] = await Promise.all([
        api.getTournament(tid), api.listMatches(tid), api.listTeams(tid), api.listPlayers(tid),
      ]);
      setT(tt); setMatches(ms); setTeams(ts); setPlayers(ps); setMissing(false);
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
  const byId = useMemo(() => new Map(teams.map((x) => [x.team.id, x])), [teams]);
  const rankedTeams = useMemo(() => sortTeams(teams, mode, s), [teams, mode, s]);
  const rankedPlayers = useMemo(() => sortPlayers(players, s), [players, s]);
  const championId = bracket ? knockoutChampion(matches) : null;
  const out = useMemo(() => (bracket ? eliminatedTeams(matches) : new Set<number>()), [bracket, matches]);
  const finished = t?.status === "finished";

  // A seleção de mesas não pode sobreviver a uma mudança de ronda.
  useEffect(() => { setSel(new Set()); }, [current]);

  const winnerName = useMemo<string | null>(() => {
    if (championId) return teamLabel(byId.get(championId), championId);
    if (raceTarget) {
      if (individual) {
        const p = rankedPlayers.find((x) => progress(x) >= s.target_wins);
        if (p) return p.name;
      } else {
        const x = rankedTeams.find((v) => progress(v.team) >= s.target_wins);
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
        || String(m.table_no).includes(q);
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
      if (e.key === "Escape") { setScoring(null); setDrawer(null); }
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
  const startMatch = (mid: number) => guard(() => api.startMatch(mid));
  const nextRound = () => guard(() => api.nextRound(tid), "Nova ronda gerada");
  const revert = async (mid: number) => {
    if (!window.confirm("Reverter este resultado? A classificação é recalculada.")) return;
    await guard(() => api.revertResult(mid), "Resultado revertido");
  };
  async function submitScore(a: number, b: number) {
    if (!scoring) return;
    const mid = scoring.id;
    setScoring(null);
    await guard(() => api.registerResult(mid, "manual", a, b), "Resultado registado");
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

  const subtitle = bracket
    ? `${roundName(current, rounds.length)} · ${matches.filter((m) => m.status === "finished").length}/${matches.length} jogos · ${rulerLabel(s)}`
    : league
    ? `Jornada ${current} de ${rounds.length} · ${playingCount} em jogo · ${rulerLabel(s)}`
    : `${playingCount} mesa(s) a jogar · ronda ${current} · ${victoryLabel(s, mode)}`;

  return (
    <AppShell wide title={t?.name ?? "…"} subtitle={subtitle} showBack
      actions={
        <div className="flex items-center gap-1.5">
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

      {/* O que fazer agora - explícito, sempre visível */}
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
              onAssign={assign} onUnassign={unassign} onStart={startMatch} onRevert={revert} onScore={setScoring} />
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
                <Row key={m.id} m={m} byId={byId} isAdmin={isAdmin}
                  showTarget={raceTarget} target={s.target_wins} progress={progress}
                  selected={sel.has(m.id)}
                  onToggle={() => setSel((v) => { const n = new Set(v); if (n.has(m.id)) n.delete(m.id); else n.add(m.id); return n; })}
                  onAssign={assign} onUnassign={unassign} onStart={startMatch} onRevert={revert} onScore={setScoring} />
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
                            <span className="font-mono tabular-nums shrink-0 font-bold">{m.score_a ?? "-"} : {m.score_b ?? "-"}</span>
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
                const champ = championId === x.team.id || (finished && i === 0 && !!winnerName);
                const gone = out.has(x.team.id);
                return (
                  <button key={x.team.id} onClick={() => setDrawer(x)}
                    className="w-full surface-card rounded-lg px-3 py-2 flex items-center gap-2 text-left hover:border-[var(--border-strong)] transition"
                    style={champ ? { background: "color-mix(in oklab, var(--brass) 14%, transparent)" } : gone ? { opacity: 0.5 } : undefined}>
                    <span className="font-mono text-xs font-bold text-[var(--text-muted)] w-6">{String(i + 1).padStart(2, "0")}</span>
                    <span className="flex-1 min-w-0 truncate text-sm font-medium">{teamShort(x)}</span>
                    {champ && <span className="text-sm shrink-0">🏆</span>}
                    {gone && !champ && <span className="chip shrink-0" style={{ color: "var(--clay)" }}>Fora</span>}
                    <span className="font-mono font-black text-sm shrink-0" style={{ color: champ ? "var(--brass)" : "var(--felt)" }}>
                      {standingsValue(x.team, mode, s)}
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
              {scoring.table_no > 0 ? `Mesa ${scoring.table_no}` : "Sem mesa"} ·{" "}
              {bracket ? roundName(scoring.round, rounds.length) : `Ronda ${scoring.round}`}
            </div>
            <ScoreEditor
              teamAName={teamLabel(byId.get(scoring.team_a_id), scoring.team_a_id)}
              teamBName={teamLabel(byId.get(scoring.team_b_id ?? 0), scoring.team_b_id)}
              sizeA={byId.get(scoring.team_a_id)?.members.length ?? 1}
              sizeB={byId.get(scoring.team_b_id ?? 0)?.members.length ?? 1}
              scoring={s} mode={mode} onSubmit={submitScore} />
          </div>
        </div>
      )}

      {drawer && (
        <div className="fixed inset-0 z-[100] flex justify-end" style={{ background: "var(--scrim)" }} onClick={() => setDrawer(null)}>
          <div className="w-full max-w-md h-full overflow-y-auto surface-overlay animate-rise p-5" onClick={(e) => e.stopPropagation()}>
            <div className="flex items-start justify-between gap-3 mb-4">
              <div className="min-w-0">
                <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)]">Equipa #{drawer.team.id}</div>
                <h2 className="text-xl font-black tracking-tight truncate">{teamLabel(drawer)}</h2>
              </div>
              <button onClick={() => setDrawer(null)} className="w-8 h-8 rounded grid place-items-center hover:bg-[var(--bg-hover)] shrink-0"><X size={16} /></button>
            </div>
            <div className="grid grid-cols-4 gap-2 mb-4">
              {([["V", drawer.team.wins, "var(--felt)"], ["E", drawer.team.draws, "var(--azure)"],
                 ["D", drawer.team.losses, "var(--clay)"], ["DG", diff(drawer.team), "var(--brass)"]] as const)
                .map(([l, v, c]) => (
                  <div key={l} className="rounded-lg surface-subtle px-2 py-2 text-center">
                    <div className="font-mono text-lg font-black tabular-nums" style={{ color: c }}>{v}</div>
                    <div className="text-[9px] font-mono uppercase text-[var(--text-muted)]">{l}</div>
                  </div>
                ))}
            </div>
            <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)] mb-2">Plantel · {drawer.members.length}</div>
            <div className="flex flex-wrap gap-1.5 mb-5">
              {drawer.members.map((m) => <span key={m.player_id} className="px-2.5 py-1 rounded-md text-xs font-medium surface-subtle">{m.name}</span>)}
            </div>
            <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)] mb-2">Percurso</div>
            <div className="space-y-1.5">
              {matches.filter((m) => m.team_a_id === drawer.team.id || m.team_b_id === drawer.team.id)
                .sort((a, b) => b.round - a.round)
                .map((m) => {
                  const isA = m.team_a_id === drawer.team.id;
                  const opp = isA ? m.team_b_id : m.team_a_id;
                  const w = outcome(m);
                  const won = (isA && w === "a") || (!isA && w === "b");
                  const drew = w === "draw";
                  const tone = m.status !== "finished" ? "var(--text-muted)" : won ? "var(--felt)" : drew ? "var(--azure)" : "var(--clay)";
                  return (
                    <div key={m.id} className="surface-card rounded-lg px-3 py-2 flex items-center gap-2">
                      <span className="chip shrink-0" style={{ color: tone }}>
                        {m.status !== "finished" ? STATUS_LABEL[m.status] : won ? "V" : drew ? "E" : "D"}
                      </span>
                      <span className="text-xs flex-1 truncate">{isBye(m) ? "Isento (bye)" : teamLabel(byId.get(opp ?? 0), opp)}</span>
                      <span className="font-mono text-xs font-bold tabular-nums shrink-0">{m.score_a ?? "-"}:{m.score_b ?? "-"}</span>
                      <span className="text-[9px] font-mono text-[var(--text-muted)] shrink-0">R{m.round}</span>
                    </div>
                  );
                })}
              {gamesPlayed(drawer.team) === 0 && <p className="text-xs text-[var(--text-muted)]">Ainda sem jogos concluídos.</p>}
            </div>
            <Link to={`/tournament/${tid}/manage`} className="btn w-full mt-5"><Settings2 size={13} /> Editar na Gestão</Link>
          </div>
        </div>
      )}
    </AppShell>
  );
}

function Row({ m, byId, isAdmin, showTarget, target, progress, selected,
  onToggle, onAssign, onUnassign, onStart, onRevert, onScore }: {
  m: Match; byId: Map<number, TeamWithPlayers>; isAdmin: boolean;
  showTarget: boolean; target: number;
  progress: (x: { wins: number; draws: number; losses: number }) => number;
  selected: boolean; onToggle: () => void;
  onAssign: (id: number, n: number) => void; onUnassign: (id: number) => void;
  onStart: (id: number) => void; onRevert: (id: number) => void; onScore: (m: Match) => void;
}) {
  const [table, setTable] = useState("");
  const ready = isReady(m), bye = isBye(m), w = outcome(m);
  const canAssign = isAdmin && m.status === "draft" && ready;
  const canStart = isAdmin && m.status === "pending";
  const canScore = isAdmin && m.status === "playing" && ready;
  const canRevert = isAdmin && m.status === "finished" && !bye;

  const near = (id: number | null) => {
    if (!showTarget || !id || m.status === "finished") return false;
    const x = byId.get(id);
    return !!x && progress(x.team) >= target - 1;
  };

  return (
    <div className="surface-card rounded-xl transition"
      style={m.status === "playing"
        ? { borderColor: "color-mix(in oklab, var(--felt) 45%, var(--border-subtle))" }
        : selected ? { borderColor: "var(--wine)" } : undefined}>
      <div className="flex items-start gap-3 px-4 py-3">
        {canAssign && (
          <input type="checkbox" checked={selected} onChange={onToggle}
            className="mt-1 w-4 h-4 accent-[var(--wine)] shrink-0" aria-label="Selecionar jogo" />
        )}
        <div className="flex-1 min-w-0">
          <div className="flex items-center gap-2 mb-1.5 flex-wrap">
            <span className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] flex items-center gap-1">
              <Table2 size={10} />{m.table_no > 0 ? `Mesa ${String(m.table_no).padStart(2, "0")}` : "Sem mesa"}
            </span>
            <span className="chip" style={{ color: statusHue(m.status) }}>
              {m.status === "playing" && <span className="w-1.5 h-1.5 rounded-full bg-current animate-live" />}
              {bye ? "Isento" : STATUS_LABEL[m.status] ?? m.status}
            </span>
            {m.bracket_position !== null && (
              <span className="text-[10px] font-mono text-[var(--text-muted)]">J{m.bracket_position + 1}</span>
            )}
          </div>
          <Line name={m.team_a_id > 0 ? teamLabel(byId.get(m.team_a_id), m.team_a_id) : "A definir"}
            score={m.score_a} win={w === "a"} muted={m.team_a_id <= 0} near={near(m.team_a_id)} />
          <Line name={bye ? "Isento (bye)" : m.team_b_id && m.team_b_id > 0 ? teamLabel(byId.get(m.team_b_id), m.team_b_id) : "A definir"}
            score={m.score_b} win={w === "b"} muted={!bye && (!m.team_b_id || m.team_b_id <= 0)} near={near(m.team_b_id)} />
        </div>
        {canRevert && (
          <button onClick={() => onRevert(m.id)} className="btn h-8 px-2 shrink-0 hover:text-[var(--clay)]" title="Reverter resultado">
            <Undo2 size={13} />
          </button>
        )}
      </div>

      {canAssign && (
        <form onSubmit={(e) => { e.preventDefault(); const n = parseInt(table, 10); if (n > 0) { onAssign(m.id, n); setTable(""); } }}
          className="px-4 pb-3 flex gap-2">
          <input type="number" min="1" placeholder="Mesa #" value={table} onChange={(e) => setTable(e.target.value)}
            className="field h-9 w-28 font-mono text-sm" />
          <button type="submit" disabled={!table || parseInt(table, 10) <= 0} className="btn btn-wine h-9">Atribuir mesa</button>
        </form>
      )}
      {canStart && (
        <div className="px-4 pb-3 flex gap-2">
          <button onClick={() => onUnassign(m.id)} className="btn h-9 px-2.5" title="Retirar mesa"><Undo2 size={13} /></button>
          <button onClick={() => onStart(m.id)} className="btn btn-go h-9 flex-1"><Play size={13} /> Começar partida</button>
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

// Adiciona imports no topo:
import { KeyRound, Zap, UserX, UserPlus } from "lucide-react";
import RefereePinModal from "../components/RefereePinModal";
import PenaltyModal from "../components/PenaltyModal";
import type { TableConfig } from "../lib/types";

// Adiciona estados:
const [tables, setTables] = useState<TableConfig[]>([]);
const [pinTable, setPinTable] = useState<TableConfig | null>(null);
const [showPenalty, setShowPenalty] = useState(false);

// Adiciona ao refresh():
const tbls = await api.listTables(tid).catch(() => []);
setTables(tbls);

// Adiciona handlers:
async function handleAutoAssign() {
  try {
    const r = await api.autoAssignNext(tid);
    if (r) toast.success(`Jogo #${r[0]} → Mesa #${r[1]}`);
    else toast.info("Nenhum jogo disponível para auto-atribuir");
    refresh();
  } catch (e) {
    toast.error(e instanceof Error ? e.message : String(e));
  }
}

async function handleWithdraw(teamId: number) {
  if (!window.confirm("Retirar esta equipa? Os jogos futuros ficam marcados como desistência, mas o histórico mantém-se.")) return;
  try {
    await api.withdrawTeam(teamId);
    toast.success("Equipa retirada");
    refresh();
  } catch (e) {
    toast.error(e instanceof Error ? e.message : String(e));
  }
}

async function handleSubstitute(teamId: number, oldPlayerId: number, currentName: string) {
  const newName = prompt(`Substituir "${currentName}" por (novo nome):`, "");
  if (!newName?.trim()) return;
  try {
    await api.substitutePlayer(teamId, oldPlayerId, newName.trim());
    toast.success("Jogador substituído (histórico preservado)");
    refresh();
  } catch (e) {
    toast.error(e instanceof Error ? e.message : String(e));
  }
}

// Adiciona botões na barra de ações do AppShell:
{isAdmin && tables.length > 0 && (
  <button onClick={handleAutoAssign} className="btn" title="Auto-atribuir próxima mesa">
    <Zap size={14} /> <span className="hidden sm:inline">Auto</span>
  </button>
)}
{isAdmin && (
  <button onClick={() => setShowPenalty(true)} className="btn" title="Aplicar penalização">
    <UserX size={14} /> <span className="hidden sm:inline">Penalizar</span>
  </button>
)}

// Adiciona botões no drawer de equipa (dentro do Plantel):
{drawer.members.map((m) => (
  <div key={m.player_id} className="flex items-center gap-1.5">
    <span className="px-2.5 py-1 rounded-md text-xs font-medium surface-subtle flex-1 truncate">
      {m.name}
    </span>
    <button onClick={() => handleSubstitute(drawer.team.id, m.player_id, m.name)}
      className="w-7 h-7 rounded grid place-items-center text-[var(--text-muted)] hover:text-[var(--azure)] hover:bg-[color-mix(in_oklab,var(--azure)_12%,transparent)]"
      title="Substituir jogador (preserva histórico)">
      <UserPlus size={12} />
    </button>
  </div>
))}

{/* Adiciona botões de PIN nas mesas (no header do card de jogo): */}
{isAdmin && m.table_no > 0 && m.status === "playing" && (() => {
  const table = tables.find((t) => t.display_order === m.table_no || t.name === `Mesa ${m.table_no}`);
  if (!table) return null;
  return (
    <button onClick={() => setPinTable(table)}
      className="w-6 h-6 rounded grid place-items-center text-[var(--text-muted)] hover:text-[var(--wine)] hover:bg-[color-mix(in_oklab,var(--wine)_12%,transparent)]"
      title="Gerar PIN de árbitro para esta mesa">
      <KeyRound size={11} />
    </button>
  );
})()}

{/* Modais no fundo do return: */}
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