import { invoke } from "@tauri-apps/api/core";
import type {
  Preset,
  Tournament,
  Player,
  Match,
  TeamWithPlayers,
} from "./types";

export interface RemoteInfo {
  running: boolean;
  ip: string | null;
  port: number | null;
  has_password: boolean;
}

export const tauriApi = {
  listPresets: () => invoke<Preset[]>("list_presets"),
  createTournament: (input: import("./types").CreateTournamentInput) =>
    invoke<Tournament>("create_tournament", { input }),
  getTournament: (id: number) =>
    invoke<Tournament>("get_tournament", { id }),
  listTournaments: () => invoke<Tournament[]>("list_tournaments"),
  deleteTournament: (id: number) =>
    invoke<void>("delete_tournament", { id }),
  addPlayer: (tournament_id: number, name: string) =>
    invoke<Player>("add_player", { tournamentId: tournament_id, name }),
  addTeamPair: (tournament_id: number, a: string, b: string) =>
    invoke<TeamWithPlayers>("add_team_pair", {
      tournamentId: tournament_id,
      playerAName: a,
      playerBName: b,
    }),
  listPlayers: (tournament_id: number) =>
    invoke<Player[]>("list_players", { tournamentId: tournament_id }),
  startTournament: (tournament_id: number) =>
    invoke<Match[]>("start_tournament", { tournamentId: tournament_id }),
  registerResult: (
    match_id: number,
    result_type: string,
    score_a?: number,
    score_b?: number,
    winner?: "a" | "b"
  ) =>
    invoke<void>("register_result", {
      input: { match_id, result_type, score_a, score_b, winner },
    }),
  revertResult: (match_id: number) =>
    invoke<void>("revert_result", { matchId: match_id }),
  nextRound: (tournament_id: number) =>
    invoke<Match[]>("next_round", { tournamentId: tournament_id }),
  listMatches: (tournament_id: number) =>
    invoke<Match[]>("list_matches", { tournamentId: tournament_id }),
  listTeams: (tournament_id: number) =>
    invoke<TeamWithPlayers[]>("list_teams", { tournamentId: tournament_id }),

  assignTable: (match_id: number, table_no: number) =>
    invoke<void>("assign_table", { matchId: match_id, tableNo: table_no }),
  unassignTable: (match_id: number) =>
    invoke<void>("unassign_table", { matchId: match_id }),
  startMatch: (match_id: number) =>
    invoke<void>("start_match", { matchId: match_id }),
    restartTournament: (tournament_id: number, shuffle_seed: boolean) =>
    invoke<void>("restart_tournament", {
      tournamentId: tournament_id,
      shuffleSeed: shuffle_seed,
    }),
  removeTeam: (team_id: number) =>
    invoke<void>("remove_team", { teamId: team_id }),
  removePlayer: (player_id: number) =>
    invoke<void>("remove_player", { playerId: player_id }),

  // Remote control
  startRemoteServer: (port?: number) =>
    invoke<RemoteInfo>("start_remote_server", { port }),
  stopRemoteServer: () => invoke<void>("stop_remote_server"),
  getRemoteInfo: () => invoke<RemoteInfo>("get_remote_info"),
  setAdminPassword: (password: string) =>
    invoke<void>("set_admin_password", { password }),
  hasAdminPassword: () => invoke<boolean>("has_admin_password"),

  // Sessão
  me: async () => ({ role: "admin" }),
  sessionInfo: async () => {
    const has_password = await invoke<boolean>("has_admin_password");
    return { ip: "", has_password };
  },
  login: async (_password: string) => ({ token: "" }),
  logout: async () => {},
};