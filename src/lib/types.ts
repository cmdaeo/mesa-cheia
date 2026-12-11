// src/lib/types.ts
// ═══════════════════════════════════════════════════════════════════════════
//  MESA CHEIA - Tipos TypeScript (production-ready)
//  Espelha 100% do backend Rust (Fases 1-6)
// ═══════════════════════════════════════════════════════════════════════════

// ─────────────────────────────────────────────────────────────────────────
//  ENUMS BASE
// ─────────────────────────────────────────────────────────────────────────

/** Formato do torneio (5 modos clássicos) */
export type GameMode = "fixed_pairs" | "random_once" | "rotating" | "knockout" | "league";

/** Unidade da contagem lançada no jogo */
export type ScoreUnit = "team" | "player";

/** Como se decide um jogo */
export type ScoreMode = "free" | "race" | "split";

/** Como se decide o torneio */
export type Victory = "wins" | "points" | "rounds";

/** Nível de reset ao aplicar alterações */
export type ResetLevel = "none" | "matches" | "roster";

/** Estado do torneio */
export type TournamentStatus = "registration" | "running" | "finished" | "aborted";

/** Estado de uma partida */
export type MatchStatus = "draft" | "pending" | "playing" | "finished";

// ─────────────────────────────────────────────────────────────────────────
//  FASE 3: PAIRING & DRAW ORDER AVANÇADOS
// ─────────────────────────────────────────────────────────────────────────

/** Algoritmo de emparelhamento */
export type Pairing = "level" | "random" | "mexicano" | "americano";

/** Ordem de formação das equipas */
export type DrawOrder = "shuffle" | "arrival" | "pots" | "seeded";

// ─────────────────────────────────────────────────────────────────────────
//  FASE 5: TIEBREAKERS
// ─────────────────────────────────────────────────────────────────────────

/** Critérios de desempate (ordenáveis em cadeia) */
export type Tiebreaker =
  | "point_diff"
  | "points_for"
  | "points_against"
  | "wins"
  | "head_to_head"
  | "buchholz";

// ─────────────────────────────────────────────────────────────────────────
//  CONSTANTES
// ─────────────────────────────────────────────────────────────────────────

export const TEAM_SIZE_MIN = 1;
export const TEAM_SIZE_MAX = 11;
export const SCORE_MAX = 999;
export const POINTS_MAX = 99;

// ─────────────────────────────────────────────────────────────────────────
//  CONFIGURAÇÃO DE SCORING
// ─────────────────────────────────────────────────────────────────────────

export interface ScoringConfig {
  unit: ScoreUnit;
  mode: ScoreMode;
  /** Alvo do jogo: primeiro a chegar (race) ou total a dividir (split) */
  target: number;
  allow_draws: boolean;
  win_points: number;
  draw_points: number;
  loss_points: number;
  victory: Victory;
  /** Alvo do torneio conforme `victory` */
  target_wins: number;
}

export type ScoringPatch = Partial<ScoringConfig>;

// ─────────────────────────────────────────────────────────────────────────
//  FASE 3: COMPORTAMENTO & SORTEIO
// ─────────────────────────────────────────────────────────────────────────

export interface BehaviorConfig {
  pairing: Pairing;
  repeat_partners: boolean;
  repeat_opponents: boolean;
  /** 0 = evitar sempre; >0 = esperar N rondas */
  rematch_cooldown: number;
  bye_grants_win: boolean;
  late_registration: boolean;
  revert_any_round: boolean;
  draw_order: DrawOrder;
}

export type BehaviorPatch = Partial<BehaviorConfig>;

// ─────────────────────────────────────────────────────────────────────────
//  PRESETS
// ─────────────────────────────────────────────────────────────────────────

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

// ─────────────────────────────────────────────────────────────────────────
//  TORNEIOS
// ─────────────────────────────────────────────────────────────────────────

export interface Tournament {
  id: number;
  preset_id: string;
  name: string;
  mode: GameMode;
  status: TournamentStatus;
  config_json: string;
  created_at: number;
  finished_at: number | null;
  seed: number;
  /** true se o torneio tem pipeline multi-stage */
  has_pipeline: boolean;
}

export interface TournamentConfig {
  team_size: number;
  target_wins: number;
  scoring: ScoringConfig;
  behavior?: BehaviorConfig;
}

