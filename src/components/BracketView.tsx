import { useRef, useEffect, useState } from "react";
import type { Match, TeamWithPlayers } from "../lib/types";
import { Undo2, ChevronLeft, ChevronRight, X } from "lucide-react";
import ScoreEditor from "./ScoreEditor";

interface Props {
  matches: Match[];
  teams: TeamWithPlayers[];
  isAdmin: boolean;
  targetWins?: number;
  onResult: (matchId: number, scoreA: number, scoreB: number) => void;
  onRevert: (matchId: number) => void;
  onAssign: (matchId: number, tableNo: number) => void;
  onUnassign: (matchId: number) => void;
  onStart: (matchId: number) => void;
}

export default function BracketView({
  matches,
  teams,
  isAdmin,
  targetWins = 10,
  onResult,
  onRevert,
  onAssign,
  onUnassign,
  onStart,
}: Props) {
  const [scoringMatchId, setScoringMatchId] = useState<number | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);

  const byRound = matches.reduce<Record<number, Match[]>>((acc, m) => {
    (acc[m.round] ??= []).push(m);
    return acc;
  }, {});
  const rounds = Object.keys(byRound)
    .map(Number)
    .sort((a, b) => a - b);

  const currentRound = rounds.length ? rounds[rounds.length - 1] : 0;

  useEffect(() => {
    if (!scrollRef.current || rounds.length === 0) return;
    const currentCol = scrollRef.current.querySelector(
      `[data-round="${currentRound}"]`
    );
    if (currentCol) {
      currentCol.scrollIntoView({
        behavior: "smooth",
        inline: "start",
        block: "nearest",
      });
    }
  }, [currentRound, rounds.length]);

  function scrollToRound(dir: -1 | 1) {
    if (!scrollRef.current) return;
    const idx = rounds.indexOf(currentRound);
    const target = rounds[idx + dir];
    if (target === undefined) return;
    const col = scrollRef.current.querySelector(`[data-round="${target}"]`);
    if (col) {
      col.scrollIntoView({
        behavior: "smooth",
        inline: "start",
        block: "nearest",
      });
    }
  }

  if (rounds.length === 0) {
    return (
      <div className="surface-card rounded-lg p-10 text-center text-sm text-[var(--text-muted)]">
        Sem partidas geradas.
      </div>
    );
  }

  const teamOf = (id: number | null) =>
    id ? teams.find((t) => t.team.id === id) ?? null : null;
  const teamWinsOf = (id: number | null) => teamOf(id)?.team.wins ?? 0;
  const nameOf = (id: number | null) => {
    const t = teamOf(id);
    if (!t) return "Isento (Bye)";
    return t.player_b_name
      ? `${t.player_a_name} & ${t.player_b_name}`
      : t.player_a_name;
  };

  const scoringMatch =
    scoringMatchId !== null
      ? matches.find((m) => m.id === scoringMatchId) ?? null
      : null;

  return (
    <>
      <div className="flex items-center justify-between gap-2 mb-3">
        <div className="flex items-center gap-1.5">
          <button
            onClick={() => scrollToRound(-1)}
            disabled={rounds.length <= 1}
            className="w-7 h-7 rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-subtle)] disabled:opacity-30 flex items-center justify-center"
            title="Ronda anterior"
          >
            <ChevronLeft size={14} />
          </button>
          <button
            onClick={() => scrollToRound(1)}
            disabled={rounds.length <= 1}
            className="w-7 h-7 rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-subtle)] disabled:opacity-30 flex items-center justify-center"
            title="Ronda seguinte"
          >
            <ChevronRight size={14} />
          </button>
          <span className="text-xs font-mono text-[var(--text-secondary)] ml-1">
            Ronda {currentRound} de {rounds.length}
          </span>
        </div>
      </div>

      <div
        ref={scrollRef}
        className="overflow-x-auto pb-4 snap-x snap-mandatory scroll-smooth"
      >
        <div className="flex gap-4 items-start min-w-min">
          {rounds.map((r) => {
            const isCurrent = r === currentRound;
            return (
              <div
                key={r}
                data-round={r}
                className={`flex flex-col gap-2.5 min-w-[268px] shrink-0 snap-start ${
                  isCurrent ? "order-first" : ""
                }`}
              >
                <div
                  className={`flex items-center justify-between px-3 py-1.5 rounded-md border text-xs font-mono uppercase tracking-wider ${
                    isCurrent
                      ? "bg-[var(--text-primary)] text-[var(--bg-surface)] border-[var(--text-primary)] font-bold"
                      : "surface-subtle text-[var(--text-secondary)]"
                  }`}
                >
                  <span>Ronda {String(r).padStart(2, "0")}</span>
                  {isCurrent && (
                    <span className="text-[10px] opacity-80">Em curso</span>
                  )}
                </div>

                <div className="flex flex-col gap-2.5">
                  {byRound[r].map((m) => (
                    <MatchCard
                      key={m.id}
                      match={m}
                      isAdmin={isAdmin}
                      targetWins={targetWins}
                      nameOf={nameOf}
                      teamWinsOf={teamWinsOf}
                      onOpenScoring={(id) => setScoringMatchId(id)}
                      onRevert={onRevert}
                      onAssign={onAssign}
                      onUnassign={onUnassign}
                      onStart={onStart}
                    />
                  ))}
                </div>
              </div>
            );
          })}
        </div>
      </div>

      {scoringMatch && (
        <div
          className="fixed inset-0 bg-black/50 flex items-center justify-center p-4 z-50"
          onClick={() => setScoringMatchId(null)}
        >
          <div
            className="surface-card rounded-lg p-5 max-w-md w-full shadow-xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between mb-3 pb-2 border-b border-[var(--border-subtle)]">
              <div>
                <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
                  Mesa {scoringMatch.table_no} · Ronda {scoringMatch.round}
                </div>
                <h2 className="text-base font-bold">Registar Resultado</h2>
              </div>
              <button
                onClick={() => setScoringMatchId(null)}
                className="w-7 h-7 rounded hover:bg-[var(--bg-subtle)] flex items-center justify-center text-[var(--text-muted)]"
              >
                <X size={16} />
              </button>
            </div>

            <ScoreEditor
              teamAName={nameOf(scoringMatch.team_a_id)}
              teamBName={nameOf(scoringMatch.team_b_id)}
              nearFinalA={teamWinsOf(scoringMatch.team_a_id) >= targetWins - 1}
              nearFinalB={
                scoringMatch.team_b_id !== null &&
                teamWinsOf(scoringMatch.team_b_id) >= targetWins - 1
              }
              onSubmit={(a, b) => {
                onResult(scoringMatch.id, a, b);
                setScoringMatchId(null);
              }}
            />
          </div>
        </div>
      )}
    </>
  );
}

