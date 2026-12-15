import {
  POINTS_MAX,
  SCORE_MAX,
  type GameMode,
  type Match,
  type Player,
  type ScoringConfig,
  type ScoringPatch,
  type ScoreMode,
  type ScoreUnit,
  type TeamView,
  type Tiebreaker,
  type Victory,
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
    unit: "team",
    mode: "free",
    target: mode === "knockout" ? 11 : 120,
    min_lead: null,
    point_cap: null,
    allow_draws: mode === "league",
    allow_soft_draw: false,
    win_points: closed ? 3 : 1,
    draw_points: closed ? 1 : 0,
    loss_points: 0,
    victory: "wins",
    target_wins: 10,
  };
}

/** Acoplamentos estruturais, iguais aos do backend. */
export function normalizeScoring(s: ScoringConfig, mode: GameMode | string): ScoringConfig {
  const out = { ...s };
  if (out.mode === "split") out.unit = "team";
  if (out.mode !== "race") {
    out.min_lead = null;
    out.point_cap = null;
  } else {
    if (!out.min_lead || out.min_lead <= 1) {
      out.min_lead = null;
    } else {
      out.min_lead = clamp(Math.round(out.min_lead), 2, SCORE_MAX);
    }
    if (!out.point_cap || out.point_cap <= 0) {
      out.point_cap = null;
    } else {
      out.point_cap = clamp(Math.round(out.point_cap), 2, SCORE_MAX);
    }
  }
  if (mode === "knockout") {
    out.allow_draws = false;
    out.allow_soft_draw = false;
  }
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
  if (s.min_lead != null && (s.min_lead < 2 || s.min_lead > SCORE_MAX))
    return `A vantagem mínima tem de estar entre 2 e ${SCORE_MAX}.`;
  if (s.point_cap != null && (s.point_cap <= s.target || s.point_cap > SCORE_MAX))
    return `O teto de pontos tem de estar entre ${s.target + 1} e ${SCORE_MAX}.`;
  if (s.target_wins < 1 || s.target_wins > SCORE_MAX)
    return `O alvo do torneio tem de estar entre 1 e ${SCORE_MAX}.`;
  if (s.win_points < s.draw_points || s.draw_points < s.loss_points)
    return "Os pontos têm de obedecer a vitória ≥ empate ≥ derrota.";
  if (s.win_points === s.loss_points) return "Ganhar tem de valer mais do que perder.";
  if (s.mode === "split" && s.unit === "player")
    return "Total fixo conta-se por equipa, não por pessoa.";
  if (mode === "knockout" && s.allow_draws)
    return "Eliminatória não admite empates - alguém tem de passar.";
  if (mode === "knockout" && s.allow_soft_draw)
    return "Eliminatória não admite Soft Draw.";
  return null;
}

export function scoringPatch(next: ScoringConfig, prev: ScoringConfig): ScoringPatch | undefined {
  const p: ScoringPatch = {};
  (Object.keys(next) as Array<keyof ScoringConfig>).forEach((k) => {
    if (k === "min_lead" || k === "point_cap") {
      const nv = next[k] ?? null;
      const pv = prev[k] ?? null;
      if (nv !== pv) (p as Record<string, unknown>)[k] = nv;
    } else if (k === "allow_soft_draw") {
      const nv = Boolean(next[k]);
      const pv = Boolean(prev[k]);
      if (nv !== pv) (p as Record<string, unknown>)[k] = nv;
    } else if (next[k] !== prev[k]) {
      (p as Record<string, unknown>)[k] = next[k];
    }
  });
  return Object.keys(p).length ? p : undefined;
}

export function rulerChanged(next: ScoringConfig, prev: ScoringConfig) {
  return (
    next.unit !== prev.unit ||
    next.mode !== prev.mode ||
    (next.mode !== "free" && next.target !== prev.target) ||
    (next.mode === "race" &&
      ((next.min_lead ?? null) !== (prev.min_lead ?? null) ||
        (next.point_cap ?? null) !== (prev.point_cap ?? null)))
  );
}

