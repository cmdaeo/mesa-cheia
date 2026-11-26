import {
  POINTS_MAX, SCORE_MAX,
  type GameMode, type Player, type ScoringConfig, type ScoringPatch,
  type ScoreMode, type ScoreUnit, type TeamWithPlayers, type Victory,
} from "./types";

export const UNITS: Array<{ id: ScoreUnit; label: string; short: string; hint: string }> = [
  { id: "team", label: "Por equipa", short: "Equipa", hint: "O número que lanças é o total da equipa." },
  { id: "player", label: "Por pessoa", short: "Pessoa", hint: "Cada pessoa conta o seu; a equipa soma o plantel inteiro." },
];

/** Régua do jogo - não confundir com os formatos de torneio em domain.ts. */
export const SCORE_MODES: Array<{ id: ScoreMode; label: string; short: string; hint: string; hue: string }> = [
  { id: "free", label: "Marcador livre", short: "Livre", hint: "Golos, sets, o que quiseres. Ganha quem tiver mais.", hue: "var(--azure)" },
  { id: "race", label: "Primeiro a X", short: "Corrida", hint: "O jogo só fecha quando um lado chega ao alvo.", hue: "var(--felt)" },
  { id: "split", label: "Total fixo", short: "Total", hint: "Os dois lados dividem sempre o mesmo total (ex.: 120 na sueca).", hue: "var(--wine)" },
];

export const VICTORIES: Array<{ id: Victory; label: string; unit: string; hint: string }> = [
  { id: "wins", label: "Vitórias", unit: "vitórias", hint: "Fecha quando alguém acumula N jogos ganhos." },
  { id: "points", label: "Pontos", unit: "pontos", hint: "Fecha quando alguém acumula N pontos na tabela V/E/D." },
  { id: "rounds", label: "Rondas", unit: "rondas", hint: "Fecha ao fim de N rondas; ganha a melhor classificação." },
];

export const unitMeta = (u: ScoreUnit) => UNITS.find((x) => x.id === u) ?? UNITS[0];
export const scoreModeMeta = (m: ScoreMode) => SCORE_MODES.find((x) => x.id === m) ?? SCORE_MODES[0];
export const victoryMeta = (v: Victory) => VICTORIES.find((x) => x.id === v) ?? VICTORIES[0];
export const isClosedMode = (m: string) => m === "knockout" || m === "league";

export function defaultScoring(mode: GameMode | string): ScoringConfig {
  const closed = isClosedMode(mode);
  return {
    unit: "team", mode: "free",
    target: mode === "knockout" ? 11 : 120,
    allow_draws: mode === "league",
    win_points: closed ? 3 : 1,
    draw_points: closed ? 1 : 0,
    loss_points: 0, victory: "wins", target_wins: 10,
  };
}

/** Acoplamentos estruturais, iguais aos do backend. */
export function normalizeScoring(s: ScoringConfig, mode: GameMode | string): ScoringConfig {
  const out = { ...s };
  if (out.mode === "split") out.unit = "team";
  if (mode === "knockout") out.allow_draws = false;
  if (isClosedMode(mode)) out.victory = "wins";
  out.target = clamp(Math.round(out.target || 0), 1, SCORE_MAX);
  out.target_wins = clamp(Math.round(out.target_wins || 0), 1, SCORE_MAX);
  out.win_points = clamp(Math.round(out.win_points || 0), 0, POINTS_MAX);
  out.draw_points = clamp(Math.round(out.draw_points || 0), 0, POINTS_MAX);
  out.loss_points = clamp(Math.round(out.loss_points || 0), 0, POINTS_MAX);
  return out;
}

export function clamp(v: number, lo: number, hi: number) {
  return Math.max(lo, Math.min(hi, Number.isFinite(v) ? v : lo));
}

