// src/lib/api-http.ts
// ===========================================================================
//  MESA CHEIA - HTTP API bindings (synced 1:1 with server.rs & commands.rs)
// ===========================================================================

import type {
  ApplyPenaltyInput,
  AuditEntry,
  AutoAssignReport,
  CreateTableInput,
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

export type { AuditEntry, RemoteInfo } from "./types";

// ===========================================================================
//  CORE HTTP HELPERS
// ===========================================================================

const KEY = "mesa_session";
const getToken = () => localStorage.getItem(KEY);
function setToken(t: string | null) {
  if (t) localStorage.setItem(KEY, t);
  else localStorage.removeItem(KEY);
}

async function raw(path: string, opts: RequestInit = {}): Promise<Response> {
  const headers: Record<string, string> = { "Content-Type": "application/json" };
  const t = getToken();
  if (t) headers["X-Session"] = t;
  Object.assign(headers, opts.headers || {});
  const r = await fetch(path, { ...opts, headers, credentials: "same-origin" });
  if (!r.ok) {
    throw new Error((await r.text().catch(() => r.statusText)) || `${r.status}`);
  }
  return r;
}

async function req<T>(path: string, opts: RequestInit = {}): Promise<T> {
  const r = await raw(path, opts);
  if (r.status === 204) return undefined as T;
  return r.json();
}

async function reqVoid(path: string, opts: RequestInit = {}): Promise<void> {
  await raw(path, opts);
}

const post = (body?: unknown): RequestInit => ({
  method: "POST",
  body: JSON.stringify(body ?? {}),
});
const put = (body?: unknown): RequestInit => ({
  method: "PUT",
  body: JSON.stringify(body ?? {}),
});
const del = (body?: unknown): RequestInit =>
  body !== undefined
    ? { method: "DELETE", body: JSON.stringify(body) }
    : { method: "DELETE" };

function normalizeSets(
  sets?: (SetScore | [number, number])[] | null,
): SetScore[] | null {
  if (!sets || sets.length === 0) return null;
  return sets.map((s) => (Array.isArray(s) ? { a: s[0], b: s[1] } : s));
}

const hostOnly = (what: string) => () => {
  throw new Error(`${what} só está disponível no computador principal.`);
};

// ===========================================================================
//  HTTP API IMPLEMENTATION
// ===========================================================================

export const httpApi: MesaApi = {
  // Presets & Tournaments
  listPresets: () => req<Preset[]>("/api/presets"),

  createTournament: hostOnly("Criar torneios") as MesaApi["createTournament"],

  getTournament: (id: number) =>
    req<TournamentView>(`/api/tournaments/${id}`),

  listTournaments: () =>
    req<TournamentView[]>("/api/tournaments"),

  promoteToKnockoutCmd: (input) => req<number[]>("/api/tournaments/promote_knockout", post(input)),

  getTvDashboard: (id) => req<TvDashboard>(`/api/tv/${id}`),

  deleteTournament: (id: number) =>
    reqVoid(`/api/tournaments/${id}/delete`, post()),

  planTournamentUpdate: (id: number, patch: TournamentPatch) =>
    req<UpdatePlan>(`/api/tournaments/${id}/plan`, post({ patch })),

  updateTournament: (
    id: number,
    patch: TournamentPatch,
    reset?: "matches" | "full" | null,
  ) =>
    req<TournamentView>(
      `/api/tournaments/${id}/update`,
      post({ patch, reset: reset ?? null }),
    ),

  startTournament: (id: number) =>
    req<TournamentView>(`/api/tournaments/${id}/start`, post()),

  nextRound: (id: number) =>
    req<TournamentView>(`/api/tournaments/${id}/next_round`, post()),

  restartTournament: (id: number, shuffleSeed?: boolean) =>
    reqVoid(
      `/api/tournaments/${id}/restart`,
      post({ shuffle_seed: shuffleSeed ?? false }),
    ),

  // Multi-Stage Pipeline & Advancement
  setTournamentPipeline: (
    tournamentId: number,
    stages: StageConfig[],
    priorityRules?: PriorityCriterion[] | null,
  ) =>
    reqVoid(
      `/api/tournaments/${tournamentId}/pipeline`,
      post({
        stages,
        priority_rules: priorityRules ?? [],
      }),
    ),

  getTournamentPipeline: (tournamentId: number) =>
    req<PipelineView>(`/api/tournaments/${tournamentId}/pipeline`),

  advanceStage: (tournamentId: number, stageIndex: number) =>
    req<number[]>(
      `/api/tournaments/${tournamentId}/advance_stage`,
      post({ stage_index: stageIndex }),
    ),

  checkTeamReadiness: (teamId: number, stageId: number) =>
    req<ReadinessReport>(
      `/api/teams/${teamId}/readiness`,
      post({ stage_id: stageId }),
    ),

  promoteToKnockout: (input: PromoteToKnockoutInput) =>
    req<number[]>("/api/tournaments/promote_knockout", post(input)),

  // Players & Draw Preferences
  addPlayer: (tournamentId: number, name: string) =>
    req<PlayerView>(`/api/tournaments/${tournamentId}/players`, post({ name })),

  listPlayers: (tournamentId: number) =>
    req<PlayerView[]>(`/api/tournaments/${tournamentId}/players`),

  removePlayer: (playerId: number) =>
    reqVoid(`/api/players/${playerId}/remove`, post()),

  withdrawPlayer: (playerId: number) =>
    reqVoid(`/api/players/${playerId}/withdraw`, post()),

  setPlayerPot: (playerId: number, pot: number) =>
    reqVoid(`/api/players/${playerId}/pot`, post({ pot })),

  listPlayerPreferences: (tournamentId: number) =>
    req<PlayerPrefView[]>(`/api/tournaments/${tournamentId}/preferences`),

  setPlayerPreference: (
    playerId: number,
    prefType: PlayerPrefType,
    targetId: number,
  ) =>
    reqVoid(
      `/api/players/${playerId}/preferences`,
      post({
        pref_type: prefType,
        target_id: targetId,
      }),
    ),

  removePlayerPreference: (
    playerId: number,
    prefType: PlayerPrefType,
    targetId: number,
  ) =>
    reqVoid(
      `/api/players/${playerId}/preferences`,
      del({
        pref_type: prefType,
        target_id: targetId,
      }),
    ),

  // Teams & Penalties
  addTeam: (
    tournamentId: number,
    playerNames: string[],
    teamName?: string | null,
  ) =>
    req<TeamView>(
      `/api/tournaments/${tournamentId}/teams`,
      post({
        player_names: playerNames,
        team_name: teamName ?? null,
      }),
    ),

  addTeamPair: (
    tournamentId: number,
    playerAName: string,
    playerBName: string,
    teamName?: string | null,
  ) =>
    req<TeamView>(
      `/api/tournaments/${tournamentId}/team_pairs`,
      post({
        player_a_name: playerAName,
        player_b_name: playerBName,
        team_name: teamName ?? null,
      }),
    ),

  updateTeam: (
    teamId: number,
    name?: string | null,
    playerNames?: string[] | null,
  ) =>
    req<TeamView>(
      `/api/teams/${teamId}/update`,
      post({
        name: name ?? null,
        player_names: playerNames ?? null,
      }),
    ),

  listTeams: (tournamentId: number) =>
    req<TeamView[]>(`/api/tournaments/${tournamentId}/teams`),

  removeTeam: (teamId: number) =>
    reqVoid(`/api/teams/${teamId}/remove`, post()),

  withdrawTeam: (teamId: number) =>
    reqVoid(`/api/teams/${teamId}/withdraw`, post()),

  substitutePlayer: (
    teamId: number,
    oldPlayerId: number,
    newPlayerName: string,
  ) =>
    req<TeamView>(
      `/api/teams/${teamId}/substitute`,
      post({
        old_player_id: oldPlayerId,
        new_player_name: newPlayerName,
      }),
    ),

  applyPenalty: (input: ApplyPenaltyInput) =>
    reqVoid("/api/penalties", post(input)),

  // Matches
  listMatches: (tournamentId: number) =>
    req<MatchView[]>(`/api/tournaments/${tournamentId}/matches`),

  registerResult: (
    matchIdOrInput: number | RegisterResultInput,
    resultType?: string,
    scoreA?: number | null,
    scoreB?: number | null,
    winner?: string | null,
    sets?: (SetScore | [number, number])[] | null,
  ) => {
    const payload: RegisterResultInput =
      typeof matchIdOrInput === "object"
        ? matchIdOrInput
        : {
            match_id: matchIdOrInput,
            result_type: resultType ?? "manual",
            score_a: scoreA ?? null,
            score_b: scoreB ?? null,
            winner: winner ?? null,
            sets: sets ?? null,
          };
    return reqVoid(
      `/api/matches/${payload.match_id}/result`,
      post({
        result_type: payload.result_type ?? "manual",
        score_a: payload.score_a ?? null,
        score_b: payload.score_b ?? null,
        winner: payload.winner ?? null,
        sets: normalizeSets(payload.sets),
      }),
    );
  },

  revertResult: (matchId: number) =>
    reqVoid(`/api/matches/${matchId}/revert`, post()),

  assignTable: (matchId: number, tableNo: number) =>
    reqVoid(`/api/matches/${matchId}/assign`, post({ table_no: tableNo })),

  unassignTable: (matchId: number) =>
    reqVoid(`/api/matches/${matchId}/unassign`, post()),

  startMatch: (matchId: number) =>
    reqVoid(`/api/matches/${matchId}/start`, post()),

  // Tables, Auto-Assign, Referee PINs & TV Dashboard
  createTable: (
    tidOrInput: number | CreateTableInput,
    input?: Omit<CreateTableInput, "tournament_id">,
  ) => {
    const payload: CreateTableInput =
      typeof tidOrInput === "object"
        ? tidOrInput
        : {
            ...(input as Omit<CreateTableInput, "tournament_id">),
            tournament_id: tidOrInput,
          };
    return req<Table>(
      `/api/tournaments/${payload.tournament_id}/tables`,
      post(payload),
    );
  },

  listTables: (tournamentId: number) =>
    req<Table[]>(`/api/tournaments/${tournamentId}/tables`),

  updateTable: (tableId: number, input: UpdateTableInput) =>
    req<Table>(`/api/tables/${tableId}`, put(input)),

  deleteTable: (tableId: number) =>
    reqVoid(`/api/tables/${tableId}`, del()),

  autoAssignNext: (tournamentId: number) =>
    req<AutoAssignReport>(`/api/tournaments/${tournamentId}/auto_assign`, post()),

  generateRefereePin: (tableId: number, durationSecs?: number) =>
    req<{ pin: string; table_id: number }>(
      `/api/tables/${tableId}/pin`,
      post({ duration_secs: durationSecs ?? 3600 }),
    ).then((r) => r.pin),

  submitRefereeResult: (
    pinOrInput: string | RefereeSubmitInput,
    scoreA?: number,
    scoreB?: number,
    sets?: (SetScore | [number, number])[] | null,
  ) => {
    const payload: RefereeSubmitInput =
      typeof pinOrInput === "object"
        ? pinOrInput
        : {
            pin: pinOrInput,
            score_a: scoreA!,
            score_b: scoreB!,
            sets: sets ?? null,
          };
    return reqVoid(
      "/api/referee/submit",
      post({
        pin: payload.pin,
        score_a: payload.score_a,
        score_b: payload.score_b,
        sets: normalizeSets(payload.sets),
      }),
    );
  },

  tvDashboard: (tournamentId: number) =>
    req<TvDashboard>(`/api/tv/${tournamentId}`),

  // Exports, Backups & Audit Log
  exportTournamentCsv: async (tournamentId: number) =>
    (await raw(`/api/tournaments/${tournamentId}/export.csv`)).text(),

  exportTournamentJson: async (tournamentId: number) =>
    (await raw(`/api/tournaments/${tournamentId}/export.json`)).text(),

  manualBackup: async () =>
    (await req<{ path: string }>("/api/backup", post())).path,

  listAuditLog: (limit?: number) =>
    req<AuditEntry[]>(`/api/audit?limit=${limit ?? 100}`),

  // Remote LAN Server & Admin Auth
  startRemoteServer: hostOnly("Ligar o servidor") as MesaApi["startRemoteServer"],

  stopRemoteServer: async () => {},

  getRemoteInfo: async (): Promise<RemoteInfo> => {
    const i = await req<{ ip: string; has_password: boolean }>("/api/session/info");
    const portStr = typeof window !== "undefined" ? window.location.port : "";
    const port = portStr ? Number(portStr) : null;
    return {
      running: true,
      ip: i.ip,
      port,
      url: typeof window !== "undefined" ? window.location.origin : null,
      has_password: i.has_password,
    };
  },

  setAdminPassword: hostOnly("Alterar a password") as MesaApi["setAdminPassword"],

  hasAdminPassword: async () =>
    (await req<{ has_password: boolean }>("/api/session/info")).has_password,

  // HTTP-only Session Auth
  me: () => req<{ role: string }>("/api/auth/me"),

  sessionInfo: () =>
    req<{ ip: string; has_password: boolean }>("/api/session/info"),

  login: async (password: string) => {
    const r = await req<{ token: string; ok: boolean }>(
      "/api/auth/login",
      post({ password }),
    );
    setToken(r.token);
    return r;
  },

  logout: async () => {
    await reqVoid("/api/auth/logout", post());
    setToken(null);
  },
};