// src/lib/domain.ts
import {
  TEAM_SIZE_MAX,
  type GameMode,
  type Match,
  type Pairing,
  type DrawOrder,
  type Player,
  type ScoringConfig,
  type TeamView,
  type Tiebreaker,
} from "./types";
import { pointsOf, sortPlayersBy, sortTeamsBy } from "./scoring";

// ===========================================================================
//  MODE METADATA
// ===========================================================================

export interface ModeMeta {
  id: GameMode;
  label: string;
  short: string;
  glyph: string;
  hue: string;
  tagline: string;
  detail: string;
  registration: "teams" | "individual";
  minSize: number;
  maxSize: number;
  closed: boolean;
}

export const MODES: ModeMeta[] = [
  {
    id: "fixed_pairs",
    label: "Equipas Fixas",
    short: "Fixas",
    glyph: "🛡️",
    hue: "var(--felt)",
    tagline: "Tu inscreves as equipas",
    detail:
      "As equipas mantêm-se até ao fim e são emparelhadas por nível: quem vai ganhando defronta quem vai ganhando. Podes juntar equipas a meio.",
    registration: "teams",
    minSize: 1,
    maxSize: TEAM_SIZE_MAX,
    closed: false,
  },
  {
    id: "random_once",
    label: "Sorteio Único",
    short: "Sorteio",
    glyph: "🎲",
    hue: "var(--brass)",
    tagline: "Sorteia no arranque e mantém",
    detail:
      "Inscreves pessoas individualmente. No arranque o sistema forma as equipas do tamanho que escolheres e elas ficam fixas até ao fim.",
    registration: "individual",
    minSize: 2,
    maxSize: TEAM_SIZE_MAX,
    closed: false,
  },
  {
    id: "rotating",
    label: "Rotação por Ronda",
    short: "Rotação",
    glyph: "🔄",
    hue: "var(--violet)",
    tagline: "Equipas novas a cada ronda",
    detail:
      "Inscreves pessoas individualmente e a cada ronda há equipas novas, evitando repetir parceiros. A classificação é individual.",
    registration: "individual",
    minSize: 2,
    maxSize: TEAM_SIZE_MAX,
    closed: false,
  },
  {
    id: "knockout",
    label: "Eliminatória",
    short: "Eliminatória",
    glyph: "⚽",
    hue: "var(--wine)",
    tagline: "Perde, sai",
    detail:
      "Quadro com byes automáticos. O vencedor de cada jogo avança sozinho até à final. Não há alvo de vitórias: ganha quem vence a final.",
    registration: "teams",
    minSize: 1,
    maxSize: TEAM_SIZE_MAX,
    closed: true,
  },
  {
    id: "league",
    label: "Liga",
    short: "Liga",
    glyph: "🏆",
    hue: "var(--azure)",
    tagline: "Todos contra todos",
    detail:
      "Calendário pelo algoritmo do círculo, gerado todo no arranque. A tabela de pontos é tua: escolhe quanto vale ganhar, empatar e perder.",
    registration: "teams",
    minSize: 1,
    maxSize: TEAM_SIZE_MAX,
    closed: true,
  },
];

export function modeMeta(mode: string): ModeMeta {
  return (
    MODES.find((m) => m.id === mode) ?? {
      id: "fixed_pairs",
      label: mode,
      short: mode,
      glyph: "•",
      hue: "var(--text-secondary)",
      tagline: "",
      detail: "",
      registration: "teams",
      minSize: 1,
      maxSize: TEAM_SIZE_MAX,
      closed: false,
    }
  );
}

export const isIndividual = (m: string) => modeMeta(m).registration === "individual";
export const isClosed = (m: string) => modeMeta(m).closed;
export const isBracket = (m: string) => m === "knockout";
export const isLeague = (m: string) => m === "league";
export const usesManualRounds = (m: string) => !isClosed(m);
export const sizeBounds = (m: string) => ({ min: modeMeta(m).minSize, max: modeMeta(m).maxSize });

