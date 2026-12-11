// src/lib/api-http.ts
// ═══════════════════════════════════════════════════════════════════════════
//  MESA CHEIA — HTTP API bindings (production-ready)
//  Espelha 100% dos comandos do backend Rust (Fases 1-6)
// ═══════════════════════════════════════════════════════════════════════════

import type {
  AuditEntry,
  ApplyPenaltyInput,
  CreateTournamentInput,
  CreateTableInput,
  Match,
  MesaApi,
  Player,
  Preset,
  PriorityCriterion,
  PromoteToKnockoutInput,
  ReadinessReport,
  RemoteInfo,
  ResetLevel,
  StageConfig,
  TableConfig,
  TeamWithPlayers,
  Tournament,
  TournamentPatch,
  TvDashboard,
  UpdatePlan,
  UpdateTableInput,
} from "./types";

export type { AuditEntry, RemoteInfo } from "./types";

// ═══════════════════════════════════════════════════════════════════════════
//  CORE HTTP HELPERS
// ═══════════════════════════════════════════════════════════════════════════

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
  if (!r.ok) throw new Error((await r.text().catch(() => r.statusText)) || `${r.status}`);
  return r;
}

async function req<T>(path: string, opts: RequestInit = {}): Promise<T> {
  const r = await raw(path, opts);
  if (r.status === 204) return undefined as T;
  return r.json();
}

const post = (body?: unknown): RequestInit => ({ method: "POST", body: JSON.stringify(body ?? {}) });
const put = (body?: unknown): RequestInit => ({ method: "PUT", body: JSON.stringify(body ?? {}) });
const del = (): RequestInit => ({ method: "DELETE" });

const hostOnly = (what: string) => () => {
  throw new Error(`${what} só está disponível no computador principal.`);
};

// ═══════════════════════════════════════════════════════════════════════════
//  HTTP API IMPLEMENTATION
// ═══════════════════════════════════════════════════════════════════════════

