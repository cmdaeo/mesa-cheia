export interface Preset {
  id: string;
  name: string;
  icon: string;
  mode: string;
  registration: string;
  description: string;
}

export interface Tournament {
  id: number;
  preset_id: string;
  name: string;
  mode: string;
  status: string;
  config_json: string;
  created_at: number;
  finished_at: number | null;
  seed: number;
}

export interface Player {
  id: number;
  tournament_id: number;
  name: string;
  wins: number;
  losses: number;
  points_for: number;
  points_against: number;
}

export interface Team {
  id: number;
  tournament_id: number;
  player_a_id: number;
  player_b_id: number | null;
  round_formed: number | null;
  wins: number;
  losses: number;
  points_for: number;
  points_against: number;
}

export interface TeamWithPlayers {
  team: Team;
  player_a_name: string;
  player_b_name: string | null;
}

export interface Match {
  id: number;
  tournament_id: number;
  round: number;
  table_no: number;
  team_a_id: number;
  team_b_id: number | null;
  score_a: number | null;
  score_b: number | null;
  result_type: string | null;
  status: string;
  started_at: number | null;
  finished_at: number | null;
  assigned_at: number | null;
}

export interface TournamentConfig {
  target_wins: number;
}

export function getTournamentConfig(t: Tournament | null): TournamentConfig {
  const fallback: TournamentConfig = { target_wins: 10 };
  if (!t?.config_json) return fallback;
  try {
    const cfg = JSON.parse(t.config_json) as Partial<TournamentConfig>;
    return {
      target_wins:
        typeof cfg.target_wins === "number" ? cfg.target_wins : 10,
    };
  } catch {
    return fallback;
  }
}

export interface CreateTournamentInput {
  preset_id: string;
  name: string;
  mode?: string;
  target_wins?: number;
}