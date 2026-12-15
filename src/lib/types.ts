// src/lib/types.ts
// ===========================================================================
//  MESA CHEIA - Tipos TypeScript (synced 100% with commands.rs & server.rs)
// ===========================================================================

// ---------------------------------------------------------------------------
//  ENUMS BASE
// ---------------------------------------------------------------------------

/** Formato do torneio (5 modos clássicos) */
export type GameMode =
  | "fixed_pairs"
  | "random_once"
  | "rotating"
  | "knockout"
  | "league";

export type TournamentModeStr = GameMode;

/** Unidade da contagem lançada no jogo */
export type ScoreUnit = "team" | "player";

/** Como se decide um jogo */
export type ScoreMode = "free" | "race" | "split";

/** Como se decide o torneio */
export type Victory = "wins" | "points" | "rounds";

/** Nível de reset ao aplicar alterações */
export type ResetLevel = "none" | "matches" | "full";

/** Estado do torneio */
export type TournamentStatus = "registration" | "running" | "finished" | "aborted";

/** Estado de uma partida */
export type MatchStatus = "draft" | "pending" | "playing" | "finished";

/** Estado de um stage no pipeline */
export type StageStatus = "pending" | "running" | "finished";

// ---------------------------------------------------------------------------
//  FASE 3: PAIRING & DRAW ORDER AVANÇADOS
// ---------------------------------------------------------------------------

/** Algoritmo de emparelhamento */
export type Pairing = "level" | "random" | "mexicano" | "americano";

/** Ordem de formação das equipas */
export type DrawOrder = "shuffle" | "arrival" | "pots" | "seeded";

/** Tipo de restrição/preferência entre jogadores */
export type PlayerPrefType = "must_play_with" | "must_not_play_with";

/** Alvo de penalização */
export type PenaltyTargetType = "team" | "player";

// ---------------------------------------------------------------------------
//  FASE 5: TIEBREAKERS
// ---------------------------------------------------------------------------

/** Critérios de desempate (ordenáveis em cadeia) */
export type Tiebreaker =
  | "point_diff"
  | "points_for"
  | "points_against"
  | "wins"
  | "head_to_head"
  | "buchholz";

// ---------------------------------------------------------------------------
//  CONSTANTES
// ---------------------------------------------------------------------------

export const TEAM_SIZE_MIN = 1;
export const TEAM_SIZE_MAX = 11;
export const SCORE_MAX = 999;
export const POINTS_MAX = 99;

// ---------------------------------------------------------------------------
//  CONFIGURAÇÃO DE SCORING
// ---------------------------------------------------------------------------

export interface Scoring {
  unit: ScoreUnit;
  mode: ScoreMode;
  /** Alvo do jogo: primeiro a chegar (race) ou total a dividir (split) */
  target: number;
  /** Vantagem mínima de pontos (1 ou omitido = corrida normal; >= 2 = vantagem de N pontos) */
  min_lead?: number | null;
  /** Teto de morte súbita opcional em jogos com vantagem mínima */
  point_cap?: number | null;
  allow_draws: boolean;
  /** Permite ao administrador encerrar manualmente um empate (Soft Draw) */
  allow_soft_draw?: boolean;
  win_points: number;
  draw_points: number;
  loss_points: number;
  victory: Victory;
  /** Alvo do torneio conforme `victory` */
  target_wins: number;
}

export type ScoringConfig = Scoring;
export type ScoringPatch = Partial<Scoring>;

// ---------------------------------------------------------------------------
//  FASE 3: COMPORTAMENTO & SORTEIO
// ---------------------------------------------------------------------------