// ===========================================================================
//  FASE 3: PAIRING & DRAW ORDER HELPERS
// ===========================================================================

export const PAIRINGS: Array<{ id: Pairing; label: string; hint: string; icon: string }> = [
  { id: "level", label: "Por Nível (Suíço)", hint: "Quem ganha joga com quem ganha.", icon: "📊" },
  { id: "random", label: "Aleatório", hint: "Sorteio puro a cada ronda.", icon: "🎲" },
  { id: "mexicano", label: "Mexicano", hint: "1º+4º vs 2º+3º. Máxima competitividade.", icon: "🇲🇽" },
  { id: "americano", label: "Americano", hint: "Parcerias otimizadas para rodar com todos.", icon: "🇺🇸" },
];

export const DRAW_ORDERS: Array<{ id: DrawOrder; label: string; hint: string; icon: string }> = [
  { id: "shuffle", label: "Sorteio (Seed)", hint: "Reproduzível com a mesma seed.", icon: "🔀" },
  { id: "arrival", label: "Chegada", hint: "Agrupa pela ordem de inscrição.", icon: "📥" },
  { id: "pots", label: "Potes", hint: "1 de cada pote por equipa (ex: 1 forte + 1 fraco).", icon: "🏺" },
  { id: "seeded", label: "Seeding Manual", hint: "Ordena pelo 'Pote' definido no jogador.", icon: "🌱" },
];

export function pairingMeta(p: Pairing) {
  return PAIRINGS.find((x) => x.id === p) ?? PAIRINGS[0];
}

export function drawOrderMeta(d: DrawOrder) {
  return DRAW_ORDERS.find((x) => x.id === d) ?? DRAW_ORDERS[0];
}

// ===========================================================================
//  FASE 5: TIEBREAKER HELPERS
// ===========================================================================

export const TIEBREAKERS: Array<{ id: Tiebreaker; label: string; hint: string }> = [
  { id: "point_diff", label: "Diferença de Pontos", hint: "PF - PA (clássico)." },
  { id: "points_for", label: "Pontos Marcados", hint: "Total de pontos a favor." },
  { id: "points_against", label: "Pontos Sofridos", hint: "Menos é melhor." },
  { id: "wins", label: "Vitórias", hint: "Número total de vitórias." },
  { id: "head_to_head", label: "Confronto Direto", hint: "Resultado entre os empatados." },
  { id: "buchholz", label: "Buchholz (SOS)", hint: "Soma dos pontos dos adversários." },
];

export function tiebreakerMeta(t: Tiebreaker) {
  return TIEBREAKERS.find((x) => x.id === t) ?? TIEBREAKERS[0];
}

// ===========================================================================
//  FASE 4: TABLE TAGS HELPERS
// ===========================================================================

export const TABLE_TAG_PRESETS = [
  { id: "finals_only", label: "Apenas Finais", color: "var(--wine)" },
  { id: "final_capable", label: "Capaz p/ Finais", color: "var(--brass)" },
  { id: "semi_capable", label: "Capaz p/ Meias", color: "var(--azure)" },
  { id: "small_only", label: "Apenas Pequenas", color: "var(--violet)" },
  { id: "not_for_finals", label: "Não p/ Finais", color: "var(--clay)" },
];

export function tableTagLabel(tag: string): string {
  return TABLE_TAG_PRESETS.find((t) => t.id === tag)?.label ?? tag;
}

export function tableTagColor(tag: string): string {
  return TABLE_TAG_PRESETS.find((t) => t.id === tag)?.color ?? "var(--text-secondary)";
}

// ===========================================================================
//  TEAMS & MATCHES
// ===========================================================================

export const teamLabel = (t?: TeamView | null, id?: number | null): string => {
  if (!t) return id && id > 0 ? `Equipa #${id}` : "A definir";
  if (t.name?.trim()) return t.name;
  if (!t.members.length) return `Equipa #${t.id}`;
  return t.members.map((m) => m.name).join(" & ");
};

