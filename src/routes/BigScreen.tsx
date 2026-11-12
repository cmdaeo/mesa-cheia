import { useEffect, useState } from "react";
import { Link, useParams } from "react-router-dom";
import { Maximize2, Minimize2, X, Clock, Trophy } from "lucide-react";
import { api, isDesktop } from "../lib/api";
import {
  getTournamentConfig,
  type Match,
  type Player,
  type TeamWithPlayers,
  type Tournament as T,
} from "../lib/types";

function useNow(intervalMs = 1000) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), intervalMs);
    return () => clearInterval(id);
  }, [intervalMs]);
  return now;
}

function formatElapsed(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
  }
  return `${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
}

function formatClock(d: Date): string {
  return d.toLocaleTimeString("pt-PT", {
    hour: "2-digit",
    minute: "2-digit",
  });
}

export default function BigScreen() {
  const { id } = useParams();
  const tid = Number(id);
  const [tournament, setTournament] = useState<T | null>(null);
  const [matches, setMatches] = useState<Match[]>([]);
  const [teams, setTeams] = useState<TeamWithPlayers[]>([]);
  const [players, setPlayers] = useState<Player[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [isFs, setIsFs] = useState(false);
  const now = useNow(1000);

  const targetWins = getTournamentConfig(tournament).target_wins;

  async function refresh() {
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
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    if (!Number.isFinite(tid) || tid <= 0) {
      setError("ID de torneio inválido.");
      setLoading(false);
      return;
    }
    refresh();
    const i = setInterval(refresh, 2000);
    return () => clearInterval(i);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tid]);

  useEffect(() => {
    function onChange() {
      setIsFs(!!document.fullscreenElement);
    }
    document.addEventListener("fullscreenchange", onChange);
    return () => document.removeEventListener("fullscreenchange", onChange);
  }, []);

  async function toggleFullscreen() {
    try {
      if (!document.fullscreenElement) {
        await document.documentElement.requestFullscreen();
      } else {
        await document.exitFullscreen();
      }
    } catch {
      /* ignore */
    }
  }

  async function closeWindow() {
    if (isDesktop) {
      try {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        await getCurrentWindow().close();
        return;
      } catch {
        /* ignore */
      }
    }
    window.close();
  }

  const Controls = () => (
    <div className="fixed top-3 right-3 z-50 flex gap-1.5 opacity-25 hover:opacity-100 transition">
      <button
        onClick={toggleFullscreen}
        className="w-9 h-9 rounded surface-card flex items-center justify-center"
        title={isFs ? "Sair de ecrã inteiro" : "Ecrã inteiro"}
      >
        {isFs ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
      </button>
      <button
        onClick={closeWindow}
        className="w-9 h-9 rounded surface-card flex items-center justify-center"
        title="Fechar"
      >
        <X size={15} />
      </button>
    </div>
  );

  if (loading) {
    return (
      <div className="min-h-screen flex items-center justify-center">
        <Controls />
        <p className="font-mono text-sm uppercase tracking-widest text-[var(--text-muted)]">
          A carregar painel…
        </p>
      </div>
    );
  }

  if (error || !tournament) {
    return (
      <div className="min-h-screen flex items-center justify-center p-8">
        <Controls />
        <div className="surface-card rounded-lg p-8 text-center max-w-md">
          <h1 className="text-lg font-bold mb-2">Painel Indisponível</h1>
          <p className="text-xs text-[var(--text-secondary)] mb-6">{error}</p>
          <Link
            to="/"
            className="inline-block px-4 py-2 rounded bg-[var(--text-primary)] text-[var(--bg-surface)] text-xs font-semibold"
          >
            Voltar ao Início
          </Link>
        </div>
      </div>
    );
  }

  const byRound = matches.reduce<Record<number, Match[]>>((acc, m) => {
    (acc[m.round] ??= []).push(m);
    return acc;
  }, {});
  const roundKeys = Object.keys(byRound)
    .map(Number)
    .sort((a, b) => a - b);
  const currentRound = roundKeys.length ? roundKeys[roundKeys.length - 1] : 0;
  const current = byRound[currentRound] ?? [];
  const playing = current.filter((m) => m.status === "playing");
  const pending = current.filter((m) => m.status === "pending");
  const finishedCount = current.filter((m) => m.status === "finished").length;

  const isRotating = tournament.mode === "rotating";
  const winnerTeam = teams.find((t) => t.team.wins >= targetWins);
  const winnerPlayer = players.find((p) => p.wins >= targetWins);
  const hasWinner = !!winnerTeam || !!winnerPlayer;

  const teamName = (teamId: number | null) => {
    if (!teamId) return "-";
    const t = teams.find((x) => x.team.id === teamId);
    if (!t) return `#${teamId}`;
    return t.player_b_name
      ? `${t.player_a_name} & ${t.player_b_name}`
      : t.player_a_name;
  };

  return (
    <div className="min-h-screen flex flex-col">
      <Controls />

      {/* Cabeçalho de Painel */}
      <header className="px-8 py-5 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] flex items-center justify-between gap-6">
        <div className="flex items-center gap-4 min-w-0">
          <div className="min-w-0">
            <h1 className="text-3xl sm:text-4xl font-black tracking-tight truncate">
              {tournament.name}
            </h1>
            <div className="flex items-center gap-3 text-sm font-mono text-[var(--text-secondary)] mt-0.5">
              <span className="font-bold text-[var(--text-primary)]">
                RONDA {String(currentRound).padStart(2, "0")}
              </span>
              <span>·</span>
              <span>
                {finishedCount}/{current.length} jogos concluídos
              </span>
              <span>·</span>
              <span>Meta: {targetWins} vitórias</span>
            </div>
          </div>
        </div>

        <div className="font-mono text-4xl sm:text-5xl font-black tabular-nums tracking-tight shrink-0">
          {formatClock(new Date(now))}
        </div>
      </header>

      {/* Banner de Campeão */}
      {hasWinner && (
        <div className="mx-8 mt-6 p-6 rounded-lg border-2 border-[var(--brand-amber)] bg-[var(--brand-amber)]/10 flex items-center justify-between">
          <div className="flex items-center gap-5">
            <Trophy className="w-12 h-12 text-[var(--brand-amber)] shrink-0" />
            <div>
              <div className="text-xs font-mono uppercase tracking-widest font-bold text-[var(--brand-amber)]">
                Vencedor do Torneio
              </div>
              <div className="text-3xl sm:text-4xl font-black">
                {winnerPlayer?.name ??
                  (winnerTeam?.player_b_name
                    ? `${winnerTeam.player_a_name} & ${winnerTeam.player_b_name}`
                    : winnerTeam?.player_a_name)}
              </div>
            </div>
          </div>
          <div className="font-mono text-2xl font-black text-[var(--brand-amber)]">
            {targetWins} VITÓRIAS
          </div>
        </div>
      )}

      {/* Grelha Principal */}
      <div className="flex-1 grid grid-cols-1 xl:grid-cols-[1fr_420px] gap-6 p-8 min-h-0">
        {/* Mesas em Jogo */}
        <div className="flex flex-col min-h-0">
          <div className="flex items-center justify-between mb-3">
            <h2 className="text-sm font-mono uppercase tracking-wider font-bold text-[var(--text-secondary)]">
              Mesas em Jogo ({playing.length})
            </h2>
          </div>

          {playing.length > 0 ? (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4 content-start">
              {playing.map((m) => {
                const elapsed = m.started_at ? now / 1000 - m.started_at : 0;
                return (
                  <div
                    key={m.id}
                    className="surface-card rounded-lg overflow-hidden flex flex-col"
                  >
                    <div className="px-4 py-2.5 bg-[var(--text-primary)] text-[var(--bg-surface)] flex items-center justify-between font-mono">
                      <span className="text-lg font-black tracking-wide">
                        MESA {String(m.table_no).padStart(2, "0")}
                      </span>
                      <span className="flex items-center gap-1.5 text-sm font-bold opacity-90">
                        <Clock size={14} />
                        {formatElapsed(elapsed)}
                      </span>
                    </div>

                    <div className="p-5 divide-y divide-[var(--border-subtle)]">
                      <div className="pb-3 text-xl sm:text-2xl font-bold truncate">
                        {teamName(m.team_a_id)}
                      </div>
                      <div className="pt-3 text-xl sm:text-2xl font-bold truncate">
                        {teamName(m.team_b_id)}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          ) : (
            <div className="flex-1 surface-card rounded-lg flex items-center justify-center p-12 text-center">
              <div>
                <p className="text-2xl font-bold mb-1">
                  {pending.length > 0
                    ? `Ronda ${currentRound} pronta para iniciar`
                    : `Sem mesas em jogo de momento`}
                </p>
                <p className="text-sm text-[var(--text-secondary)] font-mono">
                  Aguarda indicação da organização
                </p>
              </div>
            </div>
          )}

          {pending.length > 0 && (
            <div className="mt-6">
              <h3 className="text-xs font-mono uppercase tracking-wider text-[var(--text-muted)] font-bold mb-2.5">
                Próximas Mesas Atribuídas
              </h3>
              <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-2.5">
                {pending.map((m) => (
                  <div
                    key={m.id}
                    className="surface-subtle rounded-md px-3.5 py-2.5 text-xs"
                  >
                    <div className="font-mono font-bold text-[var(--brand-wine)] mb-1">
                      MESA {String(m.table_no).padStart(2, "0")}
                    </div>
                    <div className="font-semibold truncate">
                      {teamName(m.team_a_id)} vs {teamName(m.team_b_id)}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>

        {/* Tabela de Classificação */}
        <div className="surface-card rounded-lg flex flex-col overflow-hidden min-h-0">
          <div className="px-5 py-3 border-b border-[var(--border-subtle)] bg-[var(--bg-subtle)]/60 flex items-center justify-between font-mono text-xs uppercase tracking-wider font-bold">
            <span>Classificação Geral</span>
            <span>Vitórias</span>
          </div>

          <div className="flex-1 overflow-y-auto divide-y divide-[var(--border-subtle)]">
            {(isRotating
              ? players
                  .slice()
                  .sort(
                    (a, b) =>
                      b.wins - a.wins ||
                      b.points_for -
                        b.points_against -
                        (a.points_for - a.points_against)
                  )
                  .map((p) => ({
                    key: `p-${p.id}`,
                    name: p.name,
                    wins: p.wins,
                  }))
              : teams.map((t) => ({
                  key: `t-${t.team.id}`,
                  name: t.player_b_name
                    ? `${t.player_a_name} & ${t.player_b_name}`
                    : t.player_a_name,
                  wins: t.team.wins,
                }))
            ).map((row, i) => (
              <div
                key={row.key}
                className="flex items-center justify-between gap-3 px-5 py-3"
              >
                <div className="flex items-center gap-3 min-w-0 flex-1">
                  <span className="w-6 font-mono text-sm font-bold text-[var(--text-muted)]">
                    {String(i + 1).padStart(2, "0")}
                  </span>
                  <span className="text-base font-bold truncate">
                    {row.name}
                  </span>
                </div>
                <span className="font-mono text-xl font-black tabular-nums text-[#1b6e44] dark:text-[#4ade80]">
                  {row.wins}
                </span>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}