export const totalOf = (s: ScoringConfig, raw: number, members: number) =>
  s.unit === "player" ? Math.max(0, Math.round(raw)) * Math.max(1, members) : Math.max(0, Math.round(raw));

/** Valida pontuação em modo "race", suportando vantagem mínima (>= 2) e teto opcional. */
export function validateRaceScore(a: number, b: number, s: ScoringConfig): string | null {
  const lead = s.min_lead ?? 1;
  if (lead >= 2) {
    const top = Math.max(a, b);
    const diff = Math.abs(a - b);
    if (s.point_cap != null && s.point_cap > 0) {
      if (top > s.point_cap) {
        return `A pontuação não pode ultrapassar o teto de ${s.point_cap}.`;
      }
      if (top < s.target) {
        return `O vencedor tem de chegar a ${s.target}.`;
      }
      if (top === s.point_cap) {
        if (diff < 1) {
          return `No teto de ${s.point_cap} pontos, o vencedor precisa de pelo menos 1 ponto de vantagem.`;
        }
      } else if (diff < lead) {
        return `O vencedor precisa de uma vantagem mínima de ${lead} pontos (ou atingir o teto de ${s.point_cap}).`;
      }
    } else {
      if (top < s.target) {
        return `O vencedor tem de chegar a ${s.target}.`;
      }
      if (diff < lead) {
        return `O vencedor precisa de uma vantagem mínima de ${lead} pontos.`;
      }
    }
  } else {
    if (a >= s.target && b >= s.target) {
      return `Só um lado pode chegar a ${s.target}.`;
    }
    if (Math.max(a, b) < s.target) {
      return `O vencedor tem de chegar a ${s.target}.`;
    }
  }
  return null;
}

export interface Resolved {
  a: number;
  b: number;
  error: string | null;
  winner: "a" | "b" | "draw" | null;
}

export interface ResolveScoreOpts {
  softDraw?: boolean;
}

export function resolveScore(
  s: ScoringConfig,
  rawA: number,
  rawB: number,
  sizeA: number,
  sizeB: number,
  mode: GameMode | string,
  opts?: ResolveScoreOpts
): Resolved {
  const a = totalOf(s, rawA, sizeA);
  const b = totalOf(s, rawB, sizeB);
  const lead = s.min_lead ?? 1;
  const uncappedDeuce = s.mode === "race" && lead >= 2 && !(s.point_cap && s.point_cap > 0);
  const isSoftDraw = Boolean(opts?.softDraw);

  let error: string | null = null;
  if (!uncappedDeuce && (rawA > SCORE_MAX || rawB > SCORE_MAX)) {
    error = `Cada lado aceita no máximo ${SCORE_MAX}.`;
  } else if (isSoftDraw) {
    if (mode === "knockout") {
      error = "Eliminatória não admite Soft Draw.";
    } else if (a !== b) {
      error = "Para fechar como Soft Draw, as pontuações têm de estar empatadas.";
    }
  } else if (s.mode === "split" && a + b !== s.target) {
    error = `Os dois lados têm de somar ${s.target} - tens ${a + b}.`;
  } else if (s.mode === "race") {
    error = validateRaceScore(a, b, s);
  }

  if (!error && a === b && !s.allow_draws && !isSoftDraw) {
    error =
      mode === "knockout"
        ? "Eliminatória não admite empates - alguém tem de passar."
        : "Empates estão desligados neste torneio.";
  }
  const winner = a === b ? "draw" : a > b ? "a" : "b";
  return { a, b, error, winner: error ? null : winner };
}

export interface ResolvedSets {
  setsA: number;
  setsB: number;
  pointsA: number;
  pointsB: number;
  error: string | null;
  winner: "a" | "b" | "draw" | null;
}

export interface ResolveSetsOpts {
  bestOf?: number;
  scoring?: ScoringConfig;
  softDraw?: boolean;
}

