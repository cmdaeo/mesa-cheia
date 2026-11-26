import { invoke } from "@tauri-apps/api/core";
import type {
  AuditEntry, CreateTournamentInput, Match, MesaApi, Player, Preset, RemoteInfo,
  ResetLevel, TeamWithPlayers, Tournament, TournamentPatch, UpdatePlan,
} from "./types";

export type { AuditEntry, RemoteInfo } from "./types";

export const tauriApi: MesaApi = {
  listPresets: () => invoke<Preset[]>("list_presets"),
  createTournament: (input: CreateTournamentInput) => invoke<Tournament>("create_tournament", { input }),
  getTournament: (id) => invoke<Tournament>("get_tournament", { id }),
  listTournaments: () => invoke<Tournament[]>("list_tournaments"),
  deleteTournament: (id) => invoke<void>("delete_tournament", { id }),
  planTournamentUpdate: (id, patch: TournamentPatch) => invoke<UpdatePlan>("plan_tournament_update", { id, patch }),
  updateTournament: (id, patch: TournamentPatch, reset: ResetLevel) =>
    invoke<Tournament>("update_tournament", { id, patch, reset }),

  addPlayer: (tournamentId, name) => invoke<Player>("add_player", { tournamentId, name }),
  listPlayers: (tournamentId) => invoke<Player[]>("list_players", { tournamentId }),
  removePlayer: (playerId) => invoke<void>("remove_player", { playerId }),

  addTeam: (tournamentId, playerNames, teamName) =>
    invoke<TeamWithPlayers>("add_team", { tournamentId, playerNames, teamName: teamName ?? null }),
  addTeamPair: (tournamentId, a, b) =>
    invoke<TeamWithPlayers>("add_team_pair", { tournamentId, playerAName: a, playerBName: b }),
  updateTeam: (teamId, name, playerNames) =>
    invoke<TeamWithPlayers>("update_team", { teamId, name: name ?? null, playerNames: playerNames ?? null }),
  listTeams: (tournamentId) => invoke<TeamWithPlayers[]>("list_teams", { tournamentId }),
  removeTeam: (teamId) => invoke<void>("remove_team", { teamId }),

  startTournament: (tournamentId) => invoke<Match[]>("start_tournament", { tournamentId }),
  nextRound: (tournamentId) => invoke<Match[]>("next_round", { tournamentId }),
  listMatches: (tournamentId) => invoke<Match[]>("list_matches", { tournamentId }),
  registerResult: (matchId, resultType, scoreA, scoreB, winner) =>
    invoke<void>("register_result", { input: { match_id: matchId, result_type: resultType, score_a: scoreA, score_b: scoreB, winner } }),
  revertResult: (matchId) => invoke<void>("revert_result", { matchId }),
  assignTable: (matchId, tableNo) => invoke<void>("assign_table", { matchId, tableNo }),
  unassignTable: (matchId) => invoke<void>("unassign_table", { matchId }),
  startMatch: (matchId) => invoke<void>("start_match", { matchId }),
  restartTournament: (tournamentId, shuffleSeed) => invoke<void>("restart_tournament", { tournamentId, shuffleSeed }),

  exportTournamentCsv: (tournamentId) => invoke<string>("export_tournament_csv", { tournamentId }),
  exportTournamentJson: (tournamentId) => invoke<string>("export_tournament_json", { tournamentId }),
  manualBackup: () => invoke<string>("manual_backup"),
  listAuditLog: (limit) => invoke<AuditEntry[]>("list_audit_log", { limit }),

  startRemoteServer: (port) => invoke<RemoteInfo>("start_remote_server", { port }),
  stopRemoteServer: () => invoke<void>("stop_remote_server"),
  getRemoteInfo: () => invoke<RemoteInfo>("get_remote_info"),
  setAdminPassword: (password) => invoke<void>("set_admin_password", { password }),
  hasAdminPassword: () => invoke<boolean>("has_admin_password"),

  me: async () => ({ role: "admin" }),
  sessionInfo: async () => ({ ip: "", has_password: await invoke<boolean>("has_admin_password") }),
  login: async () => ({ token: "" }),
  logout: async () => {},
};