function MatchCard({
  match,
  isAdmin,
  targetWins,
  nameOf,
  teamWinsOf,
  onOpenScoring,
  onRevert,
  onAssign,
  onUnassign,
  onStart,
}: {
  match: Match;
  isAdmin: boolean;
  targetWins: number;
  nameOf: (id: number | null) => string;
  teamWinsOf: (id: number | null) => number;
  onOpenScoring: (matchId: number) => void;
  onRevert: (matchId: number) => void;
  onAssign: (matchId: number, tableNo: number) => void;
  onUnassign: (matchId: number) => void;
  onStart: (matchId: number) => void;
}) {
  const [tableInput, setTableInput] = useState("");
  const status = match.status;

  const canAssign = isAdmin && status === "draft";
  const canStart = isAdmin && status === "pending";
  const canRegister = isAdmin && status === "playing" && !!match.team_b_id;
  const canRevert = isAdmin && status === "finished" && match.result_type !== "bye";

  const nearFinalA =
    status !== "finished" && teamWinsOf(match.team_a_id) >= targetWins - 1;
  const nearFinalB =
    status !== "finished" &&
    match.team_b_id !== null &&
    teamWinsOf(match.team_b_id) >= targetWins - 1;

  const finished = status === "finished";
  const aWon =
    finished &&
    match.score_a !== null &&
    (match.score_b === null || match.score_a > match.score_b);
  const bWon =
    finished &&
    match.score_b !== null &&
    (match.score_a === null || match.score_b > match.score_a);

  const statusBadge =
    status === "draft"
      ? { label: "Sem Mesa", cls: "text-[var(--text-muted)]" }
      : status === "pending"
      ? { label: "Pronta", cls: "text-amber-600 dark:text-amber-400" }
      : status === "playing"
      ? { label: "Em Jogo", cls: "text-[#1b6e44] dark:text-[#4ade80] font-bold" }
      : { label: "Concluída", cls: "text-[var(--text-muted)]" };

  return (
    <div className="bracket-card overflow-hidden">
      <div className="flex justify-between items-center gap-2 px-3 py-1.5 border-b border-[var(--border-subtle)] bg-[var(--bg-subtle)]/50 text-[10px] font-mono uppercase tracking-wider">
        <span className="font-bold text-[var(--text-primary)]">
          {match.table_no > 0
            ? `MESA ${String(match.table_no).padStart(2, "0")}`
            : "AGUARDA MESA"}
        </span>
        <div className="flex items-center gap-2">
          <span className={statusBadge.cls}>{statusBadge.label}</span>
          {canRevert && (
            <button
              onClick={() => onRevert(match.id)}
              className="text-[var(--text-muted)] hover:text-red-600 transition"
              title="Reverter resultado"
            >
              <Undo2 size={12} />
            </button>
          )}
        </div>
      </div>

      <TeamRow
        name={nameOf(match.team_a_id)}
        score={match.score_a}
        isWinner={aWon}
        isLoser={bWon}
        nearFinal={nearFinalA}
      />
      <div className="border-t border-[var(--border-subtle)]" />
      <TeamRow
        name={nameOf(match.team_b_id)}
        score={match.score_b}
        isWinner={bWon}
        isLoser={aWon}
        nearFinal={nearFinalB}
      />

      {canRegister && (
        <div className="p-2 border-t border-[var(--border-subtle)] bg-[var(--bg-subtle)]/30">
          <button
            onClick={() => onOpenScoring(match.id)}
            className="w-full h-8 text-xs font-semibold rounded bg-[var(--text-primary)] text-[var(--bg-surface)] hover:opacity-90 transition"
          >
            Lançar Pontuação
          </button>
        </div>
      )}

      {canAssign && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            const n = parseInt(tableInput, 10);
            if (n > 0) {
              onAssign(match.id, n);
              setTableInput("");
            }
          }}
          className="p-2 border-t border-[var(--border-subtle)] bg-[var(--bg-subtle)]/30 flex gap-1.5"
        >
          <input
            type="number"
            min="1"
            placeholder="Nº Mesa"
            value={tableInput}
            onChange={(e) => setTableInput(e.target.value)}
            className="w-20 h-7 px-2 text-xs font-mono rounded border border-[var(--border-strong)] bg-[var(--bg-surface)] focus:outline-none"
          />
          <button
            type="submit"
            disabled={!tableInput || parseInt(tableInput, 10) <= 0}
            className="flex-1 h-7 text-xs rounded bg-[var(--brand-wine)] text-white font-medium disabled:opacity-40 transition"
          >
            Atribuir Mesa
          </button>
        </form>
      )}

      {canStart && (
        <div className="p-2 border-t border-[var(--border-subtle)] bg-[var(--bg-subtle)]/30 flex gap-1.5">
          <button
            onClick={() => onUnassign(match.id)}
            className="h-7 px-2.5 text-xs font-mono rounded border border-[var(--border-subtle)] hover:bg-[var(--bg-hover)] text-[var(--text-secondary)]"
            title="Retirar mesa"
          >
            Retirar
          </button>
          <button
            onClick={() => onStart(match.id)}
            className="flex-1 h-7 text-xs rounded bg-[#1b6e44] hover:bg-[#155836] text-white font-semibold transition"
          >
            Iniciar Jogo
          </button>
        </div>
      )}
    </div>
  );
}

function TeamRow({
  name,
  score,
  isWinner,
  isLoser,
  nearFinal,
}: {
  name: string;
  score: number | null;
  isWinner: boolean;
  isLoser: boolean;
  nearFinal: boolean;
}) {
  return (
    <div
      className={`team-slot ${isWinner ? "is-winner bar-left" : ""} ${
        isLoser ? "opacity-55" : ""
      }`}
    >
      <div className="flex items-center gap-1.5 min-w-0 flex-1">
        <span
          className={`text-xs truncate ${
            isWinner ? "font-bold text-[var(--text-primary)]" : "font-medium"
          }`}
          title={name}
        >
          {name}
        </span>
        {nearFinal && (
          <span className="text-[9px] font-mono uppercase px-1 py-0.5 rounded bg-amber-500/15 text-amber-700 dark:text-amber-300 font-bold shrink-0">
            Final
          </span>
        )}
      </div>
      <span
        className={`font-mono text-xs tabular-nums shrink-0 ${
          isWinner
            ? "font-bold text-[#1b6e44] dark:text-[#4ade80]"
            : "text-[var(--text-muted)]"
        }`}
      >
        {score ?? "-"}
      </span>
    </div>
  );
}