/** Valida e contabiliza sets (Best-of-X) para jogos multi-set */
export function resolveSets(
  sets: [number, number][],
  bestOfOrOpts?: number | ResolveSetsOpts,
  scoringArg?: ScoringConfig
): ResolvedSets {
  const opts: ResolveSetsOpts =
    typeof bestOfOrOpts === "number"
      ? { bestOf: bestOfOrOpts, scoring: scoringArg }
      : { ...(bestOfOrOpts ?? {}), scoring: bestOfOrOpts?.scoring ?? scoringArg };
  const { bestOf, scoring, softDraw } = opts;

  let setsA = 0;
  let setsB = 0;
  let pointsA = 0;
  let pointsB = 0;

  if (!sets.length) {
    return { setsA: 0, setsB: 0, pointsA: 0, pointsB: 0, error: "Adiciona pelo menos 1 set.", winner: null };
  }

  const lead = scoring?.min_lead ?? 1;
  const uncappedDeuce = scoring?.mode === "race" && lead >= 2 && !(scoring.point_cap && scoring.point_cap > 0);

  for (let i = 0; i < sets.length; i++) {
    const [sa, sb] = sets[i];
    const isLast = i === sets.length - 1;
    if (sa < 0 || sb < 0 || (!uncappedDeuce && (sa > SCORE_MAX || sb > SCORE_MAX))) {
      return {
        setsA,
        setsB,
        pointsA,
        pointsB,
        error: `Set ${i + 1}: pontuação inválida.`,
        winner: null,
      };
    }

    const allowTiedOvertimeSet = Boolean(softDraw && isLast && sa === sb);

    if (!allowTiedOvertimeSet) {
      if (sa === sb) {
        return {
          setsA,
          setsB,
          pointsA,
          pointsB,
          error: `Set ${i + 1}: um set não pode terminar empatado.`,
          winner: null,
        };
      }
      if (scoring?.mode === "split" && sa + sb !== scoring.target) {
        return {
          setsA,
          setsB,
          pointsA,
          pointsB,
          error: `Set ${i + 1}: os dois lados têm de somar ${scoring.target} - tens ${sa + sb}.`,
          winner: null,
        };
      }
      if (scoring?.mode === "race") {
        const raceErr = validateRaceScore(sa, sb, scoring);
        if (raceErr) {
          return {
            setsA,
            setsB,
            pointsA,
            pointsB,
            error: `Set ${i + 1}: ${raceErr}`,
            winner: null,
          };
        }
      }
    }

    pointsA += sa;
    pointsB += sb;
    if (sa > sb) setsA++;
    else if (sb > sa) setsB++;
  }

  if (setsA === setsB) {
    if (softDraw) {
      return {
        setsA,
        setsB,
        pointsA,
        pointsB,
        error: null,
        winner: "draw",
      };
    }
    return {
      setsA,
      setsB,
      pointsA,
      pointsB,
      error: "Empate em sets - adiciona um set decisivo.",
      winner: null,
    };
  }

  if (softDraw) {
    return {
      setsA,
      setsB,
      pointsA,
      pointsB,
      error: "Para fechar como Soft Draw, o total de sets tem de estar empatado.",
      winner: null,
    };
  }

  if (bestOf && bestOf > 0) {
    const needed = Math.ceil(bestOf / 2);
    if (Math.max(setsA, setsB) < needed) {
      return {
        setsA,
        setsB,
        pointsA,
        pointsB,
        error: `Melhor de ${bestOf}: o vencedor precisa de ${needed} set(s).`,
        winner: null,
      };
    }
  }

  return {
    setsA,
    setsB,
    pointsA,
    pointsB,
    error: null,
    winner: setsA > setsB ? "a" : "b",
  };
}

export const pointsOf = (
  s: ScoringConfig,
  t: { wins: number; draws: number; losses: number; penalty_points?: number }
) =>
  t.wins * s.win_points +
  t.draws * s.draw_points +
  t.losses * s.loss_points +
  (t.penalty_points ?? 0);