export const teamShort = (t?: TeamView | null, id?: number | null): string => {
  if (!t) return id && id > 0 ? `#${id}` : "-";
  if (t.name?.trim()) return t.name;
  if (!t.members.length) return `#${t.id}`;
  if (t.members.length <= 2) return t.members.map((m) => m.name).join(" & ");
  return `${t.members[0].name} +${t.members.length - 1}`;
};

export const gamesPlayed = (t: { wins: number; draws: number; losses: number }) => t.wins + t.draws + t.losses;
export const diff = (t: { points_for: number; points_against: number }) => t.points_for - t.points_against;

export const sortTeams = (
  teams: TeamView[],
  mode: string,
  scoring: ScoringConfig,
  tiebreakers?: Tiebreaker[],
  matches?: Match[]
) => sortTeamsBy(teams, scoring, mode, tiebreakers, matches);

export const sortPlayers = (players: Player[], scoring: ScoringConfig) => sortPlayersBy(players, scoring);

export const standingsValue = (
  t: { wins: number; draws: number; losses: number; penalty_points?: number },
  mode: string,
  s: ScoringConfig
) => (mode === "league" || s.victory === "points" ? pointsOf(s, t) : t.wins);

export const isReady = (m: Match) => m.team_a_id > 0 && !!m.team_b_id && m.team_b_id > 0;
export const isBye = (m: Match) => m.result_type === "bye" || m.result_type === "knockout_bye";
export const isForfeit = (m: Match) => m.result_type === "forfeit" || m.result_type === "withdrawal";

export const RESULT_TYPE_LABEL: Record<string, string> = {
  manual: "Manual",
  soft_draw: "Soft Draw",
  referee: "Árbitro",
  forfeit: "Falta de comparência",
  forfeit_a: "Falta de comparência",
  forfeit_b: "Falta de comparência",
  wo_a: "Falta de comparência",
  wo_b: "Falta de comparência",
  withdrawal: "Desistência",
  bye: "Isento",
  knockout_bye: "Isento",
};

export type Outcome = "a" | "b" | "draw" | null;
export function outcome(m: Match): Outcome {
  if (m.status !== "finished") return null;
  if (m.result_type === "soft_draw") return "draw";
  if (m.score_a === null || m.score_b === null) return null;
  return m.score_a > m.score_b ? "a" : m.score_b > m.score_a ? "b" : "draw";
}

export const roundsOf = (ms: Match[]) => [...new Set(ms.map((m) => m.round))].sort((a, b) => a - b);

export function groupByRound(ms: Match[]): Record<number, Match[]> {
  const out: Record<number, Match[]> = {};
  for (const m of ms) (out[m.round] ??= []).push(m);
  for (const k of Object.keys(out)) {
    out[+k].sort((a, b) => (a.bracket_position ?? a.table_no) - (b.bracket_position ?? b.table_no) || a.id - b.id);
  }
  return out;
}

export function roundName(round: number, total: number): string {
  const fromEnd = total - round;
  if (fromEnd === 0) return "Final";
  if (fromEnd === 1) return "Meias-finais";
  if (fromEnd === 2) return "Quartos";
  if (fromEnd === 3) return "Oitavos";
  if (fromEnd === 4) return "16-avos";
  return `Ronda ${round}`;
}

export function knockoutChampion(ms: Match[]): number | null {
  if (!ms.length || !ms.every((m) => m.status === "finished")) return null;
  const max = Math.max(...ms.map((m) => m.round));
  const finals = ms.filter((m) => m.round === max);
  if (finals.length !== 1) return null;
  const w = outcome(finals[0]);
  return w === "a" ? finals[0].team_a_id : w === "b" ? (finals[0].team_b_id ?? null) : null;
}

export function eliminatedTeams(ms: Match[]): Set<number> {
  const out = new Set<number>();
  for (const m of ms) {
    if (isBye(m)) continue;
    const w = outcome(m);
    if (w === "a" && m.team_b_id) out.add(m.team_b_id);
    if (w === "b") out.add(m.team_a_id);
  }
  return out;
}

export const nextPow2 = (n: number) => {
  let p = 1;
  while (p < n) p *= 2;
  return p;
};