export interface BehaviorView {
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

export type BehaviorConfig = BehaviorView;
export type BehaviorPatch = Partial<BehaviorView>;

// ---------------------------------------------------------------------------
//  PRESETS
// ---------------------------------------------------------------------------

export interface Preset {
  id: string;
  name: string;
  icon: string;
  mode: GameMode;
  registration: "teams" | "individual";
  team_size: number;
  scoring: Scoring;
  description: string;
}

// ---------------------------------------------------------------------------
//  TORNEIOS (TournamentView / CreateTournamentInput / TournamentPatch / UpdatePlan)
// ---------------------------------------------------------------------------

export interface TournamentView {
  id: number;
  preset_id: string;
  name: string;
  mode: GameMode;
  status: TournamentStatus;
  team_size: number;
  tables_count: number;
  turns: number;
  scoring: Scoring;
  behavior: BehaviorView;
  tiebreakers: Tiebreaker[];
  current_round: number;
  total_rounds: number;
  created_at: number;
  finished_at: number | null;
  seed: number;
}

export type Tournament = TournamentView;

export interface TournamentConfig {
  team_size: number;
  target_wins: number;
  scoring: Scoring;
  behavior: BehaviorView;
}

export interface CreateTournamentInput {
  preset_id: string;
  name: string;
  mode?: GameMode;
  team_size?: number;
  tables_count?: number;
  turns?: number;
  scoring?: ScoringPatch;
  behavior?: BehaviorPatch;
  tiebreakers?: Tiebreaker[];
  seed?: number;
}

export interface TournamentPatch {
  name?: string;
  mode?: GameMode;
  team_size?: number;
  tables_count?: number;
  turns?: number;
  scoring?: ScoringPatch;
  behavior?: BehaviorPatch;
  tiebreakers?: Tiebreaker[];
}

export interface UpdatePlan {
  will_reset: boolean;
  reset_scope: ResetLevel;
  reason: string;
  changed_fields: string[];
}

// ---------------------------------------------------------------------------
//  PLAYERS & TEAMS (PlayerView / PlayerPrefView / TeamView / TeamMemberView)
// ---------------------------------------------------------------------------

export interface PlayerView {
  id: number;
  tournament_id: number;
  name: string;
  wins: number;
  losses: number;
  draws: number;
  points_for: number;
  points_against: number;
  points: number;
  /** Pote de seeding (1-99, maior = melhor) */
  pot: number;
  /** Pontos de penalização administrativos */
  penalty_points: number;
  withdrawn: boolean;
}

export type Player = PlayerView;

export interface PlayerPrefView {
  player_id: number;
  pref_type: PlayerPrefType;
  target_id: number;
}

export type PlayerPreference = PlayerPrefView;

export interface TeamMemberView {
  player_id: number;
  name: string;
  slot: number;
  withdrawn: boolean;
}

export type TeamMember = TeamMemberView;

export interface TeamView {
  id: number;
  tournament_id: number;
  name: string | null;
  display_name: string;
  player_a_id: number;
  player_b_id: number | null;
  members: TeamMemberView[];
  round_formed: number | null;
  wins: number;
  losses: number;
  draws: number;
  points_for: number;
  points_against: number;
  points: number;
  penalty_points: number;
  withdrawn: boolean;
}

export type Team = TeamView;

// ---------------------------------------------------------------------------
//  MATCHES (SetScore / MatchView / RegisterResultInput)
// ---------------------------------------------------------------------------

export interface SetScore {
  a: number;
  b: number;
}

export interface MatchView {
  id: number;
  tournament_id: number;
  round: number;
  table_no: number;
  table_id: number | null;
  table_name: string | null;
  bracket_position: number | null;
  team_a_id: number;
  team_b_id: number | null;
  team_a_name: string;
  team_b_name: string;
  score_a: number | null;
  score_b: number | null;
  /** "manual" | "wo_a" | "wo_b" | "forfeit_a" | "forfeit_b" | "bye" | null */
  result_type: string | null;
  status: MatchStatus;
  started_at: number | null;
  finished_at: number | null;
  assigned_at: number | null;
  sets: SetScore[];
  stage: string;
  stage_id: number | null;
}

export type Match = MatchView;

export interface RegisterResultInput {
  match_id: number;
  result_type?: "manual" | "soft_draw" | "wo_a" | "wo_b" | "forfeit_a" | "forfeit_b" | (string & {});
  winner?: string | null;
  score_a?: number | null;
  score_b?: number | null;
  sets?: (SetScore | [number, number])[] | null;
}

// ---------------------------------------------------------------------------
//  FASE 6: PIPELINE DECLARATIVO (Multi-Stage Tournaments)
// ---------------------------------------------------------------------------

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

export type ConditionLogic = "all" | "any";

export type ReadinessCondition =
  | { type: "min_tournament_games_elapsed"; count: number }
  | { type: "min_minutes_elapsed"; minutes: number }
  | { type: "min_distinct_opponents_played"; count: number }
  | { type: "all_other_tables_busy_first" }
  | { type: "manual_approval_required" }
  | { type: "exclude_tables"; table_ids: number[] };

export interface SchedulingPolicy {
  conditions: ReadinessCondition[];
  logic: ConditionLogic;
  enabled: boolean;
}

export interface ReadinessReport {
  ready: boolean;
  blocking: string[];
  waiting_for: string | null;
}

export type PriorityCriterion =
  | { type: "by_stage_importance" }
  | { type: "by_round_descending" }
  | { type: "by_team_activity_descending" }
  | { type: "by_team_idle_time_descending" }
  | { type: "by_manual_override" };

export interface StageConfig {
  name: string;
  format: GameMode;
  team_size: number;
  team_formation: TeamFormationRule;
  advancement: AdvancementRule;
  scoring_override?: Scoring | null;
  scheduling: SchedulingPolicy;
  /** 0 = mais prioritário (finais); 100 = grupos */
  match_priority: number;
}

export interface StageView extends StageConfig {
  id: number;
  tournament_id: number;
  stage_index: number;
  status: StageStatus;
}

export interface PipelineView {
  tournament_id: number;
  stages: StageView[];
  priority_rules: PriorityCriterion[];
}

// ---------------------------------------------------------------------------
//  FASE 4: MESAS NOMEADAS, AUTO-ASSIGN, ÁRBITRO & TV DASHBOARD
// ---------------------------------------------------------------------------

export interface Table {
  id: number;
  tournament_id: number;
  name: string;
  /** Ex: ["finals_only", "small_only", "final_capable"] */
  tags: string[];
  is_active: boolean;
  display_order: number;
}

export type TableConfig = Table;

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

export interface RefereeSubmitInput {
  pin: string;
  score_a: number;
  score_b: number;
  sets?: (SetScore | [number, number])[] | null;
}

export interface AutoAssignItem {
  match_id: number;
  table_id: number;
  table_name: string;
}

export interface AutoAssignSkipped {
  match_id: number;
  reason: string;
}

export interface AutoAssignReport {
  assigned: AutoAssignItem[];
  skipped: AutoAssignSkipped[];
}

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

// ---------------------------------------------------------------------------
//  FASE 5: PENALIDADES & PROMOÇÃO
// ---------------------------------------------------------------------------

export interface ApplyPenaltyInput {
  tournament_id: number;
  target_type: PenaltyTargetType;
  target_id: number;
  /** negativo = deduzir; positivo = adicionar */
  points: number;
  reason?: string | null;
}

export interface PromoteToKnockoutInput {
  tournament_id: number;
  top_per_group: number;
  tiebreakers?: Tiebreaker[];
}

// ---------------------------------------------------------------------------
//  AUDITORIA & REMOTO
// ---------------------------------------------------------------------------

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
  port: number | null;
  ip: string;
  url: string | null;
  has_password: boolean;
}