export interface CreateTournamentInput {
  preset_id: string;
  name: string;
  mode?: GameMode;
  target_wins?: number;
  team_size?: number;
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

// ─────────────────────────────────────────────────────────────────────────
//  PLAYERS & TEAMS
// ─────────────────────────────────────────────────────────────────────────

export interface Player {
  id: number;
  tournament_id: number;
  name: string;
  wins: number;
  losses: number;
  draws: number;
  points_for: number;
  points_against: number;
  /** Pote de seeding (1-99, maior = melhor) */
  pot: number;
  /** Pontos de penalização administrativos */
  penalty_points: number;
}

export interface Team {
  id: number;
  tournament_id: number;
  name: string | null;
  player_a_id: number;
  player_b_id: number | null;
  round_formed: number | null;
  wins: number;
  losses: number;
  draws: number;
  points_for: number;
  points_against: number;
  /** Pontos de penalização administrativos */
  penalty_points: number;
}

export interface TeamMember {
  player_id: number;
  name: string;
  slot: number;
}

export interface TeamWithPlayers {
  team: Team;
  members: TeamMember[];
}

// ─────────────────────────────────────────────────────────────────────────
//  MATCHES
// ─────────────────────────────────────────────────────────────────────────

export interface Match {
  id: number;
  tournament_id: number;
  round: number;
  table_no: number;
  bracket_position: number | null;
  team_a_id: number;
  team_b_id: number | null;
  score_a: number | null;
  score_b: number | null;
  /** "manual" | "forfeit" | "bye" | "withdrawal" | "referee" | null */
  result_type: string | null;
  status: MatchStatus;
  started_at: number | null;
  finished_at: number | null;
  assigned_at: number | null;
  /** JSON de sets (ex: "[[11,9],[8,11],[11,7]]" para BO3) */
  sets_json: string | null;
  /** ID do stage (null = torneio simples single-stage) */
  stage_id: number | null;
}

// ─────────────────────────────────────────────────────────────────────────
//  FASE 6: PIPELINE DECLARATIVO (Multi-Stage Tournaments)
// ─────────────────────────────────────────────────────────────────────────

/** Configuração completa de um stage */
export interface StageConfig {
  name: string;
  format: GameMode;
  team_size: number;
  team_formation: TeamFormationRule;
  advancement: AdvancementRule;
  scoring_override?: ScoringConfig | null;
  scheduling: SchedulingPolicy;
  /** 0 = mais prioritário (finais); 100 = grupos */
  match_priority: number;
}

/** Como se formam as equipas num stage */
export type TeamFormationRule =
  | { type: "register_all"; draw_order: DrawOrder }
  | {
    type: "promote_top_n";
    from_stage_index: number;
    count: number;
    tiebreakers: Tiebreaker[];
    draw_order: DrawOrder;
  }
  | {
    type: "winners_plus_fill";
    from_stage_index: number;
    target_team_size: number;
    fill_from: FillPool;
  }
  | {
    type: "consolation_from_losers";
    from_stage_index: number;
    count?: number;
  }
  | { type: "manual" };

/** De onde vêm os jogadores para preencher uma equipa */
export type FillPool =
  | { type: "all_eliminated_from"; stage_index: number }
  | { type: "fresh_registrations" }
  | { type: "top_eliminated_from"; stage_index: number; count: number };

/** Quem avança para o próximo stage */
export type AdvancementRule =
  | { type: "top_n"; count: number; tiebreakers: Tiebreaker[] }
  | { type: "top_n_per_group"; groups: number; per_group: number; tiebreakers: Tiebreaker[] }
  | { type: "winning_team" }
  | { type: "none" };

// ─────────────────────────────────────────────────────────────────────────
//  FASE 6: POLÍTICA DE SCHEDULING (descanso entre jogos)
// ─────────────────────────────────────────────────────────────────────────

export interface SchedulingPolicy {
  conditions: ReadinessCondition[];
  logic: ConditionLogic;
  enabled: boolean;
}

export type ConditionLogic = "all" | "any";

export type ReadinessCondition =
  | { type: "min_tournament_games_elapsed"; count: number }
  | { type: "min_minutes_elapsed"; minutes: number }
  | { type: "min_distinct_opponents_played"; count: number }
  | { type: "all_other_tables_busy_first" }
  | { type: "manual_approval_required" }
  | { type: "exclude_tables"; table_ids: number[] };

export interface ReadinessReport {
  ready: boolean;
  blocking: string[];
  waiting_for: string | null;
}

// ─────────────────────────────────────────────────────────────────────────
//  FASE 6: PRIORIDADES DE ATRIBUIÇÃO DE MESAS
// ─────────────────────────────────────────────────────────────────────────

export interface MatchPriorityRule {
  criteria: PriorityCriterion[];
}

export type PriorityCriterion =
  | { type: "by_stage_importance" }
  | { type: "by_round_descending" }
  | { type: "by_team_activity_descending" }
  | { type: "by_team_idle_time_descending" }
  | { type: "by_manual_override" };

// ─────────────────────────────────────────────────────────────────────────
//  FASE 4: MESAS NOMEADAS & LIVE EVENT
// ─────────────────────────────────────────────────────────────────────────

export interface TableConfig {
  id: number;
  tournament_id: number;
  name: string;
  /** Ex: ["finals_only", "small_only", "final_capable"] */
  tags: string[];
  is_active: boolean;
  display_order: number;
}

export interface CreateTableInput {
  tournament_id: number;
  name: string;
  tags?: string[];
  display_order?: number;
}

export interface UpdateTableInput {
  name?: string;
  tags?: string[];
  is_active?: boolean;
  display_order?: number;
}

// ─────────────────────────────────────────────────────────────────────────
//  FASE 4: TV DASHBOARD (Big Screen)
// ─────────────────────────────────────────────────────────────────────────

export interface TvMatchView {
  match_id: number;
  round: number;
  table_name: string;
  table_id: number;
  team_a_name: string;
  team_b_name: string;
  score_a: number | null;
  score_b: number | null;
  status: string;
  started_at: number | null;
  elapsed_secs: number | null;
  is_final: boolean;
}

export interface TvStandingRow {
  rank: number;
  name: string;
  points: number;
  wins: number;
  draws: number;
  losses: number;
  /** positivo = subiu; negativo = desceu */
  rank_delta: number;
}

export interface TvDashboard {
  tournament_id: number;
  tournament_name: string;
  mode: string;
  status: string;
  generated_at: number;
  active_matches: TvMatchView[];
  up_next: TvMatchView[];
  standings: TvStandingRow[];
  total_tables: number;
  free_tables: number;
}

// ─────────────────────────────────────────────────────────────────────────
//  FASE 5: PENALIDADES & PROMOÇÃO
// ─────────────────────────────────────────────────────────────────────────

export interface ApplyPenaltyInput {
  entity: "team" | "player";
  entity_id: number;
  /** negativo = deduzir; positivo = adicionar */
  points: number;
  reason: string;
}

export interface PromoteToKnockoutInput {
  tournament_id: number;
  top_per_group: number;
  tiebreakers: Tiebreaker[];
}

// ─────────────────────────────────────────────────────────────────────────
//  AUDITORIA & REMOTO
// ─────────────────────────────────────────────────────────────────────────

export interface AuditEntry {
  id: number;
  ts: number;
  actor: string;
  action: string;
  entity: string;
  entity_id: number | null;
  detail: string | null;
}

export interface RemoteInfo {
  running: boolean;
  ip: string | null;
  port: number | null;
  has_password: boolean;
}

// ─────────────────────────────────────────────────────────────────────────
//  MESA API - Contrato completo (Tauri + HTTP)
// ─────────────────────────────────────────────────────────────────────────

// Adiciona isto ao teu src/lib/types.ts (substitui o MesaApi existente)

export interface MesaApi {
  // ── Core ──
  listPresets(): Promise<Preset[]>;
  createTournament(input: CreateTournamentInput): Promise<Tournament>;
  getTournament(id: number): Promise<Tournament>;
  listTournaments(): Promise<Tournament[]>;
  deleteTournament(id: number): Promise<void>;

