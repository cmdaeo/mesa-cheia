use crate::db::DbError;
use serde::{Deserialize, Serialize};

pub const SCORE_MAX: u32 = 999;
pub const POINTS_MAX: u32 = 99;

/// Unidade da contagem: o número lançado é da equipa inteira ou de cada pessoa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreUnit {
    Team,
    Player,
}

/// Como se decide um jogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreMode {
    /// Marcador livre: ganha quem tiver mais.
    Free,
    /// Primeiro a chegar a `target`.
    Race,
    /// Total fixo: os dois lados somam `target`.
    Split,
}

/// Como se decide o torneio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Victory {
    Wins,
    Points,
    Rounds,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scoring {
    pub unit: ScoreUnit,
    pub mode: ScoreMode,
    pub target: u32,
    pub allow_draws: bool,
    pub win_points: u32,
    pub draw_points: u32,
    pub loss_points: u32,
    pub victory: Victory,
    /// Alvo da vitória: nº de vitórias, de pontos ou de rondas, conforme `victory`.
    pub target_wins: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScoringPatch {
    #[serde(default)] pub unit: Option<ScoreUnit>,
    #[serde(default)] pub mode: Option<ScoreMode>,
    #[serde(default)] pub target: Option<u32>,
    #[serde(default)] pub allow_draws: Option<bool>,
    #[serde(default)] pub win_points: Option<u32>,
    #[serde(default)] pub draw_points: Option<u32>,
    #[serde(default)] pub loss_points: Option<u32>,
    #[serde(default)] pub victory: Option<Victory>,
    #[serde(default)] pub target_wins: Option<u32>,
}

impl ScoringPatch {
    pub fn is_empty(&self) -> bool {
        self.unit.is_none()
            && self.mode.is_none()
            && self.target.is_none()
            && self.allow_draws.is_none()
            && self.win_points.is_none()
            && self.draw_points.is_none()
            && self.loss_points.is_none()
            && self.victory.is_none()
            && self.target_wins.is_none()
    }
}

impl Default for Scoring {
    fn default() -> Self {
        Self::free()
    }
}

impl Scoring {
    pub fn free() -> Self {
        Self {
            unit: ScoreUnit::Team,
            mode: ScoreMode::Free,
            target: 10,
            allow_draws: false,
            win_points: 3,
            draw_points: 1,
            loss_points: 0,
            victory: Victory::Wins,
            target_wins: 10,
        }
    }

    pub fn sueca() -> Self {
        Self {
            unit: ScoreUnit::Team,
            mode: ScoreMode::Split,
            target: 120,
            allow_draws: false,
            win_points: 1,
            draw_points: 0,
            loss_points: 0,
            victory: Victory::Wins,
            target_wins: 10,
        }
    }

    pub fn race(target: u32) -> Self {
        Self {
            mode: ScoreMode::Race,
            target,
            win_points: 1,
            draw_points: 0,
            loss_points: 0,
            ..Self::free()
        }
    }

    pub fn per_player() -> Self {
        Self {
            unit: ScoreUnit::Player,
            allow_draws: true,
            ..Self::free()
        }
    }

    pub fn apply(&mut self, p: &ScoringPatch) {
        if let Some(v) = p.unit { self.unit = v; }
        if let Some(v) = p.mode { self.mode = v; }
        if let Some(v) = p.target { self.target = v; }
        if let Some(v) = p.allow_draws { self.allow_draws = v; }
        if let Some(v) = p.win_points { self.win_points = v; }
        if let Some(v) = p.draw_points { self.draw_points = v; }
        if let Some(v) = p.loss_points { self.loss_points = v; }
        if let Some(v) = p.victory { self.victory = v; }
        if let Some(v) = p.target_wins { self.target_wins = v; }
    }

    /// Acoplamentos estruturais - aplicados sempre, sem erro.
    pub fn normalize(&mut self, tournament_mode: &str) {
        if self.mode == ScoreMode::Split {
            self.unit = ScoreUnit::Team;
        }
        if tournament_mode == "knockout" {
            self.allow_draws = false;
        }
        if crate::presets::is_closed(tournament_mode) {
            self.victory = Victory::Wins;
        }
    }

    pub fn validate(&self, tournament_mode: &str) -> Result<(), DbError> {
        if !(1..=SCORE_MAX).contains(&self.target) && self.mode != ScoreMode::Free {
            return Err(DbError::Validation(format!(
                "O alvo do jogo tem de estar entre 1 e {}", SCORE_MAX
            )));
        }
        if !(1..=SCORE_MAX).contains(&self.target_wins) {
            return Err(DbError::Validation(format!(
                "O alvo do torneio tem de estar entre 1 e {}", SCORE_MAX
            )));
        }
        for (label, v) in [
            ("vitória", self.win_points),
            ("empate", self.draw_points),
            ("derrota", self.loss_points),
        ] {
            if v > POINTS_MAX {
                return Err(DbError::Validation(format!(
                    "Os pontos por {} têm de estar entre 0 e {}", label, POINTS_MAX
                )));
            }
        }
        if self.win_points < self.draw_points || self.draw_points < self.loss_points {
            return Err(DbError::Validation(
                "Os pontos têm de obedecer a vitória ≥ empate ≥ derrota".into(),
            ));
        }
        if self.win_points == self.loss_points {
            return Err(DbError::Validation(
                "Ganhar tem de valer mais do que perder".into(),
            ));
        }
        if self.mode == ScoreMode::Split && self.unit == ScoreUnit::Player {
            return Err(DbError::Validation(
                "Total fixo conta-se por equipa, não por pessoa".into(),
            ));
        }
        if tournament_mode == "knockout" && self.allow_draws {
            return Err(DbError::Validation(
                "Eliminatória não admite empates - alguém tem de passar".into(),
            ));
        }
        Ok(())
    }

    pub fn total(&self, raw: u32, members: usize) -> u32 {
        match self.unit {
            ScoreUnit::Team => raw,
            ScoreUnit::Player => raw.saturating_mul(members.max(1) as u32),
        }
    }

    /// Converte o que o operador escreveu nos totais reais e valida o formato.
    pub fn resolve(
        &self,
        raw_a: u32,
        raw_b: u32,
        size_a: usize,
        size_b: usize,
        tournament_mode: &str,
    ) -> Result<(u32, u32), DbError> {
        if raw_a > SCORE_MAX || raw_b > SCORE_MAX {
            return Err(DbError::Validation(format!(
                "Cada lado aceita no máximo {}", SCORE_MAX
            )));
        }
        let a = self.total(raw_a, size_a);
        let b = self.total(raw_b, size_b);

        match self.mode {
            ScoreMode::Split => {
                if a + b != self.target {
                    return Err(DbError::Validation(format!(
                        "Os dois lados têm de somar {} (tens {})", self.target, a + b
                    )));
                }
            }
            ScoreMode::Race => {
                if a >= self.target && b >= self.target {
                    return Err(DbError::Validation(format!(
                        "Só um lado pode chegar a {}", self.target
                    )));
                }
                if a.max(b) < self.target {
                    return Err(DbError::Validation(format!(
                        "O vencedor tem de chegar a {}", self.target
                    )));
                }
            }
            ScoreMode::Free => {}
        }

        if a == b && !self.allow_draws {
            return Err(DbError::Validation(if tournament_mode == "knockout" {
                "Eliminatória não admite empates - alguém tem de passar".into()
            } else {
                "Empates estão desligados neste torneio".into()
            }));
        }
        Ok((a, b))
    }

    pub fn points(&self, wins: u32, draws: u32, losses: u32) -> u32 {
        wins.saturating_mul(self.win_points)
            .saturating_add(draws.saturating_mul(self.draw_points))
            .saturating_add(losses.saturating_mul(self.loss_points))
    }

    pub fn points_expr(&self) -> String {
        format!(
            "(wins * {} + draws * {} + losses * {})",
            self.win_points, self.draw_points, self.loss_points
        )
    }

    pub fn from_json(v: &serde_json::Value, tournament_mode: &str) -> Self {
        let legacy = v.get("scoring").and_then(|x| x.as_str()).unwrap_or("");
        let mut s = if legacy == "sueca" { Self::sueca() } else { Self::free() };

        if let Some(u) = v.get("score_unit").and_then(|x| x.as_str()).and_then(unit_of) { s.unit = u; }
        if let Some(m) = v.get("score_mode").and_then(|x| x.as_str()).and_then(mode_of) { s.mode = m; }
        if let Some(t) = v.get("score_target").and_then(|x| x.as_u64()) { s.target = t as u32; }
        if let Some(d) = v.get("allow_draws").and_then(|x| x.as_bool()) { s.allow_draws = d; }
        if let Some(p) = v.get("win_points").and_then(|x| x.as_u64()) { s.win_points = p as u32; }
        if let Some(p) = v.get("draw_points").and_then(|x| x.as_u64()) { s.draw_points = p as u32; }
        if let Some(p) = v.get("loss_points").and_then(|x| x.as_u64()) { s.loss_points = p as u32; }
        if let Some(x) = v.get("victory").and_then(|x| x.as_str()).and_then(victory_of) { s.victory = x; }
        if let Some(t) = v.get("target_wins").and_then(|x| x.as_u64()) { s.target_wins = t as u32; }

        if crate::presets::is_closed(tournament_mode) && legacy.is_empty()
            && v.get("win_points").is_none()
        {
            s.win_points = 3;
            s.draw_points = 1;
            s.loss_points = 0;
            s.allow_draws = tournament_mode == "league";
        }
        s.normalize(tournament_mode);
        s
    }

    pub fn write_json(&self, map: &mut serde_json::Map<String, serde_json::Value>) {
        map.insert("score_unit".into(), serde_json::json!(self.unit));
        map.insert("score_mode".into(), serde_json::json!(self.mode));
        map.insert("score_target".into(), serde_json::json!(self.target));
        map.insert("allow_draws".into(), serde_json::json!(self.allow_draws));
        map.insert("win_points".into(), serde_json::json!(self.win_points));
        map.insert("draw_points".into(), serde_json::json!(self.draw_points));
        map.insert("loss_points".into(), serde_json::json!(self.loss_points));
        map.insert("victory".into(), serde_json::json!(self.victory));
        map.insert("target_wins".into(), serde_json::json!(self.target_wins));
    }
}

pub fn unit_of(s: &str) -> Option<ScoreUnit> {
    match s { "team" => Some(ScoreUnit::Team), "player" => Some(ScoreUnit::Player), _ => None }
}
pub fn mode_of(s: &str) -> Option<ScoreMode> {
    match s {
        "free" => Some(ScoreMode::Free),
        "race" => Some(ScoreMode::Race),
        "split" => Some(ScoreMode::Split),
        _ => None,
    }
}
pub fn victory_of(s: &str) -> Option<Victory> {
    match s {
        "wins" => Some(Victory::Wins),
        "points" => Some(Victory::Points),
        "rounds" => Some(Victory::Rounds),
        _ => None,
    }
}