// ---------------------------------------------------------------------------
//  MESA API - Contrato unificado (Tauri IPC + HTTP LAN)
// ---------------------------------------------------------------------------

export interface MesaApi {
  // Core
  listPresets(): Promise<Preset[]>;
  createTournament(input: CreateTournamentInput): Promise<TournamentView>;
  getTournament(id: number): Promise<TournamentView>;
  listTournaments(): Promise<TournamentView[]>;
  deleteTournament(id: number): Promise<void>;

  // Updates & Planning
  planTournamentUpdate(id: number, patch: TournamentPatch): Promise<UpdatePlan>;
  updateTournament(
    id: number,
    patch: TournamentPatch,
    reset?: "matches" | "full" | null,
  ): Promise<TournamentView>;

  // Players & Preferences
  addPlayer(tournamentId: number, name: string): Promise<PlayerView>;
  listPlayers(tournamentId: number): Promise<PlayerView[]>;
  removePlayer(playerId: number): Promise<void>;
  withdrawPlayer(playerId: number): Promise<void>;
  setPlayerPot(playerId: number, pot: number): Promise<void>;
  listPlayerPreferences(tournamentId: number): Promise<PlayerPrefView[]>;
  setPlayerPreference(
    playerId: number,
    prefType: PlayerPrefType,
    targetId: number,
  ): Promise<void>;
  removePlayerPreference(
    playerId: number,
    prefType: PlayerPrefType | string,
    targetId: number,
  ): Promise<void>;

