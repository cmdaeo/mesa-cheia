use crate::scoring::Scoring;
use serde::{Deserialize, Serialize};

pub const TEAM_SIZE_MIN: u32 = 1;
pub const TEAM_SIZE_MAX: u32 = 11;

/// Um preset é um FORMATO DE JOGO com uma pontuação de partida sugerida.
/// Tudo isto é editável antes e durante o torneio.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub mode: String,
    /// "teams" = inscreves equipas | "individual" = inscreves pessoas e sorteia
    pub registration: String,
    pub team_size: u32,
    pub scoring: Scoring,
    pub description: String,
}

pub fn all() -> Vec<Preset> {
    vec![
        Preset {
            id: "fixed_teams".into(),
            name: "Equipas Fixas".into(),
            icon: "🛡️".into(),
            mode: "fixed_pairs".into(),
            registration: "teams".into(),
            team_size: 2,
            scoring: Scoring::sueca(),
            description: "Inscreves as equipas já formadas. Total fixo por jogo, emparelhadas por nível.".into(),
        },
        Preset {
            id: "draw_once".into(),
            name: "Sorteio Único".into(),
            icon: "🎲".into(),
            mode: "random_once".into(),
            registration: "individual".into(),
            team_size: 2,
            scoring: Scoring::sueca(),
            description: "Inscreves pessoas. As equipas são sorteadas no arranque e mantêm-se até ao fim.".into(),
        },
        Preset {
            id: "rotating".into(),
            name: "Rotação por Ronda".into(),
            icon: "🔄".into(),
            mode: "rotating".into(),
            registration: "individual".into(),
            team_size: 2,
            scoring: Scoring::sueca(),
            description: "Equipas novas a cada ronda, sem repetir parceiros. Classificação individual.".into(),
        },
        Preset {
            id: "knockout".into(),
            name: "Eliminatória".into(),
            icon: "⚽".into(),
            mode: "knockout".into(),
            registration: "teams".into(),
            team_size: 5,
            scoring: Scoring::free(),
            description: "Quadro com byes. Perde, sai. Marcador livre, sem empates.".into(),
        },
        Preset {
            id: "league".into(),
            name: "Liga".into(),
            icon: "🏆".into(),
            mode: "league".into(),
            registration: "teams".into(),
            team_size: 5,
            scoring: Scoring { allow_draws: true, ..Scoring::free() },
            description: "Todos contra todos. Vitória 3, empate 1, derrota 0 - tudo configurável.".into(),
        },
        Preset {
            id: "golos_pessoa".into(),
            name: "Golos por Pessoa".into(),
            icon: "🥅".into(),
            mode: "league".into(),
            registration: "teams".into(),
            team_size: 5,
            scoring: Scoring::per_player(),
            description: "Cada pessoa conta os seus golos; a equipa soma o plantel inteiro.".into(),
        },
        Preset {
            id: "duel".into(),
            name: "Duelo 1v1".into(),
            icon: "🎯".into(),
            mode: "knockout".into(),
            registration: "teams".into(),
            team_size: 1,
            scoring: Scoring::race(11),
            description: "Uma pessoa por equipa, primeiro a chegar a 11 pontos.".into(),
        },
    ]
}

/// Aceita ids antigos para não partir torneios/links existentes.
pub fn resolve(id: &str) -> Option<Preset> {
    let alias = match id {
        "sueca_fixed_pairs" => "fixed_teams",
        "sueca_random_once" => "draw_once",
        "sueca_rotating" => "rotating",
        "futebol_knockout" => "knockout",
        "liga_simples" => "league",
        "eliminacao_generica" | "eliminacao_direta" => "duel",
        other => other,
    };
    all().into_iter().find(|p| p.id == alias)
}

pub fn is_individual(mode: &str) -> bool {
    matches!(mode, "random_once" | "rotating")
}

pub fn is_closed(mode: &str) -> bool {
    matches!(mode, "knockout" | "league")
}

pub fn size_bounds(mode: &str) -> (u32, u32) {
    if is_individual(mode) { (2, TEAM_SIZE_MAX) } else { (TEAM_SIZE_MIN, TEAM_SIZE_MAX) }
}