  // ── Updates & Planning ──
  planTournamentUpdate(id: number, patch: TournamentPatch): Promise<UpdatePlan>;
  updateTournament(id: number, patch: TournamentPatch, reset?: ResetLevel): Promise<Tournament>;

  // ── Players ──
  addPlayer(tournamentId: number, name: string): Promise<Player>;
  listPlayers(tournamentId: number): Promise<Player[]>;
  removePlayer(playerId: number): Promise<void>;
  withdrawPlayer(playerId: number): Promise<void>;

  // ── Teams ──
  addTeam(tournamentId: number, playerNames: string[], teamName?: string | null): Promise<TeamWithPlayers>;
  addTeamPair(tournamentId: number, a: string, b: string): Promise<TeamWithPlayers>;
  updateTeam(teamId: number, name?: string | null, playerNames?: string[] | null): Promise<TeamWithPlayers>;
  listTeams(tournamentId: number): Promise<TeamWithPlayers[]>;
  removeTeam(teamId: number): Promise<void>;
  withdrawTeam(teamId: number): Promise<void>;
  substitutePlayer(teamId: number, oldPlayerId: number, newPlayerName: string): Promise<TeamWithPlayers>;

  // ── Match Lifecycle ──
  listMatches(tournamentId: number): Promise<Match[]>;
  startTournament(tournamentId: number): Promise<Match[]>;
  nextRound(tournamentId: number): Promise<Match[]>;
  registerResult(
    matchId: number,
    resultType: string,
    scoreA?: number,
    scoreB?: number,
    winner?: "a" | "b",
    sets?: [number, number][]
  ): Promise<void>;
  revertResult(matchId: number): Promise<void>;
  assignTable(matchId: number, tableNo: number): Promise<void>;
  unassignTable(matchId: number): Promise<void>;
  startMatch(matchId: number): Promise<void>;
  restartTournament(tournamentId: number, shuffleSeed: boolean): Promise<void>;

