// src/lib/api-tauri.ts
// ═══════════════════════════════════════════════════════════════════════════
//  MESA CHEIA - Tauri API bindings (production-ready)
//  Espelha 100% dos comandos do backend Rust (Fases 1-6)
// ═══════════════════════════════════════════════════════════════════════════

import { invoke } from "@tauri-apps/api/core";
import type {
  AuditEntry,
  CreateTournamentInput,
  Match,
  MesaApi,
  Player,
  Preset,
  RemoteInfo,
  ResetLevel,
  TeamWithPlayers,
  Tournament,
  TournamentPatch,
  UpdatePlan,
  TableConfig,
  CreateTableInput,
  UpdateTableInput,
  ReadinessReport,
  TvDashboard,
  ApplyPenaltyInput,
  PromoteToKnockoutInput,
  StageConfig,
  PriorityCriterion,
} from "./types";

export type { AuditEntry, RemoteInfo } from "./types";

// ═══════════════════════════════════════════════════════════════════════════
//  CORE TOURNAMENT OPERATIONS
// ═══════════════════════════════════════════════════════════════════════════

export const tauriApi: MesaApi = {
  // ── Presets & Tournament CRUD ──
  listPresets: () => invoke<Preset[]>("list_presets"),

  createTournament: (input: CreateTournamentInput) =>
    invoke<Tournament>("create_tournament", { input }),

  getTournament: (id: number) =>
    invoke<Tournament>("get_tournament", { id }),

  listTournaments: () =>
    invoke<Tournament[]>("list_tournaments"),

  deleteTournament: (id: number) =>
    invoke<void>("delete_tournament", { id }),

  // ── Updates & Planning ──
  planTournamentUpdate: (id: number, patch: TournamentPatch) =>
    invoke<UpdatePlan>("plan_tournament_update", { id, patch }),

  updateTournament: (id: number, patch: TournamentPatch, reset?: ResetLevel) =>
    invoke<Tournament>("update_tournament", { id, patch, reset: reset ?? null }),

  // ═══════════════════════════════════════════════════════════════════════════
  //  PLAYER OPERATIONS (Fase 1-3)
  // ═══════════════════════════════════════════════════════════════════════════

  addPlayer: (tournamentId: number, name: string) =>
    invoke<Player>("add_player", { tournamentId, name }),

  listPlayers: (tournamentId: number) =>
    invoke<Player[]>("list_players", { tournamentId }),

  removePlayer: (playerId: number) =>
    invoke<void>("remove_player", { playerId }),

  /** Fase 2: Soft withdrawal - mantém histórico */
  withdrawPlayer: (playerId: number) =>
    invoke<void>("withdraw_player", { playerId }),

  /** Fase 3: Define pote de seeding (1-99) */
  setPlayerPot: (playerId: number, pot: number) =>
    invoke<void>("set_player_pot", { playerId, pot }),

  /** Fase 3: "must_play_with" ou "must_not_play_with" */
  setPlayerPreference: (
    playerId: number,
    prefType: "must_play_with" | "must_not_play_with",
    targetId: number
  ) =>
    invoke<void>("set_player_preference", { playerId, prefType, targetId }),

  removePlayerPreference: (playerId: number, prefType: string, targetId: number) =>
    invoke<void>("remove_player_preference", { playerId, prefType, targetId }),

  // ═══════════════════════════════════════════════════════════════════════════
  //  TEAM OPERATIONS (Fase 1-2)
  // ═══════════════════════════════════════════════════════════════════════════

  addTeam: (tournamentId: number, playerNames: string[], teamName?: string | null) =>
    invoke<TeamWithPlayers>("add_team", {
      tournamentId,
      playerNames,
      teamName: teamName ?? null,
    }),

  addTeamPair: (tournamentId: number, a: string, b: string) =>
    invoke<TeamWithPlayers>("add_team_pair", {
      tournamentId,
      playerAName: a,
      playerBName: b,
    }),

  updateTeam: (teamId: number, name?: string | null, playerNames?: string[] | null) =>
    invoke<TeamWithPlayers>("update_team", {
      teamId,
      name: name ?? null,
      playerNames: playerNames ?? null,
    }),

  listTeams: (tournamentId: number) =>
    invoke<TeamWithPlayers[]>("list_teams", { tournamentId }),

  removeTeam: (teamId: number) =>
    invoke<void>("remove_team", { teamId }),

  /** Fase 2: Soft withdrawal - mantém histórico */
  withdrawTeam: (teamId: number) =>
    invoke<void>("withdraw_team", { teamId }),

  /** Fase 2: Substitui jogador mantendo histórico da equipa */
  substitutePlayer: (teamId: number, oldPlayerId: number, newPlayerName: string) =>
    invoke<TeamWithPlayers>("substitute_player", {
      teamId,
      oldPlayerId,
      newPlayerName,
    }),

  // ═══════════════════════════════════════════════════════════════════════════
  //  MATCH LIFECYCLE (Fase 1-2)
  // ═══════════════════════════════════════════════════════════════════════════

  listMatches: (tournamentId: number) =>
    invoke<Match[]>("list_matches", { tournamentId }),

  startTournament: (tournamentId: number) =>
    invoke<Match[]>("start_tournament", { tournamentId }),

  nextRound: (tournamentId: number) =>
    invoke<Match[]>("next_round", { tournamentId }),

  /**
   * Fase 2: Regista resultado com suporte a sets (Best-of-X) e forfeit.
   * @param resultType "manual" | "forfeit" | "referee"
   * @param winner "a" | "b" (obrigatório se resultType === "forfeit")
   * @param sets Array de sets ex: [[11,9],[8,11],[11,7]] para BO3
   */
  registerResult: (
    matchId: number,
    resultType: string,
    scoreA?: number,
    scoreB?: number,
    winner?: "a" | "b",
    sets?: [number, number][]
  ) =>
    invoke<void>("register_result", {
      input: {
        match_id: matchId,
        result_type: resultType,
        score_a: scoreA ?? null,
        score_b: scoreB ?? null,
        winner: winner ?? null,
        sets: sets ?? null,
      },
    }),

  revertResult: (matchId: number) =>
    invoke<void>("revert_result", { matchId }),

  assignTable: (matchId: number, tableNo: number) =>
    invoke<void>("assign_table", { matchId, tableNo }),

  unassignTable: (matchId: number) =>
    invoke<void>("unassign_table", { matchId }),

  startMatch: (matchId: number) =>
    invoke<void>("start_match", { matchId }),

  restartTournament: (tournamentId: number, shuffleSeed: boolean) =>
    invoke<void>("restart_tournament", { tournamentId, shuffleSeed }),

  // ═══════════════════════════════════════════════════════════════════════════
  //  FASE 4: TABLES & LIVE EVENT
  // ═══════════════════════════════════════════════════════════════════════════

  listTables: (tournamentId: number) =>
    invoke<TableConfig[]>("list_tables", { tournamentId }),

  createTable: (tournamentId: number, input: CreateTableInput) =>
    invoke<TableConfig>("create_table", {
      input: { tournament_id: tournamentId, ...input },
    }),

  updateTable: (tableId: number, input: UpdateTableInput) =>
    invoke<TableConfig>("update_table", { tableId, input }),

  deleteTable: (tableId: number) =>
    invoke<void>("delete_table", { tableId }),

  /** Auto-assign com scheduling policies + priority rules */
  autoAssignNext: (tournamentId: number) =>
    invoke<[number, number] | null>("auto_assign_next", { tournamentId }),

  /** Gera PIN de 4 dígitos para árbitro de mesa */
  generateRefereePin: (tableId: number, durationSecs?: number) =>
    invoke<string>("generate_referee_pin", {
      tableId,
      durationSecs: durationSecs ?? 3600,
    }),

  /** Submete resultado via PIN (sem auth admin) */
  submitRefereeResult: (pin: string, matchId: number, scoreA: number, scoreB: number) =>
    invoke<void>("submit_referee_result", {
      input: { pin, match_id: matchId, score_a: scoreA, score_b: scoreB },
    }),

  /** Dashboard para Big Screen (público, sem auth) */
  getTvDashboard: (tournamentId: number) =>
    invoke<TvDashboard>("tv_dashboard", { tournamentId }),

  // ═══════════════════════════════════════════════════════════════════════════
  //  FASE 5: PENALTIES & PROMOTION
  // ═══════════════════════════════════════════════════════════════════════════

  /** Deduz/adiciona pontos administrativos a team ou player */
  applyPenalty: (input: ApplyPenaltyInput) =>
    invoke<void>("apply_penalty", { input }),

  /** Promove top N de grupos para knockout (multi-stage) */
  promoteToKnockoutCmd: (input: PromoteToKnockoutInput) =>
    invoke<number[]>("promote_to_knockout_cmd", { input }),

  // ═══════════════════════════════════════════════════════════════════════════
  //  FASE 6: DECLARATIVE PIPELINE (Multi-Stage Tournaments)
  // ═══════════════════════════════════════════════════════════════════════════

  /** Define pipeline completo de stages + priority rules */
  setTournamentPipeline: (
    tournamentId: number,
    stages: StageConfig[],
    priorityRules: PriorityCriterion[]
  ) =>
    invoke<void>("set_tournament_pipeline", {
      tournamentId,
      stages,
      priorityRules,
    }),

  /** Lê pipeline atual */
  getTournamentPipeline: (tournamentId: number) =>
    invoke<StageConfig[]>("get_tournament_pipeline", { tournamentId }),

  /** Avança para próximo stage (avalia AdvancementRule automaticamente) */
  advanceStage: (tournamentId: number, stageIndex: number) =>
    invoke<number[]>("advance_stage", { tournamentId, stageIndex }),

  /** Verifica se equipa está pronta para jogar (scheduling policy) */
  checkTeamReadiness: (teamId: number, stageId: number) =>
    invoke<ReadinessReport>("check_team_readiness", { teamId, stageId }),

  // ═══════════════════════════════════════════════════════════════════════════
  //  EXPORTS & UTILS
  // ═══════════════════════════════════════════════════════════════════════════

  exportTournamentCsv: (tournamentId: number) =>
    invoke<string>("export_tournament_csv", { tournamentId }),

  exportTournamentJson: (tournamentId: number) =>
    invoke<string>("export_tournament_json", { tournamentId }),

  manualBackup: () =>
    invoke<string>("manual_backup"),

  listAuditLog: (limit?: number) =>
    invoke<AuditEntry[]>("list_audit_log", { limit: limit ?? 200 }),

  // ═══════════════════════════════════════════════════════════════════════════
  //  REMOTE SERVER
  // ═══════════════════════════════════════════════════════════════════════════

  startRemoteServer: (port?: number) =>
    invoke<RemoteInfo>("start_remote_server", { port: port ?? 8080 }),

  stopRemoteServer: () =>
    invoke<void>("stop_remote_server"),

  getRemoteInfo: () =>
    invoke<RemoteInfo>("get_remote_info"),

  setAdminPassword: (password: string) =>
    invoke<void>("set_admin_password", { password }),

  hasAdminPassword: () =>
    invoke<boolean>("has_admin_password"),

  // ═══════════════════════════════════════════════════════════════════════════
  //  AUTH (desktop = always admin; mobile = via HTTP)
  // ═══════════════════════════════════════════════════════════════════════════

  me: async () => ({ role: "admin" }),

  sessionInfo: async () => ({
    ip: "",
    has_password: await invoke<boolean>("has_admin_password"),
  }),

  login: async () => ({ token: "" }),

  logout: async () => {},
};