export function primaryMetric(
  row: {
    match_points?: number;
    points?: number;
    wins?: number;
    draws?: number;
    losses?: number;
    penalty_points?: number;
  },
  s?: ScoringConfig,
  mode?: string
): number {
  if (typeof row.match_points === "number") {
    return row.match_points + (row.penalty_points ?? 0);
  }
  if (s && mode && mode !== "league" && s.victory !== "points") {
    return row.wins ?? 0;
  }
  if (s && typeof row.wins === "number") {
    return pointsOf(s, {
      wins: row.wins,
      draws: row.draws ?? 0,
      losses: row.losses ?? 0,
      penalty_points: row.penalty_points,
    });
  }
  return (row.points ?? 0) + (row.penalty_points ?? 0);
}

function compareHeadToHead(aId: number, bId: number, matches: Match[]): number {
  let aScore = 0;
  let bScore = 0;
  let aDiff = 0;
  for (const m of matches) {
    if (m.status !== "finished" || m.score_a === null || m.score_b === null) continue;
    if (m.team_a_id === aId && m.team_b_id === bId) {
      if (m.score_a > m.score_b) aScore += 2;
      else if (m.score_b > m.score_a) bScore += 2;
      else {
        aScore += 1;
        bScore += 1;
      }
      aDiff += m.score_a - m.score_b;
    } else if (m.team_a_id === bId && m.team_b_id === aId) {
      if (m.score_b > m.score_a) aScore += 2;
      else if (m.score_a > m.score_b) bScore += 2;
      else {
        aScore += 1;
        bScore += 1;
      }
      aDiff += m.score_b - m.score_a;
    }
  }
  return bScore - aScore || -aDiff;
}

function buchholzOf(teamId: number, matches: Match[], primaryByTeam: Map<number, number>): number {
  let sum = 0;
  for (const m of matches) {
    if (m.status !== "finished") continue;
    if (m.team_a_id === teamId && m.team_b_id && m.team_b_id > 0) {
      sum += primaryByTeam.get(m.team_b_id) ?? 0;
    } else if (m.team_b_id === teamId && m.team_a_id > 0) {
      sum += primaryByTeam.get(m.team_a_id) ?? 0;
    }
  }
  return sum;
}

export function sortTeamsBy(
  teams: TeamView[],
  s: ScoringConfig,
  mode: string,
  tiebreakers?: Tiebreaker[],
  matches?: Match[]
) {
  const byPoints = mode === "league" || s.victory === "points";
  const key = (t: TeamView) => (byPoints ? pointsOf(s, t) : t.wins);
  const chain: Tiebreaker[] =
    tiebreakers && tiebreakers.length > 0 ? tiebreakers : ["point_diff", "points_for"];

  const primaryMap = new Map<number, number>();
  for (const t of teams) primaryMap.set(t.id, key(t));

  return [...teams].sort((a, b) => {
    const primary = key(b) - key(a);
    if (primary !== 0) return primary;

    for (const tb of chain) {
      let cmp = 0;
      switch (tb) {
        case "point_diff":
          cmp =
            b.points_for -
            b.points_against -
            (a.points_for - a.points_against);
          break;
        case "points_for":
          cmp = b.points_for - a.points_for;
          break;
        case "points_against":
          cmp = a.points_against - b.points_against;
          break;
        case "wins":
          cmp = b.wins - a.wins;
          break;
        case "head_to_head":
          if (matches) cmp = compareHeadToHead(a.id, b.id, matches);
          break;
        case "buchholz":
          if (matches) {
            cmp =
              buchholzOf(b.id, matches, primaryMap) -
              buchholzOf(a.id, matches, primaryMap);
          }
          break;
      }
      if (cmp !== 0) return cmp;
    }

    return a.id - b.id;
  });
}

export function sortPlayersBy(players: Player[], s: ScoringConfig) {
  return [...players].sort(
    (a, b) =>
      pointsOf(s, b) - pointsOf(s, a) ||
      b.wins - a.wins ||
      b.points_for - b.points_against - (a.points_for - a.points_against) ||
      a.name.localeCompare(b.name, "pt")
  );
}