export interface Shape {
  teams: number;
  rounds: number;
  games: number;
  byes: number;
  loose: number;
  perRound: number;
}

export function formatShape(mode: string, participants: number, teamSize: number, targetWins: number): Shape {
  const individual = isIndividual(mode);
  const size = Math.max(1, teamSize);
  const teams = individual ? Math.floor(participants / size) : participants;
  const loose = individual ? participants - teams * size : 0;
  if (teams < 2) return { teams, rounds: 0, games: 0, byes: 0, loose, perRound: 0 };
  if (isBracket(mode)) {
    const size2 = nextPow2(teams);
    return {
      teams,
      rounds: Math.round(Math.log2(size2)),
      games: teams - 1,
      byes: size2 - teams,
      loose,
      perRound: Math.floor(teams / 2),
    };
  }
  if (isLeague(mode)) {
    const odd = teams % 2 === 1;
    return {
      teams,
      rounds: odd ? teams : teams - 1,
      games: (teams * (teams - 1)) / 2,
      byes: odd ? teams : 0,
      loose,
      perRound: Math.floor(teams / 2),
    };
  }
  return {
    teams,
    rounds: Math.max(1, targetWins),
    games: Math.floor(teams / 2) * Math.max(1, targetWins),
    byes: teams % 2,
    loose,
    perRound: Math.floor(teams / 2),
  };
}

export function formatWarnings(mode: string, participants: number, teamSize: number): string[] {
  const s = formatShape(mode, participants, teamSize, 1);
  const out: string[] = [];
  if (isIndividual(mode) && s.loose > 0)
    out.push(`${s.loose} pessoa(s) não fecham equipa de ${teamSize} e ficam de fora do sorteio.`);
  if (s.teams < 2)
    out.push(`Precisas de pelo menos 2 equipas - com ${participants} ${isIndividual(mode) ? "pessoas" : "equipas"} ainda não dá.`);
  else if (s.teams % 2 === 1 && !isLeague(mode))
    out.push("Número ímpar de equipas: uma fica isenta (bye) em cada ronda.");
  if (isIndividual(mode) && participants % teamSize !== 0) out.push(`O total tem de ser múltiplo de ${teamSize}.`);
  return out;
}

// ===========================================================================
//  FORMATTING
// ===========================================================================

export const formatElapsed = (seconds: number) => {
  const s = Math.max(0, Math.floor(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return h > 0
    ? `${h}:${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`
    : `${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
};

export const formatClock = (d: Date) => d.toLocaleTimeString("pt-PT", { hour: "2-digit", minute: "2-digit" });
export const formatDate = (ts: number) =>
  new Date(ts * 1000).toLocaleDateString("pt-PT", { day: "2-digit", month: "short", year: "numeric" });
export const formatDateTime = (ts: number) =>
  new Date(ts * 1000).toLocaleString("pt-PT", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" });
export const formatDay = (ts: number) =>
  new Date(ts * 1000).toLocaleDateString("pt-PT", { weekday: "long", day: "2-digit", month: "long" });

export const STATUS_LABEL: Record<string, string> = {
  draft: "Sem mesa",
  pending: "À espera",
  playing: "A jogar",
  finished: "Terminado",
};

export const statusHue = (s: string) =>
  s === "playing"
    ? "var(--felt)"
    : s === "pending"
      ? "var(--brass)"
      : s === "finished"
        ? "var(--text-muted)"
        : "var(--text-secondary)";

export const TOURNAMENT_STATUS: Record<string, { label: string; hue: string }> = {
  registration: { label: "Inscrições", hue: "var(--brass)" },
  running: { label: "Em curso", hue: "var(--felt)" },
  finished: { label: "Concluído", hue: "var(--azure)" },
  aborted: { label: "Cancelado", hue: "var(--clay)" },
};

export function progressOf(
  s: ScoringConfig,
  t: { wins: number; draws: number; losses: number; penalty_points?: number }
) {
  return s.victory === "points" ? pointsOf(s, t) : t.wins;
}