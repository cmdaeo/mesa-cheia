import type { Preset, Tournament, Player, Match, TeamWithPlayers } from "./types";

const SESSION_KEY = "mesa_session";

function getToken(): string | null {
  return localStorage.getItem(SESSION_KEY);
}

function setToken(t: string | null) {
  if (t) localStorage.setItem(SESSION_KEY, t);
  else localStorage.removeItem(SESSION_KEY);
}

async function req<T>(path: string, opts: RequestInit = {}): Promise<T> {
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
  };
  const t = getToken();
  if (t) headers["X-Session"] = t;
  Object.assign(headers, opts.headers || {});

  const r = await fetch(path, {
    ...opts,
    headers,
    credentials: "same-origin",
  });
  if (!r.ok) {
    const text = await r.text().catch(() => r.statusText);
    throw new Error(text || `${r.status}`);
  }
  if (r.status === 204) return undefined as T;
  return r.json();
}

export const httpApi = {
  listPresets: () => req<Preset[]>("/api/presets"),
  listTournaments: () => req<Tournament[]>("/api/tournaments"),
  createTournament: async (_input: import("./types").CreateTournamentInput) => {
    throw new Error(
      "Criar torneios só está disponível no PC. Usa o modo remoto apenas para operar o torneio."
    );
  },
  getTournament: (id: number) => req<Tournament>(`/api/tournaments/${id}`),
  deleteTournament: (id: number) =>
    req<void>(`/api/tournaments/${id}/delete`, { method: "POST" }),
  addPlayer: (tid: number, name: string) =>
    req<Player>(`/api/tournaments/${tid}/players`, {
      method: "POST",
      body: JSON.stringify({ name }),
    }),
  addTeamPair: (tid: number, a: string, b: string) =>
    req<TeamWithPlayers>(`/api/tournaments/${tid}/team_pairs`, {
      method: "POST",
      body: JSON.stringify({ player_a_name: a, player_b_name: b }),
    }),
  listPlayers: (tid: number) =>
    req<Player[]>(`/api/tournaments/${tid}/players`),
  startTournament: (tid: number) =>
    req<void>(`/api/tournaments/${tid}/start`, { method: "POST" }),
  nextRound: (tid: number) =>
    req<void>(`/api/tournaments/${tid}/next_round`, { method: "POST" }),
  registerResult: (
    mid: number,
    t: string,
    a?: number,
    b?: number,
    winner?: "a" | "b"
  ) =>
    req<void>(`/api/matches/${mid}/result`, {
      method: "POST",
      body: JSON.stringify({
        result_type: t,
        score_a: a,
        score_b: b,
        winner,
      }),
    }),
  revertResult: (mid: number) =>
    req<void>(`/api/matches/${mid}/revert`, { method: "POST" }),
  listMatches: (tid: number) =>
    req<Match[]>(`/api/tournaments/${tid}/matches`),
  listTeams: (tid: number) =>
    req<TeamWithPlayers[]>(`/api/tournaments/${tid}/teams`),

  assignTable: (mid: number, table_no: number) =>
    req<void>(`/api/matches/${mid}/assign`, {
      method: "POST",
      body: JSON.stringify({ table_no }),
    }),
  unassignTable: (mid: number) =>
    req<void>(`/api/matches/${mid}/unassign`, { method: "POST" }),
  startMatch: (mid: number) =>
    req<void>(`/api/matches/${mid}/start`, { method: "POST" }),
    restartTournament: (tid: number, shuffle_seed: boolean) =>
    req<void>(`/api/tournaments/${tid}/restart`, {
      method: "POST",
      body: JSON.stringify({ shuffle_seed }),
    }),
  removeTeam: (team_id: number) =>
    req<void>(`/api/teams/${team_id}/remove`, { method: "POST" }),
  removePlayer: (player_id: number) =>
    req<void>(`/api/players/${player_id}/remove`, { method: "POST" }),

  // Auth
  me: () => req<{ role: string }>("/api/auth/me"),
  sessionInfo: () =>
    req<{ ip: string; has_password: boolean }>("/api/session/info"),
  login: async (password: string) => {
    const r = await req<{ token: string }>("/api/auth/login", {
      method: "POST",
      body: JSON.stringify({ password }),
    });
    setToken(r.token);
    return r;
  },
  logout: async () => {
    await req<void>("/api/auth/logout", { method: "POST" });
    setToken(null);
  },

  // Remote control
  startRemoteServer: async () => {
    throw new Error("Só disponível no PC");
  },
  stopRemoteServer: async () => {},
  getRemoteInfo: async () => {
    const info = await req<{ ip: string; has_password: boolean }>(
      "/api/session/info"
    );
    return {
      running: true,
      ip: info.ip,
      port: null,
      has_password: info.has_password,
    };
  },
  setAdminPassword: async () => {
    throw new Error("Só disponível no PC");
  },
  hasAdminPassword: async () => {
    const info = await req<{ ip: string; has_password: boolean }>(
      "/api/session/info"
    );
    return info.has_password;
  },
};