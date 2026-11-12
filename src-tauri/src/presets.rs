use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub mode: String,
    pub registration: String, // "pairs" | "individual"
    pub description: String,
}

/// Presets ativos. Por agora, modo dedicado a Sueca.
pub fn all() -> Vec<Preset> {
    vec![
        Preset {
            id: "sueca_fixed_pairs".into(),
            name: "Sueca - Duplas Fixas".into(),
            icon: "🃏".into(),
            mode: "fixed_pairs".into(),
            registration: "pairs".into(),
            description: "Inscreves as duplas já formadas. Jogam juntas até ao fim.".into(),
        },
        Preset {
            id: "sueca_random_once".into(),
            name: "Sueca - Duplas Sorteadas".into(),
            icon: "🎲".into(),
            mode: "random_once".into(),
            registration: "individual".into(),
            description: "Inscreves individualmente. As duplas são sorteadas no arranque.".into(),
        },
        Preset {
            id: "sueca_rotating".into(),
            name: "Sueca - Duplas Rotativas".into(),
            icon: "🔄".into(),
            mode: "rotating".into(),
            registration: "individual".into(),
            description: "Cada ronda tem duplas novas. Classificação individual.".into(),
        },

        // ====================================================================
        // Outros desportos - desativados enquanto o modo é dedicado a Sueca.
        // Reativar quando os formatos estiverem implementados:
        //
        // Preset {
        //     id: "futebol_knockout".into(),
        //     name: "Futebol - Eliminatória".into(),
        //     icon: "⚽".into(),
        //     mode: "knockout".into(),
        //     registration: "pairs".into(),
        //     description: "Bracket clássico com eliminatórias até à final.".into(),
        // },
        // Preset {
        //     id: "liga_simples".into(),
        //     name: "Liga Simples".into(),
        //     icon: "🏆".into(),
        //     mode: "league".into(),
        //     registration: "pairs".into(),
        //     description: "Todos contra todos, pontos corridos.".into(),
        // },
        // Preset {
        //     id: "eliminacao_direta".into(),
        //     name: "Eliminação Direta".into(),
        //     icon: "🎯".into(),
        //     mode: "knockout".into(),
        //     registration: "pairs".into(),
        //     description: "Perde, sai. Formato clássico de torneio.".into(),
        // },
        // ====================================================================
    ]
}