export type GameMode = "fixed_pairs" | "random_once" | "rotating" | "knockout" | "league";

/** Unidade da contagem lançada no jogo. */
export type ScoreUnit = "team" | "player";
/** Como se decide um jogo. */
export type ScoreMode = "free" | "race" | "split";
/** Como se decide o torneio. */
export type Victory = "wins" | "points" | "rounds";
export type ResetLevel = "none" | "matches" | "roster";

export const TEAM_SIZE_MIN = 1;
export const TEAM_SIZE_MAX = 11;
export const SCORE_MAX = 999;
export const POINTS_MAX = 99;

export interface ScoringConfig {
  unit: ScoreUnit;
  mode: ScoreMode;
  /** Alvo do jogo: primeiro a chegar (race) ou total a dividir (split). */
  target: number;
  allow_draws: boolean;
  win_points: number;
  draw_points: number;
  loss_points: number;
  victory: Victory;
  /** Alvo do torneio conforme `victory`. */
  target_wins: number;
}

export type ScoringPatch = Partial<ScoringConfig>;

export interface Preset {
  id: string;
  name: string;
  icon: string;
  mode: GameMode;
  registration: "teams" | "individual";
  team_size: number;
  scoring: ScoringConfig;
  description: string;
}

export interface Tournament {
  id: number;
  preset_id: string;
  name: string;
  mode: GameMode;
  status: "registration" | "running" | "finished" | "aborted" | string;
  config_json: string;
  created_at: number;
  finished_at: number | null;
  seed: number;
}

export interface Player {
  id: number; tournament_id: number; name: string;
  wins: number; losses: number; draws: number;
  points_for: number; points_against: number;
}

export interface Team {
  id: number; tournament_id: number; name: string | null;
  player_a_id: number; player_b_id: number | null; round_formed: number | null;
  wins: number; losses: number; draws: number;
  points_for: number; points_against: number;
}

export interface TeamMember { player_id: number; name: string; slot: number }
export interface TeamWithPlayers { team: Team; members: TeamMember[] }

export interface Match {
  id: number; tournament_id: number; round: number; table_no: number;
  bracket_position: number | null;
  team_a_id: number; team_b_id: number | null;
  score_a: number | null; score_b: number | null;
  result_type: string | null; status: string;
  started_at: number | null; finished_at: number | null; assigned_at: number | null;
}

export interface TournamentConfig {
  team_size: number;
  target_wins: number;
  scoring: ScoringConfig;
}

export interface CreateTournamentInput {
  preset_id: string;
  name: string;
  mode?: GameMode;
  team_size?: number;
  target_wins?: number;
  scoring?: ScoringPatch;
  extra_config?: Record<string, unknown>;
}

export interface TournamentPatch {
  name?: string;
  mode?: GameMode;
  team_size?: number;
  target_wins?: number;
  scoring?: ScoringPatch;
  extra_config?: Record<string, unknown>;
}

export interface UpdatePlan {
  reset: ResetLevel;
  reasons: string[];
  matches_lost: number;
  finished_lost: number;
  teams_lost: number;
  players_kept: number;
  structural: boolean;
  new_mode: GameMode;
  new_team_size: number;
}

export interface AuditEntry {
  id: number; ts: number; actor: string; action: string;
  entity: string; entity_id: number | null; detail: string | null;
}

export interface RemoteInfo {
  running: boolean; ip: string | null; port: number | null; has_password: boolean;
}

export interface MesaApi {
  listPresets(): Promise<Preset[]>;
  createTournament(input: CreateTournamentInput): Promise<Tournament>;
  getTournament(id: number): Promise<Tournament>;
  listTournaments(): Promise<Tournament[]>;
  deleteTournament(id: number): Promise<void>;
  planTournamentUpdate(id: number, patch: TournamentPatch): Promise<UpdatePlan>;
  updateTournament(id: number, patch: TournamentPatch, reset: ResetLevel): Promise<Tournament>;

  addPlayer(tournamentId: number, name: string): Promise<Player>;
  listPlayers(tournamentId: number): Promise<Player[]>;
  removePlayer(playerId: number): Promise<void>;