export const httpApi: MesaApi = {
  // ── Core Tournament ──
  listPresets: () => req<Preset[]>("/api/presets"),

  createTournament: hostOnly("Criar torneios") as MesaApi["createTournament"],

  getTournament: (id) => req<Tournament>(`/api/tournaments/${id}`),

  listTournaments: () => req<Tournament[]>("/api/tournaments"),

  deleteTournament: (id) => req<void>(`/api/tournaments/${id}/delete`, post()),

  // ── Updates & Planning ──
  planTournamentUpdate: (id, patch) =>
    req<UpdatePlan>(`/api/tournaments/${id}/plan`, post({ patch })),

  updateTournament: (id, patch, reset) =>
    req<Tournament>(`/api/tournaments/${id}/update`, post({ patch, reset })),

  // ── Players (Fase 1-3) ──
  addPlayer: (tid, name) => req<Player>(`/api/tournaments/${tid}/players`, post({ name })),

  listPlayers: (tid) => req<Player[]>(`/api/tournaments/${tid}/players`),

  removePlayer: (id) => req<void>(`/api/players/${id}/remove`, post()),

  withdrawPlayer: (id) => req<void>(`/api/players/${id}/withdraw`, post()),

  // Fase 3: Player Preferences & Pots
  setPlayerPot: (playerId, pot) =>
    req<void>(`/api/players/${playerId}/pot`, post({ pot })),

  setPlayerPreference: (playerId, prefType, targetId) =>
    req<void>(`/api/players/${playerId}/preferences`, post({
      pref_type: prefType,
      target_id: targetId,
    })),

  removePlayerPreference: (playerId, prefType, targetId) =>
    req<void>(`/api/players/${playerId}/preferences`, {
      method: "DELETE",
      body: JSON.stringify({ pref_type: prefType, target_id: targetId }),
    }),

  // ── Teams (Fase 1-2) ──
  addTeam: (tid, playerNames, teamName) =>
    req<TeamWithPlayers>(`/api/tournaments/${tid}/teams`, post({
      player_names: playerNames,
      team_name: teamName ?? null,
    })),

  addTeamPair: (tid, a, b) =>
    req<TeamWithPlayers>(`/api/tournaments/${tid}/team_pairs`, post({
      player_a_name: a,
      player_b_name: b,
    })),

  updateTeam: (id, name, playerNames) =>
    req<TeamWithPlayers>(`/api/teams/${id}/update`, post({
      name: name ?? null,
      player_names: playerNames ?? null,
    })),

  listTeams: (tid) => req<TeamWithPlayers[]>(`/api/tournaments/${tid}/teams`),

  removeTeam: (id) => req<void>(`/api/teams/${id}/remove`, post()),

  withdrawTeam: (id) => req<void>(`/api/teams/${id}/withdraw`, post()),

  substitutePlayer: (teamId, oldPlayerId, newPlayerName) =>
    req<TeamWithPlayers>(`/api/teams/${teamId}/substitute`, post({
      old_player_id: oldPlayerId,
      new_player_name: newPlayerName,
    })),

  // ── Match Lifecycle (Fase 1-2) ──
  listMatches: (tid) => req<Match[]>(`/api/tournaments/${tid}/matches`),

  startTournament: (tid) => req<Match[]>(`/api/tournaments/${tid}/start`, post()),

  nextRound: (tid) => req<Match[]>(`/api/tournaments/${tid}/next_round`, post()),

  registerResult: (matchId, resultType, scoreA, scoreB, winner, sets) =>
    req<void>(`/api/matches/${matchId}/result`, post({
      result_type: resultType,
      score_a: scoreA ?? null,
      score_b: scoreB ?? null,
      winner: winner ?? null,
      sets: sets ?? null,
    })),

  revertResult: (mid) => req<void>(`/api/matches/${mid}/revert`, post()),

  assignTable: (mid, tableNo) =>
    req<void>(`/api/matches/${mid}/assign`, post({ table_no: tableNo })),

  unassignTable: (mid) => req<void>(`/api/matches/${mid}/unassign`, post()),

  startMatch: (mid) => req<void>(`/api/matches/${mid}/start`, post()),

  restartTournament: (tid, shuffleSeed) =>
    req<void>(`/api/tournaments/${tid}/restart`, post({ shuffle_seed: shuffleSeed })),

  // ── Fase 4: Tables & Live Event ──
  listTables: (tid) => req<TableConfig[]>(`/api/tournaments/${tid}/tables`),

  createTable: (tid, input) =>
    req<TableConfig>(`/api/tournaments/${tid}/tables`, post({
      tournament_id: tid,
      ...input,
    })),

  updateTable: (tableId, input) =>
    req<TableConfig>(`/api/tables/${tableId}`, put(input)),

  deleteTable: (tableId) => req<void>(`/api/tables/${tableId}`, del()),

  autoAssignNext: (tid) =>
    req<[number, number] | null>(`/api/tournaments/${tid}/auto_assign`, post()),

  generateRefereePin: (tableId, durationSecs) =>
    req<{ pin: string; table_id: number }>(`/api/tables/${tableId}/pin`, post({
      duration_secs: durationSecs ?? 3600,
    })).then((r) => r.pin),

  submitRefereeResult: (pin, matchId, scoreA, scoreB) =>
    req<void>("/api/referee/submit", post({
      pin,
      match_id: matchId,
      score_a: scoreA,
      score_b: scoreB,
    })),

  getTvDashboard: (tid) => req<TvDashboard>(`/api/tv/${tid}`),

  // ── Fase 5: Penalties & Promotion ──
  applyPenalty: (input: ApplyPenaltyInput) =>
    req<void>("/api/penalties", post(input)),

  promoteToKnockoutCmd: (input: PromoteToKnockoutInput) =>
    req<number[]>("/api/tournaments/promote_knockout", post(input)),

  // ── Fase 6: Pipeline Declarativo ──
  setTournamentPipeline: (tid, stages, priorityRules) =>
    req<void>(`/api/tournaments/${tid}/pipeline`, post({
      stages,
      priority_rules: priorityRules,
    })),

  getTournamentPipeline: (tid) =>
    req<StageConfig[]>(`/api/tournaments/${tid}/pipeline`),

  advanceStage: (tid, stageIndex) =>
    req<number[]>(`/api/tournaments/${tid}/advance_stage`, post({
      stage_index: stageIndex,
    })),

  checkTeamReadiness: (teamId, stageId) =>
    req<ReadinessReport>(`/api/teams/${teamId}/readiness`, post({
      stage_id: stageId,
    })),

  // ── Exports & Utils ──
  exportTournamentCsv: async (tid) => (await raw(`/api/tournaments/${tid}/export.csv`)).text(),

  exportTournamentJson: async (tid) => (await raw(`/api/tournaments/${tid}/export.json`)).text(),

  manualBackup: async () => (await req<{ path: string }>("/api/backup", post())).path,

  listAuditLog: (limit) => req<AuditEntry[]>(`/api/audit?limit=${limit ?? 200}`),

  // ── Remote Server ──
  startRemoteServer: hostOnly("Ligar o servidor") as MesaApi["startRemoteServer"],

  stopRemoteServer: async () => {},

  getRemoteInfo: async (): Promise<RemoteInfo> => {
    const i = await req<{ ip: string; has_password: boolean }>("/api/session/info");
    return { running: true, ip: i.ip, port: null, has_password: i.has_password };
  },

  setAdminPassword: hostOnly("Alterar a password") as MesaApi["setAdminPassword"],

  hasAdminPassword: async () =>
    (await req<{ has_password: boolean }>("/api/session/info")).has_password,

  // ── Auth ──
  me: () => req<{ role: string }>("/api/auth/me"),

  sessionInfo: () => req<{ ip: string; has_password: boolean }>("/api/session/info"),

  login: async (password) => {
    const r = await req<{ token: string }>("/api/auth/login", post({ password }));
    setToken(r.token);
    return r;
  },

  logout: async () => {
    await req<void>("/api/auth/logout", post());
    setToken(null);
  },
};