export function scoringError(s: ScoringConfig, mode: GameMode | string): string | null {
  if (s.mode !== "free" && (s.target < 1 || s.target > SCORE_MAX))
    return `O alvo do jogo tem de estar entre 1 e ${SCORE_MAX}.`;
  if (s.target_wins < 1 || s.target_wins > SCORE_MAX)
    return `O alvo do torneio tem de estar entre 1 e ${SCORE_MAX}.`;
  if (s.win_points < s.draw_points || s.draw_points < s.loss_points)
    return "Os pontos têm de obedecer a vitória ≥ empate ≥ derrota.";
  if (s.win_points === s.loss_points) return "Ganhar tem de valer mais do que perder.";
  if (s.mode === "split" && s.unit === "player")
    return "Total fixo conta-se por equipa, não por pessoa.";
  if (mode === "knockout" && s.allow_draws)
    return "Eliminatória não admite empates - alguém tem de passar.";
  return null;
}

export function scoringPatch(next: ScoringConfig, prev: ScoringConfig): ScoringPatch | undefined {
  const p: ScoringPatch = {};
  (Object.keys(next) as Array<keyof ScoringConfig>).forEach((k) => {
    if (next[k] !== prev[k]) (p as Record<string, unknown>)[k] = next[k];
  });
  return Object.keys(p).length ? p : undefined;
}

export function rulerChanged(next: ScoringConfig, prev: ScoringConfig) {
  return next.unit !== prev.unit || next.mode !== prev.mode ||
    (next.mode !== "free" && next.target !== prev.target);
}

export const totalOf = (s: ScoringConfig, raw: number, members: number) =>
  s.unit === "player" ? Math.max(0, Math.round(raw)) * Math.max(1, members) : Math.max(0, Math.round(raw));

export interface Resolved { a: number; b: number; error: string | null; winner: "a" | "b" | "draw" | null }

export function resolveScore(
  s: ScoringConfig, rawA: number, rawB: number, sizeA: number, sizeB: number, mode: GameMode | string
): Resolved {
  const a = totalOf(s, rawA, sizeA);
  const b = totalOf(s, rawB, sizeB);
  let error: string | null = null;
  if (rawA > SCORE_MAX || rawB > SCORE_MAX) error = `Cada lado aceita no máximo ${SCORE_MAX}.`;
  else if (s.mode === "split" && a + b !== s.target)
    error = `Os dois lados têm de somar ${s.target} - tens ${a + b}.`;
  else if (s.mode === "race" && a >= s.target && b >= s.target)
    error = `Só um lado pode chegar a ${s.target}.`;
  else if (s.mode === "race" && Math.max(a, b) < s.target)
    error = `O vencedor tem de chegar a ${s.target}.`;
  else if (a === b && !s.allow_draws)
    error = mode === "knockout"
      ? "Eliminatória não admite empates - alguém tem de passar."
      : "Empates estão desligados neste torneio.";
  const winner = a === b ? "draw" : a > b ? "a" : "b";
  return { a, b, error, winner: error ? null : winner };
}

export const pointsOf = (s: ScoringConfig, t: { wins: number; draws: number; losses: number }) =>
  t.wins * s.win_points + t.draws * s.draw_points + t.losses * s.loss_points;

export function sortTeamsBy(teams: TeamWithPlayers[], s: ScoringConfig, mode: string) {
  const byPoints = mode === "league" || s.victory === "points";
  const key = (t: TeamWithPlayers) => (byPoints ? pointsOf(s, t.team) : t.team.wins);
  return [...teams].sort((a, b) =>
    key(b) - key(a) ||
    b.team.points_for - b.team.points_against - (a.team.points_for - a.team.points_against) ||
    b.team.points_for - a.team.points_for ||
    a.team.id - b.team.id);
}

export function sortPlayersBy(players: Player[], s: ScoringConfig) {
  return [...players].sort((a, b) =>
    pointsOf(s, b) - pointsOf(s, a) ||
    b.wins - a.wins ||
    b.points_for - b.points_against - (a.points_for - a.points_against) ||
    a.name.localeCompare(b.name, "pt"));
}