  // ── Fase 3: Player Preferences & Pots ──
  setPlayerPot(playerId: number, pot: number): Promise<void>;
  setPlayerPreference(
    playerId: number,
    prefType: "must_play_with" | "must_not_play_with",
    targetId: number
  ): Promise<void>;
  removePlayerPreference(playerId: number, prefType: string, targetId: number): Promise<void>;

  // ── Fase 4: Tables & Live Event ──
  listTables(tournamentId: number): Promise<TableConfig[]>;
  createTable(tournamentId: number, input: CreateTableInput): Promise<TableConfig>;
  updateTable(tableId: number, input: UpdateTableInput): Promise<TableConfig>;
  deleteTable(tableId: number): Promise<void>;
  autoAssignNext(tournamentId: number): Promise<[number, number] | null>;
  generateRefereePin(tableId: number, durationSecs?: number): Promise<string>;
  submitRefereeResult(pin: string, matchId: number, scoreA: number, scoreB: number): Promise<void>;
  getTvDashboard(tournamentId: number): Promise<TvDashboard>;

  // ── Fase 5: Penalties & Promotion ──
  applyPenalty(input: ApplyPenaltyInput): Promise<void>;
  promoteToKnockoutCmd(input: PromoteToKnockoutInput): Promise<number[]>;

  // ── Fase 6: Pipeline Declarativo ──
  setTournamentPipeline(
    tournamentId: number,
    stages: StageConfig[],
    priorityRules: PriorityCriterion[]
  ): Promise<void>;
  getTournamentPipeline(tournamentId: number): Promise<StageConfig[]>;
  advanceStage(tournamentId: number, stageIndex: number): Promise<number[]>;
  checkTeamReadiness(teamId: number, stageId: number): Promise<ReadinessReport>;

  // ── Exports & Utils ──
  exportTournamentCsv(tournamentId: number): Promise<string>;
  exportTournamentJson(tournamentId: number): Promise<string>;
  manualBackup(): Promise<string>;
  listAuditLog(limit?: number): Promise<AuditEntry[]>;

  // ── Remote Server ──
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

// ─────────────────────────────────────────────────────────────────────────
//  UTILITÁRIOS DE PARSING
// ─────────────────────────────────────────────────────────────────────────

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
    const legacy = str("scoring");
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

/** Extrai o BehaviorConfig do config_json (com defaults seguros) */
export function getBehaviorConfig(t: Tournament | null): BehaviorConfig {
  const mode = t?.mode ?? "fixed_pairs";
  const fallback: BehaviorConfig = {
    pairing: "level",
    repeat_partners: false,
    repeat_opponents: false,
    rematch_cooldown: 0,
    bye_grants_win: true,
    late_registration: true,
    revert_any_round: false,
    draw_order: mode === "random_once" ? "shuffle" : "arrival",
  };
  if (!t?.config_json) return fallback;
  try {
    const c = JSON.parse(t.config_json) as Record<string, unknown>;
    const bool = (k: string, d: boolean) => (typeof c[k] === "boolean" ? (c[k] as boolean) : d);
    const pairing = (c.pairing as Pairing) ?? fallback.pairing;
    const draw_order = (c.draw_order as DrawOrder) ?? fallback.draw_order;
    return {
      pairing: ["level", "random", "mexicano", "americano"].includes(pairing) ? pairing : fallback.pairing,
      repeat_partners: bool("repeat_partners", fallback.repeat_partners),
      repeat_opponents: bool("repeat_opponents", fallback.repeat_opponents),
      rematch_cooldown: typeof c.rematch_cooldown === "number" ? c.rematch_cooldown : fallback.rematch_cooldown,
      bye_grants_win: bool("bye_grants_win", fallback.bye_grants_win),
      late_registration: bool("late_registration", fallback.late_registration),
      revert_any_round: bool("revert_any_round", fallback.revert_any_round),
      draw_order: ["shuffle", "arrival", "pots", "seeded"].includes(draw_order) ? draw_order : fallback.draw_order,
    };
  } catch {
    return fallback;
  }
}