  // Teams & Penalties
  addTeam(
    tournamentId: number,
    playerNames: string[],
    teamName?: string | null,
  ): Promise<TeamView>;
  addTeamPair(
    tournamentId: number,
    playerAName: string,
    playerBName: string,
    teamName?: string | null,
  ): Promise<TeamView>;
  updateTeam(
    teamId: number,
    name?: string | null,
    playerNames?: string[] | null,
  ): Promise<TeamView>;
  listTeams(tournamentId: number): Promise<TeamView[]>;
  removeTeam(teamId: number): Promise<void>;
  withdrawTeam(teamId: number): Promise<void>;
  substitutePlayer(
    teamId: number,
    oldPlayerId: number,
    newPlayerName: string,
  ): Promise<TeamView>;
  applyPenalty(input: ApplyPenaltyInput): Promise<void>;

  // Match Lifecycle
  listMatches(tournamentId: number): Promise<MatchView[]>;
  startTournament(id: number): Promise<TournamentView>;
  nextRound(id: number): Promise<TournamentView>;
  restartTournament(id: number, shuffleSeed?: boolean): Promise<void>;
  registerResult(
    matchIdOrInput: number | RegisterResultInput,
    resultType?: string,
    scoreA?: number | null,
    scoreB?: number | null,
    winner?: string | null,
    sets?: SetScore[] | [number, number][] | null,
  ): Promise<void>;
  revertResult(matchId: number): Promise<void>;
  assignTable(matchId: number, tableNo: number): Promise<void>;
  unassignTable(matchId: number): Promise<void>;
  startMatch(matchId: number): Promise<void>;

  // Tables, Auto-Assign, Referee PINs & TV Dashboard
  listTables(tournamentId: number): Promise<Table[]>;
  createTable(
    tidOrInput: number | CreateTableInput,
    input?: CreateTableInput,
  ): Promise<Table>;
  updateTable(tableId: number, input: UpdateTableInput): Promise<Table>;
  deleteTable(tableId: number): Promise<void>;
  autoAssignNext(tournamentId: number): Promise<AutoAssignReport>;
  generateRefereePin(tableId: number, durationSecs?: number): Promise<string>;
  submitRefereeResult(
    pinOrInput: string | RefereeSubmitInput,
    scoreA?: number,
    scoreB?: number,
    sets?: SetScore[] | [number, number][] | null,
  ): Promise<void>;
  tvDashboard(tournamentId: number): Promise<TvDashboard>;
  getTvDashboard(tournamentId: number): Promise<TvDashboard>;