  addTeam(tournamentId: number, playerNames: string[], teamName?: string | null): Promise<TeamWithPlayers>;
  addTeamPair(tournamentId: number, a: string, b: string): Promise<TeamWithPlayers>;
  updateTeam(teamId: number, name?: string | null, playerNames?: string[] | null): Promise<TeamWithPlayers>;
  listTeams(tournamentId: number): Promise<TeamWithPlayers[]>;
  removeTeam(teamId: number): Promise<void>;

  startTournament(tournamentId: number): Promise<Match[]>;
  nextRound(tournamentId: number): Promise<Match[]>;
  listMatches(tournamentId: number): Promise<Match[]>;
  registerResult(matchId: number, resultType: string, scoreA?: number, scoreB?: number, winner?: "a" | "b"): Promise<void>;
  revertResult(matchId: number): Promise<void>;
  assignTable(matchId: number, tableNo: number): Promise<void>;
  unassignTable(matchId: number): Promise<void>;
  startMatch(matchId: number): Promise<void>;
  restartTournament(tournamentId: number, shuffleSeed: boolean): Promise<void>;

  exportTournamentCsv(tournamentId: number): Promise<string>;
  exportTournamentJson(tournamentId: number): Promise<string>;
  manualBackup(): Promise<string>;
  listAuditLog(limit?: number): Promise<AuditEntry[]>;

  startRemoteServer(port?: number): Promise<RemoteInfo>;
  stopRemoteServer(): Promise<void>;
  getRemoteInfo(): Promise<RemoteInfo>;
  setAdminPassword(password: string): Promise<void>;
  hasAdminPassword(): Promise<boolean>;

  me(): Promise<{ role: string }>;
  sessionInfo(): Promise<{ ip: string; has_password: boolean }>;
  login(password: string): Promise<{ token: string }>;
  logout(): Promise<void>;
}

/** Lê o config_json e devolve a régua já normalizada. Compatível com torneios antigos. */
export function getTournamentConfig(t: Tournament | null): TournamentConfig {
  const mode = t?.mode ?? "fixed_pairs";
  const closed = mode === "knockout" || mode === "league";

  const fallback: TournamentConfig = {
    team_size: 2,
    target_wins: 10,
    scoring: {
      unit: "team",
      mode: "free",
      target: 120,
      allow_draws: mode === "league",
      win_points: closed ? 3 : 1,
      draw_points: closed ? 1 : 0,
      loss_points: 0,
      victory: "wins",
      target_wins: 10,
    },
  };
  if (!t?.config_json) return fallback;

  try {
    const c = JSON.parse(t.config_json) as Record<string, unknown>;
    const num = (k: string, d: number) => (typeof c[k] === "number" ? (c[k] as number) : d);
    const str = (k: string) => (typeof c[k] === "string" ? (c[k] as string) : "");

    const legacy = str("scoring"); // torneios criados antes da régua nova
    const isSueca = legacy === "sueca";

    const sm = str("score_mode");
    const scoreMode: ScoreMode =
      sm === "race" ? "race" : sm === "split" ? "split" : isSueca ? "split" : "free";

    const vic = str("victory");
    const victory: Victory = vic === "points" ? "points" : vic === "rounds" ? "rounds" : "wins";

    const target_wins = num("target_wins", 10);
    const scoring: ScoringConfig = {
      unit: str("score_unit") === "player" ? "player" : "team",
      mode: scoreMode,
      target: num("score_target", isSueca ? 120 : fallback.scoring.target),
      allow_draws: typeof c.allow_draws === "boolean" ? c.allow_draws : fallback.scoring.allow_draws,
      win_points: num("win_points", isSueca ? 1 : fallback.scoring.win_points),
      draw_points: num("draw_points", isSueca ? 0 : fallback.scoring.draw_points),
      loss_points: num("loss_points", 0),
      victory,
      target_wins,
    };

    if (scoring.mode === "split") scoring.unit = "team";
    if (mode === "knockout") scoring.allow_draws = false;
    if (closed) scoring.victory = "wins";

    return { team_size: num("team_size", 2), target_wins, scoring };
  } catch {
    return fallback;
  }
}