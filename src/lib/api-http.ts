import type {
  AuditEntry, Match, MesaApi, Player, Preset, RemoteInfo, TeamWithPlayers, Tournament,
} from "./types";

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
const hostOnly = (what: string) => () => { throw new Error(`${what} só está disponível no computador principal.`); };

export const httpApi: MesaApi = {
  listPresets: () => req<Preset[]>("/api/presets"),
  createTournament: hostOnly("Criar torneios") as MesaApi["createTournament"],
  getTournament: (id) => req<Tournament>(`/api/tournaments/${id}`),
  listTournaments: () => req<Tournament[]>("/api/tournaments"),
  deleteTournament: (id) => req<void>(`/api/tournaments/${id}/delete`, post()),
  planTournamentUpdate: (id, patch) => req(`/api/tournaments/${id}/plan`, post({ patch })),
  updateTournament: (id, patch, reset) => req<Tournament>(`/api/tournaments/${id}/update`, post({ patch, reset })),

  addPlayer: (tid, name) => req<Player>(`/api/tournaments/${tid}/players`, post({ name })),
  listPlayers: (tid) => req<Player[]>(`/api/tournaments/${tid}/players`),
  removePlayer: (id) => req<void>(`/api/players/${id}/remove`, post()),

  addTeam: (tid, playerNames, teamName) =>
    req<TeamWithPlayers>(`/api/tournaments/${tid}/teams`, post({ player_names: playerNames, team_name: teamName ?? null })),
  addTeamPair: (tid, a, b) =>
    req<TeamWithPlayers>(`/api/tournaments/${tid}/team_pairs`, post({ player_a_name: a, player_b_name: b })),
  updateTeam: (id, name, playerNames) =>
    req<TeamWithPlayers>(`/api/teams/${id}/update`, post({ name: name ?? null, player_names: playerNames ?? null })),
  listTeams: (tid) => req<TeamWithPlayers[]>(`/api/tournaments/${tid}/teams`),
  removeTeam: (id) => req<void>(`/api/teams/${id}/remove`, post()),

  startTournament: (tid) => req<Match[]>(`/api/tournaments/${tid}/start`, post()),
  nextRound: (tid) => req<Match[]>(`/api/tournaments/${tid}/next_round`, post()),
  listMatches: (tid) => req<Match[]>(`/api/tournaments/${tid}/matches`),
  registerResult: (mid, resultType, scoreA, scoreB, winner) =>
    req<void>(`/api/matches/${mid}/result`, post({ result_type: resultType, score_a: scoreA, score_b: scoreB, winner })),
  revertResult: (mid) => req<void>(`/api/matches/${mid}/revert`, post()),
  assignTable: (mid, tableNo) => req<void>(`/api/matches/${mid}/assign`, post({ table_no: tableNo })),
  unassignTable: (mid) => req<void>(`/api/matches/${mid}/unassign`, post()),
  startMatch: (mid) => req<void>(`/api/matches/${mid}/start`, post()),
  restartTournament: (tid, shuffleSeed) => req<void>(`/api/tournaments/${tid}/restart`, post({ shuffle_seed: shuffleSeed })),

  exportTournamentCsv: async (tid) => (await raw(`/api/tournaments/${tid}/export.csv`)).text(),
  exportTournamentJson: async (tid) => (await raw(`/api/tournaments/${tid}/export.json`)).text(),
  manualBackup: async () => (await req<{ path: string }>("/api/backup", post())).path,
  listAuditLog: (limit) => req<AuditEntry[]>(`/api/audit?limit=${limit ?? 200}`),

  startRemoteServer: hostOnly("Ligar o servidor") as MesaApi["startRemoteServer"],
  stopRemoteServer: async () => {},
  getRemoteInfo: async (): Promise<RemoteInfo> => {
    const i = await req<{ ip: string; has_password: boolean }>("/api/session/info");
    return { running: true, ip: i.ip, port: null, has_password: i.has_password };
  },
  setAdminPassword: hostOnly("Alterar a password") as MesaApi["setAdminPassword"],
  hasAdminPassword: async () => (await req<{ has_password: boolean }>("/api/session/info")).has_password,

  me: () => req<{ role: string }>("/api/auth/me"),
  sessionInfo: () => req<{ ip: string; has_password: boolean }>("/api/session/info"),
  login: async (password) => {
    const r = await req<{ token: string }>("/api/auth/login", post({ password }));
    setToken(r.token);
    return r;
  },
  logout: async () => { await req<void>("/api/auth/logout", post()); setToken(null); },
};