  // Promotion & Multi-Stage Pipeline
  promoteToKnockout(input: PromoteToKnockoutInput): Promise<number[]>;
  promoteToKnockoutCmd(input: PromoteToKnockoutInput): Promise<number[]>;
  setTournamentPipeline(
    tournamentId: number,
    stages: StageConfig[],
    priorityRules?: PriorityCriterion[] | null,
  ): Promise<void>;
  getTournamentPipeline(tournamentId: number): Promise<PipelineView>;
  advanceStage(tournamentId: number, stageIndex: number): Promise<number[]>;
  checkTeamReadiness(teamId: number, stageId: number): Promise<ReadinessReport>;

  // Exports, Backups & Audit Log
  exportTournamentCsv(tournamentId: number): Promise<string>;
  exportTournamentJson(tournamentId: number): Promise<string>;
  manualBackup(): Promise<string>;
  listAuditLog(limit?: number): Promise<AuditEntry[]>;

  // Remote LAN Server & Admin Auth
  startRemoteServer(port?: number): Promise<RemoteInfo>;
  stopRemoteServer(): Promise<void>;
  getRemoteInfo(): Promise<RemoteInfo>;
  setAdminPassword(password: string): Promise<void>;
  hasAdminPassword(): Promise<boolean>;
  me(): Promise<{ role: string }>;
  sessionInfo(): Promise<{ ip: string; has_password: boolean }>;
  login(password: string): Promise<{ token: string; ok?: boolean }>;
  logout(): Promise<void>;
}

// ---------------------------------------------------------------------------
//  UTILITÁRIOS DE NORMALIZAÇÃO
// ---------------------------------------------------------------------------

/** Devolve o BehaviorView normalizado a partir de TournamentView (ou parcial em preview) */
export function getBehaviorConfig(t: Partial<TournamentView> | null): BehaviorView {
  const mode = t?.mode ?? "fixed_pairs";
  const fallback: BehaviorView = {
    pairing: "level",
    repeat_partners: false,
    repeat_opponents: false,
    rematch_cooldown: 0,
    bye_grants_win: true,
    late_registration: true,
    revert_any_round: false,
    draw_order: mode === "random_once" ? "shuffle" : "arrival",
  };
  if (!t?.behavior) return fallback;
  return {
    pairing: t.behavior.pairing ?? fallback.pairing,
    repeat_partners: t.behavior.repeat_partners ?? fallback.repeat_partners,
    repeat_opponents: t.behavior.repeat_opponents ?? fallback.repeat_opponents,
    rematch_cooldown: t.behavior.rematch_cooldown ?? fallback.rematch_cooldown,
    bye_grants_win: t.behavior.bye_grants_win ?? fallback.bye_grants_win,
    late_registration: t.behavior.late_registration ?? fallback.late_registration,
    revert_any_round: t.behavior.revert_any_round ?? fallback.revert_any_round,
    draw_order: t.behavior.draw_order ?? fallback.draw_order,
  };
}

/** Devolve a configuração de torneio normalizada a partir de TournamentView (ou parcial em preview) */
export function getTournamentConfig(t: Partial<TournamentView> | null): TournamentConfig {
  const mode = t?.mode ?? "fixed_pairs";
  const closed = mode === "knockout" || mode === "league";
  const behavior = getBehaviorConfig(t);
  const fallbackScoring: Scoring = {
    unit: "team",
    mode: "free",
    target: 120,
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
  const scoring: Scoring = t?.scoring
    ? { ...fallbackScoring, ...t.scoring }
    : fallbackScoring;

  return {
    team_size: t?.team_size ?? 2,
    target_wins: scoring.target_wins ?? 10,
    scoring,
    behavior,
  };
}

/** Extrai pares [scoreA, scoreB] a partir de MatchView.sets */
export function parseMatchSets(m: Pick<MatchView, "sets">): [number, number][] {
  if (!Array.isArray(m.sets)) return [];
  return m.sets
    .filter(
      (s): s is SetScore =>
        typeof s === "object" &&
        s !== null &&
        typeof s.a === "number" &&
        typeof s.b === "number",
    )
    .map((s) => [s.a, s.b]);
}