// src/lib/api-tauri.ts
// ===========================================================================
//  MESA CHEIA - Tauri IPC API bindings (synced 1:1 with commands.rs)
// ===========================================================================

import { invoke } from "@tauri-apps/api/core";
import type {
  ApplyPenaltyInput,
  AuditEntry,
  AutoAssignReport,
  CreateTableInput,
  CreateTournamentInput,
  MatchView,
  MesaApi,
  PipelineView,
  PlayerPrefType,
  PlayerPrefView,
  PlayerView,
  Preset,
  PriorityCriterion,
  PromoteToKnockoutInput,
  ReadinessReport,
  RefereeSubmitInput,
  RegisterResultInput,
  RemoteInfo,
  SetScore,
  StageConfig,
  Table,
  TeamView,
  TournamentPatch,
  TournamentView,
  TvDashboard,
  UpdatePlan,
  UpdateTableInput,
} from "./types";

function normalizeSets(
  sets?: SetScore[] | [number, number][] | null,
): SetScore[] | null {
  if (!sets || sets.length === 0) return null;
  return sets.map((s) => (Array.isArray(s) ? { a: s[0], b: s[1] } : s));
}

export const tauriApi: MesaApi = {
  // Presets & Tournaments
  listPresets: () => invoke<Preset[]>("list_presets"),

  createTournament: (input: CreateTournamentInput) =>
    invoke<TournamentView>("create_tournament", { input }),

  getTournament: (id: number) =>
    invoke<TournamentView>("get_tournament", { id }),

  listTournaments: () => invoke<TournamentView[]>("list_tournaments"),

  deleteTournament: (id: number) =>
    invoke<void>("delete_tournament", { id }),

  planTournamentUpdate: (id: number, patch: TournamentPatch) =>
    invoke<UpdatePlan>("plan_tournament_update", { id, patch }),

  updateTournament: (
    id: number,
    patch: TournamentPatch,
    reset?: "matches" | "full" | null,
  ) =>
    invoke<TournamentView>("update_tournament", {
      id,
      patch,
      reset: reset ?? null,
    }),

  startTournament: (id: number) =>
    invoke<TournamentView>("start_tournament", { id }),

  nextRound: (id: number) =>
    invoke<TournamentView>("next_round", { id }),

  restartTournament: (id: number, shuffleSeed?: boolean) =>
    invoke<void>("restart_tournament", {
      id,
      shuffleSeed: shuffleSeed ?? false,
    }),

  // Multi-Stage Pipeline & Advancement
  setTournamentPipeline: (
    tournamentId: number,
    stages: StageConfig[],
    priorityRules?: PriorityCriterion[] | null,
  ) =>
    invoke<void>("set_tournament_pipeline", {
      tournamentId,
      stages,
      priorityRules: priorityRules ?? null,
    }),

  getTournamentPipeline: (tournamentId: number) =>
    invoke<PipelineView>("get_tournament_pipeline", { tournamentId }),

  advanceStage: (tournamentId: number, stageIndex: number) =>
    invoke<number[]>("advance_stage", { tournamentId, stageIndex }),

  checkTeamReadiness: (teamId: number, stageId: number) =>
    invoke<ReadinessReport>("check_team_readiness", { teamId, stageId }),

  promoteToKnockout: (input: PromoteToKnockoutInput) =>
    invoke<number[]>("promote_to_knockout_cmd", { input }),

  promoteToKnockoutCmd: (input: PromoteToKnockoutInput) =>
    invoke<number[]>("promote_to_knockout_cmd", { input }),

  // Players & Draw Preferences
  addPlayer: (tournamentId: number, name: string) =>
    invoke<PlayerView>("add_player", { tournamentId, name }),

  listPlayers: (tournamentId: number) =>
    invoke<PlayerView[]>("list_players", { tournamentId }),

  removePlayer: (playerId: number) =>
    invoke<void>("remove_player", { playerId }),

  withdrawPlayer: (playerId: number) =>
    invoke<void>("withdraw_player", { playerId }),

  setPlayerPot: (playerId: number, pot: number) =>
    invoke<void>("set_player_pot", { playerId, pot }),

  listPlayerPreferences: (tournamentId: number) =>
    invoke<PlayerPrefView[]>("list_player_preferences", { tournamentId }),

  setPlayerPreference: (
    playerId: number,
    prefType: PlayerPrefType,
    targetId: number,
  ) =>
    invoke<void>("set_player_preference", { playerId, prefType, targetId }),

  removePlayerPreference: (
    playerId: number,
    prefType: PlayerPrefType | string,
    targetId: number,
  ) =>
    invoke<void>("remove_player_preference", { playerId, prefType, targetId }),

  // Teams & Penalties
  addTeam: (
    tournamentId: number,
    playerNames: string[],
    teamName?: string | null,
  ) =>
    invoke<TeamView>("add_team", {
      tournamentId,
      playerNames,
      teamName: teamName ?? null,
    }),

  addTeamPair: (
    tournamentId: number,
    playerAName: string,
    playerBName: string,
    teamName?: string | null,
  ) =>
    invoke<TeamView>("add_team_pair", {
      tournamentId,
      playerAName,
      playerBName,
      teamName: teamName ?? null,
    }),

  updateTeam: (
    teamId: number,
    name?: string | null,
    playerNames?: string[] | null,
  ) =>
    invoke<TeamView>("update_team", {
      teamId,
      name: name ?? null,
      playerNames: playerNames ?? null,
    }),

  listTeams: (tournamentId: number) =>
    invoke<TeamView[]>("list_teams", { tournamentId }),

  removeTeam: (teamId: number) =>
    invoke<void>("remove_team", { teamId }),

  withdrawTeam: (teamId: number) =>
    invoke<void>("withdraw_team", { teamId }),

  substitutePlayer: (
    teamId: number,
    oldPlayerId: number,
    newPlayerName: string,
  ) =>
    invoke<TeamView>("substitute_player", {
      teamId,
      oldPlayerId,
      newPlayerName,
    }),

  applyPenalty: (input: ApplyPenaltyInput) =>
    invoke<void>("apply_penalty", { input }),

  // Matches
  listMatches: (tournamentId: number) =>
    invoke<MatchView[]>("list_matches", { tournamentId }),

  registerResult: (
    matchIdOrInput: number | RegisterResultInput,
    resultType?: string,
    scoreA?: number | null,
    scoreB?: number | null,
    winner?: string | null,
    sets?: SetScore[] | [number, number][] | null,
  ) => {
    const input: RegisterResultInput =
      typeof matchIdOrInput === "object"
        ? { ...matchIdOrInput, sets: normalizeSets(matchIdOrInput.sets) }
        : {
            match_id: matchIdOrInput,
            result_type: resultType ?? "manual",
            score_a: scoreA ?? null,
            score_b: scoreB ?? null,
            winner: winner ?? null,
            sets: normalizeSets(sets),
          };
    return invoke<void>("register_result", { input });
  },

  revertResult: (matchId: number) =>
    invoke<void>("revert_result", { matchId }),

  assignTable: (matchId: number, tableNo: number) =>
    invoke<void>("assign_table", { matchId, tableNo }),

  unassignTable: (matchId: number) =>
    invoke<void>("unassign_table", { matchId }),

  startMatch: (matchId: number) =>
    invoke<void>("start_match", { matchId }),

  // Tables, Auto-Assign, Referee PINs & TV Dashboard
  createTable: (
    tidOrInput: number | CreateTableInput,
    input?: CreateTableInput,
  ) => {
    const payload: CreateTableInput =
      typeof tidOrInput === "object"
        ? tidOrInput
        : { ...(input as CreateTableInput), tournament_id: tidOrInput };
    return invoke<Table>("create_table", { input: payload });
  },

  listTables: (tournamentId: number) =>
    invoke<Table[]>("list_tables", { tournamentId }),

  updateTable: (tableId: number, input: UpdateTableInput) =>
    invoke<Table>("update_table", { tableId, input }),

  deleteTable: (tableId: number) =>
    invoke<void>("delete_table", { tableId }),

  autoAssignNext: (tournamentId: number) =>
    invoke<AutoAssignReport>("auto_assign_next", { tournamentId }),

  generateRefereePin: (tableId: number, durationSecs?: number) =>
    invoke<string>("generate_referee_pin", {
      tableId,
      durationSecs: durationSecs ?? 3600,
    }),

  submitRefereeResult: (
    pinOrInput: string | RefereeSubmitInput,
    scoreA?: number,
    scoreB?: number,
    sets?: SetScore[] | [number, number][] | null,
  ) => {
    const input: RefereeSubmitInput =
      typeof pinOrInput === "object"
        ? { ...pinOrInput, sets: normalizeSets(pinOrInput.sets) }
        : {
            pin: pinOrInput,
            score_a: scoreA!,
            score_b: scoreB!,
            sets: normalizeSets(sets),
          };
    return invoke<void>("submit_referee_result", { input });
  },

  tvDashboard: (tournamentId: number) =>
    invoke<TvDashboard>("tv_dashboard", { tournamentId }),

  getTvDashboard: (tournamentId: number) =>
    invoke<TvDashboard>("tv_dashboard", { tournamentId }),

  // Exports, Backups & Audit Log
  exportTournamentCsv: (tournamentId: number) =>
    invoke<string>("export_tournament_csv", { tournamentId }),

  exportTournamentJson: (tournamentId: number) =>
    invoke<string>("export_tournament_json", { tournamentId }),

  manualBackup: () => invoke<string>("manual_backup"),

  listAuditLog: (limit?: number) =>
    invoke<AuditEntry[]>("list_audit_log", { limit: limit ?? null }),

  // Remote LAN Server & Admin Auth
  startRemoteServer: (port?: number) =>
    invoke<RemoteInfo>("start_remote_server", { port: port ?? null }),

  stopRemoteServer: () => invoke<void>("stop_remote_server"),

  getRemoteInfo: () => invoke<RemoteInfo>("get_remote_info"),

  setAdminPassword: (password: string) =>
    invoke<void>("set_admin_password", { password }),

  hasAdminPassword: () => invoke<boolean>("has_admin_password"),

  me: async () => ({ role: "admin" }),

  sessionInfo: async () => ({
    ip: "127.0.0.1",
    has_password: await invoke<boolean>("has_admin_password"),
  }),

  login: async () => ({ token: "desktop" }),

  logout: async () => {},
};