export function rulerLabel(s: ScoringConfig) {
  const unit = s.unit === "player" ? "por pessoa" : "por equipa";
  const m =
    s.mode === "free"
      ? "marcador livre"
      : s.mode === "race"
        ? `primeiro a ${s.target}`
        : `total de ${s.target}`;
  return `${m} · ${unit}`;
}

export function victoryLabel(s: ScoringConfig, mode: string) {
  if (mode === "knockout") return "vence a final";
  if (mode === "league") return `${s.win_points}/${s.draw_points}/${s.loss_points} pts · todas as jornadas`;
  return `${s.target_wins} ${victoryMeta(s.victory).unit}`;
}

/** Frase completa e explícita do que está em vigor. */
/** Frase completa e explícita do que está em vigor. */
export function scoringSentence(s: ScoringConfig, mode: string, teamSize: number): string[] {
  const out: string[] = [];
  const who = s.unit === "player" ? "cada pessoa" : "cada equipa";
  if (s.mode === "free") out.push(`Lanças o marcador de ${who}; ganha o lado com mais. Não há alvo a atingir.`);
  if (s.mode === "race") {
    const lead = s.min_lead ?? 1;
    if (lead >= 2 && s.point_cap) {
      out.push(
        `Lanças o marcador de ${who}; ganha quem chegar a ${s.target} com vantagem mínima de ${lead} pontos (morte súbita aos ${s.point_cap}).`
      );
    } else if (lead >= 2) {
      out.push(`Lanças o marcador de ${who}; ganha quem chegar a ${s.target} com vantagem mínima de ${lead} pontos.`);
    } else {
      out.push(`Lanças o marcador de ${who}; o jogo só é aceite quando um lado chega a ${s.target}.`);
    }
  }
  if (s.mode === "split")
    out.push(`Os dois lados dividem sempre ${s.target} pontos. Mexer num lado ajusta o outro automaticamente.`);
  if (s.unit === "player" && s.mode !== "split")
    out.push(`Com ${teamSize} pessoa(s) por equipa, cada ponto lançado vale ${teamSize} no marcador da equipa.`);
  out.push(
    s.allow_draws && mode !== "knockout"
      ? `Empates permitidos: ${s.draw_points} ponto(s) para cada lado.`
      : s.allow_soft_draw && mode !== "knockout"
        ? `Empates normais desligados, mas Soft Draw administrativo permitido (${s.draw_points} pt).`
        : "Empates não são aceites - o jogo tem de ter um vencedor."
  );
  out.push(`Tabela: vitória ${s.win_points} · empate ${s.draw_points} · derrota ${s.loss_points}.`);
  if (mode === "knockout") out.push("O torneio fecha quando a final for jogada. A tabela só ordena o percurso.");
  else if (mode === "league") out.push("O torneio fecha na última jornada. Ganha quem somar mais pontos.");
  else out.push(`O torneio fecha quando alguém chegar a ${s.target_wins} ${victoryMeta(s.victory).unit}.`);
  return out;
}

export function victoryProgress(
  s: ScoringConfig,
  t: { wins: number; draws: number; losses: number; penalty_points?: number },
  mode: string
) {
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
  if (p.min_lead !== undefined)
    bits.push(p.min_lead && p.min_lead >= 2 ? `vantagem mínima ${p.min_lead}` : "sem vantagem mínima");
  if (p.point_cap !== undefined)
    bits.push(p.point_cap ? `teto ${p.point_cap}` : "sem teto de pontos");
  if (p.allow_draws !== undefined) bits.push(p.allow_draws ? "empates ligados" : "empates desligados");
  if (p.allow_soft_draw !== undefined) bits.push(p.allow_soft_draw ? "soft draw ligado" : "soft draw desligado");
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
  if (s.mode === "race") {
    const lead = Math.max(1, s.min_lead ?? 1);
    return [s.target, Math.max(0, s.target - Math.max(2, lead))];
  }
  return [0, 0];
}