export function rulerLabel(s: ScoringConfig) {
  const unit = s.unit === "player" ? "por pessoa" : "por equipa";
  const m = s.mode === "free" ? "marcador livre"
    : s.mode === "race" ? `primeiro a ${s.target}` : `total de ${s.target}`;
  return `${m} · ${unit}`;
}

export function victoryLabel(s: ScoringConfig, mode: string) {
  if (mode === "knockout") return "vence a final";
  if (mode === "league") return `${s.win_points}/${s.draw_points}/${s.loss_points} pts · todas as jornadas`;
  return `${s.target_wins} ${victoryMeta(s.victory).unit}`;
}

/** Frase completa e explícita do que está em vigor. */
export function scoringSentence(s: ScoringConfig, mode: string, teamSize: number): string[] {
  const out: string[] = [];
  const who = s.unit === "player" ? "cada pessoa" : "cada equipa";
  if (s.mode === "free") out.push(`Lanças o marcador de ${who}; ganha o lado com mais. Não há alvo a atingir.`);
  if (s.mode === "race") out.push(`Lanças o marcador de ${who}; o jogo só é aceite quando um lado chega a ${s.target}.`);
  if (s.mode === "split") out.push(`Os dois lados dividem sempre ${s.target} pontos. Mexer num lado ajusta o outro automaticamente.`);
  if (s.unit === "player" && s.mode !== "split")
    out.push(`Com ${teamSize} pessoa(s) por equipa, cada ponto lançado vale ${teamSize} no marcador da equipa.`);
  out.push(s.allow_draws && mode !== "knockout"
    ? `Empates permitidos: ${s.draw_points} ponto(s) para cada lado.`
    : "Empates não são aceites - o jogo tem de ter um vencedor.");
  out.push(`Tabela: vitória ${s.win_points} · empate ${s.draw_points} · derrota ${s.loss_points}.`);
  if (mode === "knockout") out.push("O torneio fecha quando a final for jogada. A tabela só ordena o percurso.");
  else if (mode === "league") out.push("O torneio fecha na última jornada. Ganha quem somar mais pontos.");
  else out.push(`O torneio fecha quando alguém chegar a ${s.target_wins} ${victoryMeta(s.victory).unit}.`);
  return out;
}

export function victoryProgress(s: ScoringConfig, t: { wins: number; draws: number; losses: number }, mode: string) {
  if (isClosedMode(mode)) return null;
  return {
    value: s.victory === "points" ? pointsOf(s, t) : t.wins,
    target: s.target_wins,
    unit: victoryMeta(s.victory).unit,
  };
}

export function describeScoringPatch(p: ScoringPatch): string[] {
  const bits: string[] = [];
  if (p.unit) bits.push(`contagem ${unitMeta(p.unit).label.toLowerCase()}`);
  if (p.mode) bits.push(scoreModeMeta(p.mode).label.toLowerCase());
  if (p.target !== undefined) bits.push(`alvo do jogo ${p.target}`);
  if (p.allow_draws !== undefined) bits.push(p.allow_draws ? "empates ligados" : "empates desligados");
  if (p.win_points !== undefined || p.draw_points !== undefined || p.loss_points !== undefined)
    bits.push(`tabela ${p.win_points ?? "?"}/${p.draw_points ?? "?"}/${p.loss_points ?? "?"}`);
  if (p.victory) bits.push(`vitória por ${victoryMeta(p.victory).label.toLowerCase()}`);
  if (p.target_wins !== undefined) bits.push(`alvo do torneio ${p.target_wins}`);
  return bits;
}

export function openingScore(s: ScoringConfig): [number, number] {
  if (s.mode === "split") {
    const half = Math.floor(s.target / 2);
    return s.target % 2 === 0 ? [half + 1, half - 1] : [half + 1, half];
  }
  if (s.mode === "race") return [s.target, Math.max(0, s.target - 2)];
  return [0, 0];
}