import { useEffect, useState } from "react";
import { useNavigate, useParams, Link } from "react-router-dom";
import {
  Maximize2,
  Zap,
  Settings,
  List,
  GitBranch,
  Play,
  Trophy,
  Smartphone,
} from "lucide-react";
import { api, isDesktop } from "../lib/api";
import {
  getTournamentConfig,
  type Match,
  type Player,
  type TeamWithPlayers,
  type Tournament as T,
} from "../lib/types";
import BracketView from "../components/BracketView";
import AppShell from "../components/AppShell";
import ScoreEditor from "../components/ScoreEditor";
import { toast } from "../lib/toast";
import { useAuth } from "../lib/auth";

export default function Tournament() {
  const { id } = useParams();
  const navigate = useNavigate();
  const tid = Number(id);
  const [tournament, setTournament] = useState<T | null>(null);
  const [matches, setMatches] = useState<Match[]>([]);
  const [teams, setTeams] = useState<TeamWithPlayers[]>([]);
  const [players, setPlayers] = useState<Player[]>([]);
  const [view, setView] = useState<"list" | "bracket">("list");
  const [notFound, setNotFound] = useState(false);
  const { isAdmin, refresh: refreshAuth } = useAuth();

  const isRotating = tournament?.mode === "rotating";
  const targetWins = getTournamentConfig(tournament).target_wins;

  async function refresh() {
    refreshAuth();
    try {
      const [t, ms, ts, ps] = await Promise.all([
        api.getTournament(tid),
        api.listMatches(tid),
        api.listTeams(tid),
        api.listPlayers(tid),
      ]);
      setTournament(t);
      setMatches(ms);
      setTeams(ts);
      setPlayers(ps);
      setNotFound(false);
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      if (msg.includes("404") || msg.toLowerCase().includes("não encontrado")) {
        setNotFound(true);
      } else {
        toast.error(msg);
      }
    }
  }

  useEffect(() => {
    if (!Number.isFinite(tid) || tid <= 0) {
      setNotFound(true);
      return;
    }
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tid]);

  async function openBigScreen() {
    const url = `/tournament/${tid}/bigscreen`;
    if (isDesktop) {
      try {
        const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
        const label = `bigscreen-${tid}`;
        const existing = await WebviewWindow.getByLabel(label);
        if (existing) {
          await existing.setFocus();
          return;
        }
        new WebviewWindow(label, {
          url,
          title: `Mesa Cheia - ${tournament?.name ?? "Ecrã grande"}`,
          width: 1400,
          height: 900,
          fullscreen: false,
        });
      } catch (e) {
        console.error("Falha ao abrir nova janela:", e);
        toast.error("Não foi possível abrir nova janela. A abrir no mesmo ecrã.");
        navigate(url);
      }
    } else {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  }

  async function handleResult(matchId: number, scoreA: number, scoreB: number) {
    try {
      await api.registerResult(matchId, "custom", scoreA, scoreB);
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleRevert(matchId: number) {
    if (!window.confirm("Reverter este resultado? A pontuação das equipas será recalculada.")) return;
    try {
      await api.revertResult(matchId);
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleAssign(matchId: number, tableNo: number) {
    try {
      await api.assignTable(matchId, tableNo);
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleUnassign(matchId: number) {
    try {
      await api.unassignTable(matchId);
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleStart(matchId: number) {
    try {
      await api.startMatch(matchId);
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function onNextRound() {
    try {
      await api.nextRound(tid);
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleRestart(shuffle: boolean) {
    if (
      !window.confirm(
        shuffle
          ? "Reiniciar com novo sorteio? Isto apaga as partidas e as duplas."
          : "Reiniciar torneio? Isto apaga todas as partidas."
      )
    )
      return;
    try {
      await api.restartTournament(tid, shuffle);
      toast.success("Torneio reiniciado");
      navigate(`/registration/${tid}`);
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleRemoveTeam(teamId: number, name: string) {
    if (!window.confirm(`Remover "${name}"?`)) return;
    try {
      await api.removeTeam(teamId);
      toast.success("Equipa removida");
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function handleRemovePlayer(playerId: number, name: string) {
    if (!window.confirm(`Remover "${name}"?`)) return;
    try {
      await api.removePlayer(playerId);
      toast.success("Jogador removido");
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  const teamWinsOf = (teamId: number | null) =>
    teamId ? teams.find((t) => t.team.id === teamId)?.team.wins ?? 0 : 0;

  const teamName = (teamId: number | null) => {
    if (!teamId) return "-";
    const t = teams.find((x) => x.team.id === teamId);
    if (!t) return `Equipa #${teamId}`;
    return t.player_b_name
      ? `${t.player_a_name} & ${t.player_b_name}`
      : t.player_a_name;
  };

  if (notFound) {
    return (
      <AppShell title="Torneio não encontrado" showBack>
        <div className="text-center py-16">
          <p className="text-[var(--text-secondary)] mb-4">
            Este torneio já não existe.
          </p>
          <button
            onClick={() => navigate("/")}
            className="px-4 py-2 rounded-md bg-[var(--text-primary)] text-[var(--bg-surface)] text-xs font-semibold"
          >
            Ir para o início
          </button>
        </div>
      </AppShell>
    );
  }

  const byRound = matches.reduce<Record<number, Match[]>>((acc, m) => {
    (acc[m.round] ??= []).push(m);
    return acc;
  }, {});

  const roundKeys = Object.keys(byRound).map(Number).sort((a, b) => a - b);
  const currentRound = roundKeys.length ? roundKeys[roundKeys.length - 1] : 0;
  const currentMatches = byRound[currentRound] ?? [];
  const pastRounds = roundKeys.slice(0, -1);
  const playingCount = matches.filter((m) => m.status === "playing").length;

  const winnerTeam = teams.find((t) => t.team.wins >= targetWins);
  const winnerPlayer = players.find((p) => p.wins >= targetWins);
  const hasWinner = !!winnerTeam || !!winnerPlayer;

  const currentRoundFinished =
    currentMatches.length > 0 &&
    currentMatches.every((m) => m.status === "finished");

  return (
    <AppShell
      wide
      title={tournament?.name ?? "…"}
      subtitle={
        playingCount > 0
          ? `${playingCount} mesa${playingCount === 1 ? "" : "s"} a jogar · Ronda ${currentRound} · Alvo: ${targetWins} vitórias`
          : `Pronto para próxima ronda · Alvo: ${targetWins} vitórias`
      }
      showBack
      actions={
        <div className="flex items-center gap-1.5">
          {isAdmin && (
            <details className="relative">
              <summary className="h-9 px-3 rounded-lg surface-subtle hover:bg-[var(--bg-hover)] transition flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)] cursor-pointer list-none [&::-webkit-details-marker]:hidden">
                <Settings size={14} />
                <span className="hidden sm:inline">Gestão</span>
              </summary>
              <div className="absolute right-0 mt-1 w-60 rounded-lg surface-card shadow-lg z-50 p-1">
                <button
                  onClick={() => handleRestart(false)}
                  className="w-full text-left px-3 py-2 text-xs rounded hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
                >
                  Reiniciar (mesmas duplas)
                </button>
                <button
                  onClick={() => handleRestart(true)}
                  className="w-full text-left px-3 py-2 text-xs rounded hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
                >
                  Reiniciar + novo sorteio
                </button>
              </div>
            </details>
          )}
          {isDesktop && (
            <Link
              to={`/session/${tid}`}
              className="h-9 px-3 rounded-lg surface-subtle hover:bg-[var(--bg-hover)] transition flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)]"
              title="Acesso remoto a este torneio"
            >
              <Smartphone size={14} />
              <span className="hidden sm:inline">Modo Remoto</span>
            </Link>
          )}

          <button
            onClick={openBigScreen}
            className="h-9 px-3 rounded-lg surface-subtle hover:bg-[var(--bg-hover)] transition flex items-center gap-2 text-xs font-medium text-[var(--text-secondary)]"
          >
            <Maximize2 size={14} /> Ecrã grande
          </button>
        </div>
      }
    >
      {/* Banner do Vencedor */}
      {hasWinner && (
        <div className="mb-5 p-5 rounded-lg border-2 border-[var(--brand-amber)] bg-[var(--brand-amber)]/10 flex items-center gap-4 flex-wrap">
          <Trophy className="w-10 h-10 text-[var(--brand-amber)] shrink-0" />
          <div className="min-w-0 flex-1">
            <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--brand-amber)] font-bold">
              Vencedor do Torneio
            </div>
            <div className="text-2xl font-black truncate">
              {winnerPlayer?.name ??
                (winnerTeam
                  ? winnerTeam.player_b_name
                    ? `${winnerTeam.player_a_name} & ${winnerTeam.player_b_name}`
                    : winnerTeam.player_a_name
                  : "")}
            </div>
          </div>
          <div className="font-mono text-xl font-black text-[var(--brand-amber)]">
            {targetWins} VITÓRIAS
          </div>
        </div>
      )}

      <div className="grid grid-cols-1 lg:grid-cols-4 gap-6">
        {/* Coluna principal */}
        <div className="lg:col-span-3 space-y-4">
          {/* Toggle de vista + Próxima Ronda */}
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="flex gap-1 p-1 surface-card rounded-md">
              <button
                onClick={() => setView("list")}
                className={`h-8 px-3 rounded text-xs font-semibold flex items-center gap-1.5 transition ${view === "list"
                    ? "bg-[var(--text-primary)] text-[var(--bg-surface)]"
                    : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]"
                  }`}
              >
                <List size={13} /> Lista
              </button>
              <button
                onClick={() => setView("bracket")}
                className={`h-8 px-3 rounded text-xs font-semibold flex items-center gap-1.5 transition ${view === "bracket"
                    ? "bg-[var(--text-primary)] text-[var(--bg-surface)]"
                    : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]"
                  }`}
              >
                <GitBranch size={13} /> Bracket
              </button>
            </div>

            {isAdmin && currentRoundFinished && !hasWinner && (
              <button
                onClick={onNextRound}
                className="h-9 px-4 rounded-md bg-[#1b6e44] hover:bg-[#155836] text-white text-xs font-semibold flex items-center gap-1.5 transition"
              >
                <Play size={13} /> Próxima Ronda
              </button>
            )}
          </div>

          {/* Vista atual */}
          {currentRound > 0 &&
            (view === "bracket" ? (
              <BracketView
                matches={matches}
                teams={teams}
                isAdmin={isAdmin}
                targetWins={targetWins}
                onResult={handleResult}
                onRevert={handleRevert}
                onAssign={handleAssign}
                onUnassign={handleUnassign}
                onStart={handleStart}
              />
            ) : (
              <div className="space-y-2.5">
                <div className="text-[11px] font-mono uppercase tracking-wider text-[var(--text-secondary)] font-bold px-1">
                  Ronda {String(currentRound).padStart(2, "0")} ·{" "}
                  {currentMatches.length} mesa
                  {currentMatches.length === 1 ? "" : "s"}
                </div>
                {currentMatches.map((m) => (
                  <MatchListItem
                    key={m.id}
                    match={m}
                    isAdmin={isAdmin}
                    targetWins={targetWins}
                    teamName={teamName}
                    teamWinsOf={teamWinsOf}
                    onResult={handleResult}
                    onRevert={handleRevert}
                    onAssign={handleAssign}
                    onUnassign={handleUnassign}
                    onStart={handleStart}
                  />
                ))}
              </div>
            ))}

          {/* Estado pré-arranque */}
          {currentRound === 0 && (
            <div className="surface-card rounded-lg p-12 text-center">
              <p className="text-sm font-semibold mb-1">
                Torneio ainda não arrancou
              </p>
              <p className="text-xs text-[var(--text-secondary)] mb-4">
                Adiciona participantes e inicia a Ronda 01 a partir da página de
                inscrições.
              </p>
              {tournament?.status === "registration" && (
                <button
                  onClick={() => navigate(`/registration/${tid}`)}
                  className="h-9 px-4 rounded-md bg-[var(--brand-wine)] hover:opacity-90 text-white text-xs font-semibold inline-flex items-center gap-1.5"
                >
                  <Play size={13} /> Ir para Inscrições
                </button>
              )}
            </div>
          )}

          {/* Histórico de rondas anteriores */}
          {pastRounds.length > 0 && (
            <details className="surface-card rounded-lg overflow-hidden">
              <summary className="px-4 py-3 cursor-pointer list-none flex items-center justify-between text-xs font-semibold text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]/50 [&::-webkit-details-marker]:hidden">
                <span>
                  Histórico ({pastRounds.length} ronda
                  {pastRounds.length === 1 ? "" : "s"} anterior
                  {pastRounds.length === 1 ? "" : "es"})
                </span>
                <span className="text-[10px] font-mono">ver</span>
              </summary>
              <div className="border-t border-[var(--border-subtle)] divide-y divide-[var(--border-subtle)]">
                {pastRounds
                  .slice()
                  .reverse()
                  .map((r) => (
                    <div key={r} className="p-3">
                      <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] mb-1.5 font-bold">
                        Ronda {String(r).padStart(2, "0")}
                      </div>
                      <div className="space-y-1">
                        {byRound[r].map((m) => {
                          const aWon =
                            m.score_a !== null &&
                            (m.score_b === null || m.score_a > m.score_b);
                          const bWon =
                            m.score_b !== null &&
                            (m.score_a === null || m.score_b > m.score_a);
                          return (
                            <div
                              key={m.id}
                              className="flex items-center justify-between gap-2 text-xs py-1 px-2 rounded hover:bg-[var(--bg-subtle)]/50"
                            >
                              <span
                                className={`truncate flex-1 ${aWon
                                    ? "font-bold text-[var(--text-primary)]"
                                    : "text-[var(--text-secondary)]"
                                  }`}
                              >
                                {teamName(m.team_a_id)}
                              </span>
                              <span className="font-mono mx-1 tabular-nums shrink-0">
                                {m.score_a ?? "-"} : {m.score_b ?? "-"}
                              </span>
                              <span
                                className={`truncate flex-1 text-right ${bWon
                                    ? "font-bold text-[var(--text-primary)]"
                                    : "text-[var(--text-secondary)]"
                                  }`}
                              >
                                {teamName(m.team_b_id)}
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

        {/* Sidebar de Classificação */}
        <div className="lg:col-span-1 space-y-1.5">
          <div className="text-[11px] font-mono uppercase tracking-wider text-[var(--text-secondary)] font-bold px-1 mb-1 flex items-center justify-between">
            <span>{isRotating ? "Individual" : "Classificação"}</span>
            <span className="text-[var(--text-muted)]">Vit.</span>
          </div>

          {isRotating
            ? players
              .slice()
              .sort(
                (a, b) =>
                  b.wins - a.wins ||
                  b.points_for -
                  b.points_against -
                  (a.points_for - a.points_against)
              )
              .map((p, i) => (
                <RankRow
                  key={p.id}
                  index={i}
                  name={p.name}
                  wins={p.wins}
                  targetWins={targetWins}
                  onRemove={
                    isAdmin ? () => handleRemovePlayer(p.id, p.name) : undefined
                  }
                />
              ))
            : teams.map((t, i) => {
              const name = t.player_b_name
                ? `${t.player_a_name} & ${t.player_b_name}`
                : t.player_a_name;
              return (
                <RankRow
                  key={t.team.id}
                  index={i}
                  name={name}
                  wins={t.team.wins}
                  targetWins={targetWins}
                  onRemove={
                    isAdmin ? () => handleRemoveTeam(t.team.id, name) : undefined
                  }
                />
              );
            })}

          {teams.length === 0 && players.length === 0 && (
            <div className="surface-card rounded-lg p-6 text-center text-xs text-[var(--text-muted)]">
              Ainda sem participantes.
            </div>
          )}
        </div>
      </div>
    </AppShell>
  );
}

function RankRow({
  index,
  name,
  wins,
  targetWins,
  onRemove,
}: {
  index: number;
  name: string;
  wins: number;
  targetWins: number;
  onRemove?: () => void;
}) {
  const nearFinal = wins >= targetWins - 1 && wins < targetWins;
  const isWinner = wins >= targetWins;
  return (
    <div
      className={`px-3 py-2 rounded-lg flex justify-between items-center gap-2 ${isWinner
          ? "bg-amber-500/10 border border-amber-500/40"
          : "surface-card"
        }`}
    >
      <div className="truncate text-sm flex items-center gap-1.5 min-w-0">
        <span className="text-[var(--text-muted)] font-mono text-xs shrink-0">
          {index + 1}.
        </span>
        <span className="truncate font-medium">{name}</span>
        {nearFinal && (
          <span className="text-[9px] px-1 py-0.5 rounded bg-amber-500/15 text-amber-700 dark:text-amber-300 font-bold shrink-0 flex items-center gap-0.5">
            <Zap size={9} /> Final
          </span>
        )}
        {isWinner && (
          <span className="text-[9px] px-1 py-0.5 rounded bg-amber-500/20 text-amber-800 dark:text-amber-200 font-bold shrink-0">
            🏆
          </span>
        )}
      </div>
      <div className="flex items-center gap-1 shrink-0">
        <div className="font-mono font-bold text-[#1b6e44] dark:text-[#4ade80] text-sm">
          {wins}
          <span className="text-[var(--text-muted)] text-[10px] font-normal">
            /{targetWins}
          </span>
        </div>
        {onRemove && (
          <button
            onClick={onRemove}
            className="w-6 h-6 rounded hover:bg-red-500/15 text-[var(--text-muted)] hover:text-red-600 flex items-center justify-center text-xs"
            title="Remover"
          >
            ✕
          </button>
        )}
      </div>
    </div>
  );
}

function MatchListItem({
  match,
  isAdmin,
  targetWins,
  teamName,
  teamWinsOf,
  onResult,
  onRevert,
  onAssign,
  onUnassign,
  onStart,
}: {
  match: Match;
  isAdmin: boolean;
  targetWins: number;
  teamName: (id: number | null) => string;
  teamWinsOf: (id: number | null) => number;
  onResult: (matchId: number, scoreA: number, scoreB: number) => void;
  onRevert: (matchId: number) => void;
  onAssign: (matchId: number, tableNo: number) => void;
  onUnassign: (matchId: number) => void;
  onStart: (matchId: number) => void;
}) {
  const [tableInput, setTableInput] = useState("");
  const status = match.status;
  const finished = status === "finished";

  const aWon =
    finished &&
    match.score_a !== null &&
    (match.score_b === null || match.score_a > match.score_b);
  const bWon =
    finished &&
    match.score_b !== null &&
    (match.score_a === null || match.score_b > match.score_a);

  const nearFinalA =
    !finished && teamWinsOf(match.team_a_id) >= targetWins - 1;
  const nearFinalB =
    !finished &&
    match.team_b_id !== null &&
    teamWinsOf(match.team_b_id) >= targetWins - 1;

  const canRegister = isAdmin && status === "playing" && !!match.team_b_id;
  const canAssign = isAdmin && status === "draft";
  const canStart = isAdmin && status === "pending";
  const canRevert = isAdmin && finished && match.result_type !== "bye";

  const statusBadge =
    status === "draft"
      ? {
        label: "Sem mesa",
        cls: "bg-[var(--bg-subtle)] text-[var(--text-secondary)]",
      }
      : status === "pending"
        ? {
          label: "À espera",
          cls: "bg-amber-500/15 text-amber-700 dark:text-amber-300",
        }
        : status === "playing"
          ? {
            label: "A jogar",
            cls: "bg-[#1b6e44]/15 text-[#1b6e44] dark:text-[#4ade80]",
          }
          : {
            label: "Terminado",
            cls: "bg-[var(--bg-subtle)] text-[var(--text-muted)]",
          };

  return (
    <div className="surface-card rounded-lg">
      <div className="flex justify-between items-start gap-3 px-4 py-3">
        <div className="flex-1 min-w-0">
          <div className="flex items-center gap-2 mb-1.5 flex-wrap">
            <span className="text-[11px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
              {match.table_no > 0
                ? `Mesa ${String(match.table_no).padStart(2, "0")}`
                : "-"}
            </span>
            <span
              className={`text-[10px] px-1.5 py-0.5 rounded font-mono uppercase font-bold ${statusBadge.cls}`}
            >
              {statusBadge.label}
            </span>
          </div>
          <div
            className={`font-semibold truncate flex items-center gap-1 ${aWon ? "text-[#1b6e44] dark:text-[#4ade80]" : ""
              }`}
          >
            <span className="truncate">{teamName(match.team_a_id)}</span>
            {nearFinalA && (
              <span className="text-[9px] px-1 py-0.5 rounded bg-amber-500/15 text-amber-700 dark:text-amber-300 font-bold shrink-0 flex items-center gap-0.5">
                <Zap size={9} /> Final
              </span>
            )}
            <span className="text-[var(--text-muted)] mx-1 font-mono text-sm shrink-0">
              {match.score_a ?? "-"}
            </span>
          </div>
          <div
            className={`font-semibold truncate flex items-center gap-1 ${bWon ? "text-[#1b6e44] dark:text-[#4ade80]" : ""
              }`}
          >
            <span className="truncate">{teamName(match.team_b_id)}</span>
            {nearFinalB && (
              <span className="text-[9px] px-1 py-0.5 rounded bg-amber-500/15 text-amber-700 dark:text-amber-300 font-bold shrink-0 flex items-center gap-0.5">
                <Zap size={9} /> Final
              </span>
            )}
            <span className="text-[var(--text-muted)] mx-1 font-mono text-sm shrink-0">
              {match.score_b ?? "-"}
            </span>
          </div>
        </div>

        {canRevert && (
          <button
            onClick={() => onRevert(match.id)}
            className="text-xs px-2 py-1 rounded surface-subtle hover:bg-red-500/15 text-[var(--text-secondary)] hover:text-red-600 shrink-0"
            title="Reverter resultado"
          >
            ↩
          </button>
        )}
      </div>

      {canAssign && (
        <div className="px-4 pb-3 flex gap-2">
          <input
            type="number"
            min="1"
            placeholder="Mesa #"
            value={tableInput}
            onChange={(e) => setTableInput(e.target.value)}
            className="w-24 h-9 px-2 text-sm rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)]"
          />
          <button
            onClick={() => {
              const n = parseInt(tableInput, 10);
              if (n > 0) {
                onAssign(match.id, n);
                setTableInput("");
              }
            }}
            disabled={!tableInput || parseInt(tableInput, 10) <= 0}
            className="h-9 px-3 text-xs rounded bg-[var(--brand-wine)] hover:opacity-90 text-white font-semibold disabled:opacity-40"
          >
            Atribuir mesa
          </button>
        </div>
      )}

      {canStart && (
        <div className="px-4 pb-3 flex gap-2">
          <button
            onClick={() => onUnassign(match.id)}
            className="h-9 px-3 text-xs rounded surface-subtle hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
            title="Retirar mesa"
          >
            ↩
          </button>
          <button
            onClick={() => onStart(match.id)}
            className="flex-1 h-9 text-xs rounded bg-[#1b6e44] hover:bg-[#155836] text-white font-semibold"
          >
            Começar partida
          </button>
        </div>
      )}

      {canRegister && (
        <div className="px-4 pb-3 pt-1 border-t border-[var(--border-subtle)]">
          <ScoreEditor
            teamAName={teamName(match.team_a_id)}
            teamBName={teamName(match.team_b_id!)}
            nearFinalA={nearFinalA}
            nearFinalB={nearFinalB}
            onSubmit={(a, b) => onResult(match.id, a, b)}
          />
        </div>
      )}